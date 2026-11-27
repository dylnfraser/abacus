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
    let b = input.as_bytes();
    let at = |i: usize| b.get(i).copied();
    let mut end = 0;
    let mut has_dot = false;
    let mut has_exp = false;

    while let Some(c) = at(end) {
        if c.is_ascii_digit() {
            end += 1;
        } else if c == b'.' && !has_dot && !has_exp {
            match at(end + 1) {
                Some(n) if n.is_ascii_digit() => {
                    has_dot = true;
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
                        has_dot = true;
                        end += 1;
                    } else {
                        break;
                    }
                }
                _ => {
                    has_dot = true;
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
    // Short integers (most literals) are exact in an f64, so skip the general float parser.
    let val = if !has_dot && !has_exp && (1..=15).contains(&end) {
        num_str
            .bytes()
            .fold(0u64, |n, d| n * 10 + u64::from(d - b'0')) as f64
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
        let base_candidate = &rest[..base_end];
        // Leave `5min(2, 3)` as `5 * min(2, 3)` and let variables shadow units even before `^`
        // (so with `m = 3`, `5m^2` matches `5 m^2 = 45`).
        if rest[base_end..].trim_start().starts_with('(') || is_variable(base_candidate) {
            return Ok((Token::Float(val), end));
        }

        // Optional single numeric exponent on the unit (`5m^2`, `1s^-1`), stopping before `..`
        // (`1m^2..5m^2`) or non-numeric exponents (`10m^(1/3)`).
        let mut unit_end = base_end;
        if let Some(&(caret_idx, '^')) = iter.peek() {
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
            return Ok((Token::Val(Value::new(val, unit)), end + unit_end));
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
            assert_eq!(n.to_bits(), text.parse::<f64>().unwrap().to_bits(), "{text}");
        }
    }
}
