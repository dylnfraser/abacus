use crate::{AbacusError, Value};
use std::sync::Arc;

/// An arithmetic range such as `1..5..2`, producing its values lazily.
///
/// Function calls collect the values into their argument list, so the parser enforces
/// [`RangeSeq::MAX_RANGE_ELEMENTS`] across all ranges of an evaluation, not just per range.
pub struct RangeSeq {
    pub start: f64,
    pub step: f64,
    pub count: usize,
    pub unit: Arc<crate::units::unit::Unit>,
}

impl RangeSeq {
    /// Maximum number of range values per evaluation.
    pub const MAX_RANGE_ELEMENTS: usize = 100_000;

    pub fn new(start: Value, end: Value, custom_step: Option<Value>) -> Result<Self, AbacusError> {
        if !start.unit.is_compatible_with(&end.unit) {
            return Err(AbacusError::IncompatibleDimensions);
        }

        let start_val = start.canonical;
        let end_val = end.canonical;

        let step_abs = match custom_step {
            Some(step_val) => {
                if step_val.unit.is_compatible_with(&start.unit) {
                    // For affine units (`2 °C`), the step is a temperature delta (`2 K`), not an
                    // absolute temperature (`275.15 K`).
                    if step_val.unit.is_affine() {
                        (step_val.canonical - step_val.unit.offset).abs()
                    } else {
                        step_val.canonical.abs()
                    }
                } else if step_val.unit.is_plain_number() && !start.unit.is_dimensionless() {
                    (step_val.canonical * start.unit.scalar).abs()
                } else {
                    return Err(AbacusError::IncompatibleDimensions);
                }
            }
            None => start.unit.scalar.abs(),
        };

        if !start_val.is_finite()
            || !end_val.is_finite()
            || !step_abs.is_finite()
            || step_abs <= 0.0
        {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }

        let diff = (end_val - start_val).abs();
        // Scale tolerance to the range span and step (never clamped to 1.0, which corrupted
        // tiny-unit ranges like `0 fm..5 fm..1 fm`), and cap well below one step.
        let epsilon = (1e-12 * diff.max(step_abs)).min(1e-6 * step_abs);
        let count_f64 = ((diff + epsilon) / step_abs).floor();
        if !count_f64.is_finite()
            || count_f64 < 0.0
            || count_f64 > (Self::MAX_RANGE_ELEMENTS - 1) as f64
        {
            return Err(AbacusError::IncompatibleFunctionArguments);
        }
        let count = count_f64 as usize + 1;
        let step = if start_val <= end_val {
            step_abs
        } else {
            -step_abs
        };

        Ok(Self {
            start: start_val,
            step,
            count,
            unit: start.unit,
        })
    }

    /// The range's values, produced on demand.
    pub fn iter(&self) -> impl Iterator<Item = Value> + '_ {
        let unit = &self.unit;
        let start = self.start;
        let step = self.step;
        (0..self.count).map(move |i| Value {
            canonical: start + (i as f64) * step,
            unit: Arc::clone(unit),
        })
    }
}
