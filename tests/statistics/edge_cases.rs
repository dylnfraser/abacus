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

#[cfg(all(feature = "units", feature = "stats"))]
#[test]
fn test_statistical_dispersion_and_multi_unit_ranges() {
    // Mean of 1 m, 100 cm and 2000 mm is 4/3 m.
    let m = Abacus::standard()
        .eval_scalar("mean(1 m, 100 cm, 2000 mm)")
        .unwrap();
    assert!((m.canonical - 1.3333333333333333).abs() < 1e-6);

    // Quantile
    let q = eval("quantile(1 m .. 9 m, 0.5)").unwrap();
    assert_eq!(q.to_display(), "5 m");

    // Pearson correlation
    let corr_pos = Abacus::standard()
        .eval_scalar("corr(1..5, 10..14)")
        .unwrap()
        .canonical;
    assert!((corr_pos - 1.0).abs() < 1e-6);

    let corr_neg = Abacus::standard()
        .eval_scalar("corr(1..5, 5..1)")
        .unwrap()
        .canonical;
    assert!((corr_neg - (-1.0)).abs() < 1e-6);
}

#[cfg(feature = "distributions")]
#[test]
fn test_statistical_distributions_and_inverse_cdfs() {
    // Normal CDF round-trip with inverse
    let p = Abacus::standard()
        .eval_scalar("normcdf(1.95996)")
        .unwrap()
        .canonical;
    assert!((p - 0.975).abs() < 1e-4);

    let x = Abacus::standard()
        .eval_scalar("invnorm(0.975)")
        .unwrap()
        .canonical;
    assert!((x - 1.95996).abs() < 1e-3);

    // Student's t distribution
    let t_inv = Abacus::standard()
        .eval_scalar("invt(0.975, 10)")
        .unwrap()
        .canonical;
    assert!((t_inv - 2.2281388).abs() < 1e-4);

    // Binomial CDF
    let b_cdf = Abacus::standard()
        .eval_scalar("binomcdf(10, 0.5, 5)")
        .unwrap()
        .canonical;
    assert!((b_cdf - 0.623046875).abs() < 1e-5);
}
