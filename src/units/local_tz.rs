//! Resolves the system's local UTC offset without external dependencies.
//!
//! On Unix the zone is taken from the `TZ` environment variable (a zone name such as
//! `America/New_York`, an absolute TZif path, or a POSIX rule string such as `EST5EDT,M3.2.0,M11.1.0`),
//! falling back to `/etc/localtime`. The TZif file is parsed once per process (including its POSIX
//! footer rule for instants beyond the last transition), so DST is honoured. When no zone information
//! is available (as on non-Unix targets) the local zone is UTC.

use std::sync::OnceLock;

use crate::units::date::{date_to_epoch_days, days_in_month, is_leap_year};

/// A POSIX TZ transition date rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleDate {
    /// `Jn`: Julian day 1..=365, February 29 is never counted.
    Julian1(u32),
    /// `n`: zero-based day of year 0..=365, February 29 counted in leap years.
    Julian0(u32),
    /// `Mm.w.d`: day `d` (0 = Sunday) of week `w` (1..=5, 5 = last) of month `m`.
    MonthWeekDay(u32, u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    date: RuleDate,
    /// Local wall-clock seconds after midnight at which the transition occurs.
    time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DstRule {
    abbr: String,
    offset: i32,
    start: Rule,
    end: Rule,
}

/// A parsed POSIX TZ rule string (`STDoffset[DST[offset][,start[/time],end[/time]]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PosixTz {
    std_abbr: String,
    /// Seconds east of UTC.
    std_offset: i32,
    dst: Option<DstRule>,
}

#[derive(Debug, Clone)]
struct LocalType {
    offset: i32,
    abbr: String,
}

/// A parsed TZif zone.
#[derive(Debug, Clone)]
pub(crate) struct Tzif {
    transitions: Vec<i64>,
    type_indices: Vec<u8>,
    types: Vec<LocalType>,
    footer: Option<PosixTz>,
}

/// A local time zone description.
#[derive(Debug, Clone)]
pub(crate) enum Zone {
    Tzif(Tzif),
    Posix(PosixTz),
}

fn parse_abbr(s: &str) -> Option<(String, &str)> {
    if let Some(rest) = s.strip_prefix('<') {
        let end = rest.find('>')?;
        return Some((rest[..end].to_string(), &rest[end + 1..]));
    }
    let end = s
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(s.len());
    if end < 3 {
        return None;
    }
    Some((s[..end].to_string(), &s[end..]))
}

/// Parses `[+-]hh[:mm[:ss]]` returning seconds and the remaining input.
fn parse_hms(s: &str) -> Option<(i64, &str)> {
    let (sign, body) = match s.as_bytes().first() {
        Some(b'-') => (-1i64, &s[1..]),
        Some(b'+') => (1i64, &s[1..]),
        _ => (1i64, s),
    };
    let mut rest = body;
    let mut total = 0i64;
    for (i, mult) in [3600i64, 60, 1].into_iter().enumerate() {
        if i > 0 {
            match rest.strip_prefix(':') {
                Some(r) => rest = r,
                None => break,
            }
        }
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        let part = rest[..end].parse::<i64>().ok()?;
        let scaled = part.checked_mul(mult)?;
        total = total.checked_add(scaled)?;
        rest = &rest[end..];
    }
    Some((total.checked_mul(sign)?, rest))
}

fn parse_rule(s: &str) -> Option<(Rule, &str)> {
    let (date, mut rest) = if let Some(r) = s.strip_prefix('M') {
        let mut parts = [0u32; 3];
        let mut cur = r;
        for (i, part) in parts.iter_mut().enumerate() {
            if i > 0 {
                cur = cur.strip_prefix('.')?;
            }
            let end = cur.find(|c: char| !c.is_ascii_digit()).unwrap_or(cur.len());
            *part = cur[..end].parse().ok()?;
            cur = &cur[end..];
        }
        if !(1..=12).contains(&parts[0]) || !(1..=5).contains(&parts[1]) || parts[2] > 6 {
            return None;
        }
        (RuleDate::MonthWeekDay(parts[0], parts[1], parts[2]), cur)
    } else if let Some(r) = s.strip_prefix('J') {
        let end = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
        let n: u32 = r[..end].parse().ok()?;
        if !(1..=365).contains(&n) {
            return None;
        }
        (RuleDate::Julian1(n), &r[end..])
    } else {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let n: u32 = s[..end].parse().ok()?;
        if n > 365 {
            return None;
        }
        (RuleDate::Julian0(n), &s[end..])
    };
    let mut time = 7200;
    if let Some(r) = rest.strip_prefix('/') {
        let (t, r2) = parse_hms(r)?;
        time = t;
        rest = r2;
    }
    Some((Rule { date, time }, rest))
}

impl PosixTz {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let (std_abbr, rest) = parse_abbr(s)?;
        let (std_west, rest) = parse_hms(rest)?;
        let std_offset = std_west.checked_neg().and_then(|v| i32::try_from(v).ok())?;
        if rest.is_empty() {
            return Some(Self {
                std_abbr,
                std_offset,
                dst: None,
            });
        }
        let (dst_abbr, mut rest) = parse_abbr(rest)?;
        let dst_offset = if !rest.is_empty() && !rest.starts_with(',') {
            let (west, r) = parse_hms(rest)?;
            rest = r;
            west.checked_neg().and_then(|v| i32::try_from(v).ok())?
        } else {
            std_offset.checked_add(3600)?
        };
        let (start, end) = if let Some(r) = rest.strip_prefix(',') {
            let (start, r) = parse_rule(r)?;
            let r = r.strip_prefix(',')?;
            let (end, r) = parse_rule(r)?;
            if !r.is_empty() {
                return None;
            }
            (start, end)
        } else if rest.is_empty() {
            // POSIX default when rules are omitted: US rules.
            (
                Rule {
                    date: RuleDate::MonthWeekDay(3, 2, 0),
                    time: 7200,
                },
                Rule {
                    date: RuleDate::MonthWeekDay(11, 1, 0),
                    time: 7200,
                },
            )
        } else {
            return None;
        };
        Some(Self {
            std_abbr,
            std_offset,
            dst: Some(DstRule {
                abbr: dst_abbr,
                offset: dst_offset,
                start,
                end,
            }),
        })
    }

    /// Epoch day (UTC calendar) on which a rule falls in `year`.
    fn rule_epoch_day(year: i32, date: RuleDate) -> i64 {
        let jan1 = date_to_epoch_days(year, 1, 1);
        match date {
            RuleDate::Julian1(n) => {
                let n = i64::from(n) - 1;
                if is_leap_year(year) && n >= 59 {
                    jan1 + n + 1
                } else {
                    jan1 + n
                }
            }
            RuleDate::Julian0(n) => jan1 + i64::from(n),
            RuleDate::MonthWeekDay(m, w, d) => {
                let first = date_to_epoch_days(year, m, 1);
                // 1970-01-01 was a Thursday (4 when Sunday = 0).
                let first_dow = (first + 4).rem_euclid(7);
                let mut day = 1 + (i64::from(d) - first_dow).rem_euclid(7) + (i64::from(w) - 1) * 7;
                let dim = i64::from(days_in_month(year, m));
                while day > dim {
                    day -= 7;
                }
                first + day - 1
            }
        }
    }

    /// The offset (seconds east of UTC) and abbreviation in effect at UTC instant `t`, in seconds.
    pub(crate) fn offset_at(&self, t: i64) -> (i32, &str) {
        let Some(dst) = &self.dst else {
            return (self.std_offset, &self.std_abbr);
        };
        let local = t.saturating_add(i64::from(self.std_offset));
        let year = crate::units::date::epoch_days_to_date(local.div_euclid(86_400)).0;
        let transition = |y: i32, rule: Rule, offset: i32| -> i64 {
            Self::rule_epoch_day(y, rule.date)
                .saturating_mul(86_400)
                .saturating_add(rule.time)
                .saturating_sub(i64::from(offset))
        };
        let bounds = |y: i32| {
            (
                transition(y, dst.start, self.std_offset),
                transition(y, dst.end, dst.offset),
            )
        };
        let (start, end) = bounds(year);
        let in_dst = if start <= end {
            if t >= start && t < end {
                true
            } else {
                let adj = if t < start {
                    year.saturating_sub(1)
                } else {
                    year.saturating_add(1)
                };
                let (s, e) = bounds(adj);
                t >= s && t < e
            }
        } else if t >= end && t < start {
            false
        } else {
            let adj = if t < end {
                year.saturating_sub(1)
            } else {
                year.saturating_add(1)
            };
            let (s, e) = bounds(adj);
            !(t >= e && t < s)
        };
        if in_dst {
            (dst.offset, &dst.abbr)
        } else {
            (self.std_offset, &self.std_abbr)
        }
    }
}

fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_be_bytes(b.get(at..end)?.try_into().ok()?))
}

impl Tzif {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 44 || &bytes[..4] != b"TZif" {
            return None;
        }
        let version = bytes[4];
        let counts = |base: usize| -> Option<[usize; 6]> {
            let mut c = [0usize; 6];
            for (i, v) in c.iter_mut().enumerate() {
                let offset = base.checked_add(20)?.checked_add(i * 4)?;
                *v = usize::try_from(be_u32(bytes, offset)?).ok()?;
            }
            Some(c)
        };
        let [isut, isstd, leap, timecnt, typecnt, charcnt] = counts(0)?;
        let v1_len = timecnt
            .checked_mul(5)?
            .checked_add(typecnt.checked_mul(6)?)?
            .checked_add(charcnt)?
            .checked_add(leap.checked_mul(8)?)?
            .checked_add(isstd)?
            .checked_add(isut)?;

        let (base, time_size) = if version >= b'2' {
            let base = 44usize.checked_add(v1_len)?;
            let hdr_end = base.checked_add(44)?;
            if hdr_end > bytes.len() || &bytes[base..base + 4] != b"TZif" {
                return None;
            }
            (base, 8usize)
        } else {
            (0, 4usize)
        };
        let [isut, isstd, leap, timecnt, typecnt, charcnt] = counts(base)?;
        let data_start = base.checked_add(44)?;
        let times_bytes = timecnt.checked_mul(time_size)?;
        let ttinfo_bytes = typecnt.checked_mul(6)?;
        let leap_bytes = leap.checked_mul(time_size + 4)?;

        let p_type_indices = data_start.checked_add(times_bytes)?;
        let p_ttinfo = p_type_indices.checked_add(timecnt)?;
        let p_chars = p_ttinfo.checked_add(ttinfo_bytes)?;
        let p_after_chars = p_chars.checked_add(charcnt)?;
        let p_footer = p_after_chars
            .checked_add(leap_bytes)?
            .checked_add(isstd)?
            .checked_add(isut)?;

        if p_footer > bytes.len() || typecnt == 0 {
            return None;
        }

        let mut transitions = Vec::with_capacity(timecnt);
        for chunk in bytes[data_start..p_type_indices].chunks_exact(time_size) {
            let t = if time_size == 8 {
                i64::from_be_bytes(chunk.try_into().ok()?)
            } else {
                i64::from(i32::from_be_bytes(chunk.try_into().ok()?))
            };
            transitions.push(t);
        }
        let type_indices = bytes[p_type_indices..p_ttinfo].to_vec();
        let ttinfo = &bytes[p_ttinfo..p_chars];
        let chars = &bytes[p_chars..p_after_chars];

        let mut types = Vec::with_capacity(typecnt);
        for rec in ttinfo.chunks_exact(6) {
            let offset = i32::from_be_bytes(rec[..4].try_into().ok()?);
            let idx = rec[5] as usize;
            let abbr_bytes = chars.get(idx..)?;
            let end = abbr_bytes
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(abbr_bytes.len());
            let abbr = String::from_utf8_lossy(&abbr_bytes[..end]).into_owned();
            types.push(LocalType { offset, abbr });
        }
        if types.is_empty() || type_indices.iter().any(|&i| i as usize >= types.len()) {
            return None;
        }

        let footer = if version >= b'2' {
            bytes.get(p_footer..).and_then(|rest| {
                let rest = rest.strip_prefix(b"\n")?;
                let end = rest.iter().position(|&b| b == b'\n')?;
                let s = std::str::from_utf8(&rest[..end]).ok()?;
                PosixTz::parse(s)
            })
        } else {
            None
        };

        Some(Self {
            transitions,
            type_indices,
            types,
            footer,
        })
    }

    pub(crate) fn offset_at(&self, t: i64) -> (i32, &str) {
        let idx = self.transitions.partition_point(|&tr| tr <= t);
        if idx == self.transitions.len()
            && let Some(footer) = &self.footer
        {
            return footer.offset_at(t);
        }
        if idx == 0 {
            let ty = &self.types[0];
            return (ty.offset, &ty.abbr);
        }
        let ty = &self.types[self.type_indices[idx - 1] as usize];
        (ty.offset, &ty.abbr)
    }
}

impl Zone {
    pub(crate) fn offset_at(&self, t: i64) -> (i32, &str) {
        match self {
            Self::Tzif(z) => z.offset_at(t),
            Self::Posix(z) => z.offset_at(t),
        }
    }

    fn offset_minutes_at_utc_ms(&self, utc_ms: i64) -> i32 {
        self.offset_at(utc_ms.div_euclid(1000)).0 / 60
    }

    fn wall_ms_to_utc_ms(&self, wall_ms: i64) -> i64 {
        let first = self.offset_minutes_at_utc_ms(wall_ms);
        let guess = wall_ms.saturating_sub(i64::from(first).saturating_mul(60_000));
        let second = self.offset_minutes_at_utc_ms(guess);
        if second == first {
            return guess;
        }
        let candidate = wall_ms.saturating_sub(i64::from(second).saturating_mul(60_000));
        if self.offset_minutes_at_utc_ms(candidate) == second {
            candidate
        } else {
            // `wall_ms` falls in a spring-forward gap; shift forward by the gap
            // (subtracting the smaller offset) so wall-clock ordering stays monotonic.
            guess.max(candidate)
        }
    }
}

#[cfg(unix)]
fn load_system_zone() -> Option<Zone> {
    let read_tzif = |path: &str| {
        std::fs::read(path)
            .ok()
            .and_then(|b| Tzif::parse(&b))
            .map(Zone::Tzif)
    };
    match std::env::var("TZ") {
        // Per POSIX, an explicitly empty `TZ=""` selects UTC rather than `/etc/localtime`.
        Ok(tz) if tz.is_empty() => None,
        Ok(tz) => {
            let name = tz.strip_prefix(':').unwrap_or(&tz);
            if name.is_empty() {
                return read_tzif("/etc/localtime");
            }
            if name.starts_with('/') {
                return read_tzif(name);
            }
            for dir in [
                "/usr/share/zoneinfo",
                "/var/db/timezone/zoneinfo",
                "/usr/lib/zoneinfo",
            ] {
                if !name.contains("..")
                    && let Some(z) = read_tzif(&format!("{dir}/{name}"))
                {
                    return Some(z);
                }
            }
            PosixTz::parse(name).map(Zone::Posix)
        }
        Err(std::env::VarError::NotPresent) => read_tzif("/etc/localtime"),
        Err(std::env::VarError::NotUnicode(_)) => None,
    }
}

#[cfg(not(unix))]
fn load_system_zone() -> Option<Zone> {
    None
}

fn system_zone() -> Option<&'static Zone> {
    static ZONE: OnceLock<Option<Zone>> = OnceLock::new();
    ZONE.get_or_init(load_system_zone).as_ref()
}

/// The local UTC offset (minutes east) and zone abbreviation in effect at a UTC instant in ms.
pub(crate) fn local_offset_at_utc_ms(utc_ms: i64) -> (i32, String) {
    match system_zone() {
        Some(zone) => {
            let (secs, abbr) = zone.offset_at(utc_ms.div_euclid(1000));
            (secs / 60, abbr.to_string())
        }
        None => (0, "UTC".to_string()),
    }
}

/// The local UTC offset in minutes at a UTC instant in ms.
pub(crate) fn local_offset_minutes_at_utc_ms(utc_ms: i64) -> i32 {
    system_zone().map_or(0, |zone| zone.offset_minutes_at_utc_ms(utc_ms))
}

/// Converts a local wall-clock time (expressed as milliseconds since the epoch as if it were UTC)
/// into a UTC instant using the system zone.
pub(crate) fn local_wall_ms_to_utc_ms(wall_ms: i64) -> i64 {
    system_zone().map_or(wall_ms, |zone| zone.wall_ms_to_utc_ms(wall_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: i64) -> i64 {
        date_to_epoch_days(y, m, d) * 86_400 + h * 3600
    }

    #[test]
    fn posix_us_rules() {
        let z = PosixTz::parse("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(z.offset_at(utc(2026, 1, 15, 12)), (-18_000, "EST"));
        assert_eq!(z.offset_at(utc(2026, 7, 1, 12)), (-14_400, "EDT"));
        // 2026-03-08 02:00 EST == 07:00 UTC
        assert_eq!(z.offset_at(utc(2026, 3, 8, 7) - 1).0, -18_000);
        assert_eq!(z.offset_at(utc(2026, 3, 8, 7)).0, -14_400);
        // 2026-11-01 02:00 EDT == 06:00 UTC
        assert_eq!(z.offset_at(utc(2026, 11, 1, 6) - 1).0, -14_400);
        assert_eq!(z.offset_at(utc(2026, 11, 1, 6)).0, -18_000);
    }

    #[test]
    fn posix_southern_hemisphere_and_fixed() {
        let z = PosixTz::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!(z.offset_at(utc(2026, 1, 15, 0)), (39_600, "AEDT"));
        assert_eq!(z.offset_at(utc(2026, 7, 15, 0)), (36_000, "AEST"));
        let jst = PosixTz::parse("JST-9").unwrap();
        assert_eq!(jst.offset_at(0), (32_400, "JST"));
        let ist = PosixTz::parse("<+0530>-5:30").unwrap();
        assert_eq!(ist.offset_at(0).0, 19_800);
        assert!(PosixTz::parse("").is_none());
        assert!(PosixTz::parse("X1").is_none());
    }

    #[test]
    fn parses_system_tzif_when_present() {
        for path in [
            "/usr/share/zoneinfo/America/New_York",
            "/var/db/timezone/zoneinfo/America/New_York",
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                let z = Tzif::parse(&bytes).expect("valid tzif");
                assert_eq!(z.offset_at(utc(2026, 1, 15, 12)).0, -18_000);
                assert_eq!(z.offset_at(utc(2026, 7, 1, 12)).0, -14_400);
                assert_eq!(z.offset_at(utc(2090, 7, 1, 12)).0, -14_400);
                assert_eq!(z.offset_at(utc(1950, 1, 1, 12)).0, -18_000);
                return;
            }
        }
    }

    #[test]
    fn rejects_garbage_tzif() {
        assert!(Tzif::parse(b"not a tzif file at all, definitely not one").is_none());
        assert!(Tzif::parse(b"TZif").is_none());
    }

    #[test]
    fn rejects_overflow_and_oom_tzif() {
        // Header claiming 0xFFFF_FFFF transitions must fail validation before allocating.
        let mut oom = vec![0u8; 44];
        oom[..4].copy_from_slice(b"TZif");
        oom[32..36].copy_from_slice(&u32::MAX.to_be_bytes()); // timecnt
        oom[36..40].copy_from_slice(&1u32.to_be_bytes()); // typecnt
        assert!(Tzif::parse(&oom).is_none());

        // v2 header pointing to non-TZif second header must be rejected.
        let mut bad_v2 = vec![0u8; 96];
        bad_v2[..5].copy_from_slice(b"TZif2");
        bad_v2[44..48].copy_from_slice(b"NOPE");
        assert!(Tzif::parse(&bad_v2).is_none());
    }

    #[test]
    fn rejects_overflow_posix_tz() {
        assert!(PosixTz::parse("EST9999999999999999").is_none());
        assert!(PosixTz::parse("EST-2147483647EDT").is_none());
        assert!(PosixTz::parse("EST-596523:14:07EDT").is_none());
    }

    #[test]
    fn tzif_empty_transitions_uses_footer() {
        let mut bytes = Vec::new();
        for _ in 0..2 {
            let mut hdr = [0u8; 44];
            hdr[..5].copy_from_slice(b"TZif2");
            hdr[36..40].copy_from_slice(&1u32.to_be_bytes()); // typecnt = 1
            hdr[40..44].copy_from_slice(&4u32.to_be_bytes()); // charcnt = 4
            bytes.extend_from_slice(&hdr);
            bytes.extend_from_slice(&[0u8; 6]); // 1 ttinfo: offset 0, std, abbr 0
            bytes.extend_from_slice(b"UTC\0");
        }
        bytes.extend_from_slice(b"\nEST5EDT,M3.2.0,M11.1.0\n");

        let z = Tzif::parse(&bytes).expect("valid tzif with footer");
        assert_eq!(z.offset_at(utc(2026, 7, 1, 12)), (-14_400, "EDT"));
        assert_eq!(z.offset_at(utc(2026, 1, 15, 12)), (-18_000, "EST"));
    }

    #[test]
    fn posix_year_boundary_and_extreme_instants() {
        // Rule ending on Jan 1 00:00 EDT (= Dec 31 23:00 EST).
        let z = PosixTz::parse("EST5EDT,M3.2.0/2,J1/0").unwrap();
        assert_eq!(z.offset_at(utc(2027, 1, 1, 3)), (-14_400, "EDT"));
        assert_eq!(z.offset_at(utc(2027, 1, 1, 4)), (-18_000, "EST"));
        assert_eq!(z.offset_at(utc(2027, 1, 1, 4) + 1800), (-18_000, "EST"));

        // Extreme timestamps must not panic.
        let _ = z.offset_at(i64::MIN);
        let _ = z.offset_at(i64::MAX);
    }

    #[test]
    fn wall_ms_spring_forward_gap_stays_monotonic() {
        let wall_ms = |y: i32, m: u32, d: u32, h: i64, min: i64| {
            (date_to_epoch_days(y, m, d) * 86_400 + h * 3600 + min * 60) * 1000
        };
        let ny = Zone::Posix(PosixTz::parse("EST5EDT,M3.2.0,M11.1.0").unwrap());
        let ny_0145 = ny.wall_ms_to_utc_ms(wall_ms(2026, 3, 8, 1, 45));
        let ny_0230 = ny.wall_ms_to_utc_ms(wall_ms(2026, 3, 8, 2, 30));
        let ny_0330 = ny.wall_ms_to_utc_ms(wall_ms(2026, 3, 8, 3, 30));
        assert!(ny_0145 < ny_0230 && ny_0230 <= ny_0330);

        let syd = Zone::Posix(PosixTz::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap());
        let syd_0145 = syd.wall_ms_to_utc_ms(wall_ms(2026, 10, 4, 1, 45));
        let syd_0230 = syd.wall_ms_to_utc_ms(wall_ms(2026, 10, 4, 2, 30));
        let syd_0330 = syd.wall_ms_to_utc_ms(wall_ms(2026, 10, 4, 3, 30));
        assert!(syd_0145 < syd_0230 && syd_0230 <= syd_0330);
    }
}
