use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const VOLUME: [i8; 9] = [3, 0, 0, 0, 0, 0, 0, 0, 0];
const MASS: [i8; 9] = [0, 1, 0, 0, 0, 0, 0, 0, 0];
const FORCE: [i8; 9] = [1, 1, -2, 0, 0, 0, 0, 0, 0];

const TRADE_HISTORICAL_UNITS: &[UnitDefinition] = &[
    // Oil Barrel (bbl): 42 US gallons = 0.158987294928 m^3
    UnitDefinition {
        keys: "barrel|barrels|bbl",
        display: "bbl",
        scalar: 0.158_987_294_928,
        dims: VOLUME,
    },
    // Hogshead: 63 US gallons = 0.238480942392 m^3
    UnitDefinition {
        keys: "hogshead|hogsheads",
        display: "hogshead",
        scalar: 0.238_480_942_392,
        dims: VOLUME,
    },
    // Carat (ct): 0.2 g
    UnitDefinition {
        keys: "carat|carats|ct",
        display: "ct",
        scalar: 0.2,
        dims: MASS,
    },
    // Troy Ounce (ozt): 31.1034768 g
    UnitDefinition {
        keys: "troy_ounce|troy_ounces|ozt",
        display: "ozt",
        scalar: 31.103_476_8,
        dims: MASS,
    },
    // Slug: 1 lbf / (1 ft/s^2) = 453.59237 * 9.80665 / 0.3048 g
    UnitDefinition {
        keys: "slug|slugs",
        display: "slug",
        scalar: 14_593.902_937_206_365,
        dims: MASS,
    },
    // Poundal (pdl): 0.138254954376 N = 138.254954376 g*m/s^2
    UnitDefinition {
        keys: "poundal|poundals|pdl",
        display: "pdl",
        scalar: 138.254_954_376,
        dims: FORCE,
    },
];

pub(crate) fn register_trade_historical_units(map: &mut UnitMap) {
    register_unit_definitions(map, TRADE_HISTORICAL_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_trade_historical_units() {
        let mut units = UnitMap::default();
        register_trade_historical_units(&mut units);

        assert_eq!(units.get("bbl").unwrap().scalar, 0.158_987_294_928);
        assert_eq!(units.get("ct").unwrap().scalar, 0.2);
    }
}
