//! Integers beyond 2^53, which `f64` cannot hold exactly, are computed exactly in 128 bits;
//! results that are only approximate are shown in scientific notation rather than with
//! invented digits.
#![cfg(all(
    feature = "units",
    feature = "stats",
    feature = "number-scales",
    feature = "currencies"
))]

use abacus::{Abacus, Value};

fn show(expr: &str) -> String {
    Abacus::standard()
        .eval_to_string(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e}"))
}

#[test]
fn large_integers_are_exact() {
    for (expr, want) in [
        ("9007199254740993 - 9007199254740992", "1"),
        ("9007199254740993", "9007199254740993"),
        ("-9007199254740993", "-9007199254740993"),
        ("2^53 + 1", "9007199254740993"),
        ("2^64", "18446744073709551616"),
        ("2^64 + 1", "18446744073709551617"),
        ("2^64 / 2", "9223372036854775808"),
        ("123456789012345678 * 10", "1234567890123456780"),
        ("123456789012345678 % 7", "1"),
        ("mod(-123456789012345678, 7)", "6"),
        ("1e20 + 1", "100000000000000000001"),
        ("1.5e20", "150000000000000000000"),
        ("9 quintillion + 1", "9000000000000000001"),
        ("9007199254740993 million", "9007199254740993000000"),
        ("25!", "15511210043330985984000000"),
        ("factorial(30)", "265252859812191058636308480000000"),
        ("nCr(60, 30)", "118264581564861424"),
        ("nPr(30, 20)", "73096577329197271449600000"),
        ("abs(-2^70)", "1180591620717411303424"),
        ("gcd(2^80, 6^40)", "1099511627776"),
        ("lcm(2^60, 3^30)", "237376313799769806328950291431424"),
        ("sum(2^60, 1)", "1152921504606846977"),
        ("max(2^60, 2^60 + 1)", "1152921504606846977"),
        ("floor(2^60 + 1)", "1152921504606846977"),
        ("--(2^60)", "1152921504606846975"),
    ] {
        assert_eq!(show(expr), want, "{expr}");
    }
}

#[test]
fn inexact_large_results_are_shown_as_approximations() {
    for (expr, want) in [
        // Not integers, or beyond 128 bits: back to `f64`.
        ("2^64 / 3", "6.148914691236517e18"),
        ("2^200", "1.6069380442589903e60"),
        ("2^64 * 1.0000001", "1.844674591838396e19"),
        // A quantity with units is not exact; 2^53 + 1 m rounds to 2^53 m.
        ("9007199254740993 m", "9.007199254740992e15 m"),
        // Values that need few digits are almost always exactly what was meant.
        ("1 ly to m", "9460730472580800 m"),
        ("$50 quadrillion", "$50000000000000000"),
    ] {
        assert_eq!(show(expr), want, "{expr}");
    }
}

#[test]
fn exactness_follows_the_value() {
    let calc = Abacus::standard();
    let big = calc.eval_scalar("2^64 + 1").unwrap();
    assert_eq!(big.exact_integer(), Some(18_446_744_073_709_551_617));
    assert_eq!(calc.eval_scalar("2^64 / 3").unwrap().exact_integer(), None);
    assert_eq!(calc.eval_scalar("5").unwrap().exact_integer(), Some(5));
    assert_eq!(calc.eval_scalar("5 m").unwrap().exact_integer(), None);

    // Equality uses the exact values where f64 cannot tell them apart.
    assert_ne!(Value::integer((1 << 53) + 1), Value::integer(1 << 53));
    assert_eq!(Value::integer(1 << 60), Value::dimensionless(2f64.powi(60)));

    // Variables keep the exact value.
    let mut calc = Abacus::standard();
    calc.set_variable_expr("x", "2^64").unwrap();
    assert_eq!(
        calc.eval_to_string("x + 1").unwrap(),
        "18446744073709551617"
    );
}

#[test]
fn negative_zero_is_kept() {
    assert_eq!(show("1/-0"), "-inf");
    assert_eq!(show("1/(0 * -5)"), "-inf");
    assert_eq!(show("sign(-0)"), "-1");
}

#[test]
fn output_settings_keep_the_exact_digits() {
    let calc = Abacus::standard().with_decimal_places(2);
    assert_eq!(
        calc.eval_to_string("2^64 + 1").unwrap(),
        "18446744073709551617.00"
    );
    let calc = Abacus::standard().with_notation(abacus::Notation::Scientific);
    assert_eq!(
        calc.eval_to_string("2^64 + 1").unwrap(),
        "1.8446744073709551617e19"
    );
}
