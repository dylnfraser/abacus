use crate::units::dimensions::Dimensions;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Unit {
    pub dimensions: Dimensions,
    pub scalar: f64,
    pub offset: f64,
    pub display: UnitExpr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnitExpr {
    pub numerator: SymList,
    pub denominator: SymList,
}

/// A list of unit symbols with inline storage for zero-, one-, and two-symbol cases
/// (`km`, `m/s`, `N*m`, `m^2`), so cloning and combining typical units never touches the heap.
/// Derefs to `[Sym]`.
#[derive(Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "Vec<Sym>", into = "Vec<Sym>"))]
pub enum SymList {
    #[default]
    Empty,
    One(Sym),
    Two([Sym; 2]),
    Many(Vec<Sym>),
}

impl SymList {
    #[must_use]
    pub const fn new() -> Self {
        Self::Empty
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Sym] {
        self
    }

    /// Creates an empty list that can hold `n` symbols without reallocating.
    #[must_use]
    pub fn with_capacity(n: usize) -> Self {
        if n <= 2 {
            Self::Empty
        } else {
            Self::Many(Vec::with_capacity(n))
        }
    }

    pub fn push(&mut self, sym: Sym) {
        match std::mem::take(self) {
            Self::Empty => *self = Self::One(sym),
            Self::One(first) => *self = Self::Two([first, sym]),
            Self::Two([a, b]) => *self = Self::Many(vec![a, b, sym]),
            Self::Many(mut v) => {
                v.push(sym);
                *self = Self::Many(v);
            }
        }
    }

    pub fn extend_from_slice(&mut self, syms: &[Sym]) {
        match syms {
            [] => {}
            [only] => self.push(only.clone()),
            [a, b] if matches!(self, Self::Empty) => *self = Self::Two([a.clone(), b.clone()]),
            _ => {
                let mut v = self.take_vec(syms.len());
                v.extend_from_slice(syms);
                *self = Self::Many(v);
            }
        }
    }

    /// Removes and returns the symbol at `index`, shifting later symbols left.
    ///
    /// # Panics
    /// If `index` is out of bounds.
    pub fn remove(&mut self, index: usize) -> Sym {
        match self {
            Self::One(_) if index == 0 => match std::mem::take(self) {
                Self::One(sym) => sym,
                _ => unreachable!(),
            },
            Self::Two(_) if index < 2 => match std::mem::take(self) {
                Self::Two([a, b]) => {
                    if index == 0 {
                        *self = Self::One(b);
                        a
                    } else {
                        *self = Self::One(a);
                        b
                    }
                }
                _ => unreachable!(),
            },
            Self::Many(v) => {
                let sym = v.remove(index);
                if v.len() == 2 {
                    let b = v.pop().expect("two elements");
                    let a = v.pop().expect("two elements");
                    *self = Self::Two([a, b]);
                } else if v.len() == 1 {
                    *self = Self::One(v.pop().expect("one element"));
                }
                sym
            }
            _ => panic!("SymList::remove index {index} out of bounds"),
        }
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Sym) -> bool) {
        match self {
            Self::Empty => {}
            Self::One(sym) => {
                if !keep(sym) {
                    *self = Self::Empty;
                }
            }
            Self::Two(_) => {
                let Self::Two([a, b]) = std::mem::take(self) else {
                    unreachable!()
                };
                match (keep(&a), keep(&b)) {
                    (true, true) => *self = Self::Two([a, b]),
                    (true, false) => *self = Self::One(a),
                    (false, true) => *self = Self::One(b),
                    (false, false) => *self = Self::Empty,
                }
            }
            Self::Many(v) => {
                v.retain(|s| keep(s));
                match v.len() {
                    0 => *self = Self::Empty,
                    1 => *self = Self::One(v.pop().expect("one element")),
                    2 => {
                        let b = v.pop().expect("two elements");
                        let a = v.pop().expect("two elements");
                        *self = Self::Two([a, b]);
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::Empty;
    }

    /// Moves the symbols into a `Vec` with room for `extra` more.
    fn take_vec(&mut self, extra: usize) -> Vec<Sym> {
        match std::mem::take(self) {
            Self::Empty => Vec::with_capacity(extra),
            Self::One(sym) => {
                let mut v = Vec::with_capacity(1 + extra);
                v.push(sym);
                v
            }
            Self::Two([a, b]) => {
                let mut v = Vec::with_capacity(2 + extra);
                v.push(a);
                v.push(b);
                v
            }
            Self::Many(v) => v,
        }
    }

    /// The concatenation of two lists, sharing symbols (no allocation unless the result has
    /// three or more symbols).
    #[must_use]
    pub fn concat(a: &[Sym], b: &[Sym]) -> Self {
        match (a, b) {
            ([], []) => Self::Empty,
            ([only], []) | ([], [only]) => Self::One(only.clone()),
            ([x, y], []) | ([], [x, y]) | ([x], [y]) => Self::Two([x.clone(), y.clone()]),
            _ => {
                let mut v = Vec::with_capacity(a.len() + b.len());
                v.extend_from_slice(a);
                v.extend_from_slice(b);
                Self::Many(v)
            }
        }
    }
}

impl std::ops::Deref for SymList {
    type Target = [Sym];
    #[inline]
    fn deref(&self) -> &[Sym] {
        match self {
            Self::Empty => &[],
            Self::One(sym) => std::slice::from_ref(sym),
            Self::Two(pair) => pair.as_slice(),
            Self::Many(v) => v,
        }
    }
}

impl std::ops::DerefMut for SymList {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Sym] {
        match self {
            Self::Empty => &mut [],
            Self::One(sym) => std::slice::from_mut(sym),
            Self::Two(pair) => pair.as_mut_slice(),
            Self::Many(v) => v,
        }
    }
}

impl PartialEq for SymList {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for SymList {}

impl std::fmt::Debug for SymList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl From<Vec<Sym>> for SymList {
    fn from(mut v: Vec<Sym>) -> Self {
        match v.len() {
            0 => Self::Empty,
            1 => Self::One(v.pop().expect("one element")),
            2 => {
                let b = v.pop().expect("two elements");
                let a = v.pop().expect("two elements");
                Self::Two([a, b])
            }
            _ => Self::Many(v),
        }
    }
}

impl From<SymList> for Vec<Sym> {
    fn from(list: SymList) -> Self {
        match list {
            SymList::Empty => Vec::new(),
            SymList::One(sym) => vec![sym],
            SymList::Two([a, b]) => vec![a, b],
            SymList::Many(v) => v,
        }
    }
}

impl From<Vec<String>> for SymList {
    fn from(v: Vec<String>) -> Self {
        v.into_iter().map(Sym::from).collect()
    }
}

impl FromIterator<Sym> for SymList {
    fn from_iter<I: IntoIterator<Item = Sym>>(iter: I) -> Self {
        let iter = iter.into_iter();
        let (lower, _) = iter.size_hint();
        let mut list = Self::with_capacity(lower);
        for sym in iter {
            list.push(sym);
        }
        list
    }
}

impl<'a> IntoIterator for &'a SymList {
    type Item = &'a Sym;
    type IntoIter = std::slice::Iter<'a, Sym>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Maximum UTF-8 byte length stored inline in [`Sym`] without heap allocation.
/// Covers 100% of standard unit symbols (longest is 13 bytes) while keeping
/// `size_of::<Sym>() == 16` and `size_of::<SymList>() == 24`.
const SYM_INLINE_CAP: usize = 14;

#[derive(Clone)]
enum SymRepr {
    Inline {
        len: u8,
        buf: [u8; SYM_INLINE_CAP],
    },
    /// Thin 8-byte pointer so `SymRepr` stays 16 bytes (equal to `Arc<str>`).
    Heap(Arc<Box<str>>),
}

/// An immutable, cheaply clonable unit symbol (`m`, `km`, `m^0.5`).
///
/// Symbols up to 14 UTF-8 bytes are stored inline (zero heap allocations and zero
/// atomic refcount traffic on clone/drop); longer symbols fall back to shared heap
/// storage. Derefs to `str` and compares equal to `&str` / `String`.
#[derive(Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "String", into = "String"))]
pub struct Sym(SymRepr);

const _: () = assert!(std::mem::size_of::<Sym>() == 16);
const _: () = assert!(std::mem::size_of::<SymList>() <= 40);

impl Sym {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            SymRepr::Inline { len, buf } => {
                // Only valid UTF-8 slices of length <= SYM_INLINE_CAP are ever stored.
                std::str::from_utf8(&buf[..usize::from(*len)]).unwrap_or_default()
            }
            SymRepr::Heap(s) => s,
        }
    }

    fn from_str_slice(s: &str) -> Self {
        if s.len() <= SYM_INLINE_CAP {
            let mut buf = [0u8; SYM_INLINE_CAP];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            #[allow(clippy::cast_possible_truncation)]
            Self(SymRepr::Inline {
                len: s.len() as u8,
                buf,
            })
        } else {
            Self(SymRepr::Heap(Arc::new(s.into())))
        }
    }
}

impl PartialEq for Sym {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Sym {}

impl PartialOrd for Sym {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Sym {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::hash::Hash for Sym {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl std::ops::Deref for Sym {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for Sym {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::borrow::Borrow<str> for Sym {
    #[inline]
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Debug for Sym {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl std::fmt::Display for Sym {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&str> for Sym {
    #[inline]
    fn from(s: &str) -> Self {
        Self::from_str_slice(s)
    }
}

impl From<&String> for Sym {
    #[inline]
    fn from(s: &String) -> Self {
        Self::from_str_slice(s.as_str())
    }
}

impl From<String> for Sym {
    #[inline]
    fn from(s: String) -> Self {
        if s.len() <= SYM_INLINE_CAP {
            Self::from_str_slice(&s)
        } else {
            Self(SymRepr::Heap(Arc::new(s.into_boxed_str())))
        }
    }
}

impl From<Sym> for String {
    fn from(s: Sym) -> Self {
        s.as_str().to_string()
    }
}

impl PartialEq<str> for Sym {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Sym {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for Sym {
    #[inline]
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialEq<Sym> for str {
    #[inline]
    fn eq(&self, other: &Sym) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<Sym> for &str {
    #[inline]
    fn eq(&self, other: &Sym) -> bool {
        *self == other.as_str()
    }
}

impl PartialEq<Sym> for String {
    #[inline]
    fn eq(&self, other: &Sym) -> bool {
        self.as_str() == other.as_str()
    }
}

/// Integer exponents up to this magnitude are stored as repeated symbols (`m*m*m`),
/// larger or fractional exponents as a single `base^exp` entry.
const MAX_REPEATED_EXPONENT: f64 = 8.0;

/// Longest numerator + denominator symbol list kept as written by [`UnitExpr::multiply`] and
/// [`UnitExpr::divide`] before repeated bases are merged into powers.
const MAX_UNCOMPACTED_SYMBOLS: usize = 16;

/// Parses a unit exponent: a plain number (`2`, `-1.5`, `0.5`) or a parenthesized
/// rational (`(1/3)`, `(-2/7)`). Returns `None` for NaN, infinite or unparseable input.
#[must_use]
pub fn parse_exponent(s: &str) -> Option<f64> {
    if s.is_empty() || s.len() > 32 {
        return None;
    }
    let value = if let Some(inner) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        if let Some((p, q)) = inner.split_once('/') {
            let p: f64 = p.trim().parse().ok()?;
            let q: f64 = q.trim().parse().ok()?;
            if q == 0.0 {
                return None;
            }
            p / q
        } else {
            inner.trim().parse().ok()?
        }
    } else {
        s.parse().ok()?
    };
    value.is_finite().then_some(value)
}

/// Displays an exponent exactly as [`format_exponent`] formats it, without allocating.
pub(crate) struct ExponentDisplay(pub f64);

impl std::fmt::Display for ExponentDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let e = self.0;
        let rounded = e.round();
        if (e - rounded).abs() < 1e-9 {
            return write!(f, "{rounded}");
        }
        let millis = e * 1000.0;
        if (millis - millis.round()).abs() < 1e-9 {
            return write!(f, "{}", millis.round() / 1000.0);
        }
        for q in 2..=12_i32 {
            let p = e * f64::from(q);
            if (p - p.round()).abs() < 1e-9 {
                return write!(f, "({}/{q})", p.round());
            }
        }
        write!(f, "{e}")
    }
}

/// Splits `base^exp` into its base symbol and exponent; plain symbols have exponent 1.
fn split_power(sym: &str) -> (&str, f64) {
    if let Some((base, exp)) = sym.rsplit_once('^')
        && !base.is_empty()
        && let Some(e) = parse_exponent(exp)
    {
        return (base, e);
    }
    (sym, 1.0)
}

/// Stack-backed exponent accumulator for [`UnitExpr::exponents`] (avoids heap allocation for
/// up to 8 distinct base symbols, covering virtually all physical unit expressions).
enum SmallExponents<'a> {
    Inline {
        buf: [(&'a str, f64); 8],
        len: usize,
    },
    Heap(Vec<(&'a str, f64)>),
}

impl<'a> SmallExponents<'a> {
    fn new() -> Self {
        Self::Inline {
            buf: [("", 0.0); 8],
            len: 0,
        }
    }

    fn as_slice(&self) -> &[(&'a str, f64)] {
        match self {
            Self::Inline { buf, len } => &buf[..*len],
            Self::Heap(v) => v,
        }
    }

    fn as_mut_slice(&mut self) -> &mut [(&'a str, f64)] {
        match self {
            Self::Inline { buf, len } => &mut buf[..*len],
            Self::Heap(v) => v,
        }
    }

    fn push(&mut self, item: (&'a str, f64)) {
        match self {
            Self::Inline { buf, len } => {
                if *len < buf.len() {
                    buf[*len] = item;
                    *len += 1;
                } else {
                    let mut v = Vec::with_capacity(16);
                    v.extend_from_slice(&buf[..*len]);
                    v.push(item);
                    *self = Self::Heap(v);
                }
            }
            Self::Heap(v) => v.push(item),
        }
    }
}

impl UnitExpr {
    #[must_use]
    pub fn dimensionless() -> Self {
        Self {
            numerator: SymList::Empty,
            denominator: SymList::Empty,
        }
    }

    pub fn single(unit: impl Into<Sym>) -> Self {
        Self {
            numerator: SymList::One(unit.into()),
            denominator: SymList::Empty,
        }
    }

    #[must_use]
    pub fn multiply(&self, rhs: &Self) -> Self {
        Self {
            numerator: SymList::concat(&self.numerator, &rhs.numerator),
            denominator: SymList::concat(&self.denominator, &rhs.denominator),
        }
        .compacted_if_long()
    }

    #[must_use]
    pub fn divide(&self, rhs: &Self) -> Self {
        Self {
            numerator: SymList::concat(&self.numerator, &rhs.denominator),
            denominator: SymList::concat(&self.denominator, &rhs.numerator),
        }
        .compacted_if_long()
    }

    /// Keeps long products (`m m m m …`, `x * m * m * …`) bounded: once the symbol lists exceed
    /// [`MAX_UNCOMPACTED_SYMBOLS`], identical bases are merged into a single `base^n` entry.
    /// Without this every `*`/`/` copies the whole growing list, making `n` repeated units
    /// O(n²); with it each step copies at most a constant number of symbols per distinct base.
    fn compacted_if_long(self) -> Self {
        if self.numerator.len() + self.denominator.len() <= MAX_UNCOMPACTED_SYMBOLS {
            return self;
        }
        let exps = self.exponents();
        let mut expr = Self::dimensionless();
        for &(base, e) in exps.as_slice() {
            if e.abs() < 1e-9 {
                continue;
            }
            let target = if e > 0.0 {
                &mut expr.numerator
            } else {
                &mut expr.denominator
            };
            let mag = e.abs();
            if (mag - 1.0).abs() < 1e-9 {
                target.push(Sym::from(base));
            } else {
                target.push(format!("{base}^{}", ExponentDisplay(mag)).into());
            }
        }
        expr
    }

    /// Whether this expression is exactly the single symbol `sym`.
    #[must_use]
    pub fn is_single(&self, sym: &str) -> bool {
        self.denominator.is_empty() && self.numerator.len() == 1 && self.numerator[0] == sym
    }

    /// Whether this expression is a single plain symbol with no denominator or exponent:
    /// `atm`, but not `m^2` or `m/s`.
    #[must_use]
    pub fn is_atomic(&self) -> bool {
        self.denominator.is_empty() && self.numerator.len() == 1 && !self.numerator[0].contains('^')
    }

    /// Collects `(base, exponent)` pairs in order of first appearance, with
    /// numerator entries counted positively and denominator entries negatively.
    /// The largest absolute exponent of any base symbol (`m^3/s` -> 3).
    #[must_use]
    pub(crate) fn max_abs_exponent(&self) -> f64 {
        self.exponents()
            .as_slice()
            .iter()
            .fold(0.0, |m: f64, &(_, e)| m.max(e.abs()))
    }

    fn exponents(&self) -> SmallExponents<'_> {
        let mut out = SmallExponents::new();
        let terms = self
            .numerator
            .iter()
            .map(|s| (s, 1.0))
            .chain(self.denominator.iter().map(|s| (s, -1.0)));
        for (sym, sign) in terms {
            let (base, e) = split_power(sym);
            if let Some(entry) = out.as_mut_slice().iter_mut().find(|(b, _)| *b == base) {
                entry.1 += sign * e;
            } else {
                out.push((base, sign * e));
            }
        }
        out
    }

    fn from_exponents(exps: &[(&str, f64)]) -> Self {
        let mut expr = Self::dimensionless();
        for &(base, e) in exps {
            if e.abs() < 1e-9 {
                continue;
            }
            let target = if e > 0.0 {
                &mut expr.numerator
            } else {
                &mut expr.denominator
            };
            let mag = e.abs();
            if (mag - mag.round()).abs() < 1e-9 && mag <= MAX_REPEATED_EXPONENT {
                let sym = Sym::from(base);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                for _ in 0..(mag.round() as usize) {
                    target.push(sym.clone());
                }
            } else {
                target.push(format!("{base}^{}", ExponentDisplay(mag)).into());
            }
        }
        expr
    }

    /// Raises every unit in this expression to `exp` (`(m^2/s)^0.5` → `m/s^0.5`).
    #[must_use]
    pub fn powf(&self, exp: f64) -> Self {
        let mut exps = self.exponents();
        for (_, e) in exps.as_mut_slice() {
            *e *= exp;
        }
        Self::from_exponents(exps.as_slice())
    }

    /// Cancels identical symbols between numerator and denominator and merges
    /// powers of the same base (`m^9*m` → `m^10`, `m^0.5*m^0.5` → `m`).
    #[must_use]
    pub fn simplified(mut self) -> Self {
        if self
            .numerator
            .iter()
            .chain(self.denominator.iter())
            .any(|s| s.contains('^'))
        {
            return Self::from_exponents(self.exponents().as_slice());
        }

        let mut numerator_index = 0;

        while numerator_index < self.numerator.len() {
            if let Some(denominator_index) = self
                .denominator
                .iter()
                .position(|unit| unit == &self.numerator[numerator_index])
            {
                self.numerator.remove(numerator_index);
                self.denominator.remove(denominator_index);
            } else {
                numerator_index += 1;
            }
        }

        self
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.numerator.is_empty() && self.denominator.is_empty()
    }

    #[must_use]
    pub fn render(&self) -> String {
        self.to_string()
    }

    #[must_use]
    pub fn render_numerator(&self) -> String {
        UnitList(&self.numerator).to_string()
    }

    #[must_use]
    pub fn render_denominator(&self) -> String {
        UnitList(&self.denominator).to_string()
    }
}

/// How units with a denominator are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UnitStyle {
    /// Always as a fraction: `m/s`, `1/cm`.
    Fractional,
    /// A fraction when there is something to divide (`m/s`), negative powers when there is
    /// not (`cm^-1`, `m^-1*s^-1`).
    #[default]
    Mixed,
    /// Always as powers: `m*s^-1`, `cm^-1`.
    Exponential,
}

impl UnitExpr {
    /// Writes this expression in `style`. `Display` uses [`UnitStyle::Mixed`].
    pub fn write_styled(&self, f: &mut impl std::fmt::Write, style: UnitStyle) -> std::fmt::Result {
        let numerator = UnitList(&self.numerator);
        let denominator = UnitList(&self.denominator);
        let reciprocal = ReciprocalList(&self.denominator);
        match (
            self.numerator.is_empty(),
            self.denominator.is_empty(),
            style,
        ) {
            (true, true, _) => Ok(()),
            // A lone `$` is written before the amount (`$5`); everywhere else it is `USD`.
            (false, true, _) if self.is_single("$") => f.write_str("$"),
            (false, true, _) => write!(f, "{numerator}"),
            // `/` binds only to the next symbol, so a denominator of several units is grouped
            // (`W/(m*K)`, not `W/m*K`, which reads back as `W*K/m`).
            (true, false, UnitStyle::Fractional) if denominator.has_several_bases() => {
                write!(f, "1/({denominator})")
            }
            (true, false, UnitStyle::Fractional) => write!(f, "1/{denominator}"),
            (true, false, _) => write!(f, "{reciprocal}"),
            (false, false, UnitStyle::Exponential) => write!(f, "{numerator}*{reciprocal}"),
            (false, false, _) if denominator.has_several_bases() => {
                write!(f, "{numerator}/({denominator})")
            }
            (false, false, _) => write!(f, "{numerator}/{denominator}"),
        }
    }

    /// This expression as a string in `style`.
    #[must_use]
    pub fn render_styled(&self, style: UnitStyle) -> String {
        let mut out = String::new();
        let _ = self.write_styled(&mut out, style);
        out
    }
}

impl std::fmt::Display for UnitExpr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.write_styled(f, UnitStyle::Mixed)
    }
}

/// A symbol as written inside a compound unit or power. `$` is only read as a currency directly
/// before an amount (`$5`), so `$^2` or `m*$` would read back as `($5)^2`; those use `USD`.
fn in_compound(sym: &str) -> std::borrow::Cow<'_, str> {
    match sym.strip_prefix('$') {
        Some(rest) if rest.is_empty() || rest.starts_with('^') => format!("USD{rest}").into(),
        _ => sym.into(),
    }
}

/// Renders a list of unit symbols, collapsing repeats into exponents (`m*m` → `m^2`).
struct UnitList<'a>(&'a [Sym]);

impl UnitList<'_> {
    /// Whether this list renders as more than one factor (`m*K`, not `m^2`).
    fn has_several_bases(&self) -> bool {
        self.0.iter().any(|u| *u != self.0[0])
    }
}

impl std::fmt::Display for UnitList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let units = self.0;
        // Unit lists are short; a linear scan avoids allocating a HashMap per render.
        for (i, unit) in units.iter().enumerate() {
            if units[..i].contains(unit) {
                continue;
            }
            if i > 0 {
                write!(f, "*")?;
            }
            let count = units[i..].iter().filter(|u| *u == unit).count();
            let unit = in_compound(unit.as_str());
            if count == 1 {
                write!(f, "{unit}")?;
            } else {
                write!(f, "{unit}^{count}")?;
            }
        }
        Ok(())
    }
}

/// Renders a denominator on its own as negative powers, collapsing repeats and folding in
/// written exponents (`[cm]` → `cm^-1`, `[m, m^2]` → `m^-3`, `[m^(1/3)]` → `m^(-1/3)`).
struct ReciprocalList<'a>(&'a [Sym]);

impl std::fmt::Display for ReciprocalList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let units = self.0;
        let mut first = true;
        for (i, unit) in units.iter().enumerate() {
            let (base, _) = split_power(unit.as_str());
            if units[..i].iter().any(|u| split_power(u.as_str()).0 == base) {
                continue;
            }
            let total: f64 = units[i..]
                .iter()
                .map(|u| split_power(u.as_str()))
                .filter(|(b, _)| *b == base)
                .map(|(_, e)| e)
                .sum();
            if !first {
                write!(f, "*")?;
            }
            first = false;
            write!(f, "{}^{}", in_compound(base), ExponentDisplay(-total))?;
        }
        Ok(())
    }
}

/// Largest scale ratio between two units that may be merged for display. Beyond this,
/// converting into the leading unit produces amounts that round to zero or show
/// spurious precision (`au*cm`), so the units are left as written.
const MAX_CONSOLIDATION_RATIO: f64 = 1e6;

/// Whether a unit has a fixed, well-defined conversion factor that makes it safe to
/// fold into another unit of the same dimension purely for display.
fn is_consolidatable(sym: &str, unit: &Unit) -> bool {
    !unit.dimensions.is_dimensionless()
        && unit.dimensions != crate::units::dimensions::Dimensions::CURRENCY
        && unit.offset == 0.0
        && unit.scalar.is_finite()
        && unit.scalar > 0.0
        && !crate::registry::units::temporal_units::is_business_day_symbol(sym)
}

impl Unit {
    /// Simplifies this unit's display: cancels same-dimension units between numerator and
    /// denominator (`km/m` → dimensionless), relabels same-dimension units to the leading one
    /// (`m*ft` → `m^2`), and merges powers. The scalar is recomputed from the final display
    /// when every symbol is known, avoiding accumulated rounding noise.
    pub fn simplify_display_with(&self, lookup: impl Fn(&str) -> Option<Arc<Unit>>) -> Unit {
        self.simplify_display_with_options(lookup, true)
    }

    /// Simplifies the display expression. When `consolidate` is false, units of the same
    /// dimension are kept as written (used when the user explicitly requested a unit).
    pub(crate) fn simplify_display_with_options(
        &self,
        lookup: impl Fn(&str) -> Option<Arc<Unit>>,
        consolidate: bool,
    ) -> Unit {
        // Fast path: empty or single plain atomic unit cannot cancel or consolidate.
        if self.display.is_empty()
            || (self.display.is_atomic() && self.display.numerator[0] != "dimensionless")
        {
            return self.clone();
        }
        let mut scalar = self.scalar;
        let mut display = self.display.clone();
        display.numerator.retain(|u| u != "dimensionless");
        display.denominator.retain(|u| u != "dimensionless");
        let mut display = display.simplified();

        // Cancel numerator/denominator pairs that share a dimension, preserving symbol order.
        let mut num_idx = 0;
        while num_idx < display.numerator.len() {
            let matched = lookup(&display.numerator[num_idx]).and_then(|un1| {
                display
                    .denominator
                    .iter()
                    .enumerate()
                    .find_map(|(den_idx, sym)| {
                        let un2 = lookup(sym)?;
                        (un1.dimensions == un2.dimensions
                            && un1.scalar.is_finite()
                            && un1.scalar != 0.0
                            && un2.scalar.is_finite())
                        .then(|| (den_idx, un2.scalar / un1.scalar))
                    })
            });
            if let Some((den_idx, ratio)) = matched {
                scalar *= ratio;
                display.numerator.remove(num_idx);
                display.denominator.remove(den_idx);
            } else {
                num_idx += 1;
            }
        }

        if consolidate {
            consolidate_same_dimension(&mut display.numerator, &lookup, &mut scalar, false);
            consolidate_same_dimension(&mut display.denominator, &lookup, &mut scalar, true);
        }
        let display = display.simplified();

        if let Some(exact) = scalar_from_display(&display, &lookup)
            && exact.is_finite()
            && exact != 0.0
            && relative_close(exact, scalar, 1e-9)
        {
            scalar = exact;
        }

        Unit {
            dimensions: self.dimensions,
            scalar,
            offset: self.offset,
            display,
        }
    }

    #[must_use]
    pub fn is_compatible_with(&self, other: &Self) -> bool {
        self.dimensions == other.dimensions
    }

    #[must_use]
    pub fn is_affine(&self) -> bool {
        self.offset != 0.0
    }

    #[must_use]
    pub fn dimensionless() -> Self {
        Self {
            dimensions: Dimensions::DIMENSIONLESS,
            scalar: 1.0,
            offset: 0.0,
            display: UnitExpr::dimensionless(),
        }
    }

    pub fn dimensionless_arc_ref() -> &'static Arc<Self> {
        static DIMENSIONLESS: std::sync::OnceLock<Arc<Unit>> = std::sync::OnceLock::new();
        DIMENSIONLESS.get_or_init(|| Arc::new(Self::dimensionless()))
    }

    #[must_use]
    pub fn dimensionless_arc() -> Arc<Self> {
        Arc::clone(Self::dimensionless_arc_ref())
    }

    #[must_use]
    pub fn is_dimensionless(&self) -> bool {
        self.dimensions == Dimensions::DIMENSIONLESS
    }

    /// Whether this is a plain dimensionless unit with no display (a bare number).
    #[must_use]
    pub fn is_plain_number(&self) -> bool {
        self.is_dimensionless() && self.display.is_empty() && self.scalar == 1.0
    }

    #[must_use]
    pub fn is_percent(&self) -> bool {
        self.is_dimensionless()
            && self.display.denominator.is_empty()
            && self.display.numerator.len() == 1
            && matches!(
                self.display.numerator[0].as_str(),
                "%" | "+%" | "percent" | "pct"
            )
    }

    #[must_use]
    pub fn is_business_day_unit(&self) -> bool {
        self.dimensions == Dimensions::TIME
            && self.display.denominator.is_empty()
            && self.display.numerator.len() == 1
            && matches!(
                self.display.numerator[0].as_str(),
                "business_days"
                    | "bdays"
                    | "workdays"
                    | "business_day"
                    | "business day"
                    | "business days"
                    | "workday"
                    | "work day"
                    | "work days"
                    | "work_day"
                    | "work_days"
                    | "working day"
                    | "working days"
                    | "working_day"
                    | "working_days"
                    | "bday"
            )
    }

    #[must_use]
    pub fn is_standard_duration_unit(&self) -> bool {
        self.dimensions == Dimensions::TIME
            && self.display.denominator.is_empty()
            && match self.display.numerator.as_slice() {
                [] => true,
                [s] => matches!(
                    s.as_str(),
                    "s" | "h" | "min" | "d" | "minute" | "hour" | "second" | "day"
                ),
                _ => false,
            }
    }
}

fn relative_close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs())
}

/// Number of direct-mapped slots in the per-thread compound-unit (`*` / `/`) cache.
const COMPOUND_CACHE_SLOTS: usize = 64;

struct CompoundEntry {
    lhs: Arc<Unit>,
    rhs: Arc<Unit>,
    is_div: bool,
    result: Arc<Unit>,
}

thread_local! {
    static COMPOUND_UNIT_CACHE: std::cell::RefCell<[Option<CompoundEntry>; COMPOUND_CACHE_SLOTS]> =
        const { std::cell::RefCell::new([const { None }; COMPOUND_CACHE_SLOTS]) };
}

#[inline]
fn compound_cache_slot(lhs: &Arc<Unit>, rhs: &Arc<Unit>, is_div: bool) -> usize {
    let a = Arc::as_ptr(lhs) as usize >> 4;
    let b = (Arc::as_ptr(rhs) as usize >> 4).rotate_left(7);
    (a ^ b ^ (usize::from(is_div) * 37)) & (COMPOUND_CACHE_SLOTS - 1)
}

/// Returns `lhs * rhs` as a cached `Arc<Unit>`, avoiding per-eval heap allocation for repeated
/// compound unit products (`N * m`, `kg * m/s^2`, `m * m`). Strong `Arc` keys guarantee no ABA.
pub(crate) fn cached_unit_mul(
    lhs: &Arc<Unit>,
    rhs: &Arc<Unit>,
) -> Result<Arc<Unit>, crate::AbacusError> {
    let slot = compound_cache_slot(lhs, rhs, false);
    if let Ok(Some(hit)) = COMPOUND_UNIT_CACHE.try_with(|c| {
        c.borrow()[slot]
            .as_ref()
            .filter(|e| !e.is_div && Arc::ptr_eq(&e.lhs, lhs) && Arc::ptr_eq(&e.rhs, rhs))
            .map(|e| Arc::clone(&e.result))
    }) {
        return Ok(hit);
    }
    let dimensions = lhs
        .dimensions
        .checked_add(rhs.dimensions)
        .ok_or(crate::AbacusError::ExponentLimitExceeded)?;
    let result = Arc::new(Unit {
        scalar: lhs.scalar * rhs.scalar,
        offset: 0.0,
        dimensions,
        display: lhs.display.multiply(&rhs.display),
    });
    let _ = COMPOUND_UNIT_CACHE.try_with(|c| {
        if let Ok(mut table) = c.try_borrow_mut() {
            table[slot] = Some(CompoundEntry {
                lhs: Arc::clone(lhs),
                rhs: Arc::clone(rhs),
                is_div: false,
                result: Arc::clone(&result),
            });
        }
    });
    Ok(result)
}

/// Returns `lhs / rhs` as a cached `Arc<Unit>`, avoiding per-eval heap allocation for repeated
/// compound unit quotients (`km / h`, `m / s`, `m / s^2`).
pub(crate) fn cached_unit_div(
    lhs: &Arc<Unit>,
    rhs: &Arc<Unit>,
) -> Result<Arc<Unit>, crate::AbacusError> {
    let slot = compound_cache_slot(lhs, rhs, true);
    if let Ok(Some(hit)) = COMPOUND_UNIT_CACHE.try_with(|c| {
        c.borrow()[slot]
            .as_ref()
            .filter(|e| e.is_div && Arc::ptr_eq(&e.lhs, lhs) && Arc::ptr_eq(&e.rhs, rhs))
            .map(|e| Arc::clone(&e.result))
    }) {
        return Ok(hit);
    }
    let dimensions = lhs
        .dimensions
        .checked_sub(rhs.dimensions)
        .ok_or(crate::AbacusError::ExponentLimitExceeded)?;
    let no_display;
    let (lhs_display, lhs_scalar) = if lhs.is_percent() {
        no_display = UnitExpr::dimensionless();
        (&no_display, 1.0)
    } else {
        (&lhs.display, lhs.scalar)
    };
    let result = Arc::new(Unit {
        scalar: lhs_scalar / rhs.scalar,
        offset: 0.0,
        dimensions,
        display: lhs_display.divide(&rhs.display),
    });
    let _ = COMPOUND_UNIT_CACHE.try_with(|c| {
        if let Ok(mut table) = c.try_borrow_mut() {
            table[slot] = Some(CompoundEntry {
                lhs: Arc::clone(lhs),
                rhs: Arc::clone(rhs),
                is_div: true,
                result: Arc::clone(&result),
            });
        }
    });
    Ok(result)
}

const POW_CACHE_SLOTS: usize = 32;

struct PowUnitEntry {
    base: Arc<Unit>,
    exp_bits: u64,
    result: Arc<Unit>,
}

thread_local! {
    static POW_UNIT_CACHE: std::cell::RefCell<[Option<PowUnitEntry>; POW_CACHE_SLOTS]> =
        const { std::cell::RefCell::new([const { None }; POW_CACHE_SLOTS]) };
}

/// Returns `base^exp` as a cached `Arc<Unit>`, avoiding per-eval heap allocation for repeated
/// powered units (`s^2`, `m^2`, `m^3`, `s^-1`, `m^0.5`). Strong `Arc` keys guarantee no ABA.
pub(crate) fn cached_unit_pow(
    base: &Arc<Unit>,
    exp: f64,
    dimensions: Dimensions,
    scalar: f64,
) -> Arc<Unit> {
    let exp_bits = exp.to_bits();
    let ptr = Arc::as_ptr(base) as usize >> 4;
    let slot = (ptr ^ ((exp_bits >> 48) as usize)) & (POW_CACHE_SLOTS - 1);
    if let Ok(Some(hit)) = POW_UNIT_CACHE.try_with(|c| {
        c.borrow()[slot]
            .as_ref()
            .filter(|e| e.exp_bits == exp_bits && Arc::ptr_eq(&e.base, base))
            .map(|e| Arc::clone(&e.result))
    }) {
        return hit;
    }
    let result = Arc::new(Unit {
        scalar,
        offset: 0.0,
        dimensions,
        display: base.display.powf(exp),
    });
    let _ = POW_UNIT_CACHE.try_with(|c| {
        if let Ok(mut table) = c.try_borrow_mut() {
            table[slot] = Some(PowUnitEntry {
                base: Arc::clone(base),
                exp_bits,
                result: Arc::clone(&result),
            });
        }
    });
    result
}

/// Relabels units in `list` that share dimensions with an earlier unit to that unit,
/// adjusting `scalar` accordingly. Units without a fixed linear factor (currencies, affine
/// temperatures, business days) and pairs whose scales differ by more than
/// [`MAX_CONSOLIDATION_RATIO`] are left as written.
fn consolidate_same_dimension(
    list: &mut [Sym],
    lookup: &impl Fn(&str) -> Option<Arc<Unit>>,
    scalar: &mut f64,
    in_denominator: bool,
) {
    if list.len() < 2 {
        return;
    }
    for i in 0..list.len() {
        let Some(target_un) = lookup(&list[i]) else {
            continue;
        };
        if !is_consolidatable(&list[i], &target_un) {
            continue;
        }
        for j in (i + 1)..list.len() {
            if list[j] == list[i] {
                continue;
            }
            if let Some(other_un) = lookup(&list[j])
                && target_un.dimensions == other_un.dimensions
                && is_consolidatable(&list[j], &other_un)
                && (1.0 / MAX_CONSOLIDATION_RATIO..=MAX_CONSOLIDATION_RATIO)
                    .contains(&(target_un.scalar / other_un.scalar))
            {
                let ratio = target_un.scalar / other_un.scalar;
                if in_denominator {
                    *scalar /= ratio;
                } else {
                    *scalar *= ratio;
                }
                let target = list[i].clone();
                list[j] = target;
            }
        }
    }
}

/// Computes a unit scalar directly from its display symbols, if all are known.
fn scalar_from_display(
    display: &UnitExpr,
    lookup: &impl Fn(&str) -> Option<Arc<Unit>>,
) -> Option<f64> {
    let mut scalar = 1.0;
    for sym in &display.numerator {
        scalar *= lookup(sym)?.scalar;
    }
    for sym in &display.denominator {
        scalar /= lookup(sym)?.scalar;
    }
    Some(scalar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_dimensionless_unit_expr() {
        assert_eq!(UnitExpr::dimensionless().render(), "");
    }

    #[test]
    fn renders_repeated_units_as_exponents() {
        let area = UnitExpr::single("m").multiply(&UnitExpr::single("m"));
        let volume = area.multiply(&UnitExpr::single("m"));

        assert_eq!(area.render(), "m^2");
        assert_eq!(volume.render(), "m^3");
    }

    #[test]
    fn renders_denominator_only_expressions() {
        let inverse_seconds = UnitExpr::dimensionless().divide(&UnitExpr::single("s"));

        assert_eq!(inverse_seconds.render(), "s^-1");
        // Repeats and written powers combine, and each unit gets its own power.
        let per_area = UnitExpr::dimensionless().divide(&UnitExpr::single("m").powf(2.0));
        assert_eq!(per_area.divide(&UnitExpr::single("m")).render(), "m^-3");
        let per_meter_second = UnitExpr::dimensionless()
            .divide(&UnitExpr::single("m"))
            .divide(&UnitExpr::single("s"));
        assert_eq!(per_meter_second.render(), "m^-1*s^-1");
        let root = UnitExpr::dimensionless().divide(&UnitExpr::single("m").powf(1.0 / 3.0));
        assert_eq!(root.render(), "m^(-1/3)");
        // With a numerator, the slash stays.
        assert_eq!(
            UnitExpr::single("m")
                .divide(&UnitExpr::single("s"))
                .render(),
            "m/s"
        );
    }

    #[test]
    fn unit_styles() {
        let per_cm = UnitExpr::dimensionless().divide(&UnitExpr::single("cm"));
        let speed = UnitExpr::single("m").divide(&UnitExpr::single("s"));
        let pressure = UnitExpr::single("kg")
            .divide(&UnitExpr::single("m"))
            .divide(&UnitExpr::single("s").powf(2.0));
        let area = UnitExpr::single("m").powf(2.0);
        let cases = [
            (UnitStyle::Fractional, ["1/cm", "m/s", "kg/(m*s^2)", "m^2"]),
            (UnitStyle::Mixed, ["cm^-1", "m/s", "kg/(m*s^2)", "m^2"]),
            (
                UnitStyle::Exponential,
                ["cm^-1", "m*s^-1", "kg*m^-1*s^-2", "m^2"],
            ),
        ];
        for (style, want) in cases {
            let got = [&per_cm, &speed, &pressure, &area].map(|u| u.render_styled(style));
            assert_eq!(got, want, "{style:?}");
        }
        assert_eq!(per_cm.render(), per_cm.render_styled(UnitStyle::Mixed));
    }

    #[test]
    fn powers_merge_and_simplify() {
        let m2 = UnitExpr::single("m").multiply(&UnitExpr::single("m"));
        assert_eq!(m2.powf(0.5).render(), "m");
        assert_eq!(UnitExpr::single("m").powf(0.5).render(), "m^0.5");
        assert_eq!(UnitExpr::single("m").powf(1.0 / 3.0).render(), "m^(1/3)");
        let merged = UnitExpr::single("m^9").multiply(&UnitExpr::single("m"));
        assert_eq!(merged.simplified().render(), "m^10");
        let halves = UnitExpr::single("m^0.5").multiply(&UnitExpr::single("m^0.5"));
        assert_eq!(halves.simplified().render(), "m");
    }

    #[test]
    fn long_products_stay_compact() {
        let m = UnitExpr::single("m");
        let s = UnitExpr::single("s");
        let mut expr = UnitExpr::single("kg");
        for _ in 0..10_000 {
            expr = expr.multiply(&m).divide(&s);
            assert!(expr.numerator.len() + expr.denominator.len() <= MAX_UNCOMPACTED_SYMBOLS + 2);
        }
        assert_eq!(expr.simplified().render(), "kg*m^10000/s^10000");
        let short = m.multiply(&m).multiply(&m);
        assert_eq!(
            short.numerator.len(),
            3,
            "short products are left as written"
        );
    }

    #[test]
    fn parses_exponents() {
        assert_eq!(parse_exponent("2"), Some(2.0));
        assert_eq!(parse_exponent("(1/4)"), Some(0.25));
        assert_eq!(parse_exponent("NaN"), None);
        assert_eq!(parse_exponent("inf"), None);
        assert_eq!(parse_exponent("(1/0)"), None);
    }
}
