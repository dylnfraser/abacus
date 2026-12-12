//! Units, values and intervals: dimension arithmetic, display, derived-unit reduction,
//! temperatures, percentages, equality and output settings.

#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "scientific-units",
    feature = "intervals",
    feature = "sig-figs"
))]

use abacus::{Abacus, AbacusError, Dimensions, EvalResult, Notation, eval};

fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr} failed: {e:?}"))
        .to_display()
}

// API consistency

#[test]
fn scalar_extraction_errors_match() {
    let interval = eval("[1,2]").unwrap();
    assert_eq!(
        interval.as_scalar().err(),
        interval.clone().into_scalar().err()
    );
}
