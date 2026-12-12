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
#[cfg(all(feature = "units", feature = "stats"))]
fn temperature_spreads_use_the_same_unit_as_subtraction() {
    assert_eq!(show("30 °F - 20 °F"), "10 °R");
    assert_eq!(show("range(20 °F, 30 °F)"), "10 °R");
    assert!(show("std(20 °F, 30 °F)").ends_with(" °R"));
    assert_eq!(show("range(20 °C, 30 °C)"), "10 K");
}

#[test]
#[cfg(feature = "units")]
fn temperature_divided_by_zero_is_an_error() {
    assert!(eval("20 °C / 0").is_err());
    assert_eq!(show("20 °C / 2"), "10 °C");
}

#[test]
#[cfg(all(feature = "units", feature = "stats"))]
fn fahrenheit_spreads_keep_full_precision() {
    // Values match Python's `statistics.stdev`. Going through kelvin would lose about 3 digits.
    assert_eq!(show("std(20 °F, 30 °F)"), "7.0710678118654755 °R");
    assert_eq!(show("var(20 °F, 30 °F)"), "50 °R^2");
    assert_eq!(
        show("std(98.6 °F, 99.1 °F, 97.9 °F)"),
        "0.6027713773341649 °R"
    );
    assert_eq!(show("std(10 °C, 20 °C, 25 °C)"), "7.637626158259733 K");
}
