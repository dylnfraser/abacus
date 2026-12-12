//! Locale-aware numeric input (decimal commas).

use std::borrow::Cow;

use crate::AbacusError;
use crate::evaluation::tokenizer::tokens::Span;

/// How decimal numbers are written in input expressions.
///
/// Output is unaffected: results are always displayed with a `.` decimal point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum DecimalSeparator {
    /// `1.5`, with `,` separating function arguments (`max(1.5, 2)`). The default.
    #[default]
    Period,
    /// German and most European conventions: `1,5`, with `.` grouping thousands (`1.234,5`).
    ///
    /// A `,` directly between two digits is a decimal comma, so function arguments are
    /// separated with `;` (`max(1,5; 2,5)`) or with a `,` followed by a space
    /// (`max(1,5, 2,5)`); `max(1,2)` is `max(1.2)`. A `.` is only accepted in complete
    /// three-digit thousands groups (`1.000`, `12.345,67`); any other `.` in a number (`1.5`)
    /// is an error rather than a guess.
    Comma,
}

/// Whether `b` can start or continue an identifier (non-ASCII bytes are treated as letters).
#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Rewrites decimal-comma input into the engine's standard syntax without changing its length,
/// so spans reported for the rewritten text point at the same characters of `expr`:
/// `1,5` -> `1.5`, `1.234,5` -> `01234.5` (each removed group dot becomes a leading zero), and
/// `;` -> `,`.
pub(crate) fn localize_input(
    expr: &str,
    separator: DecimalSeparator,
) -> Result<Cow<'_, str>, (AbacusError, Span)> {
    if separator == DecimalSeparator::Period
        || !expr.bytes().any(|b| matches!(b, b',' | b';' | b'.'))
    {
        return Ok(Cow::Borrowed(expr));
    }
    let bytes = expr.as_bytes();
    let mut out: Option<Vec<u8>> = None;
    let digit_at = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if is_word_byte(b) && !b.is_ascii_digit() {
            // Identifiers (`x1,5` keeps its comma) and base literals (`0x1F`) are left alone.
            while i < bytes.len() && is_word_byte(bytes[i]) {
                i += 1;
            }
            continue;
        }
        if b == b';' {
            out.get_or_insert_with(|| bytes.to_vec())[i] = b',';
            i += 1;
            continue;
        }
        if !(b.is_ascii_digit() || (b == b'.' && digit_at(i + 1))) {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i;
        while end < bytes.len()
            && (bytes[end].is_ascii_digit()
                || (matches!(bytes[end], b'.' | b',') && digit_at(end + 1)))
        {
            end += 1;
        }
        i = end;
        let run = &expr[start..end];
        if !run.contains(['.', ',']) {
            continue;
        }
        let span = Span::new(start, end);
        let (int, frac) = match run.split_once(',') {
            Some((_, frac)) if frac.contains(',') => {
                return Err((
                    AbacusError::InvalidNumber(format!(
                        "'{run}' has more than one decimal comma; separate arguments with ';'"
                    )),
                    span,
                ));
            }
            Some((int, frac)) => (int, Some(frac)),
            None => (run, None),
        };
        let mut groups = int.split('.');
        let first_ok = groups.next().is_some_and(|g| (1..=3).contains(&g.len()));
        let grouping_ok =
            first_ok && groups.all(|g| g.len() == 3) && frac.is_none_or(|f| !f.contains('.'));
        if !grouping_ok {
            return Err((
                AbacusError::InvalidNumber(format!(
                    "'{run}': with decimal commas, write decimals as 1,5 and group thousands as 1.000"
                )),
                span,
            ));
        }
        let dots = int.bytes().filter(|&b| b == b'.').count();
        let buf = out.get_or_insert_with(|| bytes.to_vec());
        let mut w = start;
        for _ in 0..dots {
            buf[w] = b'0';
            w += 1;
        }
        for d in int.bytes().filter(u8::is_ascii_digit) {
            buf[w] = d;
            w += 1;
        }
        if let Some(frac) = frac {
            buf[w] = b'.';
            w += 1;
            buf[w..w + frac.len()].copy_from_slice(frac.as_bytes());
        }
    }
    Ok(match out {
        // Only ASCII bytes were replaced by ASCII bytes, so the result is still UTF-8.
        Some(buf) => Cow::Owned(String::from_utf8(buf).expect("ASCII-for-ASCII replacement")),
        None => Cow::Borrowed(expr),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comma(s: &str) -> Result<String, AbacusError> {
        localize_input(s, DecimalSeparator::Comma)
            .map(Cow::into_owned)
            .map_err(|(e, _)| e)
    }

    #[test]
    fn rewrites_decimal_commas_preserving_length() {
        assert_eq!(comma("1,5 + 2,5").unwrap(), "1.5 + 2.5");
        assert_eq!(comma("1.234,5").unwrap(), "01234.5");
        assert_eq!(comma("1.234.567").unwrap(), "001234567");
        assert_eq!(comma("max(1,5; 2)").unwrap(), "max(1.5, 2)");
        assert_eq!(comma("max(1, 2)").unwrap(), "max(1, 2)");
        assert_eq!(comma("x1,5").unwrap(), "x1,5");
        assert_eq!(comma("2,5 m^2,5").unwrap(), "2.5 m^2.5");
        assert_eq!(comma("1,5e3").unwrap(), "1.5e3");
        for s in ["1,5 + 2,5", "1.234,5", "max(1,5; 2)"] {
            assert_eq!(comma(s).unwrap().len(), s.len());
        }
    }

    #[test]
    fn rejects_ambiguous_numbers() {
        for s in [
            "1.5",
            "1,5,2",
            "12.12.2026",
            ".5",
            "1.23",
            "1,5.000",
            "1.2345",
        ] {
            assert!(comma(s).is_err(), "{s}");
        }
        let (_, span) = localize_input("2 + 1.5", DecimalSeparator::Comma).unwrap_err();
        assert_eq!(span, Span::new(4, 7));
    }

    #[test]
    fn period_mode_is_untouched() {
        assert!(matches!(
            localize_input("1,5; 1.5", DecimalSeparator::Period),
            Ok(Cow::Borrowed(_))
        ));
    }
}
