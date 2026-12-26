//! The clipboard, through the program each system has for it. On Windows: see
//! `windows_clipboard.rs`.

use std::io::Write;
use std::process::{Command, Stdio};

/// Put text on the clipboard with what the system has for it.
///
/// pbcopy on macOS, told its input is UTF-8. Elsewhere the first of wl-copy, xclip and
/// xsel that takes the text: wl-copy is installed on many X11 desktops too, where it
/// fails, so a tool that fails passes the text on to the next.
pub fn copy_text(text: &str) -> Result<(), String> {
    copy_with(TOOLS, |program, args| pipe_to(tool(program, args), text))
}

/// A program and its arguments.
type Tool = (&'static str, &'static [&'static str]);

#[cfg(target_os = "macos")]
const TOOLS: &[Tool] = &[("pbcopy", &[])];
#[cfg(not(target_os = "macos"))]
const TOOLS: &[Tool] = LINUX_TOOLS;
#[cfg(any(test, not(target_os = "macos")))]
const LINUX_TOOLS: &[Tool] = &[
    ("wl-copy", &[]),
    ("xclip", &["-selection", "clipboard"]),
    ("xsel", &["--clipboard", "--input"]),
];

/// pbcopy reads its input in the locale's encoding. An app started from the Finder has
/// no LANG, and UTF-8 is then read as Mac Roman: 中文 comes out as mojibake.
#[cfg(target_os = "macos")]
const CLIPBOARD_LOCALE: &[(&str, &str)] = &[("LC_ALL", "en_US.UTF-8")];
/// The Linux tools pass bytes through, and a locale named here may not be installed.
#[cfg(not(target_os = "macos"))]
const CLIPBOARD_LOCALE: &[(&str, &str)] = &[];

/// Try each tool with `run` until one takes the text. One that is missing or fails
/// passes it on; the last failure is the error.
fn copy_with(
    candidates: &[Tool],
    mut run: impl FnMut(&str, &[&str]) -> Result<(), String>,
) -> Result<(), String> {
    let mut last = "沒有可用的剪貼簿工具".to_string();
    for (program, args) in candidates {
        match run(program, args) {
            Ok(()) => return Ok(()),
            Err(err) => last = format!("{program}：{err}"),
        }
    }
    Err(last)
}

/// One tool's command: its arguments, the locale it reads its input in, a pipe for it.
fn tool(program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(CLIPBOARD_LOCALE.iter().copied())
        .stdin(Stdio::piped());
    command
}

/// Start `command`, write `text` to its stdin, close it, and wait for the tool.
fn pipe_to(mut command: Command, text: &str) -> Result<(), String> {
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // stdin is dropped at the end of the closure: that closes it, the end of the text.
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(text.as_bytes()));
    // Waited for even when the write failed. A tool that exits at once (wl-copy with no
    // Wayland) breaks the pipe, and a child never waited for stays a zombie.
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(status.to_string());
    }
    match written {
        Some(Err(e)) => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The clipboard tests start no process. A child started while another test opens a
    // socket can inherit it on macOS (no SOCK_CLOEXEC there, so the flag is set a moment
    // after the socket exists) and hold the instance tests' port.

    #[test]
    fn copy_passes_a_missing_or_failing_tool_on_to_the_next() {
        let mut tried = Vec::new();
        let copied = copy_with(LINUX_TOOLS, |program, _| {
            tried.push(program.to_string());
            match program {
                // An X11 desktop with wl-clipboard installed.
                "wl-copy" => Err("exit status: 1".into()),
                "xclip" => Err("No such file or directory (os error 2)".into()),
                _ => Ok(()),
            }
        });
        assert_eq!(copied, Ok(()));
        assert_eq!(tried, ["wl-copy", "xclip", "xsel"]);
    }

    #[test]
    fn copy_stops_at_the_first_tool_that_takes_it() {
        let mut tried = Vec::new();
        let copied = copy_with(LINUX_TOOLS, |program, _| {
            tried.push(program.to_string());
            Ok(())
        });
        assert_eq!(copied, Ok(()));
        assert_eq!(tried, ["wl-copy"]);
    }

    #[test]
    fn copy_reports_the_last_tool_that_failed() {
        let copied = copy_with(LINUX_TOOLS, |program, _| Err(format!("{program} failed")));
        assert_eq!(copied, Err("xsel：xsel failed".to_string()));
        assert_eq!(
            copy_with(&[], |_, _| Ok(())),
            Err("沒有可用的剪貼簿工具".to_string())
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pbcopy_is_told_its_input_is_utf8() {
        use std::ffi::OsStr;
        let command = tool("pbcopy", &[]);
        let envs: Vec<_> = command.get_envs().collect();
        assert!(
            envs.contains(&(OsStr::new("LC_ALL"), Some(OsStr::new("en_US.UTF-8")))),
            "{envs:?}"
        );
    }
}
