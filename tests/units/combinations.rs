#![allow(dead_code, unused_imports)]
#![cfg(all(
    feature = "date",
    feature = "events",
    feature = "units",
    feature = "currencies",
    feature = "number-scales",
    feature = "intervals",
    feature = "scientific-units"
))]

use abacus::{Abacus, Date};

#[cfg(all(feature = "units", feature = "currencies"))]
#[test]
fn test_speed_overrides_and_rate_chains() {
    let calc = Abacus::standard();

    let res1 = calc.eval("(60 mph * 2 hours) in km").unwrap();
    assert_eq!(res1.to_display(), "193.12128 km");

    let res2 = calc.eval("(100 kmph * 1.5 hours) in miles").unwrap();
    assert_eq!(res2.to_display(), "93.2056788356001 mi");

    let res3 = calc.eval("100 kmph to mph").unwrap();
    assert_eq!(res3.to_display(), "62.1371192237334 mph");

    // A rate `in` a duration multiplies by that duration.
    let res4 = calc.eval("50 usd per second in 1 hour").unwrap();
    assert_eq!(res4.to_display(), "$180000");

    let res5 = calc.eval("10 usd a second in 2 minutes").unwrap();
    assert_eq!(res5.to_display(), "$1200");

    let res6 = calc.eval("50 usd an hour in 1 day").unwrap();
    assert_eq!(res6.to_display(), "$1200");
}
