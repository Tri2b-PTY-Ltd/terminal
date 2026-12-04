//! Launch an isolated tmux session inside the terminal PTY.

use std::io;
use std::path::Path;
use std::process::{self, Command};

use alacritty_terminal::tty::Shell;

use crate::config::ui_config::Program;

pub fn shell(
    window_id: u64,
    command: Option<&Program>,
    configured_shell: Option<&Program>,
) -> io::Result<Shell> {
    #[cfg(target_os = "macos")]
    let executable = executable()?;
    #[cfg(not(target_os = "macos"))]
    let executable = String::from("tmux");

    let output = Command::new(&executable).arg("-V").output().map_err(|err| {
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
    #[cfg(target_os = "macos")]
    let clipboard = macos_clipboard_config();
    #[cfg(not(target_os = "macos"))]
    let clipboard: Option<String> = None;
    let args = session_args(socket, pane_program(command, configured_shell), clipboard.as_deref());
    Ok(Shell::new(executable, args))
}

/// Launch Services may provide only the system PATH, without Homebrew.
#[cfg(target_os = "macos")]
fn executable() -> io::Result<String> {
    use std::env;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    let path = env::var_os("PATH").unwrap_or_default();
    let mut directories: Vec<_> = env::split_paths(&path).collect();
    directories.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);

    for directory in directories {
        let candidate = directory.join("tmux");
        if candidate.metadata().is_ok_and(|metadata| {
            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
        }) {
            // Keep a stable executable path for both the version check and PTY.
            let candidate = std::path::absolute(candidate)?;
            return candidate.into_os_string().into_string().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "tmux executable path is not valid UTF-8")
            });
        }
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "Could not find tmux (required by --tmux) in PATH, /opt/homebrew/bin or /usr/local/bin",
    ))
}

// A configured tmux shell is already satisfied by --tmux. Leave explicit CLI
// commands alone, including an intentional nested tmux invocation.
fn pane_program<'a>(
    command: Option<&'a Program>,
    configured_shell: Option<&'a Program>,
) -> Option<&'a Program> {
    command.or_else(|| {
        configured_shell.filter(|program| {
            Path::new(program.program()).file_name().is_none_or(|name| name != "tmux")
        })
    })
}

/// Only load the explicitly installed clipboard bridge, not the user's full tmux config.
#[cfg(target_os = "macos")]
fn macos_clipboard_config() -> Option<String> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    if !home.is_absolute() {
        return None;
    }
    let config = home.join(".local/share/tri2b-terminal/ssh-image-paste/tmux.conf");
    if config.is_file() { config.into_os_string().into_string().ok() } else { None }
}

fn session_args(
    socket: String,
    program: Option<&Program>,
    clipboard_config: Option<&str>,
) -> Vec<String> {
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
            "set-option",
            "-s",
            "set-clipboard",
            "on",
            ";",
            "set-option",
            "-s",
            "get-clipboard",
            "off",
            ";",
        ]
        .map(String::from),
    );

    if let Some(config) = clipboard_config {
        // The private pane server uses -f /dev/null and never sees the User0 binding
        // from ~/.tmux.conf. Load the clipboard-only config before it receives input.
        args.extend(["source-file", "-q", "--", config, ";"].map(String::from));
    }
    // Hide the status row only on Triterm's private tmux server.
    args.extend(["set-option", "-g", "status", "off", ";", "new-session"].map(String::from));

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
    fn status_is_disabled_before_creating_session() {
        for config in [None, Some("/tmp/triterm clipboard.conf")] {
            let args = session_args(String::from("status-test"), None, config);
            assert_eq!(
                &args[args.len() - 6..],
                ["set-option", "-g", "status", "off", ";", "new-session"],
            );
            assert!(!args.iter().any(|arg| arg == "MouseDown1StatusRight"));
        }
    }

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
    fn clipboard_options_precede_session() {
        let args = session_args(String::from("clipboard-test"), None, None);
        let session = args.iter().position(|arg| arg == "new-session").unwrap();
        for option in [
            ["set-option", "-s", "set-clipboard", "on", ";"],
            ["set-option", "-s", "get-clipboard", "off", ";"],
        ] {
            assert!(args[..session].windows(option.len()).any(|args| args == option));
        }
        assert_eq!(args[session..], ["new-session"]);
    }

    #[test]
    fn installed_clipboard_bridge_precedes_session_without_loading_general_config() {
        let bridge = "/Users/Example User/.local/share/tri2b-terminal/ssh-image-paste/tmux.conf";
        let args = session_args(String::from("clipboard-test"), None, Some(bridge));
        assert_eq!(&args[..4], ["-L", "clipboard-test", "-f", "/dev/null"]);
        assert!(
            args.ends_with(
                &[
                    "source-file", "-q", "--", bridge, ";", "set-option", "-g", "status", "off",
                    ";", "new-session",
                ]
                .map(String::from),
            )
        );
        let args = session_args(String::from("clipboard-test"), None, None);
        assert!(!args.iter().any(|arg| arg == "source-file"));
    }

    #[test]
    fn configured_tmux_does_not_nest() {
        for program in ["tmux", "/usr/local/bin/tmux"] {
            let configured = Program::WithArgs {
                program: String::from(program),
                args: vec![String::from("new-session")],
            };
            assert_eq!(pane_program(None, Some(&configured)), None);
            assert_eq!(pane_program(Some(&configured), Some(&configured)), Some(&configured));
        }
        let shell = Program::Just(String::from("/bin/zsh"));
        assert_eq!(pane_program(None, Some(&shell)), Some(&shell));
        let command = Program::Just(String::from("printf"));
        assert_eq!(pane_program(Some(&command), Some(&shell)), Some(&command));
        assert_eq!(pane_program(None, None), None);
    }

    #[test]
    fn session_preserves_command_arguments() {
        let program = Program::WithArgs {
            program: String::from("printf"),
            args: ["%s", "a b", "literal;", ""].map(String::from).to_vec(),
        };
        let args = session_args(String::from("test"), Some(&program), None);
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
