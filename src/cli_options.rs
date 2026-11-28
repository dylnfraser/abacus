//! Engine options shared by the `abacus` command line and the `repl` (included by both with
//! `#[path]`; not part of the library). Each binary uses only some of it.
#![allow(dead_code)]

use abacus::{Abacus, AngleMode, Notation, UnitStyle};
#[cfg(feature = "date")]
use abacus::{DateFormat, TimeZone};

/// Maximum accepted value for `--decimals` and `--sig-figs` (prevents excessive output allocation).
pub const MAX_PRECISION: usize = 100;

/// Options that take no value (`--degrees`, `--strict`, ...).
pub const SWITCH_OPTIONS: &[&str] = &[
    "--degrees",
    "--radians",
    "--gradians",
    "--strict",
    "--no-implicit",
    "--exact",
];

/// Options that take a value (`--decimals 2` or `--decimals=2`).
pub const VALUE_OPTIONS: &[&str] = &[
    "--decimals",
    #[cfg(feature = "sig-figs")]
    "--sig-figs",
    "--notation",
    "--unit-style",
    #[cfg(feature = "date")]
    "--timezone",
    #[cfg(feature = "date")]
    "--date-format",
];

/// Help text for the options, as shown by `--help`.
#[cfg(feature = "date")]
pub const OPTIONS_HELP: &str = "  --degrees, --radians, --gradians
                         Angle unit for bare numbers in trig functions
                         (default: radians)
  --decimals N           Round results to N decimal places (0–100)
  --sig-figs N           Round results to N significant figures (1–100)
  --notation MODE        standard, scientific or engineering
  --unit-style STYLE     mixed (m/s, cm^-1), fractional (1/cm) or
                         exponential (m*s^-1)
  --timezone TZ          Timezone for dates and times written without one
                         (EST, UTC, +05:30, ...)
  --date-format FORMAT   long (August 7, 2026), iso (2026-08-07),
                         us (08-07-2026) or eu (07-08-2026); us also reads
                         ambiguous NN-NN-YYYY input month-first
  --strict               Reject adding a bare number to a quantity (5 m + 3)
  --no-implicit          Require an explicit * (reject 2(3), 2 pi)
  --exact                Report floating-point cancellation noise instead of
                         rounding it to 0 (0.1 + 0.2 - 0.3)";

/// Help text for builds without the `date` feature.
#[cfg(not(feature = "date"))]
pub const OPTIONS_HELP: &str = "  --degrees, --radians, --gradians
                         Angle unit for bare numbers in trig functions
                         (default: radians)
  --decimals N           Round results to N decimal places (0–100)
  --sig-figs N           Round results to N significant figures (1–100)
  --notation MODE        standard, scientific or engineering
  --unit-style STYLE     mixed (m/s, cm^-1), fractional (1/cm) or
                         exponential (m*s^-1)
  --strict               Reject adding a bare number to a quantity (5 m + 3)
  --no-implicit          Require an explicit * (reject 2(3), 2 pi)
  --exact                Report floating-point cancellation noise instead of
                         rounding it to 0 (0.1 + 0.2 - 0.3)";

/// Validated engine option changes parsed from CLI arguments without initializing [`Abacus`].
#[derive(Debug, Default, PartialEq)]
pub struct EngineOptions {
    pub angle_mode: Option<AngleMode>,
    pub decimals: Option<usize>,
    #[cfg(feature = "sig-figs")]
    pub sig_figs: Option<usize>,
    pub notation: Option<Notation>,
    pub unit_style: Option<UnitStyle>,
    #[cfg(feature = "date")]
    pub timezone: Option<TimeZone>,
    #[cfg(feature = "date")]
    pub date_format: Option<DateFormat>,
    pub strict: bool,
    pub no_implicit: bool,
    pub exact: bool,
}

impl EngineOptions {
    /// Applies all configured options to `calc`.
    pub fn apply(&self, calc: &mut Abacus) {
        if let Some(mode) = self.angle_mode {
            calc.set_angle_mode(mode);
        }
        if let Some(n) = self.decimals {
            calc.set_decimal_places(n);
        }
        #[cfg(feature = "sig-figs")]
        if let Some(n) = self.sig_figs {
            calc.set_significant_figures(n);
        }
        if let Some(notation) = self.notation {
            calc.set_notation(notation);
        }
        if let Some(style) = self.unit_style {
            calc.set_unit_style(style);
        }
        #[cfg(feature = "date")]
        if let Some(tz) = &self.timezone {
            calc.set_default_timezone(tz.clone());
        }
        #[cfg(feature = "date")]
        if let Some(fmt) = self.date_format {
            calc.set_date_format(fmt);
        }
        if self.strict {
            calc.set_strict_dimensions(true);
        }
        if self.no_implicit {
            calc.set_implicit_multiplication(false);
        }
        if self.exact {
            calc.set_snap_cancellation(false);
        }
    }

    fn apply_switch(&mut self, name: &str) -> bool {
        match name {
            "--degrees" => self.angle_mode = Some(AngleMode::Degrees),
            "--radians" => self.angle_mode = Some(AngleMode::Radians),
            "--gradians" => self.angle_mode = Some(AngleMode::Gradians),
            "--strict" => self.strict = true,
            "--no-implicit" => self.no_implicit = true,
            "--exact" => self.exact = true,
            _ => return false,
        }
        true
    }

    fn apply_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        let count = || {
            value
                .parse::<usize>()
                .map_err(|_| format!("{name} expects a whole number, got `{value}`"))
        };
        match name {
            "--decimals" => {
                let n = count()?;
                if n > MAX_PRECISION {
                    return Err(format!("{name} must be at most {MAX_PRECISION}"));
                }
                self.decimals = Some(n);
            }
            #[cfg(feature = "sig-figs")]
            "--sig-figs" => {
                let n = count()?;
                if n == 0 {
                    return Err(format!("{name} must be at least 1"));
                }
                if n > MAX_PRECISION {
                    return Err(format!("{name} must be at most {MAX_PRECISION}"));
                }
                self.sig_figs = Some(n);
            }
            "--notation" => {
                self.notation = Some(parse_notation(value).ok_or_else(|| {
                    format!("{name} expects standard, scientific or engineering, got `{value}`")
                })?);
            }
            "--unit-style" => {
                self.unit_style = Some(parse_unit_style(value).ok_or_else(|| {
                    format!("{name} expects mixed, fractional or exponential, got `{value}`")
                })?);
            }
            #[cfg(feature = "date")]
            "--timezone" => {
                let tz = TimeZone::parse(value).map_err(|e| format!("{name}: {e}"))?;
                self.timezone = Some(tz);
            }
            #[cfg(feature = "date")]
            "--date-format" => {
                self.date_format =
                    Some(parse_date_format(value).ok_or_else(|| {
                        format!("{name} expects long, iso, us or eu, got `{value}`")
                    })?);
            }
            _ => return Err(format!("unknown option `{name}`")),
        }
        Ok(())
    }
}

/// Applies an option that takes no value; returns whether `name` was one.
pub fn apply_switch(calc: &mut Abacus, name: &str) -> bool {
    let mut opts = EngineOptions::default();
    if opts.apply_switch(name) {
        opts.apply(calc);
        true
    } else {
        false
    }
}

/// Applies option `name` (one of [`VALUE_OPTIONS`]) with `value`, or explains what was wrong.
pub fn apply_option(calc: &mut Abacus, name: &str, value: &str) -> Result<(), String> {
    let mut opts = EngineOptions::default();
    opts.apply_option(name, value)?;
    opts.apply(calc);
    Ok(())
}

pub fn parse_notation(value: &str) -> Option<Notation> {
    Some(match value {
        "standard" | "std" => Notation::Standard,
        "scientific" | "sci" => Notation::Scientific,
        "engineering" | "eng" => Notation::Engineering,
        _ => return None,
    })
}

pub fn notation_name(notation: Notation) -> &'static str {
    match notation {
        Notation::Scientific => "scientific",
        Notation::Engineering => "engineering",
        _ => "standard",
    }
}

pub fn parse_unit_style(value: &str) -> Option<UnitStyle> {
    Some(match value {
        "mixed" => UnitStyle::Mixed,
        "fractional" | "frac" => UnitStyle::Fractional,
        "exponential" | "exp" | "exponents" => UnitStyle::Exponential,
        _ => return None,
    })
}

pub fn unit_style_name(style: UnitStyle) -> &'static str {
    match style {
        UnitStyle::Fractional => "fractional",
        UnitStyle::Exponential => "exponential",
        UnitStyle::Mixed => "mixed",
    }
}

#[cfg(feature = "date")]
pub fn parse_date_format(value: &str) -> Option<DateFormat> {
    Some(match value {
        "long" => DateFormat::MonthDayYear,
        "iso" => DateFormat::YYYYMMDD,
        "us" => DateFormat::MMDDYYYY,
        "eu" => DateFormat::DDMMYYYY,
        _ => return None,
    })
}

#[cfg(feature = "date")]
pub fn date_format_name(format: DateFormat) -> &'static str {
    match format {
        DateFormat::YYYYMMDD => "iso",
        DateFormat::MMDDYYYY => "us",
        DateFormat::DDMMYYYY => "eu",
        _ => "long",
    }
}

/// What the command-line arguments asked for, along with validated engine options.
#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub exprs: Vec<String>,
    pub help: bool,
    pub version: bool,
    pub demo: bool,
    pub options: EngineOptions,
}

/// Parses and validates `args` without constructing an [`Abacus`] instance.
pub fn parse_cli(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                parsed.exprs.extend(args);
                break;
            }
            "-h" | "--help" => parsed.help = true,
            "-V" | "--version" => parsed.version = true,
            "--demo" => parsed.demo = true,
            flag if parsed.options.apply_switch(flag) => {}
            // `-5 + 2` is an expression; only `--name` is an option.
            flag if flag.starts_with("--") => {
                let (name, inline) = match flag.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (flag, None),
                };
                if inline.is_some()
                    && (SWITCH_OPTIONS.contains(&name)
                        || matches!(name, "--help" | "--version" | "--demo"))
                {
                    return Err(format!("option `{name}` does not take a value"));
                }
                if !VALUE_OPTIONS.contains(&name) {
                    return Err(format!("unknown option `{name}`"));
                }
                let value = inline
                    .or_else(|| args.next())
                    .ok_or_else(|| format!("{name} needs a value"))?;
                parsed.options.apply_option(name, &value)?;
            }
            _ => parsed.exprs.push(arg),
        }
    }
    Ok(parsed)
}

/// Applies the options in `args` to `calc` and collects everything else as expressions.
pub fn parse_args(
    calc: &mut Abacus,
    args: impl IntoIterator<Item = String>,
) -> Result<Args, String> {
    let parsed = parse_cli(args)?;
    parsed.options.apply(calc);
    Ok(parsed)
}
