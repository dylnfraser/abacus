//! Theme-agnostic syntax highlighting driven by the engine's own lexer.

use crate::{Abacus, Span, Token};

/// Semantic category of a highlighted byte range in an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    Number,
    Unit,
    Variable,
    Function,
    Keyword,
    Operator,
    Date,
    Error,
}

/// Highlighted byte ranges of `expr` (sorted, non-overlapping), from the engine's own reading
/// of it: a name is classified as a unit, variable or function exactly when the engine sees it so.
///
/// Uses a single lossy lex pass so partial or errored expressions still colour everything before
/// the error and mark the offending span as [`HighlightKind::Error`].
#[must_use]
pub fn highlight(calc: &Abacus, expr: &str) -> Vec<(Span, HighlightKind)> {
    // Decimal-comma input is rewritten without moving any byte, so spans of the rewritten text
    // are spans of `expr`.
    let (localized, bad_number) = match calc.localize(expr) {
        Ok(text) => (text, None),
        Err((_, span)) => (std::borrow::Cow::Borrowed(expr), Some(span)),
    };
    let (tokens, diagnostic) = calc.tokenize_lossy(&localized);
    let mut out = token_highlights(&localized, &tokens);
    if let Some(bad) = bad_number.or_else(|| diagnostic.and_then(|d| d.span())) {
        out.retain(|(span, _)| span.end <= bad.start || span.start >= bad.end);
        out.push((bad, HighlightKind::Error));
        out.sort_by_key(|(span, _)| span.start);
    }
    out
}

fn token_highlights(line: &str, tokens: &[(Token<'_>, Span)]) -> Vec<(Span, HighlightKind)> {
    let mut out: Vec<(Span, HighlightKind)> = Vec::new();
    for (token, span) in tokens {
        let span = *span;
        if span.start == span.end {
            continue; // an inserted implicit `*`
        }
        let text = span.text(line);
        let wordy = text.starts_with(char::is_alphabetic);
        let kind = match token {
            Token::Float(_) => HighlightKind::Number,
            // `5 km`, `$50`, `9 m^2`, `5eV`, `5 ft 3 in`: highlight numeric parts vs unit parts.
            Token::Val(_) => {
                highlight_val_span(&mut out, span, text);
                continue;
            }
            Token::Unit(_) => HighlightKind::Unit,
            Token::Ident(_) => HighlightKind::Variable,
            Token::Function(_) | Token::DotProperty(_) => HighlightKind::Function,
            // `sqrt` is a prefix operator; `mod`, `per` and `of` are infix ones.
            Token::UnaryOp(_) if wordy => HighlightKind::Function,
            Token::BinaryOp(_) if wordy => HighlightKind::Keyword,
            Token::UnaryOp(_) | Token::BinaryOp(_) => HighlightKind::Operator,
            Token::ConversionOp
            | Token::RelTimeOp(_)
            | Token::PercentChangeFrom
            | Token::PercentTag(_) => HighlightKind::Keyword,
            #[cfg(feature = "date")]
            Token::Date(_) => HighlightKind::Date,
            _ => HighlightKind::Operator,
        };
        out.push((span, kind));
    }
    out
}

/// Splits a compound `Token::Val` span (`5 km`, `$50`, `5eV`, `5 ft 3 in`, `9 m^2`) into
/// [`HighlightKind::Number`] and [`HighlightKind::Unit`] runs.
fn highlight_val_span(out: &mut Vec<(Span, HighlightKind)>, span: Span, text: &str) {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_number = false;
    let mut after_space = true;
    while i < text.len() {
        let Some(c) = text[i..].chars().next() else {
            break;
        };
        let clen = c.len_utf8();
        if c.is_whitespace() {
            in_number = false;
            after_space = true;
            i += clen;
            continue;
        }
        // Only treat `e`/`E` as part of scientific notation if followed by a digit or `[+-]<digit>`,
        // so `5eV` highlights `5` as Number and `eV` as Unit.
        let is_sci_e = in_number
            && matches!(c, 'e' | 'E')
            && match bytes.get(i + 1) {
                Some(b) if b.is_ascii_digit() => true,
                Some(b'+' | b'-') => bytes.get(i + 2).is_some_and(u8::is_ascii_digit),
                _ => false,
            };
        let is_sci_sign = in_number
            && matches!(c, '+' | '-')
            && i > 0
            && matches!(bytes[i - 1], b'e' | b'E')
            && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
        // A digit after whitespace (e.g. `5 ft 3 in`) or currency prefix (`$50`) starts a number;
        // a digit attached to a unit (`m^2`, `ft2`) stays Unit.
        let starts_number = c.is_ascii_digit()
            && (after_space
                || (i > 0 && !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'^'));
        let numeric = is_sci_e
            || is_sci_sign
            || (in_number && (c.is_ascii_digit() || c == '.'))
            || starts_number
            || (c == '.' && after_space && bytes.get(i + 1).is_some_and(u8::is_ascii_digit));

        let kind = if numeric {
            in_number = true;
            HighlightKind::Number
        } else {
            in_number = false;
            HighlightKind::Unit
        };
        after_space = false;

        let at = span.start + i;
        let end = at + clen;
        match out.last_mut() {
            Some((s, last)) if *last == kind && s.end == at => s.end = end,
            _ => out.push((Span::new(at, end), kind)),
        }
        i += clen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlighted(calc: &Abacus, expr: &str) -> Vec<(String, HighlightKind)> {
        highlight(calc, expr)
            .into_iter()
            .map(|(span, kind)| (span.text(expr).to_string(), kind))
            .collect()
    }

    #[test]
    fn highlights_numbers_functions_variables_and_errors() {
        use HighlightKind::*;
        let calc = Abacus::standard().with_variable("x", 4.0);
        assert_eq!(
            highlighted(&calc, "2 * sqrt(x) + foo"),
            [
                ("2".into(), Number),
                ("*".into(), Operator),
                ("sqrt".into(), Function),
                ("(".into(), Operator),
                ("x".into(), Variable),
                (")".into(), Operator),
                ("+".into(), Operator),
                ("foo".into(), Error),
            ]
        );
    }

    #[cfg(feature = "units")]
    #[test]
    fn highlights_units_conversions_and_compound_values() {
        use HighlightKind::*;
        let mut calc = Abacus::standard();
        assert_eq!(
            highlighted(&calc, "2 sqrt(9 m^2) in ft"),
            [
                ("2".into(), Number),
                ("sqrt".into(), Function),
                ("(".into(), Operator),
                ("9".into(), Number),
                ("m^2".into(), Unit),
                (")".into(), Operator),
                ("in".into(), Keyword),
                ("ft".into(), Unit),
            ]
        );
        // `5eV` is 5 electronvolts, not scientific notation.
        #[cfg(feature = "scientific-units")]
        assert_eq!(
            highlighted(&calc, "5eV"),
            [("5".into(), Number), ("eV".into(), Unit)]
        );
        // `h` is the hour until a variable shadows it.
        assert_eq!(highlighted(&calc, "h")[0].1, Unit);
        calc.set_variable("h", 2.0);
        assert_eq!(highlighted(&calc, "h")[0].1, Variable);
    }

    #[cfg(feature = "date")]
    #[test]
    fn highlights_dates() {
        let calc = Abacus::standard();
        assert_eq!(
            highlighted(&calc, "2026-01-15"),
            [("2026-01-15".into(), HighlightKind::Date)]
        );
    }
}
