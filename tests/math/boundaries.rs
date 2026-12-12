//! Precision and robustness edge cases: integer differences, tiny angles, temperature
//! spreads, DST-gap dates and Student's t with very large degrees of freedom.

#![allow(dead_code, unused_imports)]

#[cfg(any(feature = "units", feature = "distributions"))]
use abacus::eval;

#[cfg(feature = "units")]
fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

#[cfg(feature = "distributions")]
fn num(expr: &str) -> f64 {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .into_scalar()
        .unwrap()
        .canonical
}

#[test]
#[cfg(feature = "units")]
fn exact_integer_differences_are_not_snapped_to_zero() {
    assert_eq!(show("9007199254740992 - 9007199254740991"), "1");
    assert_eq!(show("10000000000000000 - 9999999999999998"), "2");
    assert_eq!(show("1e16 + 2 - 1e16"), "2");
    // Cancellation noise on non-integers is cleaned up.
    assert_eq!(show("0.1 + 0.2 - 0.3"), "0");
    assert_eq!(show("1.1 - 1.0 - 0.1"), "0");
}

#[test]
#[cfg(feature = "units")]
fn tiny_angles_are_not_treated_as_zero() {
    assert_eq!(show("sin(1e-13)"), "1e-13");
    assert_eq!(show("tan(1e-13 rad)"), "1e-13");
    assert_eq!(show("sin(0)"), "0");
    assert_eq!(show("sin(180 deg)"), "0");
    assert_eq!(show("cos(90 deg)"), "0");
    assert!(eval("tan(90 deg)").is_err());
}

#[test]
#[cfg(feature = "units")]
fn distinct_whole_numbers_display_distinctly() {
    assert_ne!(show("1e20 + 16384"), show("1e20"));
    // Float noise on short decimals is hidden.
    assert_eq!(show("0.1 + 0.2"), "0.3");
}
