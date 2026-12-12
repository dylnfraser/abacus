//! Regression tests for the C–F audit fixes (repeated-unit scaling, signed compound breakdowns,
//! bare `to`/`as`, and the public assignment check).

#![allow(dead_code, unused_imports)]

use abacus::Abacus;

#[cfg(feature = "date")]
#[test]
fn bare_to_and_as_are_errors_but_in_is_relative() {
    let calc = Abacus::standard();
    for expr in ["to days", "to h", "as EST", "(to h)", "5 + to h"] {
        assert!(calc.eval(expr).is_err(), "{expr} should be an error");
    }
    assert!(matches!(
        calc.eval("in 3 days"),
        Ok(abacus::EvalResult::Date(_))
    ));
    assert_eq!(calc.eval("90 min to h").unwrap().to_string(), "1.5 h");
    assert_eq!(calc.eval("40 as % of 200").unwrap().to_string(), "20%");
}

#[test]
fn assignment_check_matches_eval_mut() {
    assert!(abacus::is_assignment("x = 5"));
    assert!(abacus::is_assignment("  rate_2 =3%"));
    assert!(!abacus::is_assignment("x == 5"));
    assert!(!abacus::is_assignment("x <= 5"));
    assert!(!abacus::is_assignment("2x = 5"));
    assert!(!abacus::is_assignment("5 + 3"));
    assert_eq!(abacus::split_assignment("x = 5 m"), Some(("x", " 5 m")));

    let mut calc = Abacus::standard();
    for line in ["y = 2", "y == 2", "z_1 = y * 3"] {
        let assigned = abacus::is_assignment(line);
        let before = calc.variables().len();
        let _ = calc.eval_mut(line);
        let stored = calc.variables().len() > before;
        assert_eq!(assigned, stored, "{line}");
    }
}
