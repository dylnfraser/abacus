#![cfg(all(feature = "units", feature = "date"))]

use abacus::{Abacus, Date, Time, TimeZone};
use std::str::FromStr;

fn show(expr: &str) -> String {
    Abacus::standard().eval_to_string(expr).unwrap()
}

#[test]
fn test_am_pm_time_parsing_and_formatting() {
    let t_am = Time::new_12h(10, 30, 0, false).unwrap();
    assert_eq!(t_am.hour, 10);
    assert_eq!(t_am.format_12h(), "10:30:00 AM");

    let t_pm = Time::new_12h(2, 45, 0, true).unwrap();
    assert_eq!(t_pm.hour, 14);
    assert_eq!(t_pm.format_12h(), "02:45:00 PM");

    let t_midnight = Time::new_12h(12, 0, 0, false).unwrap();
    assert_eq!(t_midnight.hour, 0);

    let t_noon = Time::new_12h(12, 0, 0, true).unwrap();
    assert_eq!(t_noon.hour, 12);
}

#[test]
fn test_date_string_parsing_with_am_pm() {
    let d1 = Date::from_str("07-08-2026 10:00 AM").unwrap();
    assert_eq!(d1, Date::new_with_hms(2026, 8, 7, 10, 0, 0));

    let d2 = Date::from_str("07-08-2026 2:30:00 PM").unwrap();
    assert_eq!(d2, Date::new_with_hms(2026, 8, 7, 14, 30, 0));

    let d3 = Date::from_str("07-08-2026 12:15 AM").unwrap();
    assert_eq!(d3, Date::new_with_hms(2026, 8, 7, 0, 15, 0));

    let d4 = Date::from_str("07-08-2026 12:15 PM").unwrap();
    assert_eq!(d4, Date::new_with_hms(2026, 8, 7, 12, 15, 0));
}

#[test]
fn test_timezone_parsing() {
    assert_eq!(
        TimeZone::parse("EST").unwrap(),
        TimeZone::new("EST", -300).unwrap()
    );
    assert_eq!(
        TimeZone::parse("PST").unwrap(),
        TimeZone::new("PST", -480).unwrap()
    );
    assert_eq!(TimeZone::parse("UTC").unwrap(), TimeZone::utc());
    assert_eq!(
        TimeZone::parse("JST").unwrap(),
        TimeZone::new("JST", 540).unwrap()
    );
    assert_eq!(
        TimeZone::parse("+05:30").unwrap(),
        TimeZone::new("+05:30", 330).unwrap()
    );
    assert_eq!(
        TimeZone::parse("-04:00").unwrap(),
        TimeZone::new("-04:00", -240).unwrap()
    );
}

#[cfg(feature = "units")]
#[test]
fn test_timezone_conversions_expression() {
    let abacus = Abacus::standard();

    let d_pst = abacus.eval_date("07-08-2026 10:00 AM EST to PST").unwrap();
    assert_eq!(d_pst.time.hour, 7);
    assert_eq!(d_pst.timezone.unwrap().name(), "PST");

    let d_jst = abacus.eval_date("07-08-2026 14:00 UTC to JST").unwrap();
    assert_eq!(d_jst.time.hour, 23);
    assert_eq!(d_jst.timezone.unwrap().name(), "JST");

    let d_offset = abacus
        .eval_date("07-08-2026 10:00:00 -04:00 to +02:00")
        .unwrap();
    assert_eq!(d_offset.time.hour, 16);
    assert_eq!(d_offset.timezone.unwrap().name(), "+02:00");
}

#[test]
fn test_date_difference_across_timezones() {
    let abacus = Abacus::standard();

    // 10:00 AM EST and 07:00 AM PST are the same instant.
    let diff = abacus
        .eval_scalar("07-08-2026 10:00 AM EST - 07-08-2026 07:00 AM PST")
        .unwrap();
    assert_eq!(diff.canonical, 0.0);
}

#[test]
fn city_zones_follow_daylight_saving() {
    assert_eq!(
        show("2026-07-01 12:00 UTC in New York"),
        "July 1, 2026 08:00:00 EDT"
    );
    assert_eq!(
        show("2026-01-01 12:00 UTC in New York"),
        "January 1, 2026 07:00:00 EST"
    );
    assert_eq!(
        show("2026-07-01 12:00 UTC in Europe/London"),
        "July 1, 2026 13:00:00 BST"
    );
    assert_eq!(
        show("2026-07-01 12:00 UTC in Paris"),
        "July 1, 2026 14:00:00 CEST"
    );
    // Southern hemisphere: daylight saving in January, standard time in July.
    assert_eq!(
        show("2026-01-15 12:00 UTC in Sydney"),
        "January 15, 2026 23:00:00 AEDT"
    );
    assert_eq!(
        show("2026-07-15 12:00 UTC in Sydney"),
        "July 15, 2026 22:00:00 AEST"
    );
    assert_eq!(
        show("2026-01-15 12:00 UTC in Auckland"),
        "January 16, 2026 01:00:00 NZDT"
    );
    // Zones without daylight saving are unchanged.
    assert_eq!(
        show("2026-07-01 12:00 UTC in Tokyo"),
        "July 1, 2026 21:00:00 JST"
    );
    // Abbreviations stay fixed offsets.
    assert_eq!(
        show("2026-07-01 12:00 UTC in EST"),
        "July 1, 2026 07:00:00 EST"
    );
}

#[test]
fn daylight_saving_transitions() {
    // US clocks go forward at 02:00 on 2026-03-08: one elapsed hour skips to 03:30.
    assert_eq!(
        show("2026-03-08 01:30 New York + 1 hour"),
        "March 8, 2026 03:30:00 EDT"
    );
    // The repeated 01:30 on 2026-11-01 resolves to the first (daylight) occurrence.
    assert_eq!(
        show("2026-11-01 01:30 New York in UTC"),
        "November 1, 2026 05:30:00 UTC"
    );
    // EU transitions happen at 01:00 UTC on the last Sundays of March and October.
    assert_eq!(
        show("2026-03-29 00:59 UTC in Berlin"),
        "March 29, 2026 01:59:00 CET"
    );
    assert_eq!(
        show("2026-03-29 01:00 UTC in Berlin"),
        "March 29, 2026 03:00:00 CEST"
    );
    assert_eq!(show("(2026-07-01 12:00 New York).offset"), "-240");
}

#[test]
fn timezone_constructors_validate() {
    assert!(TimeZone::new("X", i32::MAX).is_err());
    assert!(TimeZone::new("X", i32::MIN).is_err());
    assert!(TimeZone::new("X", 14 * 60 + 1).is_err());
    assert!(TimeZone::new("", 0).is_err());
    assert!(TimeZone::new("X", -14 * 60).is_ok());
    assert!(TimeZone::with_dst("X", 14 * 60, abacus::DstRule::Europe, "Y").is_err());
    assert!(TimeZone::with_dst("X", 0, abacus::DstRule::Europe, "").is_err());
    let ny = TimeZone::parse("New York").unwrap();
    assert_eq!(ny.dst_rule(), abacus::DstRule::UnitedStates);
    assert_eq!(ny.offset_minutes(), -300);
}

#[test]
fn dst_rule_matching_recovers_rules_from_transitions() {
    use abacus::DstRule;
    // 2026: US DST 2026-03-08 07:00Z .. 2026-11-01 06:00Z for New York (UTC-5).
    let us_start = 1_772_953_200_000;
    let us_end = 1_793_512_800_000;
    assert_eq!(
        DstRule::matching(2026, -300, us_start, us_end),
        Some(DstRule::UnitedStates)
    );
    // Europe: 2026-03-29 01:00Z .. 2026-10-25 01:00Z, for any standard offset.
    let eu_start = 1_774_746_000_000;
    let eu_end = 1_792_890_000_000;
    assert_eq!(
        DstRule::matching(2026, 60, eu_start, eu_end),
        Some(DstRule::Europe)
    );
    assert_eq!(
        DstRule::matching(2026, 0, eu_start, eu_end),
        Some(DstRule::Europe)
    );
    // Off by an hour: no rule.
    assert_eq!(
        DstRule::matching(2026, -300, us_start + 3_600_000, us_end),
        None
    );
    for rule in DstRule::OBSERVING {
        let (start, end) = rule.transitions_utc(2027, 600).unwrap();
        assert_eq!(DstRule::matching(2027, 600, start, end), Some(rule));
    }
}
