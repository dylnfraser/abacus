//! Units, values and intervals: dimension arithmetic, display, derived-unit reduction,
//! temperatures, percentages, equality and output settings.

#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "scientific-units",
    feature = "intervals",
    feature = "sig-figs"
))]

use abacus::{Abacus, AbacusError, Dimensions, EvalResult, Notation, eval};

fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr} failed: {e:?}"))
        .to_display()
}

// Display

#[cfg(feature = "units")]
#[test]
fn tiny_magnitudes_are_not_displayed_as_zero() {
    assert_eq!(show("1.6e-19 C"), "1.6e-19 C");
    assert_eq!(show("1e-13 m"), "1e-13 m");
    assert_eq!(show("1 fm to m"), "1e-15 m");
}

#[cfg(all(feature = "units", feature = "currencies"))]
#[test]
fn huge_magnitudes_use_scientific_notation() {
    assert_eq!(show("1e300 m"), "1e300 m");
    assert_eq!(show("1e307 USD"), "$1e307");
}

#[test]
fn cancellation_noise_is_snapped_to_zero() {
    assert_eq!(show("0.1 + 0.2 - 0.3"), "0");
}

#[test]
fn powers_of_intervals_are_sound() {
    assert_eq!(show("[-2,3]^2"), "[0, 9]");
    assert_eq!(show("[-1,1]^-2"), "[1, inf]");
    assert_eq!(show("[-1,1]^-1"), "[-inf, inf]");
}

#[test]
fn zero_dividend_over_zero_spanning_interval() {
    assert_eq!(show("0/[0,1]"), "[0, 0]");
}

#[cfg(feature = "units")]
#[test]
fn inexact_bounds_are_rounded_outward() {
    let r = eval("[0.1,0.1]+[0.2,0.2]").unwrap();
    let EvalResult::Interval(i) = r else {
        panic!("expected interval")
    };
    assert!(i.lo().canonical < i.hi().canonical);
    assert!(i.lo().canonical <= 0.3 && i.hi().canonical >= 0.30000000000000004);
    // Exact operations are not widened.
    assert_eq!(show("1..10 + 5"), "6..15");
    assert_eq!(show("[10 N, 20 N] * [2 m, 5 m]"), "[20 J, 100 J]");
}

#[cfg(feature = "units")]
#[test]
fn percent_intervals_with_negative_endpoints() {
    let EvalResult::Interval(i) = eval("[-1,2] + [5%,10%]").unwrap() else {
        panic!("expected interval")
    };
    assert!(i.lo().canonical <= -1.1);
    assert!(i.hi().canonical >= 2.2);
}

#[cfg(feature = "units")]
#[test]
fn decimal_rounding_does_not_overflow() {
    let calc = Abacus::standard().with_decimal_places(10);
    assert_eq!(calc.eval("1e300 m").unwrap().to_display(), "1e300 m");
}

#[cfg(feature = "stats")]
#[test]
fn notation_applies_to_intervals_and_hashes() {
    let calc = Abacus::standard().with_notation(Notation::Scientific);
    let r = calc.eval("[1000, 2000]").unwrap();
    assert_eq!(calc.format_result(&r), "[1e3, 2e3]");
    let h = calc.eval("linreg(1,2,3,2,4,6)").unwrap();
    assert!(calc.format_result(&h).contains("slope: 2e0"));
}

#[cfg(feature = "units")]
#[test]
fn float_noise_is_hidden_but_real_digits_are_kept() {
    let show = |e: &str| eval(e).unwrap().to_display();
    assert_eq!(show("5 lb to kg"), "2.26796185 kg");
    assert_eq!(show("0.1 + 0.2"), "0.3");
    assert_eq!(show("-0.1 - 0.2"), "-0.3");
    assert_eq!(show("1.1 * 3"), "3.3");
    // Genuine 16-17 digit values are untouched.
    assert_eq!(show("100 km/h in m/s"), "27.77777777777778 m/s");
    assert_eq!(show("pi * 25"), "78.53981633974483");
    assert_eq!(show("1 / 3"), "0.3333333333333333");
    // Interval bounds stay exact so outward rounding remains visible.
    assert_eq!(
        show("[0.1, 0.1] + [0.2, 0.2]"),
        "[0.3, 0.30000000000000004]"
    );
}
