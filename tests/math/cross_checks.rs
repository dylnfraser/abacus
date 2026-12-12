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
fn trig_range_reduction_and_exact_angles() {
    let calc = Abacus::standard();
    // Large radian arguments via Payne-Hanek range reduction.
    let s1 = scalar(&calc, "sin(1e12)");
    assert!((s1 - (-0.611_238_702_376_521_2)).abs() < 1e-12, "got {s1}");
    let s2 = scalar(&calc, "sin(pi + 1e-12)");
    assert!((s2 - (-1e-12)).abs() < 1e-15, "got {s2}");
    // Large degree arguments via exact modular reduction in degrees.
    let s3 = scalar(&calc, "sin(1e10 deg)");
    assert!((s3 - (-0.984_807_753_012_208_1)).abs() < 1e-14, "got {s3}");
    assert_eq!(scalar(&calc, "sin(180 deg)"), 0.0);
    assert_eq!(scalar(&calc, "cos(90 deg)"), 0.0);
    assert_eq!(scalar(&calc, "cos(270 deg)"), 0.0);
    assert_eq!(scalar(&calc, "cos(100 grad)"), 0.0);
    assert_eq!(scalar(&calc, "sin(360000000 deg)"), 0.0);
}

#[test]
fn math_combinatorics_and_power_accuracy() {
    let calc = Abacus::standard();
    assert_eq!(scalar(&calc, "sign(0)"), 0.0);
    assert_eq!(scalar(&calc, "sign(-0.0)"), 0.0);
    assert_eq!(scalar(&calc, "mod(-1e-20, 1)"), 0.0);
    assert_eq!(scalar(&calc, "log(1000, 10)"), 3.0);
    // `real_powf` uses a fixed 1e-12 tolerance rather than scaling with `|y|`, so
    // `(-1)^70000.000001` is not misclassified as an integer exponent.
    let big_exp = Abacus::standard().with_max_exponent(75_000.0);
    assert!(scalar(&big_exp, "(-1)^70000.000001").is_nan());
    assert!(calc.eval("3.6!").is_err());
    assert!(calc.eval("factorial(3.6)").is_err());
    assert_eq!(display(&calc, "500%!"), "120");
}

#[test]
fn financial_stability_and_irr_convergence() {
    let calc = Abacus::standard();
    let pv = scalar(&calc, "pv(0.1, 10000, -100)");
    assert!((pv - 1000.0).abs() < 1e-9, "got {pv}");
    let pmt = scalar(&calc, "pmt(0.1, 10000, 1000)");
    assert!((pmt - (-100.0)).abs() < 1e-9, "got {pmt}");
    let fv = scalar(&calc, "fv(1e-12, 360, -100, 0)");
    assert!((fv - 36000.0).abs() < 1e-5, "got {fv}");
    let irr0 = scalar(&calc, "irr(-100, 50, 50)");
    assert!(irr0.abs() < 1e-12, "got {irr0}");
    let irr1 = scalar(&calc, "irr(-100, 60, 60)");
    assert!(
        (irr1 - 0.130_662_386_291_807_54).abs() < 1e-12,
        "got {irr1}"
    );
}

#[test]
fn interval_soundness_and_strict_mode() {
    let calc = Abacus::standard();
    assert_eq!(display(&calc, "[-2, 0] ^ -1"), "[-inf, -0.5]");
    match calc.eval("[-2, -2] ^ [2, 4]").unwrap() {
        EvalResult::Interval(iv) => {
            assert!(iv.lo().canonical.is_nan() && iv.hi().canonical.is_nan())
        }
        other => panic!("expected NaN interval, got {other:?}"),
    }
    assert!(calc.eval("[-10 degC, -5 degC] / [0, 2]").is_err());
    assert_eq!(
        display(&calc, "[-10 m/s, -5 m/s] in [-2 s, -1 s]"),
        "[5 m, 20 m]"
    );
    match calc.eval("[1e-200, 1e-200] * [1e-200, 1e-200]").unwrap() {
        EvalResult::Interval(iv) => {
            assert_eq!(iv.lo().canonical, 0.0);
            assert!(
                iv.hi().canonical > 0.0,
                "subnormal underflow lost upper bound"
            );
        }
        other => panic!("expected interval, got {other:?}"),
    }
    match calc.eval("[23, 23]!").unwrap() {
        EvalResult::Interval(iv) => {
            // 23! = 25852016738884976640000 is not exact in f64, so lo < hi must straddle it.
            assert!(iv.lo().canonical < iv.hi().canonical);
        }
        other => panic!("expected interval, got {other:?}"),
    }
    // Interval remainder soundly encloses wraparound and rejects incompatible units.
    assert_eq!(display(&calc, "[7 m, 10 m] % 3 m"), "[0 m, 3 m]");
    assert!(matches!(
        calc.eval("[7 m, 8 m] % 3 s"),
        Err(AbacusError::IncompatibleDimensions)
    ));

    let strict = Abacus::standard().with_strict_dimensions(true);
    assert!(matches!(
        strict.eval("[1 m, 2 m] + 5"),
        Err(AbacusError::IncompatibleDimensions)
    ));
    assert!(matches!(
        strict.eval("5 + [1 m, 2 m]"),
        Err(AbacusError::IncompatibleDimensions)
    ));
}
