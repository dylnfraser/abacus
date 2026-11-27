use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const SPEED: [i8; 9] = [1, 0, -1, 0, 0, 0, 0, 0, 0];

pub const SPEED_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "mph|miles_per_hour",
        display: "mph",
        scalar: 1_609.344 / 3600.0,
        dims: SPEED,
    },
    UnitDefinition {
        keys: "kmph|kph|kilometers_per_hour|kilometres_per_hour",
        display: "kmph",
        scalar: 1000.0 / 3600.0,
        dims: SPEED,
    },
];

pub(crate) fn register_speed_units(map: &mut UnitMap) {
    register_unit_definitions(map, SPEED_UNITS);
}
