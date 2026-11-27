use std::sync::{Arc, OnceLock};

use crate::{AbacusError, Value, evaluation::tokenizer::registry::binary::operators::BinaryOp};

/// Rejects a result that overflowed to ±∞ from finite operands, matching how an out-of-range
/// literal like `1e999` is rejected. Division by zero is not overflow and still yields ±∞.
pub(crate) fn check_overflow(result: Value, a: f64, b: f64) -> Result<Value, AbacusError> {
    if result.canonical.is_infinite() && a.is_finite() && b.is_finite() {
        return Err(AbacusError::EvaluationError(
            "result overflows the largest representable number (~1.8e308)".to_string(),
        ));
    }
    Ok(result)
}

pub(crate) fn add(a: Value, b: Value) -> Result<Value, AbacusError> {
    let (x, y) = (a.canonical, b.canonical);
    check_overflow((a + b)?, x, y)
}

pub(crate) fn sub(a: Value, b: Value) -> Result<Value, AbacusError> {
    let (x, y) = (a.canonical, b.canonical);
    check_overflow((a - b)?, x, y)
}

pub(crate) fn mul(a: Value, b: Value) -> Result<Value, AbacusError> {
    let (x, y) = (a.canonical, b.canonical);
    check_overflow((a * b)?, x, y)
}

pub(crate) fn div(a: Value, b: Value) -> Result<Value, AbacusError> {
    let (x, y) = (a.canonical, b.canonical);
    let result = (a / b)?;
    if y == 0.0 {
        return Ok(result);
    }
    check_overflow(result, x, y)
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Fast power for positive unit scalars (uses `powi` for small integers).
#[inline]
pub(crate) fn pow_unit_scalar(scalar: f64, exp: f64) -> f64 {
    if scalar == 1.0 {
        return 1.0;
    }
    if exp == 2.0 {
        return scalar * scalar;
    }
    if exp == 3.0 {
        return scalar * scalar * scalar;
    }
    if exp == -1.0 {
        return 1.0 / scalar;
    }
    if exp == 0.5 {
        return scalar.sqrt();
    }
    if exp.is_finite() && exp.fract() == 0.0 && exp.abs() <= 64.0 {
        #[allow(clippy::cast_possible_truncation)]
        return scalar.powi(exp as i32);
    }
    scalar.powf(exp)
}

/// `x^e` with a real result where one exists: a negative base raised to `p/q` with `q` odd
/// (`1/3`, `2/3`, `-1/5`, …) is real (`(-8)^(1/3)` = -2), whereas `powf` returns NaN.
/// Even denominators (`(-8)^(1/2)`) have no real value and stay NaN.
#[must_use]
pub fn real_powf(x: f64, e: f64) -> f64 {
    if e == 2.0 {
        return x * x;
    }
    if e == 3.0 {
        return x * x * x;
    }
    if e == 0.5 && x > 0.0 {
        return x.sqrt();
    }
    if e == -1.0 {
        return 1.0 / x;
    }
    if e.is_finite() && e.fract() == 0.0 && e.abs() <= 64.0 {
        #[allow(clippy::cast_possible_truncation)]
        return x.powi(e as i32);
    }
    let r = x.powf(e);
    if !r.is_nan() || x >= 0.0 || !e.is_finite() {
        return r;
    }
    // Use a constant absolute tolerance on `p = e * q` (never scaled by `|p_int|`) so large
    // exponents do not snap arbitrary half-integers (like `2e8 + 0.5`) to multiples of 1/3, and
    // require `gcd(|p|, q) == 1` so reducible fractions with even reduced denominator don't match.
    for q in (3..=99_u32).step_by(2) {
        let p = e * f64::from(q);
        let p_int = p.round();
        if p_int.is_finite()
            && p_int.abs() <= 9_007_199_254_740_992.0
            && (p - p_int).abs() <= 1e-12
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let p_abs = p_int.abs() as u64;
            if gcd_u64(p_abs, u64::from(q)) != 1 {
                continue;
            }
            let magnitude = if q == 3 && p_abs <= 3 {
                #[allow(clippy::cast_possible_truncation)]
                (-x).cbrt().powi(p_int as i32)
            } else {
                (-x).powf(p_int / f64::from(q))
            };
            return if p_abs & 1 == 0 {
                magnitude
            } else {
                -magnitude
            };
        }
    }
    r
}

pub(crate) fn pow(a: Value, b: Value) -> Result<Value, AbacusError> {
    if b.unit.is_affine() || !b.unit.is_dimensionless() {
        return Err(AbacusError::IncompatibleDimensions);
    }
    if a.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("exponentiate"));
    }
    let exp = b.canonical;
    let canonical = real_powf(a.canonical, exp);
    // `0^-1` is a division by zero (∞, as for `1/0`); anything else infinite is overflow.
    if canonical.is_infinite() && a.canonical != 0.0 && a.canonical.is_finite() && exp.is_finite() {
        return Err(AbacusError::EvaluationError(
            "result overflows the largest representable number (~1.8e308)".to_string(),
        ));
    }

    // Percentages are plain ratios: (5%)^2 = 0.25%.
    if a.unit.is_percent() || a.unit.is_plain_number() {
        return Ok(Value {
            canonical,
            unit: a.unit,
        });
    }

    let dimensions = a
        .unit
        .dimensions
        .checked_mul_f64(exp)
        .ok_or(AbacusError::ExponentLimitExceeded)?;
    let new_scalar = pow_unit_scalar(a.unit.scalar, exp);
    if !new_scalar.is_finite() || (new_scalar == 0.0 && a.unit.scalar != 0.0) {
        return Err(AbacusError::ExponentLimitExceeded);
    }
    let new_unit = std::sync::Arc::new(crate::units::unit::Unit {
        scalar: new_scalar,
        offset: 0.0,
        dimensions,
        display: a.unit.display.powf(exp),
    });

    Ok(Value {
        canonical,
        unit: new_unit,
    })
}

/// Built-in binary operators that need special handling, such as sound interval arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Rem,
}

/// The standard binary operators, created once and shared by every standard [`TokenRegistry`],
/// each paired with its [`OpKind`].
///
/// Built-ins are identified by the address of this shared `BinaryOp` rather than by comparing
/// function pointers, which Rust does not guarantee to be unique (identical functions may be
/// merged) or stable (one function may have several addresses across codegen units). Operators
/// registered by users are custom (`None`), even if they copy a built-in's `func`.
///
/// [`TokenRegistry`]: crate::evaluation::tokenizer::registry::token_registry::TokenRegistry
pub(crate) fn standard_binary_ops() -> &'static [(Arc<BinaryOp>, Option<OpKind>)] {
    static OPS: OnceLock<Vec<(Arc<BinaryOp>, Option<OpKind>)>> = OnceLock::new();
    OPS.get_or_init(|| {
        register_arithmetic()
            .into_iter()
            .map(|op| {
                let kind = match op.alias {
                    "+" => Some(OpKind::Add),
                    "-" => Some(OpKind::Sub),
                    "*" => Some(OpKind::Mul),
                    "/" | "per" => Some(OpKind::Div),
                    "^" => Some(OpKind::Pow),
                    "%" => Some(OpKind::Rem),
                    _ => None,
                };
                (Arc::new(op), kind)
            })
            .collect()
    })
}

/// Cached pointer-to-kind table for the 7 built-in arithmetic operators (`+`, `-`, `*`, `/`,
/// `per`, `%`, `^`), avoiding chasing `Arc` pointers in a flat scan.
fn builtin_op_addrs() -> &'static [(usize, OpKind, &'static BinaryOp); 7] {
    static ADDRS: OnceLock<[(usize, OpKind, &'static BinaryOp); 7]> = OnceLock::new();
    ADDRS.get_or_init(|| {
        let ops = standard_binary_ops();
        let first = &*ops[0].0;
        let mut table = [(0usize, OpKind::Add, first); 7];
        let mut i = 0;
        for (builtin, kind) in ops {
            if let Some(k) = *kind {
                let r: &'static BinaryOp = &**builtin;
                table[i] = (std::ptr::from_ref::<BinaryOp>(r) as usize, k, r);
                i += 1;
            }
        }
        debug_assert_eq!(i, 7);
        table
    })
}

/// Resolves a built-in operator to its `(OpKind, &'static BinaryOp)` in O(1), returning `None`
/// for custom or non-arithmetic operators. Used by the parser to avoid storing/cloning `Arc`
/// or calling `op_kind` during evaluation.
#[inline]
#[must_use]
pub(crate) fn builtin_op_ref(op: &BinaryOp) -> Option<(OpKind, &'static BinaryOp)> {
    let addr = std::ptr::from_ref::<BinaryOp>(op) as usize;
    for &(builtin_addr, kind, static_ref) in builtin_op_addrs() {
        if builtin_addr == addr {
            return Some((kind, static_ref));
        }
    }
    None
}

/// The built-in kind of `op`, or `None` for custom operators.
///
/// Built-ins are recognised by the identity of the shared instances installed by
/// `TokenRegistry::standard()`, not by function pointer, so user-registered operators are
/// always custom.
#[inline]
#[must_use]
pub fn op_kind(op: &BinaryOp) -> Option<OpKind> {
    builtin_op_ref(op).map(|(kind, _)| kind)
}

fn rem(a: Value, b: Value) -> Result<Value, AbacusError> {
    crate::evaluation::tokenizer::registry::function::math_helpers::compute_modulo(&a, &b)
}

fn percent_of(a: Value, b: Value) -> Result<Value, AbacusError> {
    if a.unit.is_affine() || b.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("multiply"));
    }
    let (x, y) = (a.canonical, b.canonical);
    check_overflow((a * b)?, x, y)
}

fn percent_off(a: Value, b: Value) -> Result<Value, AbacusError> {
    if a.unit.is_affine() || b.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("subtract"));
    }
    let (x, y) = (a.canonical, b.canonical);
    let res = if a.unit.is_percent() {
        Value {
            canonical: y * (1.0 - x),
            unit: b.unit,
        }
    } else if b.unit.is_percent() {
        Value {
            canonical: x * (1.0 - y),
            unit: a.unit,
        }
    } else if a.unit.is_compatible_with(&b.unit) {
        Value {
            canonical: y - x,
            unit: b.unit,
        }
    } else {
        return Err(AbacusError::IncompatibleDimensions);
    };
    check_overflow(res, x, y)
}

fn more_than(a: Value, b: Value) -> Result<Value, AbacusError> {
    if a.unit.is_affine() || b.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("add"));
    }
    let (x, y) = (a.canonical, b.canonical);
    let res = if a.unit.is_percent() {
        Value {
            canonical: y * (1.0 + x),
            unit: b.unit,
        }
    } else if b.unit.is_percent() {
        Value {
            canonical: x * (1.0 + y),
            unit: a.unit,
        }
    } else if a.unit.is_compatible_with(&b.unit) {
        Value {
            canonical: y + x,
            unit: b.unit,
        }
    } else {
        return Err(AbacusError::IncompatibleDimensions);
    };
    check_overflow(res, x, y)
}

fn less_than(a: Value, b: Value) -> Result<Value, AbacusError> {
    if a.unit.is_affine() || b.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("subtract"));
    }
    let (x, y) = (a.canonical, b.canonical);
    let res = if a.unit.is_percent() {
        Value {
            canonical: y * (1.0 - x),
            unit: b.unit,
        }
    } else if b.unit.is_percent() {
        Value {
            canonical: x * (1.0 - y),
            unit: a.unit,
        }
    } else if a.unit.is_compatible_with(&b.unit) {
        Value {
            canonical: y - x,
            unit: b.unit,
        }
    } else {
        return Err(AbacusError::IncompatibleDimensions);
    };
    check_overflow(res, x, y)
}

#[must_use]
pub fn register_arithmetic() -> Vec<BinaryOp> {
    vec![
        BinaryOp {
            alias: "+",
            func: add,
            precedence: 0,
            right_associative: false,
        },
        BinaryOp {
            alias: "-",
            func: sub,
            precedence: 0,
            right_associative: false,
        },
        BinaryOp {
            alias: "*",
            func: mul,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "/",
            func: div,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "per",
            func: div,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "%",
            func: rem,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "of",
            func: percent_of,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "off",
            func: percent_off,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "more than",
            func: more_than,
            precedence: 1,
            right_associative: false,
        },
        BinaryOp {
            alias: "less than",
            func: less_than,
            precedence: 1,
            right_associative: false,
        },
        // Exponentiation has higher precedence than multiplication and is
        // right-associative: 2^3^2 = 2^(3^2) = 512, not (2^3)^2 = 64.
        BinaryOp {
            alias: "^",
            func: pow,
            precedence: 3,
            right_associative: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluation::tokenizer::registry::token_registry::TokenRegistry;

    #[test]
    fn standard_registry_ops_have_builtin_kinds() {
        let reg = TokenRegistry::standard();
        let kind = |alias: &str| op_kind(&reg.binary_operators[alias]);
        assert_eq!(kind("+"), Some(OpKind::Add));
        assert_eq!(kind("-"), Some(OpKind::Sub));
        assert_eq!(kind("*"), Some(OpKind::Mul));
        assert_eq!(kind("/"), Some(OpKind::Div));
        assert_eq!(kind("per"), Some(OpKind::Div));
        assert_eq!(kind("^"), Some(OpKind::Pow));
        assert_eq!(kind("%"), Some(OpKind::Rem));
        assert_eq!(kind("of"), None);
        // Every standard registry shares the same instances.
        let other = TokenRegistry::standard();
        assert!(Arc::ptr_eq(
            &reg.binary_operators["/"],
            &other.binary_operators["/"]
        ));
    }

    #[test]
    fn user_operators_are_custom_even_with_a_builtin_func() {
        let reg = TokenRegistry::standard();
        let copied = BinaryOp {
            alias: "divide",
            func: reg.binary_operators["/"].func,
            precedence: 1,
            right_associative: false,
        };
        assert_eq!(op_kind(&copied), None);
    }
}
