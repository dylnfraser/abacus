use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        check_dimensionless,
        distributions::special::{FRAC_1_SQRT_2PI, bd0_diff, binom_log_pmf_raw, norm_cdf},
        math_helpers::non_negative_integer,
        operators::FunctionOp,
    },
};

/// Validates `(N, K, n, k)`: population N, successes K ≤ N, draws n ≤ N, observed k.
fn parse_hypgeom_args(args: &[Value]) -> Result<(u64, u64, u64, u64), AbacusError> {
    check_dimensionless(args)?;
    let big_n = non_negative_integer(args[0].canonical)?;
    let big_k = non_negative_integer(args[1].canonical)?;
    let n = non_negative_integer(args[2].canonical)?;
    let k = non_negative_integer(args[3].canonical)?;
    if big_k > big_n || n > big_n || k > n || k > big_k {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok((big_n, big_k, n, k))
}

/// P(X = x) for x successes in n draws from `nr` successes and `nb` failures, expressed in log
/// space via Loader's binomial saddle-point terms (as in R's `dhyper`) to avoid both overflow
/// and premature underflow.
fn hyper_pmf(x: f64, nr: f64, nb: f64, n: f64) -> f64 {
    if x < 0.0 || x > n || x > nr || n - x > nb {
        return 0.0;
    }
    if n == 0.0 {
        return 1.0;
    }
    let total = nr + nb;
    let p = n / total;
    let q = (total - n) / total;
    let lp1 = binom_log_pmf_raw(x, nr, p, q);
    let lp2 = binom_log_pmf_raw(n - x, nb, p, q);
    let lp3 = binom_log_pmf_raw(n, total, p, q);
    (lp1 + lp2 - lp3).exp()
}

/// Σ_{i ≤ x} P(X = i) / P(X = x), summed downwards until the terms become negligible.
/// Returns `None` if the iteration cap is reached so the caller can switch to the saddlepoint.
fn hyper_tail_ratio(mut x: f64, nr: f64, nb: f64, n: f64) -> Option<f64> {
    const MAX_ITERS: u32 = 100_000;
    let mut sum = 0.0;
    let mut term = 1.0;
    let mut iters = 0_u32;
    while x > 0.0 && term >= f64::EPSILON * sum {
        if iters >= MAX_ITERS {
            return None;
        }
        term *= x * (nb - n + x) / (n + 1.0 - x) / (nr + 1.0 - x);
        sum += term;
        x -= 1.0;
        iters += 1;
    }
    Some(1.0 + sum)
}

/// Continuity-corrected Lugannani–Rice saddlepoint approximation for the lower tail
/// `P(X <= x)` when the distribution has huge variance (`sigma > 1e4`), keeping relative error
/// `O(1 / sigma²)` across both center and far tails in O(1) time.
fn hyper_cdf_saddlepoint(x_u: u64, nr_u: u64, nb_u: u64, n_u: u64) -> f64 {
    let total_u = nr_u as u128 + nb_u as u128;
    let total = total_u as f64;
    let nr = nr_u as f64;
    let nb = nb_u as f64;
    let n = n_u as f64;

    // Exact `y - E[X]` with `y = x + 0.5`, using exact integer arithmetic for `x*N - n*nr`.
    let diff =
        ((x_u as i128) * (total_u as i128) - (n_u as i128) * (nr_u as i128)) as f64 / total + 0.5;
    let a = x_u as f64 + 0.5;
    let b = (n_u - x_u) as f64 - 0.5;
    let c = (nr_u - x_u) as f64 - 0.5;
    let d = ((nb_u as u128 + x_u as u128) - n_u as u128) as f64 + 0.5;

    let dev = bd0_diff(a, diff) + bd0_diff(b, -diff) + bd0_diff(c, -diff) + bd0_diff(d, diff);
    if dev > 750.0 {
        return if diff < 0.0 { 0.0 } else { 1.0 };
    }
    let r = (2.0 * dev).sqrt().copysign(diff);
    let phi_r = (-dev).exp() * FRAC_1_SQRT_2PI;
    let corr = if r.abs() < 1e-3 {
        let p_nr = nr / total;
        let p_nb = nb / total;
        let p_n = n / total;
        let p_nn = (total - n) / total;
        let gamma1 = (p_nb - p_nr) * (p_nn - p_n) / (total * p_nr * p_nb * p_n * p_nn).sqrt();
        gamma1 / 6.0
    } else {
        // (a*d - b*c) / (b*c) = N*(y - E[X]) / (b*c), avoiding cancellation near the mean.
        let ratio_m1 = (total * diff) / (b * c);
        let theta = if ratio_m1.abs() < 0.5 {
            ratio_m1.ln_1p()
        } else {
            ((a / b) * (d / c)).ln()
        };
        let inv_v = 1.0 / a + 1.0 / b + 1.0 / c + 1.0 / d;
        let u = 2.0 * (0.5 * theta).sinh() / inv_v.sqrt();
        1.0 / r - 1.0 / u
    };
    (norm_cdf(r) + phi_r * corr).clamp(0.0, 1.0)
}

/// P(X ≤ x), following R's `phyper`: always sums over the shorter tail, switching to the
/// saddlepoint approximation for huge variance so extreme inputs return in microseconds.
fn hyper_cdf(mut x_u: u64, mut nr_u: u64, mut nb_u: u64, n_u: u64) -> f64 {
    let total_u = nr_u as u128 + nb_u as u128;
    let mut lower = true;
    if (x_u as u128) * total_u > (n_u as u128) * (nr_u as u128) {
        std::mem::swap(&mut nr_u, &mut nb_u);
        if n_u <= x_u {
            return 1.0;
        }
        x_u = n_u - x_u - 1;
        lower = false;
    }
    if (x_u as u128) + (nb_u as u128) < (n_u as u128) {
        return if lower { 0.0 } else { 1.0 };
    }
    if x_u >= nr_u || x_u >= n_u {
        return if lower { 1.0 } else { 0.0 };
    }

    let (x, nr, nb, n, total) = (
        x_u as f64,
        nr_u as f64,
        nb_u as f64,
        n_u as f64,
        total_u as f64,
    );
    let var = if total > 1.0 {
        n * (nr / total) * (nb / total) * ((total - n) / (total - 1.0))
    } else {
        0.0
    };
    let tail = if var > 1e8 {
        hyper_cdf_saddlepoint(x_u, nr_u, nb_u, n_u)
    } else {
        let d = hyper_pmf(x, nr, nb, n);
        if d == 0.0 {
            return if lower { 0.0 } else { 1.0 };
        }
        match hyper_tail_ratio(x, nr, nb, n) {
            Some(pd) => d * pd,
            None => hyper_cdf_saddlepoint(x_u, nr_u, nb_u, n_u),
        }
    };
    if lower { tail } else { 1.0 - tail }
}

/// hypgeompdf(N, K, n, k)
fn hypgeompdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (big_n, big_k, n, k) = parse_hypgeom_args(args)?;
    Ok(Value::dimensionless(hyper_pmf(
        k as f64,
        big_k as f64,
        (big_n - big_k) as f64,
        n as f64,
    )))
}

/// hypgeomcdf(N, K, n, k)
fn hypgeomcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (big_n, big_k, n, k) = parse_hypgeom_args(args)?;
    Ok(Value::dimensionless(hyper_cdf(k, big_k, big_n - big_k, n)))
}

pub fn register_hypergeometric(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("hypgeompdf", 4, 4, hypgeompdf_explained),
        FunctionOp::scalar("hypgeomcdf", 4, 4, hypgeomcdf_explained),
    ]);
}

super::explained!(
    hypgeompdf_explained,
    hypgeompdf_fn,
    "hypgeompdf(N, K, n, k)",
    "all must be whole numbers with K and n at most N, and k at most n and K"
);
super::explained!(
    hypgeomcdf_explained,
    hypgeomcdf_fn,
    "hypgeomcdf(N, K, n, k)",
    "all must be whole numbers with K and n at most N, and k at most n and K"
);
