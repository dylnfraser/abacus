use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const TIME: [i8; 9] = [0, 0, 1, 0, 0, 0, 0, 0, 0];
#[cfg(feature = "date")]
use crate::units::date::{SECONDS_PER_AVERAGE_MONTH, SECONDS_PER_AVERAGE_YEAR};
#[cfg(not(feature = "date"))]
const SECONDS_PER_AVERAGE_YEAR: f64 = 365.2425 * 86_400.0;
#[cfg(not(feature = "date"))]
const SECONDS_PER_AVERAGE_MONTH: f64 = SECONDS_PER_AVERAGE_YEAR / 12.0;

const TEMPORAL_UNIT_DEFS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "minute|minutes|min",
        display: "min",
        scalar: 60.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "hour|hours|h|hr|hrs",
        display: "h",
        scalar: 3_600.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "day|days|d",
        display: "d",
        scalar: 86_400.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "week|weeks|wk",
        display: "wk",
        scalar: 604_800.0,
        dims: TIME,
    },
    // Calendar durations: calendar-aware on dates, average Gregorian length when converted.
    UnitDefinition {
        keys: "month|months|mo|mos",
        display: "mo",
        scalar: SECONDS_PER_AVERAGE_MONTH,
        dims: TIME,
    },
    UnitDefinition {
        keys: "year|years|yr|yrs",
        display: "yr",
        scalar: SECONDS_PER_AVERAGE_YEAR,
        dims: TIME,
    },
    // Business-day units: shared Arc per canonical display symbol.
    UnitDefinition {
        keys: "business day|business days|business_day|business_days",
        display: "business_days",
        scalar: 86_400.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "bday|bdays",
        display: "bdays",
        scalar: 86_400.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "workday|workdays|work day|work days|work_day|work_days|working day|working days|working_day|working_days",
        display: "workdays",
        scalar: 86_400.0,
        dims: TIME,
    },
];

pub(crate) fn register_temporal_units(map: &mut UnitMap) {
    register_unit_definitions(map, TEMPORAL_UNIT_DEFS);
}

/// Whether `symbol` is a business-day unit display symbol. These follow calendar rules
/// rather than a fixed conversion, so they must not be merged with other time units.
#[inline]
pub(crate) fn is_business_day_symbol(symbol: &str) -> bool {
    matches!(
        symbol,
        "business day"
            | "business days"
            | "business_day"
            | "business_days"
            | "bday"
            | "bdays"
            | "workday"
            | "workdays"
            | "work day"
            | "work days"
            | "work_day"
            | "work_days"
            | "working day"
            | "working days"
            | "working_day"
            | "working_days"
    )
}
