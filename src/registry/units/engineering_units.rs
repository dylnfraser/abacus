use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

// Canonical mass is the gram, so 1 J = 1000 g·m²/s², 1 W = 1000 g·m²/s³, 1 Pa = 1000 g/(m·s²).
const ENERGY: [i8; 9] = [2, 1, -2, 0, 0, 0, 0, 0, 0];
const POWER: [i8; 9] = [2, 1, -3, 0, 0, 0, 0, 0, 0];
const PRESSURE: [i8; 9] = [-1, 1, -2, 0, 0, 0, 0, 0, 0];
const FORCE: [i8; 9] = [1, 1, -2, 0, 0, 0, 0, 0, 0];

/// Watt-hour: 3600 J. Hot prefixed forms are registered eagerly; all other SI prefixes resolve lazily.
pub(crate) const WATT_HOUR_SCALAR: f64 = 3_600_000.0;

const ENGINEERING_UNITS: &[UnitDefinition] = &[
    // Thermochemical calorie: exactly 4.184 J.
    UnitDefinition {
        keys: "calorie|calories|cal|cal_th",
        display: "cal",
        scalar: 4_184.0,
        dims: ENERGY,
    },
    // Kilocalorie / food Calorie (thermochemical): 4184 J.
    UnitDefinition {
        keys: "kilocalorie|kilocalories|kcal|Cal",
        display: "kcal",
        scalar: 4_184_000.0,
        dims: ENERGY,
    },
    // International Steam Table calorie: exactly 4.1868 J.
    UnitDefinition {
        keys: "cal_IT",
        display: "cal_IT",
        scalar: 4_186.8,
        dims: ENERGY,
    },
    // British thermal unit (International Table): 1055.05585262 J.
    UnitDefinition {
        keys: "BTU|Btu|btu",
        display: "BTU",
        scalar: 1_055_055.852_62,
        dims: ENERGY,
    },
    // Mechanical (imperial) horsepower: 550 ft·lbf/s = 745.69987158227022 W.
    UnitDefinition {
        keys: "horsepower|hp",
        display: "hp",
        scalar: 745_699.871_582_270_2,
        dims: POWER,
    },
    // Metric horsepower (PS): 75 kgf·m/s = 735.49875 W. (No `PS` alias: that is peta-siemens.)
    UnitDefinition {
        keys: "hp_metric|metric_horsepower",
        display: "hp_metric",
        scalar: 735_498.75,
        dims: POWER,
    },
    // Pound-force per square inch: 1 lbf / 1 in^2 = 453.59237 * 9.80665 / 0.0254^2 g/(m·s^2).
    UnitDefinition {
        keys: "psi",
        display: "psi",
        scalar: 6_894_757.293_168_361,
        dims: PRESSURE,
    },
    // Pound-force: 4.4482216152605 N.
    UnitDefinition {
        keys: "lbf|poundforce|pound_force",
        display: "lbf",
        scalar: 4_448.221_615_260_5,
        dims: FORCE,
    },
    // Watt-hour: 3600 J, plus hot prefixed forms (all other SI prefixes resolve lazily).
    UnitDefinition {
        keys: "Wh|watthour|watthours|watt_hour|watt_hours",
        display: "Wh",
        scalar: WATT_HOUR_SCALAR,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "kWh|kilowatthour|kilowatthours",
        display: "kWh",
        scalar: WATT_HOUR_SCALAR * 1e3,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "MWh|megawatthour|megawatthours",
        display: "MWh",
        scalar: WATT_HOUR_SCALAR * 1e6,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "GWh|gigawatthour|gigawatthours",
        display: "GWh",
        scalar: WATT_HOUR_SCALAR * 1e9,
        dims: ENERGY,
    },
];

pub(crate) fn register_engineering_units(map: &mut UnitMap) {
    register_unit_definitions(map, ENGINEERING_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::dimensions::Dimensions;

    #[test]
    fn registers_engineering_units() {
        let mut units = UnitMap::default();
        register_engineering_units(&mut units);

        assert_eq!(units.get("cal").unwrap().scalar, 4_184.0);
        assert_eq!(units.get("Cal").unwrap().scalar, 4_184_000.0);
        assert_eq!(units.get("kWh").unwrap().scalar, 3.6e9);
        assert_eq!(units.get("kilowatthours").unwrap().scalar, 3.6e9);
        assert_eq!(
            units.get("MWh").unwrap().dimensions,
            Dimensions::from_i8_9(ENERGY)
        );
        assert_eq!(
            units.get("psi").unwrap().dimensions,
            Dimensions::from_i8_9(PRESSURE)
        );
    }
}
