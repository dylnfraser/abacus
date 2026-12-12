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
fn compound_unit_formatting() {
    let calc = Abacus::standard();
    assert_eq!(
        calc.eval_compound("5000 s", &["h", "min", "s"]).unwrap(),
        "1 h 23 min 20 s"
    );
    let height = calc.eval_compound("180 cm", &["ft", "in"]).unwrap();
    assert!(height.starts_with("5 ft 10.866"), "got: {height}");
}
