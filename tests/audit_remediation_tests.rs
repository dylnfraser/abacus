//! Regression tests covering mathematical accuracy, interval soundness, parser/lexer edge cases,
//! date/timezone parsing, `UnitStyle`, and CLI validation fixes from the codebase audit.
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

#[test]
fn units_scalars_overflow_and_plurals() {
    let calc = Abacus::standard();
    assert!(
        (scalar(&calc, "1 lbf / (1 ft/s^2) in slug") / calc.units().unit("slug").unwrap().scalar
            - 1.0)
            .abs()
            < 1e-14
    );
    assert!(
        (scalar(&calc, "1 lbf / (1 in^2) in psi") / calc.units().unit("psi").unwrap().scalar - 1.0)
            .abs()
            < 1e-14
    );
    assert_eq!(calc.units().unit("μWh").unwrap().scalar, 3.6);
    // Unit scalar `1000^200 = 1e600` overflows f64; must error instead of silently returning `0 km^200`.
    assert!(matches!(
        calc.eval("(0.001 km)^200"),
        Err(AbacusError::ExponentLimitExceeded)
    ));
    assert!(calc.eval("1 Da^-64").is_err());
    assert!(calc.eval("10 degC more than 20 degC").is_err());
    assert!(calc.eval("10 degC less than 20 degC").is_err());
    assert!(calc.eval("5 m as % of 10 s").is_err());
    for expr in [
        "8 bits in bytes",
        "2 kilobytes in bytes",
        "2 hectares in m^2",
        "2 parsecs in m",
        "2 lightyears in m",
        "2 nautical_miles in m",
        "2 janskys",
    ] {
        assert!(calc.eval(expr).is_ok(), "{expr} failed");
    }
}

#[test]
fn interval_soundness_and_strict_mode() {
    let calc = Abacus::standard();
    assert_eq!(display(&calc, "[-2, 0] ^ -1"), "[-inf, -0.5]");
    match calc.eval("[-2, -2] ^ [2, 4]").unwrap() {
        EvalResult::Interval(iv) => assert!(iv.lo().canonical.is_nan() && iv.hi().canonical.is_nan()),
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
