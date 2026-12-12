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

// Percent arithmetic

#[cfg(feature = "units")]
#[test]
fn percent_arithmetic_is_consistent() {
    assert_eq!(show("50% / 2 s"), "0.25 Hz");
    assert!(show("(5%)^2").starts_with("0.25"));
    assert!(show("5% * 5%").starts_with("0.25"));
    assert!(show("5% * 5%").ends_with('%'));
    assert_eq!(show("10% - 3"), "-2.9");
    assert_eq!(show("20 less than 10%"), "18");
}

// Output settings apply to display only

#[cfg(all(feature = "units", feature = "currencies"))]
#[test]
fn variables_keep_full_precision() {
    let mut calc = Abacus::standard();
    calc.eval_mut("x = 1 USD / 3").unwrap();
    assert_eq!(calc.eval("x*3").unwrap().to_display(), "$1");

    let mut calc = Abacus::standard().with_decimal_places(2);
    let shown = calc.set_variable_expr("y", "2 / 3").unwrap();
    assert_eq!(shown.to_display(), "0.67");
    assert_eq!(calc.eval("y * 3").unwrap().to_display(), "2");
}
