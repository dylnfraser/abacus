//! Opt-in input modes: decimal commas and duration input.

use abacus::{Abacus, AbacusError, DecimalSeparator};

fn show(calc: &Abacus, expr: &str) -> String {
    calc.eval(expr).unwrap().to_string()
}

#[test]
fn decimal_commas_are_opt_in() {
    let std = Abacus::standard();
    assert_eq!(std.decimal_separator(), DecimalSeparator::Period);
    assert_eq!(show(&std, "1.5 + 2.5"), "4");
    assert!(std.eval("1,5 + 2,5").is_err());

    let de = Abacus::standard().with_decimal_separator(DecimalSeparator::Comma);
    assert_eq!(show(&de, "1,5 + 2,5"), "4");
    assert_eq!(show(&de, "1.234,5 * 2"), "2469");
    assert_eq!(show(&de, "1.000.000 / 4"), "250000");
    assert_eq!(show(&de, "2 * 3"), "6");
    assert_eq!(de.eval_lenient("1,5 + 2,5 +").unwrap().to_string(), "4");
    let expr = de.compile("1,5 * 2").unwrap();
    assert_eq!(de.eval_compiled(&expr).unwrap().to_string(), "3");
    let mut vars = Abacus::standard().with_decimal_separator(DecimalSeparator::Comma);
    assert_eq!(vars.eval_mut("x = 2,5").unwrap().to_string(), "2.5");
    assert_eq!(show(&vars, "x * 2"), "5");
}

#[cfg(feature = "stats")]
#[test]
fn decimal_commas_and_argument_separators() {
    let de = Abacus::standard().with_decimal_separator(DecimalSeparator::Comma);
    // `;` always separates arguments; so does `,` followed by a space.
    assert_eq!(show(&de, "max(1,5; 2,5)"), "2.5");
    assert_eq!(show(&de, "max(1,5, 2,5)"), "2.5");
    assert_eq!(show(&de, "mean(1; 2; 3)"), "2");
    // A comma between two digits is always a decimal comma.
    assert_eq!(show(&de, "max(1,2)"), "1.2");
}

#[test]
fn ambiguous_decimal_comma_input_is_an_error() {
    let de = Abacus::standard().with_decimal_separator(DecimalSeparator::Comma);
    for expr in ["1.5 + 2", "1,5,2", "1.23", "1,5.000"] {
        assert!(
            matches!(de.eval(expr), Err(AbacusError::InvalidNumber(_))),
            "{expr}"
        );
    }
    let err = de.eval_detailed("2 + 1.5").unwrap_err();
    assert_eq!(err.span().map(|s| s.text(err.source())), Some("1.5"));
}

#[cfg(feature = "units")]
#[test]
fn duration_input_reads_m_as_minutes() {
    let std = Abacus::standard();
    assert!(!std.duration_input());
    assert_eq!(show(&std, "1h 30m"), "30 h*m");
    assert_eq!(show(&std, "5 m"), "5 m");

    let timer = Abacus::standard().with_duration_input(true);
    assert_eq!(show(&timer, "1h 30m"), "90 min");
    assert_eq!(show(&timer, "1h 30m in s"), "5400 s");
    assert_eq!(show(&timer, "1h30m"), "90 min");
    assert_eq!(show(&timer, "30m 1h"), "90 min");
    assert_eq!(show(&timer, "1h 30m 15s"), "5415 s");
    assert_eq!(show(&timer, "1 h + 30 m"), "1.5 h");
    // Other units are unaffected.
    assert_eq!(show(&timer, "1 km"), "1 km");
    assert_eq!(show(&timer, "5 ft 3 in"), "5.25 ft");

    // Switching back restores metres, including for compiled expressions.
    let mut calc = Abacus::standard().with_duration_input(true);
    let expr = calc.compile("2 m").unwrap();
    assert_eq!(calc.eval_compiled(&expr).unwrap().to_string(), "2 min");
    calc.set_duration_input(false);
    assert_eq!(calc.eval_compiled(&expr).unwrap().to_string(), "2 m");
    assert_eq!(show(&calc, "2 m^2"), "2 m^2");
}

#[cfg(feature = "units")]
#[test]
fn unspaced_unit_runs_split_into_quantities() {
    let calc = Abacus::standard();
    assert_eq!(show(&calc, "1h30min"), "1.5 h");
    assert_eq!(show(&calc, "5ft3in"), "5.25 ft");
}

#[cfg(feature = "editor")]
#[test]
fn highlighting_follows_decimal_commas() {
    use abacus::editor::{HighlightKind, highlight};
    let de = Abacus::standard().with_decimal_separator(DecimalSeparator::Comma);
    let spans = highlight(&de, "1,5 + 2,5");
    assert!(
        spans.iter().all(|(_, k)| *k != HighlightKind::Error),
        "{spans:?}"
    );
    let spans = highlight(&de, "1.5 + 2");
    assert!(
        spans
            .iter()
            .any(|(s, k)| *k == HighlightKind::Error && s.start == 0 && s.end == 3)
    );
}
