use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const DIMLESS: [i8; 9] = [0; 9];

const NUMBER_SCALE_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "hundred|hundreds",
        display: "hundred",
        scalar: 100.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "thousand|thousands",
        display: "thousand",
        scalar: 1_000.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "million|millions",
        display: "million",
        scalar: 1_000_000.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "billion|billions",
        display: "billion",
        scalar: 1_000_000_000.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "trillion|trillions",
        display: "trillion",
        scalar: 1_000_000_000_000.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "quadrillion|quadrillions",
        display: "quadrillion",
        scalar: 1e15,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "quintillion|quintillions",
        display: "quintillion",
        scalar: 1e18,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "sextillion|sextillions",
        display: "sextillion",
        scalar: 1e21,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "septillion|septillions",
        display: "septillion",
        scalar: 1e24,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "googol|googols",
        display: "googol",
        scalar: 1e100,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "dozen|dozens",
        display: "dozen",
        scalar: 12.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "bakers_dozen|bakers_dozens|baker_dozen",
        display: "bakers_dozen",
        scalar: 13.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "gross|grosses",
        display: "gross",
        scalar: 144.0,
        dims: DIMLESS,
    },
    UnitDefinition {
        keys: "myriad|myriads",
        display: "myriad",
        scalar: 10_000.0,
        dims: DIMLESS,
    },
];

pub(crate) fn register_number_scale_units(map: &mut UnitMap) {
    register_unit_definitions(map, NUMBER_SCALE_UNITS);
}
