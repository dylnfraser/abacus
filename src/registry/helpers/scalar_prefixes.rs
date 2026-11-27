/// Exact powers of ten `10^0 ..= 10^22` representable without rounding in IEEE 754 `f64`.
pub const EXACT_POW10: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// A unit prefix (`kilo`/`k`) and its scale factor.
#[derive(Debug, Clone, Copy)]
pub struct ScalarPrefix {
    pub scalar: f64,
    pub name: &'static str,
    pub alias: &'static str,
    /// Base-10 exponent for SI decimal prefixes, or `0` for binary prefixes.
    pub exp10: i8,
}

impl ScalarPrefix {
    /// Applies this prefix to `base_scalar`, avoiding double rounding for negative powers of ten
    /// up to `10^-22` by dividing by the exact `f64` power of ten.
    #[inline]
    #[must_use]
    pub fn scale(&self, base_scalar: f64) -> f64 {
        if self.exp10 < 0 {
            let neg = usize::from(self.exp10.unsigned_abs());
            if neg < EXACT_POW10.len() {
                return base_scalar / EXACT_POW10[neg];
            }
        }
        base_scalar * self.scalar
    }
}

// Builds a static `ScalarPrefix` slice from `name, alias, scalar, exp10;` tuples.
macro_rules! gen_prefixes {
    ( $( $name:expr, $alias:expr, $scalar:expr, $exp10:expr );* $(;)? ) => {
        &[
            $(
                ScalarPrefix {
                    name: $name,
                    alias: $alias,
                    scalar: $scalar,
                    exp10: $exp10,
                }
            ),*
        ]
    };
}

pub(crate) use gen_prefixes;
