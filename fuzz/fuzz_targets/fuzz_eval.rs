#![no_main]

use std::cell::RefCell;

use abacus::Abacus;
use libfuzzer_sys::fuzz_target;

thread_local! {
    static CALC: RefCell<Abacus> = RefCell::new(Abacus::standard());
}

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else {
        return;
    };
    CALC.with(|cell| {
        let calc = cell.borrow();
        match calc.eval_detailed(s) {
            Ok(res) => {
                let _ = calc.format_result(&res);
            }
            Err(diag) => {
                let _ = diag.to_string();
            }
        }
        if let Ok(compiled) = calc.compile(s) {
            let _ = calc.eval_compiled(&compiled);
        }
    });
});
