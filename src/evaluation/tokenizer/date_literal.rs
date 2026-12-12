use std::cell::OnceCell;

use crate::AbacusError;
use crate::units::date::{
    Date, DayOfWeek, FLAG_EXPLICIT_MERIDIEM, FLAG_HAS_TIME, FLAG_TIME_ONLY, Time, TimeZone,
    days_in_month,
};

/// Whether the start of `rest` continues an identifier (alphanumeric or `_`, including Unicode
/// letters/digits so `"maý"` does not match `"may"` and `"today_sales"` does not match `"today"`).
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

/// The length of `word` if `haystack` starts with it (case-insensitively) followed by a
/// word boundary (not an alphanumeric character or `_`).
#[inline]
pub(crate) fn strip_word_prefix(haystack: &str, word: &str) -> Option<usize> {
    let len = word.len();
    if haystack.len() >= len
        && haystack.as_bytes()[..len].eq_ignore_ascii_case(word.as_bytes())
        && !continues_word(&haystack[len..])
    {
        Some(len)
    } else {
        None
    }
}

/// First words that can begin a textual date phrase (sorted, lowercase). A cheap pre-filter, so
/// ordinary identifiers skip the date-phrase parsers entirely.
const DATE_PHRASE_FIRST_WORDS: &[&str] = &[
    "1st",
    "2nd",
    "3rd",
    "4th",
    "5th",
    "apr",
    "april",
    "aug",
    "august",
    "beginning",
    #[cfg(feature = "events")]
    "black",
    #[cfg(feature = "events")]
    "boxing",
    #[cfg(feature = "events")]
    "christmas",
    #[cfg(feature = "events")]
    "cyber",
    "dec",
    "december",
    #[cfg(feature = "events")]
    "easter",
    "end",
    "feb",
    "february",
    "fifth",
    "first",
    "fourth",
    "fri",
    "friday",
    #[cfg(feature = "events")]
    "halloween",
    #[cfg(feature = "events")]
    "independence",
    "jan",
    "january",
    "jul",
    "july",
    "jun",
    "june",
    #[cfg(feature = "events")]
    "juneteenth",
    #[cfg(feature = "events")]
    "labor",
    #[cfg(feature = "events")]
    "labour",
    "last",
    "mar",
    "march",
    #[cfg(feature = "events")]
    "martin",
    "may",
    #[cfg(feature = "events")]
    "memorial",
    #[cfg(feature = "events")]
    "mlk",
    "mon",
    "monday",
    #[cfg(feature = "events")]
    "new",
    "next",
    "nov",
    "november",
    "now",
    "oct",
    "october",
    "past",
    #[cfg(feature = "events")]
    "president",
    #[cfg(feature = "events")]
    "presidents",
    "previous",
    "quarter",
    #[cfg(feature = "events")]
    "remembrance",
    "sat",
    "saturday",
    "second",
    "sep",
    "sept",
    "september",
    #[cfg(feature = "events")]
    "st",
    "start",
    "sun",
    "sunday",
    "tdy",
    #[cfg(feature = "events")]
    "thanksgiving",
    "third",
    "this",
    "thu",
    "thurs",
    "thursday",
    "tmr",
    "today",
    "tomorrow",
    "tue",
    "tues",
    "tuesday",
    #[cfg(feature = "events")]
    "valentine",
    #[cfg(feature = "events")]
    "valentines",
    #[cfg(feature = "events")]
    "veterans",
    "wed",
    "wednesday",
    #[cfg(feature = "events")]
    "xmas",
    "yesterday",
];

/// For each ASCII first byte, a bitmask of the word lengths (bit `n` = length `n`) that occur in
/// [`DATE_PHRASE_FIRST_WORDS`], computed at compile time.
const FIRST_WORD_SHAPES: [u16; 128] = {
    let mut shapes = [0u16; 128];
    let mut i = 0;
    while i < DATE_PHRASE_FIRST_WORDS.len() {
        let b = DATE_PHRASE_FIRST_WORDS[i].as_bytes();
        shapes[b[0] as usize] |= 1 << b.len();
        i += 1;
    }
    shapes
};

/// Whether the word at the start of `s` can begin a textual date phrase.
pub(crate) fn could_start_date_phrase(s: &str) -> bool {
    let bytes = s.as_bytes();
    let len = bytes
        .iter()
        .position(|&b| !(b.is_ascii_alphanumeric() || b == b'_'))
        .unwrap_or(bytes.len());
    if len == 0 || len > 12 || continues_word(&s[len..]) {
        return false;
    }
    // Exact pre-filter: most identifiers (`m`, `km`, `sqrt`) have a first letter / length pair
    // that no phrase word has, so they are rejected without any string comparison.
    let first = bytes[0].to_ascii_lowercase();
    if !FIRST_WORD_SHAPES
        .get(usize::from(first))
        .is_some_and(|lens| lens & (1 << len) != 0)
    {
        return false;
    }
    let mut buf = [0u8; 12];
    for (dst, src) in buf.iter_mut().zip(&bytes[..len]) {
        *dst = src.to_ascii_lowercase();
    }
    let Ok(word) = std::str::from_utf8(&buf[..len]) else {
        return false;
    };
    if DATE_PHRASE_FIRST_WORDS.binary_search(&word).is_err() {
        return false;
    }
    // `"second"` (unit) and `"st"` (stone) only begin multi-word date phrases (`second monday of`,
    // `st patricks day`), so skip them when not followed by whitespace + an alphabetic word.
    if matches!(word, "second" | "st") {
        let rest = &s[len..];
        let trimmed = rest.trim_start();
        if trimmed.len() == rest.len()
            || !trimmed
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
        {
            return false;
        }
    }
    true
}

pub(crate) fn parse_weekday(s: &str) -> Option<(DayOfWeek, usize)> {
    let mut buf = [0u8; 9];
    let word = lowercase_leading_word(s, &mut buf)?;
    let dow = match word {
        "monday" | "mon" => DayOfWeek::Monday,
        "tuesday" | "tues" | "tue" => DayOfWeek::Tuesday,
        "wednesday" | "wed" => DayOfWeek::Wednesday,
        "thursday" | "thurs" | "thu" => DayOfWeek::Thursday,
        "friday" | "fri" => DayOfWeek::Friday,
        "saturday" | "sat" => DayOfWeek::Saturday,
        "sunday" | "sun" => DayOfWeek::Sunday,
        _ => return None,
    };
    Some((dow, word.len()))
}

pub(crate) enum RelUnit {
    Week,
    Month,
    Year,
}

pub(crate) fn parse_rel_unit(s: &str) -> Option<(RelUnit, usize)> {
    let mut buf = [0u8; 6];
    let word = lowercase_leading_word(s, &mut buf)?;
    let u = match word {
        "week" | "weeks" => RelUnit::Week,
        "month" | "months" => RelUnit::Month,
        "year" | "years" => RelUnit::Year,
        _ => return None,
    };
    Some((u, word.len()))
}

#[derive(Clone, Copy)]
pub(crate) enum RelModifier {
    Last,
    Next,
    This,
}

pub(crate) fn parse_rel_modifier(s: &str) -> Option<(RelModifier, usize)> {
    let mut buf = [0u8; 8];
    let word = lowercase_leading_word(s, &mut buf)?;
    let m = match word {
        "previous" | "last" | "past" => RelModifier::Last,
        "next" => RelModifier::Next,
        "this" => RelModifier::This,
        _ => return None,
    };
    Some((m, word.len()))
}

pub(crate) fn parse_ordinal(s: &str) -> Option<(i8, usize)> {
    let mut buf = [0u8; 6];
    let word = lowercase_leading_word(s, &mut buf)?;
    let val = match word {
        "first" | "1st" => 1,
        "second" | "2nd" => 2,
        "third" | "3rd" => 3,
        "fourth" | "4th" => 4,
        "fifth" | "5th" => 5,
        "last" => -1,
        _ => return None,
    };
    Some((val, word.len()))
}

pub(crate) fn parse_month(s: &str) -> Option<(u32, usize)> {
    // A month name followed by a word boundary is exactly the whole leading alphanumeric run,
    // so one lowercase comparison replaces trying every name as a prefix.
    let mut buf = [0u8; 9];
    let word = lowercase_leading_word(s, &mut buf)?;
    let month = match word {
        "january" | "jan" => 1,
        "february" | "feb" => 2,
        "march" | "mar" => 3,
        "april" | "apr" => 4,
        "may" => 5,
        "june" | "jun" => 6,
        "july" | "jul" => 7,
        "august" | "aug" => 8,
        "september" | "sept" | "sep" => 9,
        "october" | "oct" => 10,
        "november" | "nov" => 11,
        "december" | "dec" => 12,
        _ => return None,
    };
    Some((month, word.len()))
}

/// ASCII-lowercases the leading identifier run (`[A-Za-z0-9_]`) of `s` into `buf`, returning it
/// if it is non-empty, fits, and is followed by a word boundary.
fn lowercase_leading_word<'b>(s: &str, buf: &'b mut [u8]) -> Option<&'b str> {
    let bytes = s.as_bytes();
    let len = bytes
        .iter()
        .position(|&b| !(b.is_ascii_alphanumeric() || b == b'_'))
        .unwrap_or(bytes.len());
    if len == 0 || len > buf.len() || continues_word(&s[len..]) {
        return None;
    }
    for (dst, src) in buf.iter_mut().zip(&bytes[..len]) {
        *dst = src.to_ascii_lowercase();
    }
    std::str::from_utf8(&buf[..len]).ok()
}

/// Parses an optional four-digit year preceded by whitespace (or directly after a comma when
/// `allow_no_ws` is true, e.g. `May 16,2026`). Shorter digit runs and digits starting a time
/// (`10:00`) are not years.
fn parse_optional_year_ext(s: &str, allow_no_ws: bool) -> Option<(i32, usize)> {
    let s_trim = s.trim_start();
    let ws_len = s.len() - s_trim.len();
    if ws_len == 0 && !allow_no_ws {
        return None;
    }
    let end = s_trim
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s_trim.len());
    if end == 4 {
        let next_char = s_trim[end..].chars().next();
        if next_char.is_none_or(|nc| !nc.is_alphanumeric() && nc != '_' && nc != ':')
            && let Ok(y) = s_trim[..end].parse::<i32>()
        {
            return Some((y, ws_len + end));
        }
    }
    None
}

pub(crate) fn parse_optional_year(s: &str) -> Option<(i32, usize)> {
    parse_optional_year_ext(s, false)
}

/// Lazily resolves the reference "now" date only when a clock-dependent pattern matches.
struct LazyRefDate<'d> {
    opts: DateLexOptions<'d>,
    fallback: OnceCell<Date>,
}

impl<'d> LazyRefDate<'d> {
    fn new(opts: DateLexOptions<'d>) -> Self {
        Self {
            opts,
            fallback: OnceCell::new(),
        }
    }

    fn get(&self) -> &Date {
        if let Some(a) = self.opts.anchor {
            a
        } else if let Some((cell, tz)) = self.opts.lazy_now {
            cell.get_or_init(|| Date::reference_now(None, tz))
        } else {
            self.fallback.get_or_init(Date::now)
        }
    }

    /// The configured default timezone, without reading the wall clock.
    fn default_timezone(&self) -> Option<&TimeZone> {
        if let Some(a) = self.opts.anchor {
            a.timezone.as_ref()
        } else if let Some((_, tz)) = self.opts.lazy_now {
            tz
        } else {
            None
        }
    }
}

/// Parses a day-of-month number with an optional ordinal suffix (`16`, `16th`, `1st`, `22nd`).
fn parse_day_number(s: &str) -> Option<(u32, usize)> {
    let d_end = s
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s.len());
    if !(1..=2).contains(&d_end) {
        return None;
    }
    let day = s[..d_end].parse::<u32>().ok()?;
    let rest = &s[d_end..];
    for suffix in ["st", "nd", "rd", "th"] {
        if let Some(len) = strip_word_prefix(rest, suffix) {
            return Some((day, d_end + len));
        }
    }
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
    {
        return None;
    }
    Some((day, d_end))
}

/// The year in which an annually recurring event falls next (on or after the reference calendar
/// date) when no year is given.
#[cfg(feature = "events")]
fn next_occurrence_year(ref_date: &Date, this_year: &Date) -> i32 {
    if this_year.to_epoch_days() < ref_date.to_epoch_days() {
        ref_date.year.saturating_add(1)
    } else {
        ref_date.year
    }
}

#[cfg(feature = "events")]
fn try_parse_nth_weekday_of_month(
    s: &str,
    ref_date: &LazyRefDate<'_>,
) -> Result<Option<(Date, usize)>, AbacusError> {
    let Some((n, ord_len)) = parse_ordinal(s) else {
        return Ok(None);
    };
    let rest1 = s[ord_len..].trim_start();
    let ws1 = s[ord_len..].len() - rest1.len();
    if ws1 == 0 {
        return Ok(None);
    }
    let Some((dow, dow_len)) = parse_weekday(rest1) else {
        return Ok(None);
    };
    let rest2 = rest1[dow_len..].trim_start();
    let ws2 = rest1[dow_len..].len() - rest2.len();
    if ws2 == 0 {
        return Ok(None);
    }
    let conn = strip_word_prefix(rest2, "of").or_else(|| strip_word_prefix(rest2, "in"));
    let Some(len) = conn else {
        return Ok(None);
    };
    let rest3 = rest2[len..].trim_start();
    let conn_len = len + (rest2[len..].len() - rest3.len());
    let Some((month, month_len)) = parse_month(rest3) else {
        return Ok(None);
    };
    let rest4 = &rest3[month_len..];

    let (year, year_len) = if let Some((y, y_len)) = parse_optional_year(rest4) {
        (y, y_len)
    } else {
        let rd = ref_date.get();
        // Pick this year's occurrence unless it has already passed (a nonexistent occurrence this
        // year is checked again for the chosen year below).
        let year = crate::units::events::nth_weekday_of_month(rd.year, month, dow, n)
            .map_or(rd.year, |d| next_occurrence_year(rd, &d));
        (year, 0)
    };

    let date = crate::units::events::nth_weekday_of_month(year, month, dow, n)?;
    let total_len = ord_len + ws1 + dow_len + ws2 + conn_len + month_len + year_len;
    Ok(Some((date, total_len)))
}

fn quarter_of(date: &Date) -> u32 {
    match date.month {
        1..=3 => 1,
        4..=6 => 2,
        7..=9 => 3,
        _ => 4,
    }
}

fn quarter_start_date(quarter: u32, year: i32) -> Date {
    match quarter {
        1 => Date::new(year, 1, 1),
        2 => Date::new(year, 4, 1),
        3 => Date::new(year, 7, 1),
        _ => Date::new(year, 10, 1),
    }
}

fn quarter_end_date(quarter: u32, year: i32) -> Date {
    match quarter {
        1 => Date::new(year, 3, 31),
        2 => Date::new(year, 6, 30),
        3 => Date::new(year, 9, 30),
        _ => Date::new(year, 12, 31),
    }
}

fn end_of_next_month(ref_date: &Date) -> Date {
    let (year, month) = if ref_date.month == 12 {
        (ref_date.year.saturating_add(1), 1)
    } else {
        (ref_date.year, ref_date.month.saturating_add(1))
    };
    Date::new(year, month, days_in_month(year, month))
}

fn try_parse_period_boundary(s: &str, ref_date: &LazyRefDate<'_>) -> Option<(Date, usize)> {
    if let Some(len) = strip_word_prefix(s, "quarter end") {
        let rd = ref_date.get();
        return Some((quarter_end_date(quarter_of(rd), rd.year), len));
    }

    let is_end = if let Some(len) = strip_word_prefix(s, "end of") {
        Some((true, len))
    } else if let Some(len) = strip_word_prefix(s, "start of") {
        Some((false, len))
    } else {
        strip_word_prefix(s, "beginning of").map(|len| (false, len))
    };

    if let Some((is_end, prefix_len)) = is_end {
        let mut rest = s[prefix_len..].trim_start();
        let ws_after_prefix = s[prefix_len..].len() - rest.len();
        if ws_after_prefix == 0 {
            return None;
        }

        let mut article_len = 0;
        for art in ["the", "this", "current"] {
            if let Some(len) = strip_word_prefix(rest, art) {
                let after = rest[len..].trim_start();
                article_len = rest.len() - after.len();
                rest = after;
                break;
            }
        }

        if let Some(len) = strip_word_prefix(rest, "next quarter") {
            let rd = ref_date.get();
            let total = prefix_len + ws_after_prefix + article_len + len;
            let q = quarter_of(rd);
            let (next_q, next_year) = if q == 4 {
                (1, rd.year.saturating_add(1))
            } else {
                (q + 1, rd.year)
            };
            let date = if is_end {
                quarter_end_date(next_q, next_year)
            } else {
                quarter_start_date(next_q, next_year)
            };
            return Some((date, total));
        }

        if let Some(len) = strip_word_prefix(rest, "quarter") {
            let rd = ref_date.get();
            let after_q = &rest[len..];
            let (year, year_len) = if let Some((y, y_len)) = parse_optional_year(after_q) {
                (y, y_len)
            } else {
                (rd.year, 0)
            };
            let q = quarter_of(rd);
            let date = if is_end {
                quarter_end_date(q, year)
            } else {
                quarter_start_date(q, year)
            };
            let total = prefix_len + ws_after_prefix + article_len + len + year_len;
            return Some((date, total));
        }

        for (q_name, q_num) in [("q1", 1), ("q2", 2), ("q3", 3), ("q4", 4)] {
            if let Some(len) = strip_word_prefix(rest, q_name) {
                let after_q = &rest[len..];
                let (year, year_len) = if let Some((y, y_len)) = parse_optional_year(after_q) {
                    (y, y_len)
                } else {
                    (ref_date.get().year, 0)
                };
                let date = if is_end {
                    quarter_end_date(q_num, year)
                } else {
                    quarter_start_date(q_num, year)
                };
                let total = prefix_len + ws_after_prefix + article_len + len + year_len;
                return Some((date, total));
            }
        }

        if let Some(len) = strip_word_prefix(rest, "next month") {
            let rd = ref_date.get();
            let total = prefix_len + ws_after_prefix + article_len + len;
            let date = if is_end {
                end_of_next_month(rd)
            } else {
                Date::new(rd.year, rd.month, 1).add_months(1)
            };
            return Some((date, total));
        }

        if let Some(len) = strip_word_prefix(rest, "month") {
            let rd = ref_date.get();
            let total = prefix_len + ws_after_prefix + article_len + len;
            let date = if is_end {
                Date::new(rd.year, rd.month, days_in_month(rd.year, rd.month))
            } else {
                Date::new(rd.year, rd.month, 1)
            };
            return Some((date, total));
        }

        if let Some(len) = strip_word_prefix(rest, "next year") {
            let rd = ref_date.get();
            let total = prefix_len + ws_after_prefix + article_len + len;
            let date = if is_end {
                Date::new(rd.year.saturating_add(1), 12, 31)
            } else {
                Date::new(rd.year.saturating_add(1), 1, 1)
            };
            return Some((date, total));
        }

        if let Some(len) = strip_word_prefix(rest, "year") {
            let rd = ref_date.get();
            let total = prefix_len + ws_after_prefix + article_len + len;
            let date = if is_end {
                Date::new(rd.year, 12, 31)
            } else {
                Date::new(rd.year, 1, 1)
            };
            return Some((date, total));
        }
    }

    None
}

#[cfg(feature = "events")]
#[derive(Clone, Copy)]
enum Holiday {
    ChristmasEve,
    Christmas,
    BoxingDay,
    NewYearsEve,
    NewYear,
    Thanksgiving,
    BlackFriday,
    CyberMonday,
    Halloween,
    ValentinesDay,
    StPatricksDay,
    FourthOfJuly,
    LaborDay,
    MemorialDay,
    MlkDay,
    PresidentsDay,
    Juneteenth,
    VeteransDay,
    Easter,
}

#[cfg(feature = "events")]
impl Holiday {
    fn date(self, year: i32) -> Date {
        use crate::units::events;
        match self {
            Self::ChristmasEve => events::christmas_eve(year),
            Self::Christmas => events::christmas(year),
            Self::BoxingDay => events::boxing_day(year),
            Self::NewYearsEve => events::new_years_eve(year),
            Self::NewYear => events::new_year(year),
            Self::Thanksgiving => events::thanksgiving(year),
            Self::BlackFriday => events::black_friday(year),
            Self::CyberMonday => events::cyber_monday(year),
            Self::Halloween => events::halloween(year),
            Self::ValentinesDay => events::valentines_day(year),
            Self::StPatricksDay => events::st_patricks_day(year),
            Self::FourthOfJuly => events::fourth_of_july(year),
            Self::LaborDay => events::labor_day(year),
            Self::MemorialDay => events::memorial_day(year),
            Self::MlkDay => events::mlk_day(year),
            Self::PresidentsDay => events::presidents_day(year),
            Self::Juneteenth => events::juneteenth(year),
            Self::VeteransDay => events::veterans_day(year),
            Self::Easter => events::easter(year),
        }
    }
}

#[cfg(feature = "events")]
const HOLIDAYS: &[(&str, Holiday)] = &[
    ("christmas eve", Holiday::ChristmasEve),
    ("christmas day", Holiday::Christmas),
    ("christmas", Holiday::Christmas),
    ("xmas", Holiday::Christmas),
    ("boxing day", Holiday::BoxingDay),
    ("new year's eve", Holiday::NewYearsEve),
    ("new years eve", Holiday::NewYearsEve),
    ("new year eve", Holiday::NewYearsEve),
    ("new year's day", Holiday::NewYear),
    ("new years day", Holiday::NewYear),
    ("new year's", Holiday::NewYear),
    ("new years", Holiday::NewYear),
    ("new year", Holiday::NewYear),
    ("thanksgiving day", Holiday::Thanksgiving),
    ("thanksgiving", Holiday::Thanksgiving),
    ("black friday", Holiday::BlackFriday),
    ("cyber monday", Holiday::CyberMonday),
    ("halloween", Holiday::Halloween),
    ("valentines day", Holiday::ValentinesDay),
    ("valentine's day", Holiday::ValentinesDay),
    ("valentines", Holiday::ValentinesDay),
    ("st patricks day", Holiday::StPatricksDay),
    ("st patrick's day", Holiday::StPatricksDay),
    ("st paddy's day", Holiday::StPatricksDay),
    ("fourth of july", Holiday::FourthOfJuly),
    ("4th of july", Holiday::FourthOfJuly),
    ("independence day", Holiday::FourthOfJuly),
    ("labor day", Holiday::LaborDay),
    ("labour day", Holiday::LaborDay),
    ("memorial day", Holiday::MemorialDay),
    ("martin luther king jr day", Holiday::MlkDay),
    ("martin luther king day", Holiday::MlkDay),
    ("mlk day", Holiday::MlkDay),
    ("presidents day", Holiday::PresidentsDay),
    ("president's day", Holiday::PresidentsDay),
    ("juneteenth", Holiday::Juneteenth),
    ("veterans day", Holiday::VeteransDay),
    ("remembrance day", Holiday::VeteransDay),
    ("easter sunday", Holiday::Easter),
    ("easter", Holiday::Easter),
];

/// Parses a named holiday (`christmas`, `thanksgiving 2027`). Without a year, the next occurrence
/// on or after the reference calendar date is used.
#[cfg(feature = "events")]
fn try_parse_named_holiday(s: &str, ref_date: &LazyRefDate<'_>) -> Option<(Date, usize)> {
    let first = s.as_bytes().first()?.to_ascii_lowercase();
    for &(name, holiday) in HOLIDAYS {
        if name.as_bytes()[0] == first
            && let Some(name_len) = strip_word_prefix(s, name)
        {
            let after_name = &s[name_len..];
            let (year, year_len) = if let Some((y, y_len)) = parse_optional_year(after_name) {
                (y, y_len)
            } else {
                let rd = ref_date.get();
                (next_occurrence_year(rd, &holiday.date(rd.year)), 0)
            };
            let date = holiday.date(year);
            return Some((date, name_len + year_len));
        }
    }

    None
}

/// Builds a textual date, erroring when the month/day combination doesn't exist (`feb 30`).
fn make_textual_date(year: i32, month: u32, day: u32) -> Result<Date, AbacusError> {
    if crate::units::date::is_valid_date(year, month, day) {
        Ok(Date::new(year, month, day))
    } else {
        Err(AbacusError::InvalidDate(format!(
            "{} {day}, {year:04} is not a valid calendar date",
            crate::units::date::month_name(month)
        )))
    }
}

/// Parses textual dates such as `May 16, 2010`, `May 16,2010`, `May 16th`, `16 May 2010`,
/// `16th of May`. Without a year, `ref_date`'s year is used.
pub(crate) fn try_parse_textual_date(
    s: &str,
    ref_date: &Date,
) -> Result<Option<(Date, usize)>, AbacusError> {
    let lazy = LazyRefDate::new(DateLexOptions {
        anchor: Some(ref_date),
        ..DateLexOptions::default()
    });
    try_parse_textual_date_lazy(s, &lazy)
}

fn try_parse_textual_date_lazy(
    s: &str,
    ref_date: &LazyRefDate<'_>,
) -> Result<Option<(Date, usize)>, AbacusError> {
    // 1. Month first: "May 16th, 2010", "May 16,2010", "May 16 2010", "May 16"
    if let Some((month, m_len)) = parse_month(s) {
        let rest1 = s[m_len..].trim_start();
        let ws1 = s[m_len..].len() - rest1.len();
        if ws1 > 0 {
            let day = parse_ordinal(rest1)
                .filter(|(ord, _)| *ord > 0)
                .map(|(ord, len)| (ord as u32, len))
                .or_else(|| parse_day_number(rest1));
            if let Some((day, d_len)) = day
                && (1..=31).contains(&day)
            {
                let rest2 = &rest1[d_len..];
                let (has_comma, rest_after_comma) = match rest2.strip_prefix(',') {
                    Some(r) => (true, r),
                    None => (false, rest2),
                };

                let (year, yr_len) = if let Some((y, y_len)) =
                    parse_optional_year_ext(rest_after_comma, has_comma)
                {
                    (y, usize::from(has_comma) + y_len)
                } else {
                    (ref_date.get().year, 0)
                };

                let total_len = m_len + ws1 + d_len + yr_len;
                return Ok(Some((make_textual_date(year, month, day)?, total_len)));
            }
        }
    }

    // 2. Day first: "16 May 2010", "16th of May 2010"
    let day = parse_ordinal(s)
        .filter(|(ord, _)| *ord > 0)
        .map(|(ord, len)| (ord as u32, len))
        .or_else(|| parse_day_number(s));
    let Some((day, d_len)) = day else {
        return Ok(None);
    };

    if (1..=31).contains(&day) {
        let rest1 = s[d_len..].trim_start();
        let ws1 = s[d_len..].len() - rest1.len();
        if ws1 > 0 {
            let (conn_len, rest2) = if let Some(len) = strip_word_prefix(rest1, "of") {
                let r = rest1[len..].trim_start();
                (len + (rest1[len..].len() - r.len()), r)
            } else {
                (0, rest1)
            };

            if let Some((month, m_len)) = parse_month(rest2) {
                let rest3 = &rest2[m_len..];
                let (has_comma, rest_after_comma) = match rest3.strip_prefix(',') {
                    Some(r) => (true, r),
                    None => (false, rest3),
                };

                let (year, yr_len) = if let Some((y, y_len)) =
                    parse_optional_year_ext(rest_after_comma, has_comma)
                {
                    (y, usize::from(has_comma) + y_len)
                } else {
                    (ref_date.get().year, 0)
                };

                let total_len = d_len + ws1 + conn_len + m_len + yr_len;
                return Ok(Some((make_textual_date(year, month, day)?, total_len)));
            }
        }
    }

    Ok(None)
}

fn try_parse_event_date(
    s: &str,
    ref_date: &LazyRefDate<'_>,
    maybe_phrase: bool,
) -> Result<Option<(Date, usize)>, AbacusError> {
    if let Some(res) = try_parse_textual_date_lazy(s, ref_date)? {
        return Ok(Some(res));
    }
    if maybe_phrase {
        #[cfg(feature = "events")]
        if let Some(res) = try_parse_nth_weekday_of_month(s, ref_date)? {
            return Ok(Some(res));
        }
        if let Some(res) = try_parse_period_boundary(s, ref_date) {
            return Ok(Some(res));
        }
        #[cfg(feature = "events")]
        return Ok(try_parse_named_holiday(s, ref_date));
    }
    Ok(None)
}

/// Parses relative date keywords against `ref_date`:
///
/// * `today`/`tdy`, `tomorrow`/`tmr`, `yesterday`: midnight of that calendar day.
/// * `now`: the reference instant itself.
/// * `next <weekday>` / `last <weekday>`: strictly after / before the reference day (on a
///   Wednesday, `next thursday` is tomorrow and `next wednesday` is a week away).
/// * `this <weekday>`: that day within the reference day's Monday-to-Sunday week (may be past).
/// * bare `<weekday>`: the next such day, or today if it already is that day.
/// * `next/last week|month|year`: the reference date shifted by one unit (calendar-aware).
///
/// When `after_quantity` is set (the previous token is a number or quantity) bare weekdays are
/// not recognised, so `1 sun` can refer to a unit.
fn try_parse_relative_date_keyword(
    s: &str,
    ref_date: &LazyRefDate<'_>,
    after_quantity: bool,
) -> Option<(Date, usize)> {
    // 1. Modifier, space, subject (`next friday`, `last month`)
    if let Some((modifier, mod_len)) = parse_rel_modifier(s) {
        let rest = s[mod_len..].trim_start();
        let ws_len = s[mod_len..].len() - rest.len();
        if ws_len > 0 {
            if let Some((target_dow, sub_len)) = parse_weekday(rest) {
                let rd = ref_date.get();
                let today_dow = rd.day_of_week() as i64;
                let target = target_dow as i64;
                let days_offset: i64 = match modifier {
                    RelModifier::Last => -((today_dow - target + 6).rem_euclid(7) + 1),
                    RelModifier::Next => (target - today_dow + 6).rem_euclid(7) + 1,
                    RelModifier::This => target - today_dow,
                };
                return Some((
                    rd.start_of_day().add_days(days_offset),
                    mod_len + ws_len + sub_len,
                ));
            }

            if let Some((unit, sub_len)) = parse_rel_unit(rest) {
                let midnight = ref_date.get().start_of_day();
                let date = match (modifier, unit) {
                    (RelModifier::Last, RelUnit::Week) => midnight.add_days(-7),
                    (RelModifier::Last, RelUnit::Month) => midnight.add_months(-1),
                    (RelModifier::Last, RelUnit::Year) => midnight.add_years(-1),
                    (RelModifier::Next, RelUnit::Week) => midnight.add_days(7),
                    (RelModifier::Next, RelUnit::Month) => midnight.add_months(1),
                    (RelModifier::Next, RelUnit::Year) => midnight.add_years(1),
                    (RelModifier::This, _) => midnight,
                };
                return Some((date, mod_len + ws_len + sub_len));
            }
        }
    }

    // 2. Standalone relative keywords
    let mut buf = [0u8; 9];
    if let Some(word) = lowercase_leading_word(s, &mut buf) {
        let len = word.len();
        match word {
            "today" | "tdy" => return Some((ref_date.get().start_of_day(), len)),
            "tomorrow" | "tmr" => return Some((ref_date.get().start_of_day().add_days(1), len)),
            "yesterday" => return Some((ref_date.get().start_of_day().add_days(-1), len)),
            "now" => return Some((ref_date.get().clone(), len)),
            _ => {}
        }
    }

    // 3. Bare weekday
    if !after_quantity && let Some((target_dow, sub_len)) = parse_weekday(s) {
        let rd = ref_date.get();
        let today_dow = rd.day_of_week() as i64;
        let days_offset = (target_dow as i64 - today_dow).rem_euclid(7);
        return Some((rd.start_of_day().add_days(days_offset), sub_len));
    }

    None
}

/// Splits an optional leading `at ` from `rest`, returning `(has_at, remainder, skipped_len)`.
fn strip_at(rest: &str) -> (bool, &str, usize) {
    if rest.len() >= 3
        && rest.as_bytes()[..2].eq_ignore_ascii_case(b"at")
        && rest.as_bytes()[2].is_ascii_whitespace()
    {
        let r = rest[2..].trim_start();
        (true, r, rest.len() - r.len())
    } else {
        (false, rest, 0)
    }
}

/// Parses an optional glued RFC 3339 numeric timezone offset (`+05:30`, `-04:00`, `+0530`)
/// directly following an ISO `T<time>` component.
fn parse_glued_numeric_tz(remaining: &str, end_idx: usize, date: &mut Date) -> usize {
    let tail = &remaining[end_idx..];
    if !tail.starts_with(['+', '-']) {
        return end_idx;
    }
    let b = tail.as_bytes();
    let len = 1 + b[1..]
        .iter()
        .take(6)
        .take_while(|c| c.is_ascii_digit() || **c == b':')
        .count();
    let word = &tail[..len];
    let after = &tail[len..];
    if !after.starts_with(|c: char| c.is_alphanumeric() || c == '.')
        && TimeZone::is_literal_offset(word)
        && let Ok(tz) = TimeZone::parse(word)
    {
        date.timezone = Some(tz);
        return end_idx + len;
    }
    end_idx
}

/// Parses an optional timezone word following a time at `remaining[end_idx..]`. Alphabetic
/// abbreviations (`EST`, including before `+`/`-` as in `15:00 EST+1 hour`) and unambiguous
/// numeric offsets (`+05:30`, `-0400`, `UTC+2`) are accepted; a bare `-3` is left alone so
/// `10:00 -3 hours` stays arithmetic. When `allow_city_or_iana` is set (after an explicit time
/// literal), major city and IANA names (`Tokyo`, `New York`, `America/New_York`) are also
/// accepted.
fn parse_trailing_timezone(
    remaining: &str,
    end_idx: usize,
    date: &mut Date,
    allow_city_or_iana: bool,
) -> usize {
    let after = remaining[end_idx..].trim_start();
    let skipped = remaining[end_idx..].len() - after.len();
    if skipped == 0 {
        return end_idx;
    }
    let word_len = after
        .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | ',' | '*' | '/'))
        .unwrap_or(after.len());
    let word = &after[..word_len];
    if TimeZone::is_literal_offset(word)
        && let Ok(tz) = TimeZone::parse(word)
    {
        date.timezone = Some(tz);
        return end_idx + skipped + word_len;
    }
    // Check an alphabetic timezone abbreviation (stopping at `+`/`-` too so `15:00 EST+1 hour`
    // parses `EST` cleanly without swallowing `+1`).
    let alpha_len = word.bytes().take_while(u8::is_ascii_alphabetic).count();
    if alpha_len > 0
        && (alpha_len == word_len || matches!(word.as_bytes()[alpha_len], b'+' | b'-'))
        && let Some(tz) = TimeZone::lookup_abbreviation(&word[..alpha_len])
    {
        date.timezone = Some(tz);
        return end_idx + skipped + alpha_len;
    }
    if allow_city_or_iana && let Some((tz, tz_len)) = TimeZone::match_city_tz_prefix(after) {
        date.timezone = Some(tz);
        return end_idx + skipped + tz_len;
    }
    end_idx
}

/// Parses an optional `[at] <time> [tz]` suffix after a date phrase ending at `end_idx`.
fn parse_trailing_time(remaining: &str, end_idx: usize, date: &mut Date) -> usize {
    let rest = remaining[end_idx..].trim_start();
    let skipped_ws = remaining[end_idx..].len() - rest.len();
    if skipped_ws == 0 && !rest.is_empty() {
        return end_idx;
    }
    let (has_at, time_rest, at_len) = strip_at(rest);
    if let Some((time, time_len, meridiem)) = Time::parse_time_spec_ext(time_rest, has_at) {
        date.time = time;
        date.flags |= FLAG_HAS_TIME;
        if meridiem {
            date.flags |= FLAG_EXPLICIT_MERIDIEM;
        }
        parse_trailing_timezone(
            remaining,
            end_idx + skipped_ws + at_len + time_len,
            date,
            true,
        )
    } else {
        end_idx
    }
}

/// Lexing context for date literals.
#[derive(Clone, Copy, Default)]
pub(crate) struct DateLexOptions<'d> {
    /// Reference "now" for relative expressions; the system clock is read when absent.
    pub anchor: Option<&'d Date>,
    /// When there is no anchor: a per-evaluation cell holding the lazily resolved "now" (in
    /// the given default timezone), so the clock is read at most once and only if needed.
    pub lazy_now: Option<(&'d OnceCell<Date>, Option<&'d TimeZone>)>,
    /// Read ambiguous `NN-NN-YYYY` dates as month-day.
    pub month_first: bool,
    /// The previous token is a number or quantity.
    pub after_quantity: bool,
}

/// Attempts to lex a date/time literal at the start of `remaining`.
///
/// Returns `Ok(None)` if the input isn't a date literal, and `Err` for inputs that are clearly
/// meant as dates but are invalid (`2026-02-30`, `feb 30`, `fifth monday of feb 2026`).
pub(crate) fn try_parse_date_literal_with_anchor(
    remaining: &str,
    opts: DateLexOptions<'_>,
) -> Result<Option<(Date, usize)>, AbacusError> {
    if let Some(stripped) = remaining.strip_prefix('@') {
        // `@...@` is an explicit date literal only when it has content; `@@` and friends stay
        // available as custom operator symbols.
        if let Some(end_idx) = stripped.find('@')
            && stripped[..end_idx].starts_with(|c: char| c.is_ascii_alphanumeric())
        {
            let date = stripped[..end_idx].parse::<Date>()?;
            return Ok(Some((date, end_idx + 2)));
        }
        return Ok(None);
    }

    let first = match remaining.as_bytes().first() {
        Some(&b) => b,
        None => return Ok(None),
    };
    let starts_alpha = first.is_ascii_alphabetic();
    let maybe_phrase = could_start_date_phrase(remaining);
    if starts_alpha && !maybe_phrase {
        return Ok(None);
    }

    let ref_date = LazyRefDate::new(opts);

    if maybe_phrase {
        // Event dates: "third thursday of november 2026", "end of quarter", "christmas"
        if let Some((mut date, event_len)) = try_parse_event_date(remaining, &ref_date, true)? {
            if date.timezone.is_none()
                && let Some(tz) = ref_date.default_timezone()
            {
                date.timezone = Some(tz.clone());
            }
            let end_idx = parse_trailing_time(remaining, event_len, &mut date);
            return Ok(Some((date, end_idx)));
        }
        if let Some((mut date, kw_len)) =
            try_parse_relative_date_keyword(remaining, &ref_date, opts.after_quantity)
        {
            let end_idx = parse_trailing_time(remaining, kw_len, &mut date);
            return Ok(Some((date, end_idx)));
        }
    }

    if starts_alpha {
        return Ok(None);
    }

    // Numeric input: check day-first textual dates ("16 May 2010", "16th of May") when digits
    // aren't followed by `:` / `-` / `/`.
    let d_len = remaining.bytes().take_while(u8::is_ascii_digit).count();
    let after_digits = remaining.as_bytes().get(d_len).copied();

    // Numeric dates (YYYY-MM-DD, DD-MM-YYYY, DD/MM/YYYY) — check first when `-` or `/` follows.
    if matches!(after_digits, Some(b'-' | b'/'))
        && let Some((y, m, d, date_len)) =
            Date::parse_ymd_components_with(remaining, opts.month_first)?
    {
        let mut date = Date::new(y, m, d);
        let mut end_idx = date_len;
        if remaining[end_idx..].starts_with(['T', 't'])
            && let Some((time, time_len, meridiem)) =
                Time::parse_time_spec_ext(&remaining[end_idx + 1..], false)
        {
            date.time = time;
            date.flags |= FLAG_HAS_TIME;
            if meridiem {
                date.flags |= FLAG_EXPLICIT_MERIDIEM;
            }
            end_idx += 1 + time_len;
            if remaining[end_idx..].starts_with(['Z', 'z'])
                && !continues_word(&remaining[end_idx + 1..])
            {
                date.timezone = Some(TimeZone::utc());
                end_idx += 1;
            } else {
                let glued = parse_glued_numeric_tz(remaining, end_idx, &mut date);
                end_idx = if glued != end_idx {
                    glued
                } else {
                    parse_trailing_timezone(remaining, end_idx, &mut date, true)
                };
            }
        } else {
            let before = end_idx;
            end_idx = parse_trailing_time(remaining, end_idx, &mut date);
            if end_idx == before {
                // A timezone may follow a bare date ("07-08-2026 EST").
                end_idx = parse_trailing_timezone(remaining, end_idx, &mut date, false);
            }
        }
        return Ok(Some((date, end_idx)));
    }

    // Day-first textual dates ("16 May 2010", "16th of May") — never run holiday/boundary scans.
    if (1..=2).contains(&d_len)
        && after_digits != Some(b':')
        && let Some((mut date, event_len)) = try_parse_event_date(remaining, &ref_date, false)?
    {
        if date.timezone.is_none()
            && let Some(tz) = ref_date.default_timezone()
        {
            date.timezone = Some(tz.clone());
        }
        let end_idx = parse_trailing_time(remaining, event_len, &mut date);
        return Ok(Some((date, end_idx)));
    }

    // A bare time ("3pm", "15:00") is on the reference date.
    if let Some((time, time_len, meridiem)) = Time::parse_time_spec_ext(remaining, false) {
        let mut date = ref_date.get().start_of_day();
        date.time = time;
        date.flags =
            FLAG_TIME_ONLY | FLAG_HAS_TIME | if meridiem { FLAG_EXPLICIT_MERIDIEM } else { 0 };
        let end_idx = parse_trailing_timezone(remaining, time_len, &mut date, true);
        return Ok(Some((date, end_idx)));
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_word_table_is_sorted() {
        assert!(DATE_PHRASE_FIRST_WORDS.windows(2).all(|w| w[0] < w[1]));
        assert!(DATE_PHRASE_FIRST_WORDS.iter().all(|w| w.len() <= 12));
    }

    #[test]
    fn parse_month_matches_prefix_loop_reference() {
        const NAMES: &[(&str, u32)] = &[
            ("january", 1),
            ("jan", 1),
            ("february", 2),
            ("feb", 2),
            ("march", 3),
            ("mar", 3),
            ("april", 4),
            ("apr", 4),
            ("may", 5),
            ("june", 6),
            ("jun", 6),
            ("july", 7),
            ("jul", 7),
            ("august", 8),
            ("aug", 8),
            ("september", 9),
            ("sept", 9),
            ("sep", 9),
            ("october", 10),
            ("oct", 10),
            ("november", 11),
            ("nov", 11),
            ("december", 12),
            ("dec", 12),
        ];
        let reference = |s: &str| {
            NAMES
                .iter()
                .find_map(|&(w, m)| strip_word_prefix(s, w).map(|len| (m, len)))
        };
        let mut inputs: Vec<String> = Vec::new();
        for &(name, _) in NAMES {
            for suffix in ["", " 2026", ",", "s", "2", "é", "-", ".", "uary", "x y"] {
                inputs.push(format!("{name}{suffix}"));
                inputs.push(format!("{}{suffix}", name.to_uppercase()));
                let mut cap = name.to_string();
                cap[..1].make_ascii_uppercase();
                inputs.push(format!("{cap}{suffix}"));
            }
        }
        for other in [
            "", " may", "m", "ma", "km", "deg", "decade", "marathon", "of", "12", "maý",
        ] {
            inputs.push(other.to_string());
        }
        for s in &inputs {
            assert_eq!(parse_month(s), reference(s), "parse_month({s:?})");
        }
    }

    #[test]
    fn prefilter_matches_phrase_starts_only() {
        #[cfg(feature = "events")]
        {
            assert!(could_start_date_phrase("Christmas"));
            assert!(could_start_date_phrase("valentine's day"));
            assert!(could_start_date_phrase("4th of july"));
        }
        assert!(could_start_date_phrase("May 16, 2026"));
        assert!(could_start_date_phrase("end of month"));
        assert!(!could_start_date_phrase("meters"));
        assert!(!could_start_date_phrase("sqrt(2)"));
    }

    #[test]
    fn trailing_city_and_iana_timezones_on_time_literals() {
        let anchor = Date::new(2026, 8, 7);
        let opts = DateLexOptions {
            anchor: Some(&anchor),
            ..DateLexOptions::default()
        };

        let (d, len) = try_parse_date_literal_with_anchor("3pm Tokyo", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "3pm Tokyo".len());
        assert_eq!(d.time, Time::from_hms(15, 0, 0));
        assert_eq!(d.timezone, Some(TimeZone::new("JST", 540).unwrap()));

        let (d, len) = try_parse_date_literal_with_anchor("14:00 London", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "14:00 London".len());
        assert_eq!(d.time, Time::from_hms(14, 0, 0));
        assert_eq!(d.timezone, Some(TimeZone::parse("London").unwrap()));

        let (d, len) = try_parse_date_literal_with_anchor("14:00 America/New_York + 1h", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "14:00 America/New_York".len());
        assert_eq!(d.timezone, Some(TimeZone::parse("New York").unwrap()));

        let (d, len) = try_parse_date_literal_with_anchor("3pm New York+1 hour", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "3pm New York".len());
        assert_eq!(d.timezone, Some(TimeZone::parse("New York").unwrap()));

        // Must NOT swallow conversion keywords (`in`, `to`, `as`).
        let (d, len) = try_parse_date_literal_with_anchor("3pm in Tokyo", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "3pm".len());
        assert_eq!(d.timezone, None);

        // Bare date without explicit time does not attach city names.
        let (d, len) = try_parse_date_literal_with_anchor("2026-08-07 Tokyo", opts)
            .unwrap()
            .unwrap();
        assert_eq!(len, "2026-08-07".len());
        assert_eq!(d.timezone, None);
    }
}
