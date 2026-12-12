use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const LENGTH: [i8; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
const AREA: [i8; 9] = [2, 0, 0, 0, 0, 0, 0, 0, 0];
const VOLUME: [i8; 9] = [3, 0, 0, 0, 0, 0, 0, 0, 0];
const MASS: [i8; 9] = [0, 1, 0, 0, 0, 0, 0, 0, 0];
const FUEL_ECONOMY: [i8; 9] = [-2, 0, 0, 0, 0, 0, 0, 0, 0];

const IMPERIAL_UNITS: &[UnitDefinition] = &[
    // Fuel economy: US miles per US gallon (length / volume), so `30 mpg in km/L` works.
    UnitDefinition {
        keys: "mpg",
        display: "mpg",
        scalar: 1_609.344 / 0.003_785_411_784,
        dims: FUEL_ECONOMY,
    },
    // International yard and pound definitions used by the British Imperial system.
    UnitDefinition {
        keys: "inch|inches|in",
        display: "in",
        scalar: 0.0254,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "foot|feet|ft",
        display: "ft",
        scalar: 0.3048,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "yard|yards|yd",
        display: "yd",
        scalar: 0.9144,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "chain|chains|ch",
        display: "ch",
        scalar: 20.1168,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "furlong|furlongs|fur",
        display: "fur",
        scalar: 201.168,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "mile|miles|mi",
        display: "mi",
        scalar: 1_609.344,
        dims: LENGTH,
    },
    UnitDefinition {
        keys: "acre|acres|ac",
        display: "ac",
        scalar: 4_046.856_422_4,
        dims: AREA,
    },
    // Mass
    UnitDefinition {
        keys: "grain|grains|gr",
        display: "gr",
        scalar: 0.064_798_91,
        dims: MASS,
    },
    UnitDefinition {
        keys: "dram|drams|dr",
        display: "dr",
        scalar: 1.771_845_195_312_5,
        dims: MASS,
    },
    UnitDefinition {
        keys: "ounce|ounces|oz",
        display: "oz",
        scalar: 28.349_523_125,
        dims: MASS,
    },
    UnitDefinition {
        // `pound`/`pounds` always mean mass; the currency is `GBP` / `£` / `pound sterling`.
        keys: "pound|pounds|lb|lbs",
        display: "lb",
        scalar: 453.592_37,
        dims: MASS,
    },
    UnitDefinition {
        keys: "stone|stones|st",
        display: "st",
        scalar: 6_350.293_18,
        dims: MASS,
    },
    UnitDefinition {
        keys: "hundredweight|hundredweights|cwt",
        display: "cwt",
        scalar: 50_802.345_44,
        dims: MASS,
    },
    // Short (US) ton: 2000 lb. This is what plain `ton` means.
    UnitDefinition {
        keys: "ton|tons|short ton|short tons|short_ton|short_tons",
        display: "ton",
        scalar: 907_184.74,
        dims: MASS,
    },
    // Long (imperial) ton: 2240 lb.
    UnitDefinition {
        keys: "long ton|long tons|long_ton|long_tons|imperial ton|imperial tons",
        display: "long_ton",
        scalar: 1_016_046.908_8,
        dims: MASS,
    },
    // Metric ton (tonne): 1000 kg. Not prefixable, since `kt` is the knot and `ft` the foot.
    UnitDefinition {
        keys: "t|tonne|tonnes|metric ton|metric tons|metric_ton|metric_tons",
        display: "t",
        scalar: 1_000_000.0,
        dims: MASS,
    },
    // British Imperial liquid measures. Plain `gal`, `qt`, `pt`, `gi` and `fl oz` are the
    // US customary measures (see `volume_units.rs`); imperial ones need an `imp_` prefix.
    UnitDefinition {
        keys: "imp_fl_oz|imp_floz|imperial fluid ounce|imperial fluid ounces",
        display: "imp_fl_oz",
        scalar: 0.000_028_413_062_5,
        dims: VOLUME,
    },
    UnitDefinition {
        keys: "imp_gill|imp_gi|imperial gill|imperial gills",
        display: "imp_gi",
        scalar: 0.000_142_065_312_5,
        dims: VOLUME,
    },
    UnitDefinition {
        keys: "imp_pint|imp_pt|imperial pint|imperial pints",
        display: "imp_pt",
        scalar: 0.000_568_261_25,
        dims: VOLUME,
    },
    UnitDefinition {
        keys: "imp_quart|imp_qt|imperial quart|imperial quarts",
        display: "imp_qt",
        scalar: 0.001_136_522_5,
        dims: VOLUME,
    },
    UnitDefinition {
        keys: "imp_gallon|imp_gal|imperial gallon|imperial gallons",
        display: "imp_gal",
        scalar: 0.004_546_09,
        dims: VOLUME,
    },
];

pub(crate) fn register_imperial_units(map: &mut UnitMap) {
    register_unit_definitions(map, IMPERIAL_UNITS);
}
