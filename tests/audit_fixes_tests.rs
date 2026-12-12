//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

use abacus::Abacus;

#[cfg(feature = "units")]
#[test]
fn repeated_units_scale_linearly() {
    let calc = Abacus::standard().with_max_exponent(100_000.0);
    let time = |n: usize| {
        let expr = format!("1{}", " m".repeat(n));
        let start = std::time::Instant::now();
        let res = calc.eval(&expr).expect("evaluates");
        assert_eq!(res.to_string(), format!("1 m^{n}"));
        start.elapsed()
    };
    time(1_000); // warm up
    let small = time(4_000).max(std::time::Duration::from_micros(200));
    let large = time(16_000);
    // 4x the input: ~4x linear, ~16x quadratic. Allow generous noise headroom.
    assert!(
        large < small * 10,
        "4k: {small:?}, 16k: {large:?} (ratio suggests super-linear scaling)"
    );
}

#[cfg(feature = "units")]
#[test]
fn compound_breakdown_signs_and_huge_values() {
    let calc = Abacus::standard();
    let hms = ["h", "min", "s"];
    assert_eq!(
        calc.eval_compound("5000 s", &hms).unwrap(),
        "1 h 23 min 20 s"
    );
    assert_eq!(
        calc.eval_compound("-5000 s", &hms).unwrap(),
        "-1 h 23 min 20 s"
    );
    assert_eq!(
        calc.eval_compound("-5000.5 s", &hms).unwrap(),
        "-1 h 23 min 20.5 s"
    );
    assert_eq!(calc.eval_compound("-30 s", &hms).unwrap(), "-30 s");
    assert_eq!(calc.eval_compound("-0 s", &hms).unwrap(), "0 s");
    assert_eq!(
        calc.eval_compound("-180 cm", &["ft", "in"]).unwrap(),
        "-5 ft 10.866141732283467 in"
    );
    for huge in ["1e300 s", "-1e300 s", "1e20 s"] {
        let err = calc.eval_compound(huge, &hms).unwrap_err().to_string();
        assert!(err.contains("too large"), "{huge}: {err}");
    }
}

#[cfg(feature = "date")]
#[test]
fn bare_to_and_as_are_errors_but_in_is_relative() {
    let calc = Abacus::standard();
    for expr in ["to days", "to h", "as EST", "(to h)", "5 + to h"] {
        assert!(calc.eval(expr).is_err(), "{expr} should be an error");
    }
    assert!(matches!(
        calc.eval("in 3 days"),
        Ok(abacus::EvalResult::Date(_))
    ));
    assert_eq!(calc.eval("90 min to h").unwrap().to_string(), "1.5 h");
    assert_eq!(calc.eval("40 as % of 200").unwrap().to_string(), "20%");
}

#[test]
fn assignment_check_matches_eval_mut() {
    assert!(abacus::is_assignment("x = 5"));
    assert!(abacus::is_assignment("  rate_2 =3%"));
    assert!(!abacus::is_assignment("x == 5"));
    assert!(!abacus::is_assignment("x <= 5"));
    assert!(!abacus::is_assignment("2x = 5"));
    assert!(!abacus::is_assignment("5 + 3"));
    assert_eq!(abacus::split_assignment("x = 5 m"), Some(("x", " 5 m")));

    let mut calc = Abacus::standard();
    for line in ["y = 2", "y == 2", "z_1 = y * 3"] {
        let assigned = abacus::is_assignment(line);
        let before = calc.variables().len();
        let _ = calc.eval_mut(line);
        let stored = calc.variables().len() > before;
        assert_eq!(assigned, stored, "{line}");
    }
}

#[cfg(feature = "units")]
#[test]
fn products_respect_the_exponent_limit() {
    let calc = Abacus::standard();
    assert_eq!(
        calc.eval("m^800 * m^800"),
        Err(abacus::AbacusError::ExponentLimitExceeded)
    );
    assert_eq!(calc.eval("1 m^999 * m").unwrap().to_string(), "1 m^1000");
    assert_eq!(
        calc.eval("m^600 * m^600 / m^600").unwrap().to_string(),
        "1 m^600"
    );
    let expr = format!("1{}", " m".repeat(1_001));
    assert_eq!(
        calc.eval(&expr),
        Err(abacus::AbacusError::ExponentLimitExceeded)
    );
}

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
    for (expr, shown) in [("0.285", "0.29"), ("2.675", "2.68"), ("-0.125", "-0.13"), ("9.995", "10.00")] {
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
    assert_eq!(message("log(0)"), "log is only defined for positive numbers");
    assert_eq!(message("log(8, 1)"), "log base must be a positive number other than 1");
    assert_eq!(message("asin(2)"), "asin is only defined for values from -1 to 1");
    assert_eq!(message("acos(-3)"), "acos is only defined for values from -1 to 1");
    assert!(message("171!").contains("overflows"));
    assert!(message("2.5!").contains("whole numbers"));
    #[cfg(feature = "advanced-math")]
    {
        assert!(message("factorial(171)").contains("overflows"));
        assert!(message("lcm(2^40, 2^40+1)").contains("overflows"));
    }
}

#[cfg(feature = "units")]
#[test]
fn conversions_and_unit_literals_report_overflow() {
    let calc = Abacus::standard();
    for expr in ["1e300 m in nm", "1e300 m to nm", "1e307 mi", "1e307mi", "1e308 km"] {
        let err = calc.eval(expr).unwrap_err().to_string();
        assert!(err.contains("overflows"), "{expr}: {err}");
    }
    let compiled = calc.compile("1e300 m in nm").unwrap();
    assert!(calc.eval_compiled(&compiled).is_err());
    assert_eq!(calc.eval("1e300 m").unwrap().to_string(), "1e300 m");
    assert_eq!(calc.eval("5 / 0").unwrap().to_string(), "inf");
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

#[cfg(feature = "distributions")]
#[test]
fn distribution_errors_name_the_argument_order() {
    let calc = Abacus::standard();
    let message = |expr: &str| calc.eval(expr).unwrap_err().to_string();
    // A probability passed where df goes, or df where p goes.
    assert!(message("invt(10, 0.95)").starts_with("invt(p, df):"));
    assert!(message("invchisq(3, 0.95)").starts_with("invchisq(p, df):"));
    assert!(message("binompdf(10, 3, 0.5)").starts_with("binompdf(n, p, k):"));
    assert!(message("geomcdf(3, .5)").starts_with("geomcdf(p, k):"));
    assert!(message("tcdf(-1, 2)").starts_with("tcdf(df, t):"));
    assert!(calc.eval("invt(0.95, 10)").is_ok());
    // Fractional df is valid (Welch's t-test produces it).
    assert!(calc.eval("tcdf(2.5, 1)").is_ok());
}

#[cfg(feature = "units")]
#[test]
fn rankine_is_a_unit() {
    let calc = Abacus::standard();
    assert_eq!(calc.eval("30 °F - 20 °F").unwrap().to_string(), "10 °R");
    assert_eq!(calc.eval("(30 °F - 20 °F) in K").unwrap().to_string(), calc.eval("10 °R in K").unwrap().to_string());
    assert_eq!(calc.eval("491.67 degR in degC").unwrap().to_string(), "0 °C");
    assert_eq!(calc.eval("0 rankine in degF").unwrap().to_string(), "-459.67 °F");
    assert_eq!(calc.eval("100 °F in °R").unwrap().to_string(), "559.67 °R");
}

#[test]
fn integers_above_2_pow_53_print_exactly() {
    let calc = Abacus::standard();
    #[cfg(feature = "advanced-math")]
    assert_eq!(calc.eval("nCr(60, 30)").unwrap().to_string(), "118264581564861424");
    assert_eq!(calc.eval("2^60").unwrap().to_string(), "1152921504606846976");
    assert_eq!(calc.eval("-2^60").unwrap().to_string(), "-1152921504606846976");
    assert_eq!(calc.eval("1e20").unwrap().to_string(), "100000000000000000000");
    assert_eq!(calc.eval("1e22").unwrap().to_string(), "1e22");
}

#[cfg(feature = "units")]
#[test]
fn common_and_cgs_units_exist() {
    let calc = Abacus::standard();
    let show = |e: &str| calc.eval(e).unwrap().to_string();
    assert_eq!(show("60 rpm in Hz"), "1 Hz");
    assert_eq!(show("1 ppb in ppm"), "0.001 ppm");
    assert_eq!(show("1 speed_of_light in km/s"), "299792.458 km/s");
    assert_eq!(show("1 mpg in mi/gal"), "1 mi/gal");
    #[cfg(feature = "scientific-units")]
    {
        assert_eq!(show("1 erg in J"), "1e-7 J");
        assert_eq!(show("1e5 dyn in N"), "1 N");
        assert_eq!(show("1 inHg in Pa"), "3386.388640341 Pa");
    }
}

#[cfg(all(feature = "editor", feature = "units"))]
#[test]
fn completion_cursor_inside_a_multibyte_character_snaps_back() {
    let calc = Abacus::standard();
    let line = "5 °C + 3 me";
    // Byte 3 is inside `°` (bytes 2..4): it completes as if the cursor were at byte 2.
    let (start, _) = abacus::editor::completions(&calc, line, 3);
    assert_eq!(start, 2);
    // Past the end is the end of the line.
    let (start, items) = abacus::editor::completions(&calc, line, 100);
    assert_eq!(start, line.len() - 2);
    assert!(!items.is_empty());
}

#[cfg(feature = "currencies")]
#[test]
fn lenient_mode_does_not_drop_a_trailing_of() {
    let calc = Abacus::standard();
    assert!(calc.eval_lenient("$50 + 20% of").is_err());
    assert_eq!(calc.eval_lenient("$50 + 20% of $30").unwrap().to_string(), "$56");
    assert_eq!(calc.eval_lenient("5 km in").unwrap().to_string(), "5 km");
}

#[cfg(feature = "units")]
#[test]
fn compound_units_are_broken_down_largest_first() {
    let calc = Abacus::standard();
    assert_eq!(
        calc.eval_compound("1 m", &["in", "ft"]).unwrap(),
        calc.eval_compound("1 m", &["ft", "in"]).unwrap()
    );
    assert_eq!(calc.eval_compound("5000 s", &["s", "h", "min"]).unwrap(), "1 h 23 min 20 s");
    assert!(calc.eval_compound("1 m", &["ft", "ft"]).is_err());
    assert!(calc.eval_compound("1 m", &["ft", "foot"]).is_err());
}
