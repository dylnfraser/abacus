//! Colours: two muted palettes, one for dark backgrounds and one for light, each in 24-bit
//! colour or its nearest 256-colour equivalent.

use std::cell::Cell;
use std::sync::OnceLock;

pub const RESET: &str = "\x1b[0m";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Number,
    Unit,
    Function,
    Operator,
    Keyword,
    Variable,
    #[cfg(feature = "date")]
    Date,
    Command,
    Error,
    /// The prompt, option values and other chrome.
    Accent,
    /// Secondary text: the live preview, notes, `=` signs.
    Muted,
    /// Carets and the `error:` label.
    ErrorMark,
    /// The live preview when the line has a problem.
    ErrorHint,
    /// Headings and results that are not highlighted by the engine.
    Strong,
    /// The bracket matching the one at the cursor.
    Bracket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

thread_local! {
    // Per thread (the shell has one), so tests can change it independently.
    static THEME: Cell<Theme> = const { Cell::new(Theme::Dark) };
}

pub fn set_theme(theme: Theme) {
    THEME.set(theme);
}

pub fn theme() -> Theme {
    THEME.get()
}

/// Whether the terminal says it shows 24-bit colour; otherwise the nearest of the 256 colours
/// is used, which every modern terminal (and macOS Terminal) supports.
fn truecolor() -> bool {
    static TRUECOLOR: OnceLock<bool> = OnceLock::new();
    *TRUECOLOR
        .get_or_init(|| std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor" || v == "24bit"))
}

impl Style {
    /// Zero-allocation static ANSI SGR sequence for `self` under the current theme and color depth.
    pub fn ansi(self) -> &'static str {
        match (theme(), truecolor(), self) {
            // Dark palette, 24-bit RGB
            (Theme::Dark, true, Style::Number) => "\x1b[38;2;229;192;123m",
            (Theme::Dark, true, Style::Unit) => "\x1b[38;2;180;160;229m",
            (Theme::Dark, true, Style::Function | Style::Accent) => "\x1b[38;2;125;184;232m",
            (Theme::Dark, true, Style::Command) => "\x1b[1;38;2;125;184;232m",
            (Theme::Dark, true, Style::Bracket) => "\x1b[1;4;38;2;125;184;232m",
            (Theme::Dark, true, Style::Operator) => "\x1b[38;2;138;143;152m",
            (Theme::Dark, true, Style::Keyword) => "\x1b[3;38;2;126;196;168m",
            (Theme::Dark, true, Style::Variable) => "\x1b[38;2;232;168;124m",
            #[cfg(feature = "date")]
            (Theme::Dark, true, Style::Date) => "\x1b[38;2;163;201;133m",
            (Theme::Dark, true, Style::Error) => "\x1b[4;38;2;224;108;117m",
            (Theme::Dark, true, Style::ErrorMark) => "\x1b[1;38;2;224;108;117m",
            (Theme::Dark, true, Style::ErrorHint) => "\x1b[38;2;176;92;100m",
            (Theme::Dark, true, Style::Muted) => "\x1b[38;2;107;112;121m",
            (Theme::Dark, true, Style::Strong) => "\x1b[1m",

            // Dark palette, 256-colour
            (Theme::Dark, false, Style::Number) => "\x1b[38;5;180m",
            (Theme::Dark, false, Style::Unit) => "\x1b[38;5;146m",
            (Theme::Dark, false, Style::Function | Style::Accent) => "\x1b[38;5;110m",
            (Theme::Dark, false, Style::Command) => "\x1b[1;38;5;110m",
            (Theme::Dark, false, Style::Bracket) => "\x1b[1;4;38;5;110m",
            (Theme::Dark, false, Style::Operator) => "\x1b[38;5;245m",
            (Theme::Dark, false, Style::Keyword) => "\x1b[3;38;5;115m",
            (Theme::Dark, false, Style::Variable) => "\x1b[38;5;216m",
            #[cfg(feature = "date")]
            (Theme::Dark, false, Style::Date) => "\x1b[38;5;150m",
            (Theme::Dark, false, Style::Error) => "\x1b[4;38;5;204m",
            (Theme::Dark, false, Style::ErrorMark) => "\x1b[1;38;5;204m",
            (Theme::Dark, false, Style::ErrorHint) => "\x1b[38;5;131m",
            (Theme::Dark, false, Style::Muted) => "\x1b[38;5;242m",
            (Theme::Dark, false, Style::Strong) => "\x1b[1m",

            // Light palette, 24-bit RGB
            (Theme::Light, true, Style::Number) => "\x1b[38;2;163;104;0m",
            (Theme::Light, true, Style::Unit) => "\x1b[38;2;118;78;190m",
            (Theme::Light, true, Style::Function | Style::Accent) => "\x1b[38;2;31;111;178m",
            (Theme::Light, true, Style::Command) => "\x1b[1;38;2;31;111;178m",
            (Theme::Light, true, Style::Bracket) => "\x1b[1;4;38;2;31;111;178m",
            (Theme::Light, true, Style::Operator) => "\x1b[38;2;110;116;126m",
            (Theme::Light, true, Style::Keyword) => "\x1b[3;38;2;22;128;99m",
            (Theme::Light, true, Style::Variable) => "\x1b[38;2;184;88;28m",
            #[cfg(feature = "date")]
            (Theme::Light, true, Style::Date) => "\x1b[38;2;64;128;38m",
            (Theme::Light, true, Style::Error) => "\x1b[4;38;2;196;40;52m",
            (Theme::Light, true, Style::ErrorMark) => "\x1b[1;38;2;196;40;52m",
            (Theme::Light, true, Style::ErrorHint) => "\x1b[38;2;190;100;108m",
            (Theme::Light, true, Style::Muted) => "\x1b[38;2;138;143;153m",
            (Theme::Light, true, Style::Strong) => "\x1b[1m",

            // Light palette, 256-colour
            (Theme::Light, false, Style::Number) => "\x1b[38;5;130m",
            (Theme::Light, false, Style::Unit) => "\x1b[38;5;97m",
            (Theme::Light, false, Style::Function | Style::Accent) => "\x1b[38;5;25m",
            (Theme::Light, false, Style::Command) => "\x1b[1;38;5;25m",
            (Theme::Light, false, Style::Bracket) => "\x1b[1;4;38;5;25m",
            (Theme::Light, false, Style::Operator) => "\x1b[38;5;243m",
            (Theme::Light, false, Style::Keyword) => "\x1b[3;38;5;29m",
            (Theme::Light, false, Style::Variable) => "\x1b[38;5;166m",
            #[cfg(feature = "date")]
            (Theme::Light, false, Style::Date) => "\x1b[38;5;64m",
            (Theme::Light, false, Style::Error) => "\x1b[4;38;5;160m",
            (Theme::Light, false, Style::ErrorMark) => "\x1b[1;38;5;160m",
            (Theme::Light, false, Style::ErrorHint) => "\x1b[38;5;167m",
            (Theme::Light, false, Style::Muted) => "\x1b[38;5;245m",
            (Theme::Light, false, Style::Strong) => "\x1b[1m",
        }
    }
}

/// `text` in `style`, or as it is when colour is off.
pub fn paint(color: bool, style: Style, text: &str) -> String {
    if color {
        let ansi = style.ansi();
        let mut out = String::with_capacity(ansi.len() + text.len() + RESET.len());
        out.push_str(ansi);
        out.push_str(text);
        out.push_str(RESET);
        out
    } else {
        text.to_string()
    }
}
