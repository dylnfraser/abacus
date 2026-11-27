use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
const TIME: [i8; 9] = [0, 0, 1, 0, 0, 0, 0, 0, 0];
const SPEED: [i8; 9] = [1, 0, -1, 0, 0, 0, 0, 0, 0];
const VOLUME: [i8; 9] = [3, 0, 0, 0, 0, 0, 0, 0, 0];

const HUMOROUS_UNITS: &[UnitDefinition] = &[
    // Smoot: 67 inches = 1.7018 m
    UnitDefinition {
        keys: "smoot|smoots",
        display: "smoot",
        scalar: 1.7018,
        dims: LENGTH,
    },
    // Shake: 10 ns = 1e-8 s
    UnitDefinition {
        keys: "shake|shakes",
        display: "shake",
        scalar: 1e-8,
        dims: TIME,
    },
    // Jiffy: 1/60 s
    UnitDefinition {
        keys: "jiffy|jiffies",
        display: "jiffy",
        scalar: 1.0 / 60.0,
        dims: TIME,
    },
    // Fortnight: 14 days = 1,209,600 s
    UnitDefinition {
        keys: "fortnight|fortnights",
        display: "fortnight",
        scalar: 1_209_600.0,
        dims: TIME,
    },
    // Furlong per fortnight: 201.168 m / 1,209,600 s
    UnitDefinition {
        keys: "furlong_per_fortnight|furlongs_per_fortnight",
        display: "fur/fortnight",
        scalar: 201.168 / 1_209_600.0,
        dims: SPEED,
    },
    // Barn-megaparsec: 1e-28 m^2 * 3.0856775814913673e22 m
    UnitDefinition {
        keys: "barn_megaparsec|barn_Mpc",
        display: "barn_Mpc",
        scalar: 3.085_677_581_491_367_3e-6,
        dims: VOLUME,
    },
    // Note: `attoparsec`/`apc` is already covered by SI-prefixed `parsec` (`pc`) with exact
    // `30_856_775_814_913_673.0 / 1e18 = 0.030856775814913673 m`.
];

pub(crate) fn register_humorous_units(map: &mut UnitMap) {
    register_unit_definitions(map, HUMOROUS_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_humorous_units() {
        let mut units = UnitMap::default();
        register_humorous_units(&mut units);

        assert_eq!(units.get("smoot").unwrap().scalar, 1.7018);
        assert_eq!(units.get("fortnight").unwrap().scalar, 1_209_600.0);
    }
}
