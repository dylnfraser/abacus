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
