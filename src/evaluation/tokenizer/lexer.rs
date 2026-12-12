#[cfg(feature = "date")]
use crate::evaluation::tokenizer::date_literal::{
    DateLexOptions, could_start_date_phrase, try_parse_date_literal_with_anchor,
};
use crate::{
    AbacusError, UnitRegistry,
    evaluation::tokenizer::{
        implicit::resolve_tokens,
        number::parse_number_token,
        registry::token_registry::{MatchedOpKind, TokenRegistry, is_word_char},
        tokens::{Span, Token},
    },
};

const CONVERSION_KEYWORDS: [&str; 2] = ["as", "to"];

/// Whether `sym` is a number-base conversion target (`255 in hex`, `0xff in dec`).
#[inline]
fn is_radix_target(sym: &str) -> bool {
    sym.eq_ignore_ascii_case("hex")
        || sym.eq_ignore_ascii_case("hexadecimal")
        || sym.eq_ignore_ascii_case("bin")
        || sym.eq_ignore_ascii_case("binary")
        || sym.eq_ignore_ascii_case("oct")
        || sym.eq_ignore_ascii_case("octal")
        || sym.eq_ignore_ascii_case("dec")
        || sym.eq_ignore_ascii_case("decimal")
}

/// Matches a relative time keyword at the start of `remaining`, without allocating.
#[inline]
fn match_rel_time_op(remaining: &str) -> Option<(&'static str, usize)> {
    let b = remaining.as_bytes();
    let len = b.len();
    let is_boundary =
        |idx: usize| idx == len || !(b[idx].is_ascii_alphanumeric() || b[idx] == b'_');

    if len >= 5 && b[..5].eq_ignore_ascii_case(b"after") && is_boundary(5) {
        return Some(("after", 5));
    }
    #[cfg(feature = "date")]
    {
        if len >= 8 && b[..8].eq_ignore_ascii_case(b"from now") && is_boundary(8) {
            return Some(("from_now", 8));
        }
        if len >= 4 && b[..4].eq_ignore_ascii_case(b"from") {
            let rest = remaining[4..].trim_start();
            let ws_len = remaining[4..].len() - rest.len();
            if ws_len > 0
                && rest.len() >= 3
                && rest.as_bytes()[..3].eq_ignore_ascii_case(b"now")
                && (rest.len() == 3
                    || !(rest.as_bytes()[3].is_ascii_alphanumeric() || rest.as_bytes()[3] == b'_'))
            {
                return Some(("from_now", 4 + ws_len + 3));
            }
        }
        if len >= 3 && b[..3].eq_ignore_ascii_case(b"ago") && is_boundary(3) {
            return Some(("ago", 3));
        }
        if len >= 6 && b[..6].eq_ignore_ascii_case(b"before") && is_boundary(6) {
            return Some(("before", 6));
        }
        if len >= 5 && b[..5].eq_ignore_ascii_case(b"until") && is_boundary(5) {
            return Some(("until", 5));
        }
        if len >= 4 && b[..4].eq_ignore_ascii_case(b"till") && is_boundary(4) {
            return Some(("until", 4));
        }
    }
    None
}

/// Case-insensitive ASCII prefix test that only inspects `prefix.len()` bytes of `s`.
#[inline]
fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Whether `rest` doesn't continue an identifier (end of input or a non-word character).
#[inline]
fn at_word_boundary(rest: &str) -> bool {
    rest.chars()
        .next()
        .is_none_or(|nc| !nc.is_alphanumeric() && nc != '_')
}

/// Matches `phrase` case-insensitively at the start of `remaining`, followed by a word boundary.
#[inline]
fn match_phrase(remaining: &str, phrase: &str) -> bool {
    starts_with_ci(remaining, phrase)
        && remaining.is_char_boundary(phrase.len())
        && at_word_boundary(&remaining[phrase.len()..])
}

#[inline]
fn match_percent_change_from(remaining: &str) -> Option<usize> {
    const PREFIXES: &[&str] = &[
        "% change from",
        "% difference from",
        "percent change from",
        "percent difference from",
        "percentage change from",
        "percentage difference from",
    ];
    PREFIXES
        .iter()
        .find(|p| match_phrase(remaining, p))
        .map(|p| p.len())
}

#[inline]
fn match_conversational_binary_op(remaining: &str) -> Option<(&'static str, usize)> {
    const OPS: &[(&str, &str)] = &[
        ("more than", "more than"),
        ("less than", "less than"),
        ("out of", "/"),
    ];
    OPS.iter()
        .find(|(phrase, _)| match_phrase(remaining, phrase))
        .map(|&(phrase, alias)| (alias, phrase.len()))
}

#[inline]
fn match_percent_tag(remaining: &str) -> Option<(&'static str, usize)> {
    const TAGS: &[&str] = &["tip", "tax", "vat", "gst", "fee", "discount", "markup"];
    TAGS.iter()
        .find(|tag| match_phrase(remaining, tag))
        .map(|&tag| (tag, tag.len()))
}

/// The leading word of `s` (alphanumeric or `_`).
#[inline]
fn leading_word(s: &str) -> &str {
    let len = s
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(s.len());
    &s[..len]
}

/// The byte length of a timezone offset literal (`+05:30`, `-0400`, `+5:30`) at the start of `s`,
/// validated purely on bytes with zero allocations.
#[inline]
fn match_tz_offset_literal(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if !matches!(b.first(), Some(b'+' | b'-')) {
        return None;
    }
    let len = 1 + b[1..]
        .iter()
        .take(6)
        .take_while(|c| c.is_ascii_digit() || **c == b':')
        .count();
    if s[len..].starts_with(|c: char| c.is_alphanumeric() || c == '.') {
        return None;
    }
    let body = &b[1..len];
    let (hh, mm) = if let Some(colon) = body.iter().position(|&c| c == b':') {
        let h_slice = &body[..colon];
        let m_slice = &body[colon + 1..];
        if !(1..=2).contains(&h_slice.len()) || m_slice.len() != 2 {
            return None;
        }
        if !h_slice.iter().all(u8::is_ascii_digit) || !m_slice.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let h = h_slice.iter().fold(0u8, |acc, &d| acc * 10 + (d - b'0'));
        let m = (m_slice[0] - b'0') * 10 + (m_slice[1] - b'0');
        (h, m)
    } else if body.len() == 4 && body.iter().all(u8::is_ascii_digit) {
        let h = (body[0] - b'0') * 10 + (body[1] - b'0');
        let m = (body[2] - b'0') * 10 + (body[3] - b'0');
        (h, m)
    } else {
        return None;
    };
    if hh > 14 || mm > 59 || (hh == 14 && mm > 0) {
        return None;
    }
    Some(len)
}

/// Whether a `%` followed by `rest` is the modulo operator rather than the percent unit. It is
/// modulo only when an operand follows (`10 % 3`, `10%(3)`) and the next word is not `of`
/// (`50% of 200`). A signed operand counts only after a space
/// (`5 % -3` is modulo; `10% - 3` and `10%-3` are a percentage minus 3).
#[inline]
pub(crate) fn percent_is_modulo(rest: &str) -> bool {
    let after = rest.trim_start();
    if match_phrase(after, "of") {
        return false;
    }
    let starts_operand = |s: &str| {
        let mut it = s.chars();
        match it.next() {
            Some(c) if c.is_ascii_digit() || c == '(' => true,
            Some('.') => it.next().is_some_and(|c| c.is_ascii_digit()),
            _ => false,
        }
    };
    if starts_operand(after) {
        return true;
    }
    rest.starts_with(char::is_whitespace)
        && after.strip_prefix(['-', '+']).is_some_and(starts_operand)
}

/// Extended modulo check for a standalone `%` operator (not glued to a number): also treats
/// `% <var>`, `% <const>`, or `% <func>(...)` as modulo (`10 % x`, `x % y`, `10 % pi`,
/// `10 % abs(-3)`) while leaving percent phrases (`50 % of 200`, `20 % off`, `18 % tip`) as
/// percentages.
fn percent_is_modulo_with_idents(
    rest: &str,
    mut is_var: impl FnMut(&str) -> bool,
    token_registry: &TokenRegistry,
) -> bool {
    if percent_is_modulo(rest) {
        return true;
    }
    let after = rest.trim_start();
    let candidate = if rest.starts_with(char::is_whitespace) {
        after.strip_prefix(['-', '+']).unwrap_or(after)
    } else {
        after
    };
    let word = leading_word(candidate);
    if word.is_empty() || word.as_bytes()[0].is_ascii_digit() {
        return false;
    }
    // Percent-consuming keywords always keep `%` as the percent unit.
    let mut lower_buf = [0u8; 10];
    if word.len() <= lower_buf.len() {
        for (dst, src) in lower_buf.iter_mut().zip(word.as_bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        if let Ok(low) = std::str::from_utf8(&lower_buf[..word.len()])
            && matches!(
                low,
                "of" | "off"
                    | "tip"
                    | "tax"
                    | "vat"
                    | "gst"
                    | "fee"
                    | "discount"
                    | "markup"
                    | "in"
                    | "to"
                    | "as"
                    | "per"
                    | "more"
                    | "less"
                    | "out"
                    | "ago"
                    | "from"
                    | "before"
                    | "after"
                    | "until"
                    | "till"
            )
        {
            return false;
        }
    }
    if is_standard_constant(word) || is_var(word) {
        return true;
    }
    let tail = candidate[word.len()..].trim_start();
    tail.starts_with('(') && token_registry.function_operators.contains_key(word)
}

/// Whether `tok` ends an operand (so a following operator is infix/postfix).
#[inline]
fn is_operand_token(tok: Option<&Token<'_>>) -> bool {
    match tok {
        Some(
            Token::Float(_)
            | Token::Val(_)
            | Token::Unit(_)
            | Token::Ident(_)
            | Token::CloseParen
            | Token::CloseBracket,
        ) => true,
        #[cfg(feature = "date")]
        Some(Token::Date(_)) => true,
        _ => false,
    }
}

/// Resolves the English indefinite articles `a` / `an` in conversational input:
/// - `5 usd a second`, `60 miles an hour` -> `/` (rate),
/// - `a thousand`, `a meter`, `an hour`, `as a % of` -> the number `1`.
///
/// Capital `A` is the ampere and is only read as `1` before a number-scale word
/// (`A million dollars`). Returns `None` when `sym` should be lexed as a regular unit
/// (`3 a` = 3 ares, `10 V / A`).
fn resolve_indefinite_article<'a>(
    sym: &str,
    rest_after: &str,
    prev: Option<&Token<'a>>,
    unit_registry: &UnitRegistry,
) -> Option<Token<'a>> {
    let is_cap_a = sym == "A";
    if !is_cap_a && sym != "a" && !sym.eq_ignore_ascii_case("an") {
        return None;
    }
    let rest = rest_after.trim_start();
    let next_word = leading_word(rest);
    let next_is_scale =
        crate::evaluation::tokenizer::implicit::number_scale_factor(next_word).is_some();
    if is_cap_a {
        return next_is_scale.then_some(Token::Float(1.0));
    }
    let next_is_unit = (!next_word.is_empty()
        && !next_is_scale
        && next_word != "in"
        && !CONVERSION_KEYWORDS.contains(&next_word)
        && unit_registry.contains(next_word))
        || (could_start_multi_word_unit(rest)
            && matches_multi_word_unit(rest, unit_registry).is_some());
    let prev_is_quantity = matches!(prev, Some(Token::Unit(_) | Token::Val(_) | Token::Float(_)));

    if prev_is_quantity && next_is_unit {
        Some(Token::BinaryOp("/"))
    } else if !prev_is_quantity && (next_is_scale || next_is_unit || rest.starts_with('%')) {
        Some(Token::Float(1.0))
    } else {
        None
    }
}

/// Whether `sym` is a standard mathematical constant.
#[inline]
pub(crate) fn is_standard_constant(sym: &str) -> bool {
    crate::evaluation::tokenizer::registry::constants::is_standard_constant(sym)
}

/// `str::strip_prefix` for the short operator patterns: compares bytes inline and stops at the
/// first mismatch (usually the second byte), avoiding an out-of-line `memcmp` per candidate.
#[inline]
fn strip_prefix_inline<'s>(s: &'s str, pattern: &str) -> Option<&'s str> {
    let (sb, pb) = (s.as_bytes(), pattern.as_bytes());
    if sb.len() < pb.len() || !sb.iter().zip(pb).all(|(a, b)| a == b) {
        return None;
    }
    // `pattern` is a whole `str` matching a prefix of `s`, so this is a char boundary.
    Some(&s[pb.len()..])
}

#[derive(Clone, Copy)]
enum OpMap {
    Func,
    Binary,
    Unary,
}

/// Which of the registry's operator maps an identifier is registered in, looked up once.
/// Plain words are answered from the operator index's word table (the same keys, hashed with
/// the fast hasher); anything else falls back to the public maps.
struct RegisteredOps<'r> {
    sym: &'r str,
    token_registry: &'r TokenRegistry,
    /// `Some` when `sym` is a plain word (then this is its complete list of kinds).
    word_kinds: Option<&'r [MatchedOpKind]>,
}

impl<'r> RegisteredOps<'r> {
    fn lookup(
        op_index: &'r crate::evaluation::tokenizer::registry::token_registry::OperatorIndex,
        token_registry: &'r TokenRegistry,
        sym: &'r str,
        cached: Option<&'r [MatchedOpKind]>,
    ) -> Self {
        let word_kinds =
            crate::evaluation::tokenizer::registry::token_registry::is_word_pattern(sym)
                .then(|| cached.unwrap_or_else(|| op_index.word_kinds(sym)));
        Self {
            sym,
            token_registry,
            word_kinds,
        }
    }

    /// The emitted name/alias if `sym` is registered in `map`.
    fn find(&self, map: OpMap) -> Option<&'static str> {
        if let Some(kinds) = self.word_kinds {
            return kinds.iter().find_map(|kind| match (map, *kind) {
                (OpMap::Func, MatchedOpKind::Func(name))
                | (OpMap::Binary, MatchedOpKind::Binary(name))
                | (OpMap::Unary, MatchedOpKind::Unary(name)) => Some(name),
                _ => None,
            });
        }
        let reg = self.token_registry;
        match map {
            OpMap::Func => reg.function_operators.get(self.sym).map(|op| op.name),
            OpMap::Binary => reg.binary_operators.get(self.sym).map(|op| op.alias),
            OpMap::Unary => reg.unary_operators.get(self.sym).map(|op| op.alias),
        }
    }
}

/// Applies the context rules for an operator `pattern` found at the start of the input, with
/// `rest` the text after it and `prev` the last emitted token. Returns `false` when this
/// candidate must be skipped in favour of a shorter one (or none).
fn accept_operator_candidate(
    pattern: &str,
    kind: MatchedOpKind,
    rest: &str,
    prev: Option<&Token<'_>>,
    unit_registry: &UnitRegistry,
    token_registry: &TokenRegistry,
    is_var: impl FnMut(&str) -> bool,
) -> bool {
    let next_char = rest.chars().next();
    let last_char = pattern.chars().last();
    match kind {
        MatchedOpKind::Binary(_) => {
            if pattern == "%"
                && (!is_operand_token(prev)
                    || !percent_is_modulo_with_idents(rest, is_var, token_registry))
            {
                return false;
            }
            !(last_char.is_some_and(|lc| lc.is_alphanumeric() || lc == '_')
                && next_char.is_some_and(is_word_char))
        }
        MatchedOpKind::Unary(op_alias) => {
            // `++`/`--` directly after an operand are only postfix increment /
            // decrement at the end of a (sub)expression; otherwise `3--2` and
            // `2++3` are a binary operator followed by a unary sign.
            if matches!(op_alias, "++" | "--")
                && is_operand_token(prev)
                && !rest
                    .trim_start()
                    .chars()
                    .next()
                    .is_none_or(|nc| matches!(nc, ')' | ']' | ','))
            {
                return false;
            }
            !(last_char.is_some_and(|lc| lc.is_alphanumeric() || lc == '_')
                && next_char.is_some_and(is_word_char))
        }
        MatchedOpKind::Func(_) => {
            // Check `!starts_with('(')` first so every `sin(x)` call skips `unit_registry.contains`.
            if !rest.trim_start().starts_with('(') && unit_registry.contains(pattern) {
                return false;
            }
            !(last_char.is_some_and(|lc| lc.is_alphanumeric() || lc == '_' || lc == '-')
                && next_char.is_some_and(|nc| is_word_char(nc) || nc == '-'))
        }
    }
}

/// Cheap pre-filter for [`crate::registry::units::MULTI_WORD_UNITS`]: gates on the 10 valid
/// ASCII first letters before scanning word length for a following `' '` or `'$'`.
#[inline]
fn could_start_multi_word_unit(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(&first) = b.first() else {
        return false;
    };
    if !matches!(
        first.to_ascii_lowercase(),
        b'i' | b'p' | b'b' | b'w' | b'f' | b'm' | b's' | b'u' | b'l' | b'r'
    ) {
        return false;
    }
    let word_len = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    matches!(b.get(word_len), Some(b' ' | b'$'))
}

#[inline]
fn matches_multi_word_unit(rest: &str, unit_registry: &UnitRegistry) -> Option<&'static str> {
    let first = *rest.as_bytes().first()?;
    for &unit_name in crate::registry::units::MULTI_WORD_UNITS {
        let name = unit_name.as_bytes();
        if rest.len() >= name.len()
            && name[0].eq_ignore_ascii_case(&first)
            && rest.as_bytes()[..name.len()].eq_ignore_ascii_case(name)
        {
            // Names ending in a symbol ("R$") may be glued to a number ("R$5").
            let needs_boundary = name[name.len() - 1].is_ascii_alphanumeric();
            if (!needs_boundary || at_word_boundary(&rest[name.len()..]))
                && unit_registry.contains(unit_name)
            {
                return Some(unit_name);
            }
        }
    }
    None
}

/// Whether the digit run at the start of `s` may begin a date or time literal
/// (`07-08-2026`, `2026-08-07`, `15:30`, `3pm`, `3 PM`, `16th May`, `16 May 2010`, `4th of july`).
/// Tightly rejects arithmetic like `1m+1m`, `1e5`, `1-1-1`, and `10/2` in O(1) without touching
/// the clock or date/time parsers.
#[cfg(feature = "date")]
#[inline]
fn is_numeric_date_candidate(s: &str) -> bool {
    let bytes = s.as_bytes();
    let d_len = bytes
        .iter()
        .take(5)
        .take_while(|b| b.is_ascii_digit())
        .count();
    if d_len == 0 || d_len > 4 {
        return false;
    }
    match bytes.get(d_len).copied() {
        // Time literal: `9:30`, `15:00`
        Some(b':') => d_len <= 2,
        // Numeric date: `YYYY-M-D` / `D-M-YYYY` (or `/` separator)
        Some(sep @ (b'-' | b'/')) => {
            if d_len == 3 {
                return false;
            }
            let p1 = d_len + 1;
            let d2 = bytes[p1..]
                .iter()
                .take(3)
                .take_while(|b| b.is_ascii_digit())
                .count();
            if !(1..=2).contains(&d2) || bytes.get(p1 + d2) != Some(&sep) {
                return false;
            }
            let p2 = p1 + d2 + 1;
            let d3 = bytes[p2..]
                .iter()
                .take(5)
                .take_while(|b| b.is_ascii_digit())
                .count();
            if d_len == 4 {
                (1..=2).contains(&d3)
            } else {
                d3 == 4
            }
        }
        // `3 PM`, `16 May`, `16 of May`
        Some(b' ' | b'\t') if d_len <= 2 => {
            let next = s[d_len..].trim_start();
            crate::evaluation::tokenizer::date_literal::strip_word_prefix(next, "am")
                .or_else(|| {
                    crate::evaluation::tokenizer::date_literal::strip_word_prefix(next, "pm")
                })
                .is_some()
                || crate::evaluation::tokenizer::date_literal::parse_month(next).is_some()
                || crate::evaluation::tokenizer::date_literal::strip_word_prefix(next, "of")
                    .is_some()
        }
        // `3pm`, `12am`, `16th May`, `4th of july`, `1st monday of ...`
        Some(b) if d_len <= 2 && b.is_ascii_alphabetic() => {
            let rest = &s[d_len..];
            match b.to_ascii_lowercase() {
                b'a' => crate::evaluation::tokenizer::date_literal::strip_word_prefix(rest, "am")
                    .is_some(),
                b'p' => crate::evaluation::tokenizer::date_literal::strip_word_prefix(rest, "pm")
                    .is_some(),
                b's' | b'n' | b'r' | b't' => {
                    rest.len() >= 3
                        && matches!(
                            &rest.as_bytes()[..2],
                            b"st"
                                | b"ST"
                                | b"St"
                                | b"sT"
                                | b"nd"
                                | b"ND"
                                | b"Nd"
                                | b"nD"
                                | b"rd"
                                | b"RD"
                                | b"Rd"
                                | b"rD"
                                | b"th"
                                | b"TH"
                                | b"Th"
                                | b"tH"
                        )
                        && rest.as_bytes()[2].is_ascii_whitespace()
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Lexer settings (see [`lex`]).
#[derive(Clone, Copy)]
pub(crate) struct LexOptions<'o> {
    pub implicit_multiplication: bool,
    pub number_scales: bool,
    #[cfg(feature = "date")]
    pub anchor_date: Option<&'o crate::Date>,
    #[cfg(feature = "date")]
    pub lazy_now: Option<(
        &'o std::cell::OnceCell<crate::Date>,
        Option<&'o crate::units::date::TimeZone>,
    )>,
    #[cfg(feature = "date")]
    pub date_month_first: bool,
    #[cfg(not(feature = "date"))]
    pub _marker: std::marker::PhantomData<&'o ()>,
}

/// Tokens with the byte span of the source each one came from (`spans[i]` is `tokens[i]`'s).
#[derive(Default, Clone)]
pub(crate) struct Lexed<'a> {
    pub tokens: Vec<Token<'a>>,
    pub spans: Vec<Span>,
}

/// Core single-pass lexing loop shared by [`lex`] and [`lex_lossy`].
fn lex_raw<'a>(
    buffers: Lexed<'a>,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&std::collections::HashMap<String, crate::units::eval_result::EvalResult>>,
    input_text: &'a str,
    options: LexOptions<'_>,
    variable_lookups: Option<&mut Vec<(&'a str, bool)>>,
) -> (Lexed<'a>, bool, Option<(AbacusError, Span)>) {
    let capacity = (input_text.len() / 2).clamp(8, 128);
    let Lexed {
        mut tokens,
        mut spans,
    } = buffers;
    debug_assert!(tokens.is_empty() && spans.is_empty());
    tokens.reserve(capacity);
    spans.reserve(capacity);
    let mut lexer = Lexer {
        pos: 0,
        rest: input_text,
        tokens,
        spans,
        in_conversion_target: false,
        in_percent_change: false,
        token_registry,
        unit_registry,
        op_index: token_registry.operator_index(),
        variables,
        options,
        word_lookup: None,
        lookups: variable_lookups,
    };
    let mut needs_resolve = false;
    let mut err = None;
    while let Some(&first_byte) = lexer.rest.as_bytes().first() {
        if first_byte.is_ascii_whitespace() {
            lexer.advance(1);
            continue;
        }
        let c = if first_byte < 128 {
            char::from(first_byte)
        } else {
            let Some(ch) = lexer.peek_char() else {
                break;
            };
            if ch.is_whitespace() {
                lexer.advance(ch.len_utf8());
                continue;
            }
            ch
        };
        let start = lexer.pos;
        match lexer.next_token(c) {
            Ok((token, len)) => {
                lexer.advance(len);
                if !needs_resolve && let Some(prev) = lexer.tokens.last() {
                    needs_resolve =
                        pair_needs_resolve(prev, &token, options.implicit_multiplication);
                }
                lexer.tokens.push(token);
                lexer.spans.push(Span::new(start, lexer.pos));
            }
            Err(error) => {
                // Point at the word (or character) being lexed.
                let rest = &input_text[start..];
                let word = rest
                    .find(|ch: char| !is_word_char(ch))
                    .unwrap_or(rest.len())
                    .max(c.len_utf8());
                err = Some((error, Span::new(start, start + word)));
                break;
            }
        }
    }

    let Lexer { tokens, spans, .. } = lexer;
    (Lexed { tokens, spans }, needs_resolve, err)
}

/// Tokenizes `input_text`, recording the span of every token. Errors carry the span of the
/// input being lexed when they occurred.
///
/// When `variable_lookups` is given, every name whose reading depended on whether it is a
/// variable is appended to it, with the answer, so a caller can tell later whether the same
/// input would still be read the same way.
///
/// The tokens are written into `buffers`, which should be empty (reusing their allocations).
pub(crate) fn lex<'a>(
    buffers: Lexed<'a>,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&std::collections::HashMap<String, crate::units::eval_result::EvalResult>>,
    input_text: &'a str,
    options: LexOptions<'_>,
    variable_lookups: Option<&mut Vec<(&'a str, bool)>>,
) -> Result<Lexed<'a>, (AbacusError, Span)> {
    let (lexed, needs_resolve, err) = lex_raw(
        buffers,
        token_registry,
        unit_registry,
        variables,
        input_text,
        options,
        variable_lookups,
    );
    if let Some(err) = err {
        return Err(err);
    }
    if !needs_resolve {
        return Ok(lexed);
    }
    resolve_tokens(
        lexed,
        unit_registry,
        token_registry,
        options.implicit_multiplication,
        options.number_scales,
    )
}

/// Single-pass lossy tokenizer: like [`lex`], but if lexing fails partway through, returns the
/// already-lexed (and resolved, if possible) prefix alongside the first error and its span.
pub(crate) fn lex_lossy<'a>(
    buffers: Lexed<'a>,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&std::collections::HashMap<String, crate::units::eval_result::EvalResult>>,
    input_text: &'a str,
    options: LexOptions<'_>,
) -> (Lexed<'a>, Option<(AbacusError, Span)>) {
    let (lexed, needs_resolve, err) = lex_raw(
        buffers,
        token_registry,
        unit_registry,
        variables,
        input_text,
        options,
        None,
    );
    if !needs_resolve {
        return (lexed, err);
    }
    let fallback = lexed.clone();
    match resolve_tokens(
        lexed,
        unit_registry,
        token_registry,
        options.implicit_multiplication,
        options.number_scales,
    ) {
        Ok(resolved) => (resolved, err),
        Err(resolve_err) => (fallback, err.or(Some(resolve_err))),
    }
}

/// Conservative check for whether an adjacent `(prev, curr)` token pair requires `resolve_tokens`
/// (unit folding, prefix currency, compound measurement, adjacent-number rejection, or implicit
/// multiplication). Returns `false` for clean operator-separated expressions (`1+1`, `sin(x)`,
/// `mean(1, 2, 3)`), letting `lex()` skip both passes of `resolve_tokens` entirely.
#[inline(always)]
fn pair_needs_resolve(prev: &Token<'_>, curr: &Token<'_>, implicit_mul: bool) -> bool {
    let prev_operand = matches!(
        prev,
        Token::Val(_)
            | Token::Float(_)
            | Token::Unit(_)
            | Token::Ident(_)
            | Token::CloseParen
            | Token::CloseBracket
    );
    if !prev_operand {
        return false;
    }
    match curr {
        Token::Float(_) | Token::Val(_) | Token::Unit(_) => true,
        Token::Ident(_)
        | Token::OpenParen
        | Token::OpenBracket
        | Token::Function(_)
        | Token::UnaryOp(_) => implicit_mul,
        _ => false,
    }
}

/// Lexer state: a byte cursor into the input and the tokens produced so far.
struct Lexer<'a, 'r> {
    pos: usize,
    /// `input[pos..]`, kept alongside `pos` because every lexing rule reads it.
    rest: &'a str,
    tokens: Vec<Token<'a>>,
    spans: Vec<Span>,
    /// True while lexing the target of an `in`/`to`/`as` conversion, where unit names take
    /// precedence over variables of the same name.
    in_conversion_target: bool,
    /// True after `% change from` until its matching `to`, so `to` there does not enter
    /// `in_conversion_target` mode.
    in_percent_change: bool,
    token_registry: &'r TokenRegistry,
    unit_registry: &'r UnitRegistry,
    op_index: &'r crate::evaluation::tokenizer::registry::token_registry::OperatorIndex,
    variables: Option<&'r std::collections::HashMap<String, crate::units::eval_result::EvalResult>>,
    options: LexOptions<'r>,
    /// The operator kinds of the plain word at byte `.0` (of length `.1`), as looked up by
    /// [`Lexer::registered_operator`], so [`Lexer::classify_word`] needn't hash it again.
    word_lookup: Option<(usize, usize, &'r [MatchedOpKind])>,
    /// Optional sink for names looked up as variables (see [`lex`]).
    lookups: Option<&'r mut Vec<(&'a str, bool)>>,
}

/// A lexing rule's result: the token and how many bytes of input it consumed.
type Lexeme<'a> = (Token<'a>, usize);

impl<'a> Lexer<'a, '_> {
    #[inline]
    fn rest(&self) -> &'a str {
        self.rest
    }

    /// Moves the cursor `len` bytes forward.
    #[inline]
    fn advance(&mut self, len: usize) {
        self.pos += len;
        self.rest = &self.rest[len..];
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn last(&self) -> Option<&Token<'a>> {
        self.tokens.last()
    }

    /// Whether `name` is a variable, which then takes precedence over a unit of that name.
    fn is_variable(&mut self, name: &'a str) -> bool {
        let found = self.variables.is_some_and(|v| v.contains_key(name));
        if let Some(out) = self.lookups.as_deref_mut() {
            out.push((name, found));
        }
        found
    }

    /// Lexes one token starting with `c` at the cursor. Rules are tried in this order, and the
    /// first that matches wins; the order is what resolves overlaps (a date literal before a
    /// number, a phrase like `% change from` before `%`, an operator word before a unit):
    ///
    /// 1. date and time literals            7. relative time (`ago`, `from now`, `until`)
    /// 2. timezone offsets after a date     8. multi-word units (`fl oz`, `business days`)
    /// 3. `% change from` and friends       9. `..` and `.property`
    /// 4. percentage tags (`18% tip`)      10. registered operators and functions
    /// 5. `off` (`20% off $120`)           11. numbers, currency symbols, `%`, words
    /// 6. `more than`, `less than`, `out of`
    ///
    /// Punctuation (`( ) [ ] ,`) is checked first: none of these rules can match it.
    fn next_token(&mut self, c: char) -> Result<Lexeme<'a>, AbacusError> {
        let b = c as u32;
        // Fast-path ASCII jump table for the highest-frequency token starters:
        // punctuation, standard arithmetic operators, and plain digits.
        if b < 128 {
            let byte = b as u8;
            match byte {
                b'(' => return Ok((Token::OpenParen, 1)),
                b'[' => return Ok((Token::OpenBracket, 1)),
                b')' => {
                    self.in_conversion_target = false;
                    return Ok((Token::CloseParen, 1));
                }
                b']' => {
                    self.in_conversion_target = false;
                    return Ok((Token::CloseBracket, 1));
                }
                b',' => {
                    self.in_conversion_target = false;
                    return Ok((Token::Comma, 1));
                }
                b'*' if self.op_index.is_direct_binop(b'*') => {
                    return Ok((Token::BinaryOp("*"), 1));
                }
                b'/' if self.op_index.is_direct_binop(b'/') => {
                    return Ok((Token::BinaryOp("/"), 1));
                }
                b'^' if self.op_index.is_direct_binop(b'^') => {
                    return Ok((Token::BinaryOp("^"), 1));
                }
                b'+' | b'-' if self.op_index.is_direct_signed_binop(byte) => {
                    let next = self.rest.as_bytes().get(1).copied();
                    let may_be_tz = {
                        #[cfg(feature = "date")]
                        {
                            matches!(self.last(), Some(Token::Date(_) | Token::ConversionOp))
                                && next.is_some_and(|d| d.is_ascii_digit())
                        }
                        #[cfg(not(feature = "date"))]
                        {
                            false
                        }
                    };
                    if next != Some(byte) && !may_be_tz {
                        self.in_conversion_target = false;
                        let op = if byte == b'+' { "+" } else { "-" };
                        return Ok((Token::BinaryOp(op), 1));
                    }
                }
                b'0'..=b'9' => {
                    #[cfg(feature = "date")]
                    if let Some(lexeme) = self.date_literal(c)? {
                        return Ok(lexeme);
                    }
                    // Rare operators starting with a digit (e.g. `1-PropZTest`, `2-SampTTest`).
                    if self.op_index.may_start_symbolic(c)
                        && let Some(lexeme) = self.registered_operator(c)?
                    {
                        return Ok(lexeme);
                    }
                    return self.number();
                }
                b'.' => {
                    if let Some(lexeme) = self.dot(c)? {
                        return Ok(lexeme);
                    }
                    if self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
                        return self.number();
                    }
                    if let Some(lexeme) = self.registered_operator(c)? {
                        return Ok(lexeme);
                    }
                    return Err(AbacusError::UnexpectedCharacter('.'));
                }
                _ => {}
            }
        }

        macro_rules! try_rule {
            ($rule:ident) => {
                if let Some(lexeme) = self.$rule(c)? {
                    return Ok(lexeme);
                }
            };
        }
        #[cfg(feature = "date")]
        try_rule!(date_literal);
        #[cfg(feature = "date")]
        try_rule!(timezone_offset);
        #[cfg(feature = "date")]
        if self.in_conversion_target
            && let Some((_, len)) = crate::TimeZone::match_city_tz_prefix(self.rest())
        {
            return Ok((Token::Unit(&self.rest()[..len]), len));
        }
        try_rule!(percent_change);
        try_rule!(percent_tag);
        try_rule!(off);
        try_rule!(conversational_operator);
        try_rule!(relative_time);
        try_rule!(multi_word_unit);
        try_rule!(registered_operator);
        if crate::evaluation::tokenizer::implicit::is_currency_symbol(c) {
            let sym = &self.rest()[..c.len_utf8()];
            return if self.unit_registry.contains(sym) {
                Ok((Token::Unit(sym), sym.len()))
            } else {
                Err(AbacusError::UnknownUnit(sym.to_string()))
            };
        }
        // A bare `%` (percent unit) is always a single-character symbol so `20%of 50` works.
        if c == '%' {
            let sym = &self.rest()[..1];
            return if self.unit_registry.contains(sym) {
                Ok((Token::Unit(sym), 1))
            } else if let Some(op) = self.token_registry.binary_operators.get(sym) {
                Ok((Token::BinaryOp(op.alias), 1))
            } else {
                Err(AbacusError::UnknownUnit(sym.to_string()))
            };
        }
        if c.is_alphabetic() || matches!(c, '_' | '°' | 'Å' | 'Ω') {
            return self.word();
        }
        Err(AbacusError::UnexpectedCharacter(c))
    }

    /// `today`, `tomorrow`, `@2026-08-07@`, `07-08-2026`, `12:00`, `1:00 PM`, `3 PM`, `16 May`, ...
    #[cfg(feature = "date")]
    #[inline]
    fn date_literal(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        let rest = self.rest();
        let candidate = c == '@'
            || (c.is_ascii_digit() && is_numeric_date_candidate(rest))
            || (c.is_ascii_alphabetic() && could_start_date_phrase(rest));
        if !candidate {
            return Ok(None);
        }
        self.date_literal_slow(rest)
    }

    #[cfg(feature = "date")]
    #[cold]
    #[inline(never)]
    fn date_literal_slow(&self, rest: &'a str) -> Result<Option<Lexeme<'a>>, AbacusError> {
        let opts = DateLexOptions {
            anchor: self.options.anchor_date,
            lazy_now: self.options.lazy_now,
            month_first: self.options.date_month_first,
            after_quantity: matches!(self.last(), Some(Token::Float(_) | Token::Val(_))),
        };
        Ok(try_parse_date_literal_with_anchor(rest, opts)?
            .map(|(date, len)| (Token::Date(Box::new(date)), len)))
    }

    /// `+02:00`, `-04:00`, `+05:30`, only directly after a date/time or as a conversion
    /// target, so `10 -1:30` stays arithmetic.
    #[cfg(feature = "date")]
    #[inline]
    fn timezone_offset(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !matches!(c, '+' | '-')
            || !matches!(self.last(), Some(Token::Date(_) | Token::ConversionOp))
        {
            return Ok(None);
        }
        let rest = self.rest();
        Ok(match_tz_offset_literal(rest).map(|len| (Token::Unit(&rest[..len]), len)))
    }

    /// `% change from`, `percent change from`, ...
    #[inline]
    fn percent_change(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !matches!(c, '%' | 'p' | 'P') {
            return Ok(None);
        }
        if let Some(len) = match_percent_change_from(self.rest()) {
            self.in_percent_change = true;
            return Ok(Some((Token::PercentChangeFrom, len)));
        }
        Ok(None)
    }

    /// `18% tip`, `15% tax`, `20% discount`, `10% fee` (only right after a percentage).
    #[inline]
    fn percent_tag(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !c.is_ascii_alphabetic() {
            return Ok(None);
        }
        let after_percent = match self.last() {
            Some(Token::Unit(u)) => matches!(*u, "%" | "percent" | "pct"),
            Some(Token::Val(v)) => v.unit.is_percent(),
            _ => false,
        };
        if !after_percent {
            return Ok(None);
        }
        Ok(match_percent_tag(self.rest()).map(|(tag, len)| (Token::PercentTag(tag), len)))
    }

    /// `off`: an operator when an expression follows (`20% off $120`), else a percentage tag
    /// (`$100 - 20% off`). A variable named `off` shadows it when not after a percentage.
    #[inline]
    fn off(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        let rest = self.rest();
        if !matches!(c, 'o' | 'O') || !starts_with_ci(rest, "off") || !at_word_boundary(&rest[3..])
        {
            return Ok(None);
        }
        let after_percent = match self.last() {
            Some(Token::Unit(u)) => matches!(*u, "%" | "percent" | "pct"),
            Some(Token::Val(v)) => v.unit.is_percent(),
            _ => false,
        };
        if !after_percent && !self.in_conversion_target && self.is_variable(&rest[..3]) {
            return Ok(None);
        }
        let after = rest[3..].trim_start();
        let next_word = leading_word(after);
        let starts_expr = !after.is_empty()
            && !after.starts_with([')', ']', ',', '+', '*', '/', '^'])
            && !matches!(next_word, "in" | "to" | "as");
        let token = if starts_expr {
            Token::BinaryOp("off")
        } else {
            Token::PercentTag("off")
        };
        Ok(Some((token, 3)))
    }

    /// `more than`, `less than`, `out of`.
    #[inline]
    fn conversational_operator(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !matches!(c, 'm' | 'M' | 'l' | 'L' | 'o' | 'O') {
            return Ok(None);
        }
        Ok(match_conversational_binary_op(self.rest())
            .map(|(alias, len)| (Token::BinaryOp(alias), len)))
    }

    /// `ago`, `from now`, `before`, `after`, `until`, `till`.
    #[inline]
    fn relative_time(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !matches!(c, 'f' | 'F' | 'a' | 'A' | 'b' | 'B' | 'u' | 'U' | 't' | 'T') {
            return Ok(None);
        }
        Ok(match_rel_time_op(self.rest()).map(|(op, len)| (Token::RelTimeOp(op), len)))
    }

    /// Unit names containing a space or symbol (`business days`, `fl oz`, `long ton`, `R$`),
    /// listed in `registry::units::MULTI_WORD_UNITS`.
    #[inline]
    fn multi_word_unit(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        let rest = self.rest();
        if !c.is_ascii_alphabetic() || !could_start_multi_word_unit(rest) {
            return Ok(None);
        }
        Ok(matches_multi_word_unit(rest, self.unit_registry)
            .map(|unit_name| (Token::Unit(unit_name), unit_name.len())))
    }

    /// `..` (range) and `.property` (`.slope`, `.year`).
    #[inline]
    fn dot(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if c != '.' {
            return Ok(None);
        }
        let after = &self.rest()[1..];
        if after.starts_with('.') {
            return Ok(Some((Token::Range, 2)));
        }
        if after.starts_with(|n: char| n.is_alphabetic() || n == '_') {
            let len = after
                .find(|n: char| !n.is_alphanumeric() && n != '_')
                .unwrap_or(after.len());
            return Ok(Some((Token::DotProperty(&after[..len]), 1 + len)));
        }
        Ok(None)
    }

    /// Registered operators and functions, longest pattern first (`++` over `+`). Plain-word
    /// patterns can only match the whole leading word, so they are found with one map lookup;
    /// symbolic patterns are scanned, but only those longer than the leading word can match.
    fn registered_operator(&mut self, c: char) -> Result<Option<Lexeme<'a>>, AbacusError> {
        if !self.op_index.may_start_with(c) {
            return Ok(None);
        }
        let remaining = self.rest();
        let word_len = if is_word_char(c) {
            remaining
                .find(|ch: char| !is_word_char(ch))
                .unwrap_or(remaining.len())
        } else {
            0
        };
        let prev = self.last();
        let vars = self.variables;
        let mut best: Option<(&str, MatchedOpKind)> = None;
        for &kind in self.op_index.symbolic_candidates(c) {
            let pattern = kind.pattern();
            if pattern.len() <= word_len {
                // The first `word_len` bytes are all word characters, which a symbolic
                // pattern of that length or shorter cannot match.
                break;
            }
            if let Some(rest) = strip_prefix_inline(remaining, pattern)
                && accept_operator_candidate(
                    pattern,
                    kind,
                    rest,
                    prev,
                    self.unit_registry,
                    self.token_registry,
                    |name| vars.is_some_and(|v| v.contains_key(name)),
                )
            {
                best = Some((pattern, kind));
                break;
            }
        }
        if best.is_none() && word_len > 0 {
            let (word, rest) = remaining.split_at(word_len);
            let kinds = self.op_index.word_kinds(word);
            best = kinds
                .iter()
                .find(|&&kind| {
                    // Variables shadow dual unit/function names when not called (`min + 1`),
                    // so defer plain-word `Func` candidates to `classify_word` unless `(`.
                    if matches!(kind, MatchedOpKind::Func(_))
                        && !rest.trim_start().starts_with('(')
                        && !self.in_conversion_target
                        && vars.is_some_and(|v| v.contains_key(word))
                    {
                        return false;
                    }
                    accept_operator_candidate(
                        word,
                        kind,
                        rest,
                        prev,
                        self.unit_registry,
                        self.token_registry,
                        |name| vars.is_some_and(|v| v.contains_key(name)),
                    )
                })
                .map(|&kind| (word, kind));
            self.word_lookup = Some((self.pos, word_len, kinds));
        }
        Ok(best.map(|(pattern, kind)| {
            let token = match kind {
                MatchedOpKind::Binary(alias) => {
                    if matches!(alias, "+" | "-") {
                        self.in_conversion_target = false;
                    }
                    Token::BinaryOp(alias)
                }
                MatchedOpKind::Unary(alias) => Token::UnaryOp(alias),
                MatchedOpKind::Func(name) => Token::Function(name),
            };
            (token, pattern.len())
        }))
    }

    /// A number, with an unspaced unit or scale word folded in (`5km`, `3million`).
    fn number(&mut self) -> Result<Lexeme<'a>, AbacusError> {
        let (rest, units, scales) = (self.rest(), self.unit_registry, self.options.number_scales);
        // Conversion targets are units even if a variable shadows the name.
        let shadowing = !self.in_conversion_target;
        parse_number_token(
            rest,
            units,
            |name| shadowing && self.is_variable(name),
            scales,
        )
    }

    /// The length of the identifier at the cursor, including a single unit exponent (`m^2`,
    /// `s^-1`, `m^(1/3)`) when the base is a unit rather than a constant or variable.
    fn word_len(&mut self) -> usize {
        let rest = self.rest();
        let vars_shadow = !self.in_conversion_target;
        let mut end = 0;
        let mut iter = rest.char_indices().peekable();
        while let Some(&(idx, ch)) = iter.peek() {
            if ch.is_alphanumeric() || matches!(ch, '_' | '°' | 'Å' | 'Ω') {
                end = idx + ch.len_utf8();
                iter.next();
            } else {
                break;
            }
        }
        if let Some(&(caret_idx, '^')) = iter.peek() {
            let base = &rest[..end];
            if !base.is_empty()
                && !is_standard_constant(base)
                && !(vars_shadow && self.is_variable(base))
                && self.unit_registry.contains(base)
            {
                let after_caret = &rest[caret_idx + 1..];
                if after_caret.starts_with('(') {
                    if let Some(close) = after_caret.find(')') {
                        let exp_str = &after_caret[..=close];
                        if crate::units::unit::parse_exponent(exp_str).is_some() {
                            return caret_idx + 1 + close + 1;
                        }
                    }
                } else {
                    let rb = rest.as_bytes();
                    let mut look = caret_idx + 1;
                    if matches!(rb.get(look), Some(b'+' | b'-')) {
                        look += 1;
                    }
                    let digits_start = look;
                    let mut has_dot = false;
                    while let Some(&d) = rb.get(look) {
                        if d.is_ascii_digit() {
                            look += 1;
                        } else if d == b'.' && !has_dot && rb.get(look + 1) != Some(&b'.') {
                            has_dot = true;
                            look += 1;
                        } else {
                            break;
                        }
                    }
                    if look > digits_start {
                        return look;
                    }
                }
            }
        }
        end
    }

    /// An identifier: a conversion keyword, function, operator word, constant, variable or unit.
    fn word(&mut self) -> Result<Lexeme<'a>, AbacusError> {
        let len = self.word_len();
        let rest = self.rest();
        let sym = &rest[..len];
        let after = &rest[len..];
        let token = self.classify_word(sym, after)?;
        Ok((token, len))
    }

    fn classify_word(&mut self, sym: &'a str, after: &'a str) -> Result<Token<'a>, AbacusError> {
        if CONVERSION_KEYWORDS.contains(&sym) {
            // Unlike `in` (`in 3 days`), `to`/`as` never start a relative date: they need a
            // left-hand side to convert (`to days`, `as EST` on their own are errors).
            if !(sym == "to" && self.in_percent_change)
                && matches!(
                    self.last(),
                    None | Some(
                        Token::OpenParen
                            | Token::OpenBracket
                            | Token::Comma
                            | Token::BinaryOp(_)
                            | Token::ConversionOp
                    )
                )
            {
                return Err(AbacusError::UnexpectedToken(format!(
                    "'{sym}' needs a value to convert (e.g. '90 min {sym} h')"
                )));
            }
            if sym == "to" && self.in_percent_change {
                // `% change from A to B`: `B` is a normal expression, not a unit conversion target.
                self.in_percent_change = false;
            } else if sym == "as" && {
                let t = after.trim_start();
                t.starts_with('%')
                    || (starts_with_ci(t, "a")
                        && t.len() >= 2
                        && t.as_bytes()[1].is_ascii_whitespace()
                        && t[1..].trim_start().starts_with('%'))
            } {
                // `40 as % of 200` / `40 as a % of 200`: not a unit conversion target.
            } else {
                self.in_conversion_target = true;
            }
            return Ok(Token::ConversionOp);
        }
        if sym == "in" {
            return Ok(if self.in_is_unit(after) {
                Token::Unit(sym)
            } else {
                // Only enter conversion-target mode for infix conversions (`x in m`), not prefix
                // relative time (`in d days`).
                if is_operand_token(self.last()) {
                    self.in_conversion_target = true;
                }
                Token::ConversionOp
            });
        }
        // Fast path: unit powers (`m^2`, `s^-1`, `m^(1/3)`) are never registered word operators.
        if sym.contains('^') {
            self.unit_registry.unit(sym)?;
            return Ok(Token::Unit(sym));
        }
        let cached = self
            .word_lookup
            .filter(|&(pos, len, _)| pos == self.pos && len == sym.len())
            .map(|(_, _, kinds)| kinds)
            .or_else(|| {
                // No pattern starts with this character, so there is nothing to look up.
                let first = sym.chars().next()?;
                (!self.op_index.may_start_with(first)).then_some(&[][..])
            });
        let registered = RegisteredOps::lookup(self.op_index, self.token_registry, sym, cached);
        if let Some(name) = registered.find(OpMap::Func) {
            let followed_by_call = after.trim_start().starts_with('(');
            if followed_by_call {
                return Ok(Token::Function(name));
            }
            if !self.in_conversion_target && self.is_variable(sym) {
                return Ok(Token::Ident(sym));
            }
            if self.unit_registry.contains(sym) {
                return Ok(Token::Unit(sym));
            }
            return Ok(Token::Function(name));
        }
        if sym.eq_ignore_ascii_case("per") {
            return Ok(Token::BinaryOp("/"));
        }
        if let Some(alias) = registered.find(OpMap::Binary) {
            return Ok(Token::BinaryOp(alias));
        }
        if let Some(alias) = registered.find(OpMap::Unary) {
            return Ok(Token::UnaryOp(alias));
        }
        // `40 as a % of 200` always reads `a` as `1`, never the unit `a` (are).
        if sym == "a" && after.trim_start().starts_with('%') {
            return Ok(Token::Float(1.0));
        }
        if self.in_conversion_target && self.unit_registry.contains(sym) {
            // Conversion targets are units even if a variable shadows the name.
            return Ok(Token::Unit(sym));
        }
        if is_standard_constant(sym) || self.is_variable(sym) {
            return Ok(Token::Ident(sym));
        }
        if let Some(tok) = resolve_indefinite_article(sym, after, self.last(), self.unit_registry) {
            return Ok(tok);
        }
        if self.unit_registry.contains(sym) {
            return Ok(Token::Unit(sym));
        }
        if self.in_conversion_target && is_radix_target(sym) {
            return Ok(Token::Unit(sym));
        }
        if after.trim_start().starts_with('(') {
            return Err(AbacusError::UnknownFunction(sym.to_string()));
        }
        Err(AbacusError::UnknownUnit(sym.to_string()))
    }

    /// Whether `in` (followed by `after`) is the inch rather than the conversion keyword.
    fn in_is_unit(&self, after: &str) -> bool {
        let rest = after.trim_start();
        let has_no_target = rest.is_empty()
            || rest.starts_with([
                ')', ']', ',', ';', '+', '-', '*', '/', '^', '=', '<', '>', '!',
            ]);
        let next_word = leading_word(rest);
        let followed_by_conversion_kw = matches!(next_word, "to" | "as" | "in");
        match self.last() {
            Some(Token::ConversionOp) => true,
            Some(Token::Float(_)) => followed_by_conversion_kw || has_no_target,
            Some(
                Token::BinaryOp(_)
                | Token::UnaryOp(_)
                | Token::OpenParen
                | Token::OpenBracket
                | Token::Comma,
            )
            | None => followed_by_conversion_kw || has_no_target,
            // After a unit or value (`5 in in`, `5 m in`), `in` is the conversion keyword; a
            // missing target is then reported instead of silently multiplying by inches.
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "sig-figs")]
    use crate::evaluation::tokenizer::sig_figs::{
        count_significant_figures, min_significant_figures_in_expr,
    };

    /// Tokenizes with default settings.
    fn tokenize_string<'a>(
        token_registry: &TokenRegistry,
        unit_registry: &UnitRegistry,
        input: &'a str,
    ) -> Result<Vec<Token<'a>>, AbacusError> {
        let options = LexOptions {
            implicit_multiplication: true,
            number_scales: cfg!(feature = "number-scales"),
            #[cfg(feature = "date")]
            anchor_date: None,
            #[cfg(feature = "date")]
            lazy_now: None,
            #[cfg(feature = "date")]
            date_month_first: false,
            #[cfg(not(feature = "date"))]
            _marker: std::marker::PhantomData,
        };
        lex(
            Lexed::default(),
            token_registry,
            unit_registry,
            None,
            input,
            options,
            None,
        )
        .map(|lexed| lexed.tokens)
        .map_err(|(error, _)| error)
    }

    #[cfg(feature = "units")]
    #[test]
    fn tokenizes_spaced_and_unspaced_expressions() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();

        let tokens = tokenize_string(&token_reg, &unit_reg, "10m+5m").unwrap();
        assert_eq!(tokens.len(), 3);
        assert!(matches!(tokens[0], Token::Val(_)));
        assert_eq!(tokens[1], Token::BinaryOp("+"));
        assert!(matches!(tokens[2], Token::Val(_)));

        let tokens2 = tokenize_string(&token_reg, &unit_reg, "1 L in m^3").unwrap();
        assert_eq!(tokens2.len(), 3);
        assert!(matches!(tokens2[0], Token::Val(_)));
        assert_eq!(tokens2[1], Token::ConversionOp);
        assert_eq!(tokens2[2], Token::Unit("m^3"));
    }

    #[cfg(feature = "units")]
    #[test]
    fn tokenizes_parens_and_unary_operators() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();

        let tokens = tokenize_string(&token_reg, &unit_reg, "sqrt(9 m^2)").unwrap();
        assert_eq!(tokens.len(), 4);
        assert_eq!(tokens[0], Token::UnaryOp("sqrt"));
        assert_eq!(tokens[1], Token::OpenParen);
        assert!(matches!(tokens[2], Token::Val(_)));
        assert_eq!(tokens[3], Token::CloseParen);
    }

    #[cfg(feature = "stats")]
    #[test]
    fn tokenizes_functions_and_commas() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();

        let tokens = tokenize_string(&token_reg, &unit_reg, "mean(10, 0.5, 5)").unwrap();
        assert_eq!(tokens[1], Token::OpenParen);
        assert_eq!(tokens[2], Token::Float(10.0));
        assert_eq!(tokens[3], Token::Comma);
        assert_eq!(tokens[4], Token::Float(0.5));
        assert_eq!(tokens[5], Token::Comma);
        assert_eq!(tokens[6], Token::Float(5.0));
        assert_eq!(tokens[7], Token::CloseParen);
    }

    #[cfg(all(feature = "units", feature = "stats"))]
    #[test]
    fn executes_registered_functions() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();

        // sin(45 deg)
        let sin_op = &token_reg.function_operators["sin"];
        let angle = unit_reg.value(45.0, "deg").unwrap();
        let sin_res = sin_op.apply_scalar(&[angle]).unwrap();
        assert!(
            (sin_res.into_scalar().unwrap().canonical - (std::f64::consts::FRAC_1_SQRT_2)).abs()
                < 1e-10
        );

        // mean(10 m, 20 m, 30 m)
        let mean_op = &token_reg.function_operators["mean"];
        let v1 = unit_reg.value(10.0, "m").unwrap();
        let v2 = unit_reg.value(20.0, "m").unwrap();
        let v3 = unit_reg.value(30.0, "m").unwrap();
        let mean_res = mean_op.apply_scalar(&[v1, v2, v3]).unwrap();
        assert_eq!(mean_res.to_display(), "20 m");
    }

    #[test]
    fn fails_on_unknown_tokens() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();

        assert!(tokenize_string(&token_reg, &unit_reg, "xyz").is_err());
    }

    #[test]
    fn lex_lossy_returns_prefix_and_error() {
        let token_reg = TokenRegistry::standard();
        let unit_reg = UnitRegistry::standard();
        let options = LexOptions {
            implicit_multiplication: true,
            number_scales: cfg!(feature = "number-scales"),
            #[cfg(feature = "date")]
            anchor_date: None,
            #[cfg(feature = "date")]
            lazy_now: None,
            #[cfg(feature = "date")]
            date_month_first: false,
            #[cfg(not(feature = "date"))]
            _marker: std::marker::PhantomData,
        };

        let (lexed, err) = lex_lossy(
            Lexed::default(),
            &token_reg,
            &unit_reg,
            None,
            "1 + 2 + xyz",
            options,
        );
        assert_eq!(
            lexed.tokens,
            vec![
                Token::Float(1.0),
                Token::BinaryOp("+"),
                Token::Float(2.0),
                Token::BinaryOp("+"),
            ]
        );
        let Some((AbacusError::UnknownUnit(u), span)) = err else {
            panic!("expected UnknownUnit error");
        };
        assert_eq!(u, "xyz");
        assert_eq!(span, Span::new(8, 11));
    }

    #[cfg(feature = "sig-figs")]
    #[test]
    fn test_significant_figures_counting() {
        assert_eq!(count_significant_figures("12.30"), Some(4));
        assert_eq!(count_significant_figures("0.00450"), Some(3));
        assert_eq!(count_significant_figures("100."), Some(3));
        assert_eq!(count_significant_figures("1200"), Some(2));
        assert_eq!(count_significant_figures("1205"), Some(4));
        assert_eq!(count_significant_figures("1.23e4"), Some(3));
        assert_eq!(count_significant_figures("0.0"), Some(2));
        assert_eq!(count_significant_figures("5"), Some(1));
    }

    #[cfg(feature = "sig-figs")]
    #[test]
    fn test_min_significant_figures_scan() {
        assert_eq!(min_significant_figures_in_expr("12.3 * 4.567"), Some(3));
        assert_eq!(min_significant_figures_in_expr("100.0 m + 2.5 m"), Some(2));
        assert_eq!(min_significant_figures_in_expr("sin(45 deg)"), Some(2));
    }
}
