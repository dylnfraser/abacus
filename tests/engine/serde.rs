#![cfg(feature = "serde")]

#[test]
fn test_serde_trait_implementations() {
    fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}

    assert_serde::<abacus::Value>();
    #[cfg(feature = "intervals")]
    assert_serde::<abacus::Interval>();
    #[cfg(feature = "hash-results")]
    assert_serde::<abacus::Hash>();
    #[cfg(feature = "date")]
    assert_serde::<abacus::Date>();
    assert_serde::<abacus::EvalResult>();
    assert_serde::<abacus::Dimensions>();
    assert_serde::<abacus::Unit>();
}

#[cfg(feature = "date")]
#[test]
fn deserializing_a_timezone_validates_it() {
    use abacus::TimeZone;
    let ny = TimeZone::parse("New York").unwrap();
    let json = serde_json::to_string(&ny).unwrap();
    assert_eq!(serde_json::from_str::<TimeZone>(&json).unwrap(), ny);
    let ok: TimeZone = serde_json::from_str(r#"{"name":"X","offset_minutes":60}"#).unwrap();
    assert_eq!(ok.offset_minutes(), 60);
    for bad in [
        r#"{"name":"X","offset_minutes":2147483647}"#,
        r#"{"name":"X","offset_minutes":841}"#,
        r#"{"name":"","offset_minutes":0}"#,
        r#"{"name":"X","offset_minutes":840,"dst":"Europe","dst_name":"Y"}"#,
    ] {
        assert!(serde_json::from_str::<TimeZone>(bad).is_err(), "{bad}");
    }
}

#[cfg(all(feature = "intervals", feature = "units"))]
#[test]
fn deserializing_an_interval_validates_it() {
    use abacus::{Abacus, EvalResult, Interval};
    let EvalResult::Interval(i) = Abacus::standard().eval("[1 m, 2 m]").unwrap() else {
        panic!("not an interval");
    };
    let json = serde_json::to_string(&i).unwrap();
    let back: Interval = serde_json::from_str(&json).unwrap();
    assert_eq!(back.lo().canonical, 1.0);
    assert_eq!(back.hi().canonical, 2.0);
    // Swap the endpoints: rejected rather than silently accepted.
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let lo = value["lo"].take();
    value["lo"] = value["hi"].take();
    value["hi"] = lo;
    assert!(serde_json::from_value::<Interval>(value).is_err());
}
