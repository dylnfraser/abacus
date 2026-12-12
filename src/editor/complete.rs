//! Theme-agnostic tab completion driven by the engine's registries and evaluator.

use crate::{Abacus, Dimensions, EvalResult, Token};

/// Category of a completion candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Variable,
    Function,
    Operator,
    Unit,
}

/// A single tab-completion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub name: String,
    pub kind: CompletionKind,
    /// Short description of the candidate, e.g. `unit · length` or `function · 1–2 args`.
    pub detail: String,
}

impl Completion {
    fn new(name: impl Into<String>, kind: CompletionKind, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            detail: detail.into(),
        }
    }
}

/// Completion candidates for the identifier before byte offset `cursor_byte` in `line`, along with
/// the byte offset where that identifier starts.
///
/// After a conversion keyword (`in`, `to`, `as`, `into`), evaluates the left-hand side and
/// returns only dimensionally compatible units (for any prefix length, including empty).
/// Otherwise returns matching variables, functions, operators, and (once at least 2 characters
/// are typed) units.
#[must_use]
pub fn completions(calc: &Abacus, line: &str, cursor_byte: usize) -> (usize, Vec<Completion>) {
    // A cursor inside a multi-byte character (`°`, `µ`, `€`) means the character it is in, so
    // snap back to its start rather than treating it as the end of the line. A cursor past the
    // end is the end.
    let mut cursor = cursor_byte.min(line.len());
    while !line.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let before = &line[..cursor];
    let pos = before.len();
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_alphanumeric() || c == '_')
        .last()
        .map_or(pos, |(i, _)| i);
    let prefix = &before[start..];
    if let Some(dimensions) = conversion_target(calc, &before[..start]) {
        return (start, units(calc, prefix, Some(dimensions)));
    }
    if prefix.is_empty() {
        return (pos, Vec::new());
    }
    let mut names: Vec<Completion> = Vec::new();
    for (name, value) in calc.variables() {
        if name.starts_with(prefix) {
            let mut value = calc.format_result(value);
            if value.chars().count() > 24 {
                value = value.chars().take(23).collect::<String>() + "…";
            }
            names.push(Completion::new(
                name,
                CompletionKind::Variable,
                format!("variable · {value}"),
            ));
        }
    }
    let tokens = calc.tokens();
    for name in tokens.function_names().filter(|n| n.starts_with(prefix)) {
        let detail = tokens.function(name).map_or_else(
            || "function".to_string(),
            |f| format!("function · {}", arity(f.min_args, f.max_args)),
        );
        names.push(Completion::new(name, CompletionKind::Function, detail));
    }
    for name in tokens
        .unary_operator_names()
        .filter(|n| n.starts_with(prefix))
    {
        names.push(Completion::new(name, CompletionKind::Function, "function"));
    }
    for name in tokens
        .binary_operator_names()
        .filter(|n| n.starts_with(prefix))
    {
        names.push(Completion::new(name, CompletionKind::Operator, "operator"));
    }
    names.sort_by(|a, b| a.name.cmp(&b.name));
    names.dedup_by(|a, b| a.name == b.name);
    // Units only once two characters are typed, as there are hundreds.
    if prefix.chars().count() >= 2 {
        let existing_len = names.len();
        let found_units = units(calc, prefix, None);
        for u in found_units {
            if names[..existing_len]
                .binary_search_by(|c| c.name.as_str().cmp(u.name.as_str()))
                .is_err()
            {
                names.push(u);
            }
        }
    }
    names.truncate(100);
    (start, names)
}

/// `name` if `line` starts with an assignment `name = expr`.
fn assigned_name(line: &str) -> Option<&str> {
    crate::split_assignment(line).map(|(name, _)| name)
}

/// `1 arg`, `2–3 args`, `1+ args`.
fn arity(min: usize, max: usize) -> String {
    let count = if max == min {
        min.to_string()
    } else if max > 100 {
        format!("{min}+")
    } else {
        format!("{min}–{max}")
    };
    let plural = if max == 1 { "arg" } else { "args" };
    format!("{count} {plural}")
}

/// Units starting with `prefix`, shortest first; with `dimensions`, only units of that kind.
fn units(calc: &Abacus, prefix: &str, dimensions: Option<Dimensions>) -> Vec<Completion> {
    let registry = calc.units();
    let mut found: Vec<(&str, Dimensions)> = registry
        .entries()
        .filter(|(s, _)| s.starts_with(prefix))
        .filter(|(_, u)| dimensions.is_none_or(|want| u.dimensions == want))
        .map(|(s, u)| (s, u.dimensions))
        .collect();
    found.sort_unstable_by_key(|(s, _)| (s.len(), *s));
    found.dedup_by_key(|(s, _)| *s);
    found
        .into_iter()
        .take(100)
        .map(|(symbol, d)| {
            let detail = quantity(d).map_or_else(|| "unit".to_string(), |q| format!("unit · {q}"));
            Completion::new(symbol, CompletionKind::Unit, detail)
        })
        .collect()
}

/// When `head` ends in a conversion (`5 km to `, `3 h in `, `x = [1 km, 2 km] to `), the
/// dimensions of what is being converted.
fn conversion_target(calc: &Abacus, head: &str) -> Option<Dimensions> {
    // Quick check before lexing: only proceed if the last word is a conversion keyword.
    let last_word = head.split_whitespace().next_back()?;
    if !matches!(last_word, "to" | "in" | "as" | "into") {
        return None;
    }
    let head = head.replace('\n', " ");
    let expr = match assigned_name(&head) {
        Some(_) => head.split_once('=')?.1.trim(),
        None => head.as_str(),
    };
    let tokens = calc.tokenize_spanned(expr).ok()?;
    let (token, span) = tokens.last()?;
    // A trailing `in` with nothing after it reads as inches until the target is typed.
    let converts = matches!(token, Token::ConversionOp)
        || (matches!(token, Token::Unit("in")) && tokens.len() > 1);
    if !converts {
        return None;
    }
    let left = &expr[..span.start];
    match calc.eval_unformatted(left).ok()? {
        EvalResult::Scalar(value) if !value.unit.dimensions.is_dimensionless() => {
            Some(value.unit.dimensions)
        }
        #[cfg(feature = "intervals")]
        EvalResult::Interval(interval) if !interval.lo.unit.dimensions.is_dimensionless() => {
            Some(interval.lo.unit.dimensions)
        }
        _ => None,
    }
}

/// What `dimensions` measure, for the common ones.
fn quantity(dimensions: Dimensions) -> Option<&'static str> {
    // Exponents of length, mass, time, current, temperature, amount, luminous intensity and
    // information.
    const fn d(l: f64, m: f64, t: f64, i: f64, rest: [f64; 4]) -> Dimensions {
        Dimensions::from_f64([l, m, t, i, rest[0], rest[1], rest[2], rest[3]])
    }
    const NONE: [f64; 4] = [0.0; 4];
    const QUANTITIES: &[(Dimensions, &str)] = &[
        (Dimensions::LENGTH, "length"),
        (Dimensions::MASS, "mass"),
        (Dimensions::TIME, "time"),
        (Dimensions::CURRENT, "current"),
        (Dimensions::TEMPERATURE, "temperature"),
        (Dimensions::AMOUNT, "amount"),
        (Dimensions::LUMINOUS_INTENSITY, "luminous intensity"),
        (Dimensions::INFORMATION, "data"),
        (Dimensions::CURRENCY, "currency"),
        (Dimensions::AREA, "area"),
        (Dimensions::VOLUME, "volume"),
        (d(1.0, 0.0, -1.0, 0.0, NONE), "speed"),
        (d(1.0, 0.0, -2.0, 0.0, NONE), "acceleration"),
        (d(1.0, 1.0, -2.0, 0.0, NONE), "force"),
        (d(2.0, 1.0, -2.0, 0.0, NONE), "energy"),
        (d(2.0, 1.0, -3.0, 0.0, NONE), "power"),
        (d(-1.0, 1.0, -2.0, 0.0, NONE), "pressure"),
        (d(0.0, 0.0, -1.0, 0.0, NONE), "frequency"),
        (d(0.0, 0.0, 1.0, 1.0, NONE), "charge"),
        (d(2.0, 1.0, -3.0, -1.0, NONE), "voltage"),
        (d(2.0, 1.0, -3.0, -2.0, NONE), "resistance"),
        (d(-2.0, -1.0, 4.0, 2.0, NONE), "capacitance"),
        (d(-3.0, 1.0, 0.0, 0.0, NONE), "density"),
        (d(3.0, 0.0, -1.0, 0.0, NONE), "flow rate"),
        (d(0.0, 0.0, -1.0, 0.0, [0.0, 0.0, 0.0, 1.0]), "data rate"),
    ];
    QUANTITIES
        .iter()
        .find(|(d, _)| *d == dimensions)
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "units")]
    fn names(found: &[Completion]) -> Vec<&str> {
        found.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn completes_variables_functions_and_operators() {
        let calc = Abacus::standard().with_variable("speed", 3.0);
        let (start, found) = completions(&calc, "2 * sq", 6);
        assert_eq!(start, 4);
        let sqrt = found.iter().find(|c| c.name == "sqrt").expect("sqrt");
        assert_eq!(sqrt.kind, CompletionKind::Function);

        let (_, found) = completions(&calc, "spe", 3);
        assert_eq!(found[0].name, "speed");
        assert_eq!(found[0].kind, CompletionKind::Variable);
        assert_eq!(found[0].detail, "variable · 3");

        assert!(completions(&calc, "1 + ", 4).1.is_empty());
    }

    #[cfg(feature = "units")]
    #[test]
    fn completes_units_and_dimension_aware_conversions() {
        let calc = Abacus::standard();
        let (_, found) = completions(&calc, "1 kilo", 6);
        let kg = found
            .iter()
            .find(|c| c.name == "kilogram")
            .expect("kilogram");
        assert_eq!(kg.kind, CompletionKind::Unit);
        assert_eq!(kg.detail, "unit · mass");

        for line in [
            "5 km to ",
            "5 km in ",
            "5 km as m",
            "x = 5 km to ",
            #[cfg(feature = "intervals")]
            "[1 km, 2 km] to ",
        ] {
            let (_, found) = completions(&calc, line, line.len());
            assert!(!found.is_empty(), "{line}");
            assert!(
                found.iter().all(|c| c.detail == "unit · length"),
                "{line}: {found:?}"
            );
        }

        let (start, found) = completions(&calc, "3 h to mi", 9);
        assert_eq!(start, 7);
        assert!(names(&found).contains(&"min"), "{found:?}");
        assert!(!names(&found).contains(&"mile"), "{found:?}");

        // Without a conversion, every unit is offered.
        let (_, found) = completions(&calc, "3 mi", 4);
        assert!(names(&found).contains(&"mile"), "{found:?}");
    }

    #[test]
    fn arities_read_naturally() {
        assert_eq!(arity(1, 1), "1 arg");
        assert_eq!(arity(2, 2), "2 args");
        assert_eq!(arity(1, 2), "1–2 args");
        assert_eq!(arity(1, usize::MAX), "1+ args");
    }
}
