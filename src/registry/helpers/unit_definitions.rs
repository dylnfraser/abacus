use std::{borrow::Cow, sync::Arc};

use crate::{
    registry::helpers::fx_hash::FxHashMap,
    units::{
        dimensions::Dimensions,
        unit::{Unit, UnitExpr},
    },
};

/// Internal lookup map for registered units; static built-ins borrow `'static` keys with zero
/// heap allocations while user-inserted custom units own their keys.
pub(crate) type UnitMap = FxHashMap<Cow<'static, str>, Arc<Unit>>;

/// A compact static description of a single non-affine unit with pipe-delimited lookup keys
/// (e.g. `"inch|inches|in"`).
pub struct UnitDefinition {
    pub keys: &'static str,
    pub display: &'static str,
    pub scalar: f64,
    pub dims: [i8; 9],
}

/// Registers a slice of `UnitDefinition`s into `map`, creating one `Arc<Unit>` per
/// definition and inserting it under every pipe-separated key with zero key allocations.
pub(crate) fn register_unit_definitions(map: &mut UnitMap, defs: &[UnitDefinition]) {
    for def in defs {
        let unit = Arc::new(Unit {
            scalar: def.scalar,
            offset: 0.0,
            dimensions: Dimensions::from_i8_9(def.dims),
            display: UnitExpr::single(def.display),
        });
        for key in def.keys.split('|') {
            map.insert(Cow::Borrowed(key), Arc::clone(&unit));
        }
    }
}
