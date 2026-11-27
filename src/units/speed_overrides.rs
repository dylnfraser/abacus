use std::collections::HashMap;

/// Display overrides for speed units (`"mi/h"` -> `"mph"`). Keys match the rendered unit,
/// which never contains spaces.
#[must_use]
pub fn standard_speed_overrides() -> HashMap<String, String> {
    let mut m = HashMap::with_capacity(2);
    insert_standard_speed_overrides(&mut m);
    m
}

pub(crate) fn insert_standard_speed_overrides(map: &mut HashMap<String, String>) {
    map.insert("mi/h".to_string(), "mph".to_string());
    map.insert("km/h".to_string(), "kmph".to_string());
}
