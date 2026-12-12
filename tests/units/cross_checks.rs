//! Regression tests covering mathematical accuracy, interval soundness, parser/lexer edge cases,
//! date/timezone parsing, `UnitStyle`, and CLI validation fixes from the codebase audit.

#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "scientific-units",
    feature = "humorous-units",
    feature = "stats",
    feature = "regression",
    feature = "hypothesis-tests",
    feature = "distributions",
    feature = "date",
    feature = "events",
    feature = "financial",
    feature = "number-scales",
    feature = "currencies",
    feature = "sig-figs",
    feature = "intervals",
    feature = "hash-results",
    feature = "compiled-vm",
    feature = "advanced-math"
))]

use abacus::{Abacus, AbacusError, Date, EvalResult, Time, UnitStyle};

fn scalar(calc: &Abacus, expr: &str) -> f64 {
    match calc.eval(expr).unwrap_or_else(|e| panic!("{expr}: {e:?}")) {
        EvalResult::Scalar(v) => v.canonical,
        other => panic!("{expr}: expected scalar, got {other:?}"),
    }
}

fn display(calc: &Abacus, expr: &str) -> String {
    calc.eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

#[test]
fn units_scalars_overflow_and_plurals() {
    let calc = Abacus::standard();
    assert!(
        (scalar(&calc, "1 lbf / (1 ft/s^2) in slug") / calc.units().unit("slug").unwrap().scalar
            - 1.0)
            .abs()
            < 1e-14
    );
    assert!(
        (scalar(&calc, "1 lbf / (1 in^2) in psi") / calc.units().unit("psi").unwrap().scalar - 1.0)
            .abs()
            < 1e-14
    );
    assert_eq!(calc.units().unit("μWh").unwrap().scalar, 3.6);
    // Unit scalar `1000^200 = 1e600` overflows f64; must error instead of silently returning `0 km^200`.
    assert!(matches!(
        calc.eval("(0.001 km)^200"),
        Err(AbacusError::ExponentLimitExceeded)
    ));
    assert!(calc.eval("1 Da^-64").is_err());
    assert!(calc.eval("10 degC more than 20 degC").is_err());
    assert!(calc.eval("10 degC less than 20 degC").is_err());
    assert!(calc.eval("5 m as % of 10 s").is_err());
    for expr in [
        "8 bits in bytes",
        "2 kilobytes in bytes",
        "2 hectares in m^2",
        "2 parsecs in m",
        "2 lightyears in m",
        "2 nautical_miles in m",
        "2 janskys",
    ] {
        assert!(calc.eval(expr).is_ok(), "{expr} failed");
    }
}
