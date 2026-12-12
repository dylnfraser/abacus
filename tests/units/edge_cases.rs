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
fn test_fractional_exponent_dimensions() {
    // sqrt(m^4/s^2) is m^2/s
    let res = eval("sqrt(9 m^4 / s^2)").unwrap();
    assert_eq!(res.to_display(), "3 m^2/s");

    // Fractional exponents
    let res2 = Abacus::standard().eval_scalar("(16 m^2)^0.5").unwrap();
    assert_eq!(res2.canonical, 4.0);

    // Reciprocal of a fractional power
    let res3 = Abacus::standard().eval_scalar("1 / (4 s^2)^0.5").unwrap();
    assert_eq!(res3.canonical, 0.5);
}

#[cfg(feature = "units")]
#[test]
fn test_mixed_prefix_and_unit_conversion_chains() {
    // Mixed prefixes (km + m + cm) give meters.
    let res = eval("(1 km + 500 m + 2500 cm) as m").unwrap();
    assert_eq!(res.to_display(), "1525 m");

    // Storage unit conversions & binary prefixes
    let res2 = eval("1 TiB to GiB").unwrap();
    assert_eq!(res2.to_display(), "1024 GiB");

    let res3 = eval("(1 MB + 500 kB) as kB").unwrap();
    assert_eq!(res3.to_display(), "1500 kB");

    let res4 = Abacus::standard().eval_scalar("1 GiB / 1 MiB").unwrap();
    assert_eq!(res4.canonical, 1024.0);
}

#[cfg(feature = "units")]
#[test]
fn test_affine_temperature_conversions_and_protections() {
    // Valid conversions
    assert_eq!(eval("0 °C as °F").unwrap().to_display(), "32 °F");
    assert_eq!(eval("100 °C as K").unwrap().to_display(), "373.15 K");
    assert_eq!(eval("98.6 °F as °C").unwrap().to_display(), "37 °C");

    // Two affine temperatures can't be added directly.
    assert!(matches!(
        eval("20 °C + 10 °C"),
        Err(AbacusError::AffineUnitOperation(_))
    ));
    assert!(matches!(
        eval("++ 20 °C"),
        Err(AbacusError::AffineUnitOperation(_))
    ));
}

#[cfg(all(
    feature = "units",
    feature = "humorous-units",
    feature = "scientific-units"
))]
#[test]
fn test_unusual_niche_and_humorous_units() {
    // Smoot
    let smoot = eval("1 smoot to inches").unwrap();
    assert_eq!(smoot.to_display(), "67 in");

    // Fortnight
    let fortnight = eval("1 fortnight to h").unwrap();
    assert_eq!(fortnight.to_display(), "336 h");

    // Typography
    let pica = eval("1 pica to point").unwrap();
    assert_eq!(pica.to_display(), "12 point");
}

#[cfg(feature = "scientific-units")]
#[test]
fn test_cgs_and_astronomical_physics_conversions() {
    // Astronomical: pc to ly
    let pc = Abacus::standard().eval_scalar("1 pc to ly").unwrap();
    let ly_value = pc.canonical / 9_460_730_472_580_800.0;
    assert!((ly_value - 3.2615637).abs() < 1e-4);

    // AU to km
    let au = eval("1 au to km").unwrap();
    assert_eq!(au.to_display(), "149597870.7 km");

    // CGS: bar to Pa
    let bar = eval("1 bar to Pa").unwrap();
    assert_eq!(bar.to_display(), "100000 Pa");
}
