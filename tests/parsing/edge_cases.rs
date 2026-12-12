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
fn test_complex_implicit_multiplication() {
    // 2 * 7 * 11 = 154
    assert_eq!(eval("2(3 + 4)(5 + 6)").unwrap().to_display(), "154");

    // 2 * 4 m * 3 = 24 m
    assert_eq!(eval("2 sqrt(16 m^2) 3").unwrap().to_display(), "24 m");

    // Double parentheses juxtaposition
    assert_eq!(eval("2(3)4").unwrap().to_display(), "24");

    // Complex nested parentheses
    assert_eq!(eval("((2 + 3) * (4 + 5))^2").unwrap().to_display(), "2025");
}

#[cfg(all(feature = "units", feature = "stats"))]
#[test]
fn test_custom_range_step_expansion_edge_cases() {
    // 0 + 2.5 + 5 + 7.5 + 10 = 25 m
    assert_eq!(
        eval("sum(0 m .. 10 m .. 2.5 m)").unwrap().to_display(),
        "25 m"
    );

    // Range with step in reverse direction
    assert_eq!(eval("sum(10 .. 0 .. -2)").unwrap().to_display(), "30");
}

#[test]
fn test_chained_unary_incrementers_and_factorials() {
    // Chained prefix increments: ++ ++5 = 7
    assert_eq!(eval("++ ++5").unwrap().to_display(), "7");

    // Double negation: - - 5 = 5
    assert_eq!(eval("- - 5").unwrap().to_display(), "5");

    assert_eq!(eval("5!").unwrap().to_display(), "120");
}

#[cfg(feature = "units")]
#[test]
fn test_niche_unparenthesized_function_chaining() {
    let abacus = Abacus::standard();

    // Nested calls without parentheses: ln exp 5 = 5
    let ln_exp = abacus.eval_scalar("ln exp 5").unwrap().canonical;
    assert!((ln_exp - 5.0).abs() < 1e-5);

    // sqrt sqrt 81 = 3
    assert_eq!(abacus.eval("sqrt sqrt 81").unwrap().to_display(), "3");

    // acos -1 in deg = 180 deg
    let acos_deg = abacus.eval("acos -1 in deg").unwrap();
    assert_eq!(acos_deg.to_display(), "180 deg");

    // floor and ceil without parentheses, on values with units
    assert_eq!(abacus.eval("floor 5.9 m").unwrap().to_display(), "5 m");
    assert_eq!(abacus.eval("ceil 3.1 s").unwrap().to_display(), "4 s");

    // abs -10 N * 2 m = 20 J
    assert_eq!(abacus.eval("abs -10 N * 2 m").unwrap().to_display(), "20 J");
}
