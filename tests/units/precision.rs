//! Numerical accuracy: display of long numbers, financial functions at tiny rates, `%`,
//! nCr, real roots of negatives and overflow. Reference values come from mpmath at 40+ digits.

#![allow(dead_code, unused_imports)]

#[cfg(feature = "units")]
use abacus::eval;

#[cfg(feature = "units")]
fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

#[cfg(any(feature = "financial", feature = "advanced-math"))]
fn num(expr: &str) -> f64 {
    abacus::eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .into_scalar()
        .unwrap()
        .canonical
}

#[cfg(feature = "financial")]
fn assert_rel(expr: &str, expected: f64, tol: f64) {
    let got = num(expr);
    let rel = ((got - expected) / expected).abs();
    assert!(
        rel <= tol,
        "{expr}: got {got}, expected {expected} (rel {rel:e})"
    );
}

#[test]
#[cfg(all(feature = "units", feature = "stats"))]
fn same_unit_temperature_differences_are_exact() {
    assert_eq!(show("30 °F - 20 °F"), "10 °R");
    assert_eq!(show("98.6 °F - 32 °F"), "66.6 °R");
    assert_eq!(show("range(20 °F, 30 °F)"), "10 °R");
    assert_eq!(show("iqr(20 °F, 30 °F, 40 °F, 50 °F)"), "15 °R");
}
