/// Turns the generic invalid-argument error into one naming the function's signature and what
/// its arguments must be (`invt(p, df): p must be …`), so swapped arguments are easy to spot.
#[cfg(feature = "distributions")]
pub(crate) fn explain_arguments(
    err: crate::AbacusError,
    signature: &str,
    rule: &str,
) -> crate::AbacusError {
    if err == crate::AbacusError::IncompatibleFunctionArguments {
        crate::AbacusError::EvaluationError(format!("{signature}: {rule}"))
    } else {
        err
    }
}

/// Whether `df` is a valid number of degrees of freedom: finite and greater than 0. Fractions
/// are allowed, since Welch's t-test and similar approximations produce them.
#[cfg(feature = "distributions")]
pub(crate) fn is_degrees_of_freedom(df: f64) -> bool {
    df.is_finite() && df > 0.0
}

/// Defines `$wrapper`, which calls `$inner` and explains invalid arguments.
#[cfg(feature = "distributions")]
macro_rules! explained {
    ($wrapper:ident, $inner:ident, $signature:literal, $rule:literal) => {
        fn $wrapper(args: &[crate::Value]) -> Result<crate::Value, crate::AbacusError> {
            $inner(args).map_err(|e| {
                crate::evaluation::tokenizer::registry::function::distributions::explain_arguments(
                    e, $signature, $rule,
                )
            })
        }
    };
}
#[cfg(feature = "distributions")]
pub(crate) use explained;

#[cfg(feature = "distributions")]
pub mod binomial;
#[cfg(feature = "distributions")]
pub mod chi_square;
#[cfg(feature = "distributions")]
pub mod exponential;
#[cfg(feature = "distributions")]
pub mod f_dist;
#[cfg(feature = "distributions")]
pub mod geometric;
#[cfg(feature = "distributions")]
pub mod hypergeometric;
#[cfg(feature = "distributions")]
pub mod normal;
#[cfg(feature = "distributions")]
pub mod poisson;
pub mod special;
#[cfg(feature = "distributions")]
pub mod student_t;
#[cfg(feature = "distributions")]
pub mod uniform;

#[cfg(feature = "distributions")]
use crate::evaluation::tokenizer::registry::function::operators::FunctionOp;

#[cfg(feature = "distributions")]
#[must_use]
pub fn register_distributions() -> Vec<FunctionOp> {
    let mut functions = Vec::with_capacity(25);
    binomial::register_binomial(&mut functions);
    geometric::register_geometric(&mut functions);
    poisson::register_poisson(&mut functions);
    normal::register_normal(&mut functions);
    student_t::register_student_t(&mut functions);
    chi_square::register_chi_square(&mut functions);
    f_dist::register_f_dist(&mut functions);
    exponential::register_exponential(&mut functions);
    hypergeometric::register_hypergeometric(&mut functions);
    uniform::register_uniform(&mut functions);
    functions
}
