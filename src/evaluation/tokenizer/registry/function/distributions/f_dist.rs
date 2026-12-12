use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        check_dimensionless,
        distributions::special::{beta_inc_xy, beta_log_prefactor, ln_beta},
        operators::FunctionOp,
    },
};

fn parse_f_args(args: &[Value]) -> Result<(f64, f64, f64), AbacusError> {
    check_dimensionless(args)?;
    let df1 = args[0].canonical;
    let df2 = args[1].canonical;
    let x = args[2].canonical;
    if !super::is_degrees_of_freedom(df1)
        || !super::is_degrees_of_freedom(df2)
        || x.is_nan()
        || x < 0.0
    {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok((df1, df2, x))
}

/// Computes `(u, v) = (df1*x / (df1*x + df2), df2 / (df1*x + df2))` without intermediate overflow.
fn f_beta_uv(df1: f64, df2: f64, x: f64) -> (f64, f64) {
    let p = df1 * x;
    let r = if p.is_finite() && p > 0.0 {
        p / df2
    } else {
        let q = df1 / df2;
        if q.is_finite() && q > 0.0 {
            q * x
        } else {
            let t = x / df2;
            if t.is_finite() && t > 0.0 {
                df1 * t
            } else {
                (df1.ln() + x.ln() - df2.ln()).exp()
            }
        }
    };
    if r.is_infinite() {
        (1.0, 0.0)
    } else if r == 0.0 {
        (0.0, 1.0)
    } else if r <= 1.0 {
        let d = 1.0 + r;
        (r / d, 1.0 / d)
    } else {
        let inv_r = 1.0 / r;
        let d = 1.0 + inv_r;
        (1.0 / d, inv_r / d)
    }
}

/// fpdf(df1, df2, x)
fn fpdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (df1, df2, x) = parse_f_args(args)?;

    if x == 0.0 {
        // The density at 0 is infinite for df1 < 2, 1 for df1 = 2, and 0 for df1 > 2.
        let pdf = match df1.partial_cmp(&2.0) {
            Some(std::cmp::Ordering::Less) => f64::INFINITY,
            Some(std::cmp::Ordering::Equal) => 1.0,
            _ => 0.0,
        };
        return Ok(Value::dimensionless(pdf));
    }
    if x.is_infinite() {
        return Ok(Value::dimensionless(0.0));
    }

    // f(x) = u^(d1/2) * v^(d2/2) / (x * B(d1/2, d2/2))
    let (u, v) = f_beta_uv(df1, df2, x);
    let pdf = if v == 0.0 {
        0.0
    } else if u == 0.0 {
        let half1 = df1 / 2.0;
        let ln_r = df1.ln() + x.ln() - df2.ln();
        (half1 * ln_r - x.ln() - ln_beta(half1, df2 / 2.0)).exp()
    } else {
        (beta_log_prefactor(df1 / 2.0, df2 / 2.0, u, v) - x.ln()).exp()
    };
    Ok(Value::dimensionless(pdf))
}

/// fcdf(df1, df2, x)
fn fcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (df1, df2, x) = parse_f_args(args)?;
    if x == 0.0 {
        return Ok(Value::dimensionless(0.0));
    }
    if x.is_infinite() {
        return Ok(Value::dimensionless(1.0));
    }
    let (u, v) = f_beta_uv(df1, df2, x);
    beta_inc_xy(df1 / 2.0, df2 / 2.0, u, v)
        .map(Value::dimensionless)
        .ok_or_else(|| AbacusError::EvaluationError("fcdf failed to converge".to_string()))
}

pub fn register_f_dist(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("fpdf", 3, 3, fpdf_explained),
        FunctionOp::scalar("fcdf", 3, 3, fcdf_explained),
    ]);
}

super::explained!(
    fpdf_explained,
    fpdf_fn,
    "fpdf(df1, df2, x)",
    "df1 and df2 must be greater than 0 and x at least 0"
);
super::explained!(
    fcdf_explained,
    fcdf_fn,
    "fcdf(df1, df2, x)",
    "df1 and df2 must be greater than 0 and x at least 0"
);
