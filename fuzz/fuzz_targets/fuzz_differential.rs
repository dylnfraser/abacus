//! Differential target: the tree evaluator, the compiled VM and `eval_into` must agree.
//!
//! For every input, `eval` and `eval_into` must both succeed with the same displayed result or
//! both fail, and when the expression compiles, `eval_compiled` must match `eval` the same way.
//! Expressions that `eval` accepts must also compile. A fixed clock and timezone keep
//! clock-dependent expressions (`now`, `3pm`) comparable between calls.
#![no_main]

use std::cell::RefCell;

use abacus::{Abacus, Date, TimeZone};
use libfuzzer_sys::fuzz_target;

thread_local! {
    static CALC: RefCell<Abacus> = RefCell::new(
        Abacus::standard()
            .with_now("2026-10-21 09:30:00".parse::<Date>().unwrap())
            .with_default_timezone(TimeZone::utc()),
    );
}

fuzz_target!(|data: &[u8]| {
    let Ok(expr) = std::str::from_utf8(data) else {
        return;
    };
    if expr.len() > 512 {
        return;
    }
    CALC.with(|cell| {
        let calc = cell.borrow();
        let tree = calc.eval(expr).map(|r| calc.format_result(&r));

        let mut into = String::new();
        let into = calc.eval_into(expr, &mut into).map(|()| into);
        assert_eq!(
            tree.as_ref().ok(),
            into.as_ref().ok(),
            "eval vs eval_into for {expr:?}: {tree:?} / {into:?}"
        );

        match calc.compile(expr) {
            Ok(compiled) => {
                let vm = calc.eval_compiled(&compiled).map(|r| calc.format_result(&r));
                assert_eq!(
                    tree.as_ref().ok(),
                    vm.as_ref().ok(),
                    "eval vs compiled for {expr:?}: {tree:?} / {vm:?}"
                );
            }
            Err(diag) => assert!(
                tree.is_err(),
                "eval accepted {expr:?} ({tree:?}) but compile failed: {diag}"
            ),
        }
    });
});
