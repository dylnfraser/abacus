use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
const MASS: [i8; 9] = [0, 1, 0, 0, 0, 0, 0, 0, 0];
const JANSKY: [i8; 9] = [0, 1, -2, 0, 0, 0, 0, 0, 0];

pub(crate) const PARSEC_SCALAR: f64 = 30_856_775_814_913_673.0;

const ASTRO_UNITS: &[UnitDefinition] = &[
    // AU: 149,597,870,700 m
    UnitDefinition {
        keys: "astronomical_unit|astronomical_units|au|AU",
        display: "au",
        scalar: 149_597_870_700.0,
        dims: LENGTH,
    },
    // Light year: 9,460,730,472,580,800 m
    UnitDefinition {
        keys: "light_year|light_years|lightyear|lightyears|ly",
        display: "ly",
        scalar: 9_460_730_472_580_800.0,
        dims: LENGTH,
    },
    // Parsec and hot prefixed forms (all other SI prefixes including `apc`/`attoparsec` resolve lazily).
    UnitDefinition {
        keys: "parsec|parsecs|pc",
        display: "pc",
        scalar: PARSEC_SCALAR,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "kiloparsec|kiloparsecs|kpc",
        display: "kpc",
        scalar: PARSEC_SCALAR * 1e3,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "megaparsec|megaparsecs|Mpc",
        display: "Mpc",
        scalar: PARSEC_SCALAR * 1e6,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "gigaparsec|gigaparsecs|Gpc",
        display: "Gpc",
        scalar: PARSEC_SCALAR * 1e9,
        dims: LENGTH,
    },
    // Solar Mass (CODATA 2022 / IAU 2015 nominal GM_sun / G): 1.98841e30 kg = 1.98841e33 g
    UnitDefinition {
        keys: "solar_mass|M_sun",
        display: "M_sun",
        scalar: 1.988_41e33,
        dims: MASS,
    },
    // Jansky: 1e-26 W/(m^2 * Hz) = 1e-23 g/s^2
    UnitDefinition {
        keys: "jansky|janskys|janskies|Jy",
        display: "Jy",
        scalar: 1e-23,
        dims: JANSKY,
    },
];

pub(crate) fn register_astronomical_units(map: &mut UnitMap) {
    register_unit_definitions(map, ASTRO_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_astronomical_units() {
        let mut units = UnitMap::default();
        register_astronomical_units(&mut units);

        assert_eq!(units.get("au").unwrap().scalar, 149_597_870_700.0);
        assert_eq!(units.get("ly").unwrap().scalar, 9_460_730_472_580_800.0);
        assert_eq!(units.get("kpc").unwrap().scalar, PARSEC_SCALAR * 1e3);
    }
}
