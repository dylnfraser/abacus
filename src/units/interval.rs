use std::fmt;
use std::sync::Arc;

use crate::error::AbacusError;
use crate::registry::UnitRegistry;
use crate::units::unit::{Unit, UnitStyle};
use crate::units::value::Value;

use crate::evaluation::tokenizer::registry::binary::arithmetic::{self, OpKind};
use crate::evaluation::tokenizer::registry::binary::operators::BinaryOp;
use crate::evaluation::tokenizer::registry::unary::operators::UnaryOp;

/// Display style for intervals: `[lo, hi]` (bracket) or `lo..hi` (range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum IntervalStyle {
    #[default]
    Bracket,
    Range,
}

/// An interval `[lo, hi]` or `lo..hi` whose endpoints carry units.
///
/// Built-in arithmetic (`+ - * / per ^ %`) produces enclosures of the true result set:
/// inexact floating-point endpoints are rounded outward (via `next_down`/`next_up`), even
/// powers of intervals spanning zero include zero, and division by an interval containing
/// zero widens to infinity. As with all naive interval arithmetic, dependent operands are
/// treated independently (`[1,2] - [1,2]` is `[-1, 1]`, not `0`).
///
/// # Examples
///
/// ```rust
/// # #[cfg(feature = "units")] {
/// use abacus::eval;
///
/// let res = eval("[1 m, 2 m] + 50 cm").unwrap();
/// assert_eq!(res.to_display(), "[1.5 m, 2.5 m]");
///
/// let range = eval("1..10 + 5").unwrap();
/// assert_eq!(range.to_display(), "6..15");
/// # }
/// ```
///
/// The endpoints are always compatible and ordered (`lo <= hi`, or both NaN); build intervals
/// with [`Interval::new`] or [`Interval::new_with_style`]. Deserializing checks the same.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "IntervalRepr", into = "IntervalRepr")
)]
pub struct Interval {
    pub(crate) lo: Value,
    pub(crate) hi: Value,
    pub(crate) style: IntervalStyle,
}

/// Unvalidated serde form of [`Interval`].
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct IntervalRepr {
    lo: Value,
    hi: Value,
    #[serde(default)]
    style: IntervalStyle,
}

#[cfg(feature = "serde")]
impl TryFrom<IntervalRepr> for Interval {
    type Error = AbacusError;
    fn try_from(r: IntervalRepr) -> Result<Self, Self::Error> {
        if r.lo.canonical > r.hi.canonical {
            return Err(AbacusError::EvaluationError(
                "interval lower bound is above its upper bound".to_string(),
            ));
        }
        if r.lo.canonical.is_nan() != r.hi.canonical.is_nan()
            || !r.lo.unit.is_compatible_with(&r.hi.unit)
        {
            return Err(AbacusError::IncompatibleDimensions);
        }
        Ok(Self {
            lo: r.lo,
            hi: r.hi,
            style: r.style,
        })
    }
}

#[cfg(feature = "serde")]
impl From<Interval> for IntervalRepr {
    fn from(i: Interval) -> Self {
        Self {
            lo: i.lo,
            hi: i.hi,
            style: i.style,
        }
    }
}

/// Threshold below which FMA error terms (`a*b - p` or `a - q*b`) can underflow into
/// subnormals and lose their exact sign (`2^-969`).
const SUBNORMAL_ERROR_GUARD: f64 = f64::from_bits(0x0360_0000_0000_0000);

/// Exact rounding error of `a + b` (TwoSum): the true sum is `s + error`.
pub(crate) fn sum_error(a: f64, b: f64, s: f64) -> f64 {
    let bb = s - a;
    (a - (s - bb)) + (b - bb)
}

/// Sign of the rounding error of `a * b`: the true product is `p + error` (`NaN` if unknown).
pub(crate) fn product_error(a: f64, b: f64, p: f64) -> f64 {
    if p == 0.0 {
        if a != 0.0 && b != 0.0 {
            // Non-zero operands underflowed to 0.0; true product has the sign of a * b.
            return a.signum() * b.signum();
        }
        return 0.0;
    }
    if p.abs() < SUBNORMAL_ERROR_GUARD {
        return f64::NAN;
    }
    a.mul_add(b, -p)
}

/// Sign of the rounding error of `a / b`: the true quotient is above `q` if positive.
pub(crate) fn quotient_error(a: f64, b: f64, q: f64) -> f64 {
    if b.is_infinite() {
        return if a == 0.0 || !a.is_finite() {
            0.0
        } else {
            a.signum() * b.signum()
        };
    }
    if q == 0.0 {
        if a != 0.0 {
            return a.signum() * b.signum();
        }
        return 0.0;
    }
    if a.abs() < SUBNORMAL_ERROR_GUARD || q.abs() < SUBNORMAL_ERROR_GUARD {
        return f64::NAN;
    }
    let remainder = (-q).mul_add(b, a);
    remainder * b.signum()
}

/// A computed endpoint candidate and the sign of its rounding error
/// (`> 0`: true value is larger, `< 0`: smaller, `0`: exact, `NaN`: unknown).
#[derive(Clone, Copy)]
pub(crate) struct Candidate {
    pub(crate) value: f64,
    pub(crate) error: f64,
}

impl Candidate {
    pub(crate) fn exact(value: f64) -> Self {
        Self { value, error: 0.0 }
    }

    pub(crate) fn unknown(value: f64) -> Self {
        Self {
            value,
            error: f64::NAN,
        }
    }
}

/// Returns outward-rounded `(lo, hi)` bounds enclosing every candidate.
pub(crate) fn enclose(candidates: &[Candidate]) -> (f64, f64) {
    if candidates.iter().any(|c| c.value.is_nan()) {
        return (f64::NAN, f64::NAN);
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in candidates {
        let finite = c.value.is_finite();
        let down = if finite && (c.error.is_nan() || c.error < 0.0) {
            c.value.next_down()
        } else {
            c.value
        };
        let up = if finite && (c.error.is_nan() || c.error > 0.0) {
            c.value.next_up()
        } else {
            c.value
        };
        lo = lo.min(down);
        hi = hi.max(up);
    }
    (lo, hi)
}

fn is_plain(v: &Value) -> bool {
    !v.unit.is_percent() && !v.unit.is_affine()
}

/// Whether `x^y` computed by `real_powf` is provably exact in `f64`.
fn is_exact_power(x: f64, y: f64, result: f64) -> bool {
    if !result.is_finite() {
        return false;
    }
    // (±1)^n for any integer n is exact ±1; exact integer powers of powers of two (e.g. 2^-n)
    // and small non-negative integer powers < 2^53 are exact.
    if (x == 1.0 || x == -1.0) && y.fract() == 0.0 {
        return true;
    }
    if x.fract() == 0.0
        && y.fract() == 0.0
        && (0.0..=52.0).contains(&y)
        && result.abs() < 9_007_199_254_740_992.0
    {
        return true;
    }
    // Exact square root (y == 0.5) where result^2 == x without rounding.
    if y == 0.5 && result >= 0.0 && result.mul_add(result, -x) == 0.0 && result * result == x {
        return true;
    }
    // Exact reciprocal (y == -1) where result * x == 1 without rounding (e.g. (-2)^-1 = -0.5).
    if y == -1.0
        && x.is_finite()
        && x != 0.0
        && result.is_finite()
        && result.mul_add(x, -1.0) == 0.0
        && result * x == 1.0
    {
        return true;
    }
    // Exact cube root (y == 1/3) for exact integers |r| <= 264_224 (r^3 < 2^53).
    if (y - 1.0 / 3.0).abs() <= f64::EPSILON
        && result.fract() == 0.0
        && result.abs() <= 264_224.0
        && result * result * result == x
    {
        return true;
    }
    false
}

/// Rejects finite operands that overflowed to ±∞ in interval arithmetic.
fn check_interval_overflow(lo: f64, hi: f64, finite_operands: bool) -> Result<(), AbacusError> {
    if finite_operands && (lo.is_infinite() || hi.is_infinite()) {
        return Err(AbacusError::EvaluationError(
            "result overflows the largest representable number (~1.8e308)".to_string(),
        ));
    }
    Ok(())
}

impl Interval {
    /// An interval between two values, which must have compatible dimensions. The endpoints
    /// are ordered so `lo.canonical <= hi.canonical`.
    /// The lower endpoint.
    #[must_use]
    pub fn lo(&self) -> &Value {
        &self.lo
    }

    /// The upper endpoint.
    #[must_use]
    pub fn hi(&self) -> &Value {
        &self.hi
    }

    /// How the interval is displayed.
    #[must_use]
    pub fn style(&self) -> IntervalStyle {
        self.style
    }

    pub fn new(a: Value, b: Value) -> Result<Self, AbacusError> {
        Self::new_with_style(a, b, IntervalStyle::Bracket)
    }

    /// Like [`Interval::new`], with an explicit display style.
    pub fn new_with_style(a: Value, b: Value, style: IntervalStyle) -> Result<Self, AbacusError> {
        let (a, b) = if a.unit.is_plain_number() && !b.unit.is_dimensionless() {
            (Value::new(a.canonical, Arc::clone(&b.unit)), b)
        } else if !a.unit.is_dimensionless() && b.unit.is_plain_number() {
            let unit = Arc::clone(&a.unit);
            (a, Value::new(b.canonical, unit))
        } else {
            (a, b)
        };

        if !a.unit.is_compatible_with(&b.unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }
        if a.canonical.is_nan() || b.canonical.is_nan() {
            let unit = Arc::clone(&a.unit);
            return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
        }
        if a.canonical <= b.canonical {
            Ok(Self {
                lo: a,
                hi: b,
                style,
            })
        } else {
            Ok(Self {
                lo: b,
                hi: a,
                style,
            })
        }
    }

    /// The degenerate interval `[v, v]`.
    #[must_use]
    pub fn from_value(v: Value) -> Self {
        Self::from_value_with_style(v, IntervalStyle::Bracket)
    }

    /// The degenerate interval `[v, v]` with an explicit display style.
    #[must_use]
    pub fn from_value_with_style(v: Value, style: IntervalStyle) -> Self {
        Self {
            lo: v.clone(),
            hi: v,
            style,
        }
    }

    fn is_degenerate(&self) -> bool {
        self.lo.canonical == self.hi.canonical
    }

    fn contains_zero(&self) -> bool {
        self.lo.canonical <= 0.0 && self.hi.canonical >= 0.0
    }

    fn has_nan(&self) -> bool {
        self.lo.canonical.is_nan() || self.hi.canonical.is_nan()
    }

    fn all_finite(&self) -> bool {
        self.lo.canonical.is_finite() && self.hi.canonical.is_finite()
    }

    fn from_bounds(lo: f64, hi: f64, unit: &Arc<Unit>, style: IntervalStyle) -> Interval {
        Interval {
            lo: Value::from_canonical(lo, Arc::clone(unit)),
            hi: Value::from_canonical(hi, Arc::clone(unit)),
            style,
        }
    }

    /// Applies a binary operator to two intervals, returning an enclosure of all results.
    ///
    /// Built-in `+`/`-` use endpoint fast paths, `*`/`/` the four corners, `^` additionally
    /// considers zero when the base spans it, and `%` is bounded by the divisor magnitude.
    /// All inexact endpoints are rounded outward. Custom operators are evaluated at the four
    /// corners and widened by one ulp, which is only an enclosure for monotonic operators.
    pub fn apply_binary(&self, op: &BinaryOp, other: &Interval) -> Result<Interval, AbacusError> {
        let style = if self.style == IntervalStyle::Range || other.style == IntervalStyle::Range {
            IntervalStyle::Range
        } else {
            IntervalStyle::Bracket
        };

        let kind = arithmetic::op_kind(op);
        let all_plain =
            is_plain(&self.lo) && is_plain(&self.hi) && is_plain(&other.lo) && is_plain(&other.hi);
        let all_finite = self.all_finite() && other.all_finite();

        if kind == Some(OpKind::Div) && other.contains_zero() {
            return self.divide_by_zero_spanning(other, style);
        }
        if kind == Some(OpKind::Pow) {
            return self.power(op, other, style);
        }
        if kind == Some(OpKind::Rem) {
            return self.remainder(op, other, style);
        }

        // Fast exact-error path for built-in `+` and `-` on plain units (including plain
        // dimensionless promotion like `[1 m, 2 m] + 5`, avoiding spurious 1-ULP widening).
        let can_fast_add_sub = all_plain
            && (self.lo.unit.dimensions == other.lo.unit.dimensions
                || self.lo.unit.is_plain_number()
                || other.lo.unit.is_plain_number());
        if can_fast_add_sub && matches!(kind, Some(OpKind::Add | OpKind::Sub)) {
            let (unit, l_lo, l_hi, r_lo, r_hi) =
                if self.lo.unit.dimensions == other.lo.unit.dimensions {
                    (
                        Arc::clone(&self.lo.unit),
                        self.lo.canonical,
                        self.hi.canonical,
                        other.lo.canonical,
                        other.hi.canonical,
                    )
                } else if other.lo.unit.is_plain_number() {
                    let s = self.lo.unit.scalar;
                    (
                        Arc::clone(&self.lo.unit),
                        self.lo.canonical,
                        self.hi.canonical,
                        other.lo.canonical * s,
                        other.hi.canonical * s,
                    )
                } else {
                    let s = other.lo.unit.scalar;
                    (
                        Arc::clone(&other.lo.unit),
                        self.lo.canonical * s,
                        self.hi.canonical * s,
                        other.lo.canonical,
                        other.hi.canonical,
                    )
                };
            let (a1, b1, a2, b2) = if kind == Some(OpKind::Add) {
                (l_lo, r_lo, l_hi, r_hi)
            } else {
                (l_lo, -r_hi, l_hi, -r_lo)
            };
            let lo_s = a1 + b1;
            let hi_s = a2 + b2;
            check_interval_overflow(lo_s, hi_s, all_finite)?;
            let lo_c = Candidate {
                value: lo_s,
                error: sum_error(a1, b1, lo_s),
            };
            let hi_c = Candidate {
                value: hi_s,
                error: sum_error(a2, b2, hi_s),
            };
            let (lo, hi) = enclose(&[lo_c, hi_c]);
            return Ok(Self::from_bounds(lo, hi, &unit, style));
        }

        // Fast 4-corner path for built-in `*` and `/` on plain units: compute result unit ONCE
        // instead of allocating 4 `Arc<Unit>`s and dropping 3.
        if all_plain && matches!(kind, Some(OpKind::Mul | OpKind::Div)) {
            let sample = if kind == Some(OpKind::Mul) {
                (&self.lo * &other.lo)?
            } else {
                (&self.lo / &other.lo)?
            };
            let unit = sample.unit;
            if self.has_nan() || other.has_nan() {
                return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
            }
            let pairs = [
                (self.lo.canonical, other.lo.canonical),
                (self.lo.canonical, other.hi.canonical),
                (self.hi.canonical, other.lo.canonical),
                (self.hi.canonical, other.hi.canonical),
            ];
            let mut candidates = [Candidate::exact(0.0); 4];
            let is_mul = kind == Some(OpKind::Mul);
            for (slot, (a, b)) in candidates.iter_mut().zip(pairs) {
                if is_mul {
                    // In interval multiplication, 0 * ±inf represents the limit 0 when the
                    // interval includes finite numbers, avoiding spurious NaN poisoning.
                    let v = if (a == 0.0 && b.is_infinite()) || (b == 0.0 && a.is_infinite()) {
                        0.0
                    } else {
                        a * b
                    };
                    if v.is_infinite() && a.is_finite() && b.is_finite() {
                        return Err(AbacusError::EvaluationError(
                            "result overflows the largest representable number (~1.8e308)"
                                .to_string(),
                        ));
                    }
                    *slot = Candidate {
                        value: v,
                        error: product_error(a, b, v),
                    };
                } else {
                    let v = a / b;
                    if v.is_infinite() && a.is_finite() && b.is_finite() && b != 0.0 {
                        return Err(AbacusError::EvaluationError(
                            "result overflows the largest representable number (~1.8e308)"
                                .to_string(),
                        ));
                    }
                    *slot = Candidate {
                        value: v,
                        error: quotient_error(a, b, v),
                    };
                }
            }
            let (lo, hi) = enclose(&candidates);
            return Ok(Self::from_bounds(lo, hi, &unit, style));
        }

        // General 4-corner fallback for percentages, affine temperatures, and custom operators.
        let pairs = [
            (&self.lo, &other.lo),
            (&self.lo, &other.hi),
            (&self.hi, &other.lo),
            (&self.hi, &other.hi),
        ];
        let mut unit = None;
        let mut candidates = [Candidate::exact(0.0); 4];
        for (slot, (l, r)) in candidates.iter_mut().zip(pairs) {
            let result = op.apply(l.clone(), r.clone())?;
            *slot = Candidate::unknown(result.canonical);
            unit.get_or_insert(result.unit);
        }
        let unit = unit.ok_or(AbacusError::IncompatibleDimensions)?;
        let (lo, hi) = enclose(&candidates);
        Ok(Self::from_bounds(lo, hi, &unit, style))
    }

    /// Division by an interval that contains zero crosses a singularity.
    fn divide_by_zero_spanning(
        &self,
        other: &Interval,
        style: IntervalStyle,
    ) -> Result<Interval, AbacusError> {
        if self.lo.unit.is_affine() || self.hi.unit.is_affine() {
            return Err(AbacusError::EvaluationError(
                "cannot divide a temperature by zero".to_string(),
            ));
        }
        if other.lo.unit.is_affine() || other.hi.unit.is_affine() {
            return Err(AbacusError::AffineUnitOperation("divide"));
        }
        let sample_rhs = if other.hi.canonical > 0.0 {
            other.hi.clone()
        } else if other.lo.canonical < 0.0 {
            other.lo.clone()
        } else {
            Value::new(1.0, Arc::clone(&other.lo.unit))
        };
        let sample_unit = (&self.lo / &sample_rhs)?.unit;

        if self.has_nan() || other.has_nan() {
            return Ok(Self::from_bounds(f64::NAN, f64::NAN, &sample_unit, style));
        }

        let divisor_is_zero = other.lo.canonical == 0.0 && other.hi.canonical == 0.0;
        let dividend_is_zero = self.lo.canonical == 0.0 && self.hi.canonical == 0.0;

        let (lo_c, hi_c) = if dividend_is_zero {
            if divisor_is_zero {
                (f64::NAN, f64::NAN)
            } else {
                // 0 / x = 0 for every non-zero x in the divisor.
                (0.0, 0.0)
            }
        } else if divisor_is_zero || (other.lo.canonical < 0.0 && other.hi.canonical > 0.0) {
            (f64::NEG_INFINITY, f64::INFINITY)
        } else if other.lo.canonical == 0.0 {
            // Divisor is [0, d] with d > 0.
            if self.lo.canonical >= 0.0 {
                (self.lo.canonical / other.hi.canonical, f64::INFINITY)
            } else if self.hi.canonical <= 0.0 {
                (f64::NEG_INFINITY, self.hi.canonical / other.hi.canonical)
            } else {
                (f64::NEG_INFINITY, f64::INFINITY)
            }
        } else {
            // Divisor is [c, 0] with c < 0.
            if self.lo.canonical >= 0.0 {
                (f64::NEG_INFINITY, self.lo.canonical / other.lo.canonical)
            } else if self.hi.canonical <= 0.0 {
                (self.hi.canonical / other.lo.canonical, f64::INFINITY)
            } else {
                (f64::NEG_INFINITY, f64::INFINITY)
            }
        };

        // Finite bounds are single quotients `x / y` of endpoint values; check their exactness.
        let candidate = |v: f64| {
            if !v.is_finite() {
                return Candidate::exact(v);
            }
            for x in [self.lo.canonical, self.hi.canonical] {
                for y in [other.lo.canonical, other.hi.canonical] {
                    if y != 0.0 && x / y == v {
                        return Candidate {
                            value: v,
                            error: quotient_error(x, y, v),
                        };
                    }
                }
            }
            Candidate::unknown(v)
        };
        let (lo, hi) = enclose(&[candidate(lo_c), candidate(hi_c)]);
        Ok(Self::from_bounds(lo, hi, &sample_unit, style))
    }

    /// `[a, b] ^ [c, d]`, accounting for bases that span or touch zero.
    fn power(
        &self,
        op: &BinaryOp,
        other: &Interval,
        style: IntervalStyle,
    ) -> Result<Interval, AbacusError> {
        if !other.is_degenerate() && !self.lo.unit.is_dimensionless() {
            // A varying exponent would give each endpoint different physical dimensions.
            return Err(AbacusError::IncompatibleDimensions);
        }
        // Validate dimensions/affine rules and obtain the result unit using a safe sample.
        let sample_a = Value::new(1.0, Arc::clone(&self.lo.unit));
        let unit = op.apply(sample_a, other.lo.clone())?.unit;

        let (a, b) = (self.lo.canonical, self.hi.canonical);
        let (c, d) = (other.lo.canonical, other.hi.canonical);
        if a.is_nan() || b.is_nan() || c.is_nan() || d.is_nan() {
            return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
        }

        // Over ℝ, x^y for x < 0 is undefined on a dense subset of any non-degenerate
        // exponent interval [c, d] (irrationals & even-denominator rationals).
        if a < 0.0 && !other.is_degenerate() {
            return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
        }

        let spans_zero = a < 0.0 && b > 0.0;
        if spans_zero {
            // Exponent is degenerate (`c == d`) since `a < 0` handled non-degenerate above.
            if c < 0.0 {
                let make_cand = |x: f64, v: f64| {
                    if is_exact_power(x, c, v) {
                        Candidate::exact(v)
                    } else {
                        Candidate::unknown(v)
                    }
                };
                if c.fract() == 0.0 && c % 2.0 == 0.0 {
                    // Even negative integer: diverges to +∞ from both sides.
                    let va = arithmetic::real_powf(a, c);
                    let vb = arithmetic::real_powf(b, c);
                    let (lo, _) = enclose(&[make_cand(a, va), make_cand(b, vb)]);
                    return Ok(Self::from_bounds(lo, f64::INFINITY, &unit, style));
                }
                let sign = arithmetic::real_powf(-1.0, c);
                if sign.is_nan() {
                    return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
                }
                if sign > 0.0 {
                    // Negative rational with even numerator / odd denominator (e.g. -2/3): +∞.
                    let va = arithmetic::real_powf(a, c);
                    let vb = arithmetic::real_powf(b, c);
                    let (lo, _) = enclose(&[make_cand(a, va), make_cand(b, vb)]);
                    return Ok(Self::from_bounds(lo, f64::INFINITY, &unit, style));
                }
                return Ok(Self::from_bounds(
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    &unit,
                    style,
                ));
            }
        }

        // Negative base touching zero from below (`[a, 0]`, `a < 0`) with negative exponent.
        if a < 0.0 && b == 0.0 && c < 0.0 {
            let va = arithmetic::real_powf(a, c);
            if va.is_nan() {
                return Ok(Self::from_bounds(f64::NAN, f64::NAN, &unit, style));
            }
            let sign = arithmetic::real_powf(-1.0, c);
            let ca = if is_exact_power(a, c, va) {
                Candidate::exact(va)
            } else {
                Candidate::unknown(va)
            };
            let (lo_a, hi_a) = enclose(&[ca]);
            return if sign > 0.0 {
                // Approaches +∞ as x → 0⁻ (even integer or even-numerator odd-denom rational).
                Ok(Self::from_bounds(lo_a, f64::INFINITY, &unit, style))
            } else {
                // Approaches -∞ as x → 0⁻ (odd integer or odd-numerator odd-denom rational).
                Ok(Self::from_bounds(f64::NEG_INFINITY, hi_a, &unit, style))
            };
        }

        let mut candidates = [Candidate::exact(0.0); 6];
        let mut len = 0usize;
        let ys: &[f64] = if other.is_degenerate() { &[c] } else { &[c, d] };
        let xs: &[f64] = if self.is_degenerate() { &[a] } else { &[a, b] };
        for &x in xs {
            for &y in ys {
                let v = arithmetic::real_powf(x, y);
                if v.is_infinite() && x != 0.0 && x.is_finite() && y.is_finite() {
                    return Err(AbacusError::EvaluationError(
                        "result overflows the largest representable number (~1.8e308)".to_string(),
                    ));
                }
                candidates[len] = if is_exact_power(x, y, v) {
                    Candidate::exact(v)
                } else {
                    Candidate::unknown(v)
                };
                len += 1;
            }
        }
        if spans_zero {
            for &y in ys {
                candidates[len] = Candidate::exact(0.0f64.powf(y));
                len += 1;
            }
        }
        let (lo, hi) = enclose(&candidates[..len]);
        Ok(Self::from_bounds(lo, hi, &unit, style))
    }

    /// `[a, b] % [c, d]`: any remainder is bounded in magnitude by the largest divisor.
    fn remainder(
        &self,
        op: &BinaryOp,
        other: &Interval,
        style: IntervalStyle,
    ) -> Result<Interval, AbacusError> {
        if self.lo.unit.is_affine() || other.lo.unit.is_affine() {
            return Err(AbacusError::AffineUnitOperation("compute modulo of"));
        }
        if other.contains_zero() {
            return Err(AbacusError::EvaluationError(
                "modulo by zero is undefined".to_string(),
            ));
        }
        if !self.all_finite() || !other.all_finite() {
            return Err(AbacusError::EvaluationError(
                "modulo requires finite operands".to_string(),
            ));
        }
        let unit = Arc::clone(&self.lo.unit);
        let scale = if self.lo.unit.is_compatible_with(&other.lo.unit) {
            1.0
        } else if other.lo.unit.is_plain_number() {
            self.lo.unit.scalar
        } else {
            return Err(AbacusError::IncompatibleDimensions);
        };

        if self.is_degenerate() && other.is_degenerate() {
            let res = op.apply(self.lo.clone(), other.lo.clone())?;
            let (a, d) = (self.lo.canonical, other.lo.canonical * scale);
            let r = res.canonical;
            // Exact when dividend and divisor are exact integers within 2^53.
            let c = if a.fract() == 0.0
                && d.fract() == 0.0
                && a.abs() < 9_007_199_254_740_992.0
                && d.abs() < 9_007_199_254_740_992.0
            {
                Candidate::exact(r)
            } else {
                Candidate::unknown(r)
            };
            let (lo, hi) = enclose(&[c]);
            return Ok(Self::from_bounds(lo, hi, &res.unit, style));
        }

        let d_lo = other.lo.canonical * scale;
        let d_hi = other.hi.canonical * scale;
        let m = d_lo.abs().max(d_hi.abs());
        let (a, b) = (self.lo.canonical, self.hi.canonical);
        let (lo, hi) = if a >= 0.0 && d_lo > 0.0 {
            if b < d_lo { (a, b) } else { (0.0, b.min(m)) }
        } else if d_lo > 0.0 {
            (0.0, m)
        } else if d_hi < 0.0 {
            (-m, 0.0)
        } else {
            (-m, m)
        };
        Ok(Self::from_bounds(lo, hi, &unit, style))
    }

    /// Applies a unary operator to both endpoints and reorders them.
    ///
    /// This is an enclosure only for monotonic operators, which all built-in unary operators
    /// (`-`, `sqrt`, `cbrt`, `!`, `++`, `--`) are. Inexact endpoints are rounded outward,
    /// including large integer-valued floats such as `23!`.
    pub fn apply_unary(&self, op: &UnaryOp) -> Result<Interval, AbacusError> {
        let a = op.apply(self.lo.clone())?;
        let b = op.apply(self.hi.clone())?;

        let error_of = |orig: &Value, res: &Value| -> f64 {
            if !res.canonical.is_finite() {
                return 0.0;
            }
            match op.alias {
                "-" if !orig.unit.is_affine() && res.canonical == -orig.canonical => 0.0,
                "sqrt" if !orig.unit.is_affine() => {
                    let s = res.canonical;
                    if s < SUBNORMAL_ERROR_GUARD {
                        f64::NAN
                    } else {
                        (-s).mul_add(s, orig.canonical)
                    }
                }
                "cbrt" if !orig.unit.is_affine() => {
                    let r = res.canonical;
                    if r.fract() == 0.0 && r.abs() <= 264_224.0 && r * r * r == orig.canonical {
                        0.0
                    } else {
                        f64::NAN
                    }
                }
                "++" if !orig.unit.is_affine() => {
                    sum_error(orig.canonical, orig.unit.scalar, res.canonical)
                }
                "--" if !orig.unit.is_affine() => {
                    sum_error(orig.canonical, -orig.unit.scalar, res.canonical)
                }
                "!" => {
                    let n = orig.canonical;
                    if n.fract() == 0.0 && (0.0..=22.0).contains(&n) {
                        0.0
                    } else {
                        f64::NAN
                    }
                }
                _ => f64::NAN,
            }
        };

        let ca = Candidate {
            value: a.canonical,
            error: error_of(&self.lo, &a),
        };
        let cb = Candidate {
            value: b.canonical,
            error: error_of(&self.hi, &b),
        };
        let (lo_c, hi_c) = enclose(&[ca, cb]);
        Ok(Self::from_bounds(lo_c, hi_c, &a.unit, self.style))
    }

    /// Converts both endpoints to `unit`.
    pub fn convert_to(&self, unit: Arc<Unit>) -> Result<Interval, AbacusError> {
        let lo = self.lo.convert_to(Arc::clone(&unit))?;
        let hi = self.hi.convert_to(unit)?;
        if lo.canonical.is_nan() || hi.canonical.is_nan() || lo.canonical <= hi.canonical {
            Ok(Interval {
                lo,
                hi,
                style: self.style,
            })
        } else {
            Ok(Interval {
                lo: hi,
                hi: lo,
                style: self.style,
            })
        }
    }

    /// Reduces both endpoints to a derived unit where possible (see [`Value::to_derived`]).
    pub fn to_derived(&self, registry: &UnitRegistry) -> Result<Interval, AbacusError> {
        let mut out = self.clone();
        out.to_derived_in_place(registry);
        Ok(out)
    }

    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn to_derived_in_place(&mut self, registry: &UnitRegistry) {
        self.lo.to_derived_in_place(registry);
        self.hi.to_derived_in_place(registry);
    }

    /// Simplifies the displayed unit of both endpoints.
    pub fn simplify_unit_display(&mut self, registry: &UnitRegistry) {
        self.simplify_unit_display_with_options(registry, true);
    }

    pub(crate) fn simplify_unit_display_with_options(
        &mut self,
        registry: &UnitRegistry,
        consolidate: bool,
    ) {
        // Never nudge interval canonical bounds via `align_amount` so outward rounding holds.
        self.lo
            .simplify_unit_display_without_align(registry, consolidate);
        self.hi
            .simplify_unit_display_without_align(registry, consolidate);
    }

    /// Formats the interval as `[lo, hi]` or `lo..hi`, depending on its style.
    #[must_use]
    pub fn to_display(&self) -> String {
        self.to_string()
    }

    /// Formats the interval directly into `out` without allocating.
    pub fn write_display(&self, out: &mut impl fmt::Write) -> fmt::Result {
        self.write_display_styled(out, UnitStyle::default(), false)
    }

    #[must_use]
    pub(crate) fn to_display_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.write_display_styled(&mut out, unit_style, false);
        out
    }

    pub(crate) fn write_display_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        // Bounds print exactly so one-ulp outward rounding stays visible.
        self.write_with(out, |v, w| {
            v.fmt_with_options(w, false, unit_style, thousands)
        })
    }

    /// Rounds both endpoints to `sig_figs` significant figures.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn round_to_sig_figs(&self, sig_figs: usize) -> Self {
        Self {
            lo: self.lo.round_to_sig_figs(sig_figs),
            hi: self.hi.round_to_sig_figs(sig_figs),
            style: self.style,
        }
    }

    /// Formats the interval with `sig_figs` significant figures on each endpoint.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn to_display_with_sig_figs(&self, sig_figs: usize) -> String {
        self.to_display_with_sig_figs_styled(sig_figs, UnitStyle::default())
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn to_display_with_sig_figs_styled(
        &self,
        sig_figs: usize,
        unit_style: UnitStyle,
    ) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.write_display_with_sig_figs_styled(&mut out, sig_figs, unit_style, false);
        out
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn write_display_with_sig_figs_styled(
        &self,
        out: &mut impl fmt::Write,
        sig_figs: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_with_sig_figs_styled(w, sig_figs, unit_style, thousands)
        })
    }

    /// The same interval with a different display style.
    #[must_use]
    pub fn with_style(mut self, style: IntervalStyle) -> Self {
        self.style = style;
        self
    }

    /// Rounds both endpoints to `decimals` decimal places.
    #[must_use]
    pub fn round_to_decimals(&self, decimals: usize) -> Self {
        Self {
            lo: self.lo.round_to_decimals(decimals),
            hi: self.hi.round_to_decimals(decimals),
            style: self.style,
        }
    }

    /// Formats the interval with `decimals` decimal places on each endpoint.
    #[must_use]
    pub fn to_display_with_decimals(&self, decimals: usize) -> String {
        self.to_display_with_decimals_styled(decimals, UnitStyle::default())
    }

    pub(crate) fn to_display_with_decimals_styled(
        &self,
        decimals: usize,
        unit_style: UnitStyle,
    ) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.write_display_with_decimals_styled(&mut out, decimals, unit_style, false);
        out
    }

    pub(crate) fn write_display_with_decimals_styled(
        &self,
        out: &mut impl fmt::Write,
        decimals: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_with_decimals_styled(w, decimals, unit_style, thousands)
        })
    }

    fn write_with<W: fmt::Write>(
        &self,
        out: &mut W,
        mut f: impl FnMut(&Value, &mut W) -> fmt::Result,
    ) -> fmt::Result {
        match self.style {
            IntervalStyle::Bracket => {
                out.write_char('[')?;
                f(&self.lo, out)?;
                out.write_str(", ")?;
                f(&self.hi, out)?;
                out.write_char(']')
            }
            IntervalStyle::Range => {
                f(&self.lo, out)?;
                out.write_str("..")?;
                f(&self.hi, out)
            }
        }
    }

    /// Formats the interval with both endpoints in scientific notation.
    #[must_use]
    pub fn to_display_scientific(&self) -> String {
        self.to_display_scientific_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_scientific_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.write_display_scientific_styled(&mut out, unit_style);
        out
    }

    pub(crate) fn write_display_scientific_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        self.write_with(out, |v, w| v.write_display_scientific_styled(w, unit_style))
    }

    /// Formats the interval with both endpoints in engineering notation.
    #[must_use]
    pub fn to_display_engineering(&self) -> String {
        self.to_display_engineering_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_engineering_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.write_display_engineering_styled(&mut out, unit_style);
        out
    }

    pub(crate) fn write_display_engineering_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_engineering_styled(w, unit_style)
        })
    }

    /// Applies unit display overrides to both endpoints.
    #[must_use]
    pub fn with_display_override(
        &self,
        overrides: &std::collections::HashMap<String, String>,
    ) -> Self {
        Self {
            lo: self.lo.with_display_override(overrides),
            hi: self.hi.with_display_override(overrides),
            style: self.style,
        }
    }
}

impl fmt::Display for Interval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_display(f)
    }
}

impl PartialEq for Interval {
    fn eq(&self, other: &Self) -> bool {
        self.lo == other.lo && self.hi == other.hi
    }
}
