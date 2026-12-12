use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const FREQ: [i8; 9] = [0, 0, -1, 0, 0, 0, 0, 0, 0];
const FORCE: [i8; 9] = [1, 1, -2, 0, 0, 0, 0, 0, 0];
const PRESSURE: [i8; 9] = [-1, 1, -2, 0, 0, 0, 0, 0, 0];
const ENERGY: [i8; 9] = [2, 1, -2, 0, 0, 0, 0, 0, 0];
const POWER: [i8; 9] = [2, 1, -3, 0, 0, 0, 0, 0, 0];
const CHARGE: [i8; 9] = [0, 0, 1, 1, 0, 0, 0, 0, 0];
const VOLTAGE: [i8; 9] = [2, 1, -3, -1, 0, 0, 0, 0, 0];
const CAPACITANCE: [i8; 9] = [-2, -1, 4, 2, 0, 0, 0, 0, 0];
const RESISTANCE: [i8; 9] = [2, 1, -3, -2, 0, 0, 0, 0, 0];
const CONDUCTANCE: [i8; 9] = [-2, -1, 3, 2, 0, 0, 0, 0, 0];
const FLUX: [i8; 9] = [2, 1, -2, -1, 0, 0, 0, 0, 0];
const B_FIELD: [i8; 9] = [0, 1, -2, -1, 0, 0, 0, 0, 0];
const INDUCTANCE: [i8; 9] = [2, 1, -2, -2, 0, 0, 0, 0, 0];
const LUMINOUS: [i8; 9] = [0, 0, 0, 0, 0, 0, 1, 0, 0];
const ILLUMINANCE: [i8; 9] = [-2, 0, 0, 0, 0, 0, 1, 0, 0];
const DOSE: [i8; 9] = [2, 0, -2, 0, 0, 0, 0, 0, 0];
const CATALYTIC: [i8; 9] = [0, 0, -1, 0, 0, 1, 0, 0, 0];

/// Base SI derived units plus frequently used prefixed forms (all remaining SI prefixes resolve
/// lazily in `UnitRegistry`).
const DERIVED_UNIT_DEFS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "hertz|hertzs|Hz",
        display: "Hz",
        scalar: 1.0,
        dims: FREQ,
    },
    UnitDefinition {
        keys: "kilohertz|kHz",
        display: "kHz",
        scalar: 1e3,
        dims: FREQ,
    },
    UnitDefinition {
        keys: "megahertz|MHz",
        display: "MHz",
        scalar: 1e6,
        dims: FREQ,
    },
    UnitDefinition {
        keys: "gigahertz|GHz",
        display: "GHz",
        scalar: 1e9,
        dims: FREQ,
    },
    UnitDefinition {
        keys: "newton|newtons|N",
        display: "N",
        scalar: 1000.0,
        dims: FORCE,
    },
    UnitDefinition {
        keys: "kilonewton|kilonewtons|kN",
        display: "kN",
        scalar: 1e6,
        dims: FORCE,
    },
    UnitDefinition {
        keys: "meganewton|meganewtons|MN",
        display: "MN",
        scalar: 1e9,
        dims: FORCE,
    },
    UnitDefinition {
        keys: "pascal|pascals|Pa",
        display: "Pa",
        scalar: 1000.0,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "hectopascal|hectopascals|hPa",
        display: "hPa",
        scalar: 1e5,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "kilopascal|kilopascals|kPa",
        display: "kPa",
        scalar: 1e6,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "megapascal|megapascals|MPa",
        display: "MPa",
        scalar: 1e9,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "gigapascal|gigapascals|GPa",
        display: "GPa",
        scalar: 1e12,
        dims: PRESSURE,
    },
    UnitDefinition {
        keys: "joule|joules|J",
        display: "J",
        scalar: 1000.0,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "kilojoule|kilojoules|kJ",
        display: "kJ",
        scalar: 1e6,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "megajoule|megajoules|MJ",
        display: "MJ",
        scalar: 1e9,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "gigajoule|gigajoules|GJ",
        display: "GJ",
        scalar: 1e12,
        dims: ENERGY,
    },
    UnitDefinition {
        keys: "watt|watts|W",
        display: "W",
        scalar: 1000.0,
        dims: POWER,
    },
    UnitDefinition {
        keys: "milliwatt|milliwatts|mW",
        display: "mW",
        scalar: 1.0,
        dims: POWER,
    },
    UnitDefinition {
        keys: "kilowatt|kilowatts|kW",
        display: "kW",
        scalar: 1e6,
        dims: POWER,
    },
    UnitDefinition {
        keys: "megawatt|megawatts|MW",
        display: "MW",
        scalar: 1e9,
        dims: POWER,
    },
    UnitDefinition {
        keys: "gigawatt|gigawatts|GW",
        display: "GW",
        scalar: 1e12,
        dims: POWER,
    },
    UnitDefinition {
        keys: "coulomb|coulombs|C",
        display: "C",
        scalar: 1.0,
        dims: CHARGE,
    },
    UnitDefinition {
        keys: "mC",
        display: "mC",
        scalar: 1e-3,
        dims: CHARGE,
    },
    UnitDefinition {
        keys: "μC|\u{b5}C",
        display: "μC",
        scalar: 1e-6,
        dims: CHARGE,
    },
    UnitDefinition {
        keys: "volt|volts|V",
        display: "V",
        scalar: 1000.0,
        dims: VOLTAGE,
    },
    UnitDefinition {
        keys: "millivolt|millivolts|mV",
        display: "mV",
        scalar: 1.0,
        dims: VOLTAGE,
    },
    UnitDefinition {
        keys: "kilovolt|kilovolts|kV",
        display: "kV",
        scalar: 1e6,
        dims: VOLTAGE,
    },
    UnitDefinition {
        keys: "farad|farads|F",
        display: "F",
        scalar: 0.001,
        dims: CAPACITANCE,
    },
    UnitDefinition {
        keys: "mF",
        display: "mF",
        scalar: 1e-6,
        dims: CAPACITANCE,
    },
    UnitDefinition {
        keys: "μF|\u{b5}F",
        display: "μF",
        scalar: 1e-9,
        dims: CAPACITANCE,
    },
    UnitDefinition {
        keys: "nF",
        display: "nF",
        scalar: 1e-12,
        dims: CAPACITANCE,
    },
    UnitDefinition {
        keys: "pF",
        display: "pF",
        scalar: 1e-15,
        dims: CAPACITANCE,
    },
    UnitDefinition {
        keys: "ohm|ohms|Ω",
        display: "Ω",
        scalar: 1000.0,
        dims: RESISTANCE,
    },
    UnitDefinition {
        keys: "kΩ",
        display: "kΩ",
        scalar: 1e6,
        dims: RESISTANCE,
    },
    UnitDefinition {
        keys: "MΩ",
        display: "MΩ",
        scalar: 1e9,
        dims: RESISTANCE,
    },
    UnitDefinition {
        keys: "siemens|S",
        display: "S",
        scalar: 0.001,
        dims: CONDUCTANCE,
    },
    UnitDefinition {
        keys: "weber|webers|Wb",
        display: "Wb",
        scalar: 1000.0,
        dims: FLUX,
    },
    UnitDefinition {
        keys: "tesla|teslas|T",
        display: "T",
        scalar: 1000.0,
        dims: B_FIELD,
    },
    UnitDefinition {
        keys: "mT",
        display: "mT",
        scalar: 1.0,
        dims: B_FIELD,
    },
    UnitDefinition {
        keys: "henry|henrys|H",
        display: "H",
        scalar: 1000.0,
        dims: INDUCTANCE,
    },
    UnitDefinition {
        keys: "mH",
        display: "mH",
        scalar: 1.0,
        dims: INDUCTANCE,
    },
    UnitDefinition {
        keys: "μH|\u{b5}H",
        display: "μH",
        scalar: 1e-3,
        dims: INDUCTANCE,
    },
    UnitDefinition {
        keys: "lumen|lumens|lm",
        display: "lm",
        scalar: 1.0,
        dims: LUMINOUS,
    },
    UnitDefinition {
        keys: "lux|luxs|lx",
        display: "lx",
        scalar: 1.0,
        dims: ILLUMINANCE,
    },
    UnitDefinition {
        keys: "becquerel|becquerels|Bq",
        display: "Bq",
        scalar: 1.0,
        dims: FREQ,
    },
    UnitDefinition {
        keys: "gray|grays|Gy",
        display: "Gy",
        scalar: 1.0,
        dims: DOSE,
    },
    UnitDefinition {
        keys: "sievert|sieverts|Sv",
        display: "Sv",
        scalar: 1.0,
        dims: DOSE,
    },
    // Revolutions per minute, as a rotation frequency (cycles): 60 rpm = 1 Hz.
    UnitDefinition {
        keys: "rpm|RPM",
        display: "rpm",
        scalar: 1.0 / 60.0,
        dims: FREQ,
    },
    // Parts per million / billion (dimensionless fractions).
    UnitDefinition {
        keys: "ppm",
        display: "ppm",
        scalar: 1e-6,
        dims: [0; 9],
    },
    UnitDefinition {
        keys: "ppb",
        display: "ppb",
        scalar: 1e-9,
        dims: [0; 9],
    },
    // The speed of light in vacuum, exact by definition of the meter.
    UnitDefinition {
        keys: "speed_of_light|lightspeed",
        display: "speed_of_light",
        scalar: 299_792_458.0,
        dims: [1, 0, -1, 0, 0, 0, 0, 0, 0],
    },
    UnitDefinition {
        keys: "katal|katals|kat",
        display: "kat",
        scalar: 1.0,
        dims: CATALYTIC,
    },
];

pub(crate) fn register_derived_units(map: &mut UnitMap) {
    register_unit_definitions(map, DERIVED_UNIT_DEFS);
}
