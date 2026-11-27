use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];

const TYPO_UNITS: &[UnitDefinition] = &[
    // Desktop-publishing point: 1/72 inch = 0.0254 / 72 m.
    // `pt` is the (US) pint, so the point is written `point`/`points` (or `typ_pt`).
    UnitDefinition {
        keys: "point|points|typ_pt|pt_type",
        display: "point",
        scalar: 0.0254 / 72.0,
        dims: LENGTH,
    },
    // Pica: 12 points = 1/6 inch
    UnitDefinition {
        keys: "pica|picas",
        display: "pica",
        scalar: 0.0254 / 6.0,
        dims: LENGTH,
    },
    // Twip: 1/20 point = 1/1440 inch
    UnitDefinition {
        keys: "twip|twips",
        display: "twip",
        scalar: 0.0254 / 1440.0,
        dims: LENGTH,
    },
];

pub(crate) fn register_typography_units(map: &mut UnitMap) {
    register_unit_definitions(map, TYPO_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_typography_units() {
        let mut units = UnitMap::default();
        register_typography_units(&mut units);

        assert_eq!(units.get("pica").unwrap().scalar, 0.0254 / 6.0);
    }
}
