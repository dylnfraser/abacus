use std::{collections::HashMap, sync::Arc};

use crate::registry::helpers::fx_hash::FxHashMap;

use crate::evaluation::tokenizer::registry::{
    binary::{arithmetic::standard_binary_ops, operators::BinaryOp},
    function::{
        combinatorics::register_combinatorics, math::register_math,
        math_helpers::register_math_helpers, operators::FunctionOp, trig::register_trig,
    },
    unary::{general::register_general, operators::UnaryOp},
};

#[cfg(feature = "date")]
use crate::evaluation::tokenizer::registry::function::date::register_date_functions;
#[cfg(feature = "distributions")]
use crate::evaluation::tokenizer::registry::function::distributions::register_distributions;
#[cfg(feature = "financial")]
use crate::evaluation::tokenizer::registry::function::financial::register_financial;
#[cfg(feature = "stats")]
use crate::evaluation::tokenizer::registry::function::{
    ci::register_ci, hypothesis::register_hypothesis, regression::register_regression,
    stats::register_stats,
};

/// Operators and functions known to the lexer and parser. Add entries with the `register_*`
/// methods, which keep the lexer's operator index up to date.
#[derive(Debug, Default)]
pub struct TokenRegistry {
    // Looked up for every operator token, so these use the fast Fx hasher. The standard
    // tables are built once and shared by every [`TokenRegistry::standard`]; the `register_*`
    // and `remove_*` methods copy them first (copy-on-write).
    pub(crate) binary_operators: Arc<FxHashMap<String, Arc<BinaryOp>>>,
    pub(crate) unary_operators: Arc<FxHashMap<String, Arc<UnaryOp>>>,
    pub(crate) function_operators: Arc<FxHashMap<String, Arc<FunctionOp>>>,
    /// Lexer index over all patterns, built on first use (shared, for the standard tables) and
    /// reset by the `register_*` and `remove_*` methods.
    index: std::sync::OnceLock<Arc<OperatorIndex>>,
}

/// Operator patterns grouped by first character, longest pattern first.
#[derive(Debug)]
pub struct OperatorIndex {
    /// Patterns that are not plain words (contain a symbol or `-`), by first character,
    /// longest first. Plain-word patterns live in `words` instead.
    symbolic_by_first_char: FxHashMap<char, Vec<(Box<str>, MatchedOpKind)>>,
    /// Plain-word patterns (see [`is_word_pattern`]) mapped to their kinds in tie-break order.
    words: FxHashMap<Box<str>, Vec<MatchedOpKind>>,
    /// Bit `b` is set when some pattern starts with the ASCII byte `b`, so the lexer can skip
    /// both lookups for the many characters (digits, most letters) that start none.
    ascii_starts: u128,
}

/// Characters that continue an identifier for operator word-boundary purposes.
#[inline]
#[must_use]
pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '°' | 'Å' | 'Ω')
}

/// A pattern is a plain word when every character continues an identifier and it ends in an
/// alphanumeric or `_` (so the lexer's word-boundary rule applies). Such a pattern can only
/// match when it equals the input's whole leading word, which allows an exact map lookup.
pub(crate) fn is_word_pattern(pattern: &str) -> bool {
    pattern.chars().all(is_word_char)
        && pattern
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

impl OperatorIndex {
    /// Non-word candidate patterns starting with `c`, sorted by descending length.
    #[must_use]
    pub(crate) fn symbolic_candidates(&self, c: char) -> &[(Box<str>, MatchedOpKind)] {
        self.symbolic_by_first_char
            .get(&c)
            .map_or(&[], Vec::as_slice)
    }

    /// Whether some pattern may start with `c` (always true for non-ASCII `c`).
    #[inline]
    #[must_use]
    pub(crate) fn may_start_with(&self, c: char) -> bool {
        !c.is_ascii() || self.ascii_starts & (1u128 << (c as u32)) != 0
    }

    /// Kinds registered for the plain-word pattern `word`, in tie-break order.
    #[must_use]
    pub(crate) fn word_kinds(&self, word: &str) -> &[MatchedOpKind] {
        self.words.get(word).map_or(&[], Vec::as_slice)
    }
}

/// Leaks `alias` as a `'static` string only when it differs from the operator's own alias.
/// Registration is a one-off setup step, so the leak is bounded by the number of registrations.
fn static_alias(alias: &str, current: &'static str) -> &'static str {
    if alias == current {
        current
    } else {
        Box::leak(alias.to_string().into_boxed_str())
    }
}

impl TokenRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The built-in operators and functions. Cheap: every standard registry shares one copy
    /// of the tables (and of the lexer's index over them) until it is changed.
    #[must_use]
    pub fn standard() -> Self {
        static STANDARD: std::sync::OnceLock<TokenRegistry> = std::sync::OnceLock::new();
        let shared = STANDARD.get_or_init(|| {
            let registry = Self::build_standard();
            registry.operator_index();
            registry
        });
        Self {
            binary_operators: Arc::clone(&shared.binary_operators),
            unary_operators: Arc::clone(&shared.unary_operators),
            function_operators: Arc::clone(&shared.function_operators),
            index: shared.index.clone(),
        }
    }

    #[allow(unused_mut)]
    fn build_standard() -> Self {
        let mut unary: Vec<UnaryOp> = Vec::new();
        unary.append(&mut register_general());

        let mut functions = [
            register_trig(),
            register_math(),
            register_combinatorics(),
            register_math_helpers(),
        ]
        .concat();

        #[cfg(feature = "financial")]
        functions.extend(register_financial());

        #[cfg(feature = "stats")]
        {
            functions.extend(register_stats());
            functions.extend(register_ci());
            functions.extend(register_regression());
            functions.extend(register_hypothesis());
        }

        #[cfg(feature = "distributions")]
        functions.extend(register_distributions());

        #[cfg(feature = "date")]
        functions.extend(register_date_functions());

        Self {
            index: std::sync::OnceLock::new(),
            // Shared built-in instances: their identity is how built-ins are recognised
            // (see `arithmetic::standard_binary_ops`).
            binary_operators: Arc::new(
                standard_binary_ops()
                    .iter()
                    .map(|(op, _)| (op.alias.to_string(), Arc::clone(op)))
                    .collect(),
            ),
            unary_operators: Arc::new(
                unary
                    .into_iter()
                    .map(|op| (op.alias.to_string(), Arc::new(op)))
                    .collect(),
            ),
            function_operators: Arc::new(
                functions
                    .into_iter()
                    .map(|op| (op.name.to_string(), Arc::new(op)))
                    .collect(),
            ),
        }
    }

    /// Registers a binary operator under `alias`. The lexer emits the registered alias, so the
    /// operator's own `alias` field is rewritten to match the key it was registered under.
    pub fn register_binary_operator(&mut self, alias: &str, mut op: BinaryOp) {
        op.alias = static_alias(alias, op.alias);
        Arc::make_mut(&mut self.binary_operators).insert(alias.to_string(), Arc::new(op));
        self.invalidate_index();
    }

    /// Registers a unary operator under `alias` (see [`Self::register_binary_operator`]).
    pub fn register_unary_operator(&mut self, alias: &str, mut op: UnaryOp) {
        op.alias = static_alias(alias, op.alias);
        Arc::make_mut(&mut self.unary_operators).insert(alias.to_string(), Arc::new(op));
        self.invalidate_index();
    }

    /// Registers a function under `alias` (see [`Self::register_binary_operator`]).
    pub fn register_function_operator(&mut self, alias: &str, mut op: FunctionOp) {
        op.name = static_alias(alias, op.name);
        Arc::make_mut(&mut self.function_operators).insert(alias.to_string(), Arc::new(op));
        self.invalidate_index();
    }

    fn invalidate_index(&mut self) {
        self.index = std::sync::OnceLock::new();
    }

    /// The lexer's operator index, built on first use.
    pub(crate) fn operator_index(&self) -> &OperatorIndex {
        self.index.get_or_init(|| Arc::new(self.build_index()))
    }

    /// The binary operator registered under `alias`.
    #[must_use]
    pub fn binary_operator(&self, alias: &str) -> Option<&Arc<BinaryOp>> {
        self.binary_operators.get(alias)
    }

    /// The unary operator registered under `alias`.
    #[must_use]
    pub fn unary_operator(&self, alias: &str) -> Option<&Arc<UnaryOp>> {
        self.unary_operators.get(alias)
    }

    /// The function registered under `name`.
    #[must_use]
    pub fn function(&self, name: &str) -> Option<&Arc<FunctionOp>> {
        self.function_operators.get(name)
    }

    /// Removes the binary operator registered under `alias`.
    pub fn remove_binary_operator(&mut self, alias: &str) -> Option<Arc<BinaryOp>> {
        self.invalidate_index();
        Arc::make_mut(&mut self.binary_operators).remove(alias)
    }

    /// Removes the unary operator registered under `alias`.
    pub fn remove_unary_operator(&mut self, alias: &str) -> Option<Arc<UnaryOp>> {
        self.invalidate_index();
        Arc::make_mut(&mut self.unary_operators).remove(alias)
    }

    /// Removes the function registered under `name`.
    pub fn remove_function(&mut self, name: &str) -> Option<Arc<FunctionOp>> {
        self.invalidate_index();
        Arc::make_mut(&mut self.function_operators).remove(name)
    }

    /// Names of all registered functions, in no particular order.
    pub fn function_names(&self) -> impl Iterator<Item = &str> {
        self.function_operators.keys().map(String::as_str)
    }

    /// Aliases of all registered unary operators (`sqrt`, `!`, `-`, …), in no particular order.
    pub fn unary_operator_names(&self) -> impl Iterator<Item = &str> {
        self.unary_operators.keys().map(String::as_str)
    }

    /// Aliases of all registered binary operators (`+`, `mod`, `per`, …), in no particular
    /// order.
    pub fn binary_operator_names(&self) -> impl Iterator<Item = &str> {
        self.binary_operators.keys().map(String::as_str)
    }

    fn build_index(&self) -> OperatorIndex {
        let mut map: HashMap<char, Vec<(Box<str>, MatchedOpKind)>> = HashMap::new();
        let entries = self
            .binary_operators
            .iter()
            .map(|(k, op)| (k, MatchedOpKind::Binary(op.alias)))
            .chain(
                self.unary_operators
                    .iter()
                    .map(|(k, op)| (k, MatchedOpKind::Unary(op.alias))),
            )
            .chain(
                self.function_operators
                    .iter()
                    .map(|(k, op)| (k, MatchedOpKind::Func(op.name))),
            );
        for (pattern, kind) in entries {
            if let Some(c) = pattern.chars().next() {
                map.entry(c)
                    .or_default()
                    .push((pattern.as_str().into(), kind));
            }
        }
        for candidates in map.values_mut() {
            // Longest match first; equal-length ties resolve Binary < Unary < Func, then by pattern,
            // so the result never depends on HashMap iteration order.
            candidates.sort_unstable_by(|a, b| {
                b.0.len()
                    .cmp(&a.0.len())
                    .then_with(|| a.1.rank().cmp(&b.1.rank()))
                    .then_with(|| a.0.cmp(&b.0))
            });
        }
        let mut symbolic_by_first_char: FxHashMap<char, Vec<(Box<str>, MatchedOpKind)>> =
            FxHashMap::default();
        let mut words: FxHashMap<Box<str>, Vec<MatchedOpKind>> = FxHashMap::default();
        for (&c, candidates) in &map {
            for (pattern, kind) in candidates {
                if is_word_pattern(pattern) {
                    // Candidates are already in tie-break order, so pushing preserves it.
                    words.entry(pattern.clone()).or_default().push(*kind);
                } else {
                    symbolic_by_first_char
                        .entry(c)
                        .or_default()
                        .push((pattern.clone(), *kind));
                }
            }
        }
        let ascii_starts = map
            .keys()
            .filter(|c| c.is_ascii())
            .fold(0u128, |bits, &c| bits | 1u128 << (c as u32));
        OperatorIndex {
            symbolic_by_first_char,
            words,
            ascii_starts,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedOpKind {
    Binary(&'static str),
    Unary(&'static str),
    Func(&'static str),
}

impl MatchedOpKind {
    const fn rank(self) -> u8 {
        match self {
            Self::Binary(_) => 0,
            Self::Unary(_) => 1,
            Self::Func(_) => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_registries_share_tables_until_changed() {
        let mut changed = TokenRegistry::standard();
        let untouched = TokenRegistry::standard();
        assert!(Arc::ptr_eq(&changed.function_operators, &untouched.function_operators));
        assert!(std::ptr::eq(changed.operator_index(), untouched.operator_index()));

        let sin = changed.remove_function("sin").expect("sin is built in");
        changed.register_function_operator("sine", (*sin).clone());
        assert!(changed.function("sin").is_none());
        assert!(changed.operator_index().word_kinds("sin").is_empty());
        assert!(!changed.operator_index().word_kinds("sine").is_empty());

        // Neither the other registry nor new ones see the change.
        for other in [untouched, TokenRegistry::standard()] {
            assert!(other.function("sin").is_some());
            assert!(other.function("sine").is_none());
            assert!(!other.operator_index().word_kinds("sin").is_empty());
            assert!(other.operator_index().word_kinds("sine").is_empty());
        }
    }
}
