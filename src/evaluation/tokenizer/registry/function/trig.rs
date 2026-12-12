use crate::{
    AbacusError, AngleMode, EvalResult, Unit, Value,
    evaluation::tokenizer::registry::function::operators::{FunctionContext, FunctionOp},
    units::{dimensions::Dimensions, unit::UnitExpr},
};
use std::{
    f64::consts::{FRAC_PI_2, PI, TAU},
    sync::{Arc, OnceLock},
};

const DEG_TO_RAD: f64 = PI / 180.0;
const GRAD_TO_RAD: f64 = PI / 200.0;

#[cfg(feature = "advanced-math")]
fn parse_angle_radians(val: &Value) -> Result<f64, AbacusError> {
    if val.unit.is_dimensionless() {
        Ok(val.canonical)
    } else {
        Err(AbacusError::IncompatibleDimensions)
    }
}

fn rad_unit() -> Arc<Unit> {
    static RAD_UNIT: OnceLock<Arc<Unit>> = OnceLock::new();
    Arc::clone(RAD_UNIT.get_or_init(|| {
        Arc::new(Unit {
            scalar: 1.0,
            offset: 0.0,
            dimensions: Dimensions::DIMENSIONLESS,
            display: UnitExpr::single("rad"),
        })
    }))
}

fn angle_from_radians(ctx: &FunctionContext<'_>, radians: f64) -> Result<EvalResult, AbacusError> {
    let unit = match ctx.angle_mode {
        AngleMode::Radians => rad_unit(),
        AngleMode::Degrees => ctx.units.unit("deg")?,
        AngleMode::Gradians => ctx.units.unit("grad")?,
    };
    if !unit.is_dimensionless() {
        return Err(AbacusError::IncompatibleDimensions);
    }
    Ok(EvalResult::Scalar(Value::from_canonical(radians, unit)))
}

enum AngleInput {
    Radians(f64),
    /// Angle in a unit whose quarter-turn is exact in `f64` (degrees, gradians, turns),
    /// reduced modulo `4 * quarter_turn` before multiplying by `to_rad`.
    Exact {
        amount: f64,
        quarter_turn: f64,
        to_rad: f64,
    },
}

fn parse_angle_input(
    ctx: &FunctionContext<'_>,
    arg: &EvalResult,
) -> Result<AngleInput, AbacusError> {
    let val = arg.as_scalar()?;
    if !val.unit.is_dimensionless() {
        return Err(AbacusError::IncompatibleDimensions);
    }
    if val.unit.display.is_empty() {
        return Ok(match ctx.angle_mode {
            AngleMode::Radians => AngleInput::Radians(val.canonical),
            AngleMode::Degrees => AngleInput::Exact {
                amount: val.canonical,
                quarter_turn: 90.0,
                to_rad: DEG_TO_RAD,
            },
            AngleMode::Gradians => AngleInput::Exact {
                amount: val.canonical,
                quarter_turn: 100.0,
                to_rad: GRAD_TO_RAD,
            },
        });
    }
    if val.unit.offset == 0.0
        && val.unit.display.denominator.is_empty()
        && val.unit.display.numerator.len() == 1
    {
        let exact_spec = match val.unit.display.numerator[0].as_str() {
            "deg" | "°" | "degree" | "degrees" => Some((90.0, DEG_TO_RAD)),
            "grad" | "gon" | "gradian" | "gradians" => Some((100.0, GRAD_TO_RAD)),
            "turn" | "turns" | "rev" | "revs" => Some((0.25, TAU)),
            _ => None,
        };
        if let Some((quarter_turn, to_rad)) = exact_spec
            && (val.unit.scalar - to_rad).abs() <= 1e-12 * to_rad
        {
            return Ok(AngleInput::Exact {
                amount: val.amount(),
                quarter_turn,
                to_rad,
            });
        }
    }
    Ok(AngleInput::Radians(val.canonical))
}

/// Reduces `amount` modulo `4 * quarter_turn` into `(quadrant_mod_4, reduced)` with
/// `reduced` in `[-quarter_turn / 2, quarter_turn / 2]`. Both `%` and the subtraction
/// (by Sterbenz's lemma) are exact in IEEE-754 for finite `amount`.
fn reduce_exact(amount: f64, quarter_turn: f64) -> (u8, f64) {
    let d = amount % (4.0 * quarter_turn);
    let q = (d / quarter_turn).round();
    let r = d - q * quarter_turn;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let quadrant = (q as i32).rem_euclid(4) as u8;
    (quadrant, r)
}

/// If `rad` is (to within a few ULPs) an integer multiple of π/2 with |k| ≤ 1e6,
/// returns that multiple mod 4 so `sin(pi)` = 0, `cos(pi/2)` = 0, and `tan(pi/2)` errors,
/// while `sin(pi + 1e-12)` and large angles such as `sin(1e12)` are left untouched.
fn quarter_turns(rad: f64) -> Option<u8> {
    if !rad.is_finite() {
        return None;
    }
    let k = rad / FRAC_PI_2;
    let rounded = k.round();
    if rounded == 0.0 {
        return (rad == 0.0).then_some(0);
    }
    if rounded.abs() <= 1e6 && (k - rounded).abs() <= 8.0 * f64::EPSILON {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some((rounded as i64).rem_euclid(4) as u8)
    } else {
        None
    }
}

fn sin_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let s = match parse_angle_input(ctx, &args[0])? {
        AngleInput::Exact {
            amount,
            quarter_turn,
            to_rad,
        } => {
            if !amount.is_finite() {
                f64::NAN
            } else {
                let (quadrant, r) = reduce_exact(amount, quarter_turn);
                let r_rad = r * to_rad;
                match quadrant {
                    0 => {
                        if r == 0.0 {
                            0.0
                        } else {
                            r_rad.sin()
                        }
                    }
                    1 => {
                        if r == 0.0 {
                            1.0
                        } else {
                            r_rad.cos()
                        }
                    }
                    2 => {
                        if r == 0.0 {
                            0.0
                        } else {
                            -r_rad.sin()
                        }
                    }
                    _ => {
                        if r == 0.0 {
                            -1.0
                        } else {
                            -r_rad.cos()
                        }
                    }
                }
            }
        }
        AngleInput::Radians(rad) => match quarter_turns(rad) {
            Some(0 | 2) => 0.0,
            Some(1) => 1.0,
            Some(3) => -1.0,
            _ => rad.sin(),
        },
    };
    Ok(EvalResult::Scalar(Value::dimensionless(s)))
}

fn cos_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let c = match parse_angle_input(ctx, &args[0])? {
        AngleInput::Exact {
            amount,
            quarter_turn,
            to_rad,
        } => {
            if !amount.is_finite() {
                f64::NAN
            } else {
                let (quadrant, r) = reduce_exact(amount, quarter_turn);
                let r_rad = r * to_rad;
                match quadrant {
                    0 => {
                        if r == 0.0 {
                            1.0
                        } else {
                            r_rad.cos()
                        }
                    }
                    1 => {
                        if r == 0.0 {
                            0.0
                        } else {
                            -r_rad.sin()
                        }
                    }
                    2 => {
                        if r == 0.0 {
                            -1.0
                        } else {
                            -r_rad.cos()
                        }
                    }
                    _ => {
                        if r == 0.0 {
                            0.0
                        } else {
                            r_rad.sin()
                        }
                    }
                }
            }
        }
        AngleInput::Radians(rad) => match quarter_turns(rad) {
            Some(0) => 1.0,
            Some(1 | 3) => 0.0,
            Some(2) => -1.0,
            _ => rad.cos(),
        },
    };
    Ok(EvalResult::Scalar(Value::dimensionless(c)))
}

fn tan_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let t = match parse_angle_input(ctx, &args[0])? {
        AngleInput::Exact {
            amount,
            quarter_turn,
            to_rad,
        } => {
            if !amount.is_finite() {
                f64::NAN
            } else {
                let (quadrant, r) = reduce_exact(amount, quarter_turn);
                let r_rad = r * to_rad;
                match quadrant {
                    0 | 2 => {
                        if r == 0.0 {
                            0.0
                        } else {
                            r_rad.tan()
                        }
                    }
                    _ => {
                        if r == 0.0 {
                            return Err(AbacusError::EvaluationError(
                                "tan is undefined at odd multiples of 90°".to_string(),
                            ));
                        }
                        -1.0 / r_rad.tan()
                    }
                }
            }
        }
        AngleInput::Radians(rad) => match quarter_turns(rad) {
            Some(0 | 2) => 0.0,
            Some(_) => {
                return Err(AbacusError::EvaluationError(
                    "tan is undefined at odd multiples of 90°".to_string(),
                ));
            }
            None => rad.tan(),
        },
    };
    Ok(EvalResult::Scalar(Value::dimensionless(t)))
}

/// Checks that an argument is dimensionless and lies in `domain`.
/// `func` and `described` name the function and its domain for the error message.
fn ranged_arg(
    val: &Value,
    func: &str,
    described: &str,
    domain: impl Fn(f64) -> bool,
) -> Result<f64, AbacusError> {
    if !val.unit.is_dimensionless() {
        return Err(AbacusError::IncompatibleDimensions);
    }
    let x = val.canonical;
    if !domain(x) {
        return Err(
            crate::evaluation::tokenizer::registry::function::math_helpers::domain_error(
                func, described,
            ),
        );
    }
    Ok(x)
}

fn asin_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let x = ranged_arg(args[0].as_scalar()?, "asin", "values from -1 to 1", |x| {
        (-1.0..=1.0).contains(&x)
    })?;
    angle_from_radians(ctx, x.asin())
}

fn acos_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let x = ranged_arg(args[0].as_scalar()?, "acos", "values from -1 to 1", |x| {
        (-1.0..=1.0).contains(&x)
    })?;
    angle_from_radians(ctx, x.acos())
}

fn atan_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let x = ranged_arg(args[0].as_scalar()?, "atan", "numbers", |x| !x.is_nan())?;
    angle_from_radians(ctx, x.atan())
}

fn atan2_ctx(ctx: &FunctionContext<'_>, args: &[EvalResult]) -> Result<EvalResult, AbacusError> {
    let y = args[0].as_scalar()?;
    let x = args[1].as_scalar()?;
    if y.unit.is_affine() || x.unit.is_affine() {
        return Err(AbacusError::AffineUnitOperation("compute atan2 of"));
    }
    if !y.unit.is_compatible_with(&x.unit) {
        return Err(AbacusError::IncompatibleDimensions);
    }
    angle_from_radians(ctx, y.canonical.atan2(x.canonical))
}

#[cfg(feature = "advanced-math")]
fn sinh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let rad = parse_angle_radians(&args[0])?;
    Ok(Value::dimensionless(rad.sinh()))
}

#[cfg(feature = "advanced-math")]
fn cosh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let rad = parse_angle_radians(&args[0])?;
    Ok(Value::dimensionless(rad.cosh()))
}

#[cfg(feature = "advanced-math")]
fn tanh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let rad = parse_angle_radians(&args[0])?;
    Ok(Value::dimensionless(rad.tanh()))
}

// Inverse hyperbolic functions return plain numbers: their results are not angles.
#[cfg(feature = "advanced-math")]
fn asinh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let x = ranged_arg(&args[0], "asinh", "numbers", |x| !x.is_nan())?;
    Ok(Value::dimensionless(x.asinh()))
}

#[cfg(feature = "advanced-math")]
fn acosh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let x = ranged_arg(&args[0], "acosh", "values of 1 or more", |x| x >= 1.0)?;
    Ok(Value::dimensionless(x.acosh()))
}

#[cfg(feature = "advanced-math")]
fn atanh_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let x = ranged_arg(&args[0], "atanh", "values strictly between -1 and 1", |x| {
        x > -1.0 && x < 1.0
    })?;
    Ok(Value::dimensionless(x.atanh()))
}

pub fn register_trig() -> Vec<FunctionOp> {
    vec![
        FunctionOp::with_context_fn("sin", 1, 1, sin_ctx),
        FunctionOp::with_context_fn("cos", 1, 1, cos_ctx),
        FunctionOp::with_context_fn("tan", 1, 1, tan_ctx),
        FunctionOp::with_context_fn("asin", 1, 1, asin_ctx),
        FunctionOp::with_context_fn("acos", 1, 1, acos_ctx),
        FunctionOp::with_context_fn("atan", 1, 1, atan_ctx),
        FunctionOp::with_context_fn("atan2", 2, 2, atan2_ctx),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("sinh", 1, 1, sinh_fn),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("cosh", 1, 1, cosh_fn),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("tanh", 1, 1, tanh_fn),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("asinh", 1, 1, asinh_fn),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("acosh", 1, 1, acosh_fn),
        #[cfg(feature = "advanced-math")]
        FunctionOp::scalar("atanh", 1, 1, atanh_fn),
    ]
}
