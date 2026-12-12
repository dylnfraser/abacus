//! Accuracy and argument handling of the math, statistics and distribution functions.
//!
//! Reference values come from mpmath (40-digit precision) unless stated otherwise. Values
//! are checked through `canonical` rather than the display string so they are independent
//! of output formatting.

#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "stats",
    feature = "distributions",
    feature = "hash-results",
    feature = "intervals",
    feature = "advanced-math"
))]

use abacus::{Abacus, AbacusError, EvalResult};
use std::time::{Duration, Instant};

fn eval(expr: &str) -> Result<EvalResult, AbacusError> {
    Abacus::standard().eval(expr)
}

fn scalar(expr: &str) -> f64 {
    Abacus::standard()
        .eval_scalar(expr)
        .unwrap_or_else(|e| panic!("{expr} failed: {e:?}"))
        .canonical
}

fn hash_value(expr: &str, key: &str) -> f64 {
    Abacus::standard()
        .eval_hash(expr)
        .unwrap_or_else(|e| panic!("{expr} failed: {e:?}"))
        .get(key)
        .unwrap_or_else(|| panic!("{expr} has no key {key}"))
        .canonical
}

fn interval(expr: &str) -> (f64, f64) {
    match eval(expr).unwrap_or_else(|e| panic!("{expr} failed: {e:?}")) {
        EvalResult::Interval(i) => (i.lo().canonical, i.hi().canonical),
        other => panic!("{expr}: expected interval, got {other}"),
    }
}

/// Asserts `|got - want| <= tol * |want|`.
fn assert_rel(expr: &str, want: f64, tol: f64) {
    let got = scalar(expr);
    let rel = ((got - want) / want).abs();
    assert!(
        rel <= tol,
        "{expr}: got {got:e}, want {want:e}, rel err {rel:e}"
    );
}

fn assert_err(expr: &str) {
    assert!(
        eval(expr).is_err(),
        "{expr} should be an error, got {:?}",
        eval(expr)
    );
}

fn display(expr: &str) -> String {
    eval(expr).unwrap().to_display()
}

// Unit-aware floored modulo

#[cfg(feature = "units")]
#[test]
fn modulo_uses_canonical_units_and_floored_sign() {
    assert_rel("mod(1 m, 30 cm)", 0.1, 1e-12);
    assert_eq!(display("mod(7 m, 3)"), "1 m");
    assert_eq!(scalar("mod(-7, 3)"), 2.0);
    assert_eq!(scalar("mod(7, -3)"), -2.0);
    assert_eq!(scalar("-7 % 3"), 2.0);
    assert_err("mod(5 m, 0)");
}

// lcm/gcd overflow and integer validation

#[test]
fn lcm_overflow_is_an_error_not_a_panic() {
    assert_err("lcm(4294967296, 4294967297)");
    assert_err("lcm(1e19, 3)");
    assert_eq!(scalar("lcm(4, 6)"), 12.0);
    assert_eq!(scalar("gcd(-12, 18)"), 6.0);
}

// irr

#[cfg(feature = "financial")]
#[test]
fn irr_uses_relative_tolerance_and_reports_failure() {
    assert_rel("irr(-1e-11, 2e-11)", 1.0, 1e-12);
    assert_rel("irr(-100, 110)", 0.1, 1e-12);
    assert_rel("irr(-1000, 300, 400, 500)", 0.088_963_394_693_344_76, 1e-10);
    // Multiple roots (0.1 and 0.2): the one nearest the 10% starting guess is returned.
    assert_rel("irr(-100, 230, -132)", 0.1, 1e-12);
    // No sign change → no IRR.
    assert_err("irr(100, 110)");
    assert_err("irr(-100, -110)");
}

// Non-integer inputs and consistent limits

#[cfg(feature = "distributions")]
#[test]
fn integer_arguments_are_validated_not_rounded() {
    for expr in [
        "factorial(2.5)",
        "nCr(5, 2.5)",
        "nPr(5, 2.5)",
        "binompdf(10, .5, 2.5)",
        "binomcdf(10.5, .5, 2)",
        "gcd(2.5, 5)",
        "lcm(2.5, 5)",
        "geomcdf(.5, 2.5)",
        "geompdf(.5, 2.5)",
        "poissonpdf(2, 1.5)",
        "hypgeompdf(10, 5, 3.5, 1)",
        "factorial(-3)",
    ] {
        // Factorial and the distributions say what they need (`whole numbers`); the rest are
        // the generic invalid-argument error.
        let err = eval(expr).unwrap_err();
        assert!(
            err == AbacusError::IncompatibleFunctionArguments
                || err.to_string().contains("whole number"),
            "{expr} should be rejected, got {err:?}"
        );
    }
}

#[test]
fn combinatorics_limits_are_consistent() {
    assert_eq!(scalar("nCr(1001, 1)"), 1001.0);
    assert_eq!(scalar("nPr(171, 1)"), 171.0);
    assert_rel("nCr(1000, 500)", 2.702_882_409_454_366e299, 1e-12);
    assert_eq!(scalar("nCr(60, 30)"), 1.182_645_815_648_614_2e17);
    assert_eq!(scalar("factorial(20)"), 2.432_902_008_176_64e18);
    assert!(matches!(
        eval("factorial(171)"),
        Err(AbacusError::EvaluationError(_))
    ));
    assert!(matches!(
        eval("nCr(5000, 2500)"),
        Err(AbacusError::EvaluationError(_))
    ));
}

// Trig domains and exact values

#[cfg(feature = "units")]
#[test]
fn trig_domain_errors_and_exact_quadrants() {
    assert_err("asin(2)");
    assert_err("acos(-1.5)");
    assert_err("acosh(0.5)");
    assert_err("atanh(1)");
    assert_err("tan(90 deg)");
    assert_err("tan(270 deg)");
    assert_eq!(scalar("sin(180 deg)"), 0.0);
    assert_eq!(scalar("cos(90 deg)"), 0.0);
    assert_eq!(scalar("sin(-90 deg)"), -1.0);
    assert_eq!(scalar("sin(pi)"), 0.0);
    assert_eq!(scalar("tan(180 deg)"), 0.0);
    assert_rel("sin(30 deg)", 0.5, 1e-15);
}

#[test]
fn inverse_hyperbolics_are_plain_numbers() {
    let v = Abacus::standard().eval_scalar("atanh(0.5)").unwrap();
    assert!(v.unit.display.render().is_empty());
    assert_rel("atanh(0.5)", 0.549_306_144_334_054_8, 1e-15);
    assert_rel("asinh(1)", 0.881_373_587_019_543, 1e-15);
}
