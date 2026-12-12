//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

#![allow(dead_code, unused_imports)]

use abacus::Abacus;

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
