use crate::error::AbacusError;
use crate::registry::UnitRegistry;
use crate::units::dimensions::Dimensions;
use crate::units::unit::{Unit, UnitExpr, UnitStyle};

use std::{
    fmt::{self, Write as _},
    ops::{Add, Div, Mul, Sub},
    sync::{Arc, OnceLock},
};

/// Upper bound on formatted decimal places / significant figures to prevent OOM from
/// untrusted CLI/REPL precision arguments (`f64` only has ~17 significant digits).
pub const MAX_FORMAT_PRECISION: usize = 100;

/// A quantity: a magnitude in canonical SI units plus the unit it is displayed in.
///
/// # Affine units (°C, °F)
///
/// Affine temperatures follow these rules:
/// - `-10 °C`, `2 * 10 °C`, `20 °C / 2` scale the displayed amount (`-10 °C`, `20 °C`, `10 °C`).
/// - `°C - °C` yields a temperature *difference* in kelvin (`°F - °F` in degrees Rankine).
/// - `°C ± K` (or `°C ± n`) shifts the temperature by a difference and stays in `°C`.
/// - `°C + °C`, `°C * m`, and powers of affine units are errors.
///
/// # Examples
///
/// ```rust
/// # #[cfg(feature = "units")] {
/// use abacus::Abacus;
///
/// let abacus = Abacus::standard();
/// let length = abacus.units().value(5.0, "km").unwrap();
/// assert_eq!(length.to_display(), "5 km");
/// assert_eq!(length.canonical, 5000.0);
/// # }
/// ```
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Value {
    pub canonical: f64,
    pub unit: Arc<Unit>,
}

/// Values are equal when they are the same quantity: equal dimensions and exactly equal
/// canonical (SI) magnitudes, whatever unit they are shown in (`5 km == 5000 m`). NaN is never
/// equal. Use [`Value::approx_eq`] to allow for rounding.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.unit.dimensions == other.unit.dimensions && self.canonical == other.canonical
    }
}

/// Results of addition/subtraction smaller than this (relative to the operands) are
/// floating-point cancellation noise and are snapped to zero (`0.1 + 0.2 - 0.3` → `0`).
const CANCELLATION_EPSILON: f64 = 4.0 * f64::EPSILON;

/// Snaps a tiny `a ± b` result to zero when it is cancellation noise. Whole-number operands
/// are exempt: their sum/difference is computed exactly, so a small result is real
/// (`9007199254740992 - 9007199254740991` = 1).
#[inline]
pub(crate) fn snap_cancellation_if(snap: bool, result: f64, a: f64, b: f64) -> f64 {
    if snap
        && result != 0.0
        && result.is_finite()
        && !(a.fract() == 0.0 && b.fract() == 0.0)
        && result.abs() <= CANCELLATION_EPSILON * a.abs().max(b.abs())
    {
        0.0
    } else {
        result
    }
}

impl Value {
    /// Whether `self` and `other` are the same quantity to within a relative tolerance:
    /// equal dimensions and `|a - b| <= rel_tol * max(|a|, |b|)` on the canonical magnitudes
    /// (equal infinities match; NaN never does).
    ///
    /// ```rust
    /// # #[cfg(feature = "units")] {
    /// use abacus::Abacus;
    ///
    /// let calc = Abacus::standard();
    /// let a = calc.eval_scalar("0.1 m + 0.2 m").unwrap();
    /// let b = calc.eval_scalar("30 cm").unwrap();
    /// assert!(a.approx_eq(&b, 1e-12));
    /// # }
    /// ```
    #[must_use]
    pub fn approx_eq(&self, other: &Value, rel_tol: f64) -> bool {
        let (a, b) = (self.canonical, other.canonical);
        self.unit.dimensions == other.unit.dimensions
            && (a == b || (a - b).abs() <= rel_tol * a.abs().max(b.abs()))
    }

    #[must_use]
    pub fn new(value: f64, unit: Arc<Unit>) -> Self {
        Self {
            canonical: value * unit.scalar + unit.offset,
            unit,
        }
    }

    /// [`Value::new`] for an amount the user wrote: fails if a finite amount overflows once
    /// converted to the unit's base (`1e307 mi`), as `1e200 * 1e200` does.
    pub(crate) fn checked_new(value: f64, unit: Arc<Unit>) -> Result<Self, AbacusError> {
        let v = Self::new(value, unit);
        if value.is_finite() && !v.canonical.is_finite() {
            return Err(overflow_error());
        }
        Ok(v)
    }

    /// A dimensionless value.
    #[must_use]
    pub fn dimensionless(val: f64) -> Self {
        Self {
            canonical: val,
            unit: Unit::dimensionless_arc(),
        }
    }

    /// The amount in the display unit: `(canonical − offset) / scalar`.
    #[inline]
    #[must_use]
    pub fn amount(&self) -> f64 {
        let diff = self.canonical - self.unit.offset;
        // Removing an affine offset can leave rounding noise where the reading is exactly the
        // zero point (`491.67 °R in °C` is 273.15000000000006 K - 273.15 K): that is 0.
        if self.unit.offset != 0.0 && diff.abs() <= 4.0 * f64::EPSILON * self.unit.offset.abs() {
            return 0.0;
        }
        diff / self.unit.scalar
    }

    /// Builds a `Value` from a magnitude that is already canonical.
    #[inline]
    #[must_use]
    pub fn from_canonical(canonical: f64, unit: Arc<Unit>) -> Self {
        Self { canonical, unit }
    }

    pub fn convert_to(&self, unit: Arc<Unit>) -> Result<Self, AbacusError> {
        if !self.unit.is_compatible_with(&unit) {
            // A bare number takes on the target unit (`15 to kg`). Dimensionless quantities that
            // carry a unit (`3 %`, `2 rad`) have a meaning of their own and do not.
            if self.unit.is_plain_number() {
                let amount = self.amount();
                return Self::checked_new(amount, unit);
            }
            return Err(AbacusError::IncompatibleDimensions);
        }

        let converted = Self {
            canonical: self.canonical,
            unit,
        };
        // `1e300 m in nm` is 1e309 nm, past the largest f64.
        if self.canonical.is_finite() && !converted.amount().is_finite() {
            return Err(overflow_error());
        }
        Ok(converted)
    }

    pub fn to(&self, registry: &UnitRegistry, symbol: &str) -> Result<Self, AbacusError> {
        self.convert_to(registry.unit(symbol)?)
    }

    /// Reduces a composite unit to a matching derived SI unit (`kg*m/s^2` → `N`).
    ///
    /// Units the user wrote as a single symbol (`1 atm`, `3 GHz`) are left alone, as are
    /// composites containing dimensionless angle-like units (`rad/s` stays `rad/s`, not `Hz`).
    pub fn to_derived(&self, registry: &UnitRegistry) -> Result<Self, AbacusError> {
        let mut out = self.clone();
        out.to_derived_in_place(registry);
        Ok(out)
    }

    /// In-place version of [`Value::to_derived`], avoiding cloning `Arc<Unit>` on no-ops
    /// and checking the 15-entry derived table before scanning display symbols.
    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn to_derived_in_place(&mut self, registry: &UnitRegistry) {
        if self.unit.is_dimensionless() || self.unit.display.is_atomic() || self.unit.is_affine() {
            return;
        }
        let Some(derived_unit) = registry.find_unit_by_dimensions(&self.unit.dimensions) else {
            return;
        };
        let has_dimensionless_symbol = self
            .unit
            .display
            .numerator
            .iter()
            .chain(self.unit.display.denominator.iter())
            .any(|sym| registry.get(sym).is_some_and(|u| u.is_dimensionless()));
        if !has_dimensionless_symbol {
            self.unit = derived_unit;
        }
    }

    #[must_use]
    pub fn to_display(&self) -> String {
        self.to_display_styled(UnitStyle::default())
    }

    /// Formats the value directly into `out` without allocating.
    pub fn write_display(&self, out: &mut impl fmt::Write) -> fmt::Result {
        self.write_display_styled(out, UnitStyle::default(), false)
    }

    /// Formats the value using `unit_style` for composite units.
    #[must_use]
    pub fn to_display_styled(&self, unit_style: UnitStyle) -> String {
        // Format on the stack, then allocate the result once at its exact size.
        let mut buf = StackStr::new();
        let _ = self.write_display_styled(&mut buf, unit_style, false);
        buf.as_str().to_string()
    }

    pub(crate) fn write_display_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.fmt_with_options(out, true, unit_style, thousands)
    }

    #[must_use]
    pub fn to_units_display(&self) -> String {
        self.unit.display.render()
    }

    pub fn simplify_unit_display(&mut self, unit_registry: &UnitRegistry) {
        self.simplify_unit_display_with_options(unit_registry, true);
    }

    /// Simplifies the displayed unit. With `consolidate`, units of the same dimension are
    /// merged; it is off when the user asked for a specific target unit.
    pub(crate) fn simplify_unit_display_with_options(
        &mut self,
        unit_registry: &UnitRegistry,
        consolidate: bool,
    ) {
        self.simplify_unit_display_inner(unit_registry, consolidate, true);
    }

    /// Like [`Self::simplify_unit_display_with_options`], without nudging `canonical`
    /// (used for intervals so outward-rounded bounds are never pulled inward).
    pub(crate) fn simplify_unit_display_without_align(
        &mut self,
        unit_registry: &UnitRegistry,
        consolidate: bool,
    ) {
        self.simplify_unit_display_inner(unit_registry, consolidate, false);
    }

    fn simplify_unit_display_inner(
        &mut self,
        unit_registry: &UnitRegistry,
        consolidate: bool,
        align: bool,
    ) {
        if self.unit.display.is_empty()
            || (self.unit.display.is_atomic() && self.unit.display.numerator[0] != "dimensionless")
        {
            return;
        }
        // Fast path for simple ratios (`m/s`, `km/h`, `$/h`): 1 numerator and 1 denominator
        // with distinct dimensions and exact scalar cannot simplify further, skipping two
        // `UnitExpr::simplified()` passes and a `Unit` clone.
        if let ([num], [den]) = (
            self.unit.display.numerator.as_slice(),
            self.unit.display.denominator.as_slice(),
        ) && num != "dimensionless"
            && den != "dimensionless"
            && num != den
            && !num.contains('^')
            && !den.contains('^')
            && let (Some(u1), Some(u2)) = (unit_registry.get(num), unit_registry.get(den))
            && u1.dimensions != u2.dimensions
        {
            let exact = u1.scalar / u2.scalar;
            if exact == self.unit.scalar || !exact.is_finite() || exact == 0.0 {
                return;
            }
        }
        let unit = self
            .unit
            .simplify_display_with_options(|sym| unit_registry.get(sym), consolidate);
        if unit != *self.unit {
            let old_amount = self.amount();
            let factor = unit.scalar / self.unit.scalar;
            self.unit = if unit.is_plain_number() {
                Unit::dimensionless_arc()
            } else {
                Arc::new(unit)
            };
            if align && factor != 1.0 {
                self.align_amount(snap_float_noise(old_amount / snap_float_noise(factor)));
            }
        }
    }

    /// Re-expressing an amount in a different display unit divides by a product of
    /// inexact conversion factors, which leaves noise in the last bits (`0.0009999999999999998`
    /// instead of `0.001`). Nudge `canonical` by at most a few ULPs so `amount()` equals `target`,
    /// the amount computed directly from the previous display. Leaves `canonical` unchanged if
    /// no nearby value round-trips.
    fn align_amount(&mut self, target: f64) {
        const MAX_NUDGE_ULPS: usize = 8;
        if !target.is_finite() || !self.canonical.is_finite() || self.amount() == target {
            return;
        }
        let amount_of = |canonical: f64| (canonical - self.unit.offset) / self.unit.scalar;
        let start = target * self.unit.scalar + self.unit.offset;
        if (start - self.canonical).abs() > 1e-14 * self.canonical.abs() {
            return;
        }
        let (mut up, mut down) = (start, start);
        for _ in 0..=MAX_NUDGE_ULPS {
            for candidate in [up, down] {
                if amount_of(candidate) == target {
                    self.canonical = candidate;
                    return;
                }
            }
            up = up.next_up();
            down = down.next_down();
        }
    }

    #[must_use]
    pub fn to_human_display(&self) -> String {
        if self.unit.dimensions == Dimensions::TIME {
            format_human_duration(self.canonical)
        } else {
            self.to_display()
        }
    }

    /// Rounds the displayed amount to `sig_figs` significant figures.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn round_to_sig_figs(&self, sig_figs: usize) -> Self {
        let amt = self.amount();
        let rounded_amt = round_f64_sig_figs(amt, sig_figs);
        let new_canonical = rounded_amt * self.unit.scalar + self.unit.offset;
        Self {
            canonical: new_canonical,
            unit: Arc::clone(&self.unit),
        }
    }

    /// Formats the value with `sig_figs` significant figures.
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
        let mut s = String::with_capacity(32);
        let _ = self.write_display_with_sig_figs_styled(&mut s, sig_figs, unit_style, false);
        s
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn write_display_with_sig_figs_styled(
        &self,
        out: &mut impl fmt::Write,
        sig_figs: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        let mut num = StackStr::new();
        write_f64_sig_figs(&mut num, self.amount(), sig_figs.min(MAX_FORMAT_PRECISION))?;
        if self.unit.display.is_empty() {
            return if thousands {
                write_number_with_thousands(out, num.as_str())
            } else {
                out.write_str(num.as_str())
            };
        }
        let mut unit_buf = StackStr::new();
        self.unit.display.write_styled(&mut unit_buf, unit_style)?;
        write_with_unit_opt(out, num.as_str(), unit_buf.as_str(), thousands)
    }

    /// Rounds the displayed amount to `decimals` decimal places.
    ///
    /// Values too large for the requested precision to matter (or that would overflow when
    /// scaled) are returned unchanged.
    #[must_use]
    pub fn round_to_decimals(&self, decimals: usize) -> Self {
        let amt = self.amount();
        let Ok(exp) = i32::try_from(decimals) else {
            return self.clone();
        };
        if !amt.is_finite() || amt == 0.0 {
            return self.clone();
        }
        // Beyond 2^53 every f64 is already an integer, so rounding is a no-op.
        let rounded_amt = round_half_away_decimal(amt, exp);
        if !rounded_amt.is_finite() {
            return self.clone();
        }
        let new_canonical = rounded_amt * self.unit.scalar + self.unit.offset;
        Self {
            canonical: new_canonical,
            unit: Arc::clone(&self.unit),
        }
    }

    /// Formats the value with `decimals` decimal places.
    #[must_use]
    pub fn to_display_with_decimals(&self, decimals: usize) -> String {
        self.to_display_with_decimals_styled(decimals, UnitStyle::default())
    }

    pub(crate) fn to_display_with_decimals_styled(
        &self,
        decimals: usize,
        unit_style: UnitStyle,
    ) -> String {
        let mut s = String::with_capacity(32);
        let _ = self.write_display_with_decimals_styled(&mut s, decimals, unit_style, false);
        s
    }

    pub(crate) fn write_display_with_decimals_styled(
        &self,
        out: &mut impl fmt::Write,
        decimals: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        let precision = decimals.min(MAX_FORMAT_PRECISION);
        let mut num = StackStr::new();
        write!(num, "{:.precision$}", self.amount())?;
        if self.unit.display.is_empty() {
            return if thousands {
                write_number_with_thousands(out, num.as_str())
            } else {
                out.write_str(num.as_str())
            };
        }
        let mut unit_buf = StackStr::new();
        self.unit.display.write_styled(&mut unit_buf, unit_style)?;
        write_with_unit_opt(out, num.as_str(), unit_buf.as_str(), thousands)
    }

    /// Formats the value in scientific notation.
    #[must_use]
    pub fn to_display_scientific(&self) -> String {
        self.to_display_scientific_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_scientific_styled(&self, unit_style: UnitStyle) -> String {
        let mut s = String::with_capacity(32);
        let _ = self.write_display_scientific_styled(&mut s, unit_style);
        s
    }

    pub(crate) fn write_display_scientific_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        if self.unit.display.is_empty() {
            return write!(out, "{:e}", self.amount());
        }
        let mut num = StackStr::new();
        write!(num, "{:e}", self.amount())?;
        let mut unit_buf = StackStr::new();
        self.unit.display.write_styled(&mut unit_buf, unit_style)?;
        write_with_unit(out, num.as_str(), unit_buf.as_str())
    }

    /// Formats the value in engineering notation (exponents are multiples of 3).
    #[must_use]
    pub fn to_display_engineering(&self) -> String {
        self.to_display_engineering_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_engineering_styled(&self, unit_style: UnitStyle) -> String {
        let mut s = String::with_capacity(32);
        let _ = self.write_display_engineering_styled(&mut s, unit_style);
        s
    }

    pub(crate) fn write_display_engineering_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        if self.unit.display.is_empty() {
            return write_engineering(out, self.amount());
        }
        let mut num = StackStr::new();
        write_engineering(&mut num, self.amount())?;
        let mut unit_buf = StackStr::new();
        self.unit.display.write_styled(&mut unit_buf, unit_style)?;
        write_with_unit(out, num.as_str(), unit_buf.as_str())
    }

    /// Formats this value broken down across a sequence of compatible non-affine units
    /// (e.g. `180 cm` across `[ft, in]` -> `"5 ft 10.866141732283465 in"`,
    /// `5000 s` across `[h, m, s]` -> `"1 h 23 m 20 s"`).
    pub fn write_compound_units(
        &self,
        out: &mut impl fmt::Write,
        units: &[Arc<Unit>],
        unit_style: UnitStyle,
        thousands: bool,
    ) -> Result<(), AbacusError> {
        if units.is_empty() {
            return Err(AbacusError::EvaluationError(
                "compound conversion requires at least one unit".to_string(),
            ));
        }
        if self.unit.is_affine() || units.iter().any(|u| u.is_affine()) {
            return Err(AbacusError::IncompatibleWithConversion(
                "affine units".to_string(),
            ));
        }
        for u in units {
            if u.dimensions != self.unit.dimensions {
                return Err(AbacusError::IncompatibleDimensions);
            }
            if !u.scalar.is_finite() || u.scalar == 0.0 {
                return Err(AbacusError::EvaluationError(
                    "invalid unit scale in compound conversion".to_string(),
                ));
            }
        }

        // Break down largest unit first whatever order the units were given in (`["in", "ft"]`
        // is `3 ft 3.37 in`, not `39 in 0.03 ft`).
        let mut sorted: Vec<&Arc<Unit>> = units.iter().collect();
        sorted.sort_by(|a, b| b.scalar.total_cmp(&a.scalar));
        if sorted.windows(2).any(|w| w[0].scalar == w[1].scalar) {
            return Err(AbacusError::EvaluationError(
                "compound conversion units must all be different sizes".to_string(),
            ));
        }
        let units: &[&Arc<Unit>] = &sorted;

        let fmt_err = |_| AbacusError::EvaluationError("formatting failed".to_string());
        if !self.canonical.is_finite() {
            return write_amount_with_unit(
                out,
                self.canonical,
                units[0],
                true,
                unit_style,
                thousands,
            )
            .map_err(fmt_err);
        }

        // Beyond 2^53 of the smallest unit, f64 can no longer resolve whole smallest units, so
        // every lower component would be rounding noise (`1e300 s` -> `2.8e296 h 0 s`).
        const MAX_EXACT: f64 = 9_007_199_254_740_992.0;
        let last_idx = units.len() - 1;
        if self.canonical.abs() / units[last_idx].scalar > MAX_EXACT {
            return Err(AbacusError::EvaluationError(format!(
                "value is too large to break down into {} without losing precision",
                units
                    .iter()
                    .map(|u| u.display.render())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }

        // Break down the absolute value, then put a single sign in front of the whole breakdown:
        // `-5000 s` -> `-1 h 23 min 20 s`, meaning -(1 h 23 min 20 s).
        let mut body = String::with_capacity(32);
        let mut remaining = self.canonical.abs();
        let mut any_nonzero = false;
        for (i, u) in units.iter().enumerate() {
            if i < last_idx {
                let raw = snap_float_noise(remaining / u.scalar);
                let whole = raw.trunc();
                if whole != 0.0 {
                    if !body.is_empty() {
                        body.push(' ');
                    }
                    write_amount_with_unit(&mut body, whole, u, true, unit_style, thousands)
                        .map_err(fmt_err)?;
                    any_nonzero = true;
                    let used = whole * u.scalar;
                    let diff = remaining - used;
                    remaining = if diff <= 4.0 * f64::EPSILON * remaining.max(used) {
                        0.0
                    } else {
                        diff
                    };
                }
            } else {
                if !body.is_empty() {
                    body.push(' ');
                }
                let final_amt = snap_float_noise(remaining / u.scalar);
                // `+ 0.0` normalizes a negative zero.
                let final_amt = final_amt.max(0.0) + 0.0;
                any_nonzero |= final_amt != 0.0;
                write_amount_with_unit(&mut body, final_amt, u, true, unit_style, thousands)
                    .map_err(fmt_err)?;
            }
        }
        if self.canonical < 0.0 && any_nonzero {
            out.write_char('-').map_err(fmt_err)?;
        }
        out.write_str(&body).map_err(fmt_err)?;

        Ok(())
    }

    /// Formats this value broken down across `units` into a `String`
    /// (see [`Value::write_compound_units`]).
    pub fn to_compound_units(&self, units: &[Arc<Unit>]) -> Result<String, AbacusError> {
        let mut out = String::with_capacity(32);
        self.write_compound_units(&mut out, units, UnitStyle::default(), false)?;
        Ok(out)
    }

    /// Replaces the rendered unit when it matches an entry in `overrides`
    /// (`"mi/h"` -> `"mph"`).
    #[must_use]
    pub fn with_display_override(
        &self,
        overrides: &std::collections::HashMap<String, String>,
    ) -> Self {
        if overrides.is_empty() || self.unit.display.is_empty() {
            return self.clone();
        }
        let current_unit_str = self.unit.display.render();
        let replacement = overrides.get(&current_unit_str).or_else(|| {
            // Patterns written for the older rendering (`$/d`, `W/m*K`) still match.
            let legacy = legacy_unit_rendering(&current_unit_str)?;
            overrides.get(&legacy)
        });
        if let Some(replacement) = replacement {
            let mut new_unit = (*self.unit).clone();
            new_unit.display = UnitExpr::single(replacement);
            Self {
                canonical: self.canonical,
                unit: Arc::new(new_unit),
            }
        } else {
            self.clone()
        }
    }
}

/// `unit` as rendered before compound denominators were grouped and `$` was written `USD`
/// inside compound units (`USD/(m*K)` -> `$/m*K`), or `None` if that is the same text.
fn legacy_unit_rendering(unit: &str) -> Option<String> {
    let mut out = String::with_capacity(unit.len());
    let mut rest = unit;
    while let Some(i) = rest.find("USD") {
        let before = &rest[..i];
        let after = &rest[i + 3..];
        let bounded = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        out.push_str(before);
        out.push_str(
            if bounded(before.chars().last()) && bounded(after.chars().next()) {
                "$"
            } else {
                "USD"
            },
        );
        rest = after;
    }
    out.push_str(rest);
    let out = out.replace("/(", "/").replace(')', "");
    (out != unit).then_some(out)
}

/// The error for a finite calculation whose result is too large for an f64.
pub(crate) fn overflow_error() -> AbacusError {
    AbacusError::EvaluationError(
        "result overflows the largest representable number (~1.8e308)".to_string(),
    )
}

/// Whether `sym` is written before the number, as with `$` and `€`.
#[must_use]
pub fn is_prefix_symbol(sym: &str) -> bool {
    matches!(
        sym,
        "$" | "€" | "£" | "¥" | "₹" | "₩" | "₺" | "₪" | "฿" | "R$"
    )
}

/// Standard decimal places for a currency: 0 for currencies such as JPY and KRW, otherwise 2.
#[must_use]
pub fn currency_decimal_places(unit_str: &str) -> usize {
    match unit_str {
        "JPY" | "jpy" | "yen" | "¥" | "KRW" | "krw" | "won" | "₩" | "HUF" | "huf" | "IDR"
        | "idr" | "rupiah" | "ISK" | "isk" => 0,
        _ => 2,
    }
}

/// Writes `num_str` with `,` inserted every 3 digits in the integer part when the integer
/// part has at least 4 digits. Handles leading `-`/`+` and decimal `.`; leaves scientific
/// notation (`e`/`E`) and non-finite strings (`NaN`, `inf`) untouched.
pub(crate) fn write_number_with_thousands(out: &mut impl fmt::Write, num_str: &str) -> fmt::Result {
    if num_str.contains(['e', 'E']) {
        return out.write_str(num_str);
    }
    let (sign, rest) = if let Some(r) = num_str.strip_prefix('-') {
        ("-", r)
    } else if let Some(r) = num_str.strip_prefix('+') {
        ("+", r)
    } else {
        ("", num_str)
    };
    let (int_part, frac_part) = match rest.find('.') {
        Some(idx) => (&rest[..idx], Some(&rest[idx..])),
        None => (rest, None),
    };
    if int_part.len() < 4 || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return out.write_str(num_str);
    }
    out.write_str(sign)?;
    let first_group = match int_part.len() % 3 {
        0 => 3,
        r => r,
    };
    out.write_str(&int_part[..first_group])?;
    let mut pos = first_group;
    while pos < int_part.len() {
        out.write_char(',')?;
        out.write_str(&int_part[pos..pos + 3])?;
        pos += 3;
    }
    if let Some(frac) = frac_part {
        out.write_str(frac)?;
    }
    Ok(())
}

/// Writes an exact integer `value` (within `±2^53`) in the given radix (`2`, `8`, `10`, or `16`).
pub(crate) fn write_radix(
    out: &mut impl fmt::Write,
    value: f64,
    radix: u32,
) -> Result<(), AbacusError> {
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_992.0; // 2^53
    if !value.is_finite() {
        return Err(AbacusError::EvaluationError(
            "radix conversion requires a finite integer".to_string(),
        ));
    }
    if value.fract() != 0.0 {
        return Err(AbacusError::EvaluationError(
            "radix conversion requires an integer value".to_string(),
        ));
    }
    if value.abs() > MAX_EXACT_INT {
        return Err(AbacusError::EvaluationError(
            "radix conversion requires an integer within ±2^53".to_string(),
        ));
    }
    let is_neg = value < 0.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mag = value.abs() as u64;
    let res = if is_neg {
        match radix {
            16 => write!(out, "-0x{mag:x}"),
            2 => write!(out, "-0b{mag:b}"),
            8 => write!(out, "-0o{mag:o}"),
            10 => write!(out, "-{mag}"),
            _ => {
                return Err(AbacusError::EvaluationError(format!(
                    "unsupported radix: {radix}"
                )));
            }
        }
    } else {
        match radix {
            16 => write!(out, "0x{mag:x}"),
            2 => write!(out, "0b{mag:b}"),
            8 => write!(out, "0o{mag:o}"),
            10 => write!(out, "{mag}"),
            _ => {
                return Err(AbacusError::EvaluationError(format!(
                    "unsupported radix: {radix}"
                )));
            }
        }
    };
    res.map_err(|_| AbacusError::EvaluationError("formatting failed".to_string()))
}

/// Writes `amount` with its `unit` as [`format_with_unit`] does, without allocating.
fn write_with_unit<W: fmt::Write>(out: &mut W, amount: &str, unit: &str) -> fmt::Result {
    write_with_unit_opt(out, amount, unit, false)
}

/// Writes `amount` with its `unit`, optionally inserting thousands separators in `amount`.
fn write_with_unit_opt<W: fmt::Write>(
    out: &mut W,
    amount: &str,
    unit: &str,
    thousands: bool,
) -> fmt::Result {
    let write_amt = |out: &mut W, s: &str| {
        if thousands {
            write_number_with_thousands(out, s)
        } else {
            out.write_str(s)
        }
    };
    if unit.is_empty() {
        write_amt(out, amount)
    } else if is_prefix_symbol(unit) {
        if let Some(stripped) = amount.strip_prefix('-') {
            out.write_char('-')?;
            out.write_str(unit)?;
            write_amt(out, stripped)
        } else {
            out.write_str(unit)?;
            write_amt(out, amount)
        }
    } else if unit == "%" {
        write_amt(out, amount)?;
        out.write_char('%')
    } else if unit == "+%" {
        if !amount.starts_with('-') {
            out.write_char('+')?;
        }
        write_amt(out, amount)?;
        out.write_char('%')
    } else {
        write_amt(out, amount)?;
        out.write_char(' ')?;
        out.write_str(unit)
    }
}

/// Whether `v` is an integer up to float noise (a few ulps). A fixed relative tolerance such
/// as 1e-12 would be far too loose for large values: `9460730472580.8` is 8e-14 from an
/// integer relatively, but its `.8` is a real digit.
fn is_near_integer(v: f64) -> bool {
    (v - v.round()).abs() <= 4.0 * f64::EPSILON * v.abs()
}

/// Writes `v` as [`format_number`] / [`format_number_exact`] would, without allocating.
fn write_number<W: fmt::Write>(out: &mut W, v: f64, denoise: bool) -> fmt::Result {
    if !v.is_finite() {
        return write!(out, "{v}");
    }
    if v == 0.0 {
        return out.write_str("0");
    }
    let v = if denoise { denoised(v) } else { v };
    let a = v.abs();
    if !(1e-6..1e21).contains(&a) {
        return write!(out, "{v:e}");
    }
    // Every f64 at or above 2^53 is an integer, but the shortest round-trip form pads it with
    // zeros (`nCr(60, 30)` shows ...420 for the stored ...424); write its exact digits.
    if a >= 9_007_199_254_740_992.0 {
        return write!(out, "{v:.0}");
    }
    if denoise && is_near_integer(v) {
        let r = v.round();
        write!(out, "{r}")
    } else {
        write!(out, "{v}")
    }
}

/// Hides float noise: when `v`'s shortest round-trip form needs 16+ significant digits but a
/// rendering with at most [`NOISE_MAX_DIGITS`] digits is within 2 ulps of `v`, returns the float
/// nearest that short rendering; otherwise `v` itself.
///
/// The digit cap is what separates noise from real precision: a genuinely 16–17 digit value
/// (like `pi * 25`) almost never sits within 2 ulps of a 12-digit decimal, while accumulated
/// rounding error on a short decimal (`0.1 + 0.2`, `5 lb in kg`) always does.
fn denoised(v: f64) -> f64 {
    // Whole numbers are exact; snapping `1e20 + 16384` to `1e20` would hide a real difference.
    if v.fract() == 0.0 {
        return v;
    }
    let mut sci = StackStr::new();
    let _ = write!(sci, "{v:e}");
    let mantissa = sci.as_str().split('e').next().unwrap_or("");
    let sig_digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    if sig_digits < 16 {
        return v;
    }
    // The decimal exponent is the same for every candidate, so find it once.
    #[allow(clippy::cast_possible_truncation)]
    let magnitude = v.abs().log10().floor() as i32;
    for precision in 0..NOISE_MAX_DIGITS {
        // Cheap arithmetic screen: if a `precision + 1` digit decimal is within 2 ulps of `v`,
        // `v * 10^k` is within a few ulps of an integer, so rounding arithmetically lands within
        // a few ulps of `v` too. Candidates far outside that can't pass the exact check below.
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let approx = round_to_decimal_exponent(v, precision as i32 - magnitude);
        if !approx.is_finite() || ulp_distance(approx, v) > NOISE_SCREEN_ULPS {
            continue;
        }
        let mut buf = StackStr::new();
        let _ = write!(buf, "{v:.precision$e}");
        let Ok(shorter) = buf.as_str().parse::<f64>() else {
            return v;
        };
        if shorter.is_finite() && shorter.signum() == v.signum() && ulp_distance(shorter, v) <= 2 {
            return shorter;
        }
    }
    v
}

/// Maximum significant digits of a "clean" decimal that float noise is snapped back to.
const NOISE_MAX_DIGITS: usize = 12;

/// Screening tolerance for [`denoised`]; generous compared to the few ulps of error in
/// [`round_to_decimal_exponent`], so it never rejects a candidate the exact check would accept.
const NOISE_SCREEN_ULPS: u64 = 64;

/// A small stack buffer implementing [`fmt::Write`], for formatting numbers and unit symbols
/// without heap allocation. Content that doesn't fit spills to a `String`.
pub(crate) struct StackStr {
    buf: [u8; 64],
    len: usize,
    spill: Option<String>,
}

impl StackStr {
    pub(crate) const fn new() -> Self {
        Self {
            buf: [0; 64],
            len: 0,
            spill: None,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match &self.spill {
            Some(s) => s,
            // Only whole `&str`s are ever copied in, so the bytes are valid UTF-8.
            None => std::str::from_utf8(&self.buf[..self.len]).unwrap_or_default(),
        }
    }
}

impl fmt::Write for StackStr {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if let Some(spill) = &mut self.spill {
            spill.push_str(s);
        } else if self.len + s.len() <= self.buf.len() {
            self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
            self.len += s.len();
        } else {
            let mut spill = String::with_capacity(self.len + s.len() + 16);
            spill.push_str(self.as_str());
            spill.push_str(s);
            self.spill = Some(spill);
        }
        Ok(())
    }
}

/// Number of representable doubles between two finite values of the same sign.
fn ulp_distance(a: f64, b: f64) -> u64 {
    a.abs().to_bits().abs_diff(b.abs().to_bits())
}

fn write_engineering<W: fmt::Write>(out: &mut W, val: f64) -> fmt::Result {
    if !val.is_finite() || val == 0.0 {
        return write!(out, "{val}");
    }
    // Work on the shortest decimal digits (`d.ddd e X`) and move the decimal point, so tiny and
    // huge values never divide by a power of ten that underflows or overflows (`1e-310`).
    let mut sci = StackStr::new();
    write!(sci, "{:e}", denoised(val))?;
    let Some((mantissa, exp)) = sci.as_str().split_once('e') else {
        return write!(out, "{val}");
    };
    let Ok(exp) = exp.parse::<i32>() else {
        return write!(out, "{val}");
    };
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    let mut digits = StackStr::new();
    for c in mantissa.chars().filter(char::is_ascii_digit) {
        digits.write_char(c)?;
    }
    let digits = digits.as_str();
    let eng_exp = exp - exp.rem_euclid(3);
    // Digits before the decimal point: 1 to 3.
    let int_len = usize::try_from(exp - eng_exp).unwrap_or(0) + 1;
    out.write_str(sign)?;
    if digits.len() <= int_len {
        out.write_str(digits)?;
        for _ in digits.len()..int_len {
            out.write_char('0')?;
        }
    } else {
        out.write_str(&digits[..int_len])?;
        out.write_char('.')?;
        out.write_str(&digits[int_len..])?;
    }
    if eng_exp != 0 {
        write!(out, "e{eng_exp}")?;
    }
    Ok(())
}

/// Snaps a value that is within float noise of a 12-significant-figure value
/// (`ft/in` = `12.000000000000002`) to that value. Genuine long fractions such as
/// `1/12` differ from their 12-figure rounding by far more than the tolerance and are kept.
pub(crate) fn snap_float_noise(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    #[allow(clippy::cast_possible_truncation)]
    let magnitude = value.abs().log10().floor() as i32;
    let Some(k) = 11i32.checked_sub(magnitude) else {
        return value;
    };
    let snapped = round_to_decimal_exponent(value, k);
    if (snapped - value).abs() <= 1e-14 * value.abs() {
        snapped
    } else {
        value
    }
}

/// `val` rounded to `k` decimal places (a multiple of `10^-k`; `k` may be negative) for display.
///
/// Rounds the number's shortest decimal form, which is what was typed or what `Display` shows,
/// rather than its binary value, with halves rounded away from zero: `0.285` and `2.675` to two
/// places are `0.29` and `2.68`, and `-0.125` is `-0.13`. (Rounding the binary value instead
/// gives `0.28` and `2.68`, since `0.285` is stored as `0.28499999…`.)
pub(crate) fn round_half_away_decimal(val: f64, k: i32) -> f64 {
    if !val.is_finite() || val == 0.0 {
        return val;
    }
    // Shortest round-trip digits: `d.ddd e X`.
    let mut sci = StackStr::new();
    if write!(sci, "{:e}", val.abs()).is_err() {
        return round_to_decimal_exponent(val, k);
    }
    let Some((mantissa, exp)) = sci.as_str().split_once('e') else {
        return val;
    };
    let Ok(exp) = exp.parse::<i32>() else {
        return val;
    };
    let mut digits = [0u8; 32];
    let mut len = 0;
    for b in mantissa.bytes().filter(u8::is_ascii_digit) {
        if len == digits.len() {
            return round_to_decimal_exponent(val, k);
        }
        digits[len] = b;
        len += 1;
    }
    // Significant digits that land at or before the `10^-k` place.
    let Some(keep) = exp.checked_add(1).and_then(|e| e.checked_add(k)) else {
        return val;
    };
    let keep_len = match usize::try_from(keep) {
        Ok(n) if n >= len => return val,
        Ok(n) => n,
        Err(_) => return 0.0f64.copysign(val),
    };
    let round_up = digits[keep_len] >= b'5';
    // `kept` as an integer string, plus one when rounding up (with carry).
    let mut kept = [b'0'; 33];
    kept[1..=keep_len].copy_from_slice(&digits[..keep_len]);
    if round_up {
        let mut i = keep_len;
        loop {
            if kept[i] == b'9' {
                kept[i] = b'0';
                i -= 1;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let int = std::str::from_utf8(&kept[..=keep_len]).unwrap_or("0");
    let mut text = StackStr::new();
    if write!(text, "{int}e{}", -i64::from(k)).is_err() {
        return round_to_decimal_exponent(val, k);
    }
    text.as_str()
        .parse::<f64>()
        .map_or(val, |r| r.copysign(val))
}

/// `val` rounded to a multiple of `10^-k`, using exact powers of ten where possible
/// (`10^0` to `10^22` are exact in an f64) and falling back to [`f64::powi`] / two-step
/// scaling near the exponent limits.
fn round_to_decimal_exponent(val: f64, k: i32) -> f64 {
    const EXACT: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    match usize::try_from(k.unsigned_abs())
        .ok()
        .and_then(|i| EXACT.get(i))
    {
        Some(&p) if k >= 0 => {
            let scaled = val * p;
            if !scaled.is_finite() || scaled.abs() >= 9_007_199_254_740_992.0 {
                val
            } else {
                scaled.round() / p
            }
        }
        Some(&p) => (val / p).round() * p,
        None if k > 300 => {
            // Avoid 10^k overflowing f64 for tiny inputs like 1e-305 rounded to 5 sig figs.
            let mid = 1e150;
            let rem = 10.0f64.powi(k - 150);
            if !rem.is_finite() {
                return val;
            }
            let scaled = (val * mid) * rem;
            if !scaled.is_finite() || scaled.abs() >= 9_007_199_254_740_992.0 {
                val
            } else {
                (scaled.round() / rem) / mid
            }
        }
        None if k < -300 => {
            let mid = 1e150;
            let rem = 10.0f64.powi(-k - 150);
            if !rem.is_finite() {
                return val;
            }
            ((val / mid) / rem).round() * rem * mid
        }
        None => {
            let scale = 10.0f64.powi(k);
            if !scale.is_finite() || scale == 0.0 {
                return val;
            }
            let scaled = val * scale;
            if !scaled.is_finite() || scaled.abs() >= 9_007_199_254_740_992.0 {
                val
            } else {
                scaled.round() / scale
            }
        }
    }
}

/// Rounds `val` to `sig_figs` significant figures.
#[cfg(feature = "sig-figs")]
#[must_use]
pub fn round_f64_sig_figs(val: f64, sig_figs: usize) -> f64 {
    if sig_figs == 0 || !val.is_finite() || val == 0.0 {
        return val;
    }
    #[allow(clippy::cast_possible_truncation)]
    let magnitude = val.abs().log10().floor() as i32;
    let Ok(sf) = i32::try_from(sig_figs) else {
        return val;
    };
    let Some(k) = sf.checked_sub(1).and_then(|s| s.checked_sub(magnitude)) else {
        return val;
    };
    round_half_away_decimal(val, k)
}

#[cfg(feature = "sig-figs")]
fn write_f64_sig_figs<W: fmt::Write>(out: &mut W, val: f64, sig_figs: usize) -> fmt::Result {
    let sig_figs = sig_figs.min(MAX_FORMAT_PRECISION);
    if sig_figs == 0 || !val.is_finite() {
        return write!(out, "{val}");
    }
    if val == 0.0 {
        if sig_figs > 1 {
            return write!(out, "0.{:0<width$}", "", width = sig_figs - 1);
        }
        return out.write_str("0");
    }

    let rounded = round_f64_sig_figs(val, sig_figs);
    if rounded == 0.0 {
        if sig_figs > 1 {
            return write!(out, "0.{:0<width$}", "", width = sig_figs - 1);
        }
        return out.write_str("0");
    }

    #[allow(clippy::cast_possible_truncation)]
    let magnitude = rounded.abs().log10().floor() as i32;
    let sig_figs_i32 = i32::try_from(sig_figs).unwrap_or(i32::MAX);

    if magnitude >= sig_figs_i32 - 1 {
        if rounded.abs() >= 1e15 {
            write!(out, "{:.precision$e}", rounded, precision = sig_figs - 1)
        } else {
            write!(out, "{rounded:.0}")
        }
    } else {
        #[allow(clippy::cast_sign_loss)]
        let decimals = (sig_figs_i32 - 1 - magnitude) as usize;
        if rounded.abs() < 1e-4 {
            write!(out, "{:.precision$e}", rounded, precision = sig_figs - 1)
        } else {
            write!(out, "{rounded:.decimals$}")
        }
    }
}

/// Formats a duration in seconds as `"1 day, 2 hours, 3 minutes"`.
///
/// Years are counted as 365 days. Non-finite inputs render as `"NaN seconds"`,
/// `"inf seconds"` or `"-inf seconds"`.
#[must_use]
pub fn format_human_duration(seconds_f64: f64) -> String {
    const DURATION_UNITS: &[(&str, i64)] = &[
        ("year", 31_536_000),
        ("day", 86_400),
        ("hour", 3_600),
        ("minute", 60),
        ("second", 1),
    ];

    if !seconds_f64.is_finite() {
        return format!("{seconds_f64} seconds");
    }
    let is_negative = seconds_f64 < 0.0;
    #[allow(clippy::cast_possible_truncation)]
    let mut total = seconds_f64.abs().round() as i64;
    if total == 0 {
        return "0 seconds".to_string();
    }

    let mut parts = Vec::new();
    for &(name, divisor) in DURATION_UNITS {
        let count = total / divisor;
        total %= divisor;
        if count > 0 {
            parts.push(format!(
                "{count} {name}{suffix}",
                suffix = if count == 1 { "" } else { "s" }
            ));
        }
    }

    let result = parts.join(", ");
    if is_negative {
        format!("-{result}")
    } else {
        result
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_options(f, true, UnitStyle::default(), false)
    }
}

fn write_amount_with_unit<W: fmt::Write>(
    f: &mut W,
    value: f64,
    unit: &Unit,
    denoise: bool,
    unit_style: UnitStyle,
    thousands: bool,
) -> fmt::Result {
    // Fast path for plain numbers: avoid intermediate unit and number stack buffers.
    if unit.display.is_empty() {
        if !thousands {
            return write_number(f, value, denoise);
        }
        let mut num = StackStr::new();
        write_number(&mut num, value, denoise)?;
        return write_number_with_thousands(f, num.as_str());
    }
    let mut unit_buf = StackStr::new();
    unit.display.write_styled(&mut unit_buf, unit_style)?;
    let unit_str = unit_buf.as_str();
    let is_integer = value.is_finite() && is_near_integer(value);
    let mut num = StackStr::new();
    if !is_integer
        && value.is_finite()
        && value.abs() < 1e21
        && unit.dimensions == Dimensions::CURRENCY
    {
        let dec = currency_decimal_places(unit_str);
        write!(num, "{value:.dec$}")?;
    } else {
        write_number(&mut num, value, denoise)?;
    }
    write_with_unit_opt(f, num.as_str(), unit_str, thousands)
}

impl Value {
    /// Cached dimensionless display unit for radix-formatted integers (`255 in hex` / `bin` / `oct`).
    pub(crate) fn radix_unit(radix: u32) -> Arc<Unit> {
        static HEX: OnceLock<Arc<Unit>> = OnceLock::new();
        static BIN: OnceLock<Arc<Unit>> = OnceLock::new();
        static OCT: OnceLock<Arc<Unit>> = OnceLock::new();
        let make = |sym: &str| {
            Arc::new(Unit {
                dimensions: Dimensions::DIMENSIONLESS,
                scalar: 1.0,
                offset: 0.0,
                display: UnitExpr::single(sym),
            })
        };
        match radix {
            16 => Arc::clone(HEX.get_or_init(|| make("hex"))),
            2 => Arc::clone(BIN.get_or_init(|| make("bin"))),
            8 => Arc::clone(OCT.get_or_init(|| make("oct"))),
            _ => Unit::dimensionless_arc(),
        }
    }

    #[inline]
    fn display_radix(&self) -> Option<u32> {
        if self.unit.dimensions != Dimensions::DIMENSIONLESS
            || self.unit.scalar != 1.0
            || self.unit.offset != 0.0
        {
            return None;
        }
        if self.unit.display.is_single("hex") {
            Some(16)
        } else if self.unit.display.is_single("bin") {
            Some(2)
        } else if self.unit.display.is_single("oct") {
            Some(8)
        } else {
            None
        }
    }

    pub(crate) fn fmt_with_options(
        &self,
        f: &mut impl fmt::Write,
        denoise: bool,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        if let Some(radix) = self.display_radix()
            && write_radix(f, self.canonical, radix).is_ok()
        {
            return Ok(());
        }
        write_amount_with_unit(f, self.amount(), &self.unit, denoise, unit_style, thousands)
    }
}

/// A temperature-difference unit matching the degree size of `affine` (K for °C, °R for °F).
pub(crate) fn temperature_delta_unit(affine: &Unit) -> Arc<Unit> {
    static KELVIN_DELTA: OnceLock<Arc<Unit>> = OnceLock::new();
    static RANKINE_DELTA: OnceLock<Arc<Unit>> = OnceLock::new();
    if (affine.scalar - 5.0 / 9.0).abs() < 1e-12 {
        Arc::clone(RANKINE_DELTA.get_or_init(|| {
            Arc::new(Unit {
                dimensions: Dimensions::TEMPERATURE,
                scalar: 5.0 / 9.0,
                offset: 0.0,
                display: UnitExpr::single("°R"),
            })
        }))
    } else if affine.dimensions == Dimensions::TEMPERATURE {
        Arc::clone(KELVIN_DELTA.get_or_init(|| {
            Arc::new(Unit {
                dimensions: Dimensions::TEMPERATURE,
                scalar: 1.0,
                offset: 0.0,
                display: UnitExpr::single("K"),
            })
        }))
    } else {
        Arc::new(Unit {
            dimensions: affine.dimensions,
            scalar: 1.0,
            offset: 0.0,
            display: UnitExpr::single("K"),
        })
    }
}

impl Value {
    /// Resolves the canonical operands and result unit for `+` and `-`, handling
    /// dimensionless promotion and percentage units.
    fn resolve_additive_operands(&self, rhs: &Value) -> Result<(f64, f64, Arc<Unit>), AbacusError> {
        if !self.unit.is_compatible_with(&rhs.unit) {
            if rhs.unit.is_dimensionless() && !self.unit.is_dimensionless() {
                let rhs_promoted = Value::new(rhs.amount(), Arc::clone(&self.unit));
                return Ok((
                    self.canonical,
                    rhs_promoted.canonical,
                    Arc::clone(&self.unit),
                ));
            } else if self.unit.is_dimensionless() && !rhs.unit.is_dimensionless() {
                let self_promoted = Value::new(self.amount(), Arc::clone(&rhs.unit));
                return Ok((
                    self_promoted.canonical,
                    rhs.canonical,
                    Arc::clone(&rhs.unit),
                ));
            }
            return Err(AbacusError::IncompatibleDimensions);
        }

        let unit = if self.unit.display.is_single("+%") && rhs.unit.display.is_single("%") {
            Arc::clone(&rhs.unit)
        } else {
            Arc::clone(&self.unit)
        };

        Ok((self.canonical, rhs.canonical, unit))
    }

    /// Shifts an affine temperature by `delta` (a temperature difference or a bare number of
    /// degrees), keeping the affine unit.
    fn shift_affine(affine: &Value, delta: &Value, sign: f64) -> Result<Value, AbacusError> {
        let shift = if delta.unit.dimensions == affine.unit.dimensions {
            delta.canonical
        } else if delta.unit.is_dimensionless() && !delta.unit.is_percent() {
            delta.canonical * affine.unit.scalar
        } else {
            return Err(AbacusError::IncompatibleDimensions);
        };
        Ok(Value {
            canonical: affine.canonical + sign * shift,
            unit: Arc::clone(&affine.unit),
        })
    }

    /// Scales the displayed amount of an affine value by a dimensionless factor.
    fn scale_affine(affine: &Value, factor: f64) -> Value {
        Value::new(affine.amount() * factor, Arc::clone(&affine.unit))
    }
}

impl Value {
    /// `self + rhs`. With `snap`, a result that is pure cancellation noise relative to the
    /// operands is returned as 0 (`0.1 + 0.2 - 0.3`; see [`snap_cancellation_if`]); the engine
    /// does this for scalar arithmetic unless `Abacus::with_snap_cancellation_if(snap, false)`.
    pub(crate) fn add_with(&self, rhs: &Value, snap: bool) -> Result<Value, AbacusError> {
        match (self.unit.is_affine(), rhs.unit.is_affine()) {
            (true, true) => return Err(AbacusError::AffineUnitOperation("add")),
            (true, false) => return Value::shift_affine(self, rhs, 1.0),
            (false, true) => return Value::shift_affine(rhs, self, 1.0),
            (false, false) => {}
        }

        if rhs.unit.is_percent() && !self.unit.is_percent() {
            return Ok(Value {
                canonical: self.canonical * (1.0 + rhs.canonical),
                unit: Arc::clone(&self.unit),
            });
        }
        if self.unit.is_percent() && !rhs.unit.is_percent() {
            return Ok(Value {
                canonical: rhs.canonical * (1.0 + self.canonical),
                unit: Arc::clone(&rhs.unit),
            });
        }

        let (lhs_can, rhs_can, unit) = self.resolve_additive_operands(rhs)?;
        Ok(Value {
            canonical: snap_cancellation_if(snap, lhs_can + rhs_can, lhs_can, rhs_can),
            unit,
        })
    }

    /// `self - rhs`, optionally snapping cancellation noise to 0 (see [`Value::add_with`]).
    pub(crate) fn sub_with(&self, rhs: &Value, snap: bool) -> Result<Value, AbacusError> {
        match (self.unit.is_affine(), rhs.unit.is_affine()) {
            (true, true) => {
                if !self.unit.is_compatible_with(&rhs.unit) {
                    return Err(AbacusError::IncompatibleDimensions);
                }
                let unit = temperature_delta_unit(&self.unit);
                // Same affine unit: subtract the displayed amounts (float noise from the kelvin
                // round trip removed when `snap` is enabled) so `30 °F - 20 °F` is 10 °R,
                // while exact mode (`snap == false`) preserves small ULP differences.
                if self.unit.scalar == rhs.unit.scalar && self.unit.offset == rhs.unit.offset {
                    let diff = if snap {
                        snap_float_noise(self.amount()) - snap_float_noise(rhs.amount())
                    } else {
                        self.amount() - rhs.amount()
                    };
                    return Ok(Value {
                        canonical: diff * self.unit.scalar,
                        unit,
                    });
                }
                return Ok(Value {
                    canonical: snap_cancellation_if(
                        snap,
                        self.canonical - rhs.canonical,
                        self.canonical,
                        rhs.canonical,
                    ),
                    unit,
                });
            }
            (true, false) => return Value::shift_affine(self, rhs, -1.0),
            (false, true) => return Err(AbacusError::AffineUnitOperation("subtract")),
            (false, false) => {}
        }

        if rhs.unit.is_percent() && !self.unit.is_percent() {
            return Ok(Value {
                canonical: self.canonical * (1.0 - rhs.canonical),
                unit: Arc::clone(&self.unit),
            });
        }
        if self.unit.is_percent() && !rhs.unit.is_percent() {
            // `10% - 3` is plain arithmetic (0.1 - 3), mirroring `10% + 3` which yields a plain number.
            if !rhs.unit.is_dimensionless() {
                return Err(AbacusError::IncompatibleDimensions);
            }
            return Ok(Value {
                canonical: snap_cancellation_if(
                    snap,
                    self.canonical - rhs.canonical,
                    self.canonical,
                    rhs.canonical,
                ),
                unit: Arc::clone(&rhs.unit),
            });
        }

        let (lhs_can, rhs_can, unit) = self.resolve_additive_operands(rhs)?;
        Ok(Value {
            canonical: snap_cancellation_if(snap, lhs_can - rhs_can, lhs_can, rhs_can),
            unit,
        })
    }
}

/// Exact IEEE addition (the engine's evaluator additionally snaps cancellation noise).
impl Add<&Value> for &Value {
    type Output = Result<Value, AbacusError>;

    fn add(self, rhs: &Value) -> Self::Output {
        self.add_with(rhs, false)
    }
}

/// Exact IEEE subtraction (the engine's evaluator additionally snaps cancellation noise).
impl Sub<&Value> for &Value {
    type Output = Result<Value, AbacusError>;

    fn sub(self, rhs: &Value) -> Self::Output {
        self.sub_with(rhs, false)
    }
}

// Mul implementations
impl Mul<&Value> for &Value {
    type Output = Result<Value, AbacusError>;

    fn mul(self, rhs: &Value) -> Self::Output {
        match (self.unit.is_affine(), rhs.unit.is_affine()) {
            (true, false) if rhs.unit.is_dimensionless() => {
                return Ok(Value::scale_affine(self, rhs.canonical));
            }
            (false, true) if self.unit.is_dimensionless() => {
                return Ok(Value::scale_affine(rhs, self.canonical));
            }
            (false, false) => {}
            _ => return Err(AbacusError::AffineUnitOperation("multiply")),
        }

        match (self.unit.is_percent(), rhs.unit.is_percent()) {
            (true, true) => {
                return Ok(Value {
                    canonical: self.canonical * rhs.canonical,
                    unit: Arc::clone(&self.unit),
                });
            }
            (true, false) => {
                return Ok(Value {
                    canonical: self.canonical * rhs.canonical,
                    unit: Arc::clone(&rhs.unit),
                });
            }
            (false, true) => {
                return Ok(Value {
                    canonical: self.canonical * rhs.canonical,
                    unit: Arc::clone(&self.unit),
                });
            }
            (false, false) => {}
        }

        // Multiplying by a bare number keeps the other operand's unit without allocating.
        if rhs.unit.is_plain_number() {
            return Ok(Value {
                canonical: self.canonical * rhs.canonical,
                unit: Arc::clone(&self.unit),
            });
        }
        if self.unit.is_plain_number() {
            return Ok(Value {
                canonical: self.canonical * rhs.canonical,
                unit: Arc::clone(&rhs.unit),
            });
        }

        let unit = crate::units::unit::cached_unit_mul(&self.unit, &rhs.unit)?;

        Ok(Value {
            canonical: self.canonical * rhs.canonical,
            unit,
        })
    }
}

// Div implementations
impl Div<&Value> for &Value {
    type Output = Result<Value, AbacusError>;

    fn div(self, rhs: &Value) -> Self::Output {
        match (self.unit.is_affine(), rhs.unit.is_affine()) {
            (true, false) if rhs.unit.is_dimensionless() => {
                if rhs.canonical == 0.0 {
                    return Err(AbacusError::EvaluationError(
                        "cannot divide a temperature by zero".to_string(),
                    ));
                }
                return Ok(Value::scale_affine(self, 1.0 / rhs.canonical));
            }
            (false, false) => {}
            _ => return Err(AbacusError::AffineUnitOperation("divide")),
        }

        if rhs.unit.is_percent() && !self.unit.is_percent() {
            return Ok(Value {
                canonical: self.canonical / rhs.canonical,
                unit: Arc::clone(&self.unit),
            });
        }
        if self.unit.is_percent() && !rhs.unit.is_percent() && rhs.unit.is_dimensionless() {
            return Ok(Value {
                canonical: self.canonical / rhs.canonical,
                unit: Arc::clone(&self.unit),
            });
        }

        if rhs.unit.is_plain_number() {
            return Ok(Value {
                canonical: self.canonical / rhs.canonical,
                unit: Arc::clone(&self.unit),
            });
        }

        let unit = crate::units::unit::cached_unit_div(&self.unit, &rhs.unit)?;

        Ok(Value {
            canonical: self.canonical / rhs.canonical,
            unit,
        })
    }
}

impl Value {
    /// Owned `self + rhs`, reusing an operand's `Arc<Unit>` without atomic refcount traffic.
    pub(crate) fn add_owned(self, rhs: Value, snap: bool) -> Result<Value, AbacusError> {
        if !self.unit.is_affine()
            && !rhs.unit.is_affine()
            && self.unit.is_compatible_with(&rhs.unit)
            && !self.unit.is_percent()
            && !rhs.unit.is_percent()
        {
            let (a, b) = (self.canonical, rhs.canonical);
            return Ok(Value {
                canonical: snap_cancellation_if(snap, a + b, a, b),
                unit: self.unit,
            });
        }
        self.add_with(&rhs, snap)
    }

    /// Owned `self - rhs`, reusing an operand's `Arc<Unit>` without atomic refcount traffic.
    pub(crate) fn sub_owned(self, rhs: Value, snap: bool) -> Result<Value, AbacusError> {
        if !self.unit.is_affine()
            && !rhs.unit.is_affine()
            && self.unit.is_compatible_with(&rhs.unit)
            && !self.unit.is_percent()
            && !rhs.unit.is_percent()
        {
            let (a, b) = (self.canonical, rhs.canonical);
            return Ok(Value {
                canonical: snap_cancellation_if(snap, a - b, a, b),
                unit: self.unit,
            });
        }
        self.sub_with(&rhs, snap)
    }

    /// Owned `self * rhs`, moving an operand's `Arc<Unit>` when the other is a plain number.
    pub(crate) fn mul_owned(self, rhs: Value) -> Result<Value, AbacusError> {
        if !self.unit.is_affine()
            && !rhs.unit.is_affine()
            && !self.unit.is_percent()
            && !rhs.unit.is_percent()
        {
            if rhs.unit.is_plain_number() {
                return Ok(Value {
                    canonical: self.canonical * rhs.canonical,
                    unit: self.unit,
                });
            }
            if self.unit.is_plain_number() {
                return Ok(Value {
                    canonical: self.canonical * rhs.canonical,
                    unit: rhs.unit,
                });
            }
        }
        &self * &rhs
    }

    /// Owned `self / rhs`, moving `self.unit` when `rhs` is a plain number.
    pub(crate) fn div_owned(self, rhs: Value) -> Result<Value, AbacusError> {
        if !self.unit.is_affine() && !rhs.unit.is_affine() && rhs.unit.is_plain_number() {
            return Ok(Value {
                canonical: self.canonical / rhs.canonical,
                unit: self.unit,
            });
        }
        &self / &rhs
    }
}

impl Add<Value> for Value {
    type Output = Result<Value, AbacusError>;
    fn add(self, rhs: Self) -> Self::Output {
        self.add_owned(rhs, false)
    }
}
impl Sub<Value> for Value {
    type Output = Result<Value, AbacusError>;
    fn sub(self, rhs: Self) -> Self::Output {
        self.sub_owned(rhs, false)
    }
}
impl Mul<Value> for Value {
    type Output = Result<Value, AbacusError>;
    fn mul(self, rhs: Self) -> Self::Output {
        self.mul_owned(rhs)
    }
}
impl Div<Value> for Value {
    type Output = Result<Value, AbacusError>;
    fn div(self, rhs: Self) -> Self::Output {
        self.div_owned(rhs)
    }
}

/// Generates the two mixed reference/owned forwarding impls for a binary operator whose
/// canonical implementation is `&Value op &Value`.
macro_rules! impl_op_ref_forwarding {
    ($trait:ident, $method:ident) => {
        impl $trait<&Value> for Value {
            type Output = Result<Value, AbacusError>;
            fn $method(self, rhs: &Value) -> Self::Output {
                <&Value as $trait<&Value>>::$method(&self, rhs)
            }
        }
        impl $trait<Value> for &Value {
            type Output = Result<Value, AbacusError>;
            fn $method(self, rhs: Value) -> Self::Output {
                <&Value as $trait<&Value>>::$method(self, &rhs)
            }
        }
    };
}

impl_op_ref_forwarding!(Add, add);
impl_op_ref_forwarding!(Sub, sub);
impl_op_ref_forwarding!(Mul, mul);
impl_op_ref_forwarding!(Div, div);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{dimensions::Dimensions, unit::UnitExpr};

    fn unit(scalar: f64, dimensions: Dimensions, display: &str) -> Arc<Unit> {
        Arc::new(Unit {
            scalar,
            dimensions,
            offset: 0f64,
            display: UnitExpr::single(display),
        })
    }

    /// The original (allocating, unscreened) noise-suppression rule, kept as a reference.
    fn denoised_reference(v: f64) -> f64 {
        if v.fract() == 0.0 {
            return v;
        }
        let sci = format!("{v:e}");
        let mantissa = sci.split('e').next().unwrap_or("");
        if mantissa.bytes().filter(u8::is_ascii_digit).count() < 16 {
            return v;
        }
        for precision in 0..NOISE_MAX_DIGITS {
            let Ok(shorter) = format!("{v:.precision$e}").parse::<f64>() else {
                return v;
            };
            if shorter.is_finite()
                && shorter.signum() == v.signum()
                && ulp_distance(shorter, v) <= 2
            {
                return shorter;
            }
        }
        v
    }

    #[test]
    fn screened_denoise_matches_reference() {
        // xorshift64 for reproducible pseudo-random doubles across the display range.
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let (mut checked, mut snapped) = (0, 0);
        for i in 0..200_000_u64 {
            let r = next();
            let v = match i % 4 {
                // Arbitrary doubles in roughly [1e-7, 1e22].
                0 => {
                    #[allow(clippy::cast_precision_loss)]
                    let mantissa = (r >> 11) as f64 / (1u64 << 53) as f64 + 1.0;
                    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
                    let exp = (r % 97) as i32 - 24;
                    mantissa * 2f64.powi(exp)
                }
                // Short decimals with a few ulps of noise (the case denoising exists for).
                1 | 2 => {
                    #[allow(clippy::cast_precision_loss)]
                    let short = (r % 1_000_000_007) as f64 / 10f64.powi((r % 13) as i32);
                    let mut x = short * 3.0 / 3.0 + 0.0;
                    for _ in 0..(r >> 60) % 4 {
                        x = x.next_up();
                    }
                    if r & 1 == 1 { -x } else { x }
                }
                // Products/quotients of short decimals (unit conversions).
                _ => {
                    #[allow(clippy::cast_precision_loss)]
                    let a = (r % 100_000) as f64 / 1000.0;
                    #[allow(clippy::cast_precision_loss)]
                    let b = ((r >> 20) % 100_000 + 1) as f64 / 7.0;
                    a * b / 3.0
                }
            };
            if !v.is_finite() || v == 0.0 {
                continue;
            }
            let expected = denoised_reference(v);
            assert_eq!(
                denoised(v).to_bits(),
                expected.to_bits(),
                "denoise mismatch for {v:e}"
            );
            checked += 1;
            if expected.to_bits() != v.to_bits() {
                snapped += 1;
            }
        }
        assert!(checked > 150_000);
        // Both the pass-through and the snapping paths must be exercised.
        assert!(snapped > 10_000, "only {snapped} snapped values");
    }

    #[test]
    fn converts_display_values_to_canonical_values() {
        let distance = Value::new(5.0, unit(1_000.0, Dimensions::LENGTH, "km"));
        let duration = Value::new(1.0, unit(3_600.0, Dimensions::TIME, "h"));

        assert_eq!(distance.canonical, 5_000.0);
        assert_eq!(duration.canonical, 3_600.0);
    }

    #[test]
    fn divides_values_and_units() {
        let distance = Value::new(5.0, unit(1_000.0, Dimensions::LENGTH, "km"));
        let duration = Value::new(1.0, unit(3_600.0, Dimensions::TIME, "h"));
        let speed = (distance / duration).unwrap();

        assert!((speed.canonical - 5_000.0 / 3_600.0).abs() < f64::EPSILON);
        assert!((speed.unit.scalar - 1_000.0 / 3_600.0).abs() < f64::EPSILON);
        assert_eq!(speed.unit.dimensions, Dimensions::LENGTH - Dimensions::TIME);
        assert_eq!(speed.to_display(), "5 km/h");
    }

    #[test]
    fn adds_and_subtracts_only_compatible_values() {
        let sum = (Value::new(2.0, unit(1_000.0, Dimensions::LENGTH, "km"))
            + Value::new(500.0, unit(1.0, Dimensions::LENGTH, "m")))
        .unwrap();
        assert_eq!(sum.to_display(), "2.5 km");

        let difference = (sum - Value::new(1.0, unit(1_000.0, Dimensions::LENGTH, "km"))).unwrap();
        assert_eq!(difference.to_display(), "1.5 km");

        let incompatible = Value::new(1.0, unit(1.0, Dimensions::LENGTH, "m"))
            + Value::new(1.0, unit(1.0, Dimensions::TIME, "s"));
        assert!(incompatible.is_err());
    }

    #[test]
    fn multiplies_values_with_different_dimensions() {
        let area = (Value::new(2.0, unit(1.0, Dimensions::LENGTH, "m"))
            * Value::new(3.0, unit(1.0, Dimensions::LENGTH, "m")))
        .unwrap();

        assert_eq!(area.canonical, 6.0);
        assert_eq!(
            area.unit.dimensions,
            Dimensions::LENGTH + Dimensions::LENGTH
        );
        assert_eq!(area.to_display(), "6 m^2");
    }

    #[test]
    fn simplifies_compound_unit_displays() {
        let speed = (Value::new(5.0, unit(1.0, Dimensions::LENGTH, "m"))
            / Value::new(1.0, unit(1.0, Dimensions::TIME, "s")))
        .unwrap();
        assert_eq!(speed.to_display(), "5 m/s");

        let mut distance = (speed * Value::new(5.0, unit(1.0, Dimensions::TIME, "s"))).unwrap();
        let std_unit_reg = UnitRegistry::standard();
        distance.simplify_unit_display(&std_unit_reg);

        assert_eq!(distance.canonical, 25.0);
        assert_eq!(distance.unit.dimensions, Dimensions::LENGTH);
        assert_eq!(distance.to_display(), "25 m");
    }

    #[test]
    fn supports_reference_arithmetic() {
        let a = Value::new(5.0, unit(1_000.0, Dimensions::LENGTH, "km"));
        let b = Value::new(500.0, unit(1.0, Dimensions::LENGTH, "m"));

        let sum = (&a + &b).unwrap();
        assert_eq!(sum.to_display(), "5.5 km");
        // `a` and `b` must not be consumed.
        assert_eq!(a.to_display(), "5 km");
        assert_eq!(b.to_display(), "500 m");
    }

    #[test]
    fn supports_partial_eq_and_display() {
        let a = Value::new(5.0, unit(1_000.0, Dimensions::LENGTH, "km"));
        let b = Value::new(5000.0, unit(1.0, Dimensions::LENGTH, "m"));

        assert_eq!(a, b);
        assert_eq!(format!("{a}"), "5 km");
    }

    #[cfg(feature = "units")]
    #[test]
    fn automatically_converts_to_matching_derived_units() {
        let registry = UnitRegistry::standard();

        let mass = registry.value(2.0, "kg").unwrap();
        let accel = (registry.value(9.8, "m").unwrap()
            / (registry.value(1.0, "s").unwrap() * registry.value(1.0, "s").unwrap()).unwrap())
        .unwrap();

        let force = (&mass * &accel).unwrap();
        let force_derived = force.to_derived(&registry).unwrap();
        assert_eq!(force_derived.to_display(), "19.6 N");

        let distance = registry.value(5.0, "m").unwrap();
        let work = (&force_derived * &distance).unwrap();
        let work_derived = work.to_derived(&registry).unwrap();
        assert_eq!(work_derived.to_display(), "98 J");
    }

    #[cfg(feature = "units")]
    #[test]
    fn converts_dimensionless_values_to_target_units() {
        let registry = UnitRegistry::standard();
        let dimless = Value::new(10.0, Arc::new(Unit::dimensionless()));
        let converted = dimless.to(&registry, "m").unwrap();
        assert_eq!(converted.to_display(), "10 m");

        let percent = registry.value(3.0, "%").unwrap();
        assert_eq!(
            percent.to(&registry, "m"),
            Err(AbacusError::IncompatibleDimensions)
        );
    }

    #[test]
    fn thousands_grouping_formats_correctly() {
        let fmt = |s: &str| {
            let mut out = String::new();
            write_number_with_thousands(&mut out, s).unwrap();
            out
        };
        assert_eq!(fmt("0"), "0");
        assert_eq!(fmt("999"), "999");
        assert_eq!(fmt("1000"), "1,000");
        assert_eq!(fmt("12345"), "12,345");
        assert_eq!(fmt("123456"), "123,456");
        assert_eq!(fmt("1234567"), "1,234,567");
        assert_eq!(fmt("-1234567.89"), "-1,234,567.89");
        assert_eq!(fmt("+1000.5"), "+1,000.5");
        assert_eq!(fmt("-0.12345"), "-0.12345");
        assert_eq!(fmt("1.23e10"), "1.23e10");
        assert_eq!(fmt("1E6"), "1E6");
        assert_eq!(fmt("NaN"), "NaN");
        assert_eq!(fmt("inf"), "inf");
        assert_eq!(fmt("-inf"), "-inf");
    }

    #[test]
    fn write_display_with_thousands_and_units() {
        let plain = Value::dimensionless(1234567.5);
        let mut s = String::new();
        plain
            .write_display_styled(&mut s, UnitStyle::default(), true)
            .unwrap();
        assert_eq!(s, "1,234,567.5");

        let usd = Value::new(-12345.67, unit(1.0, Dimensions::CURRENCY, "$"));
        s.clear();
        usd.write_display_styled(&mut s, UnitStyle::default(), true)
            .unwrap();
        assert_eq!(s, "-$12,345.67");

        let meters = Value::new(10000.0, unit(1.0, Dimensions::LENGTH, "m"));
        s.clear();
        meters
            .write_display_with_decimals_styled(&mut s, 2, UnitStyle::default(), true)
            .unwrap();
        assert_eq!(s, "10,000.00 m");
    }

    #[test]
    fn compound_unit_formatting() {
        let cm = unit(0.01, Dimensions::LENGTH, "cm");
        let ft = unit(0.3048, Dimensions::LENGTH, "ft");
        let inch = unit(0.0254, Dimensions::LENGTH, "in");
        let h = unit(3600.0, Dimensions::TIME, "h");
        let m = unit(60.0, Dimensions::TIME, "m");
        let s = unit(1.0, Dimensions::TIME, "s");

        let v = Value::new(180.0, Arc::clone(&cm));
        assert_eq!(
            v.to_compound_units(&[Arc::clone(&ft), Arc::clone(&inch)])
                .unwrap(),
            "5 ft 10.866141732283467 in"
        );

        let neg = Value::new(-180.0, Arc::clone(&cm));
        assert_eq!(
            neg.to_compound_units(&[Arc::clone(&ft), Arc::clone(&inch)])
                .unwrap(),
            "-5 ft 10.866141732283467 in"
        );

        let exact_ft = Value::new(60.0, Arc::clone(&inch));
        assert_eq!(
            exact_ft
                .to_compound_units(&[Arc::clone(&ft), Arc::clone(&inch)])
                .unwrap(),
            "5 ft 0 in"
        );

        let zero = Value::new(0.0, Arc::clone(&cm));
        assert_eq!(
            zero.to_compound_units(&[Arc::clone(&ft), Arc::clone(&inch)])
                .unwrap(),
            "0 in"
        );

        let dur = Value::new(5000.0, Arc::clone(&s));
        assert_eq!(
            dur.to_compound_units(&[Arc::clone(&h), Arc::clone(&m), Arc::clone(&s)])
                .unwrap(),
            "1 h 23 m 20 s"
        );

        assert_eq!(
            v.to_compound_units(&[Arc::clone(&s)]),
            Err(AbacusError::IncompatibleDimensions)
        );
    }

    #[test]
    fn radix_formatting() {
        let fmt = |v: f64, r: u32| -> Result<String, AbacusError> {
            let mut out = String::new();
            write_radix(&mut out, v, r)?;
            Ok(out)
        };
        assert_eq!(fmt(255.0, 16).unwrap(), "0xff");
        assert_eq!(fmt(-255.0, 16).unwrap(), "-0xff");
        assert_eq!(fmt(10.0, 2).unwrap(), "0b1010");
        assert_eq!(fmt(8.0, 8).unwrap(), "0o10");
        assert_eq!(fmt(42.0, 10).unwrap(), "42");
        assert_eq!(fmt(-0.0, 16).unwrap(), "0x0");
        assert_eq!(
            fmt(9_007_199_254_740_992.0, 16).unwrap(),
            "0x20000000000000"
        );
        assert!(fmt(3.5, 16).is_err());
        assert!(fmt(f64::NAN, 16).is_err());
        assert!(fmt(f64::INFINITY, 16).is_err());
        assert!(fmt(1e20, 16).is_err());
        assert!(fmt(10.0, 3).is_err());
    }
}
