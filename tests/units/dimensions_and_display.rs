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

// Dimensions: no overflow, exact rational exponents

#[cfg(feature = "units")]
#[test]
fn large_exponents_do_not_overflow_or_wrap() {
    assert_eq!(show("1 m^250 * 1 m^250"), "1 m^500");
    assert_eq!(show("(1 m^2)^150"), "1 m^300");
    // L^27 + L^1 must not be accepted as compatible.
    assert_eq!(
        eval("1 m^300 / 1 m^273 + 1 m^274 / 1 m^273"),
        Err(AbacusError::IncompatibleDimensions)
    );
}

#[test]
fn dimension_overflow_is_an_error() {
    let big = Dimensions::LENGTH * 70_000.0;
    assert!(big.checked_add(big).is_none());
    assert!(Dimensions::LENGTH.checked_mul_f64(f64::NAN).is_none());
}

#[cfg(feature = "units")]
#[test]
fn fractional_exponents_round_trip() {
    assert_eq!(show("((2 m)^(1/7))^7 to m"), "2 m");
    assert_eq!(show("(8 m^3)^(1/3)"), "2 m");
}

#[cfg(feature = "units")]
#[test]
fn denominator_only_units_are_displayed() {
    assert_eq!(show("1/(2 m)"), "0.5 m^-1");
    assert_eq!(show("3 / (1 m^2)"), "3 m^-2");
    assert_eq!(show("5 m^-1"), "5 m^-1");
    assert_eq!(show("1/(1 kg)"), "1 kg^-1");
    let frac = Abacus::standard().with_unit_style(abacus::UnitStyle::Fractional);
    assert_eq!(frac.eval_to_string("1/(2 m)").unwrap(), "0.5 1/m");
    assert_eq!(frac.eval_to_string("3 / (1 m^2)").unwrap(), "3 1/m^2");
}

#[cfg(feature = "units")]
#[test]
fn powers_produce_simplified_units() {
    assert_eq!(show("(4 m^2)^0.5"), "2 m");
    assert_eq!(show("sqrt(4 m^2)"), "2 m");
    assert_eq!(show("1 m^9 * 1 m"), "1 m^10");
    assert_eq!(show("1 m^9 / 1 m"), "1 m^8");
    assert_eq!(show("1 m^0.5 * 1 m^0.5"), "1 m");
    assert_eq!(show("1 m^09"), "1 m^9");
    assert_eq!(show("1 m^9.0"), "1 m^9");
    assert!(show("sqrt(2 m)").ends_with(" m^0.5"));
}

#[cfg(feature = "units")]
#[test]
fn consolidation_has_no_float_noise() {
    assert_eq!(show("1 m * 1 ft"), "0.3048 m^2");
}

// Derived-unit reduction

#[cfg(feature = "units")]
#[test]
fn ambiguous_dimensions_are_not_relabelled() {
    assert_eq!(show("(10 m/s)^2"), "100 m^2/s^2");
    assert_eq!(show("10 rad/s"), "10 rad/s");
    assert_eq!(show("5 cd"), "5 cd");
}

#[cfg(feature = "units")]
#[test]
fn explicit_single_units_are_kept() {
    assert_eq!(show("1 atm"), "1 atm");
    assert_eq!(show("3 GHz"), "3 GHz");
    assert_eq!(show("1 mA"), "1 mA");
}

#[cfg(feature = "units")]
#[test]
fn composite_units_still_reduce() {
    assert_eq!(show("10 N * 5 m"), "50 J");
    assert_eq!(show("12 V * 2 A"), "24 W");
    assert_eq!(show("1 N/m^2"), "1 Pa");
}

// Affine temperatures

#[cfg(feature = "units")]
#[test]
fn negative_temperatures_can_be_entered() {
    assert_eq!(show("-10 °C"), "-10 °C");
    assert_eq!(show("-40 °F in °C"), "-40 °C");
    assert_eq!(show("(-40) °C"), "-40 °C");
}

#[cfg(feature = "units")]
#[test]
fn temperature_differences_and_shifts() {
    assert_eq!(show("10 °C - 5 °C"), "5 K");
    assert_eq!(show("0 °C + 1 K"), "1 °C");
    assert_eq!(show("20 °C * 2"), "40 °C");
    assert_eq!(
        eval("10 °C + 5 °C"),
        Err(AbacusError::AffineUnitOperation("add"))
    );
}

#[cfg(feature = "units")]
#[test]
fn affine_exponent_units() {
    assert_eq!(show("10 °C^1 in K"), "283.15 K");
    assert!(matches!(
        eval("1 °C^2"),
        Err(AbacusError::AffineUnitOperation(_))
    ));
}

// Exponent unit parsing & cache

#[test]
fn nan_exponents_are_rejected() {
    assert!(eval("1 m^NaN").is_err());
    assert!(eval("1 m^inf").is_err());
}

#[cfg(feature = "units")]
#[test]
fn exponent_cache_is_bounded_and_normalized() {
    let calc = Abacus::standard();
    for e in ["1", "1.0", "01"] {
        calc.units().unit(&format!("m^{e}")).unwrap();
    }
    assert_eq!(calc.units().cached_exponent_units(), 1);
    for k in 0..10_000 {
        let _ = calc.units().unit(&format!("m^1.{k:07}"));
    }
    assert!(calc.units().cached_exponent_units() <= 4_096);
    assert!(
        calc.units()
            .unit(&format!("m^{}", "1".repeat(1_000)))
            .is_err()
    );
}

// Intervals

#[test]
fn per_division_checks_the_singularity() {
    assert_eq!(show("[1,2] per [-1,1]"), "[-inf, inf]");
    assert_eq!(show("1 per [-1,1]"), "[-inf, inf]");
}

// Equality

#[cfg(feature = "units")]
#[test]
fn value_equality_is_reflexive_and_relative() {
    let inf = eval("1/0").unwrap();
    assert_eq!(inf, inf.clone());
    assert_ne!(eval("1.6e-19 C").unwrap(), eval("3.2e-19 C").unwrap());
    assert_eq!(eval("1 km").unwrap(), eval("1000 m").unwrap());
}

#[test]
fn human_duration_handles_non_finite() {
    assert_eq!(abacus::format_human_duration(f64::NAN), "NaN seconds");
}
