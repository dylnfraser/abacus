//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

#![allow(dead_code, unused_imports)]

use abacus::Abacus;

#[cfg(feature = "currencies")]
#[test]
fn halves_round_away_from_zero_on_the_written_digits() {
    let calc = Abacus::standard();
    for (expr, shown) in [
        ("$0.285", "$0.29"),
        ("$2.675", "$2.68"),
        ("$1.005", "$1.01"),
        ("$0.125", "$0.13"),
        ("-$0.125", "-$0.13"),
        ("$0.0049", "$0"),
    ] {
        assert_eq!(calc.eval(expr).unwrap().to_string(), shown, "{expr}");
    }
    let dp = Abacus::standard().with_decimal_places(2);
    for (expr, shown) in [
        ("0.285", "0.29"),
        ("2.675", "2.68"),
        ("-0.125", "-0.13"),
        ("9.995", "10.00"),
    ] {
        assert_eq!(dp.eval_to_string(expr).unwrap(), shown, "{expr}");
    }
}

#[cfg(feature = "sig-figs")]
#[test]
fn following_significant_figures_keeps_trailing_zeros() {
    let follow = Abacus::standard().with_follow_significant_figures(true);
    assert_eq!(follow.eval_to_string("1.50 + 1.50").unwrap(), "3.00");
    assert_eq!(follow.eval_to_string("2.0 * 3.0").unwrap(), "6.0");
    assert_eq!(follow.eval_to_string("12.3 * 4.567").unwrap(), "56.2");
    let mut out = String::new();
    follow.eval_into("1.50 m + 1.50 m", &mut out).unwrap();
    assert_eq!(out, "3.00 m");
    // Matches the fixed setting.
    let fixed = Abacus::standard().with_significant_figures(3);
    assert_eq!(fixed.eval_to_string("1.50 + 1.50").unwrap(), "3.00");
}

#[test]
fn math_errors_name_the_domain_or_overflow() {
    let calc = Abacus::standard();
    let message = |expr: &str| calc.eval(expr).unwrap_err().to_string();
    assert_eq!(message("ln(0)"), "ln is only defined for positive numbers");
    assert_eq!(
        message("log(0)"),
        "log is only defined for positive numbers"
    );
    assert_eq!(
        message("log(8, 1)"),
        "log base must be a positive number other than 1"
    );
    assert_eq!(
        message("asin(2)"),
        "asin is only defined for values from -1 to 1"
    );
    assert_eq!(
        message("acos(-3)"),
        "acos is only defined for values from -1 to 1"
    );
    assert!(message("171!").contains("overflows"));
    assert!(message("2.5!").contains("whole numbers"));
    #[cfg(feature = "advanced-math")]
    {
        assert!(message("factorial(171)").contains("overflows"));
        assert!(message("lcm(2^40, 2^40+1)").contains("overflows"));
    }
}

#[test]
fn engineering_notation_handles_extreme_magnitudes() {
    let calc = Abacus::standard().with_notation(abacus::Notation::Engineering);
    for (expr, shown) in [
        ("1e-310", "100e-312"),
        ("5e-324", "5e-324"),
        ("1.5e-307", "150e-309"),
        ("1e308", "100e306"),
        ("0.000123", "123e-6"),
        ("-1234567.89", "-1.23456789e6"),
        ("0.5", "500e-3"),
        ("12", "12"),
    ] {
        assert_eq!(calc.eval_to_string(expr).unwrap(), shown, "{expr}");
    }
}

#[test]
fn integers_above_2_pow_53_print_exactly() {
    let calc = Abacus::standard();
    #[cfg(feature = "advanced-math")]
    assert_eq!(
        calc.eval("nCr(60, 30)").unwrap().to_string(),
        "118264581564861424"
    );
    assert_eq!(
        calc.eval("2^60").unwrap().to_string(),
        "1152921504606846976"
    );
    assert_eq!(
        calc.eval("-2^60").unwrap().to_string(),
        "-1152921504606846976"
    );
    assert_eq!(
        calc.eval("1e20").unwrap().to_string(),
        "100000000000000000000"
    );
    assert_eq!(calc.eval("1e22").unwrap().to_string(), "1e22");
}
