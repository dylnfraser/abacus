use crate::units::unit::UnitStyle;
use crate::units::value::Value;
use std::collections::HashMap;
use std::fmt;

/// Named values returned together by one calculation, such as the fields of a regression result.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Hash {
    pub values: HashMap<String, Value>,
}

impl Hash {
    #[must_use]
    pub fn new() -> Self {
        Self {
            values: HashMap::new(),
        }
    }

    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: HashMap::with_capacity(capacity),
        }
    }

    /// Builds a `Hash` from an existing map (also available via `From<HashMap<String, Value>>`).
    #[must_use]
    pub fn from_map(values: HashMap<String, Value>) -> Self {
        Self { values }
    }

    pub fn insert(&mut self, key: impl Into<String>, value: Value) {
        self.values.insert(key.into(), value);
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub(crate) fn to_derived_in_place(
        &mut self,
        registry: &crate::registry::unit_registry::UnitRegistry,
    ) {
        for v in self.values.values_mut() {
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
        for v in self.values.values_mut() {
            v.simplify_unit_display_with_options(registry, consolidate);
        }
    }

    #[must_use]
    pub fn to_display(&self) -> String {
        self.to_string()
    }

    #[must_use]
    pub(crate) fn to_display_styled(&self, unit_style: UnitStyle) -> String {
        self.render_dyn(&|v, out| v.fmt_with_style(out, true, unit_style))
    }

    /// Rounds every value to `sig_figs` significant figures.
    #[must_use]
    pub fn round_to_sig_figs(&self, sig_figs: usize) -> Self {
        let mut new_values = HashMap::with_capacity(self.values.len());
        for (k, v) in &self.values {
            new_values.insert(k.clone(), v.round_to_sig_figs(sig_figs));
        }
        Self { values: new_values }
    }

    /// Formats all entries with `sig_figs` significant figures.
    #[must_use]
    pub fn to_display_with_sig_figs(&self, sig_figs: usize) -> String {
        self.to_display_with_sig_figs_styled(sig_figs, UnitStyle::default())
    }

    pub(crate) fn to_display_with_sig_figs_styled(
        &self,
        sig_figs: usize,
        unit_style: UnitStyle,
    ) -> String {
        self.render_dyn(&|v, out| {
            out.push_str(&v.to_display_with_sig_figs_styled(sig_figs, unit_style));
            Ok(())
        })
    }

    /// Rounds every value to `decimals` decimal places.
    #[must_use]
    pub fn round_to_decimals(&self, decimals: usize) -> Self {
        let mut new_values = HashMap::with_capacity(self.values.len());
        for (k, v) in &self.values {
            new_values.insert(k.clone(), v.round_to_decimals(decimals));
        }
        Self { values: new_values }
    }

    /// Applies unit display overrides to every value.
    #[must_use]
    pub fn with_display_override(&self, overrides: &HashMap<String, String>) -> Self {
        let mut new_values = HashMap::with_capacity(self.values.len());
        for (k, v) in &self.values {
            new_values.insert(k.clone(), v.with_display_override(overrides));
        }
        Self { values: new_values }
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
        self.render_dyn(&|v, out| {
            out.push_str(&v.to_display_with_decimals_styled(decimals, unit_style));
            Ok(())
        })
    }

    /// Formats all entries in scientific notation.
    #[must_use]
    pub fn to_display_scientific(&self) -> String {
        self.to_display_scientific_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_scientific_styled(&self, unit_style: UnitStyle) -> String {
        self.render_dyn(&|v, out| {
            out.push_str(&v.to_display_scientific_styled(unit_style));
            Ok(())
        })
    }

    /// Formats all entries in engineering notation.
    #[must_use]
    pub fn to_display_engineering(&self) -> String {
        self.to_display_engineering_styled(UnitStyle::default())
    }

    pub(crate) fn to_display_engineering_styled(&self, unit_style: UnitStyle) -> String {
        self.render_dyn(&|v, out| {
            out.push_str(&v.to_display_engineering_styled(unit_style));
            Ok(())
        })
    }

    fn render_dyn(&self, f: &dyn Fn(&Value, &mut String) -> fmt::Result) -> String {
        use std::fmt::Write as _;
        let mut entries: Vec<_> = self.values.iter().collect();
        entries.sort_unstable_by_key(|&(k, _)| k);
        let mut out = String::with_capacity(4 + entries.len() * 16);
        out.push_str("{ ");
        for (i, (k, v)) in entries.into_iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{k}: ");
            let _ = f(v, &mut out);
        }
        out.push_str(" }");
        out
    }
}

impl From<HashMap<String, Value>> for Hash {
    fn from(values: HashMap<String, Value>) -> Self {
        Self { values }
    }
}

impl Default for Hash {
    fn default() -> Self {
        Self::new()
    }
}

/// Formats the entries sorted by key.
impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{ ")?;
        let mut entries: Vec<_> = self.values.iter().collect();
        // Keys are unique, so an unstable sort gives the same order.
        entries.sort_unstable_by_key(|&(k, _)| k);
        for (i, (k, v)) in entries.into_iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{k}: {v}")?;
        }
        f.write_str(" }")
    }
}
