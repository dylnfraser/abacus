use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{
        check_dimensionless, math_helpers::domain_error, operators::FunctionOp,
    },
};
use std::sync::Arc;

/// Natural logarithm, `ln(x)`.
fn ln_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;
    let x = args[0].canonical;
    if x <= 0.0 || x.is_nan() {
        return Err(domain_error("ln", "positive numbers"));
    }
    Ok(Value::dimensionless(x.ln()))
}

/// Base-10 logarithm, `log10(x)`.
fn log10_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;
    let x = args[0].canonical;
    if x <= 0.0 || x.is_nan() {
        return Err(domain_error("log10", "positive numbers"));
    }
    Ok(Value::dimensionless(x.log10()))
}

/// Base-2 logarithm, `log2(x)`.
fn log2_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;
    let x = args[0].canonical;
    if x <= 0.0 || x.is_nan() {
        return Err(domain_error("log2", "positive numbers"));
    }
    Ok(Value::dimensionless(x.log2()))
}

/// `log(x)` (base 10) or `log(x, base)`.
fn log_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;
    let x = args[0].canonical;
    if x <= 0.0 || x.is_nan() {
        return Err(domain_error("log", "positive numbers"));
    }

    if args.len() == 1 {
        Ok(Value::dimensionless(x.log10()))
    } else {
        let base = args[1].canonical;
        if !(base > 0.0 && base.is_finite()) || base == 1.0 {
            return Err(AbacusError::EvaluationError(
                "log base must be a positive number other than 1".to_string(),
            ));
        }
        let result = if base == 10.0 {
            x.log10()
        } else if base == 2.0 {
            x.log2()
        } else if base == std::f64::consts::E {
            x.ln()
        } else {
            x.log(base)
        };
        Ok(Value::dimensionless(result))
    }
}

/// `exp(x)` = e^x.
fn exp_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;
    let x = args[0].canonical;
    Ok(Value::dimensionless(x.exp()))
}

/// Absolute value, `abs(x)`. Keeps the unit.
fn abs_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let val = &args[0];
    if val.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("abs"));
    }
    let canonical = val.canonical.abs();
    Ok(Value {
        canonical,
        unit: Arc::clone(&val.unit),
    })
}

/// `floor(x)`. Keeps the unit.
fn floor_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let val = &args[0];
    let unit_amount = val.amount();
    let floored_amount = unit_amount.floor();
    Ok(Value::new(floored_amount, Arc::clone(&val.unit)))
}

/// `ceil(x)`. Keeps the unit.
fn ceil_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let val = &args[0];
    let unit_amount = val.amount();
    let ceiled_amount = unit_amount.ceil();
    Ok(Value::new(ceiled_amount, Arc::clone(&val.unit)))
}

/// `round(x)`. Keeps the unit.
fn round_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let val = &args[0];
    let unit_amount = val.amount();
    let rounded_amount = unit_amount.round();
    Ok(Value::new(rounded_amount, Arc::clone(&val.unit)))
}

/// `sign(x)`: 1, 0 or -1 (`NaN` for `NaN`).
fn sign_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let val = &args[0];
    if val.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("sign"));
    }
    let x = val.amount();
    let s = if x.is_nan() {
        f64::NAN
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    };
    Ok(Value::dimensionless(s))
}

pub fn register_math() -> Vec<FunctionOp> {
    vec![
        FunctionOp::scalar("ln", 1, 1, ln_fn),
        FunctionOp::scalar("log10", 1, 1, log10_fn),
        FunctionOp::scalar("log2", 1, 1, log2_fn),
        FunctionOp::scalar("log", 1, 2, log_fn),
        FunctionOp::scalar("exp", 1, 1, exp_fn),
        FunctionOp::scalar("abs", 1, 1, abs_fn),
        FunctionOp::scalar("floor", 1, 1, floor_fn),
        FunctionOp::scalar("ceil", 1, 1, ceil_fn),
        FunctionOp::scalar("round", 1, 1, round_fn),
        FunctionOp::scalar("sign", 1, 1, sign_fn),
    ]
}
