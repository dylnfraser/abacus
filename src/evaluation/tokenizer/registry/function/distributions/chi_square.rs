use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        check_dimensionless,
        distributions::special::{
            gamma_log_prefactor, gamma_p, gamma_q, norm_ppf, solve_increasing,
        },
        operators::FunctionOp,
    },
};

fn non_convergent(what: &str) -> AbacusError {
    AbacusError::EvaluationError(format!(
        "{what} has no finite solution (result out of range) or failed to converge"
    ))
}

fn compute_chisqpdf(df: f64, x: f64) -> f64 {
    if x < 0.0 || x.is_infinite() {
        return 0.0;
    }
    if x == 0.0 {
        // The density at 0 is infinite for df < 2, 1/2 for df = 2, and 0 for df > 2.
        return match df.partial_cmp(&2.0) {
            Some(std::cmp::Ordering::Less) => f64::INFINITY,
            Some(std::cmp::Ordering::Equal) => 0.5,
            _ => 0.0,
        };
    }
    // f(x; df) = (x/2)^(df/2) * e^(-x/2) / (x * Γ(df/2))
    (gamma_log_prefactor(df / 2.0, x / 2.0) - x.ln()).exp()
}

/// Chi-squared CDF P(X ≤ x). `None` if the incomplete gamma fails to converge.
#[must_use]
pub fn compute_chisqcdf(df: f64, x: f64) -> Option<f64> {
    if !df.is_finite() || df <= 0.0 || x.is_nan() {
        return None;
    }
    if x <= 0.0 {
        return Some(0.0);
    }
    gamma_p(df / 2.0, x / 2.0)
}

/// Chi-squared survival function P(X > x), accurate for small upper-tail probabilities.
#[must_use]
pub fn compute_chisq_sf(df: f64, x: f64) -> Option<f64> {
    if !df.is_finite() || df <= 0.0 || x.is_nan() {
        return None;
    }
    if x <= 0.0 {
        return Some(1.0);
    }
    gamma_q(df / 2.0, x / 2.0)
}

/// chisqpdf(df, x)
fn chisqpdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let df = args[0].canonical;
    let x = args[1].canonical;

    if !super::is_degrees_of_freedom(df) || x.is_nan() || x < 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    Ok(Value::dimensionless(compute_chisqpdf(df, x)))
}

/// chisqcdf(df, x)
fn chisqcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let df = args[0].canonical;
    let x = args[1].canonical;

    if !super::is_degrees_of_freedom(df) || x.is_nan() || x < 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    compute_chisqcdf(df, x)
        .map(Value::dimensionless)
        .ok_or_else(|| non_convergent("chisqcdf"))
}

/// invchisq(p, df)
fn invchisq_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let p = args[0].canonical;
    let df = args[1].canonical;

    if !(p > 0.0 && p < 1.0) || !super::is_degrees_of_freedom(df) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    // Wilson–Hilferty initial guess.
    let z = norm_ppf(p);
    let h = 2.0 / (9.0 * df);
    let term = 1.0 - h + z * h.sqrt();
    let guess = (df * term * term * term).max(1e-8 * df.max(1.0));

    // Work on whichever tail is smaller so tiny tail probabilities keep their precision.
    let lower = p <= 0.5;
    let target = if lower { p } else { 1.0 - p };
    let f = |x: f64| {
        if lower {
            compute_chisqcdf(df, x).map(|c| c - target)
        } else {
            compute_chisq_sf(df, x).map(|s| target - s)
        }
    };
    let df_fn = |x: f64| compute_chisqpdf(df, x);
    let root = solve_increasing(&f, &df_fn, guess, 0.0, f64::INFINITY);

    root.map(Value::dimensionless)
        .ok_or_else(|| non_convergent("invchisq"))
}

pub fn register_chi_square(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("chisqpdf", 2, 2, chisqpdf_explained),
        FunctionOp::scalar("chisqcdf", 2, 2, chisqcdf_explained),
        FunctionOp::scalar("invchisq", 2, 2, invchisq_explained),
    ]);
}

super::explained!(
    chisqpdf_explained,
    chisqpdf_fn,
    "chisqpdf(df, x)",
    "df must be greater than 0 and x at least 0"
);
super::explained!(
    chisqcdf_explained,
    chisqcdf_fn,
    "chisqcdf(df, x)",
    "df must be greater than 0 and x at least 0"
);
super::explained!(
    invchisq_explained,
    invchisq_fn,
    "invchisq(p, df)",
    "p must be a probability strictly between 0 and 1 and df greater than 0"
);
