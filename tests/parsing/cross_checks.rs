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
fn ranges_parser_lexer_and_variables() {
    let calc = Abacus::standard();
    assert_eq!(display(&calc, "sum(0 fm..5 fm..1 fm)"), "15 fm");
    assert_eq!(display(&calc, "mean(0 degC..10 degC..2 degC)"), "5 °C");
    assert!(calc.eval("!5").is_err());
    assert_eq!(display(&calc, "$100 after 10% tax after 20% off"), "$88");
    assert_eq!(display(&calc, "10 m/s in 5 s in cm"), "5000 cm");
    assert!(calc.eval("5 to 2026-08-07").is_err());
    assert!(matches!(
        calc.eval("linreg_slope monday"),
        Err(AbacusError::IncompatibleFunctionArguments)
    ));
    assert_eq!(display(&calc, "150.e2"), "15000");
    assert_eq!(display(&calc, "40 as a % of 200"), "20%");
    assert_eq!(display(&calc, "5min(2, 3)"), "10");
    assert_eq!(display(&calc, "1m^2..5m^2"), "1 m^2..5 m^2");
    assert!(calc.eval("10 m^(1/3)").is_ok());

    let vcalc = Abacus::standard()
        .with_variable("today_sales", 42.0)
        .with_variable("m", 3.0)
        .with_variable("x", 3.0)
        .with_variable("d", "2026-08-07".parse::<Date>().unwrap());
    assert_eq!(display(&vcalc, "today_sales + 1"), "43");
    assert_eq!(display(&vcalc, "5m^2"), "45");
    assert_eq!(display(&vcalc, "5 m^2"), "45");
    assert_eq!(display(&vcalc, "10 % x"), "1");
    assert_eq!(display(&vcalc, "3 days after d"), "August 10, 2026");

    let pcalc = Abacus::standard().with_variable("m", 100.0);
    assert_eq!(display(&pcalc, "% change from 50 to m"), "+100%");
}
