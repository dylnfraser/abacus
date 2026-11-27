use std::sync::Arc;

use crate::{
    AbacusError, AngleMode, TimeZone, UnitRegistry, Value, WeekendDays,
    units::eval_result::EvalResult,
};

/// Engine settings visible to a function while it is evaluated (see [`FunctionOp::with_context`]).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct FunctionContext<'a> {
    /// Angle unit assumed for bare numbers (`sin(90)` in degree mode).
    pub angle_mode: AngleMode,
    /// Weekend days for business-day calculations.
    pub weekend: WeekendDays,
    /// Timezone for dates written without one.
    pub default_timezone: Option<&'a TimeZone>,
    /// The engine's unit registry.
    pub units: &'a UnitRegistry,
}

impl<'a> FunctionContext<'a> {
    /// A context with default settings (radians, Saturday/Sunday weekend, no timezone) over
    /// `units`.
    #[must_use]
    pub fn new(units: &'a UnitRegistry) -> Self {
        Self {
            angle_mode: AngleMode::default(),
            weekend: WeekendDays::default(),
            default_timezone: None,
            units,
        }
    }

    /// Sets the angle mode.
    #[must_use]
    pub fn with_angle_mode(mut self, angle_mode: AngleMode) -> Self {
        self.angle_mode = angle_mode;
        self
    }

    /// Sets the weekend days.
    #[must_use]
    pub fn with_weekend(mut self, weekend: WeekendDays) -> Self {
        self.weekend = weekend;
        self
    }

    /// Sets the default timezone.
    #[must_use]
    pub fn with_default_timezone(mut self, tz: Option<&'a TimeZone>) -> Self {
        self.default_timezone = tz;
        self
    }
}

/// Signature of a function that sees the engine settings.
pub type ContextFn =
    dyn Fn(&FunctionContext<'_>, &[EvalResult]) -> Result<EvalResult, AbacusError> + Send + Sync;

#[derive(Clone)]
pub enum FunctionTarget {
    Scalar(fn(&[Value]) -> Result<Value, AbacusError>),
    EvalResult(fn(&[Value]) -> Result<EvalResult, AbacusError>),
    General(fn(&[EvalResult]) -> Result<EvalResult, AbacusError>),
    /// A stateless function pointer that receives the engine settings (no heap allocation).
    ContextFn(fn(&FunctionContext<'_>, &[EvalResult]) -> Result<EvalResult, AbacusError>),
    /// A function or closure that also receives the engine settings.
    WithContext(Arc<ContextFn>),
}

impl std::fmt::Debug for FunctionTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::Scalar(_) => "Scalar",
            Self::EvalResult(_) => "EvalResult",
            Self::General(_) => "General",
            Self::ContextFn(_) => "ContextFn",
            Self::WithContext(_) => "WithContext",
        };
        f.write_str(kind)
    }
}

#[derive(Debug, Clone)]
pub struct FunctionOp {
    pub name: &'static str,
    pub min_args: usize,
    pub max_args: usize,
    pub func: FunctionTarget,
}

/// Standard units for [`FunctionOp::apply`], which has no engine to take them from.
fn default_units() -> &'static UnitRegistry {
    static UNITS: std::sync::LazyLock<UnitRegistry> =
        std::sync::LazyLock::new(UnitRegistry::standard);
    &UNITS
}

/// Invokes `f` with scalar arguments extracted from `raw_args`, using a stack array for up to
/// 8 arguments to avoid a `Vec<Value>` heap allocation on the common path.
fn call_with_scalars<R>(
    raw_args: &[EvalResult],
    f: fn(&[Value]) -> Result<R, AbacusError>,
) -> Result<R, AbacusError> {
    match raw_args {
        [] => f(&[]),
        [a] => f(&[a.as_scalar()?.clone()]),
        [a, b] => f(&[a.as_scalar()?.clone(), b.as_scalar()?.clone()]),
        [a, b, c] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
        ]),
        [a, b, c, d] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
            d.as_scalar()?.clone(),
        ]),
        [a, b, c, d, e] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
            d.as_scalar()?.clone(),
            e.as_scalar()?.clone(),
        ]),
        [a, b, c, d, e, g] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
            d.as_scalar()?.clone(),
            e.as_scalar()?.clone(),
            g.as_scalar()?.clone(),
        ]),
        [a, b, c, d, e, g, h] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
            d.as_scalar()?.clone(),
            e.as_scalar()?.clone(),
            g.as_scalar()?.clone(),
            h.as_scalar()?.clone(),
        ]),
        [a, b, c, d, e, g, h, i] => f(&[
            a.as_scalar()?.clone(),
            b.as_scalar()?.clone(),
            c.as_scalar()?.clone(),
            d.as_scalar()?.clone(),
            e.as_scalar()?.clone(),
            g.as_scalar()?.clone(),
            h.as_scalar()?.clone(),
            i.as_scalar()?.clone(),
        ]),
        _ => {
            let values = raw_args
                .iter()
                .map(|arg| arg.as_scalar().cloned())
                .collect::<Result<Vec<_>, _>>()?;
            f(&values)
        }
    }
}

/// Pushes a [`FunctionOp`] with the same arity and target for every alias in `names`.
pub(crate) fn register_aliases(
    ops: &mut Vec<FunctionOp>,
    names: &[&'static str],
    min_args: usize,
    max_args: usize,
    func: FunctionTarget,
) {
    for &name in names {
        ops.push(FunctionOp {
            name,
            min_args,
            max_args,
            func: func.clone(),
        });
    }
}

impl FunctionOp {
    pub fn scalar(
        name: &'static str,
        min_args: usize,
        max_args: usize,
        f: fn(&[Value]) -> Result<Value, AbacusError>,
    ) -> Self {
        Self {
            name,
            min_args,
            max_args,
            func: FunctionTarget::Scalar(f),
        }
    }

    pub fn eval_result(
        name: &'static str,
        min_args: usize,
        max_args: usize,
        f: fn(&[Value]) -> Result<EvalResult, AbacusError>,
    ) -> Self {
        Self {
            name,
            min_args,
            max_args,
            func: FunctionTarget::EvalResult(f),
        }
    }

    pub fn general(
        name: &'static str,
        min_args: usize,
        max_args: usize,
        f: fn(&[EvalResult]) -> Result<EvalResult, AbacusError>,
    ) -> Self {
        Self {
            name,
            min_args,
            max_args,
            func: FunctionTarget::General(f),
        }
    }

    /// A stateless function that receives the engine settings without heap allocation.
    pub fn with_context_fn(
        name: &'static str,
        min_args: usize,
        max_args: usize,
        f: fn(&FunctionContext<'_>, &[EvalResult]) -> Result<EvalResult, AbacusError>,
    ) -> Self {
        Self {
            name,
            min_args,
            max_args,
            func: FunctionTarget::ContextFn(f),
        }
    }

    /// A function that receives the engine settings. `f` may be a closure capturing state.
    ///
    /// ```rust
    /// use abacus::{Abacus, EvalResult, FunctionOp, Value};
    ///
    /// let rate = 1.5;
    /// let mut calc = Abacus::standard();
    /// calc.register_function_token(FunctionOp::with_context("boost", 1, 1, move |_ctx, args| {
    ///     let x = args[0].as_scalar()?;
    ///     Ok(EvalResult::Scalar(Value::dimensionless(x.canonical * rate)))
    /// }));
    /// assert_eq!(calc.eval("boost(4)").unwrap().to_display(), "6");
    /// ```
    pub fn with_context(
        name: &'static str,
        min_args: usize,
        max_args: usize,
        f: impl Fn(&FunctionContext<'_>, &[EvalResult]) -> Result<EvalResult, AbacusError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            name,
            min_args,
            max_args,
            func: FunctionTarget::WithContext(Arc::new(f)),
        }
    }

    /// Applies the function with default settings (see [`FunctionContext::new`]).
    pub fn apply(&self, raw_args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
        self.apply_with(&FunctionContext::new(default_units()), raw_args)
    }

    /// Applies the function with the given engine settings.
    pub fn apply_with(
        &self,
        ctx: &FunctionContext<'_>,
        raw_args: &[EvalResult],
    ) -> Result<EvalResult, AbacusError> {
        if raw_args.len() < self.min_args || raw_args.len() > self.max_args {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        match &self.func {
            FunctionTarget::General(f) => f(raw_args),
            FunctionTarget::Scalar(f) => call_with_scalars(raw_args, *f).map(EvalResult::Scalar),
            FunctionTarget::EvalResult(f) => call_with_scalars(raw_args, *f),
            FunctionTarget::ContextFn(f) => f(ctx, raw_args),
            FunctionTarget::WithContext(f) => f(ctx, raw_args),
        }
    }

    /// Applies the function directly to an already-extracted slice of scalar arguments.
    pub(crate) fn apply_scalars(
        &self,
        ctx: &FunctionContext<'_>,
        scalars: &[Value],
    ) -> Result<EvalResult, AbacusError> {
        if scalars.len() < self.min_args || scalars.len() > self.max_args {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        match &self.func {
            FunctionTarget::Scalar(f) => f(scalars).map(EvalResult::Scalar),
            FunctionTarget::EvalResult(f) => f(scalars),
            FunctionTarget::General(_)
            | FunctionTarget::ContextFn(_)
            | FunctionTarget::WithContext(_) => {
                let eval_args: Vec<EvalResult> =
                    scalars.iter().cloned().map(EvalResult::Scalar).collect();
                self.apply_with(ctx, &eval_args)
            }
        }
    }

    pub fn apply_scalar(&self, args: &[Value]) -> Result<EvalResult, AbacusError> {
        self.apply_scalars(&FunctionContext::new(default_units()), args)
    }
}
