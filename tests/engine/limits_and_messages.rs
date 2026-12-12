//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

#![allow(dead_code, unused_imports)]

use abacus::Abacus;

#[cfg(all(feature = "editor", feature = "units"))]
#[test]
fn completion_cursor_inside_a_multibyte_character_snaps_back() {
    let calc = Abacus::standard();
    let line = "5 °C + 3 me";
    // Byte 3 is inside `°` (bytes 2..4): it completes as if the cursor were at byte 2.
    let (start, _) = abacus::editor::completions(&calc, line, 3);
    assert_eq!(start, 2);
    // Past the end is the end of the line.
    let (start, items) = abacus::editor::completions(&calc, line, 100);
    assert_eq!(start, line.len() - 2);
    assert!(!items.is_empty());
}

#[cfg(feature = "currencies")]
#[test]
fn lenient_mode_does_not_drop_a_trailing_of() {
    let calc = Abacus::standard();
    assert!(calc.eval_lenient("$50 + 20% of").is_err());
    assert_eq!(
        calc.eval_lenient("$50 + 20% of $30").unwrap().to_string(),
        "$56"
    );
    assert_eq!(calc.eval_lenient("5 km in").unwrap().to_string(), "5 km");
}
