use crate::{
    AbacusError, Value,
    evaluation::tokenizer::registry::function::{check_dimensionless, operators::FunctionOp},
};
use std::sync::Arc;

/// `(1 + rate)^n`. When `1 + rate` is exactly representable (such as 0.5) `powf` is used as is;
/// otherwise `exp(n·ln_1p(rate))` avoids amplifying the rounding of `1 + rate` by `n`.
fn growth(rate: f64, n: f64) -> f64 {
    if rate > -1.0 && (1.0 + rate) - 1.0 != rate {
        (n * rate.ln_1p()).exp()
    } else {
        (1.0 + rate).powf(n)
    }
}

/// Annuity factor `((1 + rate)^n − 1) / rate`. When `(1 + rate)^n` is close to 1, subtracting 1
/// cancels catastrophically (the naive form gives `fv(1e-12, 360, -100)` = 36003.2 instead of
/// 36000.000006), so that regime uses `exp_m1`.
fn annuity_factor(rate: f64, n: f64) -> f64 {
    if rate > -1.0 {
        let x = n * rate.ln_1p();
        if x.abs() < 1.0 {
            return x.exp_m1() / rate;
        }
    }
    (growth(rate, n) - 1.0) / rate
}

/// Parses the common `(rate, nper, base, [opt])` arguments of `pmt`, `fv`, and `pv`.
fn parse_tvm_args(args: &[Value]) -> Result<(f64, f64, &Value, f64), AbacusError> {
    check_dimensionless(&args[0..2])?;
    let rate = args[0].canonical;
    let nper = args[1].canonical;
    let base = &args[2];
    let opt = if args.len() == 4 {
        if !args[3].unit.is_compatible_with(&base.unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }
        args[3].canonical
    } else {
        0.0
    };
    if !rate.is_finite()
        || !nper.is_finite()
        || !base.canonical.is_finite()
        || !opt.is_finite()
        || (rate < -1.0 && nper.fract() != 0.0)
    {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    Ok((rate, nper, base, opt))
}

/// When `rate > -1` and `x = nper · ln(1 + rate) > 0`, returns `(v, a)` where
/// `v = (1 + rate)^(-nper)` and `a = (1 - v) / rate`, avoiding overflow of `(1 + rate)^nper`.
fn discounted_factors(rate: f64, nper: f64) -> Option<(f64, f64)> {
    if rate > -1.0 {
        let x = nper * rate.ln_1p();
        if x > 0.0 {
            return Some(((-x).exp(), -(-x).exp_m1() / rate));
        }
    }
    None
}

/// `pmt(rate, nper, pv)` or `pmt(rate, nper, pv, fv)`.
fn pmt_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (rate, nper, pv_val, fv_canonical) = parse_tvm_args(args)?;
    if nper == 0.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let pmt_canonical = if rate == 0.0 {
        -(pv_val.canonical + fv_canonical) / nper
    } else if let Some((v, a)) = discounted_factors(rate, nper) {
        // Divide numerator and denominator by (1 + rate)^nper so large rate*nper does not
        // overflow to inf/inf = NaN.
        -(pv_val.canonical + fv_canonical * v) / a
    } else {
        -(pv_val.canonical * growth(rate, nper) + fv_canonical) / annuity_factor(rate, nper)
    };

    Ok(Value {
        canonical: pmt_canonical,
        unit: Arc::clone(&pv_val.unit),
    })
}

/// `fv(rate, nper, pmt, pv)`.
fn fv_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (rate, nper, pmt_val, pv_canonical) = parse_tvm_args(args)?;

    let fv_canonical = if rate == 0.0 {
        -(pv_canonical + pmt_val.canonical * nper)
    } else {
        -pv_canonical * growth(rate, nper) - pmt_val.canonical * annuity_factor(rate, nper)
    };

    Ok(Value {
        canonical: fv_canonical,
        unit: Arc::clone(&pmt_val.unit),
    })
}

/// `pv(rate, nper, pmt, fv)`.
fn pv_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let (rate, nper, pmt_val, fv_canonical) = parse_tvm_args(args)?;

    let pv_canonical = if rate == 0.0 {
        -(fv_canonical + pmt_val.canonical * nper)
    } else if let Some((v, a)) = discounted_factors(rate, nper) {
        -(fv_canonical * v + pmt_val.canonical * a)
    } else {
        (-fv_canonical - pmt_val.canonical * annuity_factor(rate, nper)) / growth(rate, nper)
    };

    Ok(Value {
        canonical: pv_canonical,
        unit: Arc::clone(&pmt_val.unit),
    })
}

/// `npv(rate, cashflow1, cashflow2, ...)`.
///
/// Uses the Excel convention: the first cash flow is discounted by one period (t = 1).
/// To include an undiscounted initial outlay, add it outside: `cf0 + npv(rate, cf1, …)`.
fn npv_fn(args: &[Value]) -> Result<Value, AbacusError> {
    check_dimensionless(&args[0..1])?;
    let rate = args[0].canonical;
    if !rate.is_finite() || rate == -1.0 {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let first_cashflow = &args[1];
    let base = 1.0 + rate;
    let mut acc = 0.0;
    for cf in args[1..].iter().rev() {
        if !cf.unit.is_compatible_with(&first_cashflow.unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }
        if !cf.canonical.is_finite() {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        acc = (acc + cf.canonical) / base;
    }

    Ok(Value {
        canonical: acc,
        unit: Arc::clone(&first_cashflow.unit),
    })
}

/// Evaluates `(f(r), f'(r), mag(r))` in a single Horner pass, where `f(r)` has the exact same
/// roots and sign as `NPV(r)` for all `r > -1`:
/// - For `r >= 0`, evaluates `NPV(u) = Σ c_k · u^k` with `u = 1/(1+r) ∈ (0, 1]`.
/// - For `-1 < r < 0`, evaluates `P(w) = (1+r)^m · NPV(r) = Σ c_k · w^(m-k)` with
///   `w = 1+r ∈ (0, 1)` so steep negative rates never overflow.
fn irr_eval(cfs: &[f64], r: f64) -> (f64, f64, f64) {
    if r >= 0.0 {
        let u = 1.0 / (1.0 + r);
        let mut q = cfs[cfs.len() - 1];
        let mut dq = 0.0;
        let mut mag = q.abs();
        for &cf in cfs[..cfs.len() - 1].iter().rev() {
            dq = dq * u + q;
            q = q * u + cf;
            mag = mag * u + cf.abs();
        }
        (q, -u * u * dq, mag)
    } else {
        let w = 1.0 + r;
        let mut p = cfs[0];
        let mut dp = 0.0;
        let mut mag = p.abs();
        for &cf in &cfs[1..] {
            dp = dp * w + p;
            p = p * w + cf;
            mag = mag * w + cf.abs();
        }
        (p, dp, mag)
    }
}

/// Bisects a bracketed NPV root between rates `a` and `b`.
fn bisect_root(cfs: &[f64], a: f64, b: f64) -> f64 {
    let (mut lo, mut hi) = if a < b { (a, b) } else { (b, a) };
    let lo_pos = irr_eval(cfs, lo).0 > 0.0;
    for _ in 0..200 {
        let mid = f64::midpoint(lo, hi);
        if mid <= lo || mid >= hi {
            break;
        }
        let (f, _, _) = irr_eval(cfs, mid);
        if f == 0.0 {
            return mid;
        }
        if (f > 0.0) == lo_pos {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f64::midpoint(lo, hi)
}

/// Internal rate of return, `irr(cashflow0, cashflow1, cashflow2, ...)`.
///
/// The first cash flow is at t = 0. Requires at least one positive and one negative cash
/// flow. Newton's method is tried first from a 10% guess (Excel's default), so when several
/// rates make the NPV zero the root nearest 10% is typically returned. If Newton fails, the
/// rate axis is scanned for a sign change and the root is refined by bisection. An error is
/// returned if no root is found. Convergence is judged relative to the discounted cash-flow
/// magnitudes, so the result does not depend on the currency scale.
fn irr_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let mut buf = [0.0_f64; 255];
    if args.len() > buf.len() {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }
    let first_cf = &args[0];
    let mut len = args.len();
    for (slot, cf) in buf[..len].iter_mut().zip(args) {
        if !cf.unit.is_compatible_with(&first_cf.unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }
        if !cf.canonical.is_finite() {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        *slot = cf.canonical;
    }
    while len > 0 && buf[len - 1] == 0.0 {
        len -= 1;
    }
    let cfs = &buf[..len];
    if cfs.len() < 2 || !cfs.iter().any(|&c| c > 0.0) || !cfs.iter().any(|&c| c < 0.0) {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    // Newton from 10%. Checking both residual and step tolerance avoids limit-cycling near r = 0.
    let mut r = 0.1;
    for _ in 0..100 {
        let (f, d, mag) = irr_eval(cfs, r);
        if !f.is_finite() || !mag.is_finite() {
            break;
        }
        if f == 0.0 {
            return Ok(Value::dimensionless(r));
        }
        let residual_ok = f.abs() <= 16.0 * f64::EPSILON * mag;
        if d == 0.0 || !d.is_finite() {
            if residual_ok {
                return Ok(Value::dimensionless(r));
            }
            break;
        }
        let next = r - f / d;
        if !next.is_finite() || next <= -1.0 {
            if residual_ok {
                return Ok(Value::dimensionless(r));
            }
            break;
        }
        let step_ok = (next - r).abs() <= 4.0 * f64::EPSILON * (1.0 + next.abs());
        if step_ok || residual_ok {
            let (fn_, _, mag_n) = irr_eval(cfs, next);
            if fn_.is_finite()
                && mag_n.is_finite()
                && fn_.abs() <= f.abs()
                && fn_.abs() <= 1e-9 * mag_n
            {
                return Ok(Value::dimensionless(next));
            }
            if residual_ok {
                return Ok(Value::dimensionless(r));
            }
            break;
        }
        r = next;
    }

    // Newton failed: sweep outwards from 10% (down towards -100%, up towards 1e6) for a sign
    // change of the NPV, then bisect it.
    let (f_start, _, mag_start) = irr_eval(cfs, 0.1);
    if f_start.is_finite()
        && mag_start.is_finite()
        && (f_start == 0.0 || f_start.abs() <= 16.0 * f64::EPSILON * mag_start)
    {
        return Ok(Value::dimensionless(0.1));
    }

    let downward = std::iter::successors(Some(0.1_f64), |&x| Some(-1.0 + (x + 1.0) * 0.8))
        .take_while(|&x| x > -1.0 + 1e-12);
    let upward =
        std::iter::successors(Some(0.1_f64), |&x| Some(x * 1.25 + 0.01)).take_while(|&x| x < 1e6);
    let sweeps: [&mut dyn Iterator<Item = f64>; 2] = [&mut downward.skip(1), &mut upward.skip(1)];
    for sweep in sweeps {
        let (mut prev, mut f_prev) = (0.1, f_start);
        for x in sweep {
            let (f, _, mag) = irr_eval(cfs, x);
            if !f.is_finite() {
                continue;
            }
            if f == 0.0 || (mag.is_finite() && f.abs() <= 16.0 * f64::EPSILON * mag) {
                return Ok(Value::dimensionless(x));
            }
            if f_prev.is_finite() && (f > 0.0) != (f_prev > 0.0) {
                return Ok(Value::dimensionless(bisect_root(cfs, prev, x)));
            }
            (prev, f_prev) = (x, f);
        }
    }

    Err(AbacusError::EvaluationError(
        "irr did not converge: no rate makes the NPV zero".to_string(),
    ))
}

/// `compound(principal, rate, time)` or `compound(principal, rate, time, n)`.
fn compound_fn(args: &[Value]) -> Result<Value, AbacusError> {
    let principal = &args[0];
    check_dimensionless(&args[1..=2])?;

    let rate = args[1].canonical;
    let time = args[2].canonical;
    let n = if args.len() == 4 {
        if !args[3].unit.is_dimensionless() {
            return Err(AbacusError::IncompatibleDimensions);
        }
        args[3].canonical
    } else {
        1.0 // annual compounding
    };

    if !principal.canonical.is_finite()
        || !rate.is_finite()
        || !time.is_finite()
        || !n.is_finite()
        || n <= 0.0
        || (rate / n < -1.0 && (n * time).fract() != 0.0)
    {
        return Err(AbacusError::IncompatibleFunctionArguments);
    }

    let amount_canonical = principal.canonical * growth(rate / n, n * time);

    Ok(Value {
        canonical: amount_canonical,
        unit: Arc::clone(&principal.unit),
    })
}

pub fn register_financial() -> Vec<FunctionOp> {
    vec![
        FunctionOp::scalar("pmt", 3, 4, pmt_fn),
        FunctionOp::scalar("fv", 3, 4, fv_fn),
        FunctionOp::scalar("pv", 3, 4, pv_fn),
        FunctionOp::scalar("npv", 2, 255, npv_fn),
        FunctionOp::scalar("irr", 2, 255, irr_fn),
        FunctionOp::scalar("compound", 3, 4, compound_fn),
    ]
}
