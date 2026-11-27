#![no_main]

//! Fuzzes evaluation under varied engine configurations. The first two bytes select the
//! configuration; the rest is the expression.

use std::cell::RefCell;

use abacus::{Abacus, AngleMode, IntervalStyle, Notation, UnitStyle};
use libfuzzer_sys::fuzz_target;

thread_local! {
    static CALC: RefCell<Abacus> = RefCell::new(Abacus::standard());
}

fuzz_target!(|data: &[u8]| {
    let [a, b, rest @ ..] = data else {
        return;
    };
    let Ok(expr) = std::str::from_utf8(rest) else {
        return;
    };

    CALC.with(|cell| {
        let mut calc = cell.borrow_mut();
        calc.reset_standard_variables();
        calc.set_angle_mode(match a & 0b11 {
            0 => AngleMode::Radians,
            1 => AngleMode::Degrees,
            _ => AngleMode::Gradians,
        });
        calc.set_notation(match (a >> 2) & 0b11 {
            0 => Notation::Standard,
            1 => Notation::Scientific,
            _ => Notation::Engineering,
        });
        calc.set_interval_style(if a & 0b1_0000 == 0 {
            IntervalStyle::Bracket
        } else {
            IntervalStyle::Range
        });
        calc.set_implicit_multiplication(a & 0b10_0000 == 0);
        calc.set_auto_derived_units(a & 0b100_0000 == 0);
        calc.set_follow_significant_figures(a & 0b1000_0000 != 0);
        calc.set_unit_style(match (b >> 6) & 0b11 {
            1 => UnitStyle::Fractional,
            2 => UnitStyle::Exponential,
            _ => UnitStyle::Mixed,
        });

        calc.set_significant_figures(None);
        calc.set_decimal_places(None);
        match b & 0b11 {
            1 => {
                calc.set_significant_figures(usize::from((b >> 2) & 0x0f) + 1);
            }
            2 => {
                calc.set_decimal_places(usize::from((b >> 2) & 0x0f));
            }
            _ => {}
        }

        // Exercise immutable, diagnostic, compiled, formatting, and variable-assigning paths.
        match calc.eval_detailed(expr) {
            Ok(res) => {
                let _ = calc.format_result(&res);
            }
            Err(diag) => {
                let _ = diag.to_string();
            }
        }
        if let Ok(compiled) = calc.compile(expr) {
            let _ = calc.eval_compiled(&compiled);
        }
        let _ = calc.eval_mut(expr);
    });
});
