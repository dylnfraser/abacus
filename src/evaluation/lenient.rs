//! Lenient "as-you-type" expression normalization and evaluation for live calculators.

use std::borrow::Cow;

use crate::{Abacus, Diagnostic, EvalResult};

/// Leading conversational fillers stripped case-insensitively when followed by whitespace.
/// Ordered longest-first so multi-word and longer prefixes match before shorter ones.
const LEADING_FILLERS: &[&str] = &[
    "how much is",
    "how many",
    "calculate",
    "compute",
    "convert",
    "what is",
    "what's",
    "whats",
    "calc",
    "find",
];

/// Trailing keywords stripped case-insensitively when preceded by whitespace or start of input.
///
/// `of` is not one of them: dropping it changes the meaning of what came before rather than
/// just ignoring an unfinished tail (`$50 + 20% of` would become `$50 + 20%` = `$60`, while
/// `$50 + 20% of $30` is `$56`), so an expression ending in `of` stays an error.
const TRAILING_KEYWORDS: &[&str] = &["from", "per", "and", "mod", "in", "to", "as", "or"];

/// Maximum number of incomplete trailing tokens trimmed in Step 4.
const MAX_TRIM_ITERATIONS: usize = 4;

/// Evaluates `expr` leniently, tolerating conversational phrasing, thousands separators,
/// unclosed delimiters, and incomplete trailing operators or keywords.
///
/// If all recovery attempts fail, returns the [`Diagnostic`] from evaluating the normalized
/// expression so error spans refer to the user's input.
pub(crate) fn eval_lenient_detailed(calc: &Abacus, expr: &str) -> Result<EvalResult, Diagnostic> {
    let normalized = normalize(
        expr,
        calc.decimal_separator() == crate::DecimalSeparator::Period,
    );

    // Step 2: Direct evaluation of the normalized expression.
    let first_err = match calc.eval_detailed(&normalized) {
        Ok(res) => return Ok(res),
        Err(err) => err,
    };

    // Step 3: Auto-close unclosed `(` and `[` delimiters.
    if let Some(closed) = auto_close_delimiters(&normalized)
        && let Ok(res) = calc.eval_detailed(&closed)
    {
        return Ok(res);
    }

    // Step 4: Progressively trim incomplete trailing tokens and retry (with auto-closing).
    let mut current: &str = &normalized;
    for _ in 0..MAX_TRIM_ITERATIONS {
        let Some(trimmed) = trim_trailing_token(current) else {
            break;
        };
        if trimmed.is_empty() {
            break;
        }
        current = trimmed;
        if let Some(closed) = auto_close_delimiters(current) {
            if let Ok(res) = calc.eval_detailed(&closed) {
                return Ok(res);
            }
        } else if let Ok(res) = calc.eval_detailed(current) {
            return Ok(res);
        }
    }

    // Step 5: All attempts failed; report the original diagnostic from Step 2.
    Err(first_err)
}

/// Normalizes an input expression without allocating when no characters need to be removed
/// from the interior of the string.
/// With decimal commas (`thousands_commas` false) a `,` between digits is a decimal comma, so it
/// is never stripped as a thousands separator.
fn normalize(expr: &str, thousands_commas: bool) -> Cow<'_, str> {
    let mut s = expr.trim();

    // Strip leading conversational filler (case-insensitive, word boundary), repeating if chained.
    loop {
        let mut stripped = false;
        for &prefix in LEADING_FILLERS {
            if let Some(rest) = strip_ascii_prefix_ws(s, prefix) {
                s = rest;
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    // Strip trailing `?`, `=`, and trailing whitespace.
    s = s.trim_end_matches(|c: char| c.is_whitespace() || c == '?' || c == '=');

    // Strip thousands separators outside `(...)` and `[...]`.
    if thousands_commas {
        strip_thousands_separators(s)
    } else {
        Cow::Borrowed(s)
    }
}

/// If `s` starts with ASCII `prefix` (case-insensitive) followed by at least one whitespace
/// character, returns the remainder with leading whitespace trimmed.
fn strip_ascii_prefix_ws<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let bytes = s.as_bytes();
    let pbytes = prefix.as_bytes();
    if bytes.len() <= pbytes.len() || !bytes[..pbytes.len()].eq_ignore_ascii_case(pbytes) {
        return None;
    }
    // `pbytes` is pure ASCII and matched `bytes[..pbytes.len()]`, so `pbytes.len()` is a valid
    // UTF-8 char boundary.
    let rest = &s[pbytes.len()..];
    if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

/// Removes `,` thousands separators at paren/bracket depth 0 when immediately preceded by an
/// ASCII digit and immediately followed by exactly 3 ASCII digits (not followed by a 4th digit).
/// Commas inside `(...)` or `[...]` are always preserved.
fn strip_thousands_separators(s: &str) -> Cow<'_, str> {
    let bytes = s.as_bytes();
    if !bytes.contains(&b',') {
        return Cow::Borrowed(s);
    }

    let mut depth: usize = 0;
    let mut out: Option<String> = None;
    let mut last_copied = 0;

    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 && is_thousands_comma(bytes, i) => {
                let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
                buf.push_str(&s[last_copied..i]);
                last_copied = i + 1;
            }
            _ => {}
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last_copied..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(s),
    }
}

/// Returns `true` if `bytes[i]` is a `,` immediately preceded by an ASCII digit and immediately
/// followed by exactly 3 ASCII digits (not followed by a 4th ASCII digit).
#[inline]
fn is_thousands_comma(bytes: &[u8], i: usize) -> bool {
    i > 0
        && bytes[i - 1].is_ascii_digit()
        && i + 3 < bytes.len()
        && bytes[i + 1].is_ascii_digit()
        && bytes[i + 2].is_ascii_digit()
        && bytes[i + 3].is_ascii_digit()
        && (i + 4 == bytes.len() || !bytes[i + 4].is_ascii_digit())
}

/// Appends matching `)` / `]` for any unclosed `(` / `[` in `s`, ignoring unbalanced closers.
/// Returns `None` if there are no unclosed delimiters.
fn auto_close_delimiters(s: &str) -> Option<String> {
    let mut stack: Vec<u8> = Vec::new();
    for b in s.bytes() {
        match b {
            b'(' => stack.push(b')'),
            b'[' => stack.push(b']'),
            b')' if stack.last() == Some(&b')') => {
                stack.pop();
            }
            b']' if stack.last() == Some(&b']') => {
                stack.pop();
            }
            _ => {}
        }
    }

    if stack.is_empty() {
        return None;
    }

    let mut closed = String::with_capacity(s.len() + stack.len());
    closed.push_str(s);
    for closer in stack.into_iter().rev() {
        closed.push(char::from(closer));
    }
    Some(closed)
}

/// Trims a single incomplete trailing operator, punctuation mark, or keyword from `s`.
/// Returns `None` if `s` does not end with a trimmable token.
fn trim_trailing_token(s: &str) -> Option<&str> {
    let s = s.trim_end();
    if s.is_empty() {
        return None;
    }

    let bytes = s.as_bytes();
    if let Some(&last) = bytes.last()
        && matches!(
            last,
            b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b',' | b';' | b'(' | b'['
        )
    {
        return Some(s[..s.len() - 1].trim_end());
    }

    for &kw in TRAILING_KEYWORDS {
        let kbytes = kw.as_bytes();
        if bytes.len() >= kbytes.len()
            && bytes[bytes.len() - kbytes.len()..].eq_ignore_ascii_case(kbytes)
        {
            let before = &s[..s.len() - kbytes.len()];
            if before.is_empty() || before.ends_with(char::is_whitespace) {
                return Some(before.trim_end());
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_is_zero_alloc_when_unchanged() {
        assert!(matches!(normalize("2 + 2", true), Cow::Borrowed("2 + 2")));
        assert!(matches!(
            normalize("  what is 2 + 2?  ", true),
            Cow::Borrowed("2 + 2")
        ));
        assert!(matches!(
            normalize("mean(1, 250, 500)", true),
            Cow::Borrowed("mean(1, 250, 500)")
        ));
    }

    #[test]
    fn normalize_strips_chained_fillers_and_trailing_punctuation() {
        assert_eq!(normalize("What is 15% of $84?", true), "15% of $84");
        assert_eq!(normalize("calculate what's 50 + 20 =", true), "50 + 20");
        assert_eq!(normalize("CONVERT 100 usd to eur?", true), "100 usd to eur");
        assert_eq!(normalize("how much is 10 + 5?", true), "10 + 5");
        assert_eq!(
            normalize("how many 100 km in miles", true),
            "100 km in miles"
        );
        assert_eq!(normalize("find 2 + 2 = ", true), "2 + 2");
        assert_eq!(normalize("calc 3 * 4", true), "3 * 4");
        assert_eq!(normalize("compute 9 ^ 2", true), "9 ^ 2");
        assert_eq!(normalize("whats 1 + 1", true), "1 + 1");
        // Word boundary: must not strip prefix from longer identifiers.
        assert_eq!(normalize("calculator", true), "calculator");
    }

    #[test]
    fn normalize_strips_thousands_only_outside_delimiters() {
        assert_eq!(normalize("1,250,000 * 1.08", true), "1250000 * 1.08");
        assert_eq!(normalize("$1,250.50 + $300", true), "$1250.50 + $300");
        // Inside parens or brackets, commas are preserved.
        assert_eq!(normalize("mean(1, 250, 500)", true), "mean(1, 250, 500)");
        assert_eq!(normalize("mean(1,250,500)", true), "mean(1,250,500)");
        assert_eq!(normalize("[1,250,500]", true), "[1,250,500]");
        // Not exactly 3 digits after comma -> preserved.
        assert_eq!(normalize("1,2500", true), "1,2500");
        assert_eq!(normalize("1,25", true), "1,25");
        // Mixed: outside stripped, inside preserved.
        assert_eq!(
            normalize("1,000 + mean(1,250,500)", true),
            "1000 + mean(1,250,500)"
        );
    }

    #[test]
    fn lenient_trailing_operators() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "50 + 20 +")
                .unwrap()
                .to_display(),
            "70"
        );
        assert_eq!(
            eval_lenient_detailed(&calc, "50 + (").unwrap().to_display(),
            "50"
        );
    }

    #[test]
    #[cfg(all(feature = "units", feature = "currencies"))]
    fn lenient_currency_and_percent_examples() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "$120 *").unwrap().to_display(),
            "$120"
        );
        assert_eq!(
            eval_lenient_detailed(&calc, "what is 15% of $84?")
                .unwrap()
                .to_display(),
            "$12.60"
        );
        assert_eq!(
            eval_lenient_detailed(&calc, "$1,250.50 + $300")
                .unwrap()
                .to_display(),
            "$1550.50"
        );
    }

    #[test]
    fn lenient_unclosed_delimiters() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "sqrt(144")
                .unwrap()
                .to_display(),
            "12"
        );
        assert_eq!(
            eval_lenient_detailed(&calc, "(2 + 3 * (4 + 1")
                .unwrap()
                .to_display(),
            "17"
        );
    }

    #[test]
    #[cfg(feature = "stats")]
    fn lenient_stats_and_thousands_preservation() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "mean(1, 2, 3")
                .unwrap()
                .to_display(),
            "2"
        );
        assert_eq!(
            eval_lenient_detailed(&calc, "mean(1, 2, ")
                .unwrap()
                .to_display(),
            "1.5"
        );
        // Verify mean(1, 250, 500) is NOT corrupted by thousands stripping:
        // (1 + 250 + 500) / 3 = 751 / 3 = 250.333... (NOT 1250500).
        let res = eval_lenient_detailed(&calc, "mean(1, 250, 500)").unwrap();
        let val = res.as_scalar().unwrap().canonical;
        assert!((val - 751.0 / 3.0).abs() < 1e-9, "got {val}");
        // Also without spaces after commas inside parens:
        let res_no_space = eval_lenient_detailed(&calc, "mean(1,250,500)").unwrap();
        let val_no_space = res_no_space.as_scalar().unwrap().canonical;
        assert!(
            (val_no_space - 751.0 / 3.0).abs() < 1e-9,
            "got {val_no_space}"
        );
    }

    #[test]
    #[cfg(feature = "units")]
    fn lenient_trailing_conversion_keyword() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "100 km in")
                .unwrap()
                .to_display(),
            "100 km"
        );
    }

    #[test]
    fn lenient_thousands_separator_eval() {
        let calc = Abacus::standard();
        assert_eq!(
            eval_lenient_detailed(&calc, "1,250,000 * 1.08")
                .unwrap()
                .to_display(),
            "1350000"
        );
    }

    #[test]
    fn lenient_returns_original_diagnostic_on_total_failure() {
        let calc = Abacus::standard();
        let err = eval_lenient_detailed(&calc, "unknown_xyz +").unwrap_err();
        assert_eq!(err.source(), "unknown_xyz +");
    }
}
