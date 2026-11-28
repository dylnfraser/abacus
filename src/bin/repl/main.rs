//! Interactive `abacus` shell: history, highlighting and completion driven by the engine's own
//! lexer, a live preview of each result, `:set` commands for engine options, and errors pointed
//! at in the typed line.
//!
//! ```text
//! repl [--degrees] [--decimals N] ...   # the same options as the `abacus` command
//! ```

#[path = "../../cli_options.rs"]
mod cli_options;
mod complete;
mod highlight;
mod terminal;
mod theme;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;

use abacus::{Abacus, AbacusError, AngleMode, Diagnostic, EvalResult, Notation, Span, Token};
use rustyline::completion::{Completer, Pair};
use rustyline::error::ReadlineError;
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::{Hint, Hinter};
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::{ColorMode, CompletionType, Config, Context, Editor, Helper};

use highlight::{group_digits, highlight, paint_result};
use theme::{Style, Theme, paint};

/// Like `println!`, but exits quietly on a broken pipe while surfacing real I/O errors.
macro_rules! out {
    ($($arg:tt)*) => {{
        if let Err(err) = writeln!(std::io::stdout(), $($arg)*) {
            if err.kind() == std::io::ErrorKind::BrokenPipe {
                std::process::exit(0);
            }
            let _ = writeln!(std::io::stderr(), "error: failed to write stdout: {err}");
            std::process::exit(1);
        }
    }};
}

const PROMPT: &str = "› ";
/// Display width of [`PROMPT`], for lining carets up under the input.
const PROMPT_WIDTH: usize = 2;
/// Maximum number of `_N` numbered result variables retained in a session (rolling window).
const MAX_NUMBERED_VARS: usize = 200;

const HELP: &str = "\
Type an expression to evaluate it (`14 m to ft`, `sin(30 deg)`, `today + 3 weeks`).
`name = expr` defines a variable; `ans` is the last result and `_1`, `_2`, ... each one
before. A line with an unclosed bracket continues on the next.

Commands:
  :set                 Show the options
  :set NAME VALUE      Change one: angle (radians|degrees|gradians), decimals N|off,
                       sig-figs N|off, notation (standard|scientific|engineering),
                       unit-style (mixed|fractional|exponential), timezone TZ|off, date-format (long|iso|us|eu),
                       strict on|off, implicit on|off, exact on|off,
                       grouping on|off (12,345), theme (auto|dark|light)
  :vars [all]          List variables (`all` adds pi, e, tau, phi and `_1`, `_2`, ...)
  :unset NAME...       Remove variables
  :reset               Remove all variables except the standard constants
  :copy [EXPR]         Copy the last result, or EXPR's, to the clipboard
  :clear               Clear the screen
  :help                Show this help
  :quit                Exit (also Ctrl-D)

Tab completes names and shows what each one is; after `to` or `in` it offers the units
that fit. Ctrl-C discards the line.";

/// Commands and what they do, for completion.
const COMMANDS: &[(&str, &str)] = &[
    (":set", "show or change options"),
    (":vars", "list variables"),
    (":unset", "remove variables"),
    (":reset", "remove all variables"),
    (":copy", "copy a result"),
    (":clear", "clear the screen"),
    (":help", "show help"),
    (":quit", "exit"),
];

/// `:set` options, the values they take, and what they are, for completion.
const OPTIONS: &[(&str, &[&str], &str)] = &[
    (
        "angle",
        &["radians", "degrees", "gradians"],
        "trig angle unit",
    ),
    ("decimals", &["off"], "decimal places"),
    #[cfg(feature = "sig-figs")]
    ("sig-figs", &["off"], "significant figures"),
    (
        "notation",
        &["standard", "scientific", "engineering"],
        "number style",
    ),
    (
        "unit-style",
        &["mixed", "fractional", "exponential"],
        "m/s, cm^-1",
    ),
    ("timezone", &["off", "UTC"], "default timezone"),
    ("date-format", &["long", "iso", "us", "eu"], "date style"),
    ("strict", &["on", "off"], "reject 5 m + 3"),
    ("implicit", &["on", "off"], "allow 2(3), 2 pi"),
    ("exact", &["on", "off"], "keep float noise"),
    ("grouping", &["on", "off"], "show 12,345"),
    ("theme", &["auto", "dark", "light"], "colours"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeChoice {
    Auto,
    Dark,
    Light,
}

/// Everything the shell remembers between lines.
struct Session {
    calc: Abacus,
    /// The number of the next result (stored as `_1`, `_2`, ...).
    next: usize,
    /// Monotonic counter bumped whenever engine state or display options change.
    revision: u64,
    /// Show thousands separators (for display only; values and `:copy` are unaffected).
    grouping: bool,
    theme: ThemeChoice,
    /// The terminal's own background, for `theme auto`.
    detected: Theme,
    /// The last result in machine-readable form (without grouping), for `:copy`.
    last: Option<String>,
}

impl Session {
    fn new(calc: Abacus) -> Self {
        Self {
            calc,
            next: 1,
            revision: 0,
            grouping: false,
            theme: ThemeChoice::Auto,
            detected: Theme::Dark,
            last: None,
        }
    }

    /// Applies [`Self::theme`] to the palette.
    fn apply_theme(&self) {
        theme::set_theme(match self.theme {
            ThemeChoice::Auto => self.detected,
            ThemeChoice::Dark => Theme::Dark,
            ThemeChoice::Light => Theme::Light,
        });
    }

    /// `text` (a result shown for `result`) as displayed: grouped if that is on and the
    /// result is a number.
    fn display(&self, result: &EvalResult, text: String, human_duration: bool) -> String {
        if self.grouping && groupable(result, human_duration) {
            group_digits(&text)
        } else {
            text
        }
    }
}

/// Whether thousands separators belong in `result`: numbers do, dates, hashes and human
/// durations do not.
fn groupable(result: &EvalResult, human_duration: bool) -> bool {
    match result {
        EvalResult::Scalar(_) => !human_duration,
        #[cfg(feature = "intervals")]
        EvalResult::Interval(_) => true,
        #[cfg(feature = "hash-results")]
        EvalResult::Hash(_) => false,
        #[cfg(feature = "date")]
        EvalResult::Date(_) => false,
    }
}

/// Whether `name` is a numbered result (`_12`).
fn is_numbered(name: &str) -> bool {
    name.strip_prefix('_')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// What a line of input asks the shell to do.
#[derive(Debug, PartialEq)]
enum Action {
    /// Print this (an empty string prints nothing).
    Print(String),
    /// Print this as an error.
    Error(String),
    /// Put this on the clipboard.
    Copy(String),
    Clear,
    Quit,
}

/// Handles a `:command` (or one of the bare-word aliases `help`, `clear`, `exit`, `quit`);
/// `None` if `line` is an expression.
fn command(session: &mut Session, line: &str, color: bool) -> Option<Action> {
    let line = line.trim();
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let name = match first {
        "help" | ".help" | "?" => ":help",
        "clear" | ".clear" => ":clear",
        "exit" | "quit" | ".exit" | ".quit" => ":quit",
        _ if first.starts_with(':') => first,
        _ => return None,
    };
    let args: Vec<&str> = words.collect();
    // Bare aliases take no arguments, so `exit = 5` is still an assignment.
    if !first.starts_with(':') && !args.is_empty() {
        return None;
    }
    let calc = &mut session.calc;
    Some(match name {
        ":help" | ":h" => Action::Print(if color {
            styled_help(calc)
        } else {
            HELP.to_string()
        }),
        ":clear" => Action::Clear,
        ":quit" | ":q" | ":exit" => Action::Quit,
        ":set" => match args.as_slice() {
            [] => Action::Print(settings(session, color)),
            [key] => Action::Error(format!(":set {key} needs a value (see :help)")),
            [key, value @ ..] => match set(session, key, &value.join(" ")) {
                Ok(()) => {
                    session.revision = session.revision.wrapping_add(1);
                    Action::Print(String::new())
                }
                Err(message) => Action::Error(message),
            },
        },
        ":vars" => Action::Print(variables(session, args.first() == Some(&"all"), color)),
        ":unset" if args.is_empty() => Action::Error(":unset needs a variable name".to_string()),
        ":unset" => {
            let missing: Vec<&str> = args
                .iter()
                .copied()
                .filter(|name| calc.remove_variable(name).is_none())
                .collect();
            session.revision = session.revision.wrapping_add(1);
            if missing.is_empty() {
                Action::Print(String::new())
            } else {
                Action::Error(format!("no variable named {}", missing.join(", ")))
            }
        }
        ":reset" => {
            calc.reset_standard_variables();
            session.next = 1;
            session.last = None;
            session.revision = session.revision.wrapping_add(1);
            Action::Print(String::new())
        }
        ":copy" if args.is_empty() => match &session.last {
            Some(text) => Action::Copy(text.clone()),
            None => Action::Error("nothing to copy yet".to_string()),
        },
        ":copy" => {
            let expr = line[":copy".len()..].trim();
            match calc.eval_unformatted_detailed(expr) {
                Ok(raw) => {
                    let shown = calc.apply_output_settings(raw, expr);
                    // Copy machine-readable output so it can be pasted back into Abacus.
                    Action::Copy(calc.format_result(&shown))
                }
                Err(diagnostic) => Action::Error(render_error(&diagnostic, color, true)),
            }
        }
        other => Action::Error(format!("unknown command `{other}` (see :help)")),
    })
}

/// Changes option `key` (see [`HELP`]).
fn set(session: &mut Session, key: &str, value: &str) -> Result<(), String> {
    let on_off = |value: &str| match value {
        "on" | "true" | "yes" => Ok(true),
        "off" | "false" | "no" => Ok(false),
        _ => Err(format!("{key} expects on or off, got `{value}`")),
    };
    let calc = &mut session.calc;
    match (key, value) {
        ("angle", "radians" | "rad") => {
            calc.set_angle_mode(AngleMode::Radians);
        }
        ("angle", "degrees" | "deg") => {
            calc.set_angle_mode(AngleMode::Degrees);
        }
        ("angle", "gradians" | "grad") => {
            calc.set_angle_mode(AngleMode::Gradians);
        }
        ("angle", _) => {
            return Err(format!(
                "angle expects radians, degrees or gradians, got `{value}`"
            ));
        }
        ("decimals", "off") => {
            calc.set_decimal_places(None);
        }
        #[cfg(feature = "sig-figs")]
        ("sig-figs", "off") => {
            calc.set_significant_figures(None);
        }
        #[cfg(feature = "date")]
        ("timezone", "off") => {
            calc.set_default_timezone(None);
        }
        #[cfg(feature = "sig-figs")]
        ("sig-figs", _) => {
            cli_options::apply_option(calc, &format!("--{key}"), value)
                .map_err(|e| e.trim_start_matches("--").to_string())?;
        }
        #[cfg(feature = "date")]
        ("timezone" | "date-format", _) => {
            cli_options::apply_option(calc, &format!("--{key}"), value)
                .map_err(|e| e.trim_start_matches("--").to_string())?;
        }
        ("decimals" | "notation" | "unit-style", _) => {
            cli_options::apply_option(calc, &format!("--{key}"), value)
                .map_err(|e| e.trim_start_matches("--").to_string())?;
        }
        ("strict", _) => {
            calc.set_strict_dimensions(on_off(value)?);
        }
        ("implicit", _) => {
            calc.set_implicit_multiplication(on_off(value)?);
        }
        ("exact", _) => {
            calc.set_snap_cancellation(!on_off(value)?);
        }
        ("grouping", _) => {
            session.grouping = on_off(value)?;
        }
        ("theme", _) => {
            session.theme = match value {
                "auto" => ThemeChoice::Auto,
                "dark" => ThemeChoice::Dark,
                "light" => ThemeChoice::Light,
                _ => return Err(format!("theme expects auto, dark or light, got `{value}`")),
            };
            session.apply_theme();
        }
        _ => return Err(format!("unknown option `{key}` (see :help)")),
    }
    Ok(())
}

/// The current options, one per line, in `:set` syntax.
fn settings(session: &Session, color: bool) -> String {
    let calc = &session.calc;
    let on_off = |b: bool| if b { "on" } else { "off" };
    let or_off = |n: Option<usize>| n.map_or_else(|| "off".to_string(), |n| n.to_string());
    let angle = match calc.angle_mode() {
        AngleMode::Degrees => "degrees",
        AngleMode::Gradians => "gradians",
        AngleMode::Radians => "radians",
    };
    let theme = match (session.theme, session.detected) {
        (ThemeChoice::Auto, Theme::Dark) => "auto (dark)",
        (ThemeChoice::Auto, Theme::Light) => "auto (light)",
        (ThemeChoice::Dark, _) => "dark",
        (ThemeChoice::Light, _) => "light",
    };
    [
        ("angle", angle.to_string()),
        ("decimals", or_off(calc.decimal_places())),
        #[cfg(feature = "sig-figs")]
        ("sig-figs", or_off(calc.significant_figures())),
        (
            "notation",
            cli_options::notation_name(calc.notation()).to_string(),
        ),
        (
            "unit-style",
            cli_options::unit_style_name(calc.unit_style()).to_string(),
        ),
        #[cfg(feature = "date")]
        (
            "timezone",
            calc.default_timezone()
                .map_or_else(|| "off".to_string(), ToString::to_string),
        ),
        #[cfg(feature = "date")]
        (
            "date-format",
            cli_options::date_format_name(calc.date_format()).to_string(),
        ),
        ("strict", on_off(calc.strict_dimensions()).to_string()),
        (
            "implicit",
            on_off(calc.implicit_multiplication()).to_string(),
        ),
        ("exact", on_off(!calc.snap_cancellation()).to_string()),
        ("grouping", on_off(session.grouping).to_string()),
        ("theme", theme.to_string()),
    ]
    .iter()
    .map(|(key, value)| {
        let key = paint(color, Style::Muted, &format!("{key:<12}"));
        format!("  {key} {}", paint(color, Style::Accent, value))
    })
    .collect::<Vec<_>>()
    .join("\n")
}

/// The variables as `name = value` lines, sorted; the standard constants and numbered results
/// only with `all`.
fn variables(session: &Session, all: bool, color: bool) -> String {
    let calc = &session.calc;
    let standard = Abacus::standard_variables();
    let mut vars: Vec<(&String, &EvalResult)> = calc
        .variables()
        .iter()
        .filter(|(name, value)| all || (standard.get(*name) != Some(value) && !is_numbered(name)))
        .collect();
    if vars.is_empty() {
        let empty = "  (no variables; define one with `name = expr`)";
        return paint(color, Style::Muted, empty);
    }
    // Numbered results in order (`_2` before `_10`), after the named ones.
    vars.sort_by_key(|(name, _)| {
        let number = name.strip_prefix('_').and_then(|n| n.parse::<usize>().ok());
        (number.filter(|_| is_numbered(name)), name.as_str())
    });
    vars.iter()
        .map(|(name, value)| {
            let text = calc.format_result(value);
            if color {
                let group = session.grouping && groupable(value, false);
                let eq = paint(true, Style::Muted, "=");
                let name = paint(true, Style::Variable, name);
                format!("  {name} {eq} {}", paint_result(calc, &text, group))
            } else {
                format!("  {name} = {}", session.display(value, text, false))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `name` if `line` is an assignment `name = expr` (as [`Abacus::eval_mut`] reads it).
pub(crate) fn assigned_name(line: &str) -> Option<&str> {
    let (name, rhs) = line.split_once('=')?;
    let name = name.trim();
    let is_ident = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    (is_ident && !rhs.starts_with('=')).then_some(name)
}

/// A result ready to show.
#[derive(Debug, PartialEq)]
struct Shown {
    /// Its number (it is stored as `_number`).
    number: usize,
    /// As the REPL displays it.
    text: String,
    /// Whether thousands separators belong in it.
    groupable: bool,
}

/// Evaluates `line` (continuation lines joined), keeping the full-precision result in `ans` and
/// in the next numbered variable (within a rolling window of [`MAX_NUMBERED_VARS`]).
fn evaluate(session: &mut Session, line: &str, store_numbered: bool) -> Result<Shown, Diagnostic> {
    let line = line.replace('\n', " ");
    let calc = &mut session.calc;
    let raw = if let Some(name) = assigned_name(&line) {
        calc.eval_mut_detailed(&line)?;
        calc.get_variable(name).cloned().expect("just assigned")
    } else {
        calc.eval_unformatted_detailed(&line)?
    };
    let shown = calc.apply_output_settings(raw.clone(), &line);
    let number = session.next;
    session.next += 1;
    calc.set_variable("ans", raw.clone());
    if store_numbered {
        calc.set_variable(format!("_{number}"), raw);
        if number > MAX_NUMBERED_VARS {
            calc.remove_variable(&format!("_{}", number - MAX_NUMBERED_VARS));
        }
    }
    session.revision = session.revision.wrapping_add(1);
    let (text, human_duration) = format_result_for_line(calc, &shown, &line);
    // `:copy` keeps machine-readable output so results can be pasted directly back into Abacus.
    session.last = Some(calc.format_result(&shown));
    Ok(Shown {
        number,
        text,
        groupable: groupable(&shown, human_duration),
    })
}

/// What the live preview says about a line.
#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Value(String),
    Problem(String),
}

/// The live preview for `line`: its result, or what is wrong with it. `None` for commands,
/// results that would only repeat the input (`5`), a lone unit name, which is usually the
/// start of a word being typed (`s` would read `1 second`), and problems that are probably
/// just unfinished typing. Never changes `calc`.
fn preview(session: &Session, line: &str) -> Option<Outcome> {
    let calc = &session.calc;
    let line = line.replace('\n', " ");
    let line = line.trim();
    let bare_command = matches!(
        line,
        "help" | ".help" | "?" | "clear" | ".clear" | "exit" | "quit" | ".exit" | ".quit"
    );
    if line.is_empty() || line.starts_with(':') || bare_command {
        return None;
    }
    let expr = match assigned_name(line) {
        Some(_) => line.split_once('=')?.1.trim(),
        None => line,
    };
    if expr.is_empty() {
        return None;
    }
    let tokens = calc.tokenize_spanned(expr).ok();
    if matches!(tokens.as_deref(), Some([(Token::Unit(_), _)])) {
        return None;
    }
    let has_conversion = tokens
        .as_deref()
        .is_some_and(|toks| toks.iter().any(|(t, _)| matches!(t, Token::ConversionOp)));
    match quietly(|| calc.eval_unformatted_detailed(expr))? {
        Ok(raw) => {
            let shown = calc.apply_output_settings(raw, expr);
            let (formatted, human_duration) = format_result_with_conv(calc, &shown, has_conversion);
            let text = session.display(&shown, formatted, human_duration);
            (text != expr && !text.is_empty()).then_some(Outcome::Value(text))
        }
        Err(diagnostic) => {
            let unfinished = matches!(
                diagnostic.error(),
                AbacusError::UnexpectedEnd
                    | AbacusError::UnclosedParen
                    | AbacusError::UnclosedBracket
            );
            // A problem at the very end is most likely a word still being typed.
            let at_end = diagnostic.span().is_none_or(|s| s.end >= expr.len());
            (!unfinished && !at_end).then(|| Outcome::Problem(diagnostic.error().to_string()))
        }
    }
}

#[cfg(panic = "unwind")]
thread_local! {
    /// Set while a preview is evaluated, so that a panic there is not printed mid-line.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f`, returning `None` (silently) if it panics (under unwinding builds).
#[cfg(panic = "unwind")]
pub(crate) fn quietly<T>(f: impl FnOnce() -> T) -> Option<T> {
    QUIET.set(true);
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    QUIET.set(false);
    out
}

#[cfg(not(panic = "unwind"))]
pub(crate) fn quietly<T>(f: impl FnOnce() -> T) -> Option<T> {
    Some(f())
}

/// Whether `result` should be rendered as a natural-language duration (`1 hour, 30 minutes`):
/// only for standard-notation, non-converted, finite, exact whole-second durations `>= 1s`
/// within safe `i64` range.
fn should_format_human_duration(
    calc: &Abacus,
    result: &EvalResult,
    has_conversion: bool,
) -> Option<f64> {
    if has_conversion || calc.notation() != Notation::Standard {
        return None;
    }
    #[allow(irrefutable_let_patterns)]
    let EvalResult::Scalar(v) = result else {
        return None;
    };
    if !v.unit.is_standard_duration_unit() {
        return None;
    }
    let secs = v.canonical;
    if !secs.is_finite() || secs.abs() < 1.0 || secs.abs() > 1e15 || secs.fract() != 0.0 {
        return None;
    }
    Some(secs)
}

fn format_result_with_conv(
    calc: &Abacus,
    result: &EvalResult,
    has_conversion: bool,
) -> (String, bool) {
    if let Some(secs) = should_format_human_duration(calc, result, has_conversion) {
        (abacus::format_human_duration(secs), true)
    } else {
        (calc.format_result(result), false)
    }
}

fn format_result_for_line(calc: &Abacus, result: &EvalResult, line: &str) -> (String, bool) {
    let expr = match assigned_name(line) {
        Some(_) => line.split_once('=').map_or(line, |(_, r)| r.trim()),
        None => line,
    };
    let has_conversion = calc
        .tokenize_spanned(expr)
        .is_ok_and(|toks| toks.iter().any(|(t, _)| matches!(t, Token::ConversionOp)));
    format_result_with_conv(calc, result, has_conversion)
}

/// Lines showing `diagnostic` under input typed after [`PROMPT`]: carets under the problem,
/// then the message and any note. With `echo`, the input is repeated first, for when the
/// carets would not fall under it (input spread over lines, or given to a command).
fn render_error(diagnostic: &Diagnostic, color: bool, echo: bool) -> String {
    let mut out = String::new();
    if let Some(span) = diagnostic.span() {
        let source = diagnostic.source();
        if echo {
            let _ = writeln!(
                out,
                "{}{}",
                " ".repeat(PROMPT_WIDTH),
                paint(color, Style::Muted, source)
            );
        }
        let before = source.get(..span.start).unwrap_or(source).chars().count();
        let width = span.text(source).chars().count().max(1);
        out.push_str(&" ".repeat(PROMPT_WIDTH + before));
        out.push_str(&paint(color, Style::ErrorMark, &"^".repeat(width)));
        out.push('\n');
    }
    let _ = write!(
        out,
        "{} {}",
        paint(color, Style::ErrorMark, "error:"),
        diagnostic.error()
    );
    if let Some(note) = diagnostic.note() {
        let _ = write!(
            out,
            "\n{}",
            paint(color, Style::Muted, &format!("note: {note}"))
        );
    }
    out
}

/// [`HELP`] in colour: headings emphasised, commands picked out and `examples` highlighted.
fn styled_help(calc: &Abacus) -> String {
    /// Where the descriptions start in the command list.
    const COLUMN: usize = 23;
    let code = |text: &str| {
        if highlight::styles(calc, text)
            .iter()
            .any(|(_, s)| *s == Style::Error)
        {
            paint(true, Style::Variable, text)
        } else {
            highlight(calc, text, None)
        }
    };
    let prose = |text: &str| {
        let mut out = String::new();
        for (i, part) in text.split('`').enumerate() {
            if i % 2 == 1 {
                out.push_str(&code(part));
            } else {
                out.push_str(part);
            }
        }
        out
    };
    HELP.lines()
        .map(|line| {
            if line.ends_with(':') && !line.starts_with(' ') {
                paint(true, Style::Strong, line)
            } else if line.starts_with("  :") && line.len() > COLUMN {
                let (left, right) = line.split_at(COLUMN);
                let (name, args) = left[2..].split_once(' ').unwrap_or((&left[2..], ""));
                format!(
                    "  {} {}{}",
                    paint(true, Style::Command, name),
                    paint(true, Style::Muted, args),
                    prose(right)
                )
            } else {
                prose(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// The line editor

/// Cached per-line highlight spans and live preview so rustyline's multiple render callbacks
/// per keystroke don't repeatedly re-lex and re-evaluate the same buffer.
#[derive(Default)]
struct LineCache {
    revision: u64,
    line: String,
    spans: Vec<(Span, Style)>,
    preview_computed: bool,
    preview: Option<Outcome>,
    last_cursor_on_bracket: bool,
}

struct ReplHelper {
    session: Session,
    color: bool,
    /// A person is typing: preview results as they type, and let a line with an unclosed
    /// bracket continue (piped input reports the bracket instead).
    interactive: bool,
    /// The terminal's width in columns, refreshed before each line.
    width: Cell<usize>,
    /// The colour shared by the candidates being listed, when they are all alike.
    list_style: Cell<Option<Style>>,
    /// Per-line highlight/preview cache.
    cache: RefCell<LineCache>,
}

impl ReplHelper {
    fn cursor_on_bracket(line: &str, pos: usize) -> bool {
        let bytes = line.as_bytes();
        pos.checked_sub(1)
            .and_then(|p| bytes.get(p))
            .is_some_and(|&b| highlight::is_bracket_byte(b))
            || bytes
                .get(pos)
                .is_some_and(|&b| highlight::is_bracket_byte(b))
    }

    fn ensure_line_cached(&self, line: &str) {
        let mut cache = self.cache.borrow_mut();
        if cache.revision == self.session.revision && cache.line == line {
            return;
        }
        cache.revision = self.session.revision;
        cache.line.clear();
        cache.line.push_str(line);
        cache.spans = if self.color {
            highlight::styles(&self.session.calc, line)
        } else {
            Vec::new()
        };
        cache.preview_computed = false;
        cache.preview = None;
    }
}

impl Completer for ReplHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let (start, found) = complete::completions(&self.session.calc, line, pos);
        let (displays, shared) = complete::displays(&found);
        self.list_style.set(shared);
        let pairs = found
            .into_iter()
            .zip(displays)
            .map(|(candidate, display)| Pair {
                display,
                replacement: candidate.name,
            })
            .collect();
        Ok((start, pairs))
    }
}

/// The live preview shown after the cursor; unlike a history hint, never inserted by →.
struct Preview(String);

impl Hint for Preview {
    fn display(&self) -> &str {
        &self.0
    }

    fn completion(&self) -> Option<&str> {
        None
    }
}

/// Marks a preview that reports a problem rather than a result.
const PROBLEM: &str = "✗";

impl Hinter for ReplHelper {
    type Hint = Preview;

    fn hint(&self, line: &str, pos: usize, _ctx: &Context<'_>) -> Option<Preview> {
        if !self.interactive || pos < line.len() {
            return None;
        }
        self.ensure_line_cached(line);
        let outcome = {
            let mut cache = self.cache.borrow_mut();
            if !cache.preview_computed {
                cache.preview = preview(&self.session, line);
                cache.preview_computed = true;
            }
            cache.preview.clone()?
        };
        let (marker, mut text) = match outcome {
            Outcome::Value(text) => ("=", text),
            Outcome::Problem(text) => (PROBLEM, text),
        };
        // One space either side of the marker, counting one the line may already end with.
        let gap = if line.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        // Fit what is left of the last row, so the preview never wraps.
        let width = self.width.get().max(1);
        let last = line.rsplit('\n').next().unwrap_or(line);
        let indent = if line.contains('\n') { 0 } else { PROMPT_WIDTH };
        let used = (indent + last.chars().count()) % width;
        let room = width.saturating_sub(used + 1 + gap.len() + 2);
        if room < 4 {
            return None;
        }
        if text.chars().count() > room {
            text = text.chars().take(room - 1).collect::<String>() + "…";
        }
        Some(Preview(format!("{gap}{marker} {text}")))
    }
}

impl Validator for ReplHelper {
    /// Input with an unclosed bracket continues on the next line.
    fn validate(&self, ctx: &mut ValidationContext<'_>) -> rustyline::Result<ValidationResult> {
        let input = ctx.input();
        Ok(
            if self.interactive
                && !input.trim_start().starts_with(':')
                && highlight::unclosed(input)
            {
                ValidationResult::Incomplete
            } else {
                ValidationResult::Valid(None)
            },
        )
    }
}

impl Helper for ReplHelper {}

impl Highlighter for ReplHelper {
    fn highlight<'l>(&self, line: &'l str, pos: usize) -> Cow<'l, str> {
        if !self.color {
            return Cow::Borrowed(line);
        }
        self.ensure_line_cached(line);
        let cache = self.cache.borrow();
        Cow::Owned(highlight::render_highlighted(line, &cache.spans, Some(pos)))
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        if !self.color {
            return Cow::Borrowed(hint);
        }
        let style = if hint.trim_start().starts_with(PROBLEM) {
            Style::ErrorHint
        } else {
            Style::Muted
        };
        Cow::Owned(paint(true, style, hint))
    }

    fn highlight_candidate<'c>(
        &self,
        candidate: &'c str,
        _completion: CompletionType,
    ) -> Cow<'c, str> {
        if self.color {
            Cow::Owned(complete::paint_display(candidate, self.list_style.get()))
        } else {
            Cow::Borrowed(candidate)
        }
    }

    // Only redraw on cursor movement when entering or leaving a bracket.
    fn highlight_char(&self, line: &str, pos: usize, kind: CmdKind) -> bool {
        if !self.color {
            return false;
        }
        let on_bracket = Self::cursor_on_bracket(line, pos);
        let mut cache = self.cache.borrow_mut();
        let was_on_bracket = cache.last_cursor_on_bracket;
        cache.last_cursor_on_bracket = on_bracket;
        match kind {
            CmdKind::MoveCursor => on_bracket || was_on_bracket,
            _ => true,
        }
    }
}

fn history_path() -> Option<PathBuf> {
    ["HOME", "USERPROFILE", "APPDATA"]
        .iter()
        .find_map(std::env::var_os)
        .map(|home| PathBuf::from(home).join(".abacus_history"))
}

fn main() -> std::process::ExitCode {
    let args = match cli_options::parse_cli(std::env::args().skip(1)) {
        Ok(args) if args.help => {
            out!(
                "Usage: repl [OPTIONS]\n\nOptions:\n{}\n  -h, --help             Print this help\n  -V, --version          Print version\n\nThe colours follow the terminal's background; set ABACUS_THEME=dark or light to choose.\n\n{HELP}",
                cli_options::options_help()
            );
            return std::process::ExitCode::SUCCESS;
        }
        Ok(args) if args.version => {
            out!("abacus repl {}", env!("CARGO_PKG_VERSION"));
            return std::process::ExitCode::SUCCESS;
        }
        Ok(args) if !args.exprs.is_empty() || args.demo => {
            eprintln!("error: the repl takes options only (use `abacus` to evaluate arguments)");
            return std::process::ExitCode::from(2);
        }
        Ok(args) => args,
        Err(message) => {
            eprintln!("error: {message} (see repl --help)");
            return std::process::ExitCode::from(2);
        }
    };

    let mut calc = Abacus::standard();
    args.options.apply(&mut calc);

    // Decorations (numbered results, the live preview, terminal marks) only for a person at a
    // terminal; piped output stays plain for scripts.
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let mut session = Session::new(calc);
    session.theme = match std::env::var("ABACUS_THEME").as_deref() {
        Ok("dark") => ThemeChoice::Dark,
        Ok("light") => ThemeChoice::Light,
        _ => ThemeChoice::Auto,
    };
    if color
        && interactive
        && session.theme == ThemeChoice::Auto
        && terminal::background_is_light() == Some(true)
    {
        session.detected = Theme::Light;
    }
    session.apply_theme();
    #[cfg(panic = "unwind")]
    if interactive {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.get() {
                default_hook(info);
            }
        }));
    }

    let config = Config::builder()
        .color_mode(if color {
            ColorMode::Forced
        } else {
            ColorMode::Disabled
        })
        .completion_type(CompletionType::List)
        .auto_add_history(false)
        .build();
    let mut rl: Editor<ReplHelper, rustyline::history::FileHistory> =
        match Editor::with_config(config) {
            Ok(rl) => rl,
            Err(e) => {
                eprintln!("error: failed to start the line editor: {e}");
                return std::process::ExitCode::FAILURE;
            }
        };
    rl.set_helper(Some(ReplHelper {
        session,
        color,
        interactive,
        width: Cell::new(80),
        list_style: Cell::new(None),
        cache: RefCell::new(LineCache::default()),
    }));
    let history = interactive.then(history_path).flatten();
    if let Some(path) = &history {
        let _ = rl.load_history(path);
    }

    let _title_guard = terminal::TitleGuard::push_if(interactive, "abacus");
    if interactive {
        out!(
            "{} {}\n{}\n",
            paint(color, Style::Strong, "abacus"),
            paint(color, Style::Muted, env!("CARGO_PKG_VERSION")),
            paint(color, Style::Muted, ":help for commands · ctrl-d to quit"),
        );
    }

    let mut had_error = false;
    loop {
        let width = rl.dimensions().map(|(columns, _)| columns);
        let helper = rl.helper_mut().expect("helper is set");
        if let Some(width) = width {
            helper.width.set(width);
        }
        // The palette may have changed with `:set theme`.
        let prompt = paint(color, Style::Accent, PROMPT);
        if interactive {
            terminal::mark_prompt();
        }
        let line = match rl.readline(&prompt) {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break,
            Err(err) => {
                eprintln!("error: {err}");
                return std::process::ExitCode::FAILURE;
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let continued = line.contains('\n');
        if interactive {
            let _ = rl.add_history_entry(line.replace('\n', " "));
            if let Some(path) = &history {
                let _ = rl.append_history(path);
            }
            terminal::mark_output();
        }
        let session = &mut rl.helper_mut().expect("helper is set").session;
        let action = command(session, line, color).unwrap_or_else(|| {
            match evaluate(session, line, interactive) {
                Ok(shown) if interactive => {
                    let text = if color {
                        paint_result(
                            &session.calc,
                            &shown.text,
                            session.grouping && shown.groupable,
                        )
                    } else if session.grouping && shown.groupable {
                        group_digits(&shown.text)
                    } else {
                        shown.text
                    };
                    let label = paint(color, Style::Muted, &format!("_{} =", shown.number));
                    Action::Print(format!("{label} {text}"))
                }
                Ok(shown) if session.grouping && shown.groupable => {
                    Action::Print(group_digits(&shown.text))
                }
                Ok(shown) => Action::Print(shown.text),
                Err(diagnostic) => Action::Error(render_error(&diagnostic, color, continued)),
            }
        });
        let ok = !matches!(action, Action::Error(_));
        if !ok {
            had_error = true;
        }
        match action {
            Action::Print(text) if text.is_empty() => {}
            Action::Print(text) => out!("{text}"),
            Action::Error(text) => {
                if interactive {
                    out!("{text}");
                } else {
                    eprintln!("{text}");
                }
            }
            Action::Copy(text) if interactive => match terminal::copy(&text) {
                Ok(()) => out!("{}", paint(color, Style::Muted, &format!("copied {text}"))),
                Err(message) => out!("{} {message}", paint(color, Style::ErrorMark, "error:")),
            },
            Action::Copy(_) => eprintln!("error: :copy needs a terminal"),
            Action::Clear => {
                if interactive {
                    print!("\x1b[2J\x1b[1;1H");
                    let _ = std::io::stdout().flush();
                }
            }
            Action::Quit => break,
        }
        if interactive {
            terminal::mark_done(ok);
        }
    }
    if !interactive && had_error {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print(action: Option<Action>) -> String {
        match action {
            Some(Action::Print(s)) => s,
            other => panic!("expected output, got {other:?}"),
        }
    }

    fn session() -> Session {
        Session::new(Abacus::standard())
    }

    fn eval(session: &mut Session, line: &str) -> String {
        evaluate(session, line, true).expect("evaluates").text
    }

    #[test]
    fn set_changes_options() {
        let mut s = session();
        assert_eq!(print(command(&mut s, ":set angle degrees", false)), "");
        assert_eq!(print(command(&mut s, ":set decimals 3", false)), "");
        assert_eq!(eval(&mut s, "sin(30)"), "0.500");
        command(&mut s, ":set decimals off", false);
        command(&mut s, ":set notation sci", false);
        assert_eq!(eval(&mut s, "12345"), "1.2345e4");
        command(&mut s, ":set exact on", false);
        assert!(!s.calc.snap_cancellation());
        command(&mut s, ":set notation standard", false);
        assert_eq!(eval(&mut s, "1/cm"), "1 cm^-1");
        command(&mut s, ":set unit-style fractional", false);
        assert_eq!(eval(&mut s, "1/cm"), "1 1/cm");
        command(&mut s, ":set unit-style exponential", false);
        assert_eq!(eval(&mut s, "3 m/s"), "3 m*s^-1");
        command(&mut s, ":set grouping on", false);
        assert!(s.grouping);
        command(&mut s, ":set theme light", false);
        assert_eq!(theme::theme(), Theme::Light);
        command(&mut s, ":set theme auto", false);
        assert_eq!(theme::theme(), Theme::Dark);
        let shown = print(command(&mut s, ":set", false));
        assert!(shown.contains("angle        degrees"), "{shown}");
        assert!(shown.contains("notation     standard"), "{shown}");
        assert!(shown.contains("exact        on"), "{shown}");
        assert!(shown.contains("grouping     on"), "{shown}");
        assert!(shown.contains("unit-style   exponential"), "{shown}");
        assert!(shown.contains("theme        auto (dark)"), "{shown}");
    }

    #[test]
    fn bad_commands_explain_themselves() {
        let mut s = session();
        for (line, want) in [
            (
                ":set decimals x",
                "decimals expects a whole number, got `x`",
            ),
            (
                ":set angle turns",
                "angle expects radians, degrees or gradians",
            ),
            (":set strict maybe", "strict expects on or off"),
            (":set theme blue", "theme expects auto, dark or light"),
            (
                ":set unit-style slashy",
                "unit-style expects mixed, fractional or exponential",
            ),
            (":set colour red", "unknown option `colour`"),
            (":set decimals", ":set decimals needs a value"),
            (":frobnicate", "unknown command `:frobnicate`"),
            (":unset nope", "no variable named nope"),
            (":copy", "nothing to copy yet"),
        ] {
            match command(&mut s, line, false) {
                Some(Action::Error(message)) => {
                    assert!(message.starts_with(want), "{line}: {message}")
                }
                other => panic!("{line}: {other:?}"),
            }
        }
    }

    #[test]
    fn variables_and_ans() {
        let mut s = session();
        assert_eq!(
            print(command(&mut s, ":vars", false)),
            "  (no variables; define one with `name = expr`)"
        );
        s.calc.set_decimal_places(2);
        assert_eq!(eval(&mut s, "x = 10 / 3"), "3.33");
        // `ans` keeps full precision, like the variable itself.
        assert_eq!(eval(&mut s, "ans * 3"), "10.00");
        assert_eq!(eval(&mut s, "90 min"), "1 hour, 30 minutes");
        // Explicit conversion keeps requested unit rather than human duration.
        assert_eq!(eval(&mut s, "90 min to s"), "5400.00 s");
        // Fractional durations preserve precision rather than truncating.
        assert_eq!(eval(&mut s, "1.5 s"), "1.50 s");
        let vars = print(command(&mut s, ":vars", false));
        assert_eq!(vars, "  ans = 1.50 s\n  x = 3.33");
        assert!(print(command(&mut s, ":vars all", false)).contains("pi = 3.14"));
        command(&mut s, ":unset x ans", false);
        assert!(s.calc.get_variable("x").is_none());
        // Bare aliases with arguments are expressions, so `exit = 5` assigns.
        assert_eq!(command(&mut s, "exit = 5", false), None);
        assert_eq!(command(&mut s, "quit", false), Some(Action::Quit));
    }

    #[test]
    fn results_are_numbered() {
        let mut s = session();
        assert_eq!(evaluate(&mut s, "2 + 3", true).unwrap().number, 1);
        assert_eq!(evaluate(&mut s, "x = 10", true).unwrap().number, 2);
        assert_eq!(eval(&mut s, "_1 * _2"), "50");
        assert_eq!(eval(&mut s, "_3 + 1"), "51");
        // Hidden from `:vars` unless asked for, in numeric order.
        assert!(!print(command(&mut s, ":vars", false)).contains("_1"));
        let all = print(command(&mut s, ":vars all", false));
        assert!(
            all.contains("  _1 = 5\n  _2 = 10\n  _3 = 50\n  _4 = 51"),
            "{all}"
        );
        // A reset starts the numbering again and clears `:copy` target.
        command(&mut s, ":reset", false);
        assert!(s.calc.get_variable("_1").is_none());
        assert!(matches!(
            command(&mut s, ":copy", false),
            Some(Action::Error(_))
        ));
        assert_eq!(evaluate(&mut s, "7", true).unwrap().number, 1);
        assert!(is_numbered("_12") && !is_numbered("_") && !is_numbered("_x"));
    }

    #[test]
    fn copy_takes_the_last_result_or_an_expression() {
        let mut s = session();
        s.grouping = true;
        eval(&mut s, "12345 m");
        // Copied without grouping, so it can be pasted back in.
        assert_eq!(
            command(&mut s, ":copy", false),
            Some(Action::Copy("12345 m".into()))
        );
        assert_eq!(
            command(&mut s, ":copy 2 * 3", false),
            Some(Action::Copy("6".into()))
        );
        assert!(matches!(
            command(&mut s, ":copy 2 +", false),
            Some(Action::Error(_))
        ));
    }

    #[test]
    fn grouping_is_for_numbers_only() {
        let mut s = session();
        s.grouping = true;
        let shown = evaluate(&mut s, "1234567 m", true).unwrap();
        assert!(shown.groupable);
        assert!(
            !evaluate(&mut s, "date(2026, 1, 1)", true)
                .unwrap()
                .groupable
        );
        assert!(!evaluate(&mut s, "100000 s", true).unwrap().groupable);
        assert_eq!(
            preview(&s, "1234567 m"),
            Some(Outcome::Value("1,234,567 m".into()))
        );
    }

    #[test]
    fn continued_lines_evaluate_as_one() {
        let mut s = session();
        assert_eq!(eval(&mut s, "max(1,\n2)"), "2");
        let err = evaluate(&mut s, "max(1,\nfoo)", true).unwrap_err();
        // The joined input is repeated so the carets have something to point at.
        assert_eq!(
            render_error(&err, false, true)
                .lines()
                .take(2)
                .collect::<Vec<_>>(),
            ["  max(1, foo)", "         ^^^"]
        );
    }

    #[test]
    fn errors_point_under_the_input() {
        let mut s = session();
        let err = evaluate(&mut s, "5 m + 3 s", true).unwrap_err();
        assert_eq!(
            render_error(&err, false, false),
            "      ^\nerror: cannot perform operation on incompatible dimensions\nnote: m + s"
        );
        // Spans in an assignment's right-hand side are relative to the whole line.
        let err = evaluate(&mut s, "y = 2 * foo(1)", true).unwrap_err();
        assert_eq!(
            render_error(&err, false, false).lines().next(),
            Some("          ^^^")
        );
        // Multi-byte characters before the problem count as one column each.
        let err = evaluate(&mut s, "€5 + # 2", true).unwrap_err();
        assert_eq!(
            render_error(&err, false, false).lines().next(),
            Some("       ^")
        );
    }

    #[test]
    fn preview_shows_what_enter_would() {
        let mut s = session();
        let value = |text: &str| Some(Outcome::Value(text.into()));
        assert_eq!(preview(&s, "14 m to ft"), value("45.93175853018372 ft"));
        assert_eq!(preview(&s, "y = 2 + 3"), value("5"));
        // Nothing for input it would only echo, unfinished input, units and commands.
        for line in [
            "5", "2 +", "sin(", "1 + foo", "s", ":set", "help", "", "y =",
        ] {
            assert_eq!(preview(&s, line), None, "{line}");
        }
        // Problems that are not just unfinished typing are reported.
        assert_eq!(
            preview(&s, "5 m + 3 s"),
            Some(Outcome::Problem(
                "cannot perform operation on incompatible dimensions".into()
            ))
        );
        assert!(matches!(
            preview(&s, "1 + foo * 2"),
            Some(Outcome::Problem(_))
        ));
        // Previewing never assigns.
        assert!(s.calc.get_variable("y").is_none());
        s.calc.set_variable("s", 2.0);
        assert_eq!(preview(&s, "s * 3"), value("6"));
    }
}
