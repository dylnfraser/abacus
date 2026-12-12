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
fn dates_timezones_compile_and_unit_style() {
    let calc = Abacus::standard().with_now("2026-10-21 09:30:00".parse::<Date>().unwrap());
    assert_eq!(display(&calc, "2026-08-07 10:00 to 15:00"), "5 h");
    assert!(calc.eval("2026-08-07T15:30:00+05:30").is_ok());
    assert_eq!(
        display(&calc, "15:00 EST+1 hour"),
        "October 21, 2026 16:00:00 EST"
    );
    assert_eq!(display(&calc, "May 16,2026"), "May 16, 2026");
    assert!("2026-08-07T10:00:00UTC".parse::<Date>().is_ok());
    assert!("10:30 garbage".parse::<Time>().is_err());
    // Negative-year easter shouldn't panic.
    let _ = calc.eval("easter(-97)");

    // Fixed date literals stay compilable without depending on the wall clock.
    let compiled = calc.compile("2026-08-07 + 5 days").unwrap();
    assert_eq!(
        calc.eval_compiled(&compiled).unwrap().to_display(),
        "August 12, 2026"
    );

    // UnitStyle formatting modes.
    let mixed = Abacus::standard().with_unit_style(UnitStyle::Mixed);
    let frac = Abacus::standard().with_unit_style(UnitStyle::Fractional);
    let exp = Abacus::standard().with_unit_style(UnitStyle::Exponential);
    assert_eq!(mixed.eval_to_string("1 / km").unwrap(), "1 km^-1");
    assert_eq!(mixed.eval_to_string("3 m / s").unwrap(), "3 m/s");
    assert_eq!(frac.eval_to_string("1 / km").unwrap(), "1 1/km");
    assert_eq!(exp.eval_to_string("3 m / s").unwrap(), "3 m*s^-1");
}
