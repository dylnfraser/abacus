use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{check_dimensionless, operators::FunctionOp},
};

/// unifpdf(a, b, x)
fn unifpdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let a = args[0].canonical;
    let b = args[1].canonical;
    let x = args[2].canonical;

    if !a.is_finite() || !b.is_finite() || a >= b || x.is_nan() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let pdf = if x >= a && x <= b {
        let span = b - a;
        if span.is_finite() {
            1.0 / span
        } else {
            0.5 / (0.5 * b - 0.5 * a)
        }
    } else {
        0.0
    };

    Ok(Value::dimensionless(pdf))
}

/// unifcdf(a, b, x)
fn unifcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let a = args[0].canonical;
    let b = args[1].canonical;
    let x = args[2].canonical;

    if !a.is_finite() || !b.is_finite() || a >= b || x.is_nan() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let cdf = if x < a {
        0.0
    } else if x > b {
        1.0
    } else {
        let span = b - a;
        if span.is_finite() {
            (x - a) / span
        } else {
            (0.5 * x - 0.5 * a) / (0.5 * b - 0.5 * a)
        }
    };

    Ok(Value::dimensionless(cdf))
}

/// invunif(p, a, b)
fn invunif_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let p = args[0].canonical;
    let a = args[1].canonical;
    let b = args[2].canonical;

    if !(0.0..=1.0).contains(&p) || !a.is_finite() || !b.is_finite() || a >= b {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let x = (1.0 - p) * a + p * b;
    Ok(Value::dimensionless(x))
}

pub fn register_uniform(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("unifpdf", 3, 3, unifpdf_explained),
        FunctionOp::scalar("unifcdf", 3, 3, unifcdf_explained),
        FunctionOp::scalar("invunif", 3, 3, invunif_explained),
    ]);
}

super::explained!(
    unifpdf_explained,
    unifpdf_fn,
    "unifpdf(a, b, x)",
    "a must be less than b"
);
super::explained!(
    unifcdf_explained,
    unifcdf_fn,
    "unifcdf(a, b, x)",
    "a must be less than b"
);
super::explained!(
    invunif_explained,
    invunif_fn,
    "invunif(p, a, b)",
    "p must be a probability from 0 to 1 and a less than b"
);
