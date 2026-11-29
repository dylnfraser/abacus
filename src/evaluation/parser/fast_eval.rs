//! Direct one-shot evaluation fast path for simple arithmetic and unit expressions.
//!
//! Runs directly on the lexed token slice without materializing an [`super::ast::Ast`],
//! falling back transparently to [`super::pratt::Parser`] + [`super::eval::Evaluator`] on any
//! unsupported construct, syntax error, runtime error, or edge case so diagnostics, spans, and
//! unit notes stay bit-for-bit identical.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use crate::{
    Token, TokenRegistry, UnitRegistry, Value,
    evaluation::{
        parser::config::EvalSettings,
        tokenizer::registry::{
            binary::arithmetic::{OpKind, builtin_op_ref, pow, real_powf},
            constants::get_standard_constant,
        },
    },
    units::{eval_result::EvalResult, value::snap_cancellation_if},
};

const F64_STACK_CAP: usize = 32;
const VAL_STACK_CAP: usize = 24;

// Operator codes for the inline shunting-yard stack.
const OP_LPAREN: u8 = 0;
const OP_ADD: u8 = 1;
const OP_SUB: u8 = 2;
const OP_MUL: u8 = 3;
const OP_DIV: u8 = 4;
const OP_UNARY_NEG: u8 = 5;
const OP_POW: u8 = 6;

/// Precedence matching [`super::pratt::Parser`]:
/// `+`/`-` (1, left) < `*`/`/` (2, left) < unary `-` (3, prefix) < `^` (4, right).
/// Thus `-2^2 == -(2^2) == -4`, `2^-3 == 2^(-3)`, and `2^3^2 == 2^(3^2)`.
#[inline(always)]
const fn op_prec(op: u8) -> u8 {
    match op {
        OP_ADD | OP_SUB => 1,
        OP_MUL | OP_DIV => 2,
        OP_UNARY_NEG => 3,
        OP_POW => 4,
        _ => 0,
    }
}

/// Checks in O(1) whether `token_registry` uses the unmodified standard `+`, `-`, `*`, `/`, `^`
/// binary operators and unary `-`.
#[inline]
fn is_standard_arithmetic(token_registry: &TokenRegistry) -> bool {
    static STD_PTRS: OnceLock<(usize, usize)> = OnceLock::new();
    let &(std_bin, std_unary) = STD_PTRS.get_or_init(|| {
        let std = TokenRegistry::standard();
        (
            Arc::as_ptr(&std.binary_operators) as usize,
            Arc::as_ptr(&std.unary_operators) as usize,
        )
    });
    if Arc::as_ptr(&token_registry.binary_operators) as usize == std_bin
        && Arc::as_ptr(&token_registry.unary_operators) as usize == std_unary
    {
        return true;
    }

    const BIN_OPS: [(&str, OpKind); 5] = [
        ("+", OpKind::Add),
        ("-", OpKind::Sub),
        ("*", OpKind::Mul),
        ("/", OpKind::Div),
        ("^", OpKind::Pow),
    ];
    for (alias, expected) in BIN_OPS {
        let Some(op) = token_registry.binary_operators.get(alias) else {
            return false;
        };
        if !matches!(builtin_op_ref(op), Some((k, _)) if k == expected) {
            return false;
        }
    }
    token_registry
        .unary_operators
        .get("-")
        .is_some_and(TokenRegistry::is_standard_unary)
}

/// Attempts to evaluate `tokens` directly without building an AST.
///
/// Returns `Some((result, explicit_conversion))` on success, or `None` to fall back
/// transparently to `Parser` + `Evaluator`.
pub(crate) fn try_fast_eval(
    tokens: &[Token<'_>],
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    config: EvalSettings<'_>,
) -> Option<(EvalResult, bool)> {
    if tokens.is_empty()
        || config.strict_dimensions
        || tokens.len() >= config.max_recursion_depth
        || !is_standard_arithmetic(token_registry)
    {
        return None;
    }

    match try_eval_f64(
        tokens,
        variables,
        config.max_exponent,
        config.snap_cancellation,
    ) {
        Tier1::Done(res) => Some((EvalResult::Scalar(Value::dimensionless(res)), false)),
        Tier1::NeedUnits => try_eval_units(
            tokens,
            unit_registry,
            variables,
            config.max_exponent,
            config.snap_cancellation,
        ),
        Tier1::Bail => None,
    }
}

// ============================================================================
// Tier 1: Pure f64 stack-only fast path (zero Value / Arc<Unit> operations)
// ============================================================================

enum Tier1 {
    Done(f64),
    NeedUnits,
    Bail,
}

#[inline]
fn apply_f64_op(
    op: u8,
    vals: &mut [f64; F64_STACK_CAP],
    vsp: &mut usize,
    max_exp: f64,
    snap: bool,
) -> bool {
    if op == OP_UNARY_NEG {
        if *vsp == 0 {
            return false;
        }
        vals[*vsp - 1] = -vals[*vsp - 1];
        return true;
    }
    if *vsp < 2 {
        return false;
    }
    *vsp -= 1;
    let b = vals[*vsp];
    let a = vals[*vsp - 1];
    let res = match op {
        OP_ADD => snap_cancellation_if(snap, a + b, a, b),
        OP_SUB => snap_cancellation_if(snap, a - b, a, b),
        OP_MUL => a * b,
        OP_DIV => {
            if b == 0.0 {
                return false;
            }
            a / b
        }
        OP_POW => {
            if b.abs() > max_exp || (a < 0.0 && b.fract() != 0.0) {
                return false;
            }
            real_powf(a, b)
        }
        _ => return false,
    };
    if !res.is_finite() {
        return false;
    }
    vals[*vsp - 1] = res;
    true
}

fn try_eval_f64(
    tokens: &[Token<'_>],
    variables: Option<&HashMap<String, EvalResult>>,
    max_exp: f64,
    snap: bool,
) -> Tier1 {
    let mut vals = [0.0_f64; F64_STACK_CAP];
    let mut ops = [0u8; F64_STACK_CAP];
    let mut vsp = 0usize;
    let mut osp = 0usize;
    let mut expect_operand = true;

    for tok in tokens {
        match tok {
            Token::Float(n) => {
                if !expect_operand || vsp >= F64_STACK_CAP {
                    return Tier1::Bail;
                }
                vals[vsp] = *n;
                vsp += 1;
                expect_operand = false;
            }
            Token::Ident(name) => {
                if !expect_operand || vsp >= F64_STACK_CAP {
                    return Tier1::Bail;
                }
                let num = if let Some(val) = variables.and_then(|vars| vars.get(*name)) {
                    #[allow(irrefutable_let_patterns)]
                    let EvalResult::Scalar(v) = val else {
                        return Tier1::Bail;
                    };
                    if !v.unit.is_plain_number() {
                        return Tier1::NeedUnits;
                    }
                    v.canonical
                } else if let Some(EvalResult::Scalar(v)) = get_standard_constant(name) {
                    if !v.unit.is_plain_number() {
                        return Tier1::NeedUnits;
                    }
                    v.canonical
                } else {
                    return Tier1::Bail;
                };
                vals[vsp] = num;
                vsp += 1;
                expect_operand = false;
            }
            Token::OpenParen => {
                if !expect_operand || osp >= F64_STACK_CAP {
                    return Tier1::Bail;
                }
                ops[osp] = OP_LPAREN;
                osp += 1;
            }
            Token::CloseParen => {
                if expect_operand {
                    return Tier1::Bail;
                }
                let mut found_lparen = false;
                while osp > 0 {
                    osp -= 1;
                    let top = ops[osp];
                    if top == OP_LPAREN {
                        found_lparen = true;
                        break;
                    }
                    if !apply_f64_op(top, &mut vals, &mut vsp, max_exp, snap) {
                        return Tier1::Bail;
                    }
                }
                if !found_lparen {
                    return Tier1::Bail;
                }
            }
            Token::BinaryOp(sym) => {
                if expect_operand {
                    match *sym {
                        "-" => {
                            if osp >= F64_STACK_CAP {
                                return Tier1::Bail;
                            }
                            ops[osp] = OP_UNARY_NEG;
                            osp += 1;
                        }
                        "+" => {}
                        _ => return Tier1::Bail,
                    }
                } else {
                    let (op, prec, right_assoc) = match *sym {
                        "+" => (OP_ADD, 1, false),
                        "-" => (OP_SUB, 1, false),
                        "*" => (OP_MUL, 2, false),
                        "/" => (OP_DIV, 2, false),
                        "^" => (OP_POW, 4, true),
                        _ => return Tier1::Bail,
                    };
                    while osp > 0 {
                        let top = ops[osp - 1];
                        if top == OP_LPAREN {
                            break;
                        }
                        let top_prec = op_prec(top);
                        if right_assoc {
                            if top_prec <= prec {
                                break;
                            }
                        } else if top_prec < prec {
                            break;
                        }
                        osp -= 1;
                        if !apply_f64_op(top, &mut vals, &mut vsp, max_exp, snap) {
                            return Tier1::Bail;
                        }
                    }
                    if osp >= F64_STACK_CAP {
                        return Tier1::Bail;
                    }
                    ops[osp] = op;
                    osp += 1;
                    expect_operand = true;
                }
            }
            Token::Val(_) | Token::Unit(_) | Token::ConversionOp => return Tier1::NeedUnits,
            _ => return Tier1::Bail,
        }
    }

    if expect_operand {
        return Tier1::Bail;
    }
    while osp > 0 {
        osp -= 1;
        let top = ops[osp];
        if top == OP_LPAREN {
            return Tier1::Bail;
        }
        if !apply_f64_op(top, &mut vals, &mut vsp, max_exp, snap) {
            return Tier1::Bail;
        }
    }
    if vsp != 1 {
        return Tier1::Bail;
    }
    Tier1::Done(vals[0])
}

// ============================================================================
// Tier 2: Unit-aware stack-only fast path (zero heap allocations)
// ============================================================================

/// Fixed-capacity stack of `Value`s backed by `MaybeUninit`, avoiding zero-initializing
/// and drop-checking all 24 `Option<Value>` slots on every unit expression.
struct ValStack {
    buf: [std::mem::MaybeUninit<Value>; VAL_STACK_CAP],
    len: usize,
}

impl ValStack {
    #[inline]
    fn new() -> Self {
        Self {
            buf: [const { std::mem::MaybeUninit::uninit() }; VAL_STACK_CAP],
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, val: Value) -> bool {
        if self.len >= VAL_STACK_CAP {
            return false;
        }
        self.buf[self.len].write(val);
        self.len += 1;
        true
    }

    #[inline]
    fn pop(&mut self) -> Option<Value> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // SAFETY: `buf[self.len]` was initialized before `self.len` was decremented.
        Some(unsafe { self.buf[self.len].assume_init_read() })
    }

    #[inline]
    fn last_mut(&mut self) -> Option<&mut Value> {
        if self.len == 0 {
            return None;
        }
        // SAFETY: `buf[self.len - 1]` is initialized.
        Some(unsafe { self.buf[self.len - 1].assume_init_mut() })
    }
}

impl Drop for ValStack {
    fn drop(&mut self) {
        for slot in &mut self.buf[..self.len] {
            // SAFETY: `buf[..self.len]` are initialized.
            unsafe { slot.assume_init_drop() };
        }
    }
}

#[inline]
fn apply_val_op(op: u8, vals: &mut ValStack, max_exp: f64, snap: bool) -> bool {
    if op == OP_UNARY_NEG {
        let Some(v) = vals.last_mut() else {
            return false;
        };
        if v.unit.is_affine() {
            return false;
        }
        v.canonical = -v.canonical;
        return true;
    }
    if vals.len < 2 {
        return false;
    }
    let Some(r) = vals.pop() else {
        return false;
    };
    let Some(l) = vals.pop() else {
        return false;
    };

    if l.unit.is_percent() || r.unit.is_percent() || l.unit.is_affine() || r.unit.is_affine() {
        return false;
    }

    let res = match op {
        OP_ADD | OP_SUB => {
            if !l.unit.is_dimensionless()
                && !r.unit.is_dimensionless()
                && !l.unit.is_compatible_with(&r.unit)
            {
                return false;
            }
            let out = if op == OP_ADD {
                l.add_owned(r, snap)
            } else {
                l.sub_owned(r, snap)
            };
            let Ok(v) = out else {
                return false;
            };
            v
        }
        OP_MUL => {
            let Ok(v) = l.mul_owned(r) else {
                return false;
            };
            v
        }
        OP_DIV => {
            if r.canonical == 0.0 {
                return false;
            }
            let Ok(v) = l.div_owned(r) else {
                return false;
            };
            v
        }
        OP_POW => {
            if !r.unit.is_dimensionless()
                || r.canonical.abs() > max_exp
                || (l.canonical < 0.0 && r.canonical.fract() != 0.0)
            {
                return false;
            }
            let Ok(v) = pow(l, r) else {
                return false;
            };
            v
        }
        _ => return false,
    };

    if !res.canonical.is_finite() {
        return false;
    }
    vals.push(res)
}

fn try_eval_units(
    tokens: &[Token<'_>],
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    max_exp: f64,
    snap: bool,
) -> Option<(EvalResult, bool)> {
    // Optional trailing `in`/`to`/`as <single unit>`.
    let (expr_tokens, conv_target) = if tokens.len() >= 3
        && matches!(tokens[tokens.len() - 2], Token::ConversionOp)
        && let Token::Unit(sym) = tokens[tokens.len() - 1]
    {
        (&tokens[..tokens.len() - 2], Some(sym))
    } else {
        (tokens, None)
    };

    let mut vals = ValStack::new();
    let mut ops = [0u8; VAL_STACK_CAP];
    let mut osp = 0usize;
    let mut expect_operand = true;
    let mut lhs_has_unit = false;

    for tok in expr_tokens {
        match tok {
            Token::Float(n) => {
                if !expect_operand || !vals.push(Value::dimensionless(*n)) {
                    return None;
                }
                expect_operand = false;
            }
            Token::Val(v) => {
                if !expect_operand {
                    return None;
                }
                if !v.unit.is_plain_number() {
                    lhs_has_unit = true;
                }
                if !vals.push(v.clone()) {
                    return None;
                }
                expect_operand = false;
            }
            Token::Unit(sym) => {
                if !expect_operand {
                    return None;
                }
                let unit = unit_registry.unit(sym).ok()?;
                lhs_has_unit = true;
                if !vals.push(Value::new(1.0, unit)) {
                    return None;
                }
                expect_operand = false;
            }
            Token::Ident(name) => {
                if !expect_operand {
                    return None;
                }
                let val = if let Some(res) = variables.and_then(|vars| vars.get(*name)) {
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
                if !vals.push(val) {
                    return None;
                }
                expect_operand = false;
            }
            Token::OpenParen => {
                if !expect_operand || osp >= VAL_STACK_CAP {
                    return None;
                }
                ops[osp] = OP_LPAREN;
                osp += 1;
            }
            Token::CloseParen => {
                if expect_operand {
                    return None;
                }
                let mut found_lparen = false;
                while osp > 0 {
                    osp -= 1;
                    let top = ops[osp];
                    if top == OP_LPAREN {
                        found_lparen = true;
                        break;
                    }
                    if !apply_val_op(top, &mut vals, max_exp, snap) {
                        return None;
                    }
                }
                if !found_lparen {
                    return None;
                }
            }
            Token::BinaryOp(sym) => {
                if expect_operand {
                    match *sym {
                        "-" => {
                            if osp >= VAL_STACK_CAP {
                                return None;
                            }
                            ops[osp] = OP_UNARY_NEG;
                            osp += 1;
                        }
                        "+" => {}
                        _ => return None,
                    }
                } else {
                    let (op, prec, right_assoc) = match *sym {
                        "+" => (OP_ADD, 1, false),
                        "-" => (OP_SUB, 1, false),
                        "*" => (OP_MUL, 2, false),
                        "/" => (OP_DIV, 2, false),
                        "^" => (OP_POW, 4, true),
                        _ => return None,
                    };
                    while osp > 0 {
                        let top = ops[osp - 1];
                        if top == OP_LPAREN {
                            break;
                        }
                        let top_prec = op_prec(top);
                        if right_assoc {
                            if top_prec <= prec {
                                break;
                            }
                        } else if top_prec < prec {
                            break;
                        }
                        osp -= 1;
                        if !apply_val_op(top, &mut vals, max_exp, snap) {
                            return None;
                        }
                    }
                    if osp >= VAL_STACK_CAP {
                        return None;
                    }
                    ops[osp] = op;
                    osp += 1;
                    expect_operand = true;
                }
            }
            _ => return None,
        }
    }

    if expect_operand {
        return None;
    }
    while osp > 0 {
        osp -= 1;
        let top = ops[osp];
        if top == OP_LPAREN {
            return None;
        }
        if !apply_val_op(top, &mut vals, max_exp, snap) {
            return None;
        }
    }
    if vals.len != 1 {
        return None;
    }
    let mut val = vals.pop()?;

    if let Some(target_sym) = conv_target {
        let target_unit = unit_registry.unit(target_sym).ok()?;
        if lhs_has_unit && !val.unit.is_compatible_with(&target_unit) && val.unit.is_dimensionless()
        {
            return None;
        }
        val = val.convert_to(target_unit).ok()?;
        if !val.canonical.is_finite() {
            return None;
        }
        return Some((EvalResult::Scalar(val), true));
    }

    Some((EvalResult::Scalar(val), false))
}
