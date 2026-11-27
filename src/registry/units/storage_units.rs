use crate::registry::helpers::{UnitDefinition, UnitMap, register_unit_definitions};

const INFO: [i8; 9] = [0, 0, 0, 0, 0, 0, 0, 1, 0];

/// Base storage units plus hot decimal & IEC binary prefixes (all remaining decimal `E..Q` and
/// binary `Pi..Yi` storage prefixes resolve lazily in `UnitRegistry`).
const STORAGE_UNITS: &[UnitDefinition] = &[
    UnitDefinition {
        keys: "bit|bits|b",
        display: "b",
        scalar: 1.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "byte|bytes|B",
        display: "B",
        scalar: 8.0,
        dims: INFO,
    },
    // Decimal bits
    UnitDefinition {
        keys: "kilobit|kilobits|kb",
        display: "kb",
        scalar: 1e3,
        dims: INFO,
    },
    UnitDefinition {
        keys: "megabit|megabits|Mb",
        display: "Mb",
        scalar: 1e6,
        dims: INFO,
    },
    UnitDefinition {
        keys: "gigabit|gigabits|Gb",
        display: "Gb",
        scalar: 1e9,
        dims: INFO,
    },
    UnitDefinition {
        keys: "terabit|terabits|Tb",
        display: "Tb",
        scalar: 1e12,
        dims: INFO,
    },
    // Decimal bytes (`KB` is the common non-SI uppercase spelling of the decimal kilobyte)
    UnitDefinition {
        keys: "kilobyte|kilobytes|kB|KB",
        display: "kB",
        scalar: 8e3,
        dims: INFO,
    },
    UnitDefinition {
        keys: "megabyte|megabytes|MB",
        display: "MB",
        scalar: 8e6,
        dims: INFO,
    },
    UnitDefinition {
        keys: "gigabyte|gigabytes|GB",
        display: "GB",
        scalar: 8e9,
        dims: INFO,
    },
    UnitDefinition {
        keys: "terabyte|terabytes|TB",
        display: "TB",
        scalar: 8e12,
        dims: INFO,
    },
    UnitDefinition {
        keys: "petabyte|petabytes|PB",
        display: "PB",
        scalar: 8e15,
        dims: INFO,
    },
    // Binary bits
    UnitDefinition {
        keys: "kibibit|kibibits|Kib",
        display: "Kib",
        scalar: 1_024.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "mebibit|mebibits|Mib",
        display: "Mib",
        scalar: 1_048_576.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "gibibit|gibibits|Gib",
        display: "Gib",
        scalar: 1_073_741_824.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "tebibit|tebibits|Tib",
        display: "Tib",
        scalar: 1_099_511_627_776.0,
        dims: INFO,
    },
    // Binary bytes
    UnitDefinition {
        keys: "kibibyte|kibibytes|KiB",
        display: "KiB",
        scalar: 8_192.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "mebibyte|mebibytes|MiB",
        display: "MiB",
        scalar: 8_388_608.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "gibibyte|gibibytes|GiB",
        display: "GiB",
        scalar: 8_589_934_592.0,
        dims: INFO,
    },
    UnitDefinition {
        keys: "tebibyte|tebibytes|TiB",
        display: "TiB",
        scalar: 8_796_093_022_208.0,
        dims: INFO,
    },
];

pub(crate) fn register_storage_units(map: &mut UnitMap) {
    register_unit_definitions(map, STORAGE_UNITS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::dimensions::Dimensions;
    use std::sync::Arc;

    #[test]
    fn registers_bits_and_bytes() {
        let mut units = UnitMap::default();
        register_storage_units(&mut units);

        assert_eq!(units.get("b").unwrap().scalar, 1.0);
        assert_eq!(units.get("B").unwrap().scalar, 8.0);
        assert_eq!(units.get("B").unwrap().dimensions, Dimensions::INFORMATION);
        assert!(Arc::ptr_eq(
            units.get("byte").unwrap(),
            units.get("B").unwrap()
        ));
    }

    #[test]
    fn registers_decimal_storage_units() {
        let mut units = UnitMap::default();
        register_storage_units(&mut units);

        assert_eq!(units.get("Mb").unwrap().scalar, 1_000_000.0);
        assert_eq!(units.get("MB").unwrap().scalar, 8_000_000.0);
        assert!(Arc::ptr_eq(
            units.get("megabyte").unwrap(),
            units.get("MB").unwrap()
        ));
    }

    #[test]
    fn registers_binary_storage_units() {
        let mut units = UnitMap::default();
        register_storage_units(&mut units);

        assert_eq!(units.get("Mib").unwrap().scalar, 1_048_576.0);
        assert_eq!(units.get("MiB").unwrap().scalar, 8_388_608.0);
        assert!(Arc::ptr_eq(
            units.get("mebibyte").unwrap(),
            units.get("MiB").unwrap()
        ));
    }
}
