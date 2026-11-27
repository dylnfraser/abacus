use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const INFO: [i8; 9] = [0, 0, 0, 0, 0, 0, 0, 1, 0];

const COMPUTING_NICHE_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "nibble|nibbles",
        display: "nibble",
        scalar: 4.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "crumb|crumbs",
        display: "crumb",
        scalar: 2.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "word|words",
        display: "word",
        scalar: 16.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "dword|dwords",
        display: "dword",
        scalar: 32.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "qword|qwords",
        display: "qword",
        scalar: 64.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "shannon|shannons|Sh",
        display: "Sh",
        scalar: 1.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "hartley|hartleys|ban|Hart",
        display: "Hart",
        scalar: std::f64::consts::LOG2_10,
        dims: INFO,
    },
    UnitDefinition {
        keys: "nat|nats",
        display: "nat",
        scalar: std::f64::consts::LOG2_E,
        dims: INFO,
    },
];

pub(crate) fn register_computing_niche_units(map: &mut UnitMap) {
    register_unit_definitions(map, COMPUTING_NICHE_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_computing_niche_units() {
        let mut units = UnitMap::default();
        register_computing_niche_units(&mut units);

        assert_eq!(units.get("nibble").unwrap().scalar, 4.0);
        assert_eq!(units.get("crumb").unwrap().scalar, 2.0);
        assert_eq!(units.get("dword").unwrap().scalar, 32.0);
    }
}
