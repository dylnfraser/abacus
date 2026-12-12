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
fn fuzz_timeout_input_evaluates_quickly() {
    let start = std::time::Instant::now();
    let _ = eval("invt(2m^0%%%%%%975, phi^214)%%%% +myriad-1");
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}
