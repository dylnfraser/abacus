use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use crate::units::unit::UnitStyle;
use crate::units::value::Value;

/// Named values returned together by one calculation, such as the fields of a regression result.
///
/// Entries are kept sorted by key in a single contiguous vector using copy-on-write keys
/// (`Cow<'static, str>`), avoiding per-key `String` allocations, `HashMap` bucket overhead,
/// and temporary sorting allocations on display.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Hash {
    entries: Vec<(Cow<'static, str>, Value)>,
}

impl Hash {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
        }
    }

    /// Builds a `Hash` from pre-sorted static `(key, value)` pairs in a single allocation.
    #[cfg(feature = "hypothesis-tests")]
    #[must_use]
    pub(crate) fn from_sorted_pairs<const N: usize>(pairs: [(&'static str, Value); N]) -> Self {
        let mut entries = Vec::with_capacity(N);
        for (k, v) in pairs {
            entries.push((Cow::Borrowed(k), v));
        }
        debug_assert!(entries.windows(2).all(|w| w[0].0 < w[1].0));
        Self { entries }
    }

    /// Builds a `Hash` from an existing map (also available via `From<HashMap<String, Value>>`).
    #[must_use]
    pub fn from_map(values: HashMap<String, Value>) -> Self {
        let mut entries: Vec<(Cow<'static, str>, Value)> = values
            .into_iter()
            .map(|(k, v)| (Cow::Owned(k), v))
            .collect();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Self { entries }
    }

    pub fn insert(&mut self, key: impl Into<Cow<'static, str>>, value: Value) {
        let key = key.into();
        if self
            .entries
            .last()
            .is_none_or(|(k, _)| k.as_ref() < key.as_ref())
        {
            self.entries.push((key, value));
            return;
        }
        match self
            .entries
            .binary_search_by(|(k, _)| k.as_ref().cmp(key.as_ref()))
        {
            Ok(idx) => self.entries[idx].1 = value,
            Err(idx) => self.entries.insert(idx, (key, value)),
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        let idx = self
            .entries
            .binary_search_by(|(k, _)| k.as_ref().cmp(key))
            .ok()?;
        Some(&self.entries[idx].1)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|(k, v)| (k.as_ref(), v))
    }

    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn to_derived_in_place(
        &mut self,
        registry: &crate::registry::unit_registry::UnitRegistry,
    ) {
        for (_, v) in &mut self.entries {
            v.to_derived_in_place(registry);
        }
    }

    pub fn simplify_unit_display(
        &mut self,
        registry: &crate::registry::unit_registry::UnitRegistry,
    ) {
        self.simplify_unit_display_with_options(registry, true);
    }

    pub(crate) fn simplify_unit_display_with_options(
        &mut self,
        registry: &crate::registry::unit_registry::UnitRegistry,
        consolidate: bool,
    ) {
        for (_, v) in &mut self.entries {
            v.simplify_unit_display_with_options(registry, consolidate);
        }
    }

    #[must_use]
    pub fn to_display(&self) -> String {
        self.to_string()
    }

    /// Formats the hash directly into `out` without allocating.
    pub fn write_display(&self, out: &mut impl fmt::Write) -> fmt::Result {
        self.write_display_styled(out, UnitStyle::default(), false)
    }

    #[must_use]
    pub(crate) fn to_display_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(4 + self.entries.len() * 16);
        let _ = self.write_display_styled(&mut out, unit_style, false);
        out
    }

    pub(crate) fn write_display_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.write_with(out, |v, w| v.write_display_styled(w, unit_style, thousands))
    }

    /// Rounds every value to `sig_figs` significant figures.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn round_to_sig_figs(&self, sig_figs: usize) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.round_to_sig_figs(sig_figs)))
                .collect(),
        }
    }

    /// Formats all entries with `sig_figs` significant figures.
    #[cfg(feature = "sig-figs")]
    #[must_use]
    pub fn to_display_with_sig_figs(&self, sig_figs: usize) -> String {
        self.to_display_with_sig_figs_styled(sig_figs, UnitStyle::default())
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn to_display_with_sig_figs_styled(
        &self,
        sig_figs: usize,
        unit_style: UnitStyle,
    ) -> String {
        let mut out = String::with_capacity(4 + self.entries.len() * 16);
        let _ = self.write_display_with_sig_figs_styled(&mut out, sig_figs, unit_style, false);
        out
    }

    #[cfg(feature = "sig-figs")]
    pub(crate) fn write_display_with_sig_figs_styled(
        &self,
        out: &mut impl fmt::Write,
        sig_figs: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_with_sig_figs_styled(w, sig_figs, unit_style, thousands)
        })
    }

    /// Rounds every value to `decimals` decimal places.
    #[must_use]
    pub fn round_to_decimals(&self, decimals: usize) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.round_to_decimals(decimals)))
                .collect(),
        }
    }

    /// Applies unit display overrides to every value.
    #[must_use]
    pub fn with_display_override(&self, overrides: &HashMap<String, String>) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.with_display_override(overrides)))
                .collect(),
        }
    }

    /// Formats all entries with `decimals` decimal places.
    #[must_use]
    pub fn to_display_with_decimals(&self, decimals: usize) -> String {
        self.to_display_with_decimals_styled(decimals, UnitStyle::default())
    }

    pub(crate) fn to_display_with_decimals_styled(
        &self,
        decimals: usize,
        unit_style: UnitStyle,
    ) -> String {
        let mut out = String::with_capacity(4 + self.entries.len() * 16);
        let _ = self.write_display_with_decimals_styled(&mut out, decimals, unit_style, false);
        out
    }

    pub(crate) fn write_display_with_decimals_styled(
        &self,
        out: &mut impl fmt::Write,
        decimals: usize,
        unit_style: UnitStyle,
        thousands: bool,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_with_decimals_styled(w, decimals, unit_style, thousands)
        })
    }

    /// Formats all entries in scientific notation.
    #[must_use]
    pub fn to_display_scientific(&self) -> String {
        self.to_display_scientific_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_scientific_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(4 + self.entries.len() * 16);
        let _ = self.write_display_scientific_styled(&mut out, unit_style);
        out
    }

    pub(crate) fn write_display_scientific_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        self.write_with(out, |v, w| v.write_display_scientific_styled(w, unit_style))
    }

    /// Formats all entries in engineering notation.
    #[must_use]
    pub fn to_display_engineering(&self) -> String {
        self.to_display_engineering_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_engineering_styled(&self, unit_style: UnitStyle) -> String {
        let mut out = String::with_capacity(4 + self.entries.len() * 16);
        let _ = self.write_display_engineering_styled(&mut out, unit_style);
        out
    }

    pub(crate) fn write_display_engineering_styled(
        &self,
        out: &mut impl fmt::Write,
        unit_style: UnitStyle,
    ) -> fmt::Result {
        self.write_with(out, |v, w| {
            v.write_display_engineering_styled(w, unit_style)
        })
    }

    fn write_with<W: fmt::Write>(
        &self,
        out: &mut W,
        mut f: impl FnMut(&Value, &mut W) -> fmt::Result,
    ) -> fmt::Result {
        out.write_str("{ ")?;
        for (i, (k, v)) in self.entries.iter().enumerate() {
            if i > 0 {
                out.write_str(", ")?;
            }
            out.write_str(k)?;
            out.write_str(": ")?;
            f(v, out)?;
        }
        out.write_str(" }")
    }
}

impl From<HashMap<String, Value>> for Hash {
    fn from(values: HashMap<String, Value>) -> Self {
        Self::from_map(values)
    }
}

impl Default for Hash {
    fn default() -> Self {
        Self::new()
    }
}

/// Formats the entries sorted by key (stored pre-sorted, so no allocation or sort is needed).
impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{ ")?;
        for (i, (k, v)) in self.entries.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{k}: {v}")?;
        }
        f.write_str(" }")
    }
}
