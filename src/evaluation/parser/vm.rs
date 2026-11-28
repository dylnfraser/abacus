//! Flat stack-machine bytecode for [`super::Compiled`] expressions.
//!
//! Persistent expressions compiled with [`crate::Abacus::compile`] are lowered into one of two
//! flat instruction streams:
//!
//! 1. [`FloatProgram`]: a pure-`f64` stack VM running on a fixed `[f64; 64]` stack array with
//!    hoisted variable resolution. Handles dimensionless arithmetic, powers, standard math
//!    functions, and basic descriptive stats (`mean`, `sum`, `min`, `max`) without touching
//!    `Value`, `Arc<Unit>`, or AST recursion.
//! 2. [`ValueProgram`]: a unit-aware flat `Value` stack VM with compile-time constant folding
//!    for pure constant/unit subtrees (`s^2`, `9.81 m/s^2`, `in N`) and fused constant-operand
//!    multiply/divide instructions that borrow `&Unit` without atomic refcount traffic.
//!
//! Both tiers return `None` on any runtime error, overflow, non-scalar variable, unit-carrying
//! variable (for `FloatProgram`), or setting mismatch, letting [`super::eval::Evaluator`] rerun
//! the original AST and produce bit-for-bit identical diagnostics, spans, and unit notes.

use std::{collections::HashMap, sync::Arc};

use crate::{
    EvalResult, TokenRegistry, UnaryOp, Unit, Value,
    evaluation::{
        parser::{
            ast::{Arg, Ast, Kind, LedKind, NodeId, Target},
            config::EvalSettings,
        },
        tokenizer::registry::{
            binary::arithmetic::{OpKind, check_overflow, pow, real_powf},
            constants::get_standard_constant,
            function::operators::FunctionTarget,
        },
    },
    units::value::snap_cancellation_if,
};

#[cfg(feature = "stats")]
use crate::evaluation::tokenizer::registry::function::stats::neumaier_add;

const FLOAT_STACK_CAP: usize = 64;
const MAX_HOISTED_VARS: usize = 16;

/// Compiled bytecode for a persistent [`super::Compiled`] expression.
#[derive(Debug, Clone)]
pub(crate) enum Bytecode {
    Float(FloatProgram),
    Value(ValueProgram),
}

/// Result of executing a [`Bytecode`] program.
pub(crate) enum VmOutput {
    /// Dimensionless plain number (already maximally simplified; skips post-eval unit tidying).
    Plain(f64),
    /// General scalar value (runs standard post-eval derived/display tidying).
    Scalar(Value),
}

impl Bytecode {
    /// Attempts to lower `(ast, root)` into a flat bytecode program.
    ///
    /// Tries the pure-`f64` fast path first, then falls back to the unit-aware `ValueProgram`,
    /// returning `None` if the AST uses constructs handled directly by [`super::eval::Evaluator`].
    pub(crate) fn compile(ast: &Ast, root: NodeId) -> Option<Self> {
        if let Some(prog) = FloatCompiler::compile(ast, root) {
            return Some(Self::Float(prog));
        }
        ValueCompiler::compile(ast, root).map(Self::Value)
    }

    /// Runs the bytecode program, returning `None` to fall back transparently to `Evaluator`.
    #[inline]
    pub(crate) fn execute(
        &self,
        variables: Option<&HashMap<String, EvalResult>>,
        config: EvalSettings<'_>,
    ) -> Option<VmOutput> {
        match self {
            Self::Float(prog) => prog.execute(variables, config).map(VmOutput::Plain),
            Self::Value(prog) => prog.execute(variables, config).map(VmOutput::Scalar),
        }
    }
}

// ============================================================================
// Tier 1: Pure-f64 dimensionless stack VM
// ============================================================================

#[derive(Debug, Clone, Copy)]
enum FloatOp {
    Push(f64),
    LoadVar(u16),
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    PowConst(f64),
    Neg,
    Sqrt,
    Cbrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Exp,
    Ln,
    Log10,
    Log2,
    #[cfg(feature = "stats")]
    Mean(u16),
    #[cfg(feature = "stats")]
    Sum(u16),
    #[cfg(feature = "stats")]
    Min(u16),
    #[cfg(feature = "stats")]
    Max(u16),
}

#[derive(Debug, Clone)]
pub(crate) struct FloatProgram {
    ops: Box<[FloatOp]>,
    vars: Box<[Box<str>]>,
}

struct FloatCompiler<'a> {
    ast: &'a Ast,
    ops: Vec<FloatOp>,
    vars: Vec<Box<str>>,
    depth: usize,
    max_depth: usize,
}

impl<'a> FloatCompiler<'a> {
    fn compile(ast: &'a Ast, root: NodeId) -> Option<FloatProgram> {
        let mut compiler = Self {
            ast,
            ops: Vec::with_capacity(16),
            vars: Vec::new(),
            depth: 0,
            max_depth: 0,
        };
        if !compiler.emit_node(root) {
            return None;
        }
        debug_assert_eq!(compiler.depth, 1);
        if compiler.max_depth > FLOAT_STACK_CAP || compiler.vars.len() > MAX_HOISTED_VARS {
            return None;
        }
        Some(FloatProgram {
            ops: compiler.ops.into_boxed_slice(),
            vars: compiler.vars.into_boxed_slice(),
        })
    }

    #[inline]
    fn push_op(&mut self, op: FloatOp, delta: isize) -> bool {
        let next = self.depth as isize + delta;
        if next < 0 || next as usize > FLOAT_STACK_CAP {
            return false;
        }
        self.depth = next as usize;
        if self.depth > self.max_depth {
            self.max_depth = self.depth;
        }
        self.ops.push(op);
        true
    }

    fn intern_var(&mut self, name: &str) -> Option<u16> {
        if let Some(idx) = self.vars.iter().position(|v| &**v == name) {
            return u16::try_from(idx).ok();
        }
        if self.vars.len() >= MAX_HOISTED_VARS {
            return None;
        }
        let idx = u16::try_from(self.vars.len()).ok()?;
        self.vars.push(name.into());
        Some(idx)
    }

    fn literal_f64(&self, id: NodeId) -> Option<f64> {
        match self.ast.kind(id) {
            Kind::Number(n) => Some(*n),
            Kind::Prefix { op, operand }
                if TokenRegistry::is_standard_unary(op) && op.alias == "-" =>
            {
                self.literal_f64(*operand).map(|n| -n)
            }
            _ => None,
        }
    }

    fn emit_node(&mut self, id: NodeId) -> bool {
        match self.ast.kind(id) {
            Kind::Number(n) => self.push_op(FloatOp::Push(*n), 1),
            Kind::Ident(name) => {
                let Some(slot) = self.intern_var(name) else {
                    return false;
                };
                self.push_op(FloatOp::LoadVar(slot), 1)
            }
            Kind::Prefix { op, operand } => {
                if !TokenRegistry::is_standard_unary(op) {
                    return false;
                }
                if op.alias == "-"
                    && let Some(n) = self.literal_f64(*operand)
                {
                    return self.push_op(FloatOp::Push(-n), 1);
                }
                let float_op = match op.alias {
                    "-" => FloatOp::Neg,
                    "sqrt" => FloatOp::Sqrt,
                    "cbrt" => FloatOp::Cbrt,
                    _ => return false,
                };
                self.emit_node(*operand) && self.push_op(float_op, 0)
            }
            Kind::Call { func, args } => {
                let arg_slice = self.ast.args(*args);
                if arg_slice.len() < func.min_args
                    || arg_slice.len() > func.max_args
                    || !TokenRegistry::is_standard_function(func)
                {
                    return false;
                }
                let argc = arg_slice.len();
                #[cfg(feature = "stats")]
                let Ok(argc_u16) = u16::try_from(argc) else {
                    return false;
                };
                let op = match (func.name, argc) {
                    ("abs", 1) => FloatOp::Abs,
                    ("floor", 1) => FloatOp::Floor,
                    ("ceil", 1) => FloatOp::Ceil,
                    ("round", 1) => FloatOp::Round,
                    ("exp", 1) => FloatOp::Exp,
                    ("ln", 1) => FloatOp::Ln,
                    ("log10" | "log", 1) => FloatOp::Log10,
                    ("log2", 1) => FloatOp::Log2,
                    #[cfg(feature = "stats")]
                    ("mean" | "avg" | "average", n) if n >= 1 => FloatOp::Mean(argc_u16),
                    #[cfg(feature = "stats")]
                    ("sum", n) if n >= 1 => FloatOp::Sum(argc_u16),
                    #[cfg(feature = "stats")]
                    ("min", n) if n >= 1 => FloatOp::Min(argc_u16),
                    #[cfg(feature = "stats")]
                    ("max", n) if n >= 1 => FloatOp::Max(argc_u16),
                    _ => return false,
                };
                for arg in arg_slice {
                    let Arg::Expr(expr_id) = *arg else {
                        return false;
                    };
                    if !self.emit_node(expr_id) {
                        return false;
                    }
                }
                self.push_op(op, 1 - argc as isize)
            }
            Kind::Chain { head, ops } => {
                if !self.emit_node(*head) {
                    return false;
                }
                for led in self.ast.leds(*ops) {
                    let LedKind::BuiltinBinary { kind, rhs, .. } = led else {
                        return false;
                    };
                    match kind {
                        OpKind::Pow => {
                            if let Some(exp) = self.literal_f64(*rhs) {
                                if !self.push_op(FloatOp::PowConst(exp), 0) {
                                    return false;
                                }
                            } else if !self.emit_node(*rhs) || !self.push_op(FloatOp::Pow, -1) {
                                return false;
                            }
                        }
                        OpKind::Add => {
                            if !self.emit_node(*rhs) || !self.push_op(FloatOp::Add, -1) {
                                return false;
                            }
                        }
                        OpKind::Sub => {
                            if !self.emit_node(*rhs) || !self.push_op(FloatOp::Sub, -1) {
                                return false;
                            }
                        }
                        OpKind::Mul => {
                            if !self.emit_node(*rhs) || !self.push_op(FloatOp::Mul, -1) {
                                return false;
                            }
                        }
                        OpKind::Div => {
                            if !self.emit_node(*rhs) || !self.push_op(FloatOp::Div, -1) {
                                return false;
                            }
                        }
                        OpKind::Rem => return false,
                    }
                }
                true
            }
            // Units, dates, intervals, percent change, etc. drop down to ValueProgram / Evaluator.
            _ => false,
        }
    }
}

impl FloatProgram {
    #[inline]
    fn execute(
        &self,
        variables: Option<&HashMap<String, EvalResult>>,
        config: EvalSettings<'_>,
    ) -> Option<f64> {
        let mut var_vals = [0.0_f64; MAX_HOISTED_VARS];
        for (slot, name) in self.vars.iter().enumerate() {
            if let Some(val) = variables.and_then(|vars| vars.get(&**name)) {
                #[allow(irrefutable_let_patterns)]
                let EvalResult::Scalar(v) = val else {
                    return None;
                };
                if !v.unit.is_plain_number() {
                    return None;
                }
                var_vals[slot] = v.canonical;
            } else if let Some(EvalResult::Scalar(v)) = get_standard_constant(name) {
                if !v.unit.is_plain_number() {
                    return None;
                }
                var_vals[slot] = v.canonical;
            } else {
                return None;
            }
        }

        let mut stack = [0.0_f64; FLOAT_STACK_CAP];
        let mut sp = 0usize;
        let snap = config.snap_cancellation;
        let max_exp = config.max_exponent;

        for &op in &self.ops {
            match op {
                FloatOp::Push(v) => {
                    stack[sp] = v;
                    sp += 1;
                }
                FloatOp::LoadVar(idx) => {
                    stack[sp] = var_vals[idx as usize];
                    sp += 1;
                }
                FloatOp::Add => {
                    sp -= 1;
                    let b = stack[sp];
                    let a = stack[sp - 1];
                    let r = snap_cancellation_if(snap, a + b, a, b);
                    if r.is_infinite() && a.is_finite() && b.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::Sub => {
                    sp -= 1;
                    let b = stack[sp];
                    let a = stack[sp - 1];
                    let r = snap_cancellation_if(snap, a - b, a, b);
                    if r.is_infinite() && a.is_finite() && b.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::Mul => {
                    sp -= 1;
                    let b = stack[sp];
                    let a = stack[sp - 1];
                    let r = a * b;
                    if r.is_infinite() && a.is_finite() && b.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::Div => {
                    sp -= 1;
                    let b = stack[sp];
                    let a = stack[sp - 1];
                    let r = a / b;
                    if b != 0.0 && r.is_infinite() && a.is_finite() && b.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::Pow => {
                    sp -= 1;
                    let e = stack[sp];
                    if e.abs() > max_exp {
                        return None;
                    }
                    let a = stack[sp - 1];
                    let r = real_powf(a, e);
                    if r.is_infinite() && a != 0.0 && a.is_finite() && e.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::PowConst(e) => {
                    if e.abs() > max_exp {
                        return None;
                    }
                    let a = stack[sp - 1];
                    let r = if e == 2.0 {
                        a * a
                    } else if e == 3.0 {
                        a * a * a
                    } else {
                        real_powf(a, e)
                    };
                    if r.is_infinite() && a != 0.0 && a.is_finite() && e.is_finite() {
                        return None;
                    }
                    stack[sp - 1] = r;
                }
                FloatOp::Neg => stack[sp - 1] = -stack[sp - 1],
                FloatOp::Sqrt => {
                    let a = stack[sp - 1];
                    if a < 0.0 {
                        return None;
                    }
                    stack[sp - 1] = a.sqrt();
                }
                FloatOp::Cbrt => stack[sp - 1] = stack[sp - 1].cbrt(),
                FloatOp::Abs => stack[sp - 1] = stack[sp - 1].abs(),
                FloatOp::Floor => stack[sp - 1] = stack[sp - 1].floor(),
                FloatOp::Ceil => stack[sp - 1] = stack[sp - 1].ceil(),
                FloatOp::Round => stack[sp - 1] = stack[sp - 1].round(),
                FloatOp::Exp => stack[sp - 1] = stack[sp - 1].exp(),
                FloatOp::Ln => {
                    let a = stack[sp - 1];
                    if !(a > 0.0) {
                        return None;
                    }
                    stack[sp - 1] = a.ln();
                }
                FloatOp::Log10 => {
                    let a = stack[sp - 1];
                    if !(a > 0.0) {
                        return None;
                    }
                    stack[sp - 1] = a.log10();
                }
                FloatOp::Log2 => {
                    let a = stack[sp - 1];
                    if !(a > 0.0) {
                        return None;
                    }
                    stack[sp - 1] = a.log2();
                }
                #[cfg(feature = "stats")]
                FloatOp::Mean(n) => {
                    let n = n as usize;
                    let base = sp - n;
                    stack[base] = mean_f64_slice(&stack[base..sp]);
                    sp = base + 1;
                }
                #[cfg(feature = "stats")]
                FloatOp::Sum(n) => {
                    let n = n as usize;
                    let base = sp - n;
                    let mut sum = 0.0;
                    let mut comp = 0.0;
                    for &x in &stack[base..sp] {
                        neumaier_add(&mut sum, &mut comp, x);
                    }
                    stack[base] = sum + comp;
                    sp = base + 1;
                }
                #[cfg(feature = "stats")]
                FloatOp::Min(n) => {
                    let n = n as usize;
                    let base = sp - n;
                    let mut m = stack[base];
                    for &x in &stack[base + 1..sp] {
                        if x.is_nan() {
                            m = f64::NAN;
                            break;
                        }
                        if x < m {
                            m = x;
                        }
                    }
                    stack[base] = m;
                    sp = base + 1;
                }
                #[cfg(feature = "stats")]
                FloatOp::Max(n) => {
                    let n = n as usize;
                    let base = sp - n;
                    let mut m = stack[base];
                    for &x in &stack[base + 1..sp] {
                        if x.is_nan() {
                            m = f64::NAN;
                            break;
                        }
                        if x > m {
                            m = x;
                        }
                    }
                    stack[base] = m;
                    sp = base + 1;
                }
            }
        }

        debug_assert_eq!(sp, 1);
        Some(stack[0])
    }
}

/// Exact shifted Neumaier mean matching [`crate::evaluation::tokenizer::registry::function::stats::compute_mean`].
#[cfg(feature = "stats")]
#[inline]
fn mean_f64_slice(xs: &[f64]) -> f64 {
    const POW2_600: f64 = f64::from_bits((1023_u64 + 600) << 52);
    const POW2_NEG_600: f64 = f64::from_bits((1023_u64 - 600) << 52);

    let n = xs.len() as f64;
    let mut max_abs = 0.0_f64;
    for &x in xs {
        if !x.is_finite() {
            return xs.iter().copied().sum::<f64>() / n;
        }
        let a = x.abs();
        if a > max_abs {
            max_abs = a;
        }
    }
    if max_abs == 0.0 {
        return 0.0;
    }
    let (pre, inv_pre) = if max_abs > 1e140 {
        (POW2_600, POW2_NEG_600)
    } else if max_abs < 1e-130 {
        (POW2_NEG_600, POW2_600)
    } else {
        (1.0, 1.0)
    };
    let shift = xs[0] * inv_pre;
    let mut sum = 0.0;
    let mut comp = 0.0;
    for &x in xs {
        neumaier_add(&mut sum, &mut comp, x * inv_pre - shift);
    }
    (shift + (sum + comp) / n) * pre
}

// ============================================================================
// Tier 2: Unit-aware flat Value stack VM with compile-time constant folding
// ============================================================================

#[derive(Debug, Clone)]
enum ValueOp {
    PushConst(Value),
    LoadVar(u16),
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// Fused multiply by a compile-time constant `Value` (borrows `&Unit`, zero `Arc` traffic).
    MulConst(Value),
    /// Fused divide by a compile-time constant `Value` (borrows `&Unit`, zero `Arc` traffic).
    DivConst(Value),
    Unary(Arc<UnaryOp>),
    ConvertToUnit {
        target: Arc<Unit>,
        lhs_has_unit: bool,
    },
    CallScalar {
        func: fn(&[Value]) -> Result<Value, crate::AbacusError>,
        argc: u16,
    },
}

const VALUE_INLINE_STACK_CAP: usize = 16;

#[derive(Debug, Clone)]
pub(crate) struct ValueProgram {
    ops: Box<[ValueOp]>,
    vars: Box<[Box<str>]>,
    /// Largest `|exponent|` folded at compile time; if `config.max_exponent` is later lowered
    /// below this threshold, execution bails to `Evaluator` so the limit is enforced.
    required_max_exponent: f64,
    /// True when the program uses no `CallScalar` (so it can run on a fixed stack array
    /// `[Option<Value>; 16]` with zero heap allocation and zero thread-local `RefCell` access).
    inline_stack: bool,
}

struct ValueCompiler<'a> {
    ast: &'a Ast,
    ops: Vec<ValueOp>,
    vars: Vec<Box<str>>,
    required_max_exponent: f64,
    depth: usize,
    max_depth: usize,
    has_call: bool,
}

impl<'a> ValueCompiler<'a> {
    fn compile(ast: &'a Ast, root: NodeId) -> Option<ValueProgram> {
        let mut compiler = Self {
            ast,
            ops: Vec::with_capacity(16),
            vars: Vec::new(),
            required_max_exponent: 0.0,
            depth: 0,
            max_depth: 0,
            has_call: false,
        };
        if !compiler.emit_node(root) {
            return None;
        }
        debug_assert_eq!(compiler.depth, 1);
        Some(ValueProgram {
            ops: compiler.ops.into_boxed_slice(),
            vars: compiler.vars.into_boxed_slice(),
            required_max_exponent: compiler.required_max_exponent,
            inline_stack: !compiler.has_call && compiler.max_depth <= VALUE_INLINE_STACK_CAP,
        })
    }

    #[inline]
    fn push_op(&mut self, op: ValueOp, delta: isize) {
        let next = self.depth as isize + delta;
        debug_assert!(next >= 0);
        self.depth = next as usize;
        if self.depth > self.max_depth {
            self.max_depth = self.depth;
        }
        self.ops.push(op);
    }

    fn intern_var(&mut self, name: &str) -> Option<u16> {
        if let Some(idx) = self.vars.iter().position(|v| &**v == name) {
            return u16::try_from(idx).ok();
        }
        let idx = u16::try_from(self.vars.len()).ok()?;
        self.vars.push(name.into());
        Some(idx)
    }

    /// Evaluates a pure constant/unit subtree at compile time when its result cannot depend on
    /// mutable runtime `EvalSettings` (`snap_cancellation`, `strict_dimensions`, `angle_mode`).
    fn try_fold_const(&self, id: NodeId, req_max_exp: &mut f64) -> Option<Value> {
        match self.ast.kind(id) {
            Kind::Number(n) => Some(Value::dimensionless(*n)),
            Kind::Value(v) => Some(v.clone()),
            Kind::Unit(u) => Some(Value::new(1.0, Arc::clone(u))),
            Kind::Prefix { op, operand }
                if TokenRegistry::is_standard_unary(op) && op.alias == "-" =>
            {
                let v = self.try_fold_const(*operand, req_max_exp)?;
                op.apply(v).ok()
            }
            Kind::Chain { head, ops } => {
                let mut local_req = *req_max_exp;
                let mut acc = self.try_fold_const(*head, &mut local_req)?;
                for led in self.ast.leds(*ops) {
                    let LedKind::BuiltinBinary { kind, rhs, .. } = led else {
                        return None;
                    };
                    let r = self.try_fold_const(*rhs, &mut local_req)?;
                    match kind {
                        OpKind::Mul => {
                            let (x, y) = (acc.canonical, r.canonical);
                            acc = check_overflow(acc.mul_owned(r).ok()?, x, y).ok()?;
                        }
                        OpKind::Div => {
                            let (x, y) = (acc.canonical, r.canonical);
                            let res = acc.div_owned(r).ok()?;
                            acc = if y == 0.0 {
                                res
                            } else {
                                check_overflow(res, x, y).ok()?
                            };
                        }
                        OpKind::Pow => {
                            let exp_abs = r.canonical.abs();
                            if !exp_abs.is_finite() {
                                return None;
                            }
                            local_req = local_req.max(exp_abs);
                            acc = pow(acc, r).ok()?;
                        }
                        OpKind::Add | OpKind::Sub | OpKind::Rem => return None,
                    }
                }
                *req_max_exp = local_req;
                Some(acc)
            }
            _ => None,
        }
    }

    fn emit_node(&mut self, id: NodeId) -> bool {
        let mut req = self.required_max_exponent;
        if let Some(folded) = self.try_fold_const(id, &mut req) {
            self.required_max_exponent = req;
            self.push_op(ValueOp::PushConst(folded), 1);
            return true;
        }

        match self.ast.kind(id) {
            Kind::Number(n) => {
                self.push_op(ValueOp::PushConst(Value::dimensionless(*n)), 1);
                true
            }
            Kind::Value(v) => {
                self.push_op(ValueOp::PushConst(v.clone()), 1);
                true
            }
            Kind::Unit(u) => {
                self.push_op(ValueOp::PushConst(Value::new(1.0, Arc::clone(u))), 1);
                true
            }
            Kind::Ident(name) => {
                let Some(slot) = self.intern_var(name) else {
                    return false;
                };
                self.push_op(ValueOp::LoadVar(slot), 1);
                true
            }
            Kind::Prefix { op, operand } => {
                if !self.emit_node(*operand) {
                    return false;
                }
                self.push_op(ValueOp::Unary(Arc::clone(op)), 0);
                true
            }
            Kind::Call { func, args } => {
                let FunctionTarget::Scalar(f) = func.func else {
                    return false;
                };
                let arg_slice = self.ast.args(*args);
                if arg_slice.len() < func.min_args || arg_slice.len() > func.max_args {
                    return false;
                }
                let Ok(argc) = u16::try_from(arg_slice.len()) else {
                    return false;
                };
                for arg in arg_slice {
                    let Arg::Expr(expr_id) = *arg else {
                        return false;
                    };
                    if !self.emit_node(expr_id) {
                        return false;
                    }
                }
                self.has_call = true;
                self.push_op(ValueOp::CallScalar { func: f, argc }, 1 - argc as isize);
                true
            }
            Kind::Chain { head, ops } => {
                if !self.emit_node(*head) {
                    return false;
                }
                for led in self.ast.leds(*ops) {
                    match led {
                        LedKind::BuiltinBinary { kind, rhs, .. } => match kind {
                            OpKind::Add => {
                                if !self.emit_node(*rhs) {
                                    return false;
                                }
                                self.push_op(ValueOp::Add, -1);
                            }
                            OpKind::Sub => {
                                if !self.emit_node(*rhs) {
                                    return false;
                                }
                                self.push_op(ValueOp::Sub, -1);
                            }
                            OpKind::Mul => {
                                let mut req = self.required_max_exponent;
                                if let Some(c) = self.try_fold_const(*rhs, &mut req) {
                                    self.required_max_exponent = req;
                                    self.push_op(ValueOp::MulConst(c), 0);
                                } else {
                                    if !self.emit_node(*rhs) {
                                        return false;
                                    }
                                    self.push_op(ValueOp::Mul, -1);
                                }
                            }
                            OpKind::Div => {
                                let mut req = self.required_max_exponent;
                                if let Some(c) = self.try_fold_const(*rhs, &mut req) {
                                    self.required_max_exponent = req;
                                    self.push_op(ValueOp::DivConst(c), 0);
                                } else {
                                    if !self.emit_node(*rhs) {
                                        return false;
                                    }
                                    self.push_op(ValueOp::Div, -1);
                                }
                            }
                            OpKind::Pow => {
                                if !self.emit_node(*rhs) {
                                    return false;
                                }
                                self.push_op(ValueOp::Pow, -1);
                            }
                            OpKind::Rem => return false,
                        },
                        LedKind::Postfix(op) => {
                            self.push_op(ValueOp::Unary(Arc::clone(op)), 0);
                        }
                        LedKind::Convert(idx) => {
                            let convert = self.ast.convert(*idx);
                            let Target::Expr {
                                node,
                                has_magnitude: false,
                            } = &convert.target
                            else {
                                return false;
                            };
                            let mut req = self.required_max_exponent;
                            let Some(target_val) = self.try_fold_const(*node, &mut req) else {
                                return false;
                            };
                            self.required_max_exponent = req;
                            self.push_op(
                                ValueOp::ConvertToUnit {
                                    target: target_val.unit,
                                    lhs_has_unit: convert.lhs_has_unit,
                                },
                                0,
                            );
                        }
                        _ => return false,
                    }
                }
                true
            }
            _ => false,
        }
    }
}

thread_local! {
    static VALUE_STACK: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct ValueStackGuard<'a>(&'a mut Vec<Value>);

impl Drop for ValueStackGuard<'_> {
    fn drop(&mut self) {
        self.0.clear();
        if self.0.capacity() > 128 {
            self.0.shrink_to_fit();
        }
    }
}

impl ValueProgram {
    #[inline]
    fn execute(
        &self,
        variables: Option<&HashMap<String, EvalResult>>,
        config: EvalSettings<'_>,
    ) -> Option<Value> {
        if config.max_exponent < self.required_max_exponent {
            return None;
        }
        if self.inline_stack {
            return self.run_inline(variables, config);
        }
        VALUE_STACK
            .try_with(|cell| {
                let Ok(mut stack_ref) = cell.try_borrow_mut() else {
                    return None;
                };
                let guard = ValueStackGuard(&mut stack_ref);
                self.run_with_stack(guard.0, variables, config)
            })
            .ok()
            .flatten()
    }

    #[inline]
    fn resolve_var(
        &self,
        idx: u16,
        variables: Option<&HashMap<String, EvalResult>>,
    ) -> Option<Value> {
        let name = &*self.vars[idx as usize];
        if let Some(res) = variables.and_then(|vars| vars.get(name)) {
            #[allow(irrefutable_let_patterns)]
            let EvalResult::Scalar(v) = res else {
                return None;
            };
            Some(v.clone())
        } else if let Some(EvalResult::Scalar(v)) = get_standard_constant(name) {
            Some(v)
        } else {
            None
        }
    }

    fn run_inline(
        &self,
        variables: Option<&HashMap<String, EvalResult>>,
        config: EvalSettings<'_>,
    ) -> Option<Value> {
        let mut stack: [Option<Value>; VALUE_INLINE_STACK_CAP] = [const { None }; VALUE_INLINE_STACK_CAP];
        let mut sp = 0usize;
        let snap = config.snap_cancellation;
        let strict = config.strict_dimensions;
        let max_exp = config.max_exponent;

        for op in &self.ops {
            match op {
                ValueOp::PushConst(v) => {
                    stack[sp] = Some(v.clone());
                    sp += 1;
                }
                ValueOp::LoadVar(idx) => {
                    stack[sp] = Some(self.resolve_var(*idx, variables)?);
                    sp += 1;
                }
                ValueOp::Add => {
                    sp -= 1;
                    let r = stack[sp].take()?;
                    let l = stack[sp - 1].take()?;
                    if strict
                        && l.unit.is_dimensionless() != r.unit.is_dimensionless()
                        && !r.unit.is_percent()
                    {
                        return None;
                    }
                    let (x, y) = (l.canonical, r.canonical);
                    stack[sp - 1] = Some(check_overflow(l.add_owned(r, snap).ok()?, x, y).ok()?);
                }
                ValueOp::Sub => {
                    sp -= 1;
                    let r = stack[sp].take()?;
                    let l = stack[sp - 1].take()?;
                    if strict
                        && l.unit.is_dimensionless() != r.unit.is_dimensionless()
                        && !r.unit.is_percent()
                    {
                        return None;
                    }
                    let (x, y) = (l.canonical, r.canonical);
                    stack[sp - 1] = Some(check_overflow(l.sub_owned(r, snap).ok()?, x, y).ok()?);
                }
                ValueOp::Mul => {
                    sp -= 1;
                    let r = stack[sp].take()?;
                    let l = stack[sp - 1].take()?;
                    let (x, y) = (l.canonical, r.canonical);
                    stack[sp - 1] = Some(check_overflow(l.mul_owned(r).ok()?, x, y).ok()?);
                }
                ValueOp::Div => {
                    sp -= 1;
                    let r = stack[sp].take()?;
                    let l = stack[sp - 1].take()?;
                    let (x, y) = (l.canonical, r.canonical);
                    let res = l.div_owned(r).ok()?;
                    stack[sp - 1] = Some(if y == 0.0 {
                        res
                    } else {
                        check_overflow(res, x, y).ok()?
                    });
                }
                ValueOp::MulConst(rhs) => {
                    let top = stack[sp - 1].as_mut()?;
                    let (x, y) = (top.canonical, rhs.canonical);
                    if rhs.unit.is_plain_number()
                        && !top.unit.is_affine()
                        && !top.unit.is_percent()
                    {
                        let r = x * y;
                        if r.is_infinite() && x.is_finite() && y.is_finite() {
                            return None;
                        }
                        top.canonical = r;
                    } else {
                        let res = (&*top * rhs).ok()?;
                        *top = check_overflow(res, x, y).ok()?;
                    }
                }
                ValueOp::DivConst(rhs) => {
                    let top = stack[sp - 1].as_mut()?;
                    let (x, y) = (top.canonical, rhs.canonical);
                    if rhs.unit.is_plain_number() && !top.unit.is_affine() {
                        let r = x / y;
                        if y != 0.0 && r.is_infinite() && x.is_finite() && y.is_finite() {
                            return None;
                        }
                        top.canonical = r;
                    } else {
                        let res = (&*top / rhs).ok()?;
                        *top = if y == 0.0 {
                            res
                        } else {
                            check_overflow(res, x, y).ok()?
                        };
                    }
                }
                ValueOp::Pow => {
                    sp -= 1;
                    let r = stack[sp].take()?;
                    if r.canonical.abs() > max_exp {
                        return None;
                    }
                    let l = stack[sp - 1].take()?;
                    stack[sp - 1] = Some(pow(l, r).ok()?);
                }
                ValueOp::Unary(uop) => {
                    let v = stack[sp - 1].take()?;
                    stack[sp - 1] = Some(uop.apply(v).ok()?);
                }
                ValueOp::ConvertToUnit {
                    target,
                    lhs_has_unit,
                } => {
                    let top = stack[sp - 1].as_mut()?;
                    if *lhs_has_unit
                        && !top.unit.is_compatible_with(target)
                        && top.unit.is_dimensionless()
                    {
                        return None;
                    }
                    *top = top.convert_to(Arc::clone(target)).ok()?;
                }
                ValueOp::CallScalar { .. } => unreachable!(),
            }
        }

        debug_assert_eq!(sp, 1);
        stack[0].take()
    }

    fn run_with_stack(
        &self,
        stack: &mut Vec<Value>,
        variables: Option<&HashMap<String, EvalResult>>,
        config: EvalSettings<'_>,
    ) -> Option<Value> {
        let snap = config.snap_cancellation;
        let strict = config.strict_dimensions;
        let max_exp = config.max_exponent;

        for op in &self.ops {
            match op {
                ValueOp::PushConst(v) => stack.push(v.clone()),
                ValueOp::LoadVar(idx) => {
                    let name = &*self.vars[*idx as usize];
                    let val = if let Some(res) = variables.and_then(|vars| vars.get(name)) {
                        #[allow(irrefutable_let_patterns)]
            let EvalResult::Scalar(v) = res else {
                            return None;
                        };
                        v.clone()
                    } else if let Some(EvalResult::Scalar(v)) = get_standard_constant(name) {
                        v
                    } else {
                        return None;
                    };
                    stack.push(val);
                }
                ValueOp::Add => {
                    let r = stack.pop()?;
                    let l = stack.pop()?;
                    if strict
                        && l.unit.is_dimensionless() != r.unit.is_dimensionless()
                        && !r.unit.is_percent()
                    {
                        return None;
                    }
                    let (x, y) = (l.canonical, r.canonical);
                    let res = check_overflow(l.add_owned(r, snap).ok()?, x, y).ok()?;
                    stack.push(res);
                }
                ValueOp::Sub => {
                    let r = stack.pop()?;
                    let l = stack.pop()?;
                    if strict
                        && l.unit.is_dimensionless() != r.unit.is_dimensionless()
                        && !r.unit.is_percent()
                    {
                        return None;
                    }
                    let (x, y) = (l.canonical, r.canonical);
                    let res = check_overflow(l.sub_owned(r, snap).ok()?, x, y).ok()?;
                    stack.push(res);
                }
                ValueOp::Mul => {
                    let r = stack.pop()?;
                    let l = stack.pop()?;
                    let (x, y) = (l.canonical, r.canonical);
                    let res = check_overflow(l.mul_owned(r).ok()?, x, y).ok()?;
                    stack.push(res);
                }
                ValueOp::Div => {
                    let r = stack.pop()?;
                    let l = stack.pop()?;
                    let (x, y) = (l.canonical, r.canonical);
                    let res = l.div_owned(r).ok()?;
                    let res = if y == 0.0 {
                        res
                    } else {
                        check_overflow(res, x, y).ok()?
                    };
                    stack.push(res);
                }
                ValueOp::MulConst(rhs) => {
                    let top = stack.last_mut()?;
                    let (x, y) = (top.canonical, rhs.canonical);
                    if rhs.unit.is_plain_number()
                        && !top.unit.is_affine()
                        && !top.unit.is_percent()
                    {
                        let r = x * y;
                        if r.is_infinite() && x.is_finite() && y.is_finite() {
                            return None;
                        }
                        top.canonical = r;
                    } else {
                        let res = (&*top * rhs).ok()?;
                        *top = check_overflow(res, x, y).ok()?;
                    }
                }
                ValueOp::DivConst(rhs) => {
                    let top = stack.last_mut()?;
                    let (x, y) = (top.canonical, rhs.canonical);
                    if rhs.unit.is_plain_number() && !top.unit.is_affine() {
                        let r = x / y;
                        if y != 0.0 && r.is_infinite() && x.is_finite() && y.is_finite() {
                            return None;
                        }
                        top.canonical = r;
                    } else {
                        let res = (&*top / rhs).ok()?;
                        *top = if y == 0.0 {
                            res
                        } else {
                            check_overflow(res, x, y).ok()?
                        };
                    }
                }
                ValueOp::Pow => {
                    let r = stack.pop()?;
                    if r.canonical.abs() > max_exp {
                        return None;
                    }
                    let l = stack.pop()?;
                    let res = pow(l, r).ok()?;
                    stack.push(res);
                }
                ValueOp::Unary(uop) => {
                    let v = stack.pop()?;
                    stack.push(uop.apply(v).ok()?);
                }
                ValueOp::ConvertToUnit {
                    target,
                    lhs_has_unit,
                } => {
                    let top = stack.last_mut()?;
                    if *lhs_has_unit
                        && !top.unit.is_compatible_with(target)
                        && top.unit.is_dimensionless()
                    {
                        return None;
                    }
                    *top = top.convert_to(Arc::clone(target)).ok()?;
                }
                ValueOp::CallScalar { func, argc } => {
                    let base = stack.len().checked_sub(*argc as usize)?;
                    let res = func(&stack[base..]).ok()?;
                    stack.truncate(base);
                    stack.push(res);
                }
            }
        }

        debug_assert_eq!(stack.len(), 1);
        stack.pop()
    }
}
