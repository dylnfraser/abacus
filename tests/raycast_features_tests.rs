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

#[test]
fn lenient_as_you_type_evaluation() {
    let calc = Abacus::standard();
    assert_eq!(
        calc.eval_lenient("what is 15% of $84?")
            .unwrap()
            .to_display(),
        "$12.60"
    );
    assert_eq!(
        calc.eval_lenient("1,250,000 * 1.08").unwrap().to_display(),
        "1350000"
    );
    assert_eq!(calc.eval_lenient("50 + 20 +").unwrap().to_display(), "70");
    assert_eq!(calc.eval_lenient("sqrt(144").unwrap().to_display(), "12");
    assert_eq!(
        calc.eval_lenient("100 km in").unwrap().to_display(),
        "100 km"
    );
    assert_eq!(
        calc.eval_lenient("mean(1, 250, 500)").unwrap().to_display(),
        "250.33333333333334"
    );
}

#[test]
fn thousands_separator_and_zero_alloc_eval_into() {
    let calc = Abacus::standard().with_thousands_separator(true);
    let mut buf = String::with_capacity(64);
    calc.eval_into("1234567.89", &mut buf).unwrap();
    assert_eq!(buf, "1,234,567.89");

    buf.clear();
    calc.eval_into("$12345.67", &mut buf).unwrap();
    assert_eq!(buf, "$12,345.67");

    buf.clear();
    calc.eval_into("10000 m", &mut buf).unwrap();
    assert_eq!(buf, "10,000 m");
}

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

#[test]
fn editor_highlight_and_completions() {
    let calc = Abacus::standard();
    let spans = highlight(&calc, "100 km in badunit");
    assert!(spans.iter().any(|(_, k)| *k == HighlightKind::Number));
    assert!(spans.iter().any(|(_, k)| *k == HighlightKind::Unit));
    assert!(spans.iter().any(|(_, k)| *k == HighlightKind::Keyword));
    assert!(spans.iter().any(|(_, k)| *k == HighlightKind::Error));

    let line = "100 km in m";
    let (start, items) = completions(&calc, line, line.len());
    assert_eq!(&line[start..], "m");
    assert!(
        items
            .iter()
            .any(|c| c.name == "mi" && c.kind == CompletionKind::Unit)
    );
    assert!(
        !items.iter().any(|c| c.name == "min" || c.name == "ms"),
        "time units should not appear for length conversion"
    );
}
