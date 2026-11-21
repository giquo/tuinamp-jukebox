//! The system clipboard, through the usual command-line tools: whichever
//! of them is installed (`wl-copy` / `wl-paste` on Wayland, `xclip` or
//! `xsel` on X11, `termux-clipboard-*` on Termux, `pbcopy` / `pbpaste` on
//! macOS, `clip.exe` / PowerShell on Windows).
//!
//! Copying falls back to OSC 52, the escape sequence that asks the
//! terminal itself to set the clipboard (works over SSH; inside tmux only
//! with `set-clipboard on`). There's no such fallback for reading: a
//! terminal paste (Ctrl+Shift+V) still arrives as a paste event.

use std::{
    io::{self, Write},
    process::{Command, Stdio},
};

/// (program, args) to try in order, for copying and for reading.
fn copiers() -> Vec<(&'static str, &'static [&'static str])> {
    let mut v: Vec<(&str, &[&str])> = vec![("termux-clipboard-set", &[])];
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        v.push(("wl-copy", &[]));
    }
    v.extend([
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
        ("pbcopy", &[][..]),
        ("clip.exe", &[][..]),
    ]);
    v
}

fn pasters() -> Vec<(&'static str, &'static [&'static str])> {
    let mut v: Vec<(&str, &[&str])> = vec![("termux-clipboard-get", &[])];
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        v.push(("wl-paste", &["--no-newline"]));
    }
    v.extend([
        ("xclip", &["-selection", "clipboard", "-o"][..]),
        ("xsel", &["--clipboard", "--output"][..]),
        ("pbpaste", &[][..]),
        ("powershell.exe", &["-NoProfile", "-Command", "Get-Clipboard"][..]),
    ]);
    v
}

/// Put `text` on the clipboard. Tries the tools first, then OSC 52;
/// says which way it went, or `Err` if nothing could even be tried.
pub fn copy(text: &str) -> Result<&'static str, String> {
    for (prog, args) in copiers() {
        // stdout/stderr to null: xclip and wl-copy leave a process behind
        // that holds the clipboard, and it would keep a pipe open forever.
        let Ok(mut child) = Command::new(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let wrote = child.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|s| s.success()) && wrote {
            return Ok(prog);
        }
    }
    osc52(text).map(|()| "the terminal (OSC 52)").map_err(|e| t!("can't reach the clipboard: {e}", e = e))
}

/// What's on the clipboard, from the first tool that works.
pub fn paste() -> Result<String, String> {
    let mut tried = false;
    for (prog, args) in pasters() {
        let Ok(out) = Command::new(prog).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() else {
            continue;
        };
        tried = true;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
    }
    Err(if tried {
        t!("the clipboard is empty or holds no text").into()
    } else {
        t!("no clipboard tool found (wl-paste, xclip or xsel); paste with Ctrl+Shift+V instead").into()
    })
}

/// OSC 52: `ESC ] 52 ; c ; <base64> BEL`. It's invisible, so it can go
/// out between two frames of the TUI.
fn osc52(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
    out.flush()
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            s.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
