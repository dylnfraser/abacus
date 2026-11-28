//! Descriptive statistics.
//!
//! Conventions:
//! - `var`/`std`/`cov` (and the `_s` aliases) are *sample* statistics (n − 1 denominator);
//!   `var_p`/`std_p`/`cov_p` are population statistics.
//! - `skew` and `kurt` are the sample-adjusted estimators used by Excel's `SKEW` and `KURT`;
//!   `kurt` is *excess* kurtosis (0 for a normal distribution).
//! - `quantile`, `percentile` and `iqr` use linear interpolation between order statistics
//!   (Hyndman–Fan type 7, the same as Excel's `PERCENTILE.INC` and R's default).
//! - Affine units (°C, °F): location results (mean, median, min, …) are temperatures in the
//!   input unit; spread results (std, var, range, mad, iqr, …) are temperature differences and
//!   are reported in kelvin. `sum`, `geomean`, `harmean`, and `rms` of affine temperatures
//!   are rejected.

use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        math_helpers::{delta_unit, positive_spread},
        operators::{FunctionOp, FunctionTarget, register_aliases},
    },
    units::unit::Unit,
};
use std::sync::Arc;

/// Exact power-of-2 scale factors (2^600 and 2^-600) used to prevent overflow/underflow in
/// sums of squares without introducing mantissa rounding error.
const POW2_600: f64 = f64::from_bits((1023_u64 + 600) << 52);
const POW2_NEG_600: f64 = f64::from_bits((1023_u64 - 600) << 52);

/// Neumaier-compensated addition. Leaves `comp` untouched on non-finite sums so `±inf`
/// does not turn into `NaN` via `inf - inf`.
#[inline]
pub(crate) fn neumaier_add(sum: &mut f64, comp: &mut f64, x: f64) {
    let t = *sum + x;
    if t.is_finite() {
        if sum.abs() >= x.abs() {
            *comp += (*sum - t) + x;
        } else {
            *comp += (x - t) + *sum;
        }
    }
    *sum = t;
}

/// Values on which to compute a spread: borrows `&[Value]` directly (zero allocation) for
/// ordinary units, and holds noise-snapped display amounts for same-unit affine temperatures.
pub(crate) enum SpreadData<'a> {
    Canonical(&'a [Value]),
    Snapped(Vec<f64>),
}

impl SpreadData<'_> {
    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Canonical(s) => s.len(),
            Self::Snapped(v) => v.len(),
        }
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> f64 {
        match self {
            Self::Canonical(s) => s[i].canonical,
            Self::Snapped(v) => v[i],
        }
    }

    #[inline]
    pub(crate) fn is_snapped(&self) -> bool {
        matches!(self, Self::Snapped(_))
    }

    fn into_vec(self) -> Vec<f64> {
        match self {
            Self::Canonical(s) => s.iter().map(|v| v.canonical).collect(),
            Self::Snapped(v) => v,
        }
    }
}

/// Values on which to compute a spread, and the factor that converts a spread of them back to
/// canonical units. Affine readings (°C, °F) are stored in kelvin on a large offset, so
/// `20 °F` comes back as 19.99999999999995 °F; when every reading shares one affine unit the
/// displayed amounts (float noise removed) are used instead, avoiding that cancellation error.
pub(crate) fn spread_basis(args: &[Value]) -> (SpreadData<'_>, f64) {
    if let Some(first) = args.first()
        && first.unit.is_affine()
        && args
            .iter()
            .all(|v| v.unit.scalar == first.unit.scalar && v.unit.offset == first.unit.offset)
    {
        let amounts = args
            .iter()
            .map(|v| crate::units::value::snap_float_noise(v.amount()))
            .collect();
        return (SpreadData::Snapped(amounts), first.unit.scalar);
    }
    (SpreadData::Canonical(args), 1.0)
}

/// Shifted, power-of-2-scaled representation of a 1D sample so that
/// `dx_s(i) = (x_i * inv_pre - shift) - mean_shift` keeps full 53-bit precision on
/// large-offset data (`[1e15+1, 1e15+2, 1e15+4]`) and never overflows/underflows when squared.
pub(crate) struct ShiftedScale {
    pub(crate) mean: f64,
    pub(crate) shift: f64,
    pub(crate) mean_shift: f64,
    pub(crate) pre: f64,
    pub(crate) inv_pre: f64,
    pub(crate) finite: bool,
}

impl ShiftedScale {
    #[inline]
    pub(crate) fn scaled_dev(&self, x: f64) -> f64 {
        (x * self.inv_pre - self.shift) - self.mean_shift
    }
}

pub(crate) fn shifted_mean(data: &SpreadData<'_>) -> ShiftedScale {
    let len = data.len();
    if len == 0 {
        return ShiftedScale {
            mean: f64::NAN,
            shift: 0.0,
            mean_shift: 0.0,
            pre: 1.0,
            inv_pre: 1.0,
            finite: false,
        };
    }
    let n = len as f64;
    let mut max_abs = 0.0_f64;
    for i in 0..len {
        let x = data.get(i);
        if !x.is_finite() {
            let raw_sum: f64 = (0..len).map(|j| data.get(j)).sum();
            return ShiftedScale {
                mean: raw_sum / n,
                shift: 0.0,
                mean_shift: 0.0,
                pre: 1.0,
                inv_pre: 1.0,
                finite: false,
            };
        }
        let a = x.abs();
        if a > max_abs {
            max_abs = a;
        }
    }
    if max_abs == 0.0 {
        return ShiftedScale {
            mean: 0.0,
            shift: 0.0,
            mean_shift: 0.0,
            pre: 1.0,
            inv_pre: 1.0,
            finite: true,
        };
    }
    let (pre, inv_pre) = if max_abs > 1e140 {
        (POW2_600, POW2_NEG_600)
    } else if max_abs < 1e-130 {
        (POW2_NEG_600, POW2_600)
    } else {
        (1.0, 1.0)
    };
    let shift = data.get(0) * inv_pre;
    let mut sum = 0.0;
    let mut comp = 0.0;
    for i in 0..len {
        neumaier_add(&mut sum, &mut comp, data.get(i) * inv_pre - shift);
    }
    let mean_shift = (sum + comp) / n;
    let mean = (shift + mean_shift) * pre;
    ShiftedScale {
        mean,
        shift,
        mean_shift,
        pre,
        inv_pre,
        finite: true,
    }
}

/// Chan–Golub–LeVeque corrected two-pass sum of squared deviations in `inv_pre`-scaled space.
fn scaled_m2(data: &SpreadData<'_>, s: &ShiftedScale) -> f64 {
    if !s.finite {
        return f64::NAN;
    }
    let len = data.len();
    let n = len as f64;
    let mut sum_sq = 0.0;
    let mut sum_sq_c = 0.0;
    let mut sum_dev = 0.0;
    let mut sum_dev_c = 0.0;
    for i in 0..len {
        let d = s.scaled_dev(data.get(i));
        neumaier_add(&mut sum_dev, &mut sum_dev_c, d);
        neumaier_add(&mut sum_sq, &mut sum_sq_c, d * d);
    }
    let err = sum_dev + sum_dev_c;
    ((sum_sq + sum_sq_c) - (err * err) / n).max(0.0)
}

fn check_compatible_units(args: &[Value]) -> Result<&Arc<Unit>, AbacusError> {
    if args.is_empty() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let first_unit = &args[0].unit;
    for val in args {
        if !val.unit.is_compatible_with(first_unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }
    }
    Ok(first_unit)
}

/// Builds the unit for the product of two spreads (variance, covariance).
fn product_unit(a: &Arc<Unit>, b: &Arc<Unit>) -> Arc<Unit> {
    let a = delta_unit(a);
    let b = delta_unit(b);
    Arc::new(Unit {
        scalar: a.scalar * b.scalar,
        offset: 0.0,
        dimensions: a.dimensions + b.dimensions,
        display: a.display.multiply(&b.display),
    })
}

fn spread_value(canonical: f64, unit: &Arc<Unit>) -> Value {
    Value::from_canonical(canonical, delta_unit(unit))
}

fn location_value(canonical: f64, unit: &Arc<Unit>) -> Value {
    Value::from_canonical(canonical, Arc::clone(unit))
}

fn sorted_canonicals(data: &[Value]) -> Vec<f64> {
    let mut values: Vec<f64> = data.iter().map(|v| v.canonical).collect();
    // `total_cmp` is a total order where only bitwise-identical floats compare equal, so an
    // unstable sort gives the same result as a stable one with a much smaller instantiation.
    values.sort_unstable_by(f64::total_cmp);
    values
}

fn sum_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if first_unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("sum"));
    }
    let mut sum = 0.0;
    let mut comp = 0.0;
    for v in args {
        neumaier_add(&mut sum, &mut comp, v.canonical);
    }
    Ok(location_value(sum + comp, first_unit))
}

fn mean_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    Ok(location_value(compute_mean(args), first_unit))
}

fn min_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let mut min_val = args[0].canonical;
    for v in &args[1..] {
        let x = v.canonical;
        if x.is_nan() {
            min_val = f64::NAN;
            break;
        }
        if x < min_val {
            min_val = x;
        }
    }
    Ok(location_value(min_val, first_unit))
}

fn max_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let mut max_val = args[0].canonical;
    for v in &args[1..] {
        let x = v.canonical;
        if x.is_nan() {
            max_val = f64::NAN;
            break;
        }
        if x > max_val {
            max_val = x;
        }
    }
    Ok(location_value(max_val, first_unit))
}

fn range_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let (values, scale) = spread_basis(args);
    let mut lo = values.get(0);
    let mut hi = lo;
    for i in 1..values.len() {
        let x = values.get(i);
        if x.is_nan() {
            lo = f64::NAN;
            hi = f64::NAN;
            break;
        }
        if x < lo {
            lo = x;
        }
        if x > hi {
            hi = x;
        }
    }
    Ok(spread_value((hi - lo) * scale, first_unit))
}

fn median_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let mut values: Vec<f64> = args.iter().map(|v| v.canonical).collect();
    if values.iter().any(|v| v.is_nan()) {
        return Ok(location_value(f64::NAN, first_unit));
    }
    let len = values.len();
    let mid = len / 2;
    let (left, hi, _) = values.select_nth_unstable_by(mid, f64::total_cmp);
    let hi_val = *hi;
    let median_val = if len.is_multiple_of(2) {
        let lo_val = left.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        f64::midpoint(lo_val, hi_val)
    } else {
        hi_val
    };
    Ok(location_value(median_val, first_unit))
}

/// `mode(data...)`: the most frequent value.
///
/// Values are compared with a relative tolerance of 1e-12 (so `0.1 + 0.2` and `0.3` count as
/// equal). If several values are equally frequent, the smallest is returned. If every value
/// occurs exactly once (and there is more than one value) there is no mode and an error is
/// returned, matching Excel's `MODE`.
fn mode_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let values = sorted_canonicals(args);
    let same = |a: f64, b: f64| a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs());

    let mut best = (values[0], 0usize);
    let mut i = 0;
    while i < values.len() {
        let start = values[i];
        let mut j = i + 1;
        while j < values.len() && same(start, values[j]) {
            j += 1;
        }
        if j - i > best.1 {
            best = (start, j - i);
        }
        i = j;
    }

    if best.1 == 1 && values.len() > 1 {
        return Err(AbacusError::EvaluationError(
            "mode is undefined: all values are distinct".to_string(),
        ));
    }
    Ok(location_value(best.0, first_unit))
}

/// Splits `args` into equal halves, x values then y values: `(x_data, y_data, n)`.
/// Requires at least two pairs and consistent units within each half.
pub fn parse_paired_data(args: &[Value]) -> Result<(&[Value], &[Value], usize), AbacusError> {
    if args.len() < 4 || !args.len().is_multiple_of(2) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let n = args.len() / 2;
    let x_data = &args[..n];
    let y_data = &args[n..];
    check_compatible_units(x_data)?;
    check_compatible_units(y_data)?;
    Ok((x_data, y_data, n))
}

#[must_use]
pub fn compute_mean(args: &[Value]) -> f64 {
    shifted_mean(&SpreadData::Canonical(args)).mean
}

/// Computes `(mean, variance)` in canonical units using shifted + compensated two-pass
/// statistics over the spread basis.
#[must_use]
pub(crate) fn mean_and_variance(args: &[Value], ddof: f64) -> (f64, f64) {
    let (values, scale) = spread_basis(args);
    let n = values.len() as f64;
    let s = shifted_mean(&values);
    let offset = if values.is_snapped() {
        args[0].unit.offset
    } else {
        0.0
    };
    let canonical_mean = s.mean * scale + offset;
    let m2 = scaled_m2(&values, &s);
    let total_scale = scale * s.pre;
    // Multiply by `total_scale` one factor at a time to avoid premature overflow of `scale^2`.
    let var = ((m2 / (n - ddof)) * total_scale) * total_scale;
    (canonical_mean, var)
}

/// Computes `(mean, std)` in canonical units without squaring the scale factor, so `std`
/// succeeds even when `var` would overflow `f64` (e.g. `std(1e200, 2e200, 3e200)`).
#[must_use]
pub(crate) fn mean_and_std(args: &[Value], ddof: f64) -> (f64, f64) {
    let (values, scale) = spread_basis(args);
    let n = values.len() as f64;
    let s = shifted_mean(&values);
    let offset = if values.is_snapped() {
        args[0].unit.offset
    } else {
        0.0
    };
    let canonical_mean = s.mean * scale + offset;
    let m2 = scaled_m2(&values, &s);
    let std = scale * s.pre * (m2 / (n - ddof)).sqrt();
    (canonical_mean, std)
}

/// Variance with delta degrees of freedom `ddof`.
/// `ddof = 1` → sample variance, `ddof = 0` → population variance.
#[allow(dead_code)]
#[must_use]
pub fn compute_variance(args: &[Value], ddof: f64) -> f64 {
    mean_and_variance(args, ddof).1
}

/// Pearson correlation coefficient of paired data.
pub fn compute_pearson_r(x_data: &[Value], y_data: &[Value]) -> Result<f64, AbacusError> {
    if x_data.len() != y_data.len() || x_data.len() < 2 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let (xs, _) = spread_basis(x_data);
    let (ys, _) = spread_basis(y_data);
    let sx = shifted_mean(&xs);
    let sy = shifted_mean(&ys);
    if !sx.finite || !sy.finite {
        return Ok(f64::NAN);
    }

    let len = xs.len();
    let n = len as f64;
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
    let sxx = ((sxx + sxx_c) - (err_x * err_x) / n).max(0.0);
    let syy = ((syy + syy_c) - (err_y * err_y) / n).max(0.0);
    let sxy = (sxy + sxy_c) - (err_x * err_y) / n;

    if sxx <= 0.0 || syy <= 0.0 {
        // Correlation is undefined when x or y is constant.
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let denom = sxx.sqrt() * syy.sqrt();
    if denom == 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    Ok((sxy / denom).clamp(-1.0, 1.0))
}

/// Covariance of paired data and its unit (the product of the two spread units).
fn compute_covariance(x_data: &[Value], y_data: &[Value], ddof: f64) -> (f64, Arc<Unit>) {
    let (xs, x_scale) = spread_basis(x_data);
    let (ys, y_scale) = spread_basis(y_data);
    let sx = shifted_mean(&xs);
    let sy = shifted_mean(&ys);
    let unit = product_unit(&x_data[0].unit, &y_data[0].unit);
    if !sx.finite || !sy.finite {
        return (f64::NAN, unit);
    }

    let len = xs.len();
    let n = len as f64;
    let (mut sxy, mut sxy_c) = (0.0, 0.0);
    let (mut ex, mut ex_c) = (0.0, 0.0);
    let (mut ey, mut ey_c) = (0.0, 0.0);

    for i in 0..len {
        let dx = sx.scaled_dev(xs.get(i));
        let dy = sy.scaled_dev(ys.get(i));
        neumaier_add(&mut ex, &mut ex_c, dx);
        neumaier_add(&mut ey, &mut ey_c, dy);
        neumaier_add(&mut sxy, &mut sxy_c, dx * dy);
    }

    let sxy = (sxy + sxy_c) - ((ex + ex_c) * (ey + ey_c)) / n;
    let cov = ((sxy / (n - ddof)) * (x_scale * sx.pre)) * (y_scale * sy.pre);
    (cov, unit)
}

fn variance_with(args: &[Value], ddof: f64) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if (args.len() as f64) <= ddof {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok(Value::from_canonical(
        mean_and_variance(args, ddof).1,
        product_unit(first_unit, first_unit),
    ))
}

fn std_with(args: &[Value], ddof: f64) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if (args.len() as f64) <= ddof {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok(spread_value(mean_and_std(args, ddof).1, first_unit))
}

fn var_fn(args: &[Value]) -> Result<Value, AbacusError> {
    variance_with(args, 1.0)
}

fn std_fn(args: &[Value]) -> Result<Value, AbacusError> {
    std_with(args, 1.0)
}

fn var_p_fn(args: &[Value]) -> Result<Value, AbacusError> {
    variance_with(args, 0.0)
}

fn std_p_fn(args: &[Value]) -> Result<Value, AbacusError> {
    std_with(args, 0.0)
}

/// Type-7 quantile via O(n) selection (`select_nth_unstable_by`).
fn quantile_select(values: &mut [f64], q: f64) -> f64 {
    if values.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    let len = values.len();
    if len == 1 {
        return values[0];
    }
    let pos = q * ((len - 1) as f64);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx = pos.floor() as usize;
    let frac = pos - (idx as f64);

    if idx >= len - 1 {
        let (_, hi, _) = values.select_nth_unstable_by(len - 1, f64::total_cmp);
        return *hi;
    }
    let (_, lo, right) = values.select_nth_unstable_by(idx, f64::total_cmp);
    let lo_val = *lo;
    if frac == 0.0 {
        return lo_val;
    }
    let hi_val = right.iter().copied().fold(f64::INFINITY, f64::min);
    if lo_val == hi_val {
        lo_val
    } else {
        lo_val + frac * (hi_val - lo_val)
    }
}

/// Shared implementation of `quantile(data..., q)` (q ∈ [0, 1]) and
/// `percentile(data..., p)` (p ∈ [0, 100]).
fn quantile_with_scale(args: &[Value], scale: f64) -> Result<Value, AbacusError> {
    if args.len() < 2 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let q_arg = &args[args.len() - 1];
    if !q_arg.unit.is_dimensionless() {
        return Err(AbacusError::IncompatibleDimensions);
    }

    let q = q_arg.canonical;
    if !(0.0..=scale).contains(&q) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let data = &args[..args.len() - 1];
    let first_unit = check_compatible_units(data)?;
    let mut values: Vec<f64> = data.iter().map(|v| v.canonical).collect();
    let val = quantile_select(&mut values, q / scale);
    Ok(location_value(val, first_unit))
}

/// `quantile(data..., q)` with q in [0, 1].
fn quantile_fn(args: &[Value]) -> Result<Value, AbacusError> {
    quantile_with_scale(args, 1.0)
}

/// `percentile(data..., p)` with p in [0, 100].
fn percentile_fn(args: &[Value]) -> Result<Value, AbacusError> {
    quantile_with_scale(args, 100.0)
}

/// `iqr(data...)` = Q3 - Q1, computed in O(n) time via two selections.
fn iqr_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let (data, scale) = spread_basis(args);
    let len = data.len();
    if len == 1 {
        let v = data.get(0);
        return Ok(spread_value(
            if v.is_finite() { 0.0 } else { f64::NAN },
            first_unit,
        ));
    }
    let mut values = data.into_vec();
    if values.iter().any(|v| v.is_nan()) {
        return Ok(spread_value(f64::NAN, first_unit));
    }
    if len == 2 {
        let (lo, hi) = if values[0] <= values[1] {
            (values[0], values[1])
        } else {
            (values[1], values[0])
        };
        return Ok(spread_value(0.5 * (hi - lo) * scale, first_unit));
    }

    let last = (len - 1) as f64;
    let pos3 = 0.75 * last;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx3 = pos3.floor() as usize;
    let frac3 = pos3 - (idx3 as f64);

    let (left3, lo3_ref, right3) = values.select_nth_unstable_by(idx3, f64::total_cmp);
    let lo3 = *lo3_ref;
    let q3 = if frac3 == 0.0 || right3.is_empty() {
        lo3
    } else {
        let hi3 = right3.iter().copied().fold(f64::INFINITY, f64::min);
        if lo3 == hi3 {
            lo3
        } else {
            lo3 + frac3 * (hi3 - lo3)
        }
    };

    let pos1 = 0.25 * last;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx1 = pos1.floor() as usize;
    let frac1 = pos1 - (idx1 as f64);

    // Since len >= 3, idx1 < idx3 == left3.len().
    let (_, lo1_ref, right1) = left3.select_nth_unstable_by(idx1, f64::total_cmp);
    let lo1 = *lo1_ref;
    let q1 = if frac1 == 0.0 {
        lo1
    } else {
        let hi1 = if right1.is_empty() {
            lo3
        } else {
            right1.iter().copied().fold(f64::INFINITY, f64::min)
        };
        if lo1 == hi1 {
            lo1
        } else {
            lo1 + frac1 * (hi1 - lo1)
        }
    };

    Ok(spread_value((q3 - q1) * scale, first_unit))
}

/// `corr(x_range, y_range)` or `corr(x1..xN, y1..yN)`.
fn corr_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (x_data, y_data, _) = parse_paired_data(args)?;
    let r = compute_pearson_r(x_data, y_data)?;
    Ok(Value::dimensionless(r))
}

fn cov_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (x_data, y_data, _) = parse_paired_data(args)?;
    let (cov, unit) = compute_covariance(x_data, y_data, 1.0);
    Ok(Value::from_canonical(cov, unit))
}

fn cov_p_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (x_data, y_data, _) = parse_paired_data(args)?;
    let (cov, unit) = compute_covariance(x_data, y_data, 0.0);
    Ok(Value::from_canonical(cov, unit))
}

fn geomean_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if first_unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("geomean"));
    }
    let n = args.len() as f64;
    let mut log_sum = 0.0;
    let mut comp = 0.0;
    for v in args {
        if v.canonical <= 0.0 || v.canonical.is_nan() {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        neumaier_add(&mut log_sum, &mut comp, v.canonical.ln());
    }
    Ok(location_value(((log_sum + comp) / n).exp(), first_unit))
}

fn harmean_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if first_unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("harmean"));
    }
    let mut min_val = f64::INFINITY;
    for v in args {
        let x = v.canonical;
        if x <= 0.0 || x.is_nan() {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        if x < min_val {
            min_val = x;
        }
    }
    if min_val.is_infinite() {
        return Ok(location_value(f64::INFINITY, first_unit));
    }
    let n = args.len() as f64;
    let mut inv_sum = 0.0;
    let mut comp = 0.0;
    for v in args {
        neumaier_add(&mut inv_sum, &mut comp, min_val / v.canonical);
    }
    let total = inv_sum + comp;
    if total == 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok(location_value(min_val * (n / total), first_unit))
}

/// `(n, Σ((x - mean)/s)^power)` with `s` the sample standard deviation, computed on the
/// shifted, scaled spread basis so affine units, large offsets, and large magnitudes stay accurate.
fn standardized_moment_sum(args: &[Value], power: i32) -> Result<(f64, f64), AbacusError> {
    check_compatible_units(args)?;
    let (values, _) = spread_basis(args);
    let len = values.len();
    let n = len as f64;
    let stats = shifted_mean(&values);
    let s_scaled = (scaled_m2(&values, &stats) / (n - 1.0)).sqrt();
    if !s_scaled.is_finite() || s_scaled <= 0.0 {
        return Err(AbacusError::EvaluationError(
            "skewness and kurtosis are undefined for constant data".to_string(),
        ));
    }
    let mut sum = 0.0;
    let mut comp = 0.0;
    for i in 0..len {
        let z = stats.scaled_dev(values.get(i)) / s_scaled;
        neumaier_add(&mut sum, &mut comp, z.powi(power));
    }
    Ok((n, sum + comp))
}

/// `skew(data...)`: sample skewness `n / ((n-1)(n-2)) · Σ((x - x̄)/s)³` (Excel `SKEW`).
fn skew_fn(args: &[Value]) -> Result<Value, AbacusError> {
    if args.len() < 3 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let (n, m3) = standardized_moment_sum(args, 3)?;
    Ok(Value::dimensionless(n / ((n - 1.0) * (n - 2.0)) * m3))
}

/// `kurt(data...)`: sample excess kurtosis (Excel `KURT`):
/// `n(n+1) / ((n-1)(n-2)(n-3)) · Σ((x - x̄)/s)⁴ − 3(n-1)² / ((n-2)(n-3))`.
fn kurt_fn(args: &[Value]) -> Result<Value, AbacusError> {
    if args.len() < 4 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let (n, m4) = standardized_moment_sum(args, 4)?;
    let a = n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0));
    let b = 3.0 * (n - 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0));
    Ok(Value::dimensionless(a * m4 - b))
}

/// `mad(data...)`: mean absolute deviation around the mean.
fn mad_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    let (values, scale) = spread_basis(args);
    let len = values.len();
    let n = len as f64;
    let stats = shifted_mean(&values);
    if !stats.finite {
        return Ok(spread_value(f64::NAN, first_unit));
    }
    let mut sum = 0.0;
    let mut comp = 0.0;
    for i in 0..len {
        neumaier_add(&mut sum, &mut comp, stats.scaled_dev(values.get(i)).abs());
    }
    Ok(spread_value(
        ((sum + comp) / n) * stats.pre * scale,
        first_unit,
    ))
}

fn rms_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let first_unit = check_compatible_units(args)?;
    if first_unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("rms"));
    }
    let mut max_abs = 0.0_f64;
    for v in args {
        let x = v.canonical;
        if x.is_nan() {
            return Ok(location_value(f64::NAN, first_unit));
        }
        let a = x.abs();
        if a > max_abs {
            max_abs = a;
        }
    }
    if max_abs == 0.0 || max_abs.is_infinite() {
        return Ok(location_value(max_abs, first_unit));
    }
    let n = args.len() as f64;
    let mut sum = 0.0;
    let mut comp = 0.0;
    for v in args {
        let s = v.canonical / max_abs;
        neumaier_add(&mut sum, &mut comp, s * s);
    }
    let rms = max_abs * ((sum + comp) / n).sqrt();
    Ok(location_value(rms, first_unit))
}

/// `zscore(x, mean, std)`. `std` must be positive.
fn zscore_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let x = &args[0];
    let mean = &args[1];
    if !x.unit.is_compatible_with(&mean.unit) {
        return Err(AbacusError::IncompatibleDimensions);
    }
    let std = positive_spread(&args[2], &x.unit)?;
    Ok(Value::dimensionless((x.canonical - mean.canonical) / std))
}

pub fn register_stats() -> Vec<FunctionOp> {
    let mut ops = vec![
        FunctionOp::scalar("sum", 1, usize::MAX, sum_fn),
        FunctionOp::scalar("mean", 1, usize::MAX, mean_fn),
        FunctionOp::scalar("geomean", 1, usize::MAX, geomean_fn),
        FunctionOp::scalar("harmean", 1, usize::MAX, harmean_fn),
        FunctionOp::scalar("min", 1, usize::MAX, min_fn),
        FunctionOp::scalar("max", 1, usize::MAX, max_fn),
        FunctionOp::scalar("range", 1, usize::MAX, range_fn),
        FunctionOp::scalar("median", 1, usize::MAX, median_fn),
        FunctionOp::scalar("mode", 1, usize::MAX, mode_fn),
        FunctionOp::scalar("var_p", 1, usize::MAX, var_p_fn),
        FunctionOp::scalar("std_p", 1, usize::MAX, std_p_fn),
        FunctionOp::scalar("cov_p", 4, usize::MAX, cov_p_fn),
        FunctionOp::scalar("mad", 1, usize::MAX, mad_fn),
        FunctionOp::scalar("rms", 1, usize::MAX, rms_fn),
        FunctionOp::scalar("quantile", 2, usize::MAX, quantile_fn),
        FunctionOp::scalar("percentile", 2, usize::MAX, percentile_fn),
        FunctionOp::scalar("iqr", 1, usize::MAX, iqr_fn),
    ];
    register_aliases(
        &mut ops,
        &["var", "var_s", "variance"],
        2,
        usize::MAX,
        FunctionTarget::Scalar(var_fn),
    );
    register_aliases(
        &mut ops,
        &["std", "std_s", "stdev"],
        2,
        usize::MAX,
        FunctionTarget::Scalar(std_fn),
    );
    register_aliases(
        &mut ops,
        &["cov", "cov_s"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(cov_fn),
    );
    register_aliases(
        &mut ops,
        &["skew", "skewness"],
        3,
        usize::MAX,
        FunctionTarget::Scalar(skew_fn),
    );
    register_aliases(
        &mut ops,
        &["kurt", "kurtosis"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(kurt_fn),
    );
    register_aliases(
        &mut ops,
        &["zscore", "standardize"],
        3,
        3,
        FunctionTarget::Scalar(zscore_fn),
    );
    register_aliases(
        &mut ops,
        &["corr", "correlation"],
        4,
        usize::MAX,
        FunctionTarget::Scalar(corr_fn),
    );
    ops
}
