use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{check_dimensionless, operators::FunctionOp},
};

/// exppdf(lambda, x)
fn exppdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let lambda = args[0].canonical;
    let x = args[1].canonical;

    if !lambda.is_finite() || lambda <= 0.0 || x.is_nan() || x < 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let pdf = lambda * (-lambda * x).exp();
    Ok(Value::dimensionless(pdf))
}

/// expcdf(lambda, x)
fn expcdf_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let lambda = args[0].canonical;
    let x = args[1].canonical;

    if !lambda.is_finite() || lambda <= 0.0 || x.is_nan() || x < 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let cdf = -(-lambda * x).exp_m1();
    Ok(Value::dimensionless(cdf))
}

/// invexp(p, lambda)
fn invexp_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(args)?;

    let p = args[0].canonical;
    let lambda = args[1].canonical;

    if !(p > 0.0 && p < 1.0) || !lambda.is_finite() || lambda <= 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let x = -(-p).ln_1p() / lambda;
    Ok(Value::dimensionless(x))
}

pub fn register_exponential(out: &mut Vec<FunctionOp>) {
    out.extend([
        FunctionOp::scalar("exppdf", 2, 2, exppdf_explained),
        FunctionOp::scalar("expcdf", 2, 2, expcdf_explained),
        FunctionOp::scalar("invexp", 2, 2, invexp_explained),
    ]);
}

super::explained!(
    exppdf_explained,
    exppdf_fn,
    "exppdf(lambda, x)",
    "lambda must be greater than 0 and x at least 0"
);
super::explained!(
    expcdf_explained,
    expcdf_fn,
    "expcdf(lambda, x)",
    "lambda must be greater than 0 and x at least 0"
);
super::explained!(
    invexp_explained,
    invexp_fn,
    "invexp(p, lambda)",
    "p must be a probability strictly between 0 and 1 and lambda greater than 0"
);
