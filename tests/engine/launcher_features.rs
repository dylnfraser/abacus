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
