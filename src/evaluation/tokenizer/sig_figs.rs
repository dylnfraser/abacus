//! Significant-figure counting for numeric literals and expressions.
//!
//! # Rules
//! - **Rule 1**: Non-zero digits are significant (`45.2` has 3).
//! - **Rule 2**: Zeros between non-zero digits are significant (`5005` has 4).
//! - **Rule 3**: Leading zeros are not significant (`0.0045` has 2).
//! - **Rule 4**: Trailing zeros are significant only with a decimal point (`150` has 2, `150.` has 3, `150.0` has 4).
//! - **Rule 5**: Exact numbers have unlimited significant figures. Integer coefficients (the `3` in `3 * 4.52 g`), powers (`^2`) and defined conversion factors don't limit precision.

/// Counts the significant figures in a numeric literal, without allocating.
#[must_use]
pub fn count_significant_figures(s: &str) -> Option<usize> {
    let s = s.trim();
    let s = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-'))
        .unwrap_or(s);
    if s.is_empty() {
        return None;
    }

    // Split optional exponent (`1.23e4`, `150.e2`) and validate its syntax.
    let mantissa = if let Some((m, exp)) = s.split_once(['e', 'E']) {
        let exp = exp
            .strip_prefix('+')
            .or_else(|| exp.strip_prefix('-'))
            .unwrap_or(exp);
        if exp.is_empty() || !exp.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        m
    } else {
        s
    };
    if mantissa.is_empty() {
        return None;
    }

    if let Some((int_part, frac_part)) = mantissa.split_once('.') {
        let int_bytes = int_part.as_bytes();
        let frac_bytes = frac_part.as_bytes();
        if !int_bytes.iter().all(u8::is_ascii_digit) || !frac_bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let int_digits_count = int_bytes.len();
        let frac_digits_count = frac_bytes.len();
        if int_digits_count + frac_digits_count == 0 {
            return None;
        }

        let first_int_non_zero = int_bytes.iter().position(|&b| b != b'0');
        let first_frac_non_zero = frac_bytes.iter().position(|&b| b != b'0');

        if let Some(first_non_zero) = first_int_non_zero {
            // Rules 1, 2, 4: from the first non-zero integer digit on, every integer digit and
            // every fractional digit counts.
            Some((int_digits_count - first_non_zero) + frac_digits_count)
        } else if let Some(first_non_zero) = first_frac_non_zero {
            // Rule 3: leading zeros don't count.
            Some(frac_digits_count - first_non_zero)
        } else {
            // All zeros with a decimal point: "0." / "00." -> 1, "0.0" / "00.0" -> 2, "0.00" -> 3.
            Some(frac_digits_count + usize::from(int_digits_count > 0))
        }
    } else {
        // No decimal point ("150", "5005").
        let bytes = mantissa.as_bytes();
        if !bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let digit_count = bytes.len();
        let first_non_zero = bytes.iter().position(|&b| b != b'0');
        let rev_non_zero = bytes.iter().rev().position(|&b| b != b'0');

        match (first_non_zero, rev_non_zero) {
            (Some(first), Some(from_end)) => {
                // Leading zeros (rule 3) and trailing zeros (rule 4) don't count; everything
                // between them does (rules 1 and 2).
                Some(digit_count - first - from_end)
            }
            _ => Some(1), // All zeros, no decimal point ("0", "000"): 1
        }
    }
}

/// If `s` begins with a numeric date (`2026-08-07`, `07/08/2026`) or time (`15:30:00`, `3pm`)
/// literal, returns its byte length so `min_significant_figures_in_expr` does not treat date/time
/// components as measured numbers.
fn numeric_date_or_time_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let d1 = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if d1 == 0 {
        return None;
    }
    match b.get(d1).copied() {
        // `HH:MM[:SS[.mmm]]`
        Some(b':') if (1..=2).contains(&d1) => {
            let mut pos = d1 + 1;
            let m_len = b[pos..].iter().take_while(|c| c.is_ascii_digit()).count();
            if m_len == 0 {
                return None;
            }
            pos += m_len;
            if b.get(pos) == Some(&b':') {
                pos += 1;
                pos += b[pos..].iter().take_while(|c| c.is_ascii_digit()).count();
                if b.get(pos) == Some(&b'.') {
                    pos += 1;
                    pos += b[pos..].iter().take_while(|c| c.is_ascii_digit()).count();
                }
            }
            Some(pos)
        }
        // `YYYY-MM-DD` / `DD-MM-YYYY` / `DD/MM/YYYY`
        Some(sep @ (b'-' | b'/')) if d1 == 4 || d1 <= 2 => {
            let p1 = d1 + 1;
            let d2 = b[p1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if !(1..=2).contains(&d2) || b.get(p1 + d2) != Some(&sep) {
                return None;
            }
            let p2 = p1 + d2 + 1;
            let d3 = b[p2..].iter().take_while(|c| c.is_ascii_digit()).count();
            if (d1 == 4 && (1..=2).contains(&d3)) || (d1 <= 2 && d3 == 4) {
                Some(p2 + d3)
            } else {
                None
            }
        }
        // `3pm`, `12am`
        Some(b'a' | b'A' | b'p' | b'P') if (1..=2).contains(&d1) => {
            let tail = &s[d1..];
            if (tail.len() >= 2
                && (tail.as_bytes()[..2].eq_ignore_ascii_case(b"am")
                    || tail.as_bytes()[..2].eq_ignore_ascii_case(b"pm")))
                && tail
                    .as_bytes()
                    .get(2)
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
            {
                Some(d1 + 2)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The fewest significant figures among the measured numbers in `expr`. Exact integers count
/// only when there is nothing else (rule 5).
#[must_use]
pub fn min_significant_figures_in_expr(expr: &str) -> Option<usize> {
    let mut explicit_sig: Option<usize> = None;
    let mut integer_sig: Option<usize> = None;
    let mut chars = expr.char_indices().peekable();
    let mut prev_non_ws: Option<char> = None;

    while let Some(&(i, c)) = chars.peek() {
        // Skip `@...@` date literals.
        if c == '@' {
            chars.next();
            while let Some(&(_, ch)) = chars.peek() {
                chars.next();
                if ch == '@' {
                    break;
                }
            }
            prev_non_ws = Some('@');
            continue;
        }

        // Identifiers (function names like `log10`/`atan2`, unit symbols) never contain
        // measured numbers; skip them whole.
        if c.is_alphabetic() || c == '_' {
            while let Some(&(_, ch)) = chars.peek() {
                if ch.is_alphanumeric() || ch == '_' {
                    chars.next();
                } else {
                    break;
                }
            }
            prev_non_ws = Some('a');
            continue;
        }

        // A sign directly after `^` (`^-2`) is part of the exact exponent.
        if (c == '-' || c == '+') && prev_non_ws == Some('^') {
            chars.next();
            continue;
        }

        // Parenthesized exponents (`2^(3.0)`) are exact too: skip the whole group.
        if c == '(' && prev_non_ws == Some('^') {
            let mut depth = 0usize;
            for (_, ch) in chars.by_ref() {
                if ch == '(' {
                    depth += 1;
                } else if ch == ')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            prev_non_ws = Some(')');
            continue;
        }

        // A number starts with a digit, or a dot followed by a digit.
        if c.is_ascii_digit()
            || (c == '.'
                && chars
                    .clone()
                    .nth(1)
                    .is_some_and(|(_, next_c)| next_c.is_ascii_digit()))
        {
            // Skip numeric date/time literals (`2026-08-07`, `15:30`, `3pm`).
            if c.is_ascii_digit()
                && let Some(skip_len) = numeric_date_or_time_len(&expr[i..])
            {
                let target = i + skip_len;
                while let Some(&(idx, _)) = chars.peek() {
                    if idx < target {
                        chars.next();
                    } else {
                        break;
                    }
                }
                prev_non_ws = Some('d');
                continue;
            }
            let start = i;
            let is_exponent = prev_non_ws == Some('^');
            let mut has_dot = false;
            let mut has_exp = false;

            while let Some(&(_, num_c)) = chars.peek() {
                if num_c.is_ascii_digit() {
                    chars.next();
                } else if num_c == '.' && !has_dot && !has_exp {
                    let mut lookahead = chars.clone();
                    lookahead.next();
                    match lookahead.peek() {
                        Some(&(_, next_c)) if next_c.is_ascii_digit() => {
                            has_dot = true;
                            chars.next();
                        }
                        Some(&(_, '.')) => {
                            break; // range operator `..`
                        }
                        Some(&(_, next_c @ ('e' | 'E'))) => {
                            let _ = next_c;
                            lookahead.next();
                            if matches!(lookahead.peek(), Some(&(_, '+' | '-'))) {
                                lookahead.next();
                            }
                            if lookahead.peek().is_some_and(|&(_, d)| d.is_ascii_digit()) {
                                has_dot = true;
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        Some(&(_, next_c)) if next_c.is_alphabetic() || next_c == '_' => {
                            break; // property access (`.year`)
                        }
                        _ => {
                            // Trailing decimal point: "150." or "150. m"
                            has_dot = true;
                            chars.next();
                        }
                    }
                } else if (num_c == 'e' || num_c == 'E') && !has_exp {
                    let mut lookahead = chars.clone();
                    lookahead.next();
                    if let Some(&(_, sign_c)) = lookahead.peek()
                        && (sign_c == '+' || sign_c == '-')
                    {
                        lookahead.next();
                    }
                    if let Some(&(_, digit_c)) = lookahead.peek()
                        && digit_c.is_ascii_digit()
                    {
                        has_exp = true;
                        chars.next(); // 'e' or 'E'
                        if let Some(&(_, sign_c)) = chars.peek()
                            && (sign_c == '+' || sign_c == '-')
                        {
                            chars.next();
                        }
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }

            let end_idx = chars.peek().map_or(expr.len(), |&(idx, _)| idx);
            let num_str = &expr[start..end_idx];

            // Rule 5: exponents (`^2`) are exact.
            if !is_exponent && let Some(sig) = count_significant_figures(num_str) {
                if has_dot || has_exp {
                    // A measurement with explicit precision (`4.52`, `150.`, `1.23e4`)
                    explicit_sig = Some(explicit_sig.map_or(sig, |m| m.min(sig)));
                } else {
                    // A plain integer (`3`, `150`)
                    integer_sig = Some(integer_sig.map_or(sig, |m| m.min(sig)));
                }
            }
            prev_non_ws = num_str.chars().last();
            continue;
        }

        if !c.is_whitespace() {
            prev_non_ws = Some(c);
        }
        chars.next();
    }

    // Rule 5: integers are treated as exact when any measurement is present; otherwise their
    // own significant figures apply.
    explicit_sig.or(integer_sig)
}
