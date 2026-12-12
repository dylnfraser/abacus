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

#[cfg(all(feature = "units", feature = "number-scales", feature = "currencies"))]
#[test]
fn test_conversational_percentages_with_number_scales() {
    let calc = Abacus::standard();

    let res1 = calc.eval("15% off $1.2 million").unwrap();
    assert_eq!(res1.to_display(), "$1020000");

    let res2 = calc.eval("$2.5 million after 10% tax").unwrap();
    assert_eq!(res2.to_display(), "$2750000");

    let res3 = calc.eval("500 thousand out of 2 million as %").unwrap();
    assert_eq!(res3.to_display(), "25%");

    let res4 = calc
        .eval("% change from $2 million to $2.5 million")
        .unwrap();
    assert_eq!(res4.to_display(), "+25%");

    let res5 = calc.eval("10% more than $5 million").unwrap();
    assert_eq!(res5.to_display(), "$5500000");

    let res6 = calc.eval("25% less than a billion dollars").unwrap();
    assert_eq!(res6.to_display(), "$750000000");

    // 50% + 50%
    let res7 = calc
        .eval("(% change from 100 to 150) + (% change from 50 to 75)")
        .unwrap();
    assert_eq!(res7.to_display(), "+100%");
}
