//! Unit data and currencies: pound vs GBP, US and imperial volumes, less common units, and
//! exchange-rate parsing and caching.

#![allow(dead_code, unused_imports)]
// Helpers and imports are only used by tests gated on default features.
#![cfg_attr(
    not(all(
        feature = "units",
        feature = "stats",
        feature = "distributions",
        feature = "date",
        feature = "financial",
        feature = "number-scales",
        feature = "currencies"
    )),
    allow(unused)
)]

use abacus::{Abacus, AbacusError, UnitRegistry, eval};

/// Evaluates `expr` to a scalar and returns `(amount in its display unit, display unit)`.
fn amount(expr: &str) -> (f64, String) {
    let v = eval(expr)
        .unwrap_or_else(|e| panic!("`{expr}` failed: {e:?}"))
        .into_scalar()
        .unwrap();
    (v.amount(), v.unit.display.render())
}

#[track_caller]
fn assert_amount(expr: &str, expected: f64, unit: &str) {
    let (got, got_unit) = amount(expr);
    assert_eq!(got_unit, unit, "unit of `{expr}`");
    let tol = 1e-12 * expected.abs().max(1e-300);
    assert!(
        (got - expected).abs() <= tol,
        "`{expr}`: got {got}, expected {expected}"
    );
}

#[cfg(feature = "units")]
#[test]
fn as_is_always_the_conversion_keyword() {
    // `as` is not registered as the attosecond.
    assert!(!UnitRegistry::standard().contains("as"));
    assert_amount("5 km as m", 5_000.0, "m");
    let attos = eval("1 attosecond").unwrap().into_scalar().unwrap();
    assert_eq!(attos.canonical, 1e-18);
}
