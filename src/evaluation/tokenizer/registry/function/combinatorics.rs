use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        distributions::special::factorial,
        math_helpers::integer_arg,
        operators::{FunctionOp, FunctionTarget, register_aliases},
    },
};

fn overflow(what: &str) -> AbacusError {
    AbacusError::EvaluationError(format!("{what} result overflows"))
}

/// Number of r-permutations of n, n!/(n-r)!; `inf` on overflow.
fn n_pr(n: u64, r: u64) -> f64 {
    if r > n {
        return 0.0;
    }
    // n!/(n-r)! >= r!, and 171! already exceeds f64::MAX, so r > 170 always overflows.
    if r > 170 {
        return f64::INFINITY;
    }
    let mut acc = 1.0_f64;
    for x in (n - r + 1)..=n {
        acc *= x as f64;
        if !acc.is_finite() {
            return f64::INFINITY;
        }
    }
    acc
}

/// Parses `(n, r)` as integers with 0 ≤ r ≤ n.
fn parse_n_r(args: &[Value]) -> Result<(u64, u64), AbacusError> {
    let n = integer_arg(&args[0])?;
    let r = integer_arg(&args[1])?;
    if r > n {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok((n, r))
}

/// `factorial(n)` for integer 0 ≤ n ≤ 170 (171! overflows f64).
fn factorial_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let n = integer_arg(&args[0]).map_err(|e| match e {
        AbacusError::IncompatibleFunctionArguments => {
            crate::evaluation::tokenizer::registry::function::math_helpers::domain_error(
                "factorial",
                "whole numbers from 0 upward",
            )
        }
        other => other,
    })?;
    if n > 170 {
        return Err(AbacusError::EvaluationError(
            "factorial result overflows (170! is the largest that fits)".to_string(),
        ));
    }
    Ok(Value::dimensionless(factorial(n)))
}

/// Converts a `u128` into a double-double `(hi, lo)` preserving ~106 bits of precision
/// without saturating even near `u128::MAX`.
fn u128_to_dd(x: u128) -> (f64, f64) {
    const MASK43: u128 = (1_u128 << 43) - 1;
    const POW2_43: f64 = (1_u64 << 43) as f64;
    const POW2_86: f64 = POW2_43 * POW2_43;
    let c2 = (x >> 86) as f64 * POW2_86;
    let c1 = ((x >> 43) & MASK43) as f64 * POW2_43;
    let c0 = (x & MASK43) as f64;
    // TwoSum(c2, c1) -> exact s + e1.
    let s = c2 + c1;
    let v = s - c2;
    let e1 = (c2 - (s - v)) + (c1 - v);
    let lo_sum = e1 + c0;
    let hi = s + lo_sum;
    let lo = lo_sum - (hi - s);
    (hi, lo)
}

/// Binomial coefficient for the user-facing `nCr`: exact (`u128`) while it fits, then resumes
/// in double-double arithmetic from the overflowing step so the result keeps full precision.
/// Since `k ≤ n/2` implies `n ≥ 2k` and `C(1030, 515) > f64::MAX`, any `k > 514` overflows.
fn exact_n_cr(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    if k > 514 {
        return f64::INFINITY;
    }
    let mut exact: u128 = 1;
    for i in 0..k {
        // C(n, i) · (n − i) / (i + 1) = C(n, i + 1), always an integer.
        match exact.checked_mul(u128::from(n - i)) {
            Some(p) => exact = p / u128::from(i + 1),
            None => return n_cr_double_double(n, k, i, u128_to_dd(exact)),
        }
    }
    exact as f64
}

fn n_cr_double_double(n: u64, k: u64, start_i: u64, init: (f64, f64)) -> f64 {
    // (hi, lo) represents hi + lo. Each step divides by (i + 1) and then multiplies by (n − i)
    // using error-free transformations (dividing first so the last step can't overflow early),
    // which keeps the accumulated rounding error near one ulp.
    let (mut hi, mut lo) = init;
    for i in start_i..k {
        let d = (i + 1) as f64;
        let q = hi / d;
        let q_lo = ((-q).mul_add(d, hi) + lo) / d;
        let m = (n - i) as f64;
        let p = q * m;
        let p_lo = q.mul_add(m, -p) + q_lo * m;
        hi = p + p_lo;
        lo = p_lo - (hi - p);
        if !hi.is_finite() {
            return f64::INFINITY;
        }
    }
    hi + lo
}

/// `nCr(n, r)` or `comb(n, r)`.
fn n_cr_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (n, r) = parse_n_r(args)?;
    let c = exact_n_cr(n, r);
    if c.is_infinite() {
        return Err(overflow("nCr"));
    }
    Ok(Value::dimensionless(c))
}

/// `nPr(n, r)` or `perm(n, r)`.
fn n_pr_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (n, r) = parse_n_r(args)?;
    let p = n_pr(n, r);
    if p.is_infinite() {
        return Err(overflow("nPr"));
    }
    Ok(Value::dimensionless(p))
}

pub fn register_combinatorics() -> Vec<FunctionOp> {
    let mut ops = vec![FunctionOp::scalar("factorial", 1, 1, factorial_fn)];
    register_aliases(
        &mut ops,
        &["nCr", "comb"],
        2,
        2,
        FunctionTarget::Scalar(n_cr_fn),
    );
    register_aliases(
        &mut ops,
        &["nPr", "perm"],
        2,
        2,
        FunctionTarget::Scalar(n_pr_fn),
    );
    ops
}
