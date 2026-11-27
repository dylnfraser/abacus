use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
const AREA: [i8; 9] = [2, 0, 0, 0, 0, 0, 0, 0, 0];
const MASS: [i8; 9] = [0, 1, 0, 0, 0, 0, 0, 0, 0];
const PRESSURE: [i8; 9] = [-1, 1, -2, 0, 0, 0, 0, 0, 0];
const ENERGY: [i8; 9] = [2, 1, -2, 0, 0, 0, 0, 0, 0];
const B_FIELD: [i8; 9] = [0, 1, -2, -1, 0, 0, 0, 0, 0];
const FLUX: [i8; 9] = [2, 1, -2, -1, 0, 0, 0, 0, 0];
const DYN_VISC: [i8; 9] = [-1, 1, -1, 0, 0, 0, 0, 0, 0];
const KIN_VISC: [i8; 9] = [2, 0, -1, 0, 0, 0, 0, 0, 0];
const ACCEL: [i8; 9] = [1, 0, -2, 0, 0, 0, 0, 0, 0];

const CGS_UNITS: &[UnitDefinition] = &[
    // Units without metric prefixes
    UnitDefinition {
        keys: "angstrom|Å",
        display: "Å",
        scalar: 1e-10,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "atmosphere|atm",
        display: "atm",
        scalar: 1.013_25e8,
        dims: PRESSURE,
    },
    // Torr: 101,325/760 Pa (exact by definition)
    UnitDefinition {
        keys: "torr|Torr",
        display: "torr",
        scalar: 101_325.0 * 1000.0 / 760.0,
        dims: PRESSURE,
    },
    // Conventional millimetre of mercury: 133.322387415 Pa (differs from torr by ~1.4e-7)
    UnitDefinition {
        keys: "mmHg",
        display: "mmHg",
        scalar: 133_322.387_415,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "barn|b_barn",
        display: "barn",
        scalar: 1e-28,
        dims: AREA,
    },
    // Prefixable CGS/physics base units + hot prefixed forms (all other SI prefixes resolve lazily).
    UnitDefinition {
        keys: "electronvolt|eV",
        display: "eV",
        scalar: 1.602_176_634e-16,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "keV",
        display: "keV",
        scalar: 1.602_176_634e-13,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "MeV",
        display: "MeV",
        scalar: 1.602_176_634e-10,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "GeV",
        display: "GeV",
        scalar: 1.602_176_634e-7,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "TeV",
        display: "TeV",
        scalar: 1.602_176_634e-4,
        dims: ENERGY,
    },
    // Dalton / amu (CODATA 2022): 1.66053906892e-27 kg = 1.66053906892e-24 g
    UnitDefinition {
        keys: "dalton|Da|amu",
        display: "Da",
        scalar: 1.660_539_068_92e-24,
        dims: MASS,
    },
    UnitDefinition {
        keys: "kDa",
        display: "kDa",
        scalar: 1.660_539_068_92e-21,
        dims: MASS,
    },
    UnitDefinition {
        keys: "bar",
        display: "bar",
        scalar: 1e8,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "mbar",
        display: "mbar",
        scalar: 1e5,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "gauss|G",
        display: "G",
        scalar: 0.1,
        dims: B_FIELD,
    },
    UnitDefinition {
        keys: "maxwell|Mx",
        display: "Mx",
        scalar: 1e-5,
        dims: FLUX,
    },
    UnitDefinition {
        keys: "poise|P",
        display: "P",
        scalar: 100.0,
        dims: DYN_VISC,
    },
    UnitDefinition {
        keys: "stokes|St",
        display: "St",
        scalar: 1e-4,
        dims: KIN_VISC,
    },
    UnitDefinition {
        keys: "galileo|Gal",
        display: "Gal",
        scalar: 0.01,
        dims: ACCEL,
    },
];

pub(crate) fn register_cgs_physics_units(map: &mut UnitMap) {
    register_unit_definitions(map, CGS_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_cgs_physics_units() {
        let mut units = UnitMap::default();
        register_cgs_physics_units(&mut units);

        assert_eq!(units.get("Å").unwrap().scalar, 1e-10);
        assert_eq!(units.get("eV").unwrap().scalar, 1.602_176_634e-16);
        assert!((units.get("keV").unwrap().scalar - 1.602_176_634e-13).abs() < 1e-25);
        assert_eq!(units.get("atm").unwrap().scalar, 1.013_25e8);
        assert_eq!(units.get("mmHg").unwrap().scalar, 133_322.387_415);
        assert_eq!(
            units.get("torr").unwrap().scalar,
            101_325.0 * 1000.0 / 760.0
        );
        assert_eq!(units.get("Da").unwrap().scalar, 1.660_539_068_92e-24);
    }
}
