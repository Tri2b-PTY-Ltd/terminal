//! Launch an isolated tmux session inside the terminal PTY.

use std::io;
use std::process::{self, Command};

use alacritty_terminal::tty::Shell;

use crate::config::ui_config::Program;

pub fn shell(window_id: u64, program: Option<&Program>) -> io::Result<Shell> {
    let output = Command::new("tmux").arg("-V").output().map_err(|err| {
        io::Error::new(err.kind(), format!("Could not run tmux (required by --tmux): {err}"))
    })?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !supports_hover(&version) {
        return Err(io::Error::other(format!(
            "--tmux requires tmux 3.7 or newer for focus-follows-mouse (version check returned {:?})",
            version.trim(),
        )));
    }

    let socket = format!("alacritty-{}-{window_id}", process::id());
    Ok(Shell::new(String::from("tmux"), session_args(socket, program)))
}

fn session_args(socket: String, program: Option<&Program>) -> Vec<String> {
    let mut args = vec![String::from("-L"), socket];
    args.extend(
        [
            "-f",
            "/dev/null",
            "start-server",
            ";",
            "set-option",
            "-g",
            "mouse",
            "on",
            ";",
            "set-option",
            "-g",
            "focus-follows-mouse",
            "on",
            ";",
            "set-option",
            "-s",
            "exit-unattached",
            "on",
            ";",
            "new-session",
        ]
        .map(String::from),
    );

    if let Some(program) = program {
        // tmux invokes a shell for a single command argument. Pass multiple arguments so
        // executable names and arguments are forwarded literally.
        args.extend(["--", "/bin/sh", "-c", "exec \"$@\"", "alacritty"].map(String::from));
        args.extend(
            std::iter::once(program.program())
                .chain(program.args().iter().map(String::as_str))
                .map(|arg| match arg.strip_suffix(';') {
                    // tmux treats a trailing semicolon as a command separator.
                    Some(prefix) => format!("{prefix}\\;"),
                    None => arg.to_owned(),
                }),
        );
    }

    args
}

fn supports_hover(version: &str) -> bool {
    let Some(version) = version.trim().strip_prefix("tmux ") else { return false };
    let Some((major, minor)) = version.split_once('.') else { return false };
    let minor = minor.trim_end_matches(|ch: char| !ch.is_ascii_digit());
    matches!((major.parse::<u32>(), minor.parse::<u32>()), (Ok(major), Ok(minor)) if (major, minor) >= (3, 7))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_requires_tmux_3_7() {
        for version in ["tmux 3.7", "tmux 3.7a\n", "tmux 3.10", "tmux 4.0"] {
            assert!(supports_hover(version), "{version}");
        }
        for version in ["tmux 3.5a", "tmux 3.6b", "tmux next", ""] {
            assert!(!supports_hover(version), "{version}");
        }
    }

    #[test]
    fn session_preserves_command_arguments() {
        let program = Program::WithArgs {
            program: String::from("printf"),
            args: ["%s", "a b", "literal;", ""].map(String::from).to_vec(),
        };
        let args = session_args(String::from("test"), Some(&program));
        assert!(
            args.ends_with(
                &[
                    "--",
                    "/bin/sh",
                    "-c",
                    "exec \"$@\"",
                    "alacritty",
                    "printf",
                    "%s",
                    "a b",
                    "literal\\;",
                    "",
                ]
                .map(String::from)
            )
        );
    }
}
