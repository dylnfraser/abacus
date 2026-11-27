//! Highlighting driven by the engine's own reading of the line, plus bracket matching.

use abacus::{Abacus, Span, Token};

use crate::assigned_name;
use crate::theme::{RESET, Style, paint};

/// Whether `trimmed` is one of the bare-word command aliases accepted by the REPL.
fn is_bare_command(trimmed: &str) -> bool {
    matches!(
        trimmed,
        "help" | ".help" | "?" | "clear" | ".clear" | "exit" | "quit" | ".exit" | ".quit"
    )
}

/// Styled byte ranges of `line` (sorted, non-overlapping), from the engine's own reading of
/// it: a name is coloured as a unit, variable or function exactly when the engine sees it so.
pub fn styles(calc: &Abacus, line: &str) -> Vec<(Span, Style)> {
    // Continuation lines are read as one; a space is the same length as the newline.
    if line.contains('\n') {
        return styles(calc, &line.replace('\n', " "));
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with(':') {
        let start = line.len() - trimmed.len();
        let end = start + trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        return vec![(Span::new(start, end), Style::Command)];
    }
    if is_bare_command(trimmed.trim_end()) {
        let start = line.len() - trimmed.len();
        let end = start + trimmed.trim_end().len();
        return vec![(Span::new(start, end), Style::Command)];
    }
    if let Some(name) = assigned_name(line) {
        let start = name.as_ptr() as usize - line.as_ptr() as usize;
        let eq = line.find('=').expect("assignment");
        let rhs = &line[eq + 1..];
        let mut out = vec![
            (Span::new(start, start + name.len()), Style::Variable),
            (Span::new(eq, eq + 1), Style::Operator),
        ];
        // RHS is an expression (not a nested assignment like `x = y = 5`).
        let shift =
            |(s, style): (Span, Style)| (Span::new(s.start + eq + 1, s.end + eq + 1), style);
        out.extend(styles_expr(calc, rhs).into_iter().map(shift));
        return out;
    }
    styles_expr(calc, line)
}

/// Styles an expression (without command or top-level assignment handling).
fn styles_expr(calc: &Abacus, expr: &str) -> Vec<(Span, Style)> {
    match calc.tokenize_spanned(expr) {
        Ok(tokens) => token_styles(expr, &tokens),
        Err(diagnostic) => {
            // Colour what was read before the problem, and mark the problem itself.
            let Some(bad) = diagnostic.span() else {
                return Vec::new();
            };
            let prefix = expr.get(..bad.start).unwrap_or("");
            let mut out = calc
                .tokenize_spanned(prefix)
                .map(|tokens| token_styles(expr, &tokens))
                .unwrap_or_default();
            out.push((bad, Style::Error));
            out
        }
    }
}

fn token_styles(line: &str, tokens: &[(Token<'_>, Span)]) -> Vec<(Span, Style)> {
    let mut out: Vec<(Span, Style)> = Vec::new();
    for (token, span) in tokens {
        let span = *span;
        if span.start == span.end {
            continue; // an inserted implicit `*`
        }
        let text = span.text(line);
        let wordy = text.starts_with(char::is_alphabetic);
        let style = match token {
            Token::Float(_) => Style::Number,
            // `5 km`, `$50`, `9 m^2`, `5eV`, `5 ft 3 in`: highlight numeric parts vs unit parts.
            Token::Val(_) => {
                style_val_span(&mut out, span, text);
                continue;
            }
            Token::Unit(_) => Style::Unit,
            Token::Ident(_) => Style::Variable,
            Token::Function(_) | Token::DotProperty(_) => Style::Function,
            // `sqrt` is a prefix operator; `mod`, `per` and `of` are infix ones.
            Token::UnaryOp(_) if wordy => Style::Function,
            Token::BinaryOp(_) if wordy => Style::Keyword,
            Token::UnaryOp(_) | Token::BinaryOp(_) => Style::Operator,
            Token::ConversionOp
            | Token::RelTimeOp(_)
            | Token::PercentChangeFrom
            | Token::PercentTag(_) => Style::Keyword,
            Token::Date(_) => Style::Date,
            _ => Style::Operator,
        };
        out.push((span, style));
    }
    out
}

/// Splits a compound `Token::Val` span (`5 km`, `$50`, `5eV`, `5 ft 3 in`, `9 m^2`) into
/// `Style::Number` and `Style::Unit` runs.
fn style_val_span(out: &mut Vec<(Span, Style)>, span: Span, text: &str) {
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
        // so `5eV` colours `5` as Number and `eV` as Unit.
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

        let style = if numeric {
            in_number = true;
            Style::Number
        } else {
            in_number = false;
            Style::Unit
        };
        after_space = false;

        let at = span.start + i;
        let end = at + clen;
        match out.last_mut() {
            Some((s, last)) if *last == style && s.end == at => s.end = end,
            _ => out.push((Span::new(at, end), style)),
        }
        i += clen;
    }
}

// Brackets

fn closer(open: u8) -> u8 {
    match open {
        b'(' => b')',
        _ => b']',
    }
}

/// Whether byte `b` is a bracket character tracked by matching (`(`, `)`, `[`, `]`).
#[inline]
pub fn is_bracket_byte(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'[' | b']')
}

/// Every bracket in `line` outside quoted hash strings, with the offset of its partner if any.
fn bracket_pairs(line: &str) -> Vec<(usize, Option<usize>)> {
    let bytes = line.as_bytes();
    let mut out: Vec<(usize, Option<usize>)> = Vec::new();
    // Indices into `out` of the brackets still open.
    let mut open: Vec<usize> = Vec::new();
    let mut quoted = false;
    for (at, &byte) in bytes.iter().enumerate() {
        match byte {
            // `"` after a digit is the inch mark (`5"`), not a quoted string delimiter.
            b'"' if quoted || at == 0 || !bytes[at - 1].is_ascii_digit() => quoted = !quoted,
            _ if quoted => {}
            b'(' | b'[' => {
                open.push(out.len());
                out.push((at, None));
            }
            b')' | b']' => {
                let partner = open
                    .last()
                    .copied()
                    .filter(|&i| closer(bytes[out[i].0]) == byte);
                if let Some(i) = partner {
                    open.pop();
                    out[i].1 = Some(at);
                    out.push((at, Some(out[i].0)));
                } else {
                    out.push((at, None));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether `line` has a bracket that is opened but not yet closed, so input should continue
/// on the next line.
pub fn unclosed(line: &str) -> bool {
    let pairs = bracket_pairs(line);
    pairs.iter().any(|&(at, partner)| {
        partner.is_none() && matches!(line.as_bytes()[at], b'(' | b'[')
    })
}

/// The bracket just before or under byte `pos`, and its partner: both marked as a pair, or
/// the bracket alone marked as an error when it has none.
fn bracket_marks(line: &str, pos: usize) -> Vec<(usize, Style)> {
    let bytes = line.as_bytes();
    let touches_bracket = pos
        .checked_sub(1)
        .and_then(|p| bytes.get(p))
        .is_some_and(|&b| is_bracket_byte(b))
        || bytes.get(pos).is_some_and(|&b| is_bracket_byte(b));
    if !touches_bracket {
        return Vec::new();
    }
    let pairs = bracket_pairs(line);
    let at = |p: usize| pairs.iter().find(|(at, _)| *at == p).copied();
    let found = pos.checked_sub(1).and_then(at).or_else(|| at(pos));
    match found {
        Some((at, Some(partner))) => vec![(at, Style::Bracket), (partner, Style::Bracket)],
        Some((at, None)) => vec![(at, Style::Error)],
        None => Vec::new(),
    }
}

/// `spans` with each one-byte `mark` cut out of whatever span covered it.
fn overlay(mut spans: Vec<(Span, Style)>, marks: &[(usize, Style)]) -> Vec<(Span, Style)> {
    if marks.is_empty() {
        return spans;
    }
    for &(at, style) in marks {
        let mut out = Vec::with_capacity(spans.len() + 2);
        for (span, existing) in spans {
            if span.end <= at || span.start > at {
                out.push((span, existing));
                continue;
            }
            if span.start < at {
                out.push((Span::new(span.start, at), existing));
            }
            if span.end > at + 1 {
                out.push((Span::new(at + 1, span.end), existing));
            }
        }
        out.push((Span::new(at, at + 1), style));
        out.sort_by_key(|(span, _)| span.start);
        spans = out;
    }
    spans
}

/// Renders `line` with ANSI colours from precomputed `spans` and optional bracket matching at `cursor`.
pub fn render_highlighted(
    line: &str,
    spans: &[(Span, Style)],
    cursor: Option<usize>,
) -> String {
    let marks = cursor.map(|pos| bracket_marks(line, pos)).unwrap_or_default();
    let owned_spans;
    let effective: &[(Span, Style)] = if marks.is_empty() {
        spans
    } else {
        owned_spans = overlay(spans.to_vec(), &marks);
        &owned_spans
    };
    let mut out = String::with_capacity(line.len() * 2);
    let mut at = 0;
    for &(span, style) in effective {
        let (Some(gap), Some(text)) = (line.get(at..span.start), line.get(span.start..span.end))
        else {
            continue;
        };
        out.push_str(gap);
        out.push_str(style.ansi());
        out.push_str(text);
        out.push_str(RESET);
        at = span.end;
    }
    out.push_str(line.get(at..).unwrap_or(""));
    out
}

/// `line` with ANSI colours; with the cursor at byte `cursor`, the bracket there and its
/// partner stand out.
pub fn highlight(calc: &Abacus, line: &str, cursor: Option<usize>) -> String {
    let spans = styles(calc, line);
    render_highlighted(line, &spans, cursor)
}

/// A result in colour: highlighted as the engine reads it if it reads as an expression (`45.9 ft`,
/// `3.33`), otherwise just emphasised. With `group`, numbers get thousands separators.
pub fn paint_result(calc: &Abacus, shown: &str, group: bool) -> String {
    let regroup = |text: &str| {
        if group {
            group_digits(text)
        } else {
            text.to_string()
        }
    };
    let Ok(tokens) = calc.tokenize_spanned(shown) else {
        return paint(true, Style::Strong, &regroup(shown));
    };
    let spans = token_styles(shown, &tokens);
    let mut out = String::with_capacity(shown.len() * 2);
    let mut at = 0;
    for (span, style) in spans {
        let (Some(gap), Some(text)) = (shown.get(at..span.start), shown.get(span.start..span.end))
        else {
            continue;
        };
        out.push_str(gap);
        // In formatted results, an identifier that also names a unit (shadowed by a user
        // variable like `m = 5`) is still a unit symbol.
        let effective_style = if style == Style::Variable && calc.units().contains(text) {
            Style::Unit
        } else {
            style
        };
        if effective_style == Style::Number {
            out.push_str(&paint(true, effective_style, &regroup(text)));
        } else {
            out.push_str(&paint(true, effective_style, text));
        }
        at = span.end;
    }
    out.push_str(shown.get(at..).unwrap_or(""));
    out
}

/// `text` with thousands separators in the whole part of each number of four or more digits
/// (`12345.678` → `12,345.678`), leaving fractions, exponents and digits within names alone.
pub fn group_digits(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            // Preserve UTF-8 characters intact.
            let ch = text[i..].chars().next().expect("valid utf-8 boundary");
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let prev = text[..start].chars().next_back();
        let before_prev = prev.and_then(|p| text[..start - p.len_utf8()].chars().next_back());
        // `..` is a range separator (`1234..5678`), not a decimal point.
        let after_decimal = prev == Some('.') && before_prev != Some('.');
        let continues_something = after_decimal
            || prev.is_some_and(|c| c == '^' || c == '_' || c.is_alphanumeric());
        let exponent =
            matches!(prev, Some('-' | '+')) && matches!(before_prev, Some('e' | 'E' | '^'));
        let run = &bytes[start..i];
        let should_group = run.len() >= 4 && !continues_something && !exponent;
        for (k, &digit) in run.iter().enumerate() {
            let left = run.len() - k;
            if should_group && k > 0 && left.is_multiple_of(3) {
                out.push(',');
            }
            out.push(char::from(digit));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn styled(calc: &Abacus, line: &str) -> Vec<(String, Style)> {
        styles(calc, line)
            .into_iter()
            .map(|(span, style)| (span.text(line).to_string(), style))
            .collect()
    }

    #[test]
    fn highlighting_follows_the_engine() {
        use Style::*;
        let mut calc = Abacus::standard();
        let s = |calc: &Abacus, line| styled(calc, line);
        assert_eq!(
            s(&calc, "2 sqrt(9 m^2) in ft"),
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
        // `h` is the hour until a variable shadows it.
        assert_eq!(s(&calc, "h")[0].1, Unit);
        calc.set_variable("h", 2.0);
        assert_eq!(s(&calc, "h")[0].1, Variable);
        // Unknown names are marked; what came before is still coloured.
        assert_eq!(
            s(&calc, "1 + foo"),
            [
                ("1".into(), Number),
                ("+".into(), Operator),
                ("foo".into(), Error)
            ]
        );
        assert_eq!(
            s(&calc, "x = 5 kg"),
            [
                ("x".into(), Variable),
                ("=".into(), Operator),
                ("5".into(), Number),
                ("kg".into(), Unit),
            ]
        );
        assert_eq!(s(&calc, ":set angle deg"), [(":set".into(), Command)]);
        assert_eq!(s(&calc, "help"), [("help".into(), Command)]);
        // `5eV` is 5 electronvolts, not scientific notation.
        assert_eq!(s(&calc, "5eV"), [("5".into(), Number), ("eV".into(), Unit)]);
        // Continuation lines are read together.
        assert_eq!(s(&calc, "max(1,\n2)").last().map(|x| x.1), Some(Operator));
        // Highlighting never changes the text.
        let line = "$50 + €20 in USD after 3 days ago, é (";
        for cursor in [None, Some(0), Some(line.len())] {
            assert_eq!(strip(&highlight(&calc, line, cursor)), line);
        }
    }

    #[test]
    fn brackets_pair_up() {
        let line = "max(2, (3 + 4)) * [1";
        assert_eq!(
            bracket_marks(line, 4),
            [(3, Style::Bracket), (14, Style::Bracket)]
        );
        // Just after a closing bracket counts, as when it has just been typed.
        assert_eq!(
            bracket_marks(line, 14),
            [(13, Style::Bracket), (7, Style::Bracket)]
        );
        assert_eq!(bracket_marks(line, 19), [(18, Style::Error)]);
        assert_eq!(bracket_marks(line, 10), []);
        assert_eq!(bracket_marks("(]", 2), [(1, Style::Error)]);
        // Brackets in strings do not count, while `5"` is inches and does not start a string.
        assert_eq!(
            bracket_marks("sha256(\")\")", 7),
            [(6, Style::Bracket), (10, Style::Bracket)]
        );
        assert_eq!(
            bracket_marks("5\" + (2 + 3)", 6),
            [(5, Style::Bracket), (11, Style::Bracket)]
        );
        assert!(unclosed("sum(1, 2,"));
        assert!(unclosed("[1, (2"));
        assert!(!unclosed("sum(1, 2)"));
        assert!(!unclosed("1)"));
        assert!(!unclosed("sha256(\"(\")"));
        // The marked bracket is cut out of its span, leaving the text intact.
        let calc = Abacus::standard();
        let shown = highlight(&calc, "sqrt(9)", Some(5));
        assert!(
            shown.contains(&format!("{}(", Style::Bracket.ansi())),
            "{shown:?}"
        );
        assert_eq!(strip(&shown), "sqrt(9)");
    }

    #[test]
    fn results_are_coloured_with_their_grouping() {
        let calc = Abacus::standard();
        let shown = paint_result(&calc, "12345.5 ft", true);
        assert_eq!(strip(&shown), "12,345.5 ft");
        assert!(
            shown.contains(&format!("{}12,345.5", Style::Number.ansi())),
            "{shown:?}"
        );
        assert_eq!(
            strip(&paint_result(&calc, "12345.5 ft", false)),
            "12345.5 ft"
        );
    }

    #[test]
    fn digits_group_in_whole_parts_only() {
        for (text, want) in [
            ("1234", "1,234"),
            ("123", "123"),
            ("-1234567.891011", "-1,234,567.891011"),
            ("$12345", "$12,345"),
            ("1.5e10", "1.5e10"),
            ("2.5e-10000", "2.5e-10000"),
            ("1234..5678", "1,234..5,678"),
            ("1000 m^-1000", "1,000 m^-1000"),
            ("1 hour, 30 minutes", "1 hour, 30 minutes"),
            ("12345 m^2 and 3 kg", "12,345 m^2 and 3 kg"),
        ] {
            assert_eq!(group_digits(text), want, "{text}");
        }
    }
}
