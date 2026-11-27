//! Talking to the terminal beyond colour: the window title, shell-integration marks, the
//! clipboard, and asking what colour the background is. Terminals ignore sequences they do
//! not know, so all of this is harmless where unsupported.

use std::io::Write;

fn emit(sequence: &str) {
    let mut out = std::io::stdout();
    let _ = out.write_all(sequence.as_bytes());
    let _ = out.flush();
}

/// Saves the window title and sets it to `title`.
pub fn push_title(title: &str) {
    emit(&format!("\x1b[22;0t\x1b]0;{title}\x07"));
}

/// Restores the title saved by [`push_title`].
pub fn pop_title() {
    emit("\x1b[23;0t");
}

/// RAII guard that pushes a window title on construction and always restores it on drop.
pub struct TitleGuard(bool);

impl TitleGuard {
    pub fn push_if(interactive: bool, title: &str) -> Self {
        if interactive {
            push_title(title);
        }
        Self(interactive)
    }
}

impl Drop for TitleGuard {
    fn drop(&mut self) {
        if self.0 {
            pop_title();
        }
    }
}

// Shell-integration marks (OSC 133), which let terminals such as iTerm2, WezTerm, Ghostty and
// kitty jump between prompts and select a result.

/// A prompt is about to be shown.
pub fn mark_prompt() {
    emit("\x1b]133;A\x07");
}

/// The line was entered; its output follows.
pub fn mark_output() {
    emit("\x1b]133;C\x07");
}

/// The output is complete; `ok` is false after an error.
pub fn mark_done(ok: bool) {
    emit(if ok {
        "\x1b]133;D;0\x07"
    } else {
        "\x1b]133;D;1\x07"
    });
}

/// Puts `text` on the clipboard: with `pbcopy` on a local Mac, otherwise by asking the
/// terminal (OSC 52), which also works over SSH in most terminals.
pub fn copy(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if std::env::var_os("SSH_TTY").is_none() {
        use std::process::{Command, Stdio};
        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run pbcopy: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| format!("could not write to pbcopy: {e}"))?;
        }
        let status = child.wait().map_err(|e| format!("pbcopy failed: {e}"))?;
        if !status.success() {
            return Err(format!("pbcopy exited with {status}"));
        }
        return Ok(());
    }
    emit(&format!("\x1b]52;c;{}\x07", base64(text.as_bytes())));
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Interprets the background colour index from `COLORFGBG` (both 16-colour and 256-colour).
fn ansi_bg_is_light(bg: u8) -> bool {
    match bg {
        // Standard 16-colour palette: 7 (light gray) and 9..=15 (bright colours) are light.
        0..=15 => bg == 7 || bg >= 9,
        // 6x6x6 RGB colour cube (indices 16..=231): compute perceptual luminance.
        16..=231 => {
            let idx = bg - 16;
            let r = f64::from(idx / 36) / 5.0;
            let g = f64::from((idx / 6) % 6) / 5.0;
            let b = f64::from(idx % 6) / 5.0;
            0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5
        }
        // 24-step grayscale ramp (232 = dark charcoal .. 255 = near white).
        232..=255 => bg >= 244,
    }
}

/// Whether the terminal background is light: from `COLORFGBG` if the terminal sets it,
/// otherwise by asking the terminal (OSC 11). `None` if it cannot be told.
pub fn background_is_light() -> Option<bool> {
    if let Ok(value) = std::env::var("COLORFGBG") {
        let bg: u8 = value.rsplit(';').next()?.parse().ok()?;
        return Some(ansi_bg_is_light(bg));
    }
    let (r, g, b) = query_background()?;
    Some(0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5)
}

/// The background colour as fractions of full intensity, as the terminal reports it.
#[cfg(unix)]
fn query_background() -> Option<(f64, f64, f64)> {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::process::{Command, Stdio};

    let tty = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .ok()?;
    let stty = |args: &[&str]| -> Option<String> {
        let output = Command::new("stty")
            .args(args)
            .stdin(tty.try_clone().ok()?)
            .stderr(Stdio::null())
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    let saved = stty(&["-g"])?;
    // Unbuffered and silent, with reads giving up after 0.2 s of quiet.
    stty(&["-icanon", "-echo", "min", "0", "time", "2"])?;
    let reply = (|| {
        let mut tty: &File = &tty;
        // Ask for the background, then for the device attributes: every terminal answers the
        // second, so its reply marks the end even when the first goes unanswered.
        tty.write_all(b"\x1b]11;?\x1b\\\x1b[c").ok()?;
        tty.flush().ok()?;
        let mut reply = Vec::new();
        let mut chunk = [0u8; 256];
        while reply.len() < 4096 {
            let n = tty.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            reply.extend_from_slice(&chunk[..n]);
            if answered_attributes(&reply) {
                break;
            }
        }
        Some(reply)
    })();
    stty(&[&saved]);
    parse_background(&String::from_utf8_lossy(&reply?))
}

#[cfg(not(unix))]
fn query_background() -> Option<(f64, f64, f64)> {
    None
}

/// Whether `reply` ends with a device-attributes answer (`ESC [ ? ... c`).
fn answered_attributes(reply: &[u8]) -> bool {
    reply
        .windows(3)
        .rposition(|w| w == b"\x1b[?")
        .is_some_and(|at| reply[at..].contains(&b'c'))
}

/// Reads `rgb:RRRR/GGGG/BBBB` (each 1–4 hex digits) out of an OSC 11 reply.
fn parse_background(reply: &str) -> Option<(f64, f64, f64)> {
    let rest = &reply[reply.find("rgb:")? + 4..];
    let end = rest.find(['\x07', '\x1b']).unwrap_or(rest.len());
    let mut parts = rest[..end].split('/').map(|hex| {
        let value = u32::from_str_radix(hex, 16).ok()?;
        let max = (1u32 << (4 * hex.len().clamp(1, 4))) - 1;
        Some(f64::from(value) / f64::from(max))
    });
    Some((parts.next()??, parts.next()??, parts.next()??))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("45.9 ft €".as_bytes()), "NDUuOSBmdCDigqw=");
    }

    #[test]
    fn background_replies_are_read() {
        let reply = "\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b[?62;22c";
        assert_eq!(parse_background(reply), Some((1.0, 1.0, 1.0)));
        assert!(answered_attributes(reply.as_bytes()));
        let (r, _, _) = parse_background("\x1b]11;rgb:1e/1e/2e\x07").unwrap();
        assert!((r - 30.0 / 255.0).abs() < 1e-9);
        assert_eq!(parse_background("\x1b[?62c"), None);
        assert!(!answered_attributes(b"\x1b]11;rgb:0/0/0\x07"));
    }

    #[test]
    fn ansi_256_colour_backgrounds_are_classified_correctly() {
        assert!(!ansi_bg_is_light(0));
        assert!(ansi_bg_is_light(7));
        assert!(ansi_bg_is_light(15));
        assert!(!ansi_bg_is_light(16)); // black in 6x6x6 cube
        assert!(ansi_bg_is_light(231)); // white in 6x6x6 cube
        assert!(!ansi_bg_is_light(232)); // dark gray
        assert!(!ansi_bg_is_light(236)); // dark gray
        assert!(ansi_bg_is_light(255)); // near white
    }
}
