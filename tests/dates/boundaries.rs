//! Precision and robustness edge cases: integer differences, tiny angles, temperature
//! spreads, DST-gap dates and Student's t with very large degrees of freedom.

#![allow(dead_code, unused_imports)]

#[cfg(any(feature = "units", feature = "distributions"))]
use abacus::eval;

#[cfg(feature = "units")]
fn show(expr: &str) -> String {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .to_display()
}

#[cfg(feature = "distributions")]
fn num(expr: &str) -> f64 {
    eval(expr)
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
        .into_scalar()
        .unwrap()
        .canonical
}

#[test]
#[cfg(feature = "date")]
fn distinct_floating_dates_never_compare_equal() {
    use abacus::Date;
    use std::collections::HashSet;
    // 02:30 doesn't exist on 2026-03-08 in US zones (DST gap), but it must still differ from 03:30.
    let gap: Date = "2026-03-08 02:30".parse().unwrap();
    let after: Date = "2026-03-08 03:30".parse().unwrap();
    assert_ne!(gap, after);
    assert!(gap < after);
    let set: HashSet<Date> = [gap.clone(), after.clone()].into_iter().collect();
    assert_eq!(set.len(), 2);

    // Zoned dates compare by instant.
    let est: Date = "2026-08-07 10:00 EST".parse().unwrap();
    let utc: Date = "2026-08-07 15:00 UTC".parse().unwrap();
    assert_eq!(est, utc);
    let nine_est: Date = "2026-08-07 09:00 EST".parse().unwrap();
    let ten_utc: Date = "2026-08-07 10:00 UTC".parse().unwrap();
    assert!(nine_est > ten_utc); // 14:00Z vs 10:00Z
}
