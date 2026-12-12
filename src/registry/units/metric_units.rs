use std::{
    borrow::Cow,
    sync::{Arc, OnceLock, PoisonError, RwLock},
};

use crate::{
    registry::{
        helpers::{
            UnitDefinition, UnitMap,
            fx_hash::{FxBuildHasher, FxHashMap},
            register_unit_definitions,
            scalar_prefixes::{ScalarPrefix, gen_prefixes},
            storage_prefixes::BINARY_STORAGE_PREFIXES,
        },
        units::{
            angle_units::register_angle_units, derived_units::register_derived_units,
            imperial_units::register_imperial_units, speed_units::register_speed_units,
            storage_units::register_storage_units, temporal_units::register_temporal_units,
            volume_units::register_volume_and_area_units,
        },
    },
    units::{
        dimensions::Dimensions,
        unit::{Sym, Unit, UnitExpr},
        value::StackStr,
    },
};

#[cfg(feature = "currencies")]
use crate::registry::units::currency_units::register_currency_units;
#[cfg(feature = "humorous-units")]
use crate::registry::units::humorous_units::register_humorous_units;
#[cfg(feature = "number-scales")]
use crate::registry::units::number_scale_units::register_number_scale_units;
#[cfg(feature = "scientific-units")]
use crate::registry::units::{
    astronomical_units::{PARSEC_SCALAR, register_astronomical_units},
    cgs_physics_units::register_cgs_physics_units,
    computing_niche_units::register_computing_niche_units,
    engineering_units::{WATT_HOUR_SCALAR, register_engineering_units},
    nautical_units::register_nautical_units,
    trade_historical_units::register_trade_historical_units,
    typography_units::register_typography_units,
};

pub static METRIC_PREFIXES: &[ScalarPrefix] = gen_prefixes! {
    "quetta",  "Q",  1e30,   30;
    "ronna",   "R",  1e27,   27;
    "yotta",   "Y",  1e24,   24;
    "zetta",   "Z",  1e21,   21;
    "exa",     "E",  1e18,   18;
    "peta",    "P",  1e15,   15;
    "tera",    "T",  1e12,   12;
    "giga",    "G",   1e9,    9;
    "mega",    "M",   1e6,    6;
    "kilo",    "k",   1e3,    3;
    "hecto",   "h",   1e2,    2;
    "deca",    "da",  1e1,    1;
    "deci",    "d",  1e-1,   -1;
    "centi",   "c",  1e-2,   -2;
    "milli",   "m",  1e-3,   -3;
    "micro",   "μ",  1e-6,   -6;
    "nano",    "n",  1e-9,   -9;
    "pico",    "p",  1e-12, -12;
    "femto",   "f",  1e-15, -15;
    "atto",    "a",  1e-18, -18;
    "zepto",   "z",  1e-21, -21;
    "yocto",   "y",  1e-24, -24;
    "ronto",   "r",  1e-27, -27;
    "quecto",  "q",  1e-30, -30;
};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
const MASS: [i8; 9] = [0, 1, 0, 0, 0, 0, 0, 0, 0];
const TIME: [i8; 9] = [0, 0, 1, 0, 0, 0, 0, 0, 0];
const CURRENT: [i8; 9] = [0, 0, 0, 1, 0, 0, 0, 0, 0];
const TEMP: [i8; 9] = [0, 0, 0, 0, 1, 0, 0, 0, 0];
const AMOUNT: [i8; 9] = [0, 0, 0, 0, 0, 1, 0, 0, 0];
const LUMINOUS: [i8; 9] = [0, 0, 0, 0, 0, 0, 1, 0, 0];
const INFO: [i8; 9] = [0, 0, 0, 0, 0, 0, 0, 1, 0];
const VOLUME: [i8; 9] = [3, 0, 0, 0, 0, 0, 0, 0, 0];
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
const ILLUMINANCE: [i8; 9] = [-2, 0, 0, 0, 0, 0, 1, 0, 0];
const DOSE: [i8; 9] = [2, 0, -2, 0, 0, 0, 0, 0, 0];
const CATALYTIC: [i8; 9] = [0, 0, -1, 0, 0, 1, 0, 0, 0];
#[cfg(feature = "scientific-units")]
const DYN_VISC: [i8; 9] = [-1, 1, -1, 0, 0, 0, 0, 0, 0];
#[cfg(feature = "scientific-units")]
const KIN_VISC: [i8; 9] = [2, 0, -1, 0, 0, 0, 0, 0, 0];
#[cfg(feature = "scientific-units")]
const ACCEL: [i8; 9] = [1, 0, -2, 0, 0, 0, 0, 0, 0];

/// SI base units plus frequently used prefixed forms (all remaining SI prefixes resolve lazily).
const SI_BASE_AND_HOT_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "second|seconds|s|sec|secs",
        display: "s",
        scalar: 1.0,
        dims: TIME,
    },
    UnitDefinition {
        keys: "millisecond|milliseconds|ms",
        display: "ms",
        scalar: 1e-3,
        dims: TIME,
    },
    UnitDefinition {
        keys: "microsecond|microseconds|μs|\u{b5}s",
        display: "μs",
        scalar: 1e-6,
        dims: TIME,
    },
    UnitDefinition {
        keys: "nanosecond|nanoseconds|ns",
        display: "ns",
        scalar: 1e-9,
        dims: TIME,
    },
    UnitDefinition {
        keys: "meter|meters|metre|metres|m",
        display: "m",
        scalar: 1.0,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "kilometer|kilometers|kilometre|kilometres|km",
        display: "km",
        scalar: 1e3,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "centimeter|centimeters|centimetre|centimetres|cm",
        display: "cm",
        scalar: 1e-2,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "millimeter|millimeters|millimetre|millimetres|mm",
        display: "mm",
        scalar: 1e-3,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "micrometer|micrometers|micrometre|micrometres|μm|\u{b5}m",
        display: "μm",
        scalar: 1e-6,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "nanometer|nanometers|nanometre|nanometres|nm",
        display: "nm",
        scalar: 1e-9,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "gram|grams|g",
        display: "g",
        scalar: 1.0,
        dims: MASS,
    },
    UnitDefinition {
        keys: "kilogram|kilograms|kg",
        display: "kg",
        scalar: 1e3,
        dims: MASS,
    },
    UnitDefinition {
        keys: "milligram|milligrams|mg",
        display: "mg",
        scalar: 1e-3,
        dims: MASS,
    },
    UnitDefinition {
        keys: "microgram|micrograms|μg|\u{b5}g",
        display: "μg",
        scalar: 1e-6,
        dims: MASS,
    },
    UnitDefinition {
        keys: "ampere|amperes|A",
        display: "A",
        scalar: 1.0,
        dims: CURRENT,
    },
    UnitDefinition {
        keys: "milliampere|milliamperes|mA",
        display: "mA",
        scalar: 1e-3,
        dims: CURRENT,
    },
    UnitDefinition {
        keys: "microampere|microamperes|μA|\u{b5}A",
        display: "μA",
        scalar: 1e-6,
        dims: CURRENT,
    },
    UnitDefinition {
        keys: "kelvin|kelvins|K",
        display: "K",
        scalar: 1.0,
        dims: TEMP,
    },
    UnitDefinition {
        keys: "mole|moles|mol",
        display: "mol",
        scalar: 1.0,
        dims: AMOUNT,
    },
    UnitDefinition {
        keys: "candela|candelas|cd",
        display: "cd",
        scalar: 1.0,
        dims: LUMINOUS,
    },
];

/// Descriptor for a unit family that accepts SI (or decimal+binary storage) prefixes lazily.
#[derive(Clone, Copy)]
pub(crate) struct PrefixableUnit {
    pub alias: &'static str,
    pub names: &'static str,
    pub dims: [i8; 9],
    pub scalar: f64,
    pub add_plural: bool,
    pub is_storage: bool,
}

const PREFIXABLE_UNITS: &[PrefixableUnit] = &[
    // 7 SI base units
    PrefixableUnit {
        alias: "s",
        names: "second",
        dims: TIME,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "m",
        names: "meter|metre",
        dims: LENGTH,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "g",
        names: "gram",
        dims: MASS,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "A",
        names: "ampere",
        dims: CURRENT,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "K",
        names: "kelvin",
        dims: TEMP,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "mol",
        names: "mole",
        dims: AMOUNT,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "cd",
        names: "candela",
        dims: LUMINOUS,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    // 19 SI derived units
    PrefixableUnit {
        alias: "Hz",
        names: "hertz",
        dims: FREQ,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "N",
        names: "newton",
        dims: FORCE,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Pa",
        names: "pascal",
        dims: PRESSURE,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "J",
        names: "joule",
        dims: ENERGY,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "W",
        names: "watt",
        dims: POWER,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "C",
        names: "coulomb",
        dims: CHARGE,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "V",
        names: "volt",
        dims: VOLTAGE,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "F",
        names: "farad",
        dims: CAPACITANCE,
        scalar: 0.001,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Ω",
        names: "ohm",
        dims: RESISTANCE,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "S",
        names: "siemens",
        dims: CONDUCTANCE,
        scalar: 0.001,
        add_plural: false,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Wb",
        names: "weber",
        dims: FLUX,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "T",
        names: "tesla",
        dims: B_FIELD,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "H",
        names: "henry",
        dims: INDUCTANCE,
        scalar: 1000.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "lm",
        names: "lumen",
        dims: LUMINOUS,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "lx",
        names: "lux",
        dims: ILLUMINANCE,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Bq",
        names: "becquerel",
        dims: FREQ,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Gy",
        names: "gray",
        dims: DOSE,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "Sv",
        names: "sievert",
        dims: DOSE,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    PrefixableUnit {
        alias: "kat",
        names: "katal",
        dims: CATALYTIC,
        scalar: 1.0,
        add_plural: true,
        is_storage: false,
    },
    // Liter
    PrefixableUnit {
        alias: "L",
        names: "liter|litre",
        dims: VOLUME,
        scalar: 1e-3,
        add_plural: true,
        is_storage: false,
    },
    // 2 storage units (decimal exp10 >= 3 + IEC binary prefixes)
    PrefixableUnit {
        alias: "b",
        names: "bit",
        dims: INFO,
        scalar: 1.0,
        add_plural: true,
        is_storage: true,
    },
    PrefixableUnit {
        alias: "B",
        names: "byte",
        dims: INFO,
        scalar: 8.0,
        add_plural: true,
        is_storage: true,
    },
    // Watt-hour, Parsec + 8 CGS/physics symbol-prefixed units
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "Wh",
        names: "watthour",
        dims: ENERGY,
        scalar: WATT_HOUR_SCALAR,
        add_plural: true,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "pc",
        names: "parsec",
        dims: LENGTH,
        scalar: PARSEC_SCALAR,
        add_plural: true,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "eV",
        names: "",
        dims: ENERGY,
        scalar: 1.602_176_634e-16,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "Da",
        names: "",
        dims: MASS,
        scalar: 1.660_539_068_92e-24,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "bar",
        names: "",
        dims: PRESSURE,
        scalar: 1e8,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "G",
        names: "",
        dims: B_FIELD,
        scalar: 0.1,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "Mx",
        names: "",
        dims: FLUX,
        scalar: 1e-5,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "P",
        names: "",
        dims: DYN_VISC,
        scalar: 100.0,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "St",
        names: "",
        dims: KIN_VISC,
        scalar: 1e-4,
        add_plural: false,
        is_storage: false,
    },
    #[cfg(feature = "scientific-units")]
    PrefixableUnit {
        alias: "Gal",
        names: "",
        dims: ACCEL,
        scalar: 0.01,
        add_plural: false,
        is_storage: false,
    },
];

/// Matches a leading SI or binary storage symbol prefix (`k`, `m`, `da`, `μ`, `\u{b5}`, `Ki`, …).
#[inline]
fn split_symbol_prefix(symbol: &str) -> Option<(&'static ScalarPrefix, &str, bool)> {
    let b = symbol.as_bytes();
    // 2-byte prefixes first: `da`, `μ` (CF BC), `µ` (C2 B5), and IEC binary `Ki..Yi`.
    if b.len() >= 3 {
        if b[0] == b'd' && b[1] == b'a' {
            return Some((&METRIC_PREFIXES[11], &symbol[2..], false));
        }
        if (b[0] == 0xCE && b[1] == 0xBC) || (b[0] == 0xC2 && b[1] == 0xB5) {
            return Some((&METRIC_PREFIXES[15], &symbol[2..], false));
        }
        if b[1] == b'i' {
            let idx = match b[0] {
                b'K' => Some(0),
                b'M' => Some(1),
                b'G' => Some(2),
                b'T' => Some(3),
                b'P' => Some(4),
                b'E' => Some(5),
                b'Z' => Some(6),
                b'Y' => Some(7),
                _ => None,
            };
            if let Some(i) = idx {
                return Some((&BINARY_STORAGE_PREFIXES[i], &symbol[2..], true));
            }
        }
    }
    let idx = match b[0] {
        b'Q' => 0,
        b'R' => 1,
        b'Y' => 2,
        b'Z' => 3,
        b'E' => 4,
        b'P' => 5,
        b'T' => 6,
        b'G' => 7,
        b'M' => 8,
        b'k' => 9,
        b'h' => 10,
        b'd' => 12,
        b'c' => 13,
        b'm' => 14,
        b'n' => 16,
        b'p' => 17,
        b'f' => 18,
        b'a' => 19,
        b'z' => 20,
        b'y' => 21,
        b'r' => 22,
        b'q' => 23,
        _ => return None,
    };
    Some((&METRIC_PREFIXES[idx], &symbol[1..], false))
}

#[inline]
fn find_prefixable_by_alias(alias: &str) -> Option<&'static PrefixableUnit> {
    let idx = match alias {
        "s" => 0,
        "m" => 1,
        "g" => 2,
        "A" => 3,
        "K" => 4,
        "mol" => 5,
        "cd" => 6,
        "Hz" => 7,
        "N" => 8,
        "Pa" => 9,
        "J" => 10,
        "W" => 11,
        "C" => 12,
        "V" => 13,
        "F" => 14,
        "Ω" => 15,
        "S" => 16,
        "Wb" => 17,
        "T" => 18,
        "H" => 19,
        "lm" => 20,
        "lx" => 21,
        "Bq" => 22,
        "Gy" => 23,
        "Sv" => 24,
        "kat" => 25,
        "L" => 26,
        "b" => 27,
        "B" => 28,
        #[cfg(feature = "scientific-units")]
        "Wh" => 29,
        #[cfg(feature = "scientific-units")]
        "pc" => 30,
        #[cfg(feature = "scientific-units")]
        "eV" => 31,
        #[cfg(feature = "scientific-units")]
        "Da" => 32,
        #[cfg(feature = "scientific-units")]
        "bar" => 33,
        #[cfg(feature = "scientific-units")]
        "G" => 34,
        #[cfg(feature = "scientific-units")]
        "Mx" => 35,
        #[cfg(feature = "scientific-units")]
        "P" => 36,
        #[cfg(feature = "scientific-units")]
        "St" => 37,
        #[cfg(feature = "scientific-units")]
        "Gal" => 38,
        _ => return None,
    };
    Some(&PREFIXABLE_UNITS[idx])
}

#[inline]
fn split_full_prefix(symbol: &str) -> Option<(&'static ScalarPrefix, &str, bool)> {
    let first = *symbol.as_bytes().first()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    for pref in METRIC_PREFIXES {
        if pref.name.as_bytes()[0] == first
            && let Some(rest) = symbol.strip_prefix(pref.name)
            && !rest.is_empty()
        {
            return Some((pref, rest, false));
        }
    }
    for pref in BINARY_STORAGE_PREFIXES {
        if pref.name.as_bytes()[0] == first
            && let Some(rest) = symbol.strip_prefix(pref.name)
            && !rest.is_empty()
        {
            return Some((pref, rest, true));
        }
    }
    None
}

#[inline]
fn matches_unit_name(unit: &PrefixableUnit, rest: &str) -> bool {
    if unit.names.is_empty() {
        return false;
    }
    for name in unit.names.split('|') {
        if rest == name {
            return true;
        }
        if unit.add_plural
            && !name.ends_with('s')
            && rest.len() == name.len() + 1
            && rest.as_bytes()[name.len()] == b's'
            && rest.starts_with(name)
        {
            return true;
        }
    }
    false
}

/// Pure, lock-free, zero-allocation match of a standard SI/IEC prefixed unit symbol or name.
/// Excludes `"as"` (the conversion keyword; `attosecond(s)` remains valid).
#[inline]
pub(crate) fn match_prefixed_unit(
    symbol: &str,
) -> Option<(&'static ScalarPrefix, &'static PrefixableUnit)> {
    if symbol.len() < 2 || symbol == "as" {
        return None;
    }
    // 1. Short symbol prefix + unit alias (`km`, `μWh`, `daL`, `PiB`, `apc`, …)
    if let Some((pref, rest, is_binary)) = split_symbol_prefix(symbol)
        && let Some(unit) = find_prefixable_by_alias(rest)
    {
        if is_binary {
            if unit.is_storage {
                return Some((pref, unit));
            }
        } else if !unit.is_storage || pref.exp10 >= 3 {
            return Some((pref, unit));
        }
    }
    // 2. Full prefix name + full unit name (`quectokatal`, `attoseconds`, `pebibytes`, …)
    if symbol.len() >= 6
        && let Some((pref, rest, is_binary)) = split_full_prefix(symbol)
    {
        for unit in PREFIXABLE_UNITS {
            if is_binary && !unit.is_storage {
                continue;
            }
            if !is_binary && unit.is_storage && pref.exp10 < 3 {
                continue;
            }
            if matches_unit_name(unit, rest) {
                return Some((pref, unit));
            }
        }
    }
    None
}

/// Whether a prefixed unit symbol would be read back as a keyword: `am`/`pm` (any case) after a
/// number are times of day, and `as` converts.
fn clashes_with_keyword(symbol: &str) -> bool {
    symbol.eq_ignore_ascii_case("am") || symbol.eq_ignore_ascii_case("pm") || symbol == "as"
}

/// Resolves and caches an immutable standard SI/IEC prefixed unit (`fm`, `μWh`, `YiB`, …) in a
/// process-wide cache keyed by inline `Sym` (zero key heap allocation).
pub(crate) fn resolve_standard_prefixed_unit(symbol: &str) -> Option<Arc<Unit>> {
    static CACHE: OnceLock<RwLock<FxHashMap<Sym, Arc<Unit>>>> = OnceLock::new();

    let (pref, base) = match_prefixed_unit(symbol)?;
    let mut display = StackStr::new();
    let _ = std::fmt::Write::write_str(&mut display, pref.alias);
    let _ = std::fmt::Write::write_str(&mut display, base.alias);
    let key = Sym::from(display.as_str());

    let lock = CACHE.get_or_init(|| RwLock::new(FxHashMap::default()));
    if let Some(cached) = lock
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return Some(Arc::clone(cached));
    }

    // Symbols that read back as something else (`pm`/`am`/`Pm` are times of day, `as` is the
    // conversion keyword) are displayed by name (`picometer`) so results can be re-entered.
    let display = if clashes_with_keyword(key.as_str()) {
        let name = base.names.split('|').next().unwrap_or(base.alias);
        UnitExpr::single(format!("{}{name}", pref.name))
    } else {
        UnitExpr::single(key.clone())
    };
    let unit = Arc::new(Unit {
        scalar: pref.scale(base.scalar),
        offset: 0.0,
        dimensions: Dimensions::from_i8_9(base.dims),
        display,
    });

    let mut guard = lock.write().unwrap_or_else(PoisonError::into_inner);
    let entry = guard.entry(key).or_insert_with(|| Arc::clone(&unit));
    Some(Arc::clone(entry))
}

const CELSIUS_ALIASES: &[&str] = &["celsius", "degC", "°C"];
const FAHRENHEIT_ALIASES: &[&str] = &["fahrenheit", "degF", "°F"];
const RANKINE_ALIASES: &[&str] = &["rankine", "degR", "°R"];

// Builds the core standard unit table directly into a pre-sized `FxHashMap` with `'static`
// borrowed keys: all core base/non-prefixable units plus hot prefixed units (all remaining
// SI/IEC prefixed units are resolved lazily on miss in `UnitRegistry`, and niche unit families
// are built lazily via `register_niche_units`).
#[must_use]
pub(crate) fn register_core_units() -> UnitMap {
    let mut map: UnitMap = FxHashMap::with_capacity_and_hasher(704, FxBuildHasher::default());

    let celsius = Arc::new(Unit {
        scalar: 1.0,
        offset: 273.15,
        dimensions: Dimensions::TEMPERATURE,
        display: UnitExpr::single("°C"),
    });
    for &alias in CELSIUS_ALIASES {
        map.insert(Cow::Borrowed(alias), Arc::clone(&celsius));
    }

    let fahrenheit = Arc::new(Unit {
        scalar: 5.0 / 9.0,
        offset: 255.372_222_222_222_2,
        dimensions: Dimensions::TEMPERATURE,
        display: UnitExpr::single("°F"),
    });
    for &alias in FAHRENHEIT_ALIASES {
        map.insert(Cow::Borrowed(alias), Arc::clone(&fahrenheit));
    }

    // Rankine: absolute temperature in Fahrenheit-sized degrees. Also the unit of a
    // difference between °F readings (`30 °F - 20 °F` = `10 °R`), so that result reads back.
    let rankine = Arc::new(Unit {
        scalar: 5.0 / 9.0,
        offset: 0.0,
        dimensions: Dimensions::TEMPERATURE,
        display: UnitExpr::single("°R"),
    });
    for &alias in RANKINE_ALIASES {
        map.insert(Cow::Borrowed(alias), Arc::clone(&rankine));
    }

    let percent = Arc::new(Unit {
        scalar: 0.01,
        offset: 0.0,
        dimensions: Dimensions::DIMENSIONLESS,
        display: UnitExpr::single("%"),
    });
    map.insert(Cow::Borrowed("%"), Arc::clone(&percent));
    map.insert(Cow::Borrowed("percent"), Arc::clone(&percent));
    map.insert(Cow::Borrowed("pct"), percent);

    #[cfg(feature = "date")]
    for &(tz_name, _) in crate::TimeZone::SUPPORTED_TIMEZONES {
        let tz_unit = Arc::new(Unit {
            scalar: 1.0,
            offset: 0.0,
            dimensions: Dimensions::TIME,
            display: UnitExpr::single(tz_name),
        });
        map.insert(Cow::Borrowed(tz_name), tz_unit);
    }

    register_temporal_units(&mut map);
    register_storage_units(&mut map);
    register_imperial_units(&mut map);
    register_derived_units(&mut map);
    register_speed_units(&mut map);
    register_volume_and_area_units(&mut map);
    register_angle_units(&mut map);
    #[cfg(feature = "number-scales")]
    register_number_scale_units(&mut map);
    #[cfg(feature = "currencies")]
    register_currency_units(&mut map);

    register_unit_definitions(&mut map, SI_BASE_AND_HOT_UNITS);

    map
}

// Builds the niche unit families (astronomical, CGS/physics, computing-niche, engineering,
// nautical, trade/historical, typography, humorous) into a compact pre-sized `FxHashMap`,
// initialized lazily on first miss or iteration.
#[cfg(any(feature = "scientific-units", feature = "humorous-units"))]
#[must_use]
pub(crate) fn register_niche_units() -> UnitMap {
    let mut map: UnitMap = FxHashMap::with_capacity_and_hasher(192, FxBuildHasher::default());

    #[cfg(feature = "scientific-units")]
    {
        register_astronomical_units(&mut map);
        register_cgs_physics_units(&mut map);
        register_computing_niche_units(&mut map);
        register_engineering_units(&mut map);
        register_nautical_units(&mut map);
        register_trade_historical_units(&mut map);
        register_typography_units(&mut map);
    }
    #[cfg(feature = "humorous-units")]
    register_humorous_units(&mut map);

    map
}

/// Builds the full standard unit table (core + niche units).
#[must_use]
#[allow(dead_code)]
pub(crate) fn register_metric_units() -> UnitMap {
    #[cfg(any(feature = "scientific-units", feature = "humorous-units"))]
    let mut map = register_core_units();
    #[cfg(not(any(feature = "scientific-units", feature = "humorous-units")))]
    let map = register_core_units();
    #[cfg(any(feature = "scientific-units", feature = "humorous-units"))]
    map.extend(register_niche_units());
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_fixed_duration_temporal_units() {
        let units = register_metric_units();
        let expected = [
            ("min", "minute", 60.0),
            ("h", "hour", 3_600.0),
            ("d", "day", 86_400.0),
            ("wk", "week", 604_800.0),
        ];

        for (alias, name, scalar) in expected {
            let unit = units.get(alias).unwrap();

            assert_eq!(unit.scalar, scalar);
            assert_eq!(unit.dimensions, Dimensions::TIME);
            assert_eq!(unit.display.render(), alias);
            assert!(Arc::ptr_eq(unit, units.get(name).unwrap()));
        }
    }

    #[test]
    fn registers_seconds_and_prefixed_seconds() {
        let units = register_metric_units();

        assert_eq!(units.get("s").unwrap().scalar, 1.0);
        assert_eq!(units.get("ms").unwrap().scalar, 1e-3);
        assert_eq!(units.get("μs").unwrap().scalar, 1e-6);
    }

    #[test]
    fn includes_storage_units() {
        let units = register_metric_units();

        assert_eq!(units.get("B").unwrap().scalar, 8.0);
        assert_eq!(units.get("GB").unwrap().scalar, 8e9);
        assert_eq!(units.get("GiB").unwrap().scalar, 8_589_934_592.0);
    }

    #[test]
    fn registers_metric_full_name_and_plural_aliases() {
        let units = register_metric_units();

        assert_eq!(units.get("meter").unwrap().scalar, 1.0);
        assert_eq!(units.get("meters").unwrap().scalar, 1.0);
        assert_eq!(units.get("kilometer").unwrap().scalar, 1000.0);
        assert_eq!(units.get("kilometers").unwrap().scalar, 1000.0);
        assert_eq!(units.get("centimeter").unwrap().scalar, 0.01);
        assert_eq!(units.get("centimeters").unwrap().scalar, 0.01);
        assert_eq!(units.get("millimeter").unwrap().scalar, 0.001);
        assert_eq!(units.get("millimeters").unwrap().scalar, 0.001);
        assert_eq!(units.get("gram").unwrap().scalar, 1.0);
        assert_eq!(units.get("grams").unwrap().scalar, 1.0);
        assert_eq!(units.get("kilogram").unwrap().scalar, 1000.0);
        assert_eq!(units.get("kilograms").unwrap().scalar, 1000.0);
        assert_eq!(units.get("liter").unwrap().scalar, 0.001);
        assert_eq!(units.get("liters").unwrap().scalar, 0.001);
        assert_eq!(units.get("milliliter").unwrap().scalar, 1e-6);
        assert_eq!(units.get("milliliters").unwrap().scalar, 1e-6);
    }

    #[test]
    fn lazy_prefix_resolution_covers_rare_si_and_iec_units() {
        assert!(match_prefixed_unit("as").is_none());
        assert_eq!(
            resolve_standard_prefixed_unit("attosecond").unwrap().scalar,
            1e-18
        );
        #[cfg(feature = "scientific-units")]
        assert_eq!(resolve_standard_prefixed_unit("μWh").unwrap().scalar, 3.6);
        #[cfg(feature = "scientific-units")]
        assert_eq!(
            resolve_standard_prefixed_unit("apc").unwrap().scalar,
            PARSEC_SCALAR / 1e18
        );
        assert_eq!(
            resolve_standard_prefixed_unit("quectokatal")
                .unwrap()
                .display
                .render(),
            "qkat"
        );
        assert_eq!(
            resolve_standard_prefixed_unit("pebibytes")
                .unwrap()
                .display
                .render(),
            "PiB"
        );
        assert!(match_prefixed_unit("mB").is_none());
        assert!(match_prefixed_unit("Kibimeter").is_none());
    }

    #[test]
    fn registers_celsius() {
        let units = register_metric_units();
        let celsius = units.get("°C").unwrap();

        assert_eq!(celsius.scalar, 1.0);
        assert_eq!(celsius.offset, 273.15);
        assert_eq!(celsius.dimensions, Dimensions::TEMPERATURE);
        assert_eq!(celsius.display.render(), "°C");
        assert!(Arc::ptr_eq(celsius, units.get("celsius").unwrap()));
        assert!(Arc::ptr_eq(celsius, units.get("degC").unwrap()));
    }

    #[test]
    fn converts_celsius_to_kelvin_and_fahrenheit() {
        use crate::units::value::Value;

        let units = register_metric_units();
        let celsius = Value::new(100.0, Arc::clone(units.get("°C").unwrap()));
        let kelvin = celsius
            .convert_to(Arc::clone(units.get("K").unwrap()))
            .unwrap();
        let fahrenheit = celsius
            .convert_to(Arc::clone(units.get("°F").unwrap()))
            .unwrap();

        assert_eq!(celsius.canonical, 373.15);
        assert_eq!(kelvin.to_display(), "373.15 K");
        assert_eq!(fahrenheit.to_display(), "212 °F");
    }

    #[test]
    fn rejects_unsupported_celsius_arithmetic() {
        use crate::units::value::Value;

        let units = register_metric_units();
        let lhs = Value::new(10.0, Arc::clone(units.get("°C").unwrap()));
        let rhs = Value::new(5.0, Arc::clone(units.get("°C").unwrap()));

        // Adding two absolute temperatures is meaningless; their difference is a delta in K.
        assert!((&lhs + &rhs).is_err());
        assert_eq!((lhs - rhs).unwrap().to_display(), "5 K");
    }

    #[test]
    fn storage_units_work_with_value_arithmetic() {
        use crate::units::value::Value;

        let units = register_metric_units();
        let decimal = Value::new(1.0, Arc::clone(units.get("MB").unwrap()));
        let binary = Value::new(1.0, Arc::clone(units.get("MiB").unwrap()));
        let total = (decimal + binary).unwrap();

        assert_eq!(total.to_display(), "2.048576 MB");

        let data = Value::new(1.0, Arc::clone(units.get("MiB").unwrap()));
        let duration = Value::new(1.0, Arc::clone(units.get("s").unwrap()));
        let rate = (data / duration).unwrap();

        assert_eq!(rate.to_display(), "1 MiB/s");
        assert_eq!(
            rate.unit.dimensions,
            Dimensions::INFORMATION - Dimensions::TIME
        );
    }
}
