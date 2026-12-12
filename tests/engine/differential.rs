//! The tree evaluator, the compiled VM ([`Abacus::compile`] + [`Abacus::eval_compiled`]) and
//! [`Abacus::eval_into`] must agree on every expression. `fuzz/fuzz_targets/fuzz_differential.rs`
//! checks the same property on generated input; this runs it over the golden expressions.

#![cfg(feature = "date")]

use abacus::{Abacus, AngleMode, Date, TimeZone};

const GOLDEN: &str = include_str!("../data/golden.tsv");

fn engines() -> [Abacus; 2] {
    let tz = TimeZone::parse("UTC").unwrap();
    let now: Date = "2026-10-21 09:30:00".parse().unwrap();
    [
        Abacus::standard()
            .with_now(now.clone())
            .with_default_timezone(tz.clone()),
        Abacus::standard()
            .with_now(now)
            .with_default_timezone(tz)
            .with_angle_mode(AngleMode::Degrees)
            .with_strict_dimensions(true),
    ]
}

/// A disagreement between the evaluation paths for `expr`, if any.
fn disagreement(calc: &Abacus, expr: &str) -> Option<String> {
    let tree = calc.eval(expr).map(|r| calc.format_result(&r));
    let mut into = String::new();
    let into = calc.eval_into(expr, &mut into).map(|()| into);
    if tree.as_ref().ok() != into.as_ref().ok() || tree.is_ok() != into.is_ok() {
        return Some(format!("eval {tree:?} vs eval_into {into:?}"));
    }
    if let Ok(compiled) = calc.compile(expr) {
        let vm = calc
            .eval_compiled(&compiled)
            .map(|r| calc.format_result(&r));
        if tree.as_ref().ok() != vm.as_ref().ok() || tree.is_ok() != vm.is_ok() {
            return Some(format!("eval {tree:?} vs compiled {vm:?}"));
        }
    } else if tree.is_ok() {
        return Some(format!("eval {tree:?} but compile failed"));
    }
    None
}

#[test]
fn evaluation_paths_agree_on_golden_expressions() {
    let mut failures = Vec::new();
    for calc in engines() {
        for line in GOLDEN.lines() {
            let Some(expr) = line.split('\t').next() else {
                continue;
            };
            let expr = expr
                .replace("\\t", "\t")
                .replace("\\n", "\n")
                .replace("\\\\", "\\");
            if let Some(problem) = disagreement(&calc, &expr) {
                failures.push(format!("{expr:?}: {problem}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures[..failures.len().min(30)].join("\n")
    );
}
