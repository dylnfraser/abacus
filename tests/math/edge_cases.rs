#![allow(dead_code, unused_imports)]
// Helpers and imports are only used by tests gated on default features.
#![cfg_attr(
    not(all(
        feature = "units",
        feature = "stats",
        feature = "distributions",
        feature = "date",
        feature = "financial",
        feature = "number-scales",
        feature = "currencies"
    )),
    allow(unused)
)]
use abacus::{Abacus, AbacusError, eval};

#[cfg(feature = "units")]
#[test]
fn test_advanced_trigonometric_angle_units() {
    assert_eq!(eval("sin(90 deg)").unwrap().to_display(), "1");
    assert_eq!(eval("cos(180 deg)").unwrap().to_display(), "-1");
    assert_eq!(eval("tan(45 deg)").unwrap().to_display(), "1");
    assert_eq!(eval("asin(1) to deg").unwrap().to_display(), "90 deg");

    let atan_res = eval("atan2(1 m, 1 m) to deg").unwrap();
    assert_eq!(atan_res.to_display(), "45 deg");
}

#[cfg(feature = "financial")]
#[test]
fn test_financial_npv_irr_and_tvm() {
    // NPV at 10% of [-1000, 300, 400, 500] is about -19.124434.
    let npv_val = Abacus::standard()
        .eval_scalar("npv(0.1, -1000, 300, 400, 500)")
        .unwrap()
        .canonical;
    assert!((npv_val - (-19.124434)).abs() < 1e-3);

    // IRR of [-100, 60, 60] is about 13.066%.
    let irr_val = Abacus::standard()
        .eval_scalar("irr(-100, 60, 60)")
        .unwrap()
        .canonical;
    assert!((irr_val - 0.13066).abs() < 1e-3);

    // Future value
    let fv_val = Abacus::standard()
        .eval_scalar("fv(0.05, 10, -1000, -10000)")
        .unwrap()
        .canonical;
    assert!((fv_val - 28866.83).abs() < 1e-1);
}

#[cfg(feature = "distributions")]
#[test]
fn test_numerical_stability_edge_cases() {
    let abacus = Abacus::standard();

    // Poisson PMF and CDF with k > 170 (past where k! overflows f64)
    let p_pdf = abacus
        .eval_scalar("poissonpdf(200, 200)")
        .unwrap()
        .canonical;
    assert!(p_pdf.is_finite() && p_pdf > 0.0);
    assert!((p_pdf - 0.0282).abs() < 1e-3);

    let p_cdf = abacus
        .eval_scalar("poissoncdf(200, 200)")
        .unwrap()
        .canonical;
    assert!(p_cdf.is_finite() && (p_cdf - 0.5188).abs() < 1e-2);

    // Hypergeometric rejects negative arguments.
    assert!(abacus.eval("hypgeompdf(-10, -5, -2, -1)").is_err());
    assert!(abacus.eval("hypgeomcdf(-10, -5, -2, -1)").is_err());

    // IRR fails when no rate exists.
    assert!(abacus.eval("irr(100, 200, 300)").is_err());
}
