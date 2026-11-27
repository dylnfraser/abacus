use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const DIMLESS: [i8; 9] = [0; 9];

const ANGLE_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "radian|radians|rad",
        display: "rad",
        scalar: 1.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "degree|degrees|deg|°",
        display: "deg",
        scalar: std::f64::consts::PI / 180.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "turn|turns",
        display: "turn",
        scalar: 2.0 * std::f64::consts::PI,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "arcminute|arcminutes|arcmin",
        display: "arcmin",
        scalar: std::f64::consts::PI / (180.0 * 60.0),
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "arcsecond|arcseconds|arcsec",
        display: "arcsec",
        scalar: std::f64::consts::PI / (180.0 * 3_600.0),
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "gradian|gradians|grad|gon",
        display: "grad",
        scalar: std::f64::consts::PI / 200.0,
        dims: DIMLESS,
    },
];

pub(crate) fn register_angle_units(map: &mut UnitMap) {
    register_unit_definitions(map, ANGLE_UNITS);
}
