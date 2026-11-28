use std::fmt;
use std::sync::Arc;

#[cfg(feature = "date")]
use crate::units::date::Date;
#[cfg(feature = "hash-results")]
use crate::units::hash::Hash;
use crate::units::unit::UnitStyle;
#[cfg(feature = "intervals")]
use crate::Interval;
use crate::{AbacusError, BinaryOp, UnaryOp, Unit, UnitRegistry, Value};

/// The result of evaluating an expression: a scalar, an interval, a hash or a date.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EvalResult {
    Scalar(Value),
    #[cfg(feature = "intervals")]
    Interval(Interval),
    #[cfg(feature = "hash-results")]
    Hash(Hash),
    #[cfg(feature = "date")]
    Date(Date),
}

impl EvalResult {
    /// Applies a binary operator, using `weekend` for business-day date arithmetic. A scalar
    /// combined with an interval is promoted to a degenerate interval.
    #[cfg(feature = "date")]
    pub fn apply_binary_with_weekend(
        self,
        op: &BinaryOp,
        rhs: EvalResult,
        weekend: crate::units::date::WeekendDays,
    ) -> Result<EvalResult, AbacusError> {
        match (self, rhs) {
            (EvalResult::Scalar(l), EvalResult::Scalar(r)) => {
                Ok(EvalResult::Scalar(op.apply(l, r)?))
            }
            #[cfg(feature = "intervals")]
            (EvalResult::Interval(l), EvalResult::Interval(r)) => {
                Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
            }
            #[cfg(feature = "intervals")]
            (EvalResult::Scalar(l), EvalResult::Interval(r)) => {
                let l = Interval::from_value_with_style(l, r.style);
                Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
            }
            #[cfg(feature = "intervals")]
            (EvalResult::Interval(l), EvalResult::Scalar(r)) => {
                let r = Interval::from_value_with_style(r, l.style);
                Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
            }
            (EvalResult::Date(l), EvalResult::Date(r)) => {
                if op.alias == "-" {
                    Ok(EvalResult::Scalar(&l - &r))
                } else {
                    Err(AbacusError::IncompatibleOperatorType(format!(
                        "cannot perform operator '{}' on dates",
                        op.alias
                    )))
                }
            }
            (EvalResult::Date(l), EvalResult::Scalar(r)) => {
                if op.alias == "+" {
                    Ok(EvalResult::Date(l.apply_time_value_with(&r, 1, weekend)?))
                } else if op.alias == "-" {
                    Ok(EvalResult::Date(l.apply_time_value_with(&r, -1, weekend)?))
                } else {
                    Err(AbacusError::IncompatibleOperatorType(format!(
                        "cannot perform operator '{}' on date and scalar",
                        op.alias
                    )))
                }
            }
            (EvalResult::Scalar(l), EvalResult::Date(r)) => {
                if op.alias == "+" {
                    Ok(EvalResult::Date(r.apply_time_value_with(&l, 1, weekend)?))
                } else {
                    Err(AbacusError::IncompatibleOperatorType(format!(
                        "cannot perform operator '{}' on scalar and date",
                        op.alias
                    )))
                }
            }
            #[allow(unreachable_patterns)]
            _ => Err(AbacusError::IncompatibleOperatorType(
                "cannot perform arithmetic on hash or mismatched result types".to_string(),
            )),
        }
    }

    /// Applies a binary operator (with a Saturday-Sunday weekend when the `date` feature is enabled).
    pub fn apply_binary(self, op: &BinaryOp, rhs: EvalResult) -> Result<EvalResult, AbacusError> {
        #[cfg(feature = "date")]
        {
            self.apply_binary_with_weekend(
                op,
                rhs,
                crate::units::date::WeekendDays::SaturdaySunday,
            )
        }
        #[cfg(not(feature = "date"))]
        {
            match (self, rhs) {
                (EvalResult::Scalar(l), EvalResult::Scalar(r)) => {
                    Ok(EvalResult::Scalar(op.apply(l, r)?))
                }
                #[cfg(feature = "intervals")]
                (EvalResult::Interval(l), EvalResult::Interval(r)) => {
                    Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
                }
                #[cfg(feature = "intervals")]
                (EvalResult::Scalar(l), EvalResult::Interval(r)) => {
                    let l = Interval::from_value_with_style(l, r.style);
                    Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
                }
                #[cfg(feature = "intervals")]
                (EvalResult::Interval(l), EvalResult::Scalar(r)) => {
                    let r = Interval::from_value_with_style(r, l.style);
                    Ok(EvalResult::Interval(l.apply_binary(op, &r)?))
                }
                #[allow(unreachable_patterns)]
                _ => Err(AbacusError::IncompatibleOperatorType(
                    "cannot perform arithmetic on hash or mismatched result types".to_string(),
                )),
            }
        }
    }

    /// Applies a unary operator.
    pub fn apply_unary(self, op: &UnaryOp) -> Result<EvalResult, AbacusError> {
        match self {
            EvalResult::Scalar(v) => Ok(EvalResult::Scalar(op.apply(v)?)),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => Ok(EvalResult::Interval(i.apply_unary(op)?)),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(_) => Err(AbacusError::IncompatibleOperatorType(
                "cannot perform unary operation on hash result".to_string(),
            )),
            #[cfg(feature = "date")]
            EvalResult::Date(_) => Err(AbacusError::IncompatibleOperatorType(
                "cannot perform unary operation on date result".to_string(),
            )),
        }
    }

    /// Converts the result to `unit`.
    pub fn convert_to(self, unit: Arc<Unit>) -> Result<EvalResult, AbacusError> {
        match self {
            EvalResult::Scalar(v) => Ok(EvalResult::Scalar(v.convert_to(unit)?)),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => Ok(EvalResult::Interval(i.convert_to(unit)?)),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(_) => Err(AbacusError::IncompatibleWithConversion("hash".to_string())),
            #[cfg(feature = "date")]
            EvalResult::Date(_) => Err(AbacusError::IncompatibleWithConversion("date".to_string())),
        }
    }

    /// Reduces the result to a derived unit where possible (see [`Value::to_derived`]).
    pub fn to_derived(mut self, registry: &UnitRegistry) -> Result<EvalResult, AbacusError> {
        self.to_derived_in_place(registry);
        Ok(self)
    }

    /// In-place derived-unit reduction (zero clones on dimensionless/atomic results and hashes).
    pub(crate) fn to_derived_in_place(&mut self, registry: &UnitRegistry) {
        match self {
            EvalResult::Scalar(v) => v.to_derived_in_place(registry),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_derived_in_place(registry),
            #[cfg(feature = "date")]
            EvalResult::Date(_) => {}
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_derived_in_place(registry),
        }
    }

    /// Simplifies the displayed unit.
    pub fn simplify_unit_display(&mut self, registry: &UnitRegistry) {
        self.simplify_unit_display_with_options(registry, true);
    }

    /// Simplifies the displayed unit; without `consolidate`, same-dimension units stay as written.
    pub(crate) fn simplify_unit_display_with_options(
        &mut self,
        registry: &UnitRegistry,
        consolidate: bool,
    ) {
        match self {
            EvalResult::Scalar(v) => v.simplify_unit_display_with_options(registry, consolidate),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.simplify_unit_display_with_options(registry, consolidate),
            #[cfg(feature = "date")]
            EvalResult::Date(_) => {}
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.simplify_unit_display_with_options(registry, consolidate),
        }
    }

    /// Formats the result for display.
    #[must_use]
    pub fn to_display(&self) -> String {
        self.to_display_styled(UnitStyle::default())
    }

    /// Formats the result directly into `out` without allocating.
    pub fn write_display(&self, out: &mut impl fmt::Write) -> fmt::Result {
        self.write_display_styled(out, UnitStyle::default(), false)
    }

    pub(crate) fn to_display_styled(&self, unit_style: UnitStyle) -> String {
        match self {
            EvalResult::Scalar(v) => v.to_display_styled(unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_display_styled(unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_display_styled(unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => d.to_string(),
        }
    }

    pub(crate) fn write_display_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        match self {
            EvalResult::Scalar(v) => v.write_display_styled(out, unit_style, thousands),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.write_display_styled(out, unit_style, thousands),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.write_display_styled(out, unit_style, thousands),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => write!(out, "{d}"),
        }
    }

    /// Rounds numbers in the result to `sig_figs` significant figures. Dates are unchanged.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn round_to_sig_figs(self, sig_figs: usize) -> Self {
        match self {
            EvalResult::Scalar(v) => EvalResult::Scalar(v.round_to_sig_figs(sig_figs)),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => EvalResult::Interval(i.round_to_sig_figs(sig_figs)),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => EvalResult::Hash(h.round_to_sig_figs(sig_figs)),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => EvalResult::Date(d),
        }
    }

    /// Formats the result with `sig_figs` significant figures.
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
        match self {
            EvalResult::Scalar(v) => v.to_display_with_sig_figs_styled(sig_figs, unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_display_with_sig_figs_styled(sig_figs, unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_display_with_sig_figs_styled(sig_figs, unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => d.to_string(),
        }
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn write_display_with_sig_figs_styled(
        &self,
        out: &mut impl fmt::Write,
        sig_figs: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        match self {
            EvalResult::Scalar(v) => {
                v.write_display_with_sig_figs_styled(out, sig_figs, unit_style, thousands)
            }
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => {
                i.write_display_with_sig_figs_styled(out, sig_figs, unit_style, thousands)
            }
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => {
                h.write_display_with_sig_figs_styled(out, sig_figs, unit_style, thousands)
            }
            #[cfg(feature = "date")]
            EvalResult::Date(d) => write!(out, "{d}"),
        }
    }

    /// Rounds numbers in the result to `decimals` decimal places. Dates are unchanged.
    #[must_use]
    pub fn round_to_decimals(self, decimals: usize) -> Self {
        match self {
            EvalResult::Scalar(v) => EvalResult::Scalar(v.round_to_decimals(decimals)),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => EvalResult::Interval(i.round_to_decimals(decimals)),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => EvalResult::Hash(h.round_to_decimals(decimals)),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => EvalResult::Date(d),
        }
    }

    /// Formats the result with `decimals` decimal places.
    #[must_use]
    pub fn to_display_with_decimals(&self, decimals: usize) -> String {
        self.to_display_with_decimals_styled(decimals, UnitStyle::default())
    }

    pub(crate) fn to_display_with_decimals_styled(
        &self,
        decimals: usize,
        unit_style: UnitStyle,
    ) -> String {
        match self {
            EvalResult::Scalar(v) => v.to_display_with_decimals_styled(decimals, unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_display_with_decimals_styled(decimals, unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_display_with_decimals_styled(decimals, unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => d.to_string(),
        }
    }

    pub(crate) fn write_display_with_decimals_styled(
        &self,
        out: &mut impl fmt::Write,
        decimals: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        match self {
            EvalResult::Scalar(v) => {
                v.write_display_with_decimals_styled(out, decimals, unit_style, thousands)
            }
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => {
                i.write_display_with_decimals_styled(out, decimals, unit_style, thousands)
            }
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => {
                h.write_display_with_decimals_styled(out, decimals, unit_style, thousands)
            }
            #[cfg(feature = "date")]
            EvalResult::Date(d) => write!(out, "{d}"),
        }
    }

    /// Formats the result in scientific notation.
    #[must_use]
    pub fn to_display_scientific(&self) -> String {
        self.to_display_scientific_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_scientific_styled(&self, unit_style: UnitStyle) -> String {
        match self {
            EvalResult::Scalar(v) => v.to_display_scientific_styled(unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_display_scientific_styled(unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_display_scientific_styled(unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => d.to_string(),
        }
    }

    pub(crate) fn write_display_scientific_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        match self {
            EvalResult::Scalar(v) => v.write_display_scientific_styled(out, unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.write_display_scientific_styled(out, unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.write_display_scientific_styled(out, unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => write!(out, "{d}"),
        }
    }

    /// Formats the result in engineering notation.
    #[must_use]
    pub fn to_display_engineering(&self) -> String {
        self.to_display_engineering_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_engineering_styled(&self, unit_style: UnitStyle) -> String {
        match self {
            EvalResult::Scalar(v) => v.to_display_engineering_styled(unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.to_display_engineering_styled(unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.to_display_engineering_styled(unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => d.to_string(),
        }
    }

    pub(crate) fn write_display_engineering_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        match self {
            EvalResult::Scalar(v) => v.write_display_engineering_styled(out, unit_style),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => i.write_display_engineering_styled(out, unit_style),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => h.write_display_engineering_styled(out, unit_style),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => write!(out, "{d}"),
        }
    }

    /// Sets the interval display style (bracket or range). Non-interval results are unchanged.
    #[cfg(feature = "intervals")]
    #[must_use]
    pub fn with_interval_style(mut self, style: crate::units::interval::IntervalStyle) -> Self {
        if let EvalResult::Interval(ref mut i) = self {
            i.style = style;
        }
        self
    }

    /// Applies unit display overrides.
    #[must_use]
    pub fn with_display_override(
        self,
        overrides: &std::collections::HashMap<String, String>,
    ) -> Self {
        match self {
            EvalResult::Scalar(v) => EvalResult::Scalar(v.with_display_override(overrides)),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => EvalResult::Interval(i.with_display_override(overrides)),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => EvalResult::Hash(h.with_display_override(overrides)),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => EvalResult::Date(d),
        }
    }

    /// The error returned when a scalar was required but this result is not one.
    /// Intervals yield [`AbacusError::IntervalInFunction`]; hashes and dates yield
    /// [`AbacusError::UnexpectedToken`].
    fn not_scalar_error(&self) -> AbacusError {
        match self {
            #[cfg(feature = "intervals")]
            EvalResult::Interval(_) => AbacusError::IntervalInFunction,
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(_) => {
                AbacusError::UnexpectedToken("hash result where scalar expected".to_string())
            }
            #[cfg(feature = "date")]
            EvalResult::Date(_) => {
                AbacusError::UnexpectedToken("date result where scalar expected".to_string())
            }
            EvalResult::Scalar(_) => {
                AbacusError::UnexpectedToken("scalar expected".to_string())
            }
        }
    }

    /// The scalar value, or an error if this is not a scalar.
    pub fn as_scalar(&self) -> Result<&Value, AbacusError> {
        match self {
            EvalResult::Scalar(v) => Ok(v),
            #[allow(unreachable_patterns)]
            other => Err(other.not_scalar_error()),
        }
    }

    /// Takes the scalar value, failing as [`EvalResult::as_scalar`] does.
    pub fn into_scalar(self) -> Result<Value, AbacusError> {
        match self {
            EvalResult::Scalar(v) => Ok(v),
            #[allow(unreachable_patterns)]
            other => Err(other.not_scalar_error()),
        }
    }

    /// Takes the hash, or an error if this is not a hash.
    #[cfg(feature = "hash-results")]
    pub fn into_hash(self) -> Result<Hash, AbacusError> {
        match self {
            EvalResult::Hash(h) => Ok(h),
            _ => Err(AbacusError::UnexpectedToken("hash expected".to_string())),
        }
    }

    /// Takes the date, or an error if this is not a date.
    #[cfg(feature = "date")]
    pub fn into_date(self) -> Result<Date, AbacusError> {
        match self {
            EvalResult::Date(d) => Ok(d),
            _ => Err(AbacusError::UnexpectedToken("date expected".to_string())),
        }
    }

    /// The result's unit (the `lo` endpoint's unit for intervals).
    #[must_use]
    pub fn unit(&self) -> &Arc<Unit> {
        match self {
            EvalResult::Scalar(v) => &v.unit,
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => &i.lo.unit,
            #[cfg(feature = "date")]
            EvalResult::Date(_) => Unit::dimensionless_arc_ref(),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(_) => Unit::dimensionless_arc_ref(),
        }
    }
}

impl std::fmt::Display for EvalResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EvalResult::Scalar(v) => std::fmt::Display::fmt(v, f),
            #[cfg(feature = "intervals")]
            EvalResult::Interval(i) => std::fmt::Display::fmt(i, f),
            #[cfg(feature = "hash-results")]
            EvalResult::Hash(h) => std::fmt::Display::fmt(h, f),
            #[cfg(feature = "date")]
            EvalResult::Date(d) => std::fmt::Display::fmt(d, f),
        }
    }
}

impl From<Value> for EvalResult {
    fn from(v: Value) -> Self {
        EvalResult::Scalar(v)
    }
}

#[cfg(feature = "intervals")]
impl From<Interval> for EvalResult {
    fn from(i: Interval) -> Self {
        EvalResult::Interval(i)
    }
}

#[cfg(feature = "date")]
impl From<Date> for EvalResult {
    fn from(d: Date) -> Self {
        EvalResult::Date(d)
    }
}

#[cfg(feature = "hash-results")]
impl From<Hash> for EvalResult {
    fn from(h: Hash) -> Self {
        EvalResult::Hash(h)
    }
}

impl From<f64> for EvalResult {
    fn from(n: f64) -> Self {
        EvalResult::Scalar(Value::dimensionless(n))
    }
}

impl From<i32> for EvalResult {
    fn from(n: i32) -> Self {
        EvalResult::Scalar(Value::dimensionless(n as f64))
    }
}

impl From<i64> for EvalResult {
    fn from(n: i64) -> Self {
        EvalResult::Scalar(Value::dimensionless(n as f64))
    }
}
