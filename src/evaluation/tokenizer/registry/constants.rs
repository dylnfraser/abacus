use crate::units::{eval_result::EvalResult, value::Value};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

/// Golden ratio φ = (1 + √5) / 2.
// `std::f64::consts::GOLDEN_RATIO` is newer than the minimum supported Rust (1.88).
pub const PHI: f64 = 1.618_033_988_749_895;

/// Built-in mathematical constants as `(name, value)` pairs.
pub const STANDARD_CONSTANTS: &[(&str, f64)] = &[
    ("pi", std::f64::consts::PI),
    ("PI", std::f64::consts::PI),
    ("e", std::f64::consts::E),
    ("E", std::f64::consts::E),
    ("tau", std::f64::consts::TAU),
    ("TAU", std::f64::consts::TAU),
    ("phi", PHI),
    ("PHI", PHI),
];

/// Returns `true` if `sym` names a standard constant.
#[inline]
#[must_use]
pub fn is_standard_constant(sym: &str) -> bool {
    matches!(sym, "pi" | "PI" | "e" | "E" | "tau" | "TAU" | "phi" | "PHI")
}

/// Value of the standard constant `name`.
#[inline]
#[must_use]
pub fn get_standard_constant_value(name: &str) -> Option<f64> {
    match name {
        "pi" | "PI" => Some(std::f64::consts::PI),
        "e" | "E" => Some(std::f64::consts::E),
        "tau" | "TAU" => Some(std::f64::consts::TAU),
        "phi" | "PHI" => Some(PHI),
        _ => None,
    }
}

/// The standard constant `name` as a dimensionless scalar.
#[inline]
#[must_use]
pub fn get_standard_constant(name: &str) -> Option<EvalResult> {
    get_standard_constant_value(name).map(|v| EvalResult::Scalar(Value::dimensionless(v)))
}

/// All standard constants as a variable map.
#[must_use]
pub fn standard_variables_map() -> HashMap<String, EvalResult> {
    let mut map = HashMap::with_capacity(STANDARD_CONSTANTS.len());
    for &(name, val) in STANDARD_CONSTANTS {
        map.insert(
            name.to_string(),
            EvalResult::Scalar(Value::dimensionless(val)),
        );
    }
    map
}

/// Shared copy-on-write variable map pre-populated with standard constants, so warm
/// `Abacus::standard()` construction performs zero allocations.
#[must_use]
pub(crate) fn shared_standard_variables() -> Arc<HashMap<String, EvalResult>> {
    static SHARED: OnceLock<Arc<HashMap<String, EvalResult>>> = OnceLock::new();
    Arc::clone(SHARED.get_or_init(|| Arc::new(standard_variables_map())))
}
