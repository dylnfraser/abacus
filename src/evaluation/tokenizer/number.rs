use crate::{
    AbacusError, UnitRegistry, Value,
    evaluation::tokenizer::{lexer::percent_is_modulo, tokens::Token},
};

/// Characters that may continue a unit suffix glued to a number (`5km`, `20°C`, `3$`).
fn is_unit_suffix_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '_' | '°' | 'Å' | 'Ω')
        || crate::evaluation::tokenizer::implicit::is_currency_symbol(c)
}

/// Exact IEEE-754 `f64` powers of 10 (`10^0`..`10^15`). Every entry is `< 2^53`, so dividing
/// any integer `< 10^15` by `POW10[k]` performs a single correctly-rounded division.
const POW10: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// Attempts to parse a `0x`/`0X`, `0b`/`0B`, or `0o`/`0O` integer literal at the start of
/// `input`. Returns `None` if `input` does not start with a base prefix immediately followed
/// by a valid digit for that radix (so `0x`, `0bit`, `0oz` fall through to decimal `0` plus
/// suffix).
fn try_parse_base_literal<'a>(input: &'a str) -> Option<Result<(Token<'a>, usize), AbacusError>> {
    let b = input.as_bytes();
    if b.len() < 3 || b[0] != b'0' {
        return None;
    }
    let radix: u64 = match b[1] {
        b'x' | b'X' => 16,
        b'b' | b'B' => 2,
        b'o' | b'O' => 8,
        _ => return None,
    };
    let digit_val = |byte: u8| -> Option<u64> {
        let v = match byte {
            b'0'..=b'9' => u64::from(byte - b'0'),
            b'a'..=b'f' => u64::from(byte - b'a' + 10),
            b'A'..=b'F' => u64::from(byte - b'A' + 10),
            _ => return None,
        };
        (v < radix).then_some(v)
    };
    let mut acc = digit_val(b[2])?;
    let mut end = 3;
    let mut overflow = false;
    while let Some(&c) = b.get(end) {
        if c == b'_' {
            end += 1;
            continue;
        }
        if let Some(d) = digit_val(c) {
            match acc.checked_mul(radix).and_then(|n| n.checked_add(d)) {
                Some(v) => acc = v,
                None => overflow = true,
            }
            end += 1;
        } else if c.is_ascii_alphanumeric() {
            while b
                .get(end)
                .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == b'_')
            {
                end += 1;
            }
            return Some(Err(AbacusError::InvalidNumber(input[..end].to_string())));
        } else {
            break;
        }
    }
    if overflow {
        return Some(Err(AbacusError::InvalidNumber(input[..end].to_string())));
    }
    Some(Ok((Token::Float(acc as f64), end)))
}

/// Parses a numeric literal at the start of `input` (which starts with a digit, or `.` and a
/// digit), folding an unspaced unit suffix (`5km`) into a `Token::Val`. Returns the token and
/// the number of bytes consumed. A suffix for which `is_variable` holds is left for the lexer
/// so that variables shadow units identically in `2h` and `2 h`.
pub(crate) fn parse_number_token<'a>(
    input: &'a str,
    unit_registry: &UnitRegistry,
    mut is_variable: impl FnMut(&'a str) -> bool,
    number_scales: bool,
) -> Result<(Token<'a>, usize), AbacusError> {
    if let Some(res) = try_parse_base_literal(input) {
        return res;
    }

    let b = input.as_bytes();
    let at = |i: usize| b.get(i).copied();
    let mut end = 0;
    let mut dot_pos: Option<usize> = None;
    let mut has_exp = false;

    while let Some(c) = at(end) {
        if c.is_ascii_digit() {
            end += 1;
        } else if c == b'.' && dot_pos.is_none() && !has_exp {
            match at(end + 1) {
                Some(n) if n.is_ascii_digit() => {
                    dot_pos = Some(end);
                    end += 1;
                }
                // `..` is the range operator.
                Some(b'.') => break,
                // A property access such as `.year` ends the number, except for trailing-decimal
                // scientific notation (`150.e2`, `150.E-3`).
                Some(_)
                    if input[end + 1..].starts_with(|n: char| n.is_alphabetic() || n == '_') =>
                {
                    if matches!(at(end + 1), Some(b'e' | b'E')) && {
                        let mut look = end + 2;
                        if matches!(at(look), Some(b'+' | b'-')) {
                            look += 1;
                        }
                        at(look).is_some_and(|d| d.is_ascii_digit())
                    } {
                        dot_pos = Some(end);
                        end += 1;
                    } else {
                        break;
                    }
                }
                _ => {
                    dot_pos = Some(end);
                    end += 1;
                }
            }
        } else if (c == b'e' || c == b'E') && !has_exp {
            let mut look = end + 1;
            if matches!(at(look), Some(b'+' | b'-')) {
                look += 1;
            }
            if at(look).is_some_and(|d| d.is_ascii_digit()) {
                has_exp = true;
                end = look;
                continue;
            }
            // A dangling exponent marker (`1e`, `2E+`) is a malformed literal, not `1 * e`.
            let after = input[look..].chars().next();
            if after.is_none_or(|c| !c.is_alphanumeric() && c != '_') {
                return Err(AbacusError::InvalidNumber(input[..look].to_string()));
            }
            break;
        } else {
            break;
        }
    }

    let num_str = &input[..end];
    // Short integers and decimals (<= 15 digits) are exact in an f64 (or a single correctly
    // rounded f64 division), so skip the general float parser.
    let val = if !has_exp {
        match dot_pos {
            None if (1..=15).contains(&end) => num_str
                .bytes()
                .fold(0u64, |n, d| n * 10 + u64::from(d - b'0'))
                as f64,
            Some(dp) if (1..=15).contains(&(end - 1)) => {
                let frac_digits = end - 1 - dp;
                let mut mantissa = 0u64;
                for &d in num_str.as_bytes() {
                    if d != b'.' {
                        mantissa = mantissa * 10 + u64::from(d - b'0');
                    }
                }
                if frac_digits == 0 {
                    mantissa as f64
                } else {
                    (mantissa as f64) / POW10[frac_digits]
                }
            }
            _ => num_str
                .parse::<f64>()
                .map_err(|_| AbacusError::InvalidNumber(num_str.to_string()))?,
        }
    } else {
        num_str
            .parse::<f64>()
            .map_err(|_| AbacusError::InvalidNumber(num_str.to_string()))?
    };
    if !val.is_finite() {
        return Err(AbacusError::InvalidNumber(num_str.to_string()));
    }

    // `%` directly after a number is the percent unit unless an operand follows (modulo).
    if at(end) == Some(b'%') {
        if percent_is_modulo(&input[end + 1..]) {
            return Ok((Token::Float(val), end));
        }
        if let Ok(unit) = unit_registry.unit("%") {
            return Ok((Token::Val(Value::new(val, unit)), end + 1));
        }
        return Ok((Token::Float(val), end));
    }

    // An unspaced unit (`5km`, `1s^-1`).
    let rest = &input[end..];
    if rest.starts_with(|c: char| {
        c.is_alphabetic()
            || matches!(c, '°' | 'Å' | 'Ω')
            || crate::evaluation::tokenizer::implicit::is_currency_symbol(c)
    }) {
        let mut base_end = 0;
        let mut iter = rest.char_indices().peekable();
        while let Some(&(idx, c)) = iter.peek() {
            if is_unit_suffix_char(c) {
                base_end = idx + c.len_utf8();
                iter.next();
            } else {
                break;
            }
        }
        // A run of units and numbers with no spaces (`1h30m`, `5ft3in`): when the whole run is
        // not a unit, take just its leading letters if they are one, and leave the rest
        // (`30m`) to be read as the next quantity.
        let alpha_end = rest[..base_end]
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(base_end);
        let split = alpha_end < base_end
            && rest.as_bytes()[alpha_end].is_ascii_digit()
            && !unit_registry.contains(&rest[..base_end])
            && !is_variable(&rest[..base_end])
            && unit_registry.contains(&rest[..alpha_end]);
        if split {
            base_end = alpha_end;
        }
        let base_candidate = &rest[..base_end];
        // Leave `5min(2, 3)` as `5 * min(2, 3)` and let variables shadow units even before `^`
        // (so with `m = 3`, `5m^2` matches `5 m^2 = 45`).
        if rest[base_end..].trim_start().starts_with('(') || is_variable(base_candidate) {
            return Ok((Token::Float(val), end));
        }

        // Optional single numeric exponent on the unit (`5m^2`, `1s^-1`), stopping before `..`
        // (`1m^2..5m^2`) or non-numeric exponents (`10m^(1/3)`).
        let mut unit_end = base_end;
        if !split && let Some(&(caret_idx, '^')) = iter.peek() {
            let mut look = caret_idx + 1;
            let rb = rest.as_bytes();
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
                unit_end = look;
            }
        }

        let unit_candidate = &rest[..unit_end];
        if unit_end != base_end && is_variable(unit_candidate) {
            return Ok((Token::Float(val), end));
        }
        if number_scales
            && let Some(scale) =
                crate::evaluation::tokenizer::implicit::number_scale_factor(unit_candidate)
        {
            let scaled = val * scale;
            if !scaled.is_finite() {
                return Err(AbacusError::InvalidNumber(
                    input[..end + unit_end].to_string(),
                ));
            }
            return Ok((Token::Float(scaled), end + unit_end));
        }
        if let Ok(unit) = unit_registry.unit(unit_candidate) {
            return Ok((Token::Val(Value::checked_new(val, unit)?), end + unit_end));
        }
    }

    Ok((Token::Float(val), end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_parse_exactly_as_floats_do() {
        let units = UnitRegistry::new();
        for text in [
            "0",
            "007",
            "42",
            "999999999999999",
            "1000000000000000",
            "9007199254740993",
            "123456789012345678901234567890",
        ] {
            let Ok((Token::Float(n), len)) = parse_number_token(text, &units, |_| false, false)
            else {
                panic!("{text} is a number");
            };
            assert_eq!(len, text.len());
            assert_eq!(
                n.to_bits(),
                text.parse::<f64>().unwrap().to_bits(),
                "{text}"
            );
        }
    }

    #[test]
    fn short_decimals_parse_exactly_as_floats_do() {
        let units = UnitRegistry::new();
        for text in [
            "0.0",
            "0.5",
            ".5",
            "100.",
            "3.14159265358979",
            "0.00000000000001",
            "99999999999999.9",
            "0.1",
            "0.2",
            "0.3",
            "123456.789012345",
            "123456.7890123456",
            "000000000000000.1",
        ] {
            let Ok((Token::Float(n), len)) = parse_number_token(text, &units, |_| false, false)
            else {
                panic!("{text} is a number");
            };
            assert_eq!(len, text.len());
            assert_eq!(
                n.to_bits(),
                text.parse::<f64>().unwrap().to_bits(),
                "{text}"
            );
        }
    }

    #[test]
    fn base_literals_parse_and_validate() {
        let units = UnitRegistry::new();
        for (text, expected, expected_len) in [
            ("0xFF", 255.0, 4),
            ("0X1a_2B", 6699.0, 7),
            ("0b1010_0101", 165.0, 11),
            ("0B0", 0.0, 3),
            ("0o755", 493.0, 5),
            ("0O10_7", 71.0, 6),
            ("0x10 + 1", 16.0, 4),
            // Prefix without valid leading digit falls back to `0` so `0x`/`0bit` remain valid.
            ("0x", 0.0, 1),
            ("0b", 0.0, 1),
            ("0o", 0.0, 1),
            ("0bit", 0.0, 1),
            ("0oz", 0.0, 1),
        ] {
            let Ok((Token::Float(n), len)) = parse_number_token(text, &units, |_| false, false)
            else {
                panic!("{text} should parse");
            };
            assert_eq!(len, expected_len, "{text}");
            assert_eq!(n, expected, "{text}");
        }

        for bad in ["0x1G", "0b102", "0o78", "0x1_0000_0000_0000_0000"] {
            assert!(
                matches!(
                    parse_number_token(bad, &units, |_| false, false),
                    Err(AbacusError::InvalidNumber(_))
                ),
                "{bad} should be InvalidNumber"
            );
        }
    }
}
