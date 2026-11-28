//! Evaluates the syntax tree built by [`super::Parser`].

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

#[cfg(feature = "date")]
use crate::Date;
#[cfg(feature = "date")]
use crate::evaluation::parser::ast::RelPrefix;
#[cfg(feature = "intervals")]
use crate::units::interval::{Interval, IntervalStyle};
use crate::{
    AbacusError, BinaryOp, UnitRegistry,
    evaluation::{
        parser::{
            ast::{
                After, Arg, Ast, At, Convert, Kind, LedKind, Located, NodeId, Slice, Target,
                UnitsNote,
            },
            config::EvalSettings,
            pratt::{STACK_BUDGET_BYTES, stack_position},
            range::RangeSeq,
        },
        tokenizer::registry::{
            binary::arithmetic::{OpKind, check_overflow, pow},
            constants::get_standard_constant,
            function::operators::{FunctionContext, FunctionTarget},
        },
    },
    units::{
        dimensions::Dimensions,
        eval_result::EvalResult,
        unit::{Unit, UnitExpr},
        value::Value,
    },
};

/// Cached `"+%"` unit for percentage-change results (zero per-call `Arc` allocation).
fn percent_change_unit() -> Arc<Unit> {
    static UNIT: OnceLock<Arc<Unit>> = OnceLock::new();
    Arc::clone(UNIT.get_or_init(|| {
        Arc::new(Unit {
            scalar: 0.01,
            offset: 0.0,
            dimensions: Dimensions::DIMENSIONLESS,
            display: UnitExpr::single("+%"),
        })
    }))
}

/// Walks a syntax tree, producing its value.
pub(crate) struct Evaluator<'a> {
    ast: &'a Ast,
    units: &'a UnitRegistry,
    variables: Option<&'a HashMap<String, EvalResult>>,
    config: EvalSettings<'a>,
    /// The reference "now", resolved lazily at most once per evaluation.
    #[cfg(feature = "date")]
    now: Option<Date>,
    /// Values expanded from `a..b` ranges in function arguments so far.
    range_elements: usize,
    /// Recursion depth (stack budget is checked every 8th level).
    depth: usize,
    /// Stack position at the outermost `eval` call (0 until evaluation starts).
    stack_base: usize,
}

impl<'a> Evaluator<'a> {
    pub(crate) fn new(
        ast: &'a Ast,
        units: &'a UnitRegistry,
        variables: Option<&'a HashMap<String, EvalResult>>,
        config: EvalSettings<'a>,
        #[cfg(feature = "date")] lexed_now: Option<Date>,
    ) -> Self {
        Self {
            ast,
            units,
            variables,
            config,
            #[cfg(feature = "date")]
            now: lexed_now,
            range_elements: 0,
            depth: 0,
            stack_base: 0,
        }
    }

    #[cfg(feature = "date")]
    fn now(&mut self) -> &Date {
        let anchor = self.config.anchor_date;
        let tz = self.config.default_timezone;
        self.now
            .get_or_insert_with(|| Date::reference_now(anchor, tz))
    }

    #[cfg(feature = "date")]
    fn weekend(&self) -> crate::WeekendDays {
        self.config.weekend
    }

    /// Evaluates `node`, attaching its span to errors that don't have a more precise one.
    pub(crate) fn eval(&mut self, id: NodeId) -> Result<EvalResult, Located> {
        let kind = self.ast.kind(id);
        // Leaves cannot recurse, so they skip stack checks and span lookups on the success path.
        match kind {
            Kind::Number(n) => return Ok(EvalResult::Scalar(Value::dimensionless(*n))),
            Kind::Value(v) => return Ok(EvalResult::Scalar(v.clone())),
            Kind::Unit(unit) => return Ok(EvalResult::Scalar(Value::new(1.0, Arc::clone(unit)))),
            Kind::Ident(name) => {
                if let Some(val) = self.variables.and_then(|vars| vars.get(&**name)) {
                    return Ok(val.clone());
                }
                if let Some(val) = get_standard_constant(name) {
                    return Ok(val);
                }
                return Err(Located::from_error_at(
                    AbacusError::UndefinedVariable(name.to_string()),
                    self.span(id),
                ));
            }
            #[cfg(feature = "date")]
            Kind::Date(d) => {
                let mut d = (**d).clone();
                if d.timezone.is_none()
                    && let Some(tz) = self.config.default_timezone
                {
                    d.timezone = Some(tz.clone());
                }
                return Ok(EvalResult::Date(d));
            }
            _ => {}
        }
        if self.depth == 0 {
            self.stack_base = stack_position();
        } else if self.depth & 7 == 0
            && self.stack_base.abs_diff(stack_position()) > STACK_BUDGET_BYTES
        {
            return Err(AbacusError::RecursionLimitExceeded).at(self.span(id));
        }
        self.depth += 1;
        let res = self.eval_kind(kind);
        self.depth -= 1;
        res.at(self.span(id))
    }

    #[inline]
    fn span(&self, id: NodeId) -> crate::Span {
        self.ast.span(id)
    }

    #[cfg(feature = "intervals")]
    fn make_interval(
        &mut self,
        lo_res: EvalResult,
        hi_node: NodeId,
        default_style: IntervalStyle,
        msg: &'static str,
    ) -> Result<EvalResult, Located> {
        let endpoint = |res: EvalResult| {
            res.into_scalar()
                .map_err(|_| AbacusError::UnexpectedToken(msg.to_string()))
        };
        let lo_val = endpoint(lo_res)?;
        let hi_val = endpoint(self.eval(hi_node)?).at(self.span(hi_node))?;
        self.check_strict_endpoints(&lo_val, &hi_val)?;
        let style = self.config.default_interval_style.unwrap_or(default_style);
        Ok(EvalResult::Interval(Interval::new_with_style(
            lo_val, hi_val, style,
        )?))
    }

    fn eval_kind(&mut self, kind: &'a Kind) -> Result<EvalResult, Located> {
        Ok(match kind {
            Kind::Value(_) | Kind::Number(_) | Kind::Unit(_) | Kind::Ident(_) => {
                unreachable!("leaves handled in eval()")
            }
            #[cfg(feature = "date")]
            Kind::Date(_) => unreachable!("leaves handled in eval()"),
            #[cfg(feature = "intervals")]
            Kind::Interval { lo, hi } => {
                let lo_res = self.eval(*lo)?;
                let res = self.make_interval(
                    lo_res,
                    *hi,
                    IntervalStyle::Bracket,
                    "interval endpoints must be scalar values",
                );
                res.at(self.span(*lo))?
            }
            Kind::Prefix { op, operand } => self.eval(*operand)?.apply_unary(op)?,
            Kind::Call { func, args } => self.eval_call(func, *args)?,
            Kind::PercentChange { from, to } => {
                let start = self.eval(*from)?.into_scalar().at(self.span(*from))?;
                let end = self.eval(*to)?.into_scalar().at(self.span(*to))?;
                if start.unit.is_affine() || end.unit.is_affine() {
                    return Err(
                        AbacusError::AffineUnitOperation("compute percentage change").into(),
                    );
                }
                if !start.unit.is_compatible_with(&end.unit) {
                    return Err(AbacusError::IncompatibleDimensions.into());
                }
                if start.canonical == 0.0 {
                    return Err(AbacusError::EvaluationError(
                        "division by zero in percentage change".to_string(),
                    )
                    .into());
                }
                let change = (end.canonical - start.canonical) / start.canonical;
                let res = Value {
                    canonical: change,
                    unit: percent_change_unit(),
                };
                EvalResult::Scalar(check_overflow(res, start.canonical, end.canonical)?)
            }
            #[cfg(feature = "date")]
            Kind::RelPrefix { op, operand } => self.eval_rel_prefix(*op, *operand)?,
            Kind::Chain { head, ops } => {
                let mut acc = self.eval(*head)?;
                let leds = self.ast.leds(*ops);
                for (i, led) in leds.iter().enumerate() {
                    acc = match self.apply_led(acc, led) {
                        Ok(v) => v,
                        Err(e) => return Err(e.attach_span(self.ast.led_span(*ops, i))),
                    };
                }
                acc
            }
        })
    }

    #[cfg(feature = "intervals")]
    fn check_strict_endpoints(&self, lo: &Value, hi: &Value) -> Result<(), Located> {
        if self.config.strict_dimensions && lo.unit.is_dimensionless() != hi.unit.is_dimensionless()
        {
            return Err(AbacusError::IncompatibleDimensions.into());
        }
        Ok(())
    }

    // Prefix forms

    #[cfg(feature = "date")]
    fn eval_rel_prefix(&mut self, op: RelPrefix, operand: NodeId) -> Result<EvalResult, Located> {
        let rhs = self.eval(operand)?;
        if op == RelPrefix::Until {
            let EvalResult::Date(target) = rhs else {
                return Err(AbacusError::EvaluationError(
                    "expected a date after 'until'".to_string(),
                ))
                .at(self.span(operand));
            };
            let days = target.to_epoch_days() - self.now().to_epoch_days();
            let day = self.units.unit("d")?;
            return Ok(EvalResult::Scalar(Value::new(days as f64, day)));
        }
        Ok(match rhs {
            EvalResult::Scalar(v) if v.unit.dimensions == Dimensions::TIME => {
                let sign = if op == RelPrefix::Backward { -1 } else { 1 };
                let weekend = self.weekend();
                EvalResult::Date(self.now().apply_time_value_with(&v, sign, weekend)?)
            }
            other => other,
        })
    }

    // Function calls

    fn eval_scalar_node(&mut self, node: NodeId) -> Result<Value, Located> {
        #[allow(unused_variables)]
        let span = self.span(node);
        match self.eval(node)? {
            EvalResult::Scalar(v) => Ok(v),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(_) => Err(AbacusError::IntervalInFunction).at(span),
            #[cfg(feature = "date")]
            EvalResult::Date(_) => Err(AbacusError::IncompatibleFunctionArguments).at(span),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(_) => Err(AbacusError::IncompatibleFunctionArguments).at(span),
        }
    }

    fn eval_range_arg(
        &mut self,
        start: NodeId,
        end: NodeId,
        step: Option<NodeId>,
    ) -> Result<RangeSeq, Located> {
        let start_val = self.eval_scalar_node(start)?;
        let end_val = self.eval_scalar_node(end)?;
        let step_val = match step {
            Some(s) => Some(self.eval_scalar_node(s)?),
            None => None,
        };
        let seq = RangeSeq::new(start_val, end_val, step_val).at(self.span(start))?;
        // The element limit applies to the whole evaluation, not to each range, so
        // `sum(1..99999, 1..99999, ...)` cannot exhaust memory.
        self.range_elements = self.range_elements.saturating_add(seq.count);
        if self.range_elements > RangeSeq::MAX_RANGE_ELEMENTS {
            return Err(AbacusError::IncompatibleFunctionArguments).at(self.span(start));
        }
        Ok(seq)
    }

    fn eval_call(&mut self, func: &crate::FunctionOp, args: Slice) -> Result<EvalResult, Located> {
        let args = self.ast.args(args);
        let ctx = FunctionContext::new(self.units).with_angle_mode(self.config.angle_mode);
        #[cfg(feature = "date")]
        let ctx = ctx
            .with_weekend(self.config.weekend)
            .with_default_timezone(self.config.default_timezone);

        let has_range = args.iter().any(|a| matches!(a, Arg::Range { .. }));
        #[cfg_attr(not(feature = "date"), allow(unused_mut))]
        let mut res = if matches!(
            func.func,
            FunctionTarget::Scalar(_) | FunctionTarget::EvalResult(_)
        ) {
            // Scalar-argument functions: zero heap allocation for 0..=8 non-range args, and a
            // single pre-reserved `Vec<Value>` (16 B/elem instead of 64 B `EvalResult`) for ranges.
            if !has_range && args.len() <= 8 {
                let expr_id = |arg: &Arg| match *arg {
                    Arg::Expr(id) => id,
                    Arg::Range { .. } => unreachable!(),
                };
                match args {
                    [] => func.apply_scalars(&ctx, &[])?,
                    [a] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        func.apply_scalars(&ctx, &[v0])?
                    }
                    [a, b] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        func.apply_scalars(&ctx, &[v0, v1])?
                    }
                    [a, b, c] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2])?
                    }
                    [a, b, c, d] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        let v3 = self.eval_scalar_node(expr_id(d))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2, v3])?
                    }
                    [a, b, c, d, e] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        let v3 = self.eval_scalar_node(expr_id(d))?;
                        let v4 = self.eval_scalar_node(expr_id(e))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2, v3, v4])?
                    }
                    [a, b, c, d, e, f] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        let v3 = self.eval_scalar_node(expr_id(d))?;
                        let v4 = self.eval_scalar_node(expr_id(e))?;
                        let v5 = self.eval_scalar_node(expr_id(f))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2, v3, v4, v5])?
                    }
                    [a, b, c, d, e, f, g] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        let v3 = self.eval_scalar_node(expr_id(d))?;
                        let v4 = self.eval_scalar_node(expr_id(e))?;
                        let v5 = self.eval_scalar_node(expr_id(f))?;
                        let v6 = self.eval_scalar_node(expr_id(g))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2, v3, v4, v5, v6])?
                    }
                    [a, b, c, d, e, f, g, h] => {
                        let v0 = self.eval_scalar_node(expr_id(a))?;
                        let v1 = self.eval_scalar_node(expr_id(b))?;
                        let v2 = self.eval_scalar_node(expr_id(c))?;
                        let v3 = self.eval_scalar_node(expr_id(d))?;
                        let v4 = self.eval_scalar_node(expr_id(e))?;
                        let v5 = self.eval_scalar_node(expr_id(f))?;
                        let v6 = self.eval_scalar_node(expr_id(g))?;
                        let v7 = self.eval_scalar_node(expr_id(h))?;
                        func.apply_scalars(&ctx, &[v0, v1, v2, v3, v4, v5, v6, v7])?
                    }
                    _ => unreachable!(),
                }
            } else {
                let mut vals = Vec::with_capacity(args.len());
                for arg in args {
                    match *arg {
                        Arg::Expr(node) => vals.push(self.eval_scalar_node(node)?),
                        Arg::Range { start, end, step } => {
                            let seq = self.eval_range_arg(start, end, step)?;
                            vals.reserve(seq.count);
                            vals.extend(seq.iter());
                        }
                    }
                }
                func.apply_scalars(&ctx, &vals)?
            }
        } else if !has_range && args.len() <= 4 {
            let expr_id = |arg: &Arg| match *arg {
                Arg::Expr(id) => id,
                Arg::Range { .. } => unreachable!(),
            };
            match args {
                [] => func.apply_with(&ctx, &[])?,
                [a] => {
                    let r0 = self.eval(expr_id(a))?;
                    func.apply_with(&ctx, &[r0])?
                }
                [a, b] => {
                    let r0 = self.eval(expr_id(a))?;
                    let r1 = self.eval(expr_id(b))?;
                    func.apply_with(&ctx, &[r0, r1])?
                }
                [a, b, c] => {
                    let r0 = self.eval(expr_id(a))?;
                    let r1 = self.eval(expr_id(b))?;
                    let r2 = self.eval(expr_id(c))?;
                    func.apply_with(&ctx, &[r0, r1, r2])?
                }
                [a, b, c, d] => {
                    let r0 = self.eval(expr_id(a))?;
                    let r1 = self.eval(expr_id(b))?;
                    let r2 = self.eval(expr_id(c))?;
                    let r3 = self.eval(expr_id(d))?;
                    func.apply_with(&ctx, &[r0, r1, r2, r3])?
                }
                _ => unreachable!(),
            }
        } else {
            let mut raw_args = Vec::with_capacity(args.len());
            for arg in args {
                match *arg {
                    Arg::Expr(node) => raw_args.push(self.eval(node)?),
                    Arg::Range { start, end, step } => {
                        let seq = self.eval_range_arg(start, end, step)?;
                        raw_args.reserve(seq.count);
                        raw_args.extend(seq.iter().map(EvalResult::Scalar));
                    }
                }
            }
            func.apply_with(&ctx, &raw_args)?
        };

        #[cfg(feature = "date")]
        if let EvalResult::Date(ref mut d) = res
            && d.timezone.is_none()
            && let Some(tz) = self.config.default_timezone
        {
            d.timezone = Some(tz.clone());
        }
        Ok(res)
    }

    // Infix and postfix operations

    fn apply_led(&mut self, acc: EvalResult, led: &'a LedKind) -> Result<EvalResult, Located> {
        Ok(match led {
            LedKind::PercentTag(tag) => {
                // A tag is only meaningful after a percentage (`20% off`); `5 off` is an error
                // rather than silently ignoring the word.
                if !acc.as_scalar().is_ok_and(|v| v.unit.is_percent()) {
                    return Err(AbacusError::UnexpectedToken((*tag).to_string()).into());
                }
                acc
            }
            LedKind::Postfix(op) => acc.apply_unary(op)?,
            LedKind::BuiltinBinary { op, kind, rhs } => {
                let rhs_val = self.eval(*rhs)?;
                self.eval_binary(Some(*kind), op, acc, rhs_val)?
            }
            LedKind::Binary { op, rhs } => {
                let rhs_val = self.eval(*rhs)?;
                self.eval_binary(None, op, acc, rhs_val)?
            }
            #[cfg(feature = "intervals")]
            LedKind::Range { hi } => self.make_interval(
                acc,
                *hi,
                IntervalStyle::Range,
                "range endpoints must be scalar values",
            )?,
            LedKind::Convert(idx) => self.eval_conversion(acc, self.ast.convert(*idx))?,
            #[cfg(feature = "date")]
            LedKind::Ago => {
                let val = time_value(acc)?;
                let weekend = self.weekend();
                EvalResult::Date(self.now().apply_time_value_with(&val, -1, weekend)?)
            }
            #[cfg(feature = "date")]
            LedKind::FromNow => {
                let val = time_value(acc)?;
                let weekend = self.weekend();
                EvalResult::Date(self.now().apply_time_value_with(&val, 1, weekend)?)
            }
            #[cfg(feature = "date")]
            LedKind::Before { date } => {
                let val = time_value(acc)?;
                let reference = self.reference_date(*date)?;
                EvalResult::Date(reference.apply_time_value_with(&val, -1, self.weekend())?)
            }
            LedKind::After(idx) => self.eval_after(acc, self.ast.after(*idx))?,
            #[cfg(feature = "date")]
            LedKind::Until { target } => self.eval_until(acc, *target)?,
            LedKind::Property(prop) => {
                #[cfg(feature = "date")]
                {
                    property(acc, prop, self.weekend())?
                }
                #[cfg(not(feature = "date"))]
                {
                    property(acc, prop)?
                }
            }
        })
    }

    /// The date `node` evaluates to, or now if there is none or it isn't a date.
    #[cfg(feature = "date")]
    fn reference_date(&mut self, node: Option<NodeId>) -> Result<Date, Located> {
        if let Some(node) = node
            && let EvalResult::Date(d) = self.eval(node)?
        {
            return Ok(d);
        }
        Ok(self.now().clone())
    }

    fn eval_binary(
        &self,
        kind: Option<OpKind>,
        op: &BinaryOp,
        lhs: EvalResult,
        rhs: EvalResult,
    ) -> Result<EvalResult, Located> {
        #[cfg(feature = "intervals")]
        let strict_eligible = matches!(lhs, EvalResult::Scalar(_) | EvalResult::Interval(_))
            && matches!(rhs, EvalResult::Scalar(_) | EvalResult::Interval(_));
        #[cfg(not(feature = "intervals"))]
        let strict_eligible =
            matches!(lhs, EvalResult::Scalar(_)) && matches!(rhs, EvalResult::Scalar(_));
        if self.config.strict_dimensions
            && matches!(kind, Some(OpKind::Add | OpKind::Sub))
            && strict_eligible
        {
            let (lu, ru) = (lhs.unit(), rhs.unit());
            if lu.is_dimensionless() != ru.is_dimensionless() && !ru.is_percent() {
                return Err(units_note(AbacusError::IncompatibleDimensions, op, lu, ru));
            }
        }

        // Fast path for built-in scalar arithmetic: moves `lhs`/`rhs` to avoid atomic refcount
        // traffic on `Arc<Unit>` and checks dimension compatibility before moving so errors still
        // carry `UnitsNote` with zero success-path clones.
        if let (Some(kind), EvalResult::Scalar(l), EvalResult::Scalar(r)) = (kind, &lhs, &rhs) {
            let (x, y) = (l.canonical, r.canonical);
            let snap = self.config.snap_cancellation;
            match kind {
                OpKind::Add | OpKind::Sub => {
                    let is_pct_rhs = r.unit.is_percent();
                    if !is_pct_rhs
                        && !l.unit.is_dimensionless()
                        && !r.unit.is_dimensionless()
                        && !l.unit.is_compatible_with(&r.unit)
                    {
                        return Err(units_note(
                            AbacusError::IncompatibleDimensions,
                            op,
                            &l.unit,
                            &r.unit,
                        ));
                    }
                    #[allow(irrefutable_let_patterns)]
                    let (EvalResult::Scalar(l), EvalResult::Scalar(r)) = (lhs, rhs) else {
                        unreachable!()
                    };
                    let result = if kind == OpKind::Add {
                        l.add_owned(r, snap)
                    } else {
                        l.sub_owned(r, snap)
                    }?;
                    return check_overflow(result, x, y)
                        .map(EvalResult::Scalar)
                        .map_err(Located::from);
                }
                OpKind::Mul | OpKind::Div => {
                    #[allow(irrefutable_let_patterns)]
                    let (EvalResult::Scalar(l), EvalResult::Scalar(r)) = (lhs, rhs) else {
                        unreachable!()
                    };
                    let result = if kind == OpKind::Mul {
                        l.mul_owned(r)?
                    } else {
                        l.div_owned(r)?
                    };
                    // Division by zero yields ±∞ by design; only genuine overflow is an error.
                    if kind == OpKind::Div && y == 0.0 {
                        return Ok(EvalResult::Scalar(result));
                    }
                    return check_overflow(result, x, y)
                        .map(EvalResult::Scalar)
                        .map_err(Located::from);
                }
                OpKind::Pow => {
                    if y.abs() > self.config.max_exponent {
                        return Err(AbacusError::ExponentLimitExceeded.into());
                    }
                    if r.unit.is_affine() || !r.unit.is_dimensionless() {
                        return Err(units_note(
                            AbacusError::IncompatibleDimensions,
                            op,
                            &l.unit,
                            &r.unit,
                        ));
                    }
                    #[allow(irrefutable_let_patterns)]
                    let (EvalResult::Scalar(l), EvalResult::Scalar(r)) = (lhs, rhs) else {
                        unreachable!()
                    };
                    return pow(l, r).map(EvalResult::Scalar).map_err(Located::from);
                }
                OpKind::Rem => {}
            }
        }

        if kind == Some(OpKind::Pow) {
            let max = self.config.max_exponent;
            let too_big = match &rhs {
                EvalResult::Scalar(r) => r.canonical.abs() > max,
                #[cfg(feature = "intervals")]
                EvalResult::Interval(i) => i.lo.canonical.abs() > max || i.hi.canonical.abs() > max,
                #[allow(unreachable_patterns)]
                _ => false,
            };
            if too_big {
                return Err(AbacusError::ExponentLimitExceeded.into());
            }
        }

        let note_units = (lhs.unit().clone(), rhs.unit().clone());
        #[cfg(feature = "date")]
        let res = lhs.apply_binary_with_weekend(op, rhs, self.config.weekend);
        #[cfg(not(feature = "date"))]
        let res = lhs.apply_binary(op, rhs);
        res.map_err(|error| units_note(error, op, &note_units.0, &note_units.1))
    }

    // Relative time

    /// `x after y`: date arithmetic when `x` is a duration, otherwise a percentage increase
    /// (`$50 after 15% tax`) or decrease (`$50 after 20% off`).
    fn eval_after(&mut self, acc: EvalResult, after: &After) -> Result<EvalResult, Located> {
        let is_amount = acc
            .as_scalar()
            .is_ok_and(|v| v.unit.dimensions != Dimensions::TIME);
        if is_amount {
            let val = acc.into_scalar()?;
            if val.unit.is_affine() {
                return Err(AbacusError::AffineUnitOperation("scale by percentage").into());
            }
            let Some(rhs) = after.rhs else {
                return Err(AbacusError::UnexpectedEnd.into());
            };
            let pct = self.eval(rhs)?.into_scalar().at(self.span(rhs))?;
            if !pct.unit.is_percent() {
                return Err(AbacusError::IncompatibleDimensions).at(self.span(rhs));
            }
            let tag = after
                .tag
                .map(|(tag, _)| tag)
                .or_else(|| self.ast.last_percent_tag(rhs));
            let factor = if matches!(tag, Some("discount" | "off")) {
                1.0 - pct.canonical
            } else {
                1.0 + pct.canonical
            };
            let x = val.canonical;
            let res = Value {
                canonical: x * factor,
                unit: val.unit,
            };
            return Ok(EvalResult::Scalar(check_overflow(res, x, factor)?));
        }

        #[cfg(feature = "date")]
        {
            let val = time_value(acc)?;
            if let Some((tag, span)) = after.tag {
                return Err(AbacusError::UnexpectedToken(tag.to_string())).at(span);
            }
            let reference = match after.rhs {
                Some(rhs) if after.rhs_is_date => self.reference_date(Some(rhs))?,
                Some(rhs) => {
                    return Err(AbacusError::UnexpectedToken(
                        "expected a date after 'after'".to_string(),
                    ))
                    .at(self.span(rhs));
                }
                None => self.now().clone(),
            };
            Ok(EvalResult::Date(reference.apply_time_value_with(
                &val,
                1,
                self.weekend(),
            )?))
        }
        #[cfg(not(feature = "date"))]
        {
            let _ = (acc, after);
            Err(AbacusError::IncompatibleDimensions.into())
        }
    }

    /// `x until <date>`: the time from now (or from `x`, if it's a date) to the date, in `x`'s
    /// unit.
    #[cfg(feature = "date")]
    fn eval_until(&mut self, acc: EvalResult, target: NodeId) -> Result<EvalResult, Located> {
        let EvalResult::Date(target_date) = self.eval(target)? else {
            return Err(AbacusError::EvaluationError(
                "expected a date after 'until'".to_string(),
            ))
            .at(self.span(target));
        };

        if let EvalResult::Date(from) = acc {
            let days = target_date.to_epoch_days() - from.to_epoch_days();
            let day = self.units.unit("d")?;
            return Ok(EvalResult::Scalar(Value::new(days as f64, day)));
        }

        let val = acc.into_scalar()?;
        if val.unit.dimensions != Dimensions::TIME {
            return Err(AbacusError::IncompatibleDimensions.into());
        }
        let now = self.now().clone();
        if val.unit.is_business_day_unit() {
            let bdays = now.business_days_between_with(&target_date, self.weekend());
            return Ok(EvalResult::Scalar(Value::new(
                bdays as f64,
                Arc::clone(&val.unit),
            )));
        }
        if val.unit.display.is_single("d")
            || val.unit.display.is_single("days")
            || val.unit.display.is_single("day")
        {
            let days = target_date.to_epoch_days() - now.to_epoch_days();
            return Ok(EvalResult::Scalar(Value::new(
                days as f64,
                Arc::clone(&val.unit),
            )));
        }
        let seconds = now.milliseconds_between(&target_date) as f64 / 1000.0;
        let in_seconds = Value::new(seconds, self.units.unit("s")?);
        Ok(EvalResult::Scalar(
            in_seconds.convert_to(Arc::clone(&val.unit))?,
        ))
    }

    // Conversions

    fn eval_conversion(
        &mut self,
        lhs: EvalResult,
        convert: &'a Convert,
    ) -> Result<EvalResult, Located> {
        if let Target::PercentOf(base) = &convert.target {
            let base_val = self.eval(*base)?.into_scalar().at(self.span(*base))?;
            let lhs_val = lhs.into_scalar()?;
            if lhs_val.unit.is_affine() || base_val.unit.is_affine() {
                return Err(AbacusError::AffineUnitOperation("compute percentage of").into());
            }
            if !lhs_val.unit.is_compatible_with(&base_val.unit) {
                return Err(AbacusError::IncompatibleDimensions.into());
            }
            let ratio = lhs_val.canonical / base_val.canonical;
            let res = Value {
                canonical: ratio,
                unit: self.units.unit("%")?,
            };
            if base_val.canonical == 0.0 {
                return Ok(EvalResult::Scalar(res));
            }
            return Ok(EvalResult::Scalar(check_overflow(
                res,
                lhs_val.canonical,
                base_val.canonical,
            )?));
        }

        if let Target::Radix(radix) = convert.target {
            let val = lhs.into_scalar()?;
            if !val.unit.is_dimensionless() || val.unit.is_percent() {
                return Err(AbacusError::IncompatibleDimensions.into());
            }
            if radix == 10 {
                return Ok(EvalResult::Scalar(Value::dimensionless(val.canonical)));
            }
            let v = val.canonical;
            if !v.is_finite() || v.fract() != 0.0 || v.abs() > 9_007_199_254_740_992.0 {
                return Err(AbacusError::EvaluationError(format!(
                    "cannot format {v} in base {radix}: requires a finite integer within ±2^53"
                ))
                .into());
            }
            return Ok(EvalResult::Scalar(Value::from_canonical(
                v,
                Value::radix_unit(radix),
            )));
        }

        #[cfg(feature = "date")]
        if let EvalResult::Date(d1) = &lhs {
            return self.convert_date(d1, &convert.target);
        }

        let (target, has_magnitude) = match &convert.target {
            Target::PercentOf(_) | Target::Radix(_) => unreachable!("handled above"),
            #[cfg(feature = "date")]
            Target::BareHour(h) => (EvalResult::Scalar(Value::dimensionless(*h)), true),
            #[cfg(feature = "date")]
            Target::Date(d) => (EvalResult::Date((**d).clone()), false),
            #[cfg(feature = "date")]
            Target::Zone { unit, .. } => {
                (EvalResult::Scalar(Value::new(1.0, unit.clone()?)), false)
            }
            Target::Expr {
                node,
                has_magnitude,
            } => (self.eval(*node)?, *has_magnitude),
        };

        // A rate over an explicit duration accumulates ("5 usd per second in 20 days" =
        // $8640000). A bare unit target (`5 m/s in s`, `1 kHz in ms`) is a plain conversion and
        // must fail on incompatible dimensions rather than silently multiplying.
        if has_magnitude
            && target.unit().dimensions == Dimensions::TIME
            && lhs.unit().dimensions.0[2] < 0
        {
            return self.accumulate_rate_over_time(&lhs, &target);
        }

        #[cfg(feature = "date")]
        if matches!(target, EvalResult::Date(_)) {
            return Err(AbacusError::IncompatibleDimensions.into());
        }
        #[cfg(feature = "hash-results")]
        if matches!(target, EvalResult::Hash(_)) {
            return Err(AbacusError::IncompatibleDimensions.into());
        }
        let target_unit = Arc::clone(target.unit());
        // Only a unitless expression may take on the target unit (`15 to kg`, `x in h`). When
        // the units were written and cancelled (`10 m / 5 m in kg`, `sin(30 deg) to m`), the
        // conversion makes no dimensional sense.
        #[cfg(feature = "intervals")]
        let lhs_convertible = matches!(lhs, EvalResult::Scalar(_) | EvalResult::Interval(_));
        #[cfg(not(feature = "intervals"))]
        let lhs_convertible = matches!(lhs, EvalResult::Scalar(_));
        if convert.lhs_has_unit
            && lhs_convertible
            && !lhs.unit().is_compatible_with(&target_unit)
            && lhs.unit().is_dimensionless()
        {
            return Err(AbacusError::IncompatibleDimensions.into());
        }
        Ok(lhs.convert_to(target_unit)?)
    }

    /// Conversions of a date: to another date or time (the span between them), a bare hour on
    /// the same day, or a timezone.
    #[cfg(feature = "date")]
    fn convert_date(&mut self, d1: &Date, target: &'a Target) -> Result<EvalResult, Located> {
        match target {
            Target::PercentOf(_) | Target::Radix(_) => unreachable!("handled by the caller"),
            // A bare hour after a date-time (`today at 12 to 1`) is a time on the same date.
            Target::BareHour(h) => {
                let hour = *h as u32;
                let mut d2 = d1.start_of_day();
                d2.time = crate::units::date::Time::new(hour % 24, 0, 0, 0);
                d2.flags = crate::units::date::FLAG_TIME_ONLY;
                if hour == 24 {
                    d2 = d2.add_days(1);
                }
                Ok(EvalResult::Scalar(time_span(d1, d2)))
            }
            Target::Date(d2) => {
                let mut d2 = (**d2).clone();
                if d2.flags & crate::units::date::FLAG_TIME_ONLY != 0 {
                    // Anchor bare time targets (`2026-08-07 10:00 to 15:00`) to `d1`'s calendar
                    // date rather than today's date.
                    d2.year = d1.year;
                    d2.month = d1.month;
                    d2.day = d1.day;
                    if d2.timezone.is_none() {
                        d2.timezone = d1.timezone.clone();
                    }
                } else if d2.timezone.is_none()
                    && let Some(tz) = self.config.default_timezone
                {
                    d2.timezone = Some(tz.clone());
                }
                Ok(EvalResult::Scalar(time_span(d1, d2)))
            }
            Target::Zone { tz, .. } => Ok(EvalResult::Date(d1.to_timezone(tz))),
            Target::Expr { node, .. } => match self.eval(*node)? {
                EvalResult::Date(ref d2) => Ok(EvalResult::Scalar(d2 - d1)),
                other => {
                    let target_str = other.unit().display.render();
                    let tz = crate::units::date::TimeZone::parse(&target_str).map_err(|_| {
                        AbacusError::EvaluationError(format!(
                            "cannot convert a date to '{target_str}': expected a timezone or a \
                             date (subtract dates to get a duration)"
                        ))
                    });
                    Ok(EvalResult::Date(d1.to_timezone(&tz.at(self.span(*node))?)))
                }
            },
        }
    }

    fn accumulate_rate_over_time(
        &self,
        lhs: &EvalResult,
        target: &EvalResult,
    ) -> Result<EvalResult, Located> {
        #[allow(irrefutable_let_patterns)]
        if let (EvalResult::Scalar(rate), EvalResult::Scalar(duration)) = (lhs, target) {
            return Ok(EvalResult::Scalar(
                self.accumulate_rate_scalar(rate, duration)?,
            ));
        }
        #[cfg(not(feature = "intervals"))]
        {
            Err(AbacusError::IncompatibleDimensions.into())
        }
        #[cfg(feature = "intervals")]
        {
            let (rate_lo, rate_hi, rate_style) = match lhs {
                EvalResult::Scalar(r) => (r, r, None),
                EvalResult::Interval(inv) => (&inv.lo, &inv.hi, Some(inv.style)),
                #[allow(unreachable_patterns)]
                _ => return Err(AbacusError::IncompatibleDimensions.into()),
            };
            let (dur_lo, dur_hi, dur_style) = match target {
                EvalResult::Scalar(d) => (d, d, None),
                EvalResult::Interval(inv) => (&inv.lo, &inv.hi, Some(inv.style)),
                #[allow(unreachable_patterns)]
                _ => return Err(AbacusError::IncompatibleDimensions.into()),
            };
            // Resolve the output unit once, then evaluate all 4 corners with outward rounding so
            // signed rate/duration intervals always produce a sound ordered enclosure (`lo <= hi`).
            let sample = self.accumulate_rate_scalar(rate_lo, dur_lo)?;
            let out_unit = sample.unit;
            let corners = [
                (rate_lo.canonical, dur_lo.canonical),
                (rate_lo.canonical, dur_hi.canonical),
                (rate_hi.canonical, dur_lo.canonical),
                (rate_hi.canonical, dur_hi.canonical),
            ];
            let mut lo_canon = f64::INFINITY;
            let mut hi_canon = f64::NEG_INFINITY;
            for (r, d) in corners {
                let p = r * d;
                if p.is_infinite() && r.is_finite() && d.is_finite() {
                    return Err(AbacusError::EvaluationError(
                        "result overflows the largest representable number (~1.8e308)".to_string(),
                    )
                    .into());
                }
                if p.is_nan() {
                    lo_canon = f64::NAN;
                    hi_canon = f64::NAN;
                    break;
                }
                let (down, up) = if p.is_finite() {
                    let err = r.mul_add(d, -p);
                    if err > 0.0 {
                        (p, p.next_up())
                    } else if err < 0.0 {
                        (p.next_down(), p)
                    } else if r != 0.0 && d != 0.0 && (p == 0.0 || p.abs() < f64::MIN_POSITIVE) {
                        if (r > 0.0) == (d > 0.0) {
                            (p, p.next_up())
                        } else {
                            (p.next_down(), p)
                        }
                    } else {
                        (p, p)
                    }
                } else {
                    (p, p)
                };
                if down < lo_canon {
                    lo_canon = down;
                }
                if up > hi_canon {
                    hi_canon = up;
                }
            }
            Ok(EvalResult::Interval(Interval {
                lo: Value {
                    canonical: lo_canon,
                    unit: Arc::clone(&out_unit),
                },
                hi: Value {
                    canonical: hi_canon,
                    unit: out_unit,
                },
                style: rate_style.or(dur_style).unwrap_or_default(),
            }))
        }
    }

    fn accumulate_rate_scalar(&self, rate: &Value, duration: &Value) -> Result<Value, AbacusError> {
        if duration.unit.dimensions != Dimensions::TIME || rate.unit.dimensions.0[2] >= 0 {
            return Err(AbacusError::IncompatibleDimensions);
        }

        let total_canonical = rate.canonical * duration.canonical;
        if total_canonical.is_infinite()
            && rate.canonical.is_finite()
            && duration.canonical.is_finite()
        {
            return Err(AbacusError::EvaluationError(
                "result overflows the largest representable number (~1.8e308)".to_string(),
            ));
        }
        let new_dimensions = rate.unit.dimensions + duration.unit.dimensions;

        let found_time = rate
            .unit
            .display
            .denominator
            .iter()
            .enumerate()
            .find_map(|(idx, sym)| {
                let u = self.units.unit(sym).ok()?;
                (u.dimensions == Dimensions::TIME).then_some((idx, u.scalar))
            });

        // Without a single time unit to cancel in the denominator (`kHz`, `m/s^2`), fall
        // back to plain multiplication so the resulting display always matches its dimensions.
        let Some((idx, time_scalar)) = found_time else {
            return rate * duration;
        };
        let mut new_denom = rate.unit.display.denominator.clone();
        new_denom.remove(idx);
        let remaining_scalar = rate.unit.scalar * time_scalar;

        let composite = |numerator, denominator| {
            Arc::new(Unit {
                scalar: remaining_scalar,
                offset: 0.0,
                dimensions: new_dimensions,
                display: UnitExpr {
                    numerator,
                    denominator,
                },
            })
        };
        let unit = if new_denom.is_empty() && rate.unit.display.numerator.len() == 1 {
            let sym = &rate.unit.display.numerator[0];
            match self.units.unit(sym) {
                Ok(reg_unit)
                    if reg_unit.dimensions == new_dimensions
                        && (reg_unit.scalar - remaining_scalar).abs()
                            <= 1e-12 * reg_unit.scalar.abs().max(1e-300) =>
                {
                    reg_unit
                }
                _ => composite(rate.unit.display.numerator.clone(), new_denom),
            }
        } else if new_denom.is_empty() && rate.unit.display.numerator.is_empty() {
            Unit::dimensionless_arc()
        } else {
            composite(rate.unit.display.numerator.clone(), new_denom)
        };

        Ok(Value {
            canonical: total_canonical,
            unit,
        })
    }
}

/// `acc` as a duration (for `ago`, `before`, ...).
#[cfg(feature = "date")]
fn time_value(acc: EvalResult) -> Result<Value, AbacusError> {
    let val = acc.into_scalar()?;
    if val.unit.dimensions != Dimensions::TIME {
        return Err(AbacusError::IncompatibleDimensions);
    }
    Ok(val)
}

/// `.prop` on a hash (`linreg(...).slope`) or a date (`today.year`).
fn property(
    acc: EvalResult,
    prop: &str,
    #[cfg(feature = "date")] weekend: crate::WeekendDays,
) -> Result<EvalResult, AbacusError> {
    match acc {
        #[cfg(feature = "hash-results")]
        EvalResult::Hash(hash) => {
            let val = hash
                .get(prop)
                .or_else(|| match prop {
                    "m" => hash.get("slope"),
                    "b" => hash.get("intercept"),
                    "R2" | "r_squared" => hash.get("r2"),
                    "R" => hash.get("r"),
                    "SE" | "std_err" => hash.get("se"),
                    "x" | "x_mean" => hash.get("mean_x"),
                    "y" | "y_mean" => hash.get("mean_y"),
                    _ => None,
                })
                .ok_or_else(|| {
                    AbacusError::UnexpectedToken(format!(
                        "unknown property '.{prop}' on Hash result"
                    ))
                })?;
            Ok(EvalResult::Scalar(val.clone()))
        }
        #[cfg(feature = "date")]
        EvalResult::Date(d) => {
            let num = d.get_property_with(prop, weekend).ok_or_else(|| {
                AbacusError::UnexpectedToken(format!("unknown property '.{prop}' on Date"))
            })?;
            Ok(EvalResult::Scalar(Value::dimensionless(num)))
        }
        _ => Err(AbacusError::UnexpectedToken(format!(
            "cannot access property '.{prop}' on this result type"
        ))),
    }
}

/// Adds a note naming both sides' units to a dimension mismatch (`m + s`).
#[cold]
#[inline(never)]
fn units_note(error: AbacusError, op: &BinaryOp, lhs: &Arc<Unit>, rhs: &Arc<Unit>) -> Located {
    let note = matches!(error, AbacusError::IncompatibleDimensions).then(|| UnitsNote {
        lhs: Arc::clone(lhs),
        op: op.alias,
        rhs: Arc::clone(rhs),
    });
    Located::new(error, None, note)
}

/// Duration of the span `start to end`.
///
/// When `end` is a bare time of day that would fall before `start` on the same date, the span
/// rolls forward. If neither side used AM/PM and both read as 12-hour clock times
/// (`12:00 to 3:00`), `end` moves 12 hours later. Otherwise it moves to the next day
/// (`11pm to 1am` = 2 h, `13:00 to 09:00` = 20 h, `00:30 to 00:15` = 23.75 h).
#[cfg(feature = "date")]
fn time_span(start: &Date, mut end: Date) -> Value {
    use crate::units::date::{FLAG_EXPLICIT_MERIDIEM, FLAG_TIME_ONLY};
    if end.flags & FLAG_TIME_ONLY != 0 && end < *start {
        let explicit = (start.flags | end.flags) & FLAG_EXPLICIT_MERIDIEM != 0;
        let half_day = end.add_hours(12);
        end = if !explicit
            && (1..=12).contains(&start.time.hour)
            && (1..=11).contains(&end.time.hour)
            && half_day >= *start
        {
            half_day
        } else {
            end.add_days(1)
        };
    }
    &end - start
}
