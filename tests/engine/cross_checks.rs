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
fn cli_option_validation_and_unit_style() {
    use std::process::Command;
    let bin = env!("CARGO_BIN_EXE_abacus");

    let out = Command::new(bin)
        .args(["--unit-style", "fractional", "1/km"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1 1/km\n");

    let out = Command::new(bin)
        .args(["--unit-style=exponential", "3 m/s"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3 m*s^-1\n");

    // Precision capped at 100.
    let out = Command::new(bin)
        .args(["--decimals", "101", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    let out = Command::new(bin)
        .args(["--sig-figs", "101", "1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    // Switch with inline value gives a clear error (exit 2).
    let out = Command::new(bin)
        .args(["--degrees=1", "sin(30)"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("does not take a value"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn compiled_vm_matches_evaluator_and_falls_back_transparently() {
    let mut calc = Abacus::standard();

    // Tier 1 (FloatProgram): polynomial, stats, math functions.
    calc.set_variable("x", 3.0);
    let poly = calc.compile("3x^2 + 2x + 1").unwrap();
    assert_eq!(calc.eval_compiled(&poly).unwrap().to_display(), "34");
    assert_eq!(
        calc.eval_compiled(&poly).unwrap(),
        calc.eval("3x^2 + 2x + 1").unwrap()
    );

    // Changing `x` from plain number to a unit value transparently falls back from FloatProgram.
    let five_m = calc.eval("5 m").unwrap();
    calc.set_variable("x", five_m);
    let poly_err = calc.eval_compiled(&poly);
    let eval_err = calc.eval("3x^2 + 2x + 1");
    assert_eq!(poly_err.is_err(), eval_err.is_err());

    // Changing `x` to an interval transparently falls back from FloatProgram.
    let inv = calc.eval("[2, 4]").unwrap();
    calc.set_variable("x", inv);
    assert_eq!(
        calc.eval_compiled(&poly).unwrap().to_display(),
        calc.eval("3x^2 + 2x + 1").unwrap().to_display()
    );

    // Tier 1 stats (mean, sum, min, max) + fallback when `x` has a unit.
    calc.set_variable("x", 10.0);
    let mean_expr = calc.compile("mean(x, 2, 3, 4, 5)").unwrap();
    assert_eq!(calc.eval_compiled(&mean_expr).unwrap().to_display(), "4.8");
    let sum_expr = calc.compile("sum(x, 1e16, -1e16, 1)").unwrap();
    assert_eq!(
        calc.eval_compiled(&sum_expr).unwrap().to_display(),
        calc.eval("sum(x, 1e16, -1e16, 1)").unwrap().to_display()
    );
    let minmax_expr = calc.compile("min(x, 2, -5) + max(x, 2, 20)").unwrap();
    assert_eq!(calc.eval_compiled(&minmax_expr).unwrap().to_display(), "15");
    calc.set_variable("x", calc.eval("10 m").unwrap());
    assert!(calc.eval_compiled(&mean_expr).is_err());

    // Tier 2 (ValueProgram) with compile-time constant folding of `s^2` and `in N`.
    calc.set_variable("x", 10.0);
    let force = calc.compile("x * 9.81 m/s^2 * 2 kg in N").unwrap();
    assert_eq!(calc.eval_compiled(&force).unwrap().to_display(), "196.2 N");
    calc.set_variable("x", 2.5);
    assert_eq!(
        calc.eval_compiled(&force).unwrap().to_display(),
        calc.eval("x * 9.81 m/s^2 * 2 kg in N")
            .unwrap()
            .to_display()
    );
    // Interval fallback from ValueProgram.
    calc.set_variable("x", calc.eval("[9, 11]").unwrap());
    assert_eq!(
        calc.eval_compiled(&force).unwrap().to_display(),
        calc.eval("x * 9.81 m/s^2 * 2 kg in N")
            .unwrap()
            .to_display()
    );

    // Mutable runtime settings toggled between compile() and eval_compiled().
    calc.set_variable("x", 0.0);
    let cancel = calc.compile("0.1 + 0.2 - 0.3 + x").unwrap();
    assert_eq!(calc.eval_compiled(&cancel).unwrap().to_display(), "0");
    calc.set_snap_cancellation(false);
    assert_ne!(calc.eval_compiled(&cancel).unwrap().to_display(), "0");
    assert_eq!(
        calc.eval_compiled(&cancel).unwrap(),
        calc.eval("0.1 + 0.2 - 0.3 + x").unwrap()
    );
    calc.set_snap_cancellation(true);

    // `strict_dimensions` toggled between compile() and eval_compiled().
    calc.set_variable("x", 2.0);
    let add_unit = calc.compile("x + 5 m").unwrap();
    assert_eq!(calc.eval_compiled(&add_unit).unwrap().to_display(), "7 m");
    calc.set_strict_dimensions(true);
    assert!(matches!(
        calc.eval_compiled(&add_unit),
        Err(AbacusError::IncompatibleDimensions)
    ));
    calc.set_strict_dimensions(false);

    // `max_exponent` toggled between compile() and eval_compiled(), including folded `s^2`.
    calc.set_variable("x", 2.0);
    let pow_expr = calc.compile("x^10").unwrap();
    assert_eq!(calc.eval_compiled(&pow_expr).unwrap().to_display(), "1024");
    calc.set_max_exponent(5.0);
    assert!(matches!(
        calc.eval_compiled(&pow_expr),
        Err(AbacusError::ExponentLimitExceeded)
    ));
    let folded_pow = calc.compile("x * 9.81 m/s^2 * 2 kg in N").unwrap();
    calc.set_max_exponent(1.0);
    assert!(matches!(
        calc.eval_compiled(&folded_pow),
        Err(AbacusError::ExponentLimitExceeded)
    ));
    calc.set_max_exponent(1000.0);

    // Custom function overriding a standard name is respected by the VM.
    let mut custom = Abacus::standard();
    custom.register_function_token(abacus::FunctionOp::scalar("abs", 1, 1, |args| {
        Ok(abacus::Value::dimensionless(args[0].canonical + 42.0))
    }));
    let c_expr = custom.compile("abs(1)").unwrap();
    assert_eq!(custom.eval_compiled(&c_expr).unwrap().to_display(), "43");
}

#[test]
fn sorted_hash_keys_and_display_match_expected() {
    let calc = Abacus::standard();
    let res = calc
        .eval("ZTestData(100, 15, 102, 105, 98, 110, 104)")
        .unwrap();
    let EvalResult::Hash(h) = &res else {
        panic!("expected Hash, got {res:?}");
    };
    let keys: Vec<&str> = h.iter().map(|(k, _)| k).collect();
    assert_eq!(keys, vec!["mean", "n", "p", "p_value", "z"]);
    assert_eq!(h.len(), 5);
    assert!(!h.is_empty());
    assert!(res.to_display().starts_with("{ mean: "));

    let lr = calc.eval("linreg(1, 2, 3, 2, 4, 6)").unwrap();
    let EvalResult::Hash(lh) = &lr else {
        panic!("expected Hash, got {lr:?}");
    };
    let lkeys: Vec<&str> = lh.iter().map(|(k, _)| k).collect();
    assert_eq!(
        lkeys,
        vec![
            "intercept",
            "intercept_se",
            "mean_x",
            "mean_y",
            "r",
            "r2",
            "se",
            "slope",
            "slope_se"
        ]
    );
    assert_eq!(display(&calc, "linreg(1, 2, 3, 2, 4, 6).slope"), "2");
}
