use std::fmt;
use std::ops::{Add, Sub};
use std::str::FromStr;
use std::sync::{Arc, OnceLock};

use crate::error::AbacusError;
use crate::units::dimensions::Dimensions;
use crate::units::unit::Unit;
use crate::units::value::Value;

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DayOfWeek {
    Monday = 1,
    Tuesday = 2,
    Wednesday = 3,
    Thursday = 4,
    Friday = 5,
    Saturday = 6,
    Sunday = 7,
}

impl DayOfWeek {
    #[must_use]
    pub fn from_iso_number(n: u32) -> Option<Self> {
        match n {
            1 => Some(Self::Monday),
            2 => Some(Self::Tuesday),
            3 => Some(Self::Wednesday),
            4 => Some(Self::Thursday),
            5 => Some(Self::Friday),
            6 => Some(Self::Saturday),
            7 => Some(Self::Sunday),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
            Self::Sunday => "Sunday",
        }
    }
}

impl fmt::Display for DayOfWeek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// Which days count as the weekend in business-day calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum WeekendDays {
    #[default]
    SaturdaySunday,
    FridaySaturday,
    ThursdayFriday,
    SundayOnly,
}

impl WeekendDays {
    #[must_use]
    pub fn is_weekend(&self, dow: DayOfWeek) -> bool {
        match self {
            Self::SaturdaySunday => matches!(dow, DayOfWeek::Saturday | DayOfWeek::Sunday),
            Self::FridaySaturday => matches!(dow, DayOfWeek::Friday | DayOfWeek::Saturday),
            Self::ThursdayFriday => matches!(dow, DayOfWeek::Thursday | DayOfWeek::Friday),
            Self::SundayOnly => matches!(dow, DayOfWeek::Sunday),
        }
    }

    #[must_use]
    pub fn is_business_day(&self, dow: DayOfWeek) -> bool {
        !self.is_weekend(dow)
    }

    #[must_use]
    pub fn business_days_per_week(&self) -> i64 {
        match self {
            Self::SaturdaySunday | Self::FridaySaturday | Self::ThursdayFriday => 5,
            Self::SundayOnly => 6,
        }
    }

    /// 7-bit mask of weekend days where bit 0 = Monday .. bit 6 = Sunday.
    #[inline]
    const fn weekend_mask(self) -> u8 {
        match self {
            Self::SaturdaySunday => (1 << 5) | (1 << 6),
            Self::FridaySaturday => (1 << 4) | (1 << 5),
            Self::ThursdayFriday => (1 << 3) | (1 << 4),
            Self::SundayOnly => 1 << 6,
        }
    }

    /// 7-bit mask of business days where bit 0 = Monday .. bit 6 = Sunday.
    #[inline]
    const fn business_mask(self) -> u8 {
        (!self.weekend_mask()) & 0x7F
    }
}

/// A daylight-saving rule attached to a [`TimeZone`].
///
/// The current rule of each region is applied to every year (except [`DstRule::Egypt`], which
/// only applies from 2023, when Egypt reinstated daylight saving), so instants before the rule was
/// adopted may be off by an hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum DstRule {
    /// No daylight saving: the standard offset applies all year.
    #[default]
    None,
    /// United States and Canada: from 02:00 local time on the second Sunday in March to 02:00
    /// local time on the first Sunday in November.
    UnitedStates,
    /// European Union, United Kingdom, Ireland and Portugal: from 01:00 UTC on the last Sunday in
    /// March to 01:00 UTC on the last Sunday in October.
    Europe,
    /// South-eastern Australia (southern hemisphere): from 02:00 standard time on the first Sunday
    /// in October to 03:00 daylight time on the first Sunday in April.
    Australia,
    /// New Zealand (southern hemisphere): from 02:00 standard time on the last Sunday in September
    /// to 03:00 daylight time on the first Sunday in April.
    NewZealand,
    /// Egypt (2023 onward): from 00:00 on the last Friday in April to 24:00 on the last Thursday
    /// in October.
    Egypt,
}

/// The epoch day of the `n`th (1-based, or -1 for the last) ISO weekday `dow` of a month.
fn nth_weekday_epoch_day(year: i32, month: u32, dow: u32, n: i8) -> i64 {
    // 1970-01-01 (epoch day 0) was a Thursday (ISO 4).
    let iso_dow = |day: i64| (day + 3).rem_euclid(7) + 1;
    if n > 0 {
        let first = date_to_epoch_days(year, month, 1);
        let delta = (i64::from(dow) - iso_dow(first)).rem_euclid(7);
        first + delta + 7 * i64::from(n - 1)
    } else {
        let last = date_to_epoch_days(year, month, days_in_month(year, month));
        last - (iso_dow(last) - i64::from(dow)).rem_euclid(7)
    }
}

impl DstRule {
    /// Every rule that observes daylight saving.
    pub const OBSERVING: [Self; 5] = [
        Self::UnitedStates,
        Self::Europe,
        Self::Australia,
        Self::NewZealand,
        Self::Egypt,
    ];

    /// The rule whose daylight-saving period in `year`, for a zone with standard offset
    /// `std_minutes`, starts at `start_utc_ms` and ends at `end_utc_ms` (for southern-hemisphere
    /// zones the start falls after the end), if any.
    ///
    /// Lets callers that have a full tz database (such as Foundation on Apple platforms) map an
    /// IANA zone the engine doesn't list by name onto one of its rules.
    #[must_use]
    pub fn matching(
        year: i32,
        std_minutes: i32,
        start_utc_ms: i64,
        end_utc_ms: i64,
    ) -> Option<Self> {
        Self::OBSERVING.into_iter().find(|rule| {
            rule.transitions_utc(year, std_minutes) == Some((start_utc_ms, end_utc_ms))
        })
    }

    /// The `[start, end)` UTC instants (ms) of daylight saving in `year` for a zone whose standard
    /// offset is `std_minutes`. For southern-hemisphere rules `start` falls after `end`.
    #[must_use]
    pub fn transitions_utc(self, year: i32, std_minutes: i32) -> Option<(i64, i64)> {
        const HOUR: i64 = 3_600_000;
        const SUN: u32 = 7;
        let std = i64::from(std_minutes) * 60_000;
        let at = |day: i64, local_ms: i64| {
            day.saturating_mul(86_400_000)
                .saturating_add(local_ms)
                .saturating_sub(std)
        };
        match self {
            Self::None => None,
            Self::UnitedStates => Some((
                at(nth_weekday_epoch_day(year, 3, SUN, 2), 2 * HOUR),
                at(nth_weekday_epoch_day(year, 11, SUN, 1), HOUR),
            )),
            Self::Europe => Some((
                at(nth_weekday_epoch_day(year, 3, SUN, -1), HOUR + std),
                at(nth_weekday_epoch_day(year, 10, SUN, -1), HOUR + std),
            )),
            Self::Australia => Some((
                at(nth_weekday_epoch_day(year, 10, SUN, 1), 2 * HOUR),
                at(nth_weekday_epoch_day(year, 4, SUN, 1), 2 * HOUR),
            )),
            Self::NewZealand => Some((
                at(nth_weekday_epoch_day(year, 9, SUN, -1), 2 * HOUR),
                at(nth_weekday_epoch_day(year, 4, SUN, 1), 2 * HOUR),
            )),
            Self::Egypt if year >= 2023 => Some((
                at(nth_weekday_epoch_day(year, 4, 5, -1), 0),
                at(nth_weekday_epoch_day(year, 10, 4, -1), 23 * HOUR),
            )),
            Self::Egypt => None,
        }
    }

    /// Whether daylight saving is in effect at the UTC instant `utc_ms`.
    fn in_effect(self, std_minutes: i32, utc_ms: i64) -> bool {
        if self == Self::None {
            return false;
        }
        let local_std = utc_ms.saturating_add(i64::from(std_minutes) * 60_000);
        let (year, _, _) = epoch_days_to_date(local_std.div_euclid(86_400_000));
        match self.transitions_utc(year, std_minutes) {
            None => false,
            Some((start, end)) if start < end => (start..end).contains(&utc_ms),
            Some((start, end)) => utc_ms < end || utc_ms >= start,
        }
    }
}

/// A named timezone: a standard offset from UTC in minutes, plus an optional daylight-saving rule.
///
/// Abbreviations (`EST`, `CEST`) and numeric offsets are fixed; city and IANA aliases
/// (`New York`, `Europe/Paris`) follow their region's [`DstRule`], so the offset and label depend
/// on the instant (see [`TimeZone::offset_at_utc`] and [`TimeZone::name_at_utc`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "TimeZoneRepr", into = "TimeZoneRepr")
)]
pub struct TimeZone {
    name: String,
    offset_minutes: i32,
    dst: DstRule,
    dst_name: String,
}

/// Unvalidated serde form of [`TimeZone`].
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct TimeZoneRepr {
    name: String,
    offset_minutes: i32,
    #[serde(default)]
    dst: DstRule,
    #[serde(default)]
    dst_name: String,
}

#[cfg(feature = "serde")]
impl TryFrom<TimeZoneRepr> for TimeZone {
    type Error = AbacusError;
    fn try_from(r: TimeZoneRepr) -> Result<Self, Self::Error> {
        Self::with_dst(r.name, r.offset_minutes, r.dst, r.dst_name)
    }
}

#[cfg(feature = "serde")]
impl From<TimeZone> for TimeZoneRepr {
    fn from(tz: TimeZone) -> Self {
        Self {
            name: tz.name,
            offset_minutes: tz.offset_minutes,
            dst: tz.dst,
            dst_name: tz.dst_name,
        }
    }
}

impl TimeZone {
    /// Longest accepted timezone name, in bytes.
    pub const MAX_NAME_LEN: usize = 64;

    /// A fixed-offset timezone. Fails unless `offset_minutes` is within
    /// ±[`Self::MAX_OFFSET_MINUTES`] and `name` is non-empty and at most
    /// [`Self::MAX_NAME_LEN`] bytes.
    pub fn new(name: impl Into<String>, offset_minutes: i32) -> Result<Self, AbacusError> {
        Self::with_dst(name, offset_minutes, DstRule::None, String::new())
    }

    /// A timezone with standard offset `offset_minutes` labelled `name`, observing `dst` (one hour
    /// ahead, labelled `dst_name`). Validated as in [`Self::new`]; the daylight offset must also be
    /// in range, and `dst_name` must be non-empty when `dst` is not [`DstRule::None`].
    pub fn with_dst(
        name: impl Into<String>,
        offset_minutes: i32,
        dst: DstRule,
        dst_name: impl Into<String>,
    ) -> Result<Self, AbacusError> {
        let name = name.into();
        let dst_name = if dst == DstRule::None {
            String::new()
        } else {
            dst_name.into()
        };
        let bad_name = |n: &str| n.is_empty() || n.len() > Self::MAX_NAME_LEN;
        if bad_name(&name) || (dst != DstRule::None && bad_name(&dst_name)) {
            return Err(AbacusError::InvalidDate(format!(
                "invalid timezone name: '{name}'"
            )));
        }
        let max_offset = offset_minutes.saturating_add(if dst == DstRule::None { 0 } else { 60 });
        // `unsigned_abs`, not `abs`: `i32::MIN.abs()` overflows (and wraps to a negative number
        // when overflow checks are off, which would pass this check).
        let max = Self::MAX_OFFSET_MINUTES.unsigned_abs();
        if offset_minutes.unsigned_abs() > max || max_offset.unsigned_abs() > max {
            return Err(AbacusError::InvalidDate(format!(
                "timezone offset out of range: {offset_minutes} minutes"
            )));
        }
        Ok(Self {
            name,
            offset_minutes,
            dst,
            dst_name,
        })
    }

    /// Builds a zone from trusted, in-range table data.
    fn known(name: &str, offset_minutes: i16, dst: DstRule, dst_name: &str) -> Self {
        Self {
            name: name.to_owned(),
            offset_minutes: i32::from(offset_minutes),
            dst,
            dst_name: if dst == DstRule::None {
                String::new()
            } else {
                dst_name.to_owned()
            },
        }
    }

    #[must_use]
    pub fn utc() -> Self {
        Self::known("UTC", 0, DstRule::None, "")
    }

    /// The standard-time label (`EST`, `CET`, `+05:30`).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The standard offset from UTC, in minutes (ignoring daylight saving).
    #[must_use]
    pub fn offset_minutes(&self) -> i32 {
        self.offset_minutes
    }

    /// The daylight-saving rule this zone follows.
    #[must_use]
    pub fn dst_rule(&self) -> DstRule {
        self.dst
    }

    /// Whether daylight saving is in effect at the UTC instant `utc_ms`.
    #[must_use]
    pub fn is_dst_at_utc(&self, utc_ms: i64) -> bool {
        self.dst.in_effect(self.offset_minutes, utc_ms)
    }

    /// The offset from UTC in minutes at the UTC instant `utc_ms`.
    #[must_use]
    pub fn offset_at_utc(&self, utc_ms: i64) -> i32 {
        if self.is_dst_at_utc(utc_ms) {
            self.offset_minutes + 60
        } else {
            self.offset_minutes
        }
    }

    /// The label in effect at the UTC instant `utc_ms` (`EDT` in summer, `EST` in winter).
    #[must_use]
    pub fn name_at_utc(&self, utc_ms: i64) -> &str {
        if self.is_dst_at_utc(utc_ms) {
            &self.dst_name
        } else {
            &self.name
        }
    }

    /// The UTC instant (ms) of the wall-clock time `local_ms` (ms since the epoch, read as if
    /// it were UTC) in this zone. A time repeated when clocks go back resolves to the earlier
    /// (daylight) instant; a time skipped when clocks go forward is read with the standard offset.
    #[must_use]
    pub fn local_to_utc(&self, local_ms: i64) -> i64 {
        let std = i64::from(self.offset_minutes) * 60_000;
        if self.dst != DstRule::None {
            let as_daylight = local_ms.saturating_sub(std + 3_600_000);
            if self.is_dst_at_utc(as_daylight) {
                return as_daylight;
            }
        }
        local_ms.saturating_sub(std)
    }

    /// Supported fixed-offset timezone abbreviations (sorted alphabetically for binary search).
    ///
    /// Abbreviations are fixed offsets: `EST` is always UTC-05:00 regardless of the time of year, so
    /// use the daylight variant (`EDT`, `CEST`, …) explicitly when needed. Ambiguous abbreviations
    /// resolve as follows: `IST` = India (+05:30), `CST` = US Central (-06:00), `BST` = British
    /// Summer Time (+01:00), `AST` = Atlantic (-04:00).
    pub const SUPPORTED_TIMEZONES: &'static [(&'static str, i16)] = &[
        ("ACDT", 630),
        ("ACST", 570),
        ("ADT", -180),
        ("AEDT", 660),
        ("AEST", 600), // +10:00
        ("AKDT", -480),
        ("AKST", -540),
        ("ART", -180),
        ("AST", -240),
        ("AWST", 480),
        ("BRT", -180),
        ("BST", 60),
        ("CAT", 120),
        ("CDT", -300),
        ("CEST", 120),
        ("CET", 60),
        ("CST", -360),
        ("EAT", 180),
        ("EDT", -240),
        ("EEST", 180),
        ("EET", 120),
        ("EST", -300),
        ("GMT", 0),
        ("GST", 240),
        ("HKT", 480),
        ("HST", -600),
        ("ICT", 420),
        ("IST", 330), // +05:30 (India)
        ("JST", 540), // +09:00
        ("KST", 540),
        ("MDT", -360),
        ("MSK", 180),
        ("MST", -420),
        ("NDT", -150),
        ("NPT", 345),
        ("NST", -210),
        ("NZDT", 780),
        ("NZST", 720), // +12:00
        ("PDT", -420),
        ("PHT", 480),
        ("PKT", 300),
        ("PST", -480),
        ("SAST", 120),
        ("SGT", 480),
        ("TRT", 180),
        ("UTC", 0),
        ("WAT", 60),
        ("WEST", 60),
        ("WET", 0),
        ("WIB", 420),
        ("Z", 0),
    ];

    /// Major world city and IANA timezone aliases (sorted alphabetically by lowercase key for
    /// binary search), mapping `alias -> (standard_label, standard_offset_minutes, dst_rule,
    /// daylight_label)`.
    ///
    /// Unlike [`Self::SUPPORTED_TIMEZONES`], aliases follow their region's daylight-saving rule.
    #[allow(clippy::type_complexity)]
    pub const CITY_AND_IANA_TIMEZONES: &'static [(
        &'static str,
        &'static str,
        i16,
        DstRule,
        &'static str,
    )] = &[
        ("africa/cairo", "EET", 120, DstRule::Egypt, "EEST"),
        ("africa/johannesburg", "SAST", 120, DstRule::None, ""),
        (
            "america/anchorage",
            "AKST",
            -540,
            DstRule::UnitedStates,
            "AKDT",
        ),
        (
            "america/argentina/buenos_aires",
            "ART",
            -180,
            DstRule::None,
            "",
        ),
        ("america/chicago", "CST", -360, DstRule::UnitedStates, "CDT"),
        ("america/denver", "MST", -420, DstRule::UnitedStates, "MDT"),
        (
            "america/los_angeles",
            "PST",
            -480,
            DstRule::UnitedStates,
            "PDT",
        ),
        ("america/mexico_city", "CST", -360, DstRule::None, ""),
        (
            "america/new_york",
            "EST",
            -300,
            DstRule::UnitedStates,
            "EDT",
        ),
        ("america/sao_paulo", "BRT", -180, DstRule::None, ""),
        ("america/toronto", "EST", -300, DstRule::UnitedStates, "EDT"),
        (
            "america/vancouver",
            "PST",
            -480,
            DstRule::UnitedStates,
            "PDT",
        ),
        ("amsterdam", "CET", 60, DstRule::Europe, "CEST"),
        ("anchorage", "AKST", -540, DstRule::UnitedStates, "AKDT"),
        ("asia/bangkok", "ICT", 420, DstRule::None, ""),
        ("asia/dubai", "GST", 240, DstRule::None, ""),
        ("asia/hong_kong", "HKT", 480, DstRule::None, ""),
        ("asia/kolkata", "IST", 330, DstRule::None, ""),
        ("asia/seoul", "KST", 540, DstRule::None, ""),
        ("asia/shanghai", "CST", 480, DstRule::None, ""),
        ("asia/singapore", "SGT", 480, DstRule::None, ""),
        ("asia/taipei", "CST", 480, DstRule::None, ""),
        ("asia/tokyo", "JST", 540, DstRule::None, ""),
        ("athens", "EET", 120, DstRule::Europe, "EEST"),
        ("auckland", "NZST", 720, DstRule::NewZealand, "NZDT"),
        (
            "australia/melbourne",
            "AEST",
            600,
            DstRule::Australia,
            "AEDT",
        ),
        ("australia/sydney", "AEST", 600, DstRule::Australia, "AEDT"),
        ("bangalore", "IST", 330, DstRule::None, ""),
        ("bangkok", "ICT", 420, DstRule::None, ""),
        ("beijing", "CST", 480, DstRule::None, ""),
        ("berlin", "CET", 60, DstRule::Europe, "CEST"),
        ("buenos aires", "ART", -180, DstRule::None, ""),
        ("cairo", "EET", 120, DstRule::Egypt, "EEST"),
        ("chicago", "CST", -360, DstRule::UnitedStates, "CDT"),
        ("delhi", "IST", 330, DstRule::None, ""),
        ("denver", "MST", -420, DstRule::UnitedStates, "MDT"),
        ("dubai", "GST", 240, DstRule::None, ""),
        ("dublin", "GMT", 0, DstRule::Europe, "+01:00"),
        ("europe/amsterdam", "CET", 60, DstRule::Europe, "CEST"),
        ("europe/athens", "EET", 120, DstRule::Europe, "EEST"),
        ("europe/berlin", "CET", 60, DstRule::Europe, "CEST"),
        ("europe/dublin", "GMT", 0, DstRule::Europe, "+01:00"),
        ("europe/istanbul", "TRT", 180, DstRule::None, ""),
        ("europe/lisbon", "WET", 0, DstRule::Europe, "WEST"),
        ("europe/london", "GMT", 0, DstRule::Europe, "BST"),
        ("europe/madrid", "CET", 60, DstRule::Europe, "CEST"),
        ("europe/moscow", "MSK", 180, DstRule::None, ""),
        ("europe/paris", "CET", 60, DstRule::Europe, "CEST"),
        ("europe/rome", "CET", 60, DstRule::Europe, "CEST"),
        ("europe/zurich", "CET", 60, DstRule::Europe, "CEST"),
        ("hong kong", "HKT", 480, DstRule::None, ""),
        ("honolulu", "HST", -600, DstRule::None, ""),
        ("istanbul", "TRT", 180, DstRule::None, ""),
        ("johannesburg", "SAST", 120, DstRule::None, ""),
        ("kolkata", "IST", 330, DstRule::None, ""),
        ("lisbon", "WET", 0, DstRule::Europe, "WEST"),
        ("london", "GMT", 0, DstRule::Europe, "BST"),
        ("los angeles", "PST", -480, DstRule::UnitedStates, "PDT"),
        ("madrid", "CET", 60, DstRule::Europe, "CEST"),
        ("melbourne", "AEST", 600, DstRule::Australia, "AEDT"),
        ("mexico city", "CST", -360, DstRule::None, ""),
        ("moscow", "MSK", 180, DstRule::None, ""),
        ("mumbai", "IST", 330, DstRule::None, ""),
        ("new york", "EST", -300, DstRule::UnitedStates, "EDT"),
        ("nyc", "EST", -300, DstRule::UnitedStates, "EDT"),
        ("pacific/auckland", "NZST", 720, DstRule::NewZealand, "NZDT"),
        ("pacific/honolulu", "HST", -600, DstRule::None, ""),
        ("paris", "CET", 60, DstRule::Europe, "CEST"),
        ("rome", "CET", 60, DstRule::Europe, "CEST"),
        ("san francisco", "PST", -480, DstRule::UnitedStates, "PDT"),
        ("sao paulo", "BRT", -180, DstRule::None, ""),
        ("seoul", "KST", 540, DstRule::None, ""),
        ("shanghai", "CST", 480, DstRule::None, ""),
        ("singapore", "SGT", 480, DstRule::None, ""),
        ("sydney", "AEST", 600, DstRule::Australia, "AEDT"),
        ("taipei", "CST", 480, DstRule::None, ""),
        ("tokyo", "JST", 540, DstRule::None, ""),
        ("toronto", "EST", -300, DstRule::UnitedStates, "EDT"),
        ("vancouver", "PST", -480, DstRule::UnitedStates, "PDT"),
        ("zurich", "CET", 60, DstRule::Europe, "CEST"),
    ];

    /// Largest accepted absolute UTC offset in minutes (UTC-14:00 ..= UTC+14:00).
    pub const MAX_OFFSET_MINUTES: i32 = 14 * 60;

    /// Looks up a fixed-offset timezone abbreviation (`EST`, `utc`, `Z`) in
    /// [`Self::SUPPORTED_TIMEZONES`].
    #[must_use]
    pub(crate) fn lookup_abbreviation(s: &str) -> Option<Self> {
        if s.is_empty() || s.len() > 8 || !s.is_ascii() {
            return None;
        }
        let mut buf = [0u8; 8];
        for (dst, &src) in buf.iter_mut().zip(s.as_bytes()) {
            *dst = src.to_ascii_uppercase();
        }
        let upper = std::str::from_utf8(&buf[..s.len()]).ok()?;
        let table: &[(&str, i16)] = Self::SUPPORTED_TIMEZONES;
        let idx = table.binary_search_by_key(&upper, |&(name, _)| name).ok()?;
        let (name, off) = Self::SUPPORTED_TIMEZONES[idx];
        Some(Self::known(name, off, DstRule::None, ""))
    }

    /// Looks up a city or IANA timezone alias in [`Self::CITY_AND_IANA_TIMEZONES`] without heap
    /// allocation during normalization.
    fn lookup_city_or_iana(s: &str) -> Option<Self> {
        if s.is_empty() || s.len() > 40 || !s.is_ascii() {
            return None;
        }
        let has_slash = s.as_bytes().contains(&b'/');
        let mut buf = [0u8; 40];
        let mut len = 0usize;
        let mut prev_space = false;
        for &b in s.as_bytes() {
            let mut c = b.to_ascii_lowercase();
            if !has_slash && (c == b'_' || c.is_ascii_whitespace()) {
                c = b' ';
                if prev_space {
                    continue;
                }
                prev_space = true;
            } else {
                prev_space = false;
            }
            buf[len] = c;
            len += 1;
        }
        let key = std::str::from_utf8(&buf[..len]).ok()?;
        let table = Self::CITY_AND_IANA_TIMEZONES;
        let idx = table
            .binary_search_by_key(&key, |&(alias, ..)| alias)
            .ok()?;
        let (_, label, off, dst, dst_label) = table[idx];
        Some(Self::known(label, off, dst, dst_label))
    }

    /// Whether `rest` begins with an identifier-continuing character (alphanumeric or `_`,
    /// including Unicode letters/digits).
    #[inline]
    fn continues_word(rest: &str) -> bool {
        let Some(&first) = rest.as_bytes().first() else {
            return false;
        };
        if first < 0x80 {
            first.is_ascii_alphanumeric() || first == b'_'
        } else {
            rest.chars().next().is_some_and(char::is_alphanumeric)
        }
    }

    /// Matches a 1- or 2-word city alias or IANA `Area/City` timezone name at the start of `s`,
    /// followed by a word boundary. Returns `(TimeZone, byte_len)`.
    #[must_use]
    pub(crate) fn match_city_tz_prefix(s: &str) -> Option<(Self, usize)> {
        let bytes = s.as_bytes();
        let first = *bytes.first()?;
        if !first.is_ascii_alphabetic() {
            return None;
        }

        let word1_end = bytes
            .iter()
            .position(|&b| !(b.is_ascii_alphanumeric() || b == b'_'))
            .unwrap_or(bytes.len());
        if Self::continues_word(&s[word1_end..]) {
            return None;
        }

        // 1. IANA `Area/City` or `Area/SubArea/City` when followed by `/`.
        if bytes.get(word1_end) == Some(&b'/') {
            let mut iana_end = word1_end;
            let mut slashes = 0u8;
            while slashes < 2 && bytes.get(iana_end) == Some(&b'/') {
                let seg_start = iana_end + 1;
                let seg_len = bytes[seg_start..]
                    .iter()
                    .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                    .count();
                if seg_len == 0 {
                    break;
                }
                iana_end = seg_start + seg_len;
                slashes += 1;
            }
            if slashes > 0
                && !Self::continues_word(&s[iana_end..])
                && bytes.get(iana_end) != Some(&b'/')
                && let Some(tz) = Self::lookup_city_or_iana(&s[..iana_end])
            {
                return Some((tz, iana_end));
            }
        }

        // 2. Two-word city alias (`New York`, `Los Angeles`, `Hong Kong`, ...) on the same line.
        let ws_len = bytes[word1_end..]
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count();
        if ws_len > 0 {
            let word2_start = word1_end + ws_len;
            if bytes.get(word2_start).is_some_and(u8::is_ascii_alphabetic) {
                let word2_len = bytes[word2_start..]
                    .iter()
                    .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                    .count();
                let word2_end = word2_start + word2_len;
                if !Self::continues_word(&s[word2_end..])
                    && let Some(tz) = Self::lookup_city_or_iana(&s[..word2_end])
                {
                    return Some((tz, word2_end));
                }
            }
        }

        // 3. Single-word city alias (`Tokyo`, `London`, `NYC`, `new_york`, ...).
        Self::lookup_city_or_iana(&s[..word1_end]).map(|tz| (tz, word1_end))
    }

    /// Parses a timezone abbreviation (`EST`, `utc`), city/IANA alias (`Tokyo`, `New York`,
    /// `America/New_York`), or numeric offset (`+05:30`, `-0400`, `+2`, `UTC+5`). Offsets must
    /// be within ±14:00 with minutes below 60.
    pub fn parse(s: &str) -> Result<Self, AbacusError> {
        let s = s.trim();
        let invalid = || AbacusError::InvalidDate(format!("invalid timezone offset: '{s}'"));

        if let Some(tz) = Self::lookup_abbreviation(s) {
            return Ok(tz);
        }

        if let Some(tz) = Self::lookup_city_or_iana(s) {
            return Ok(tz);
        }

        let clean = if s.len() >= 3
            && (s.as_bytes()[..3].eq_ignore_ascii_case(b"utc")
                || s.as_bytes()[..3].eq_ignore_ascii_case(b"gmt"))
        {
            &s[3..]
        } else {
            s
        };
        if let Some(sign_byte) = clean.as_bytes().first().copied()
            && (sign_byte == b'+' || sign_byte == b'-')
        {
            let sign = if sign_byte == b'-' { -1 } else { 1 };
            let body = &clean[1..];
            let all_digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            let (hours, mins) = if let Some((h, m)) = body.split_once(':') {
                if !all_digits(h) || h.len() > 2 || !all_digits(m) || m.len() != 2 {
                    return Err(invalid());
                }
                (
                    h.parse::<i32>().map_err(|_| invalid())?,
                    m.parse::<i32>().map_err(|_| invalid())?,
                )
            } else if all_digits(body) && body.len() <= 2 {
                (body.parse::<i32>().map_err(|_| invalid())?, 0)
            } else if all_digits(body) && body.len() == 4 {
                (
                    body[..2].parse::<i32>().map_err(|_| invalid())?,
                    body[2..].parse::<i32>().map_err(|_| invalid())?,
                )
            } else {
                return Err(invalid());
            };

            let total_mins = sign * (hours * 60 + mins);
            if mins >= 60 || total_mins.abs() > Self::MAX_OFFSET_MINUTES {
                return Err(AbacusError::InvalidDate(format!(
                    "timezone offset out of range: '{s}'"
                )));
            }
            return Self::new(s, total_mins);
        }

        Err(AbacusError::InvalidDate(format!("unknown timezone: '{s}'")))
    }

    /// Whether `s` is a numeric offset in an unambiguous literal form (`±HH:MM`, `±HHMM`,
    /// `UTC±H`), as accepted directly after a time literal.
    #[must_use]
    pub(crate) fn is_literal_offset(s: &str) -> bool {
        let explicit_prefix = s.len() >= 3
            && (s.as_bytes()[..3].eq_ignore_ascii_case(b"utc")
                || s.as_bytes()[..3].eq_ignore_ascii_case(b"gmt"));
        let body = if explicit_prefix { &s[3..] } else { s };
        let Some(digits) = body.strip_prefix(['+', '-']) else {
            return false;
        };
        (explicit_prefix || digits.contains(':') || digits.len() == 4) && Self::parse(s).is_ok()
    }

    /// Returns UTC; Abacus does not probe `/etc/localtime` or OS timezone databases.
    /// Host applications should pass their local timezone via `Abacus::with_default_timezone`
    /// or [`Date::now_in`].
    #[must_use]
    pub fn local() -> Self {
        Self::utc()
    }

    #[must_use]
    pub fn format_offset(&self) -> String {
        let sign = if self.offset_minutes >= 0 { '+' } else { '-' };
        let abs_mins = self.offset_minutes.abs();
        let hours = abs_mins / 60;
        let mins = abs_mins % 60;
        if mins == 0 {
            format!("{sign}{hours:02}:00")
        } else {
            format!("{sign}{hours:02}:{mins:02}")
        }
    }
}

impl fmt::Display for TimeZone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

/// A time of day with millisecond resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Time {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

impl Time {
    #[must_use]
    pub fn new(hour: u32, minute: u32, second: u32, millisecond: u32) -> Self {
        Self {
            hour,
            minute,
            second,
            millisecond,
        }
    }

    pub fn new_12h(
        hour_12: u32,
        minute: u32,
        second: u32,
        is_pm: bool,
    ) -> Result<Self, AbacusError> {
        if !(1..=12).contains(&hour_12) {
            return Err(AbacusError::InvalidDate(format!(
                "invalid 12-hour value: {hour_12}"
            )));
        }
        let hour_24 = match (hour_12, is_pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, false) => h,
            (h, true) => h + 12,
        };
        Ok(Self::new(hour_24, minute, second, 0))
    }

    #[must_use]
    pub fn from_hms(hour: u32, minute: u32, second: u32) -> Self {
        Self::new(hour, minute, second, 0)
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.hour < 24 && self.minute < 60 && self.second < 60 && self.millisecond < 1000
    }

    #[must_use]
    pub fn to_total_milliseconds(&self) -> u64 {
        ((u64::from(self.hour) * 3600 + u64::from(self.minute) * 60 + u64::from(self.second))
            * 1000)
            + u64::from(self.millisecond)
    }

    #[must_use]
    pub fn from_total_milliseconds(ms: u64) -> (Self, u64) {
        let ms_per_day = 86_400_000u64;
        let days_overflow = ms / ms_per_day;
        let rem_ms = ms % ms_per_day;

        let hour = (rem_ms / 3_600_000) as u32;
        let rem_ms = rem_ms % 3_600_000;
        let minute = (rem_ms / 60_000) as u32;
        let rem_ms = rem_ms % 60_000;
        let second = (rem_ms / 1000) as u32;
        let millisecond = (rem_ms % 1000) as u32;

        (
            Self {
                hour,
                minute,
                second,
                millisecond,
            },
            days_overflow,
        )
    }

    /// Parses a time of day (`15:30`, `3pm`, `3 PM`, `9:15:30.250 am`). Without `has_at`, a bare
    /// number is only accepted when followed by AM/PM.
    #[must_use]
    pub fn parse_time_spec(s: &str, has_at: bool) -> Option<(Time, usize)> {
        Self::parse_time_spec_ext(s, has_at).map(|(t, len, _)| (t, len))
    }

    /// Like [`Time::parse_time_spec`], additionally reporting whether AM/PM was given explicitly.
    #[must_use]
    pub(crate) fn parse_time_spec_ext(s: &str, has_at: bool) -> Option<(Time, usize, bool)> {
        #[inline]
        fn scan_digits(bytes: &[u8], start: usize) -> usize {
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            end
        }

        let bytes = s.as_bytes();
        // `at noon` / `at midnight` (only after `at`, so a variable named `noon` still works).
        if has_at {
            for (word, hour) in [("noon", 12), ("midnight", 0)] {
                if bytes.len() >= word.len()
                    && bytes[..word.len()].eq_ignore_ascii_case(word.as_bytes())
                    && !s[word.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                {
                    return Some((Time::from_hms(hour, 0, 0), word.len(), true));
                }
            }
        }
        let end_num1 = scan_digits(bytes, 0);
        if end_num1 == 0 {
            return None;
        }

        let mut hour = s[..end_num1].parse::<u32>().ok()?;
        let mut minute = 0u32;
        let mut second = 0u32;
        let mut millisecond = 0u32;
        let mut current_end = end_num1;

        let has_colon = bytes.get(current_end) == Some(&b':');
        if has_colon {
            let start_num2 = current_end + 1;
            let end_num2 = scan_digits(bytes, start_num2);
            if end_num2 == start_num2 {
                return None;
            }

            minute = s[start_num2..end_num2].parse::<u32>().ok()?;
            current_end = end_num2;

            if bytes.get(current_end) == Some(&b':') {
                let start_num3 = current_end + 1;
                let end_num3 = scan_digits(bytes, start_num3);
                if end_num3 > start_num3 {
                    second = s[start_num3..end_num3].parse::<u32>().ok()?;
                    current_end = end_num3;

                    if bytes.get(current_end) == Some(&b'.') {
                        let start_ms = current_end + 1;
                        let end_ms = scan_digits(bytes, start_ms);
                        if end_ms > start_ms {
                            let ms_str = &s[start_ms..end_ms];
                            millisecond = match ms_str.len() {
                                1 => ms_str.parse::<u32>().unwrap_or(0) * 100,
                                2 => ms_str.parse::<u32>().unwrap_or(0) * 10,
                                3 => ms_str.parse::<u32>().unwrap_or(0),
                                _ => ms_str[..3].parse::<u32>().unwrap_or(0),
                            };
                            current_end = end_ms;
                        }
                    }
                }
            }
        }

        let after_time = &s[current_end..];
        let trimmed = after_time.trim_start();
        let ws_len = after_time.len() - trimmed.len();
        let tbytes = trimmed.as_bytes();

        let mut is_am_pm = false;
        let mut is_pm = false;

        if tbytes.len() >= 2 && (tbytes.len() == 2 || !tbytes[2].is_ascii_alphanumeric()) {
            if tbytes[..2].eq_ignore_ascii_case(b"am") {
                is_am_pm = true;
                is_pm = false;
                current_end += ws_len + 2;
            } else if tbytes[..2].eq_ignore_ascii_case(b"pm") {
                is_am_pm = true;
                is_pm = true;
                current_end += ws_len + 2;
            }
        }

        if is_am_pm {
            if hour == 0 || hour > 12 {
                return None;
            }
            if is_pm && hour < 12 {
                hour += 12;
            } else if !is_pm && hour == 12 {
                hour = 0;
            }
        } else if !has_colon && !has_at {
            return None;
        }

        // A trailing digit/colon run ("10:00:00:00", "25:61") must not be silently truncated.
        if bytes
            .get(current_end)
            .is_some_and(|&b| b.is_ascii_digit() || b == b':')
        {
            return None;
        }

        let time = Self::new(hour, minute, second, millisecond);
        if time.is_valid() {
            Some((time, current_end, is_am_pm))
        } else {
            None
        }
    }

    #[must_use]
    pub fn format(&self) -> String {
        self.to_string()
    }

    #[must_use]
    pub fn format_12h(&self) -> String {
        let (h12, is_pm) = match self.hour {
            0 => (12, false),
            1..=11 => (self.hour, false),
            12 => (12, true),
            _ => (self.hour - 12, true),
        };
        let am_pm = if is_pm { "PM" } else { "AM" };
        if self.millisecond == 0 {
            format!("{:02}:{:02}:{:02} {}", h12, self.minute, self.second, am_pm)
        } else {
            format!(
                "{:02}:{:02}:{:02}.{:03} {}",
                h12, self.minute, self.second, self.millisecond, am_pm
            )
        }
    }
}

impl Default for Time {
    fn default() -> Self {
        Self::new(0, 0, 0, 0)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.millisecond == 0 {
            write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
        } else {
            write!(
                f,
                "{:02}:{:02}:{:02}.{:03}",
                self.hour, self.minute, self.second, self.millisecond
            )
        }
    }
}

impl FromStr for Time {
    type Err = AbacusError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        Time::parse_time_spec(trimmed, false)
            .filter(|&(_, len)| len == trimmed.len())
            .map(|(t, _)| t)
            .ok_or_else(|| AbacusError::InvalidDate(format!("invalid time format: '{s}'")))
    }
}

/// Whether `year` is a leap year in the Gregorian calendar.
#[must_use]
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Days in `month` of `year`, or 0 for an invalid month.
#[must_use]
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Whether year, month and day form a valid calendar date.
#[must_use]
pub fn is_valid_date(year: i32, month: u32, day: u32) -> bool {
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    day <= days_in_month(year, month)
}

/// The English name of `month` (1-12), or `""` if out of range.
#[must_use]
pub fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

/// Days since 1970-01-01 for a date in the proleptic Gregorian calendar.
#[must_use]
pub fn date_to_epoch_days(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 {
        i64::from(year) - 1
    } else {
        i64::from(year)
    };
    let m = if month <= 2 {
        i64::from(month) + 12
    } else {
        i64::from(month)
    };
    let era = if y >= 0 { y / 400 } else { (y - 399) / 400 };
    let yoe = y - era * 400;
    let doy = (153 * (m - 3) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The (year, month, day) that is `epoch_days` days after 1970-01-01.
#[must_use]
pub fn epoch_days_to_date(epoch_days: i64) -> (i32, u32, u32) {
    let z = epoch_days.saturating_add(719468);
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    if year > i64::from(i32::MAX) {
        return (i32::MAX, 12, 31);
    }
    if year < i64::from(i32::MIN) {
        return (i32::MIN, 1, 1);
    }
    (year as i32, m as u32, d as u32)
}

/// A calendar date and time of day, with an optional timezone.
///
/// A date without a timezone is a *floating local* wall-clock time: arithmetic between two
/// floating dates is pure wall-clock arithmetic, while comparing or mixing a floating date with a
/// zoned date (or converting it with [`Date::to_timezone`]) interprets it in the system's local
/// zone (see [`TimeZone::local`]).
///
/// Equality, ordering and hashing compare the instant in time, so `10:00 EST == 15:00 UTC`.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub time: Time,
    pub timezone: Option<TimeZone>,
    pub format: DateFormat,
    /// Parse-time hints (see `FLAG_*`); not part of the date's identity.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) flags: u8,
}

/// The time was written with an explicit AM/PM marker.
pub(crate) const FLAG_EXPLICIT_MERIDIEM: u8 = 1;
/// The literal was a bare time of day (`3pm`) anchored to the reference date.
pub(crate) const FLAG_TIME_ONLY: u8 = 2;
/// The display format was chosen explicitly (via `format_date`) and must not be overridden.
pub(crate) const FLAG_EXPLICIT_FORMAT: u8 = 4;
/// A time of day was given (`tomorrow at noon`, `2026-01-01 00:00`, `now`), even if it is midnight.
pub(crate) const FLAG_HAS_TIME: u8 = 8;
/// Flags that describe the value itself and so survive arithmetic and timezone conversion.
const PERSISTENT_FLAGS: u8 = FLAG_EXPLICIT_FORMAT | FLAG_HAS_TIME;

impl Date {
    /// Total-order key used by `Eq`, `Ord` and `Hash`: the instant first, then whether the date
    /// is floating (no timezone), then, for floating dates, the wall-clock time. Zoned dates
    /// compare purely by instant (`10:00 EST == 15:00 UTC`), while distinct floating wall times
    /// never collapse together, even when a DST gap maps them to the same local instant.
    fn order_key(&self) -> (i64, bool, i64) {
        let floating = self.timezone.is_none();
        let wall = if floating {
            self.to_epoch_milliseconds()
        } else {
            0
        };
        (self.instant_ms(), floating, wall)
    }
}

impl PartialEq for Date {
    fn eq(&self, other: &Self) -> bool {
        self.order_key() == other.order_key()
    }
}

impl Eq for Date {}

impl PartialOrd for Date {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Date {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.order_key().cmp(&other.order_key())
    }
}

impl std::hash::Hash for Date {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.order_key().hash(state);
    }
}

use std::time::{SystemTime, UNIX_EPOCH};

/// Largest supported absolute shift applied to a date, in milliseconds (~273,790 years).
const MAX_DATE_SHIFT_MS: f64 = 8.64e15;
/// Average Gregorian year length in seconds (365.2425 days), used when converting `year` to fixed units.
pub const SECONDS_PER_AVERAGE_YEAR: f64 = 365.2425 * 86_400.0;
/// Average Gregorian month length in seconds (1/12 of an average year).
pub const SECONDS_PER_AVERAGE_MONTH: f64 = SECONDS_PER_AVERAGE_YEAR / 12.0;

impl Date {
    fn system_epoch_ms() -> i64 {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
    }

    /// The current instant expressed in UTC (labelled `UTC`).
    #[must_use]
    pub fn now_utc() -> Self {
        let mut d = Self::now();
        d.timezone = Some(TimeZone::utc());
        d
    }

    /// The current wall-clock time in UTC (floating, no timezone label). For a specific
    /// local timezone, configure `Abacus::with_default_timezone` or call [`Date::now_in`].
    #[must_use]
    pub fn now() -> Self {
        let mut d = Self::from_epoch_milliseconds(Self::system_epoch_ms());
        d.flags = FLAG_HAS_TIME;
        d
    }

    /// The current instant expressed as wall-clock time in `tz` (labelled with `tz`).
    #[must_use]
    pub fn now_in(tz: &TimeZone) -> Self {
        Self::now_utc().to_timezone(tz)
    }

    /// Today's local calendar date at midnight (floating, no timezone label).
    #[must_use]
    pub fn today() -> Self {
        Self::now().start_of_day()
    }

    #[must_use]
    pub fn tomorrow() -> Self {
        Self::today().add_days(1)
    }

    #[must_use]
    pub fn yesterday() -> Self {
        Self::today().add_days(-1)
    }

    /// The same calendar date at 00:00:00.000, keeping the timezone label.
    #[must_use]
    pub fn start_of_day(&self) -> Self {
        let mut d = self.clone();
        d.time = Time::default();
        d.flags = 0;
        d
    }

    /// Resolves the reference "now" used for relative expressions: the anchor if given (converted
    /// into / labelled with `default_tz` when one is configured), otherwise the current instant in
    /// `default_tz`, or the floating local wall-clock time when no default timezone is set.
    #[must_use]
    pub(crate) fn reference_now(anchor: Option<&Date>, default_tz: Option<&TimeZone>) -> Self {
        match (anchor, default_tz) {
            (Some(a), Some(tz)) => match &a.timezone {
                None => a.clone().with_timezone(tz.clone()),
                Some(existing) if existing == tz => a.clone(),
                Some(_) => a.to_timezone(tz),
            },
            (Some(a), None) => a.clone(),
            (None, Some(tz)) => Self::now_in(tz),
            (None, None) => Self::now(),
        }
    }

    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        Self::with_time(year, month, day, Time::default())
    }

    #[must_use]
    pub fn with_time(year: i32, month: u32, day: u32, time: Time) -> Self {
        Self {
            year,
            month,
            day,
            time,
            timezone: None,
            format: DateFormat::default(),
            flags: 0,
        }
    }

    /// The UTC instant (ms since the epoch) this date denotes (floating dates are treated as UTC).
    #[must_use]
    pub fn instant_ms(&self) -> i64 {
        self.to_epoch_milliseconds()
    }

    /// Whether the display format was chosen explicitly (by `format_date`).
    #[must_use]
    pub fn has_explicit_format(&self) -> bool {
        self.flags & FLAG_EXPLICIT_FORMAT != 0
    }

    /// Whether this date carries a time of day: one was written (`tomorrow at noon`,
    /// `2026-01-01 00:00`), it came from the clock (`now`), or arithmetic moved it off midnight
    /// (`tomorrow + 2 h`). `tomorrow` and `2026-01-01` on their own are whole days.
    #[must_use]
    pub fn has_time(&self) -> bool {
        self.flags & FLAG_HAS_TIME != 0 || self.time != Time::default()
    }

    #[must_use]
    pub fn with_timezone(mut self, tz: TimeZone) -> Self {
        self.timezone = Some(tz);
        self
    }

    #[must_use]
    pub fn with_format(mut self, format: DateFormat) -> Self {
        self.format = format;
        self
    }

    /// Parses a numeric date (`YYYY-MM-DD`, `DD-MM-YYYY`, `MM-DD-YYYY`, with `-` or `/`) at the
    /// start of `s`. Ambiguous `NN-NN-YYYY` input is read day-first; see
    /// [`Date::parse_ymd_components_with`] to read it month-first.
    #[must_use]
    pub fn parse_ymd_components(s: &str) -> Option<(i32, u32, u32, usize)> {
        Self::parse_ymd_components_with(s, false).ok().flatten()
    }

    /// Parses a numeric date at the start of `s`.
    ///
    /// * `YYYY-MM-DD` is always year-month-day (`2026-13-01` is invalid).
    /// * `NN-NN-YYYY` is day-month unless `month_first` is set; when one field exceeds 12 the
    ///   unambiguous reading is used.
    ///
    /// Returns `Ok(None)` if `s` doesn't look like a numeric date and `Err` if it has the shape of
    /// a date (four-digit year) but is not a valid calendar date (`2026-02-30`).
    pub fn parse_ymd_components_with(
        s: &str,
        month_first: bool,
    ) -> Result<Option<(i32, u32, u32, usize)>, AbacusError> {
        let bytes = s.as_bytes();
        let mut start = 0;
        while start < bytes.len() && (bytes[start] == b' ' || bytes[start] == b'\t') {
            start += 1;
        }
        if start >= bytes.len() || !bytes[start].is_ascii_digit() {
            return Ok(None);
        }

        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_digit() || bytes[end] == b'-' || bytes[end] == b'/')
        {
            end += 1;
        }
        let date_bytes = &bytes[start..end];
        let sep = if date_bytes.contains(&b'-') {
            b'-'
        } else if date_bytes.contains(&b'/') {
            b'/'
        } else {
            return Ok(None);
        };

        let mut split = date_bytes.split(|&b| b == sep);
        let (Some(p1), Some(p2), Some(p3), None) =
            (split.next(), split.next(), split.next(), split.next())
        else {
            return Ok(None);
        };

        let is_num = |p: &[u8], lens: std::ops::RangeInclusive<usize>| {
            lens.contains(&p.len()) && p.iter().all(u8::is_ascii_digit)
        };
        let year_first = is_num(p1, 4..=4) && is_num(p2, 1..=2) && is_num(p3, 1..=2);
        let year_last = is_num(p1, 1..=2) && is_num(p2, 1..=2) && is_num(p3, 4..=4);
        if !year_first && !year_last {
            return Ok(None);
        }

        // All parts are ASCII digits of bounded length, so these parses cannot fail.
        let num = |p: &[u8]| -> u32 {
            p.iter()
                .fold(0u32, |acc, &b| acc * 10 + u32::from(b - b'0'))
        };

        let (year, month, day) = if year_first {
            (num(p1) as i32, num(p2), num(p3))
        } else {
            let (n1, n2, yr) = (num(p1), num(p2), num(p3) as i32);
            if n1 <= 12 && n2 > 12 {
                // 05-16-2010: month 5, day 16 (unambiguous)
                (yr, n1, n2)
            } else if n1 > 12 && n2 <= 12 {
                // 16-05-2010: month 5, day 16 (unambiguous)
                (yr, n2, n1)
            } else if month_first {
                (yr, n1, n2)
            } else {
                // Ambiguous (07-08-2026): read as DD-MM-YYYY
                (yr, n2, n1)
            }
        };

        if !is_valid_date(year, month, day) {
            let text = String::from_utf8_lossy(date_bytes);
            return Err(AbacusError::InvalidDate(format!(
                "'{text}' is not a valid calendar date"
            )));
        }

        Ok(Some((year, month, day, end)))
    }

    pub fn apply_time_value(&self, rhs: &Value, sign: i64) -> Result<Date, AbacusError> {
        self.apply_time_value_with(rhs, sign, WeekendDays::SaturdaySunday)
    }

    /// Shifts this date by a duration. Business-day units step over weekends (and must be whole),
    /// `month`/`year` units are calendar months/years (clamping the day to the month's end, so
    /// Jan 31 + 1 month = Feb 28) and must be whole, and other time units shift by their exact
    /// length. Non-finite or astronomically large shifts are rejected.
    pub fn apply_time_value_with(
        &self,
        rhs: &Value,
        sign: i64,
        weekend: WeekendDays,
    ) -> Result<Date, AbacusError> {
        if rhs.unit.dimensions != Dimensions::TIME {
            return Err(AbacusError::IncompatibleDimensions);
        }
        let out_of_range =
            || AbacusError::InvalidDate("date shift is out of the supported range".to_string());
        if !rhs.canonical.is_finite() || (rhs.canonical * 1000.0).abs() > MAX_DATE_SHIFT_MS {
            return Err(out_of_range());
        }

        let whole = |count: f64, what: &str| -> Result<i64, AbacusError> {
            let rounded = count.round();
            if !rounded.is_finite() || rounded < i64::MIN as f64 || rounded >= -(i64::MIN as f64) {
                return Err(out_of_range());
            }
            if (count - rounded).abs() > 1e-9 * count.abs().max(1.0) {
                return Err(AbacusError::InvalidDate(format!(
                    "cannot shift a date by a fractional number of {what} ({count})"
                )));
            }
            Ok(rounded as i64)
        };

        let result = if rhs.unit.is_business_day_unit() {
            let count = whole(rhs.canonical / 86_400.0, "business days")?;
            let shift = sign.checked_mul(count).ok_or_else(out_of_range)?;
            self.add_business_days_with(shift, weekend)
        } else if let Some(months_per_unit) = calendar_months_per_unit(&rhs.unit) {
            let count = whole(rhs.canonical / rhs.unit.scalar, "calendar months/years")?;
            let months = sign
                .checked_mul(count)
                .and_then(|v| v.checked_mul(months_per_unit))
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(out_of_range)?;
            self.add_months(months)
        } else {
            let ms = (rhs.canonical * 1000.0).round() as i64;
            let shift = sign.checked_mul(ms).ok_or_else(out_of_range)?;
            self.add_milliseconds(shift)
        };
        if !(-MAX_YEAR..=MAX_YEAR).contains(&result.year) {
            return Err(out_of_range());
        }
        Ok(result)
    }

    /// A numeric property by name (`year`, `day_of_week`, `is_weekend`, …), using `weekend`
    /// for the weekend and business-day properties.
    #[must_use]
    pub fn get_property_with(&self, prop: &str, weekend: WeekendDays) -> Option<f64> {
        match prop {
            "year" => Some(f64::from(self.year)),
            "month" => Some(f64::from(self.month)),
            "day" => Some(f64::from(self.day)),
            "hour" => Some(f64::from(self.time.hour)),
            "minute" => Some(f64::from(self.time.minute)),
            "second" => Some(f64::from(self.time.second)),
            "millisecond" | "ms" => Some(f64::from(self.time.millisecond)),
            "day_of_week" | "weekday" => Some(f64::from(self.day_of_week() as u32)),
            "day_of_year" => Some(f64::from(self.day_of_year())),
            "is_weekend" => Some(if self.is_weekend_with(weekend) {
                1.0
            } else {
                0.0
            }),
            "is_workday" | "is_business_day" => Some(if self.is_business_day_with(weekend) {
                1.0
            } else {
                0.0
            }),
            "offset" | "offset_minutes" => Some(
                self.timezone
                    .as_ref()
                    .map_or(0.0, |tz| f64::from(tz.offset_at_utc(self.instant_ms()))),
            ),
            _ => None,
        }
    }

    /// A numeric property by name, with a Saturday-Sunday weekend.
    #[must_use]
    pub fn get_property(&self, prop: &str) -> Option<f64> {
        self.get_property_with(prop, WeekendDays::SaturdaySunday)
    }

    #[must_use]
    pub fn new_with_hms(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Self {
        Self {
            year,
            month,
            day,
            time: Time::from_hms(hour, minute, second),
            timezone: None,
            format: DateFormat::default(),
            flags: FLAG_HAS_TIME,
        }
    }

    #[must_use]
    pub fn new_full(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
        millisecond: u32,
    ) -> Self {
        Self {
            year,
            month,
            day,
            time: Time::new(hour, minute, second, millisecond),
            timezone: None,
            format: DateFormat::default(),
            flags: FLAG_HAS_TIME,
        }
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_valid_date(self.year, self.month, self.day) && self.time.is_valid()
    }

    #[must_use]
    pub fn day_of_week(&self) -> DayOfWeek {
        let dow = (self.to_epoch_days().rem_euclid(7) + 3) % 7 + 1;
        DayOfWeek::from_iso_number(dow as u32).unwrap_or(DayOfWeek::Thursday)
    }

    #[must_use]
    pub fn day_of_year(&self) -> u32 {
        const DAYS_BEFORE_MONTH: [u32; 12] =
            [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let idx = (self.month.saturating_sub(1) as usize).min(11);
        let leap_bonus = u32::from(self.month > 2 && is_leap_year(self.year));
        (DAYS_BEFORE_MONTH[idx] + leap_bonus).saturating_add(self.day)
    }

    #[must_use]
    pub fn to_epoch_days(&self) -> i64 {
        date_to_epoch_days(self.year, self.month, self.day)
    }

    #[must_use]
    pub fn from_epoch_days(days: i64) -> Self {
        let (year, month, day) = epoch_days_to_date(days);
        Self::new(year, month, day)
    }

    /// Milliseconds since the epoch of this date's wall-clock time, corrected by its timezone
    /// offset. Floating dates are treated as UTC wall-clock time; use [`Date::instant_ms`] to
    /// resolve them in the local zone.
    #[must_use]
    pub fn to_epoch_milliseconds(&self) -> i64 {
        let local_days_ms = self.to_epoch_days().saturating_mul(86_400_000);
        let local_time_ms = self.time.to_total_milliseconds() as i64;
        let local_ms = local_days_ms.saturating_add(local_time_ms);

        if let Some(ref tz) = self.timezone {
            tz.local_to_utc(local_ms)
        } else {
            local_ms
        }
    }

    #[must_use]
    pub fn from_epoch_milliseconds(total_ms: i64) -> Self {
        let ms_per_day = 86_400_000i64;
        let days = total_ms.div_euclid(ms_per_day);
        let rem_ms = total_ms.rem_euclid(ms_per_day) as u64;

        let (time, _) = Time::from_total_milliseconds(rem_ms);
        let (year, month, day) = epoch_days_to_date(days);

        Self {
            year,
            month,
            day,
            time,
            timezone: None,
            format: DateFormat::default(),
            flags: 0,
        }
    }

    // TimeZone conversions
    /// Converts to UTC. Floating dates are interpreted in the system's local zone.
    #[must_use]
    pub fn to_utc(&self) -> Date {
        let mut d = Self::from_epoch_milliseconds(self.instant_ms());
        d.timezone = Some(TimeZone::utc());
        d.format = self.format;
        d.flags = self.flags & PERSISTENT_FLAGS;
        d
    }

    /// Converts this instant to wall-clock time in `target_tz`. Floating dates are interpreted in
    /// the system's local zone.
    #[must_use]
    pub fn to_timezone(&self, target_tz: &TimeZone) -> Date {
        let utc_ms = self.instant_ms();
        let offset = target_tz.offset_at_utc(utc_ms);
        let target_ms = utc_ms.saturating_add(i64::from(offset) * 60_000);
        let mut d = Self::from_epoch_milliseconds(target_ms);
        d.timezone = Some(target_tz.clone());
        d.format = self.format;
        d.flags = self.flags & PERSISTENT_FLAGS;
        d
    }

    // Arithmetic methods
    #[must_use]
    pub fn add_milliseconds(&self, ms: i64) -> Self {
        // Elapsed time across a daylight-saving change moves the instant, not the wall clock.
        if let Some(tz) = &self.timezone
            && tz.dst_rule() != DstRule::None
        {
            let mut d =
                Self::from_epoch_milliseconds(self.instant_ms().saturating_add(ms)).to_timezone(tz);
            d.format = self.format;
            d.flags = self.flags & PERSISTENT_FLAGS;
            return d;
        }
        // Wall-clock arithmetic is exact for fixed-offset and floating dates alike.
        let mut d = Self::from_epoch_milliseconds(
            self.to_epoch_days()
                .saturating_mul(86_400_000)
                .saturating_add(self.time.to_total_milliseconds() as i64)
                .saturating_add(ms),
        );
        d.timezone = self.timezone.clone();
        d.format = self.format;
        d.flags = self.flags & PERSISTENT_FLAGS;
        d
    }

    #[must_use]
    pub fn add_seconds(&self, seconds: i64) -> Self {
        self.add_milliseconds(seconds.saturating_mul(1000))
    }

    #[must_use]
    pub fn add_minutes(&self, minutes: i64) -> Self {
        self.add_milliseconds(minutes.saturating_mul(60_000))
    }

    #[must_use]
    pub fn add_hours(&self, hours: i64) -> Self {
        self.add_milliseconds(hours.saturating_mul(3_600_000))
    }

    #[must_use]
    pub fn add_days(&self, days: i64) -> Self {
        let (year, month, day) = epoch_days_to_date(self.to_epoch_days().saturating_add(days));
        Self {
            year,
            month,
            day,
            time: self.time,
            timezone: self.timezone.clone(),
            format: self.format,
            flags: self.flags & PERSISTENT_FLAGS,
        }
    }

    #[must_use]
    pub fn sub_days(&self, days: i64) -> Self {
        self.add_days(days.saturating_neg())
    }

    #[must_use]
    pub fn add_months(&self, months: i32) -> Self {
        let total_months = i64::from(self.year)
            .saturating_mul(12)
            .saturating_add(i64::from(self.month) - 1)
            .saturating_add(i64::from(months));
        let raw_year = total_months.div_euclid(12);
        let (new_year, new_month) = if raw_year > i64::from(i32::MAX) {
            (i32::MAX, 12)
        } else if raw_year < i64::from(i32::MIN) {
            (i32::MIN, 1)
        } else {
            (raw_year as i32, (total_months.rem_euclid(12) + 1) as u32)
        };

        let max_days = days_in_month(new_year, new_month);
        let new_day = self.day.min(max_days);

        Self {
            year: new_year,
            month: new_month,
            day: new_day,
            time: self.time,
            timezone: self.timezone.clone(),
            format: self.format,
            flags: self.flags & PERSISTENT_FLAGS,
        }
    }

    #[must_use]
    pub fn add_years(&self, years: i32) -> Self {
        self.add_months(years.saturating_mul(12))
    }

    /// Milliseconds from `self` to `other`. Two floating dates differ by wall-clock time; otherwise
    /// the difference between instants is used.
    #[must_use]
    pub fn milliseconds_between(&self, other: &Self) -> i64 {
        if self.timezone.is_none() && other.timezone.is_none() {
            other
                .to_epoch_milliseconds()
                .saturating_sub(self.to_epoch_milliseconds())
        } else {
            other.instant_ms().saturating_sub(self.instant_ms())
        }
    }

    #[must_use]
    pub fn days_between(&self, other: &Self) -> i64 {
        self.seconds_between(other) / 86_400
    }

    #[must_use]
    pub fn seconds_between(&self, other: &Self) -> i64 {
        self.milliseconds_between(other) / 1000
    }

    // Formatting methods
    fn write_year<W: fmt::Write>(out: &mut W, year: i32) -> fmt::Result {
        if year < 0 {
            write!(out, "-{:04}", year.unsigned_abs())
        } else {
            write!(out, "{year:04}")
        }
    }

    fn fmt_with_style<W: fmt::Write>(&self, out: &mut W, style: DateFormat) -> fmt::Result {
        match style {
            DateFormat::MonthDayYear => {
                write!(out, "{} {}, ", month_name(self.month), self.day)?;
                Self::write_year(out, self.year)?;
            }
            DateFormat::DDMMYYYY => {
                write!(out, "{:02}-{:02}-", self.day, self.month)?;
                Self::write_year(out, self.year)?;
            }
            DateFormat::YYYYMMDD => {
                Self::write_year(out, self.year)?;
                write!(out, "-{:02}-{:02}", self.month, self.day)?;
            }
            DateFormat::MMDDYYYY => {
                write!(out, "{:02}-{:02}-", self.month, self.day)?;
                Self::write_year(out, self.year)?;
            }
        }

        if self.time.hour != 0
            || self.time.minute != 0
            || self.time.second != 0
            || self.time.millisecond != 0
        {
            write!(out, " {}", self.time)?;
        }

        if let Some(ref tz) = self.timezone {
            write!(out, " {}", tz.name_at_utc(self.instant_ms()))?;
        }
        Ok(())
    }

    #[must_use]
    pub fn format_with_style(&self, style: DateFormat) -> String {
        let mut out = String::with_capacity(32);
        let _ = self.fmt_with_style(&mut out, style);
        out
    }

    #[must_use]
    pub fn format(&self) -> String {
        self.format_with_style(self.format)
    }

    #[must_use]
    pub fn format_iso(&self) -> String {
        self.format_with_style(DateFormat::YYYYMMDD)
    }
    #[must_use]
    pub fn is_weekend_with(&self, weekend: WeekendDays) -> bool {
        weekend.is_weekend(self.day_of_week())
    }

    #[must_use]
    pub fn is_weekend(&self) -> bool {
        self.is_weekend_with(WeekendDays::SaturdaySunday)
    }

    #[must_use]
    pub fn is_business_day_with(&self, weekend: WeekendDays) -> bool {
        weekend.is_business_day(self.day_of_week())
    }

    #[must_use]
    pub fn is_business_day(&self) -> bool {
        self.is_business_day_with(WeekendDays::SaturdaySunday)
    }

    #[must_use]
    pub fn add_business_days_with(&self, n: i64, weekend: WeekendDays) -> Self {
        if n == 0 {
            return self.clone();
        }
        let epoch_days = self.to_epoch_days();
        let dow = ((epoch_days.rem_euclid(7) + 3) % 7) as u32;
        let bmask = u16::from(weekend.business_mask());
        let doubled = bmask | (bmask << 7);
        let bdays_per_week = weekend.business_days_per_week() as u64;

        let n_abs = n.unsigned_abs();
        let full_weeks = (n_abs - 1) / bdays_per_week;
        let rem = ((n_abs - 1) % bdays_per_week) + 1;

        // 7-bit mask of the next 7 calendar days in the direction of travel (bit k = day ±(k+1)).
        let dir7 = if n > 0 {
            ((doubled >> (dow + 1)) & 0x7F) as u8
        } else {
            let w = ((doubled >> dow) & 0x7F) as u8;
            w.reverse_bits() >> 1
        };

        let mut m = dir7;
        for _ in 1..rem {
            m &= m.wrapping_sub(1);
        }
        let rem_days = u64::from(m.trailing_zeros()) + 1;
        let total_days = full_weeks.saturating_mul(7).saturating_add(rem_days);

        let new_epoch_days = if n > 0 {
            epoch_days.saturating_add_unsigned(total_days)
        } else {
            epoch_days.saturating_sub_unsigned(total_days)
        };
        let (year, month, day) = epoch_days_to_date(new_epoch_days);
        Self {
            year,
            month,
            day,
            time: self.time,
            timezone: self.timezone.clone(),
            format: self.format,
            flags: self.flags & PERSISTENT_FLAGS,
        }
    }

    #[must_use]
    pub fn add_business_days(&self, n: i64) -> Self {
        self.add_business_days_with(n, WeekendDays::SaturdaySunday)
    }

    /// Counts business days in the half-open range `(self, other]` when `self < other`, or
    /// negated `[other, self)` when `self > other`: the start date is always excluded and the end
    /// date included, mirroring business-day addition (`start + n business days` lands on the date
    /// where this count reaches `n`). For Mon → Fri of the same week this is 4 (Excel's
    /// `NETWORKDAYS`, which counts both ends, gives 5).
    #[must_use]
    pub fn business_days_between_with(&self, other: &Self, weekend: WeekendDays) -> i64 {
        let self_days = self.to_epoch_days();
        let other_days = other.to_epoch_days();

        if self_days == other_days {
            return 0;
        }

        let (first_included, diff, positive) = if self_days < other_days {
            (self_days + 1, other_days.abs_diff(self_days), true)
        } else {
            (other_days, self_days.abs_diff(other_days), false)
        };

        let weeks = diff / 7;
        let rem = (diff % 7) as u32;
        let start_dow = ((first_included.rem_euclid(7) + 3) % 7) as u32;

        let bmask = u16::from(weekend.business_mask());
        let doubled = bmask | (bmask << 7);
        let rem_mask = (doubled >> start_dow) & ((1u16 << rem) - 1);
        let rem_bdays = u64::from(rem_mask.count_ones());

        let bdays_per_week = weekend.business_days_per_week() as u64;
        let total = weeks
            .saturating_mul(bdays_per_week)
            .saturating_add(rem_bdays);

        if positive {
            i64::try_from(total).unwrap_or(i64::MAX)
        } else if total > (i64::MAX as u64) {
            i64::MIN
        } else {
            -(total as i64)
        }
    }

    #[must_use]
    pub fn business_days_between(&self, other: &Self) -> i64 {
        self.business_days_between_with(other, WeekendDays::SaturdaySunday)
    }
}

/// How dates are displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DateFormat {
    /// "August 7, 2026" (the default).
    #[default]
    MonthDayYear,
    /// DD-MM-YYYY, as in 07-08-2026.
    DDMMYYYY,
    /// YYYY-MM-DD, as in 2026-08-07.
    YYYYMMDD,
    /// MM-DD-YYYY, as in 08-07-2026.
    MMDDYYYY,
}

/// The Unix epoch, 1970-01-01 00:00:00 (floating).
impl Default for Date {
    fn default() -> Self {
        Self::new(1970, 1, 1)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_style(f, self.format)
    }
}

// String Parsing
impl FromStr for Date {
    type Err = AbacusError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Leap-year sentinel outside 4-digit years (0000..=9999) so textual dates with an
        // explicit year avoid querying `Date::today()`, while year-less dates (`"May 16"`,
        // `"Feb 29"`) still resolve against today's year.
        const SENTINEL_YEAR: i32 = -400_000;

        let s = s.trim();
        if s.is_empty() {
            return Err(AbacusError::InvalidDate("empty string".to_string()));
        }

        let (year, month, day, consumed) = if let Some(res) =
            Date::parse_ymd_components_with(s, false)?
        {
            res
        } else {
            let sentinel = Date::new(SENTINEL_YEAR, 1, 1);
            match crate::evaluation::tokenizer::date_literal::try_parse_textual_date(s, &sentinel) {
                Ok(Some((date, consumed))) => {
                    let year = if date.year == SENTINEL_YEAR {
                        Date::today().year
                    } else {
                        date.year
                    };
                    (year, date.month, date.day, consumed)
                }
                Ok(None) => {
                    return Err(AbacusError::InvalidDate(format!(
                        "invalid date format: '{s}'"
                    )));
                }
                Err(AbacusError::InvalidDate(msg)) if msg.contains("-400000") => {
                    crate::evaluation::tokenizer::date_literal::try_parse_textual_date(
                        s,
                        &Date::today(),
                    )?;
                    return Err(AbacusError::InvalidDate(format!(
                        "invalid date format: '{s}'"
                    )));
                }
                Err(err) => return Err(err),
            }
        };

        let mut time = Time::new(0, 0, 0, 0);
        let mut timezone = None;

        // Everything after the date must be an optional time (separated by whitespace or a
        // single ISO `T`/`t` before a time digit) followed by an optional timezone.
        let after_date = &s[consumed..];
        let rem = if matches!(after_date.as_bytes(), [b'T' | b't', b, ..] if b.is_ascii_digit()) {
            &after_date[1..]
        } else {
            after_date.trim_start()
        };
        let mut has_time = false;
        let tz_part = if let Some((parsed_time, time_len)) = Time::parse_time_spec(rem, false) {
            time = parsed_time;
            has_time = true;
            rem[time_len..].trim()
        } else {
            rem.trim()
        };
        if !tz_part.is_empty() {
            timezone = Some(TimeZone::parse(tz_part).map_err(|_| {
                AbacusError::InvalidDate(format!("unexpected trailing input in date: '{s}'"))
            })?);
        }

        let mut date = Date::with_time(year, month, day, time);
        date.timezone = timezone;
        if has_time {
            date.flags |= FLAG_HAS_TIME;
        }

        if !date.is_valid() {
            return Err(AbacusError::InvalidDate(format!(
                "date out of bounds: '{s}'"
            )));
        }

        Ok(date)
    }
}

/// Largest absolute calendar year produced by date arithmetic.
const MAX_YEAR: i32 = 300_000;

/// Number of calendar months represented by one unit of a calendar-duration unit (`mo` → 1,
/// `yr` → 12), or `None` for fixed-length units.
pub(crate) fn calendar_months_per_unit(unit: &Unit) -> Option<i64> {
    if unit.dimensions != Dimensions::TIME
        || !unit.display.denominator.is_empty()
        || unit.display.numerator.len() != 1
    {
        return None;
    }
    match unit.display.numerator[0].as_str() {
        "mo" => Some(1),
        "yr" => Some(12),
        _ => None,
    }
}

fn cached_duration_unit(
    slot: &'static OnceLock<Arc<Unit>>,
    symbol: &'static str,
    scalar: f64,
) -> Arc<Unit> {
    Arc::clone(slot.get_or_init(|| {
        Arc::new(Unit {
            scalar,
            offset: 0.0,
            dimensions: Dimensions::TIME,
            display: crate::units::unit::UnitExpr::single(symbol),
        })
    }))
}

/// The duration from `from` to `to`: whole non-zero days are expressed in `d`, otherwise the
/// largest of `h`, `min` or `s` that keeps the magnitude at least 1.
pub(crate) fn duration_between(from: &Date, to: &Date) -> Value {
    static DAY_UNIT: OnceLock<Arc<Unit>> = OnceLock::new();
    static HOUR_UNIT: OnceLock<Arc<Unit>> = OnceLock::new();
    static MIN_UNIT: OnceLock<Arc<Unit>> = OnceLock::new();
    static SEC_UNIT: OnceLock<Arc<Unit>> = OnceLock::new();

    let diff_ms = from.milliseconds_between(to);
    let seconds = diff_ms as f64 / 1000.0;
    let abs_ms = diff_ms.unsigned_abs();
    let unit = if abs_ms != 0 && abs_ms.is_multiple_of(86_400_000) {
        cached_duration_unit(&DAY_UNIT, "d", 86_400.0)
    } else if abs_ms >= 3_600_000 {
        cached_duration_unit(&HOUR_UNIT, "h", 3_600.0)
    } else if abs_ms >= 60_000 {
        cached_duration_unit(&MIN_UNIT, "min", 60.0)
    } else {
        cached_duration_unit(&SEC_UNIT, "s", 1.0)
    };
    Value::from_canonical(seconds, unit)
}

// Operators for Date arithmetic
impl Sub<&Date> for &Date {
    type Output = Value;

    /// The duration from `rhs` to `self`: whole days in `d`, otherwise the largest of `h`,
    /// `min` or `s` that keeps the magnitude at least 1.
    fn sub(self, rhs: &Date) -> Self::Output {
        duration_between(rhs, self)
    }
}

impl Sub<Date> for Date {
    type Output = Value;
    fn sub(self, rhs: Date) -> Self::Output {
        &self - &rhs
    }
}

impl Add<&Value> for &Date {
    type Output = Result<Date, AbacusError>;

    fn add(self, rhs: &Value) -> Self::Output {
        self.apply_time_value(rhs, 1)
    }
}

impl Add<Value> for Date {
    type Output = Result<Date, AbacusError>;
    fn add(self, rhs: Value) -> Self::Output {
        &self + &rhs
    }
}

impl Sub<&Value> for &Date {
    type Output = Result<Date, AbacusError>;

    fn sub(self, rhs: &Value) -> Self::Output {
        self.apply_time_value(rhs, -1)
    }
}

impl Sub<Value> for Date {
    type Output = Result<Date, AbacusError>;
    fn sub(self, rhs: Value) -> Self::Output {
        &self - &rhs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_timezones_are_sorted_and_parseable() {
        assert!(
            TimeZone::SUPPORTED_TIMEZONES
                .windows(2)
                .all(|w| w[0].0 < w[1].0)
        );
        for &(name, off) in TimeZone::SUPPORTED_TIMEZONES {
            let parsed = TimeZone::parse(&name.to_ascii_lowercase()).unwrap();
            assert_eq!(parsed.name(), name);
            assert_eq!(parsed.offset_minutes(), i32::from(off));
        }
    }

    #[test]
    fn city_and_iana_timezones_are_sorted_and_parseable() {
        assert!(
            TimeZone::CITY_AND_IANA_TIMEZONES
                .windows(2)
                .all(|w| w[0].0 < w[1].0),
            "CITY_AND_IANA_TIMEZONES must be strictly sorted"
        );
        for &(alias, label, off, dst, dst_label) in TimeZone::CITY_AND_IANA_TIMEZONES {
            assert!(alias.is_ascii(), "non-ASCII alias: {alias}");
            assert_eq!(alias, alias.to_ascii_lowercase(), "non-lowercase: {alias}");
            assert!(alias.len() <= 40, "alias exceeds stack buffer: {alias}");

            let parsed = TimeZone::parse(alias).unwrap();
            assert_eq!(parsed.name(), label);
            assert_eq!(parsed.dst_rule(), dst);
            if dst != DstRule::None {
                assert!(
                    TimeZone::parse(dst_label).is_ok(),
                    "daylight label must parse: {dst_label}"
                );
            }
            assert!(
                TimeZone::parse(label).is_ok(),
                "standard label must parse: {label}"
            );
            assert_eq!(parsed.offset_minutes(), i32::from(off));

            let upper_parsed = TimeZone::parse(&alias.to_ascii_uppercase()).unwrap();
            assert_eq!(upper_parsed, parsed);

            let (matched, len) = TimeZone::match_city_tz_prefix(alias).unwrap();
            assert_eq!(matched, parsed);
            assert_eq!(len, alias.len());
        }

        // Underscore form for multi-word cities.
        let ny = TimeZone::parse("new_york").unwrap();
        assert_eq!(
            ny,
            TimeZone::with_dst("EST", -300, DstRule::UnitedStates, "EDT").unwrap()
        );
        let la = TimeZone::parse("Los_Angeles").unwrap();
        assert_eq!(
            la,
            TimeZone::with_dst("PST", -480, DstRule::UnitedStates, "PDT").unwrap()
        );
        let ba = TimeZone::parse("America/Argentina/Buenos_Aires").unwrap();
        assert_eq!(ba, TimeZone::new("ART", -180).unwrap());
    }

    #[test]
    fn match_city_tz_prefix_boundaries_and_non_matches() {
        assert_eq!(
            TimeZone::match_city_tz_prefix("Tokyo + 1h"),
            Some((TimeZone::new("JST", 540).unwrap(), 5))
        );
        assert_eq!(
            TimeZone::match_city_tz_prefix("Tokyo+1h"),
            Some((TimeZone::new("JST", 540).unwrap(), 5))
        );
        assert_eq!(
            TimeZone::match_city_tz_prefix("New York in London"),
            Some((
                TimeZone::with_dst("EST", -300, DstRule::UnitedStates, "EDT").unwrap(),
                8
            ))
        );
        assert_eq!(
            TimeZone::match_city_tz_prefix("Europe/London)"),
            Some((
                TimeZone::with_dst("GMT", 0, DstRule::Europe, "BST").unwrap(),
                13
            ))
        );
        assert_eq!(
            TimeZone::match_city_tz_prefix("America/New_York+1h"),
            Some((
                TimeZone::with_dst("EST", -300, DstRule::UnitedStates, "EDT").unwrap(),
                16
            ))
        );
        assert_eq!(
            TimeZone::match_city_tz_prefix("America/Argentina/Buenos_Aires "),
            Some((TimeZone::new("ART", -180).unwrap(), 30))
        );
        // Word boundaries and non-matches.
        assert_eq!(TimeZone::match_city_tz_prefix("Tokyos"), None);
        assert_eq!(TimeZone::match_city_tz_prefix("Tokyo2"), None);
        assert_eq!(TimeZone::match_city_tz_prefix("Tokyó"), None);
        assert_eq!(TimeZone::match_city_tz_prefix("New York2"), None);
        assert_eq!(TimeZone::match_city_tz_prefix("New\nYork"), None);
        assert_eq!(TimeZone::match_city_tz_prefix("America/New_York/x"), None);
        for kw in ["in", "as", "to", "at", "m", "s", "EST", "UTC", ""] {
            assert_eq!(TimeZone::match_city_tz_prefix(kw), None, "kw={kw:?}");
        }
    }

    #[test]
    fn time_from_str_rejects_trailing_garbage() {
        assert!(Time::from_str("10:00 garbage").is_err());
        assert!(Time::from_str("3pm foo").is_err());
        assert_eq!(
            Time::from_str(" 10:30:45 ").unwrap(),
            Time::from_hms(10, 30, 45)
        );
    }

    #[test]
    fn date_from_str_handles_iso_t_and_timezones() {
        let d_utc = Date::from_str("2026-08-07T10:00:00UTC").unwrap();
        assert_eq!(d_utc.time, Time::from_hms(10, 0, 0));
        assert_eq!(d_utc.timezone.as_ref().unwrap().name(), "UTC");

        let d_est = Date::from_str("2026-08-07T10:00:00EST").unwrap();
        assert_eq!(d_est.time, Time::from_hms(10, 0, 0));
        assert_eq!(d_est.timezone.as_ref().unwrap().name(), "EST");

        let d_lower_t = Date::from_str("2026-08-07t10:00:00Z").unwrap();
        assert_eq!(d_lower_t.time, Time::from_hms(10, 0, 0));
        assert_eq!(d_lower_t.timezone.as_ref().unwrap().name(), "Z");

        let d_text = Date::from_str("May 16, 2010").unwrap();
        assert_eq!((d_text.year, d_text.month, d_text.day), (2010, 5, 16));
    }

    #[test]
    fn business_days_consistency_and_extremes() {
        let weekends = [
            WeekendDays::SaturdaySunday,
            WeekendDays::FridaySaturday,
            WeekendDays::ThursdayFriday,
            WeekendDays::SundayOnly,
        ];
        // 2026-08-03 is Monday through 2026-08-09 Sunday.
        for day in 3..=9 {
            let start = Date::new(2026, 8, day);
            for weekend in weekends {
                for n in -15..=15 {
                    let target = start.add_business_days_with(n, weekend);
                    assert_eq!(
                        start.business_days_between_with(&target, weekend),
                        n,
                        "start={start}, n={n}, weekend={weekend:?}, target={target}"
                    );
                }
            }
        }
        // Extreme shifts saturate without panicking.
        let d = Date::new(2026, 8, 7);
        assert_eq!(d.add_business_days(i64::MIN).year, i32::MIN);
        assert_eq!(d.add_business_days(i64::MAX).year, i32::MAX);
    }

    #[test]
    fn date_arithmetic_clamps_without_wrapping_or_panicking() {
        assert_eq!(epoch_days_to_date(i64::MAX), (i32::MAX, 12, 31));
        assert_eq!(epoch_days_to_date(i64::MIN), (i32::MIN, 1, 1));
        assert_eq!(Date::new(i32::MAX, 12, 15).add_months(12).year, i32::MAX);
        assert_eq!(Date::new(i32::MIN, 1, 15).add_months(-12).year, i32::MIN);

        let sec = Value::from_canonical(
            10.0,
            Arc::new(Unit {
                scalar: 1.0,
                offset: 0.0,
                dimensions: Dimensions::TIME,
                display: crate::units::unit::UnitExpr::single("s"),
            }),
        );
        assert!(matches!(
            Date::new(2026, 1, 1).apply_time_value(&sec, i64::MAX),
            Err(AbacusError::InvalidDate(_))
        ));
    }
}
