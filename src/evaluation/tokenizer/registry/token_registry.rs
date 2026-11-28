use std::sync::Arc;

use crate::registry::helpers::fx_hash::{FxBuildHasher, FxHashMap};

use crate::evaluation::tokenizer::registry::{
    binary::{arithmetic::standard_binary_ops, operators::BinaryOp},
    function::{
        math::register_math, math_helpers::register_math_helpers, operators::FunctionOp,
        trig::register_trig,
    },
    unary::{general::register_general, operators::UnaryOp},
};

#[cfg(feature = "advanced-math")]
use crate::evaluation::tokenizer::registry::function::combinatorics::register_combinatorics;

#[cfg(feature = "date")]
use crate::evaluation::tokenizer::registry::function::date::register_date_functions;
#[cfg(feature = "distributions")]
use crate::evaluation::tokenizer::registry::function::distributions::register_distributions;
#[cfg(feature = "financial")]
use crate::evaluation::tokenizer::registry::function::financial::register_financial;
#[cfg(feature = "regression")]
use crate::evaluation::tokenizer::registry::function::regression::register_regression;
#[cfg(feature = "stats")]
use crate::evaluation::tokenizer::registry::function::stats::register_stats;
#[cfg(feature = "hypothesis-tests")]
use crate::evaluation::tokenizer::registry::function::{
    ci::register_ci, hypothesis::register_hypothesis,
};

/// Operators and functions known to the lexer and parser. Add entries with the `register_*`
/// methods, which keep the lexer's operator index up to date.
#[derive(Debug, Default)]
pub struct TokenRegistry {
    // Looked up for every operator token, so these use the fast Fx hasher with static keys
    // (zero key heap allocation). The standard tables are built once and shared by every
    // [`TokenRegistry::standard`]; `register_*` and `remove_*` copy on write.
    pub(crate) binary_operators: Arc<FxHashMap<&'static str, Arc<BinaryOp>>>,
    pub(crate) unary_operators: Arc<FxHashMap<&'static str, Arc<UnaryOp>>>,
    pub(crate) function_operators: Arc<FxHashMap<&'static str, Arc<FunctionOp>>>,
    /// Lexer index over all patterns, built on first use (shared, for the standard tables) and
    /// reset by the `register_*` and `remove_*` methods.
    index: std::sync::OnceLock<Arc<OperatorIndex>>,
}

/// Inline storage for the up to 3 operator kinds (`Binary`, `Unary`, `Func`) that a plain word
/// pattern can be registered under, eliminating a heap `Vec` per word in [`OperatorIndex`].
#[derive(Debug, Clone, Copy)]
struct WordKinds {
    len: u8,
    items: [MatchedOpKind; 3],
}

impl WordKinds {
    const fn new(first: MatchedOpKind) -> Self {
        Self {
            len: 1,
            items: [first, first, first],
        }
    }

    fn push(&mut self, kind: MatchedOpKind) {
        let idx = usize::from(self.len);
        if idx < self.items.len() {
            self.items[idx] = kind;
            self.len += 1;
        }
    }

    #[inline]
    fn as_slice(&self) -> &[MatchedOpKind] {
        &self.items[..usize::from(self.len)]
    }
}

/// Operator patterns grouped by first character, longest pattern first.
#[derive(Debug)]
pub struct OperatorIndex {
    /// Patterns that are not plain words (contain a symbol or `-`), by first character,
    /// longest first. Plain-word patterns live in `words` instead.
    symbolic_by_first_char: FxHashMap<char, Vec<MatchedOpKind>>,
    /// Plain-word patterns (see [`is_word_pattern`]) mapped to their kinds in tie-break order.
    words: FxHashMap<&'static str, WordKinds>,
    /// Bit `b` is set when some pattern starts with the ASCII byte `b`, so the lexer can skip
    /// both lookups for the many characters (digits, most letters) that start none.
    ascii_starts: u128,
    /// Bit `b` is set when some *symbolic* (non-word) pattern starts with the ASCII byte `b`.
    symbolic_ascii_starts: u128,
    /// Bit `b` is set when ASCII byte `b` (`*`, `/`, `^`) maps exclusively to its single-byte
    /// standard binary operator (no multi-char custom operator shares that starting byte).
    direct_binop_mask: u128,
    /// Bit `b` is set when ASCII byte `b` (`+`, `-`) maps only to its standard binary op and
    /// optional double-char unary op (`++`/`--`), enabling a direct fast path in the lexer.
    direct_signed_binop_mask: u128,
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
    #[inline]
    #[must_use]
    pub(crate) fn symbolic_candidates(&self, c: char) -> &[MatchedOpKind] {
        if !self.may_start_symbolic(c) {
            return &[];
        }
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

    /// Whether some symbolic (non-word) pattern may start with `c`.
    #[inline]
    #[must_use]
    pub(crate) fn may_start_symbolic(&self, c: char) -> bool {
        !c.is_ascii() || self.symbolic_ascii_starts & (1u128 << (c as u32)) != 0
    }

    /// Whether ASCII byte `b` (`*`, `/`, `^`) can be emitted directly as a 1-byte `BinaryOp`.
    #[inline(always)]
    #[must_use]
    pub(crate) fn is_direct_binop(&self, b: u8) -> bool {
        b < 128 && (self.direct_binop_mask & (1u128 << u32::from(b))) != 0
    }

    /// Whether ASCII byte `b` (`+`, `-`) can be emitted directly as a 1-byte `BinaryOp` when
    /// not doubled (`++`/`--`) and not a timezone offset.
    #[inline(always)]
    #[must_use]
    pub(crate) fn is_direct_signed_binop(&self, b: u8) -> bool {
        b < 128 && (self.direct_signed_binop_mask & (1u128 << u32::from(b))) != 0
    }

    /// Kinds registered for the plain-word pattern `word`, in tie-break order.
    #[inline]
    #[must_use]
    pub(crate) fn word_kinds(&self, word: &str) -> &[MatchedOpKind] {
        self.words.get(word).map_or(&[], WordKinds::as_slice)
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

    fn shared_standard() -> &'static Self {
        static STANDARD: std::sync::OnceLock<TokenRegistry> = std::sync::OnceLock::new();
        STANDARD.get_or_init(|| {
            let registry = Self::build_standard();
            registry.operator_index();
            registry
        })
    }

    /// The built-in operators and functions. Cheap: every standard registry shares one copy
    /// of the tables (and of the lexer's index over them) until it is changed.
    #[must_use]
    pub fn standard() -> Self {
        let shared = Self::shared_standard();
        Self {
            binary_operators: Arc::clone(&shared.binary_operators),
            unary_operators: Arc::clone(&shared.unary_operators),
            function_operators: Arc::clone(&shared.function_operators),
            index: shared.index.clone(),
        }
    }

    /// Whether `op` is the exact unmodified standard unary operator for its alias.
    #[inline]
    pub(crate) fn is_standard_unary(op: &Arc<UnaryOp>) -> bool {
        Self::shared_standard()
            .unary_operators
            .get(op.alias)
            .is_some_and(|std_op| Arc::ptr_eq(std_op, op))
    }

    /// Whether `op` is the exact unmodified standard function for its name.
    #[inline]
    pub(crate) fn is_standard_function(op: &Arc<FunctionOp>) -> bool {
        Self::shared_standard()
            .function_operators
            .get(op.name)
            .is_some_and(|std_op| Arc::ptr_eq(std_op, op))
    }

    #[allow(unused_mut)]
    fn build_standard() -> Self {
        let bin_ops = standard_binary_ops();
        let mut binary_map =
            FxHashMap::with_capacity_and_hasher(bin_ops.len(), FxBuildHasher::default());
        for (op, _) in bin_ops {
            binary_map.insert(op.alias, Arc::clone(op));
        }

        let unary = register_general();
        let mut unary_map =
            FxHashMap::with_capacity_and_hasher(unary.len(), FxBuildHasher::default());
        for op in unary {
            unary_map.insert(op.alias, Arc::new(op));
        }

        #[allow(unused_mut)]
        let mut func_cap: usize = 64;
        #[cfg(feature = "financial")]
        {
            func_cap += 16;
        }
        #[cfg(feature = "stats")]
        {
            func_cap += 40;
        }
        #[cfg(feature = "regression")]
        {
            func_cap += 12;
        }
        #[cfg(feature = "hypothesis-tests")]
        {
            func_cap += 20;
        }
        #[cfg(feature = "distributions")]
        {
            func_cap += 48;
        }
        #[cfg(feature = "date")]
        {
            func_cap += 24;
        }
        let mut func_map = FxHashMap::with_capacity_and_hasher(func_cap, FxBuildHasher::default());
        let mut insert_funcs = |list: Vec<FunctionOp>| {
            for op in list {
                func_map.insert(op.name, Arc::new(op));
            }
        };
        insert_funcs(register_trig());
        insert_funcs(register_math());
        #[cfg(feature = "advanced-math")]
        insert_funcs(register_combinatorics());
        insert_funcs(register_math_helpers());

        #[cfg(feature = "financial")]
        insert_funcs(register_financial());

        #[cfg(feature = "stats")]
        insert_funcs(register_stats());

        #[cfg(feature = "regression")]
        insert_funcs(register_regression());

        #[cfg(feature = "hypothesis-tests")]
        {
            insert_funcs(register_ci());
            insert_funcs(register_hypothesis());
        }

        #[cfg(feature = "distributions")]
        insert_funcs(register_distributions());

        #[cfg(feature = "date")]
        insert_funcs(register_date_functions());

        Self {
            index: std::sync::OnceLock::new(),
            binary_operators: Arc::new(binary_map),
            unary_operators: Arc::new(unary_map),
            function_operators: Arc::new(func_map),
        }
    }

    /// Registers a binary operator under `alias`. The lexer emits the registered alias, so the
    /// operator's own `alias` field is rewritten to match the key it was registered under.
    pub fn register_binary_operator(&mut self, alias: &str, mut op: BinaryOp) {
        let key = static_alias(alias, op.alias);
        op.alias = key;
        Arc::make_mut(&mut self.binary_operators).insert(key, Arc::new(op));
        self.invalidate_index();
    }

    /// Registers a unary operator under `alias` (see [`Self::register_binary_operator`]).
    pub fn register_unary_operator(&mut self, alias: &str, mut op: UnaryOp) {
        let key = static_alias(alias, op.alias);
        op.alias = key;
        Arc::make_mut(&mut self.unary_operators).insert(key, Arc::new(op));
        self.invalidate_index();
    }

    /// Registers a function under `alias` (see [`Self::register_binary_operator`]).
    pub fn register_function_operator(&mut self, alias: &str, mut op: FunctionOp) {
        let key = static_alias(alias, op.name);
        op.name = key;
        Arc::make_mut(&mut self.function_operators).insert(key, Arc::new(op));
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
        self.function_operators.keys().copied()
    }

    /// Aliases of all registered unary operators (`sqrt`, `!`, `-`, …), in no particular order.
    pub fn unary_operator_names(&self) -> impl Iterator<Item = &str> {
        self.unary_operators.keys().copied()
    }

    /// Aliases of all registered binary operators (`+`, `mod`, `per`, …), in no particular
    /// order.
    pub fn binary_operator_names(&self) -> impl Iterator<Item = &str> {
        self.binary_operators.keys().copied()
    }

    fn build_index(&self) -> OperatorIndex {
        let total = self.binary_operators.len()
            + self.unary_operators.len()
            + self.function_operators.len();
        let mut symbolic_by_first_char: FxHashMap<char, Vec<MatchedOpKind>> =
            FxHashMap::with_capacity_and_hasher(16, FxBuildHasher::default());
        let mut words: FxHashMap<&'static str, WordKinds> =
            FxHashMap::with_capacity_and_hasher(total, FxBuildHasher::default());
        let mut ascii_starts = 0u128;
        let mut symbolic_ascii_starts = 0u128;

        // Iterating Binary -> Unary -> Func inserts word kinds directly in tie-break rank order.
        let entries = self
            .binary_operators
            .values()
            .map(|op| MatchedOpKind::Binary(op.alias))
            .chain(
                self.unary_operators
                    .values()
                    .map(|op| MatchedOpKind::Unary(op.alias)),
            )
            .chain(
                self.function_operators
                    .values()
                    .map(|op| MatchedOpKind::Func(op.name)),
            );

        for kind in entries {
            let pattern = kind.pattern();
            let Some(c) = pattern.chars().next() else {
                continue;
            };
            if c.is_ascii() {
                ascii_starts |= 1u128 << (c as u32);
            }
            if is_word_pattern(pattern) {
                words
                    .entry(pattern)
                    .and_modify(|wk| wk.push(kind))
                    .or_insert_with(|| WordKinds::new(kind));
            } else {
                if c.is_ascii() {
                    symbolic_ascii_starts |= 1u128 << (c as u32);
                }
                symbolic_by_first_char.entry(c).or_default().push(kind);
            }
        }

        for candidates in symbolic_by_first_char.values_mut() {
            // Longest match first; equal-length ties resolve Binary < Unary < Func, then by pattern,
            // so the result never depends on HashMap iteration order. Insertion sort avoids pulling
            // in the generic `driftsort` machinery (~4.5 KB) for tiny 1-4 element buckets.
            for i in 1..candidates.len() {
                let key = candidates[i];
                let mut j = i;
                while j > 0 {
                    let prev = candidates[j - 1];
                    let ord = key
                        .pattern()
                        .len()
                        .cmp(&prev.pattern().len())
                        .reverse()
                        .then_with(|| key.rank().cmp(&prev.rank()))
                        .then_with(|| key.pattern().cmp(prev.pattern()));
                    if ord.is_lt() {
                        candidates[j] = prev;
                        j -= 1;
                    } else {
                        break;
                    }
                }
                candidates[j] = key;
            }
        }

        let mut direct_binop_mask = 0u128;
        for (ch, alias) in [('*', "*"), ('/', "/"), ('^', "^")] {
            if let Some(cands) = symbolic_by_first_char.get(&ch)
                && cands.as_slice() == [MatchedOpKind::Binary(alias)]
            {
                direct_binop_mask |= 1u128 << (ch as u32);
            }
        }
        let mut direct_signed_binop_mask = 0u128;
        for (ch, alias, double) in [('+', "+", "++"), ('-', "-", "--")] {
            if let Some(cands) = symbolic_by_first_char.get(&ch)
                && (cands.as_slice() == [MatchedOpKind::Binary(alias)]
                    || cands.as_slice()
                        == [MatchedOpKind::Unary(double), MatchedOpKind::Binary(alias)])
            {
                direct_signed_binop_mask |= 1u128 << (ch as u32);
            }
        }

        OperatorIndex {
            symbolic_by_first_char,
            words,
            ascii_starts,
            symbolic_ascii_starts,
            direct_binop_mask,
            direct_signed_binop_mask,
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
    #[inline]
    #[must_use]
    pub const fn pattern(self) -> &'static str {
        match self {
            Self::Binary(s) | Self::Unary(s) | Self::Func(s) => s,
        }
    }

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
        assert!(Arc::ptr_eq(
            &changed.function_operators,
            &untouched.function_operators
        ));
        assert!(std::ptr::eq(
            changed.operator_index(),
            untouched.operator_index()
        ));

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
