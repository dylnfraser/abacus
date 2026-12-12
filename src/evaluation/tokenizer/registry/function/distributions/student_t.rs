use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        check_dimensionless,
        distributions::special::{beta_inc_xy, erfc, ln_beta, norm_ppf, solve_increasing},
        operators::FunctionOp,
    },
};

fn non_convergent(what: &str) -> AbacusError {
    AbacusError::EvaluationError(format!(
        "{what} has no finite solution (result out of range) or failed to converge"
    ))
}

/// Computes `ln(1 + t²/df)` without intermediate `t²` overflow.
fn ln_1p_t2_over_df(df: f64, t: f64) -> f64 {
    let at = t.abs();
    let ratio = (at / df) * at;
    if ratio.is_finite() {
        ratio.ln_1p()
    } else {
        2.0 * at.ln() - df.ln()
    }
}

fn compute_tpdf(df: f64, t: f64) -> f64 {
    if t.is_infinite() {
        return 0.0;
    }
    // ln Γ((ν+1)/2) − ln Γ(ν/2) = ln Γ(½) − ln B(ν/2, ½); `ln_beta` avoids the cancellation of
    // two huge log-gamma values when ν is large.
    let ln_gamma_ratio = 0.5 * std::f64::consts::PI.ln() - ln_beta(df / 2.0, 0.5);
    let den_log = 0.5 * (df.ln() + std::f64::consts::PI.ln());
    let power = -f64::midpoint(df, 1.0) * ln_1p_t2_over_df(df, t);
    (ln_gamma_ratio - den_log + power).exp()
}

/// Above this many degrees of freedom the incomplete-beta continued fraction converges slowly
/// and accumulates rounding error, while Hill's normal-equivalent expansion is accurate to
/// ~1e-13 (the two agree to 2e-13 here), so the tail switches to the expansion.
const LARGE_DF: f64 = 1e4;

/// One tail P(T ≤ -|t|) for large ν via Hill's normal-equivalent deviate (ACM Algorithm 395):
/// `z = √(a·ln(1 + t²/ν))` with `a = ν − ½`, refined by an asymptotic series in `1/a`.
fn t_tail_large_df(df: f64, t: f64) -> f64 {
    let a = df - 0.5;
    let a_ln = a * ln_1p_t2_over_df(df, t);
    // For z >= 40 (z² >= 1600), 0.5 * erfc(z / √2) < 1e-348 -> 0; guarding early prevents
    // `z^7` and `b * (b + 0.8 * z^4)` from overflowing.
    if a_ln >= 1600.0 {
        return 0.0;
    }
    let mut z = a_ln.sqrt();
    let z2 = z * z;
    let z4 = z2 * z2;
    if a < 1e150 {
        let b = 48.0 * a * a;
        z += z * (z2 + 3.0) / b
            - z * (((4.0 * z2 + 33.0) * z2 + 240.0) * z2 + 855.0)
                / (10.0 * b * (b + 0.8 * z4 + 100.0));
    }
    0.5 * erfc(z / std::f64::consts::SQRT_2)
}

/// One tail of Student's t, P(T ≤ -|t|).
fn t_tail(df: f64, t: f64) -> Option<f64> {
    if df > LARGE_DF {
        return Some(t_tail_large_df(df, t));
    }
    let at = t.abs();
    if at <= 1.34e154 {
        let t2 = at * at;
        let denom = df + t2;
        beta_inc_xy(df / 2.0, 0.5, df / denom, t2 / denom).map(|ib| 0.5 * ib)
    } else {
        // Avoids `t²` overflow: for `|t| > 1.34e154` and `df <= 1e4`, `u = df / t² < 1e-304`,
        // where `0.5 * I_u(df/2, 1/2) = u^(df/2) / (df * B(df/2, 1/2))` to >300 digits.
        let u = (df / at) / at;
        if u > 0.0 {
            let d = 1.0 + u;
            beta_inc_xy(df / 2.0, 0.5, u / d, 1.0 / d).map(|ib| 0.5 * ib)
        } else {
            let log_tail = (0.5 * df - 1.0) * df.ln() - df * at.ln() - ln_beta(df / 2.0, 0.5);
            Some(log_tail.exp())
        }
    }
}

/// Student's t CDF. Returns `None` if the incomplete beta fails to converge.
#[must_use]
pub fn compute_tcdf(df: f64, t: f64) -> Option<f64> {
    if !super::is_degrees_of_freedom(df) || t.is_nan() {
        return None;
    }
    if t.is_infinite() {
        return Some(if t > 0.0 { 1.0 } else { 0.0 });
    }
    let tail = t_tail(df, t)?;
    Some(if t >= 0.0 { 1.0 - tail } else { tail })
}

/// Two-sided p-value `2·P(T ≥ |t|)`, computed directly from the tail.
#[must_use]
pub fn two_sided_t_p(df: f64, t: f64) -> Option<f64> {
    if !super::is_degrees_of_freedom(df) || t.is_nan() {
        return None;
    }
    if t.is_infinite() {
        return Some(0.0);
    }
    t_tail(df, t).map(|tail| (2.0 * tail).min(1.0))
}

/// Inverse Student's t CDF, solved by safeguarded Newton iteration on the tail probability.
#[must_use]
pub fn compute_invt(p: f64, df: f64) -> Option<f64> {
    if !(p > 0.0 && p < 1.0) || !super::is_degrees_of_freedom(df) {
        return None;
    }
    if p == 0.5 {
        return Some(0.0);
    }
    // Solve in the lower tail for q = min(p, 1 - p) (1 - p is exact for p ≥ 0.5), then mirror.
    let (q, sign) = if p < 0.5 { (p, 1.0) } else { (1.0 - p, -1.0) };
    let guess = norm_ppf(q).min(-1e-3);
    let f = |t: f64| t_tail(df, t).map(|tail| if t <= 0.0 { tail - q } else { 1.0 - tail - q });
    let df_fn = |t: f64| compute_tpdf(df, t);
    let root = solve_increasing(&f, &df_fn, guess, f64::NEG_INFINITY, 0.0)?;
    if !root.is_finite() {
        return None;
    }
    Some(sign * root)
}

/// tpdf(df, t)
fn tpdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let df = args[0].canonical;
    let t = args[1].canonical;

    if !super::is_degrees_of_freedom(df) || t.is_nan() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    Ok(Value::dimensionless(compute_tpdf(df, t)))
}

/// tcdf(df, t)
fn tcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let df = args[0].canonical;
    let t = args[1].canonical;

    if !super::is_degrees_of_freedom(df) || t.is_nan() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    compute_tcdf(df, t)
        .map(Value::dimensionless)
        .ok_or_else(|| non_convergent("tcdf"))
}

/// invt(p, df)
fn invt_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let p = args[0].canonical;
    let df = args[1].canonical;

    if !(p > 0.0 && p < 1.0) || !super::is_degrees_of_freedom(df) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    compute_invt(p, df)
        .map(Value::dimensionless)
        .ok_or_else(|| non_convergent("invt"))
}

pub fn register_student_t(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("tpdf", 2, 2, tpdf_explained),
        FunctionOp::scalar("tcdf", 2, 2, tcdf_explained),
        FunctionOp::scalar("invt", 2, 2, invt_explained),
    ]);
}

super::explained!(
    tpdf_explained,
    tpdf_fn,
    "tpdf(df, t)",
    "df must be greater than 0"
);
super::explained!(
    tcdf_explained,
    tcdf_fn,
    "tcdf(df, t)",
    "df must be greater than 0"
);
super::explained!(
    invt_explained,
    invt_fn,
    "invt(p, df)",
    "p must be a probability strictly between 0 and 1 and df greater than 0"
);
