//! Precision and robustness edge cases: integer differences, tiny angles, temperature
//! spreads, DST-gap dates and Student's t with very large degrees of freedom.

#![allow(dead_code, unused_imports)]

#[cfg(any(feature = "units", feature = "distributions"))]
use abacus::eval;

#[cfg(feature = "units")]
fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

#[cfg(feature = "distributions")]
fn num(expr: &str) -> f64 {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .into_scalar()
        .unwrap()
        .canonical
}

#[test]
#[cfg(feature = "distributions")]
fn student_t_with_huge_df_matches_the_normal_limit() {
    // Input found by cargo-fuzz. Huge df must be fast and match the normal distribution.
    let start = std::time::Instant::now();
    let z = -6.254_027_707_160_142; // Φ⁻¹(2e-10), mpmath
    for df in ["1e30", "5.288774053104562e44"] {
        let t = num(&format!("invt(2e-10, {df})"));
        assert!((t - z).abs() < 1e-12, "invt(2e-10, {df}) = {t}");
    }
    let normal_tail = 2.823_158_037_043_271e-10; // Φ(-6.2), mpmath
    let tail = num("tcdf(1e20, -6.2)");
    assert!(((tail - normal_tail) / normal_tail).abs() < 1e-13, "{tail}");
    assert!((num("tpdf(1e30, 0)") - 0.398_942_280_401_432_7).abs() < 1e-15);
    // Moderate df (mpmath references).
    assert!((num("invt(0.975, 30)") - 2.042_272_456_301_238).abs() < 1e-13);
    assert!((num("tpdf(5, 1)") - 0.219_679_797_350_980_6).abs() < 1e-15);
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
#[cfg(feature = "distributions")]
fn hopeless_incomplete_beta_inputs_fail_fast() {
    let start = std::time::Instant::now();
    assert!(eval("fcdf(1e30, 1e30, 1)").is_err());
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}
