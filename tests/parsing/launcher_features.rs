#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "units",
    feature = "scientific-units",
    feature = "humorous-units",
    feature = "stats",
    feature = "date",
    feature = "currencies",
    feature = "editor"
))]

use abacus::editor::{CompletionKind, HighlightKind, completions, highlight};
use abacus::{Abacus, AbacusError};

#[test]
fn base_literals_and_conversions() {
    let calc = Abacus::standard();
    assert_eq!(calc.eval_to_string("0xFF").unwrap(), "255");
    assert_eq!(calc.eval_to_string("0xFF_FF").unwrap(), "65535");
    assert_eq!(calc.eval_to_string("0b1010_0101").unwrap(), "165");
    assert_eq!(calc.eval_to_string("0o755").unwrap(), "493");
    assert_eq!(calc.eval_to_string("0xFF + 1").unwrap(), "256");

    assert_eq!(calc.eval_to_string("255 in hex").unwrap(), "0xff");
    assert_eq!(calc.eval_to_string("255 in bin").unwrap(), "0b11111111");
    assert_eq!(calc.eval_to_string("255 in oct").unwrap(), "0o377");
    assert_eq!(calc.eval_to_string("0xff in dec").unwrap(), "255");
    assert_eq!(calc.eval_to_string("-42 in hex").unwrap(), "-0x2a");
    assert_eq!(calc.eval_to_string("(255 in hex) + 1").unwrap(), "0x100");
    assert_eq!(
        calc.eval_to_string("((255 in hex) + 1) in dec").unwrap(),
        "256"
    );

    assert!(calc.eval("255.5 in hex").is_err());
    assert_eq!(
        calc.eval("5 m in hex").unwrap_err(),
        AbacusError::IncompatibleDimensions
    );
}

#[test]
fn fast_eval_precedence_and_niche_units() {
    let calc = Abacus::standard();
    assert_eq!(calc.eval_to_string("-2^2").unwrap(), "-4");
    assert_eq!(calc.eval_to_string("2^3^2").unwrap(), "512");
    assert_eq!(calc.eval_to_string("2^-3").unwrap(), "0.125");
    assert_eq!(
        calc.eval_to_string("100 km/h in m/s").unwrap(),
        "27.77777777777778 m/s"
    );
    // Lazy niche unit tables still resolve on demand.
    assert!(calc.eval("1 parsec in ly").is_ok());
    assert!(calc.eval("1 smoot in m").is_ok());
    assert!(calc.eval("1 atm in Pa").is_ok());
}
