//! Parser and lexer edge cases: lexing cost, articles vs ampere, conversions, recursion limits,
//! implicit multiplication, percent vs modulo and number literals.

#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "scientific-units",
    feature = "date",
    feature = "intervals",
    feature = "sig-figs"
))]

use abacus::{
    Abacus, AbacusError, BinaryOp, Date, Token, TokenRegistry, UnitRegistry, Value, eval,
};
use std::time::{Duration, Instant};

fn display(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

fn add_ten(lhs: Value, rhs: Value) -> Result<Value, AbacusError> {
    let sum = (&lhs + &rhs)?;
    Ok(Value::new(sum.canonical + 10.0, sum.unit))
}

fn nested_inputs(n: usize) -> [String; 6] {
    [
        format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        format!("{}1{}", "sqrt(".repeat(n), ")".repeat(n)),
        format!("{}1{}", "max(".repeat(n), ")".repeat(n)),
        format!("{}1{}", "[".repeat(n), ", 2]".repeat(n)),
        format!("{}1", "2^".repeat(n)),
        format!("{}1", "-".repeat(n)),
    ]
}

// Recursion limits and stack safety

#[test]
fn recursion_depth_setter_is_clamped() {
    let calc = Abacus::standard().with_max_recursion_depth(usize::MAX);
    assert_eq!(calc.max_recursion_depth(), abacus::MAX_RECURSION_DEPTH_CAP);
}
