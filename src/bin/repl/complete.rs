//! Tab completion: names the engine knows, each with what it is; option names and values after
//! `:set`; variable names after `:unset`; and after `to` or `in`, only the units the left-hand
//! side converts to.

use abacus::{Abacus, Dimensions, EvalResult, Token};

use crate::assigned_name;
use crate::theme::{Style, paint};
use crate::{COMMANDS, OPTIONS, quietly};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command,
    Option,
    Value,
    Variable,
    Function,
    Operator,
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub kind: Kind,
    /// What the name is, shown beside it: `unit · length`, `function · 1–2 args`.
    pub detail: String,
}

impl Candidate {
    fn new(name: impl Into<String>, kind: Kind, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            detail: detail.into(),
        }
    }
}

/// Candidates for the word before byte `pos`, and where that word starts.
pub fn completions(calc: &Abacus, line: &str, pos: usize) -> (usize, Vec<Candidate>) {
    let before = line.get(..pos).unwrap_or(line);
    let trimmed = before.trim_start();
    if let Some(rest) = trimmed.strip_prefix(":set ") {
        return set_completions(rest, pos);
    }
    if let Some(rest) = trimmed.strip_prefix(":unset ") {
        return unset_completions(calc, rest, pos);
    }
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(i, c)| {
            c.is_alphanumeric()
                || c == '_'
                || (c == ':' && before[..i].trim().is_empty())
        })
        .last()
        .map_or(pos, |(i, _)| i);
    let prefix = &before[start..];
    if prefix.starts_with(':') {
        let commands = COMMANDS
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, about)| Candidate::new(*name, Kind::Command, *about))
            .collect();
        return (start, commands);
    }
    if let Some(dimensions) = conversion_target(calc, &before[..start]) {
        return (start, units(calc, prefix, Some(dimensions)));
    }
    if prefix.is_empty() {
        return (pos, Vec::new());
    }
    let mut names: Vec<Candidate> = Vec::new();
    for (name, value) in calc.variables() {
        if name.starts_with(prefix) {
            let mut value = calc.format_result(value);
            if value.chars().count() > 24 {
                value = value.chars().take(23).collect::<String>() + "…";
            }
            names.push(Candidate::new(
                name,
                Kind::Variable,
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
        names.push(Candidate::new(name, Kind::Function, detail));
    }
    for name in tokens
        .unary_operator_names()
        .filter(|n| n.starts_with(prefix))
    {
        names.push(Candidate::new(name, Kind::Function, "function"));
    }
    for name in tokens
        .binary_operator_names()
        .filter(|n| n.starts_with(prefix))
    {
        names.push(Candidate::new(name, Kind::Operator, "operator"));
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

/// `:set` option names, then the values the option takes.
fn set_completions(rest: &str, pos: usize) -> (usize, Vec<Candidate>) {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let starting_word = rest.is_empty() || rest.ends_with(char::is_whitespace);
    let prefix = if starting_word {
        ""
    } else {
        words.last().copied().unwrap_or("")
    };
    let index = words.len() - usize::from(!starting_word);
    let start = pos - prefix.len();
    let candidates = match index {
        0 => OPTIONS
            .iter()
            .filter(|(name, _, _)| name.starts_with(prefix))
            .map(|(name, _, about)| Candidate::new(*name, Kind::Option, *about))
            .collect(),
        1 => OPTIONS
            .iter()
            .find(|(name, _, _)| *name == words[0])
            .map(|(_, values, _)| {
                values
                    .iter()
                    .filter(|v| v.starts_with(prefix))
                    .map(|v| Candidate::new(*v, Kind::Value, ""))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    (start, candidates)
}

/// `:unset` completes defined variable names.
fn unset_completions(calc: &Abacus, rest: &str, pos: usize) -> (usize, Vec<Candidate>) {
    let starting_word = rest.is_empty() || rest.ends_with(char::is_whitespace);
    let prefix = if starting_word {
        ""
    } else {
        rest.split_whitespace().last().unwrap_or("")
    };
    let start = pos - prefix.len();
    let mut vars: Vec<Candidate> = calc
        .variables()
        .iter()
        .filter(|(name, _)| name.starts_with(prefix))
        .map(|(name, value)| {
            let mut value = calc.format_result(value);
            if value.chars().count() > 24 {
                value = value.chars().take(23).collect::<String>() + "…";
            }
            Candidate::new(name, Kind::Variable, format!("variable · {value}"))
        })
        .collect();
    vars.sort_by(|a, b| a.name.cmp(&b.name));
    vars.truncate(100);
    (start, vars)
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
fn units(calc: &Abacus, prefix: &str, dimensions: Option<Dimensions>) -> Vec<Candidate> {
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
            Candidate::new(symbol, Kind::Unit, detail)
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
    match quietly(|| calc.eval_unformatted(left).ok())?? {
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

impl Candidate {
    /// The colour of the name in the list.
    pub fn style(&self) -> Style {
        match self.kind {
            Kind::Command => Style::Command,
            Kind::Option | Kind::Value => Style::Accent,
            Kind::Variable => Style::Variable,
            Kind::Function => Style::Function,
            Kind::Operator => Style::Keyword,
            Kind::Unit => Style::Unit,
        }
    }
}

/// How the candidates appear in the list: each name, padded to the longest, then what it is.
/// When they are all the same kind of thing (the lengths after `5 km to`), saying so on every
/// line is noise, so only the names are listed and the shared colour is returned instead.
pub fn displays(found: &[Candidate]) -> (Vec<String>, Option<Style>) {
    let shared = found.len() > 1 && found.iter().all(|c| c.detail == found[0].detail);
    if shared || found.iter().all(|c| c.detail.is_empty()) {
        let style = found.first().map(Candidate::style);
        return (found.iter().map(|c| c.name.clone()).collect(), style);
    }
    let width = found
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(0);
    let lines = found
        .iter()
        .map(|c| format!("{:<width$}  {}", c.name, c.detail))
        .collect();
    (lines, None)
}

/// A [`displays`] line in colour: the name in the colour of its kind, the detail muted.
/// rustyline hands back only the text, so the kind is read from the detail, or is `shared`.
pub fn paint_display(display: &str, shared: Option<Style>) -> String {
    let (name, rest) = display.split_at(display.find("  ").unwrap_or(display.len()));
    let detail = rest.trim_start();
    let pad = &rest[..rest.len() - detail.len()];
    let style = if let Some(style) = shared {
        style
    } else if name.starts_with(':') {
        Style::Command
    } else {
        match detail.split(' ').next() {
            Some("unit") => Style::Unit,
            Some("function") => Style::Function,
            Some("variable") => Style::Variable,
            Some("operator") => Style::Keyword,
            _ => Style::Accent,
        }
    };
    let detail = if detail.is_empty() {
        String::new()
    } else {
        paint(true, Style::Muted, detail)
    };
    format!("{}{pad}{detail}", paint(true, style, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(found: &[Candidate]) -> Vec<&str> {
        found.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn completion_offers_engine_names() {
        let calc = Abacus::standard().with_variable("speed", 3.0);
        let (start, found) = completions(&calc, "2 * sq", 6);
        assert_eq!(start, 4);
        let sqrt = found.iter().find(|c| c.name == "sqrt").expect("sqrt");
        assert_eq!(sqrt.kind, Kind::Function);
        let (_, found) = completions(&calc, "spe", 3);
        assert_eq!(found[0].name, "speed");
        assert_eq!(found[0].detail, "variable · 3");
        let (_, found) = completions(&calc, "1 kilo", 6);
        let kg = found
            .iter()
            .find(|c| c.name == "kilogram")
            .expect("kilogram");
        assert_eq!(kg.detail, "unit · mass");
        let (start, found) = completions(&calc, ":se", 3);
        assert_eq!((start, names(&found)), (0, vec![":set"]));
        let (start, found) = completions(&calc, ":unset sp", 9);
        assert_eq!((start, names(&found)), (7, vec!["speed"]));
        assert!(completions(&calc, "1 + ", 4).1.is_empty());
    }

    #[test]
    fn conversions_offer_units_that_fit() {
        let calc = Abacus::standard();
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
    fn set_completes_options_and_values() {
        let calc = Abacus::standard();
        let (start, found) = completions(&calc, ":set an", 7);
        assert_eq!((start, names(&found)), (5, vec!["angle"]));
        let (start, found) = completions(&calc, ":set angle d", 12);
        assert_eq!((start, names(&found)), (11, vec!["degrees"]));
        let (_, found) = completions(&calc, ":set theme ", 11);
        assert_eq!(names(&found), ["auto", "dark", "light"]);
        assert!(completions(&calc, ":set angle degrees x", 20).1.is_empty());
    }

    #[test]
    fn candidates_are_listed_with_what_they_are() {
        let kg = Candidate::new("kg", Kind::Unit, "unit · mass");
        let sqrt = Candidate::new("sqrt", Kind::Function, "function");
        let (lines, shared) = displays(&[kg.clone(), sqrt]);
        assert_eq!(lines, ["kg    unit · mass", "sqrt  function"]);
        assert_eq!(shared, None);
        let painted = paint_display(&lines[0], None);
        assert!(
            painted.starts_with(&format!("{}kg", Style::Unit.ansi())),
            "{painted:?}"
        );
        assert!(painted.contains("    "), "{painted:?}");
        // All alike: just the names, in their shared colour.
        let g = Candidate::new("g", Kind::Unit, "unit · mass");
        let (lines, shared) = displays(&[kg, g]);
        assert_eq!(
            (lines, shared),
            (vec!["kg".to_string(), "g".to_string()], Some(Style::Unit))
        );
        assert!(paint_display("kg", shared).starts_with(Style::Unit.ansi()));
    }

    #[test]
    fn arities_read_naturally() {
        assert_eq!(arity(1, 1), "1 arg");
        assert_eq!(arity(2, 2), "2 args");
        assert_eq!(arity(1, 2), "1–2 args");
        assert_eq!(arity(1, usize::MAX), "1+ args");
    }
}
