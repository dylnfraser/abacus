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
fn distributions_and_statistics_accuracy() {
    let calc = Abacus::standard();
    assert_eq!(scalar(&calc, "normcdf(1/0)"), 1.0);
    let cp = scalar(&calc, "chisqpdf(1e16, 1e16)");
    assert!(
        cp.is_finite() && (cp - 2.820_947_917_738_781_4e-9).abs() < 1e-14,
        "got {cp}"
    );
    let fp = scalar(&calc, "fpdf(1e15, 1e15, 1)");
    assert!(fp.is_finite() && fp > 1e6, "got {fp}");
    assert_eq!(scalar(&calc, "invunif(1, -1e16, 1)"), 1.0);

    // Large-parameter CDFs should finish in microseconds and stay accurate.
    let hc = scalar(&calc, "hypgeomcdf(1e12, 5e11, 5e11, 2.5e11)");
    assert!((hc - 0.5).abs() < 1e-5, "got {hc}");
    let cc = scalar(&calc, "chisqcdf(2e8, 2e8)");
    assert!((cc - 0.5).abs() < 1e-3, "got {cc}");

    // Residual SE, shifted predict, and shifted skewness.
    let se = scalar(
        &calc,
        "linreg(1,2,3,4,5, 2.00000001,3.99999999,6.00000001,7.99999999,10.00000001).se",
    );
    assert!((se - 1.264_911_064_067_351_8e-8).abs() < 1e-12, "got {se}");
    let pred = scalar(
        &calc,
        "predict(1000000000000002, 1000000000000001, 1000000000000002, 1000000000000003, 2.1, 4.2, 6.3)",
    );
    assert!((pred - 4.2).abs() < 1e-12, "got {pred}");
    let sk = scalar(
        &calc,
        "skew(1000000000000001, 1000000000000002, 1000000000000004)",
    );
    assert!((sk - 0.935_219_529_582_823_7).abs() < 1e-10, "got {sk}");
}
