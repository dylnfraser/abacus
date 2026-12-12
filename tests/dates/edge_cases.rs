#![allow(dead_code, unused_imports)]
// Helpers and imports are only used by tests gated on default features.
#![cfg_attr(
    not(all(
        feature = "units",
        feature = "stats",
        feature = "distributions",
        feature = "date",
        feature = "financial",
        feature = "number-scales",
        feature = "currencies"
    )),
    allow(unused)
)]
use abacus::{Abacus, AbacusError, eval};

#[cfg(feature = "units")]
#[test]
fn test_niche_relative_date_and_time_edge_cases() {
    // Anchored on New Year's Eve so the midnight crossings also cross a month and year boundary.
    let anchor = abacus::Date::new_full(2026, 12, 31, 9, 30, 0, 0);
    let abacus = Abacus::standard().with_now(anchor.clone());
    let today = anchor.start_of_day();
    let tomorrow = today.add_days(1);

    // 3 hours before tomorrow at 1am is today at 22:00.
    let d_cross_back = abacus.eval_date("3 hours before tmr at 1am").unwrap();
    assert_eq!(d_cross_back.day, today.day);
    assert_eq!(d_cross_back.time.hour, 22);

    // 25 hours after today at 11pm is midnight the day after tomorrow.
    let d_cross_fw = abacus.eval_date("25 hours after tdy at 11pm").unwrap();
    let day_after_tomorrow = tomorrow.add_days(1);
    assert_eq!(d_cross_fw.day, day_after_tomorrow.day);
    assert_eq!(d_cross_fw.time.hour, 0);

    let diff_hrs = abacus.eval("tdy at 3pm to tmr at 3pm in hours").unwrap();
    assert_eq!(diff_hrs.to_display(), "24 h");

    let diff_days = abacus.eval("tdy to tmr in days").unwrap();
    assert_eq!(diff_days.to_display(), "1 d");

    let interval_diff = abacus
        .eval("((3 hours ago) to (in 3 hours)) in hours")
        .unwrap();
    assert_eq!(interval_diff.to_display(), "6 h");

    // Property access on tdy and tmr
    let dow_tdy = abacus.eval_scalar("tdy.day_of_week").unwrap().canonical;
    assert_eq!(dow_tdy, today.day_of_week() as u32 as f64);

    let dow_tmr = abacus.eval_scalar("tmr.day_of_week").unwrap().canonical;
    assert_eq!(dow_tmr, tomorrow.day_of_week() as u32 as f64);
}
