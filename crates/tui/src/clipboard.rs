//! Terminal clipboard support via OSC 52 (works seamlessly over SSH and inside
//! tmux/screen), with optional fallback to local clipboard tools when available.

use std::io::Write as _;
use std::process::{Command, Stdio};

use base64::Engine as _;

/// Copies `text` to the user's clipboard. Always emits OSC 52 to the controlling
/// terminal (so SSH sessions copy straight to the client machine's clipboard),
/// and additionally tries local clipboard utilities if installed.
pub fn copy_to_clipboard(text: &str) -> bool {
    let osc_ok = write_osc52(text).is_ok();
    let local_ok = try_local_clipboard(text);
    osc_ok || local_ok
}

fn write_osc52(text: &str) -> std::io::Result<()> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let seq = if std::env::var_os("TMUX").is_some() {
        // tmux passthrough wrapper for OSC 52
        format!("\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")
    } else if std::env::var("TERM").is_ok_and(|t| t.starts_with("screen")) {
        // GNU screen DCS passthrough
        format!("\x1bP\x1b]52;c;{encoded}\x07\x1b\\")
    } else {
        format!("\x1b]52;c;{encoded}\x07")
    };
    let mut out = std::io::stdout().lock();
    out.write_all(seq.as_bytes())?;
    out.flush()
}

fn try_local_clipboard(text: &str) -> bool {
    #[cfg(unix)]
    {
        let candidates: &[(&str, &[&str])] = &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("pbcopy", &[]),
        ];
        for &(bin, args) in candidates {
            if matches!(
                (bin, std::env::var_os("WAYLAND_DISPLAY"), std::env::var_os("DISPLAY")),
                ("wl-copy", None, _) | ("xclip" | "xsel", _, None)
            ) {
                continue;
            }
            if let Ok(mut child) = Command::new(bin)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    return true;
                }
            }
        }
        false
    }
    #[cfg(windows)]
    {
        if let Ok(mut child) = Command::new("clip")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            return child.wait().is_ok_and(|s| s.success());
        }
        false
    }
}
