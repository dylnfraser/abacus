use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        math_helpers::delta_unit,
        operators::{FunctionOp, FunctionTarget, register_aliases},
        stats::{neumaier_add, parse_paired_data, shifted_mean, spread_basis},
    },
    units::{eval_result::EvalResult, hash::Hash, unit::Unit, value::Value as AbacusValue},
};
use std::sync::Arc;

/// Splits the arguments into `x_data` and `y_data`.
fn parse_regression_inputs(args: &[Value]) -> Result<(&[Value], &[Value]), AbacusError> {
    let (x, y, _) = parse_paired_data(args)?;
    Ok((x, y))
}

/// Regression statistics in shifted, power-of-2-scaled coordinates so large offsets and
/// extreme magnitudes keep full precision without overflow or cancellation.
struct RegStats {
    n: f64,
    mean_x: f64,
    mean_y: f64,
    x_shift: f64,
    x_mean_shift: f64,
    x_pre: f64,
    x_inv_pre: f64,
    x_scale: f64,
    x_offset: f64,
    x_is_snapped: bool,
    y_pre: f64,
    y_scale: f64,
    sxx_s: f64,
    syy_s: f64,
    sxy_s: f64,
    /// `√(SSE_s / (n − 2))` in `y_inv_pre`-scaled units; `Some` when `compute_se` and `n > 2`.
    residual_se_s: Option<f64>,
    x_unit: Arc<Unit>,
    y_unit: Arc<Unit>,
}

impl RegStats {
    fn compute(x_data: &[Value], y_data: &[Value], compute_se: bool) -> Result<Self, AbacusError> {
        let len = x_data.len();
        let n = len as f64;
        if n < 2.0 {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }

        let (xs, x_scale) = spread_basis(x_data);
        let (ys, y_scale) = spread_basis(y_data);
        let sx = shifted_mean(&xs);
        let sy = shifted_mean(&ys);
        if !sx.finite || !sy.finite {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }

        let x_is_snapped = xs.is_snapped();
        let x_offset = if x_is_snapped {
            x_data[0].unit.offset
        } else {
            0.0
        };
        let y_offset = if ys.is_snapped() {
            y_data[0].unit.offset
        } else {
            0.0
        };
        let mean_x = sx.mean * x_scale + x_offset;
        let mean_y = sy.mean * y_scale + y_offset;

        let (mut sxx, mut sxx_c) = (0.0, 0.0);
        let (mut syy, mut syy_c) = (0.0, 0.0);
        let (mut sxy, mut sxy_c) = (0.0, 0.0);
        let (mut ex, mut ex_c) = (0.0, 0.0);
        let (mut ey, mut ey_c) = (0.0, 0.0);

        for i in 0..len {
            let dx = sx.scaled_dev(xs.get(i));
            let dy = sy.scaled_dev(ys.get(i));
            neumaier_add(&mut ex, &mut ex_c, dx);
            neumaier_add(&mut ey, &mut ey_c, dy);
            neumaier_add(&mut sxx, &mut sxx_c, dx * dx);
            neumaier_add(&mut syy, &mut syy_c, dy * dy);
            neumaier_add(&mut sxy, &mut sxy_c, dx * dy);
        }

        let err_x = ex + ex_c;
        let err_y = ey + ey_c;
        let sxx_s = ((sxx + sxx_c) - (err_x * err_x) / n).max(0.0);
        let syy_s = ((syy + syy_c) - (err_y * err_y) / n).max(0.0);
        let sxy_s = (sxy + sxy_c) - (err_x * err_y) / n;

        if !(sxx_s > 0.0 && sxx_s.is_finite()) {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }

        // Compute SSE directly from centered residuals `(dy - slope * dx)^2` so there is no
        // catastrophic cancellation when R^2 ≈ 1.
        let residual_se_s = (compute_se && n > 2.0).then(|| {
            let slope_s = sxy_s / sxx_s;
            let (mut sse, mut sse_c) = (0.0, 0.0);
            for i in 0..len {
                let dx = sx.scaled_dev(xs.get(i));
                let dy = sy.scaled_dev(ys.get(i));
                let res = dy - slope_s * dx;
                neumaier_add(&mut sse, &mut sse_c, res * res);
            }
            ((sse + sse_c).max(0.0) / (n - 2.0)).sqrt()
        });

        Ok(Self {
            n,
            mean_x,
            mean_y,
            x_shift: sx.shift,
            x_mean_shift: sx.mean_shift,
            x_pre: sx.pre,
            x_inv_pre: sx.inv_pre,
            x_scale,
            x_offset,
            x_is_snapped,
            y_pre: sy.pre,
            y_scale,
            sxx_s,
            syy_s,
            sxy_s,
            residual_se_s,
            x_unit: Arc::clone(&x_data[0].unit),
            y_unit: Arc::clone(&y_data[0].unit),
        })
    }

    fn slope(&self) -> f64 {
        (self.sxy_s / self.sxx_s) * (self.y_pre / self.x_pre) * (self.y_scale / self.x_scale)
    }

    fn intercept(&self) -> f64 {
        self.mean_y - self.slope() * self.mean_x
    }

    /// Pearson r; `None` when y is constant (r is undefined, matching `corr`).
    fn r(&self) -> Option<f64> {
        if self.syy_s <= 0.0 {
            None
        } else {
            let denom = self.sxx_s.sqrt() * self.syy_s.sqrt();
            (denom > 0.0).then(|| (self.sxy_s / denom).clamp(-1.0, 1.0))
        }
    }

    fn r_or_err(&self) -> Result<f64, AbacusError> {
        // Correlation is undefined when y is constant (consistent with `corr`).
        self.r().ok_or(AbacusError::IncompatibleFunctionArguments)
    }

    /// Residual standard error s = √(SSE / (n − 2)); `None` for n ≤ 2.
    fn residual_se(&self) -> Option<f64> {
        self.residual_se_s
            .map(|se_s| se_s * self.y_pre * self.y_scale)
    }

    /// Standard error of the slope s / √Sxx, computed in scaled coordinates to avoid overflow.
    fn slope_se(&self) -> Option<f64> {
        self.residual_se_s.map(|se_s| {
            (se_s / self.sxx_s.sqrt()) * (self.y_pre / self.x_pre) * (self.y_scale / self.x_scale)
        })
    }

    /// Standard error of the intercept s · √(1/n + x̄²/Sxx), using `hypot` to avoid overflow.
    fn intercept_se(&self, s: f64) -> f64 {
        let ratio = (self.mean_x / self.x_pre / self.x_scale) / self.sxx_s.sqrt();
        s * (1.0 / self.n).sqrt().hypot(ratio)
    }

    /// Predicts `y` at `x_target` via `mean_y + slope * (x_target - mean_x)` in shifted
    /// coordinates so large x-offsets do not suffer cancellation.
    fn predict(&self, x_target: &Value) -> f64 {
        let x_val = if self.x_is_snapped {
            (x_target.canonical - self.x_offset) / self.x_scale
        } else {
            x_target.canonical
        };
        let dx = ((x_val * self.x_inv_pre - self.x_shift) - self.x_mean_shift)
            * self.x_pre
            * self.x_scale;
        self.mean_y + self.slope() * dx
    }

    fn slope_unit(&self) -> Arc<Unit> {
        let y = delta_unit(&self.y_unit);
        let x = delta_unit(&self.x_unit);
        if y.is_plain_number() && x.is_plain_number() {
            return Unit::dimensionless_arc();
        }
        if !y.is_percent()
            && let Ok(cached) = crate::units::unit::cached_unit_div(&y, &x)
        {
            return cached;
        }
        Arc::new(Unit {
            scalar: y.scalar / x.scalar,
            offset: 0.0,
            dimensions: y.dimensions - x.dimensions,
            display: y.display.divide(&x.display),
        })
    }
}

// linreg(x_data..., y_data...) -> EvalResult::Hash
//
// Keys: `slope`, `intercept`, `r`, `r2`, `se` (residual standard error s = √(SSE/(n−2))),
// `slope_se` (standard error of the slope, s/√Sxx), `intercept_se`
// (s·√(1/n + x̄²/Sxx)), `mean_x`, `mean_y`. `se`/`slope_se`/`intercept_se` need n > 2;
// `r`/`r2` are omitted when y is constant (correlation is undefined).
fn linreg_hash_fn(args: &[Value]) -> Result<EvalResult, AbacusError> {
    let (x_data, y_data) = parse_regression_inputs(args)?;
    let stats = RegStats::compute(x_data, y_data, true)?;

    // Insert in sorted key order so `Hash::insert` takes its O(1) append fast path.
    let mut hash = Hash::with_capacity(9);
    let slope_unit = stats.slope_unit();
    let se_pair = stats.residual_se().zip(stats.slope_se());
    let y_delta = se_pair.map(|_| delta_unit(&stats.y_unit));

    hash.insert(
        "intercept",
        AbacusValue::from_canonical(stats.intercept(), Arc::clone(&stats.y_unit)),
    );
    if let (Some((s, _)), Some(yd)) = (se_pair, &y_delta) {
        let intercept_se = stats.intercept_se(s);
        hash.insert(
            "intercept_se",
            AbacusValue::from_canonical(intercept_se, Arc::clone(yd)),
        );
    }
    hash.insert(
        "mean_x",
        AbacusValue::from_canonical(stats.mean_x, Arc::clone(&stats.x_unit)),
    );
    hash.insert(
        "mean_y",
        AbacusValue::from_canonical(stats.mean_y, Arc::clone(&stats.y_unit)),
    );
    if let Some(r) = stats.r() {
        hash.insert("r", Value::dimensionless(r));
        hash.insert("r2", Value::dimensionless(r * r));
    }
    if let (Some((s, _)), Some(yd)) = (se_pair, y_delta) {
        hash.insert("se", AbacusValue::from_canonical(s, yd));
    }
    hash.insert(
        "slope",
        AbacusValue::from_canonical(stats.slope(), Arc::clone(&slope_unit)),
    );
    if let Some((_, slope_se)) = se_pair {
        hash.insert(
            "slope_se",
            AbacusValue::from_canonical(slope_se, slope_unit),
        );
    }

    Ok(EvalResult::Hash(hash))
}

fn compute_stats(args: &[Value], compute_se: bool) -> Result<RegStats, AbacusError> {
    let (x_data, y_data) = parse_regression_inputs(args)?;
    RegStats::compute(x_data, y_data, compute_se)
}

// linreg_slope(x_data..., y_data...)
fn linreg_slope_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    let stats = compute_stats(args, false)?;
    Ok(AbacusValue::from_canonical(
        stats.slope(),
        stats.slope_unit(),
    ))
}

// linreg_intercept(x_data..., y_data...)
fn linreg_intercept_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    let stats = compute_stats(args, false)?;
    Ok(AbacusValue::from_canonical(stats.intercept(), stats.y_unit))
}

// linreg_r2(x_data..., y_data...)
fn linreg_r2_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    let r = compute_stats(args, false)?.r_or_err()?;
    Ok(Value::dimensionless(r * r))
}

// linreg_r(x_data..., y_data...)
fn linreg_r_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    Ok(Value::dimensionless(
        compute_stats(args, false)?.r_or_err()?,
    ))
}

// linreg_se(x_data..., y_data...): residual standard error
fn linreg_se_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    let stats = compute_stats(args, true)?;
    let s = stats
        .residual_se()
        .ok_or(AbacusError::IncompatibleFunctionArguments)?;
    Ok(AbacusValue::from_canonical(s, delta_unit(&stats.y_unit)))
}

fn predict_with(x_target: &Value, reg_args: &[Value]) -> Result<AbacusValue, AbacusError> {
    let (x_data, y_data) = parse_regression_inputs(reg_args)?;
    if !x_target.unit.is_compatible_with(&x_data[0].unit) {
        return Err(AbacusError::IncompatibleDimensions);
    }
    if !x_target.canonical.is_finite() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let stats = RegStats::compute(x_data, y_data, false)?;
    let y_pred = stats.predict(x_target);
    Ok(AbacusValue::from_canonical(y_pred, stats.y_unit))
}

fn check_predict_arity(args: &[Value]) -> Result<(), AbacusError> {
    if args.len() < 5 || !(args.len() - 1).is_multiple_of(2) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok(())
}

// predict(x_target, x_data..., y_data...): target first
fn predict_target_first_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    check_predict_arity(args)?;
    predict_with(&args[0], &args[1..])
}

// linreg_predict(x_data..., y_data..., x_target): target last
fn predict_target_last_fn(args: &[Value]) -> Result<AbacusValue, AbacusError> {
    check_predict_arity(args)?;
    let (x_target, reg_args) = args.split_last().ok_or(AbacusError::UnexpectedEnd)?;
    predict_with(x_target, reg_args)
}

pub fn register_regression() -> Vec<FunctionOp> {
    let mut ops = Vec::with_capacity(17);

    // Returns a hash; see `linreg_hash_fn` for the keys.
    register_aliases(
        &mut ops,
        &["linreg", "LinReg"],
        4,
        usize::MAX,
        FunctionTarget::EvalResult(linreg_hash_fn),
    );
    register_aliases(
        &mut ops,
        &["linreg_slope", "LinRegSlope"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(linreg_slope_fn),
    );
    register_aliases(
        &mut ops,
        &["linreg_intercept", "LinRegIntercept"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(linreg_intercept_fn),
    );
    register_aliases(
        &mut ops,
        &["linreg_r2", "LinRegR2", "r2", "R2"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(linreg_r2_fn),
    );
    register_aliases(
        &mut ops,
        &["linreg_r", "LinRegR"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(linreg_r_fn),
    );
    register_aliases(
        &mut ops,
        &["linreg_se", "LinRegSE"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(linreg_se_fn),
    );

    // Each prediction name has one fixed argument order (no guessing from units).
    ops.push(FunctionOp::scalar(
        "predict",
        5,
        usize::MAX,
        predict_target_first_fn,
    ));
    register_aliases(
        &mut ops,
        &["linreg_predict", "LinRegPredict"],
        5,
        usize::MAX,
        FunctionTarget::Scalar(predict_target_last_fn),
    );

    ops
}
