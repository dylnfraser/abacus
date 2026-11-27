//! Colours: two muted palettes, one for dark backgrounds and one for light, each in 24-bit
//! colour or its nearest 256-colour equivalent.

use std::cell::Cell;
use std::fmt::Write as _;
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

/// A colour as 24-bit RGB and as the nearest of the 256 colours.
type Colour = ((u8, u8, u8), u8);

/// Soft tones for a dark background.
fn dark(style: Style) -> Option<Colour> {
    Some(match style {
        Style::Number => ((229, 192, 123), 180),
        Style::Unit => ((180, 160, 229), 146),
        Style::Function | Style::Command | Style::Accent | Style::Bracket => ((125, 184, 232), 110),
        Style::Operator => ((138, 143, 152), 245),
        Style::Keyword => ((126, 196, 168), 115),
        Style::Variable => ((232, 168, 124), 216),
        Style::Date => ((163, 201, 133), 150),
        Style::Error | Style::ErrorMark => ((224, 108, 117), 204),
        Style::ErrorHint => ((176, 92, 100), 131),
        Style::Muted => ((107, 112, 121), 242),
        Style::Strong => return None,
    })
}

/// The same hues, deeper, for a light background.
fn light(style: Style) -> Option<Colour> {
    Some(match style {
        Style::Number => ((163, 104, 0), 130),
        Style::Unit => ((118, 78, 190), 97),
        Style::Function | Style::Command | Style::Accent | Style::Bracket => ((31, 111, 178), 25),
        Style::Operator => ((110, 116, 126), 243),
        Style::Keyword => ((22, 128, 99), 29),
        Style::Variable => ((184, 88, 28), 166),
        Style::Date => ((64, 128, 38), 64),
        Style::Error | Style::ErrorMark => ((196, 40, 52), 160),
        Style::ErrorHint => ((190, 100, 108), 167),
        Style::Muted => ((138, 143, 153), 245),
        Style::Strong => return None,
    })
}

impl Style {
    pub fn ansi(self) -> String {
        let attrs = match self {
            Style::Keyword => "3",
            Style::Command | Style::ErrorMark | Style::Strong => "1",
            Style::Error => "4",
            Style::Bracket => "1;4",
            _ => "",
        };
        let colour = match theme() {
            Theme::Dark => dark(self),
            Theme::Light => light(self),
        };
        let mut out = format!("\x1b[{attrs}");
        if let Some(((r, g, b), index)) = colour {
            if !attrs.is_empty() {
                out.push(';');
            }
            if truecolor() {
                let _ = write!(out, "38;2;{r};{g};{b}");
            } else {
                let _ = write!(out, "38;5;{index}");
            }
        }
        out.push('m');
        out
    }
}

/// `text` in `style`, or as it is when colour is off.
pub fn paint(color: bool, style: Style, text: &str) -> String {
    if color {
        format!("{}{text}{RESET}", style.ansi())
    } else {
        text.to_string()
    }
}
