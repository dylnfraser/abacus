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
use abacus::{Abacus, AbacusError, eval};

#[cfg(feature = "distributions")]
#[test]
fn test_niche_error_handling_and_boundary_conditions() {
    // Empty input
    assert!(matches!(eval(""), Err(AbacusError::UnexpectedEnd)));

    // Unclosed parenthesis
    assert!(matches!(eval("(5 + 3"), Err(AbacusError::UnclosedParen)));

    // Invalid inverse norm probability (> 1)
    assert!(
        eval("invnorm(1.5)")
            .unwrap_err()
            .to_string()
            .starts_with("invnorm(p)")
    );

    // Division by zero gives infinity
    assert_eq!(
        Abacus::standard().eval_scalar("5 / 0").unwrap().canonical,
        f64::INFINITY
    );

    // Negative factorial error
    assert_eq!(
        eval("factorial(-3)").unwrap_err().to_string(),
        "factorial is only defined for whole numbers from 0 upward"
    );
}

#[cfg(all(
    feature = "units",
    feature = "stats",
    feature = "intervals",
    feature = "sig-figs"
))]
#[test]
fn test_code_review_findings_cr_001_through_cr_006() {
    let abacus = Abacus::standard();

    // Ranges with huge bounds are an error, not an overflow.
    assert!(abacus.eval("mean(0..1e308)").is_err());
    assert!(abacus.eval("sum(1..1e300)").is_err());

    // Division by an interval containing zero keeps the non-SI units' scaling.
    let int_div = abacus.eval("[10 km, 20 km] / [0 h, 2 h]").unwrap();
    assert_eq!(int_div.to_display(), "[5 km/h, inf km/h]");

    // abs and sign reject affine units.
    assert!(matches!(
        abacus.eval("abs(-20 °C)"),
        Err(AbacusError::AffineUnitOperation(_))
    ));
    assert!(matches!(
        abacus.eval("sign(-20 °C)"),
        Err(AbacusError::AffineUnitOperation(_))
    ));

    // sqrt of a compound product keeps both units.
    let sqrt_res = abacus.eval("sqrt(4 m * s)").unwrap();
    assert_eq!(sqrt_res.to_display(), "2 m^0.5*s^0.5");

    // Sig-fig rounding that shifts the decade (0.0999 -> 0.10, 9.99 -> 10)
    let calc = Abacus::standard().with_significant_figures(2);
    let sf2_a = calc.eval("0.0999").unwrap();
    assert_eq!(calc.format_result(&sf2_a), "0.10");
    let sf2_b = calc.eval("9.99").unwrap();
    assert_eq!(calc.format_result(&sf2_b), "10");

    // clamp with NaN bounds is an error, not a panic.
    assert!(abacus.eval("clamp(5, 0/0, 10)").is_err());
    assert!(abacus.eval("clamp(5, 0, 0/0)").is_err());
}

#[cfg(feature = "units")]
#[test]
fn test_code_review_findings_cr_007_through_cr_009() {
    let abacus = Abacus::standard();

    // Rounding to 308 or more decimals leaves the value unchanged instead of giving NaN.
    let val = abacus::Value::dimensionless(123.456);
    let rounded = val.round_to_decimals(400);
    assert_eq!(rounded.canonical, 123.456);
    assert!(!rounded.canonical.is_nan());

    let calc_dec = Abacus::standard().with_decimal_places(400);
    let res = calc_dec.eval("123.456").unwrap();
    if let abacus::EvalResult::Scalar(v) = res {
        assert_eq!(v.canonical, 123.456);
        assert!(!v.canonical.is_nan());
    }

    // The unit registry enforces the engine's max_exponent.
    let low_exp_calc = Abacus::standard().with_max_exponent(5.0);
    assert_eq!(low_exp_calc.units().max_exponent(), 5.0);
    assert!(low_exp_calc.eval("5 m^5").is_ok());
    assert!(matches!(
        low_exp_calc.eval("5 m^6"),
        Err(AbacusError::ExponentLimitExceeded)
    ));
    assert!(matches!(
        low_exp_calc.eval("5 m^-6"),
        Err(AbacusError::ExponentLimitExceeded)
    ));

    // Date arithmetic at extreme bounds must not overflow or panic.
    let d = abacus::Date::new(2025, 1, 1);
    let _ = d.add_days(i64::MAX);
    let _ = d.add_days(i64::MIN);
    let _ = d.add_seconds(i64::MAX);
    let _ = d.add_minutes(i64::MAX);
    let _ = d.add_hours(i64::MAX);
    let _ = d.add_milliseconds(i64::MAX);
    let _ = d.add_years(i32::MAX);
    let _ = d.sub_days(i64::MAX);
    let _ = abacus.eval("2025-01-01 + 100000000000000 days");
}
