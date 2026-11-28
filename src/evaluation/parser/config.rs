#[cfg(feature = "date")]
use crate::{Date, DateFormat, TimeZone, WeekendDays};
use crate::AngleMode;
#[cfg(feature = "intervals")]
use crate::IntervalStyle;

/// Zero-copy borrowed settings passed through lexing, parsing and evaluation without cloning
/// `Date` or `TimeZone` on every call.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EvalSettings<'a> {
    pub auto_derived: bool,
    pub angle_mode: AngleMode,
    pub strict_dimensions: bool,
    #[cfg(feature = "intervals")]
    pub default_interval_style: Option<IntervalStyle>,
    #[cfg(feature = "date")]
    pub default_timezone: Option<&'a TimeZone>,
    #[cfg(feature = "date")]
    pub weekend: WeekendDays,
    pub max_recursion_depth: usize,
    pub max_exponent: f64,
    pub implicit_multiplication: bool,
    pub number_scales: bool,
    #[cfg(feature = "date")]
    pub anchor_date: Option<&'a Date>,
    /// Display format for dates; `MMDDYYYY` also makes ambiguous `NN-NN-YYYY` input month-first.
    #[cfg(feature = "date")]
    pub date_format: DateFormat,
    /// Snap `+`/`-` results that are pure floating-point cancellation noise to 0
    /// (`0.1 + 0.2 - 0.3` = 0).
    pub snap_cancellation: bool,
    #[cfg(not(feature = "date"))]
    pub _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> From<&'a crate::Abacus> for EvalSettings<'a> {
    #[inline]
    fn from(abacus: &'a crate::Abacus) -> Self {
        Self {
            auto_derived: abacus.auto_derived_units(),
            angle_mode: abacus.angle_mode(),
            strict_dimensions: abacus.strict_dimensions(),
            #[cfg(feature = "intervals")]
            default_interval_style: abacus.interval_style(),
            #[cfg(feature = "date")]
            default_timezone: abacus.default_timezone(),
            #[cfg(feature = "date")]
            weekend: abacus.weekend(),
            max_recursion_depth: abacus.max_recursion_depth(),
            max_exponent: abacus.max_exponent(),
            implicit_multiplication: abacus.implicit_multiplication(),
            number_scales: abacus.number_scales(),
            #[cfg(feature = "date")]
            anchor_date: abacus.anchor_date(),
            #[cfg(feature = "date")]
            date_format: abacus.date_format(),
            snap_cancellation: abacus.snap_cancellation(),
            #[cfg(not(feature = "date"))]
            _marker: std::marker::PhantomData,
        }
    }
}
