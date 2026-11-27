use crate::{AngleMode, Date, DateFormat, IntervalStyle, TimeZone, WeekendDays};

/// Zero-copy borrowed settings passed through lexing, parsing and evaluation without cloning
/// `Date` or `TimeZone` on every call.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EvalSettings<'a> {
    pub auto_derived: bool,
    pub angle_mode: AngleMode,
    pub strict_dimensions: bool,
    pub default_interval_style: Option<IntervalStyle>,
    pub default_timezone: Option<&'a TimeZone>,
    pub weekend: WeekendDays,
    pub max_recursion_depth: usize,
    pub max_exponent: f64,
    pub implicit_multiplication: bool,
    pub number_scales: bool,
    pub anchor_date: Option<&'a Date>,
    /// Display format for dates; `MMDDYYYY` also makes ambiguous `NN-NN-YYYY` input month-first.
    pub date_format: DateFormat,
    /// Snap `+`/`-` results that are pure floating-point cancellation noise to 0
    /// (`0.1 + 0.2 - 0.3` = 0).
    pub snap_cancellation: bool,
}

impl<'a> From<&'a crate::Abacus> for EvalSettings<'a> {
    #[inline]
    fn from(abacus: &'a crate::Abacus) -> Self {
        Self {
            auto_derived: abacus.auto_derived_units(),
            angle_mode: abacus.angle_mode(),
            strict_dimensions: abacus.strict_dimensions(),
            default_interval_style: abacus.interval_style(),
            default_timezone: abacus.default_timezone(),
            weekend: abacus.weekend(),
            max_recursion_depth: abacus.max_recursion_depth(),
            max_exponent: abacus.max_exponent(),
            implicit_multiplication: abacus.implicit_multiplication(),
            number_scales: abacus.number_scales(),
            anchor_date: abacus.anchor_date(),
            date_format: abacus.date_format(),
            snap_cancellation: abacus.snap_cancellation(),
        }
    }
}
