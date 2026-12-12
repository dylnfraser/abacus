//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

#![allow(dead_code, unused_imports)]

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

#[cfg(feature = "units")]
#[test]
fn conversions_and_unit_literals_report_overflow() {
    let calc = Abacus::standard();
    for expr in [
        "1e300 m in nm",
        "1e300 m to nm",
        "1e307 mi",
        "1e307mi",
        "1e308 km",
    ] {
        let err = calc.eval(expr).unwrap_err().to_string();
        assert!(err.contains("overflows"), "{expr}: {err}");
    }
    let compiled = calc.compile("1e300 m in nm").unwrap();
    assert!(calc.eval_compiled(&compiled).is_err());
    assert_eq!(calc.eval("1e300 m").unwrap().to_string(), "1e300 m");
    assert_eq!(calc.eval("5 / 0").unwrap().to_string(), "inf");
}

#[cfg(feature = "units")]
#[test]
fn rankine_is_a_unit() {
    let calc = Abacus::standard();
    assert_eq!(calc.eval("30 °F - 20 °F").unwrap().to_string(), "10 °R");
    assert_eq!(
        calc.eval("(30 °F - 20 °F) in K").unwrap().to_string(),
        calc.eval("10 °R in K").unwrap().to_string()
    );
    assert_eq!(
        calc.eval("491.67 degR in degC").unwrap().to_string(),
        "0 °C"
    );
    assert_eq!(
        calc.eval("0 rankine in degF").unwrap().to_string(),
        "-459.67 °F"
    );
    assert_eq!(calc.eval("100 °F in °R").unwrap().to_string(), "559.67 °R");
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

#[cfg(feature = "units")]
#[test]
fn compound_units_are_broken_down_largest_first() {
    let calc = Abacus::standard();
    assert_eq!(
        calc.eval_compound("1 m", &["in", "ft"]).unwrap(),
        calc.eval_compound("1 m", &["ft", "in"]).unwrap()
    );
    assert_eq!(
        calc.eval_compound("5000 s", &["s", "h", "min"]).unwrap(),
        "1 h 23 min 20 s"
    );
    assert!(calc.eval_compound("1 m", &["ft", "ft"]).is_err());
    assert!(calc.eval_compound("1 m", &["ft", "foot"]).is_err());
}
