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
fn city_and_iana_timezone_conversions() {
    let calc = Abacus::standard();
    assert!(
        calc.eval_to_string("3pm EST in Tokyo")
            .unwrap()
            .ends_with("05:00:00 JST")
    );
    assert!(
        calc.eval_to_string("14:00 UTC in New York")
            .unwrap()
            .ends_with("09:00:00 EST")
    );
    assert!(
        calc.eval_to_string("14:00 UTC in Europe/London")
            .unwrap()
            .ends_with("14:00:00 GMT")
    );
    assert!(
        calc.eval_to_string("3pm Tokyo in London")
            .unwrap()
            .ends_with("06:00:00 GMT")
    );
    assert!(calc.eval("now in Singapore").is_ok());
}
