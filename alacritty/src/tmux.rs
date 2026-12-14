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

    let socket = socket_name(window_id);
    #[cfg(target_os = "macos")]
    let clipboard = macos_clipboard_config();
    #[cfg(not(target_os = "macos"))]
    let clipboard: Option<String> = None;
    let args = session_args(socket, pane_program(command, configured_shell), clipboard.as_deref());
    Ok(Shell::new(executable, args))
}

fn socket_name(window_id: u64) -> String {
    format!("alacritty-{}-{window_id}", process::id())
}

/// Return true when closing the last pane of the attached session.
pub fn close_focused_pane(window_id: u64) -> io::Result<bool> {
    #[cfg(target_os = "macos")]
    let executable = executable()?;
    #[cfg(not(target_os = "macos"))]
    let executable = String::from("tmux");

    close_pane(&socket_name(window_id), |args| {
        let output = Command::new(&executable).args(args).output()?;
        if !output.status.success() {
            return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    })
}

fn close_pane(socket: &str, mut run: impl FnMut(&[&str]) -> io::Result<String>) -> io::Result<bool> {
    // The private server belongs to this terminal window. Require exactly one attached
    // client so a detached session or an unexpected second client cannot be selected.
    let clients = run(&[
        "-L",
        socket,
        "list-clients",
        "-F",
        "#{pane_id} #{session_windows} #{window_panes}",
    ])?;
    let mut lines = clients.lines();
    let mut fields = lines.next().unwrap_or_default().split_whitespace();
    let pane = fields.next().unwrap_or_default();
    let windows = fields.next().and_then(|count| count.parse::<std::num::NonZeroU32>().ok());
    let panes = fields.next().and_then(|count| count.parse::<std::num::NonZeroU32>().ok());
    let (Some(windows), Some(panes)) = (windows, panes) else {
        return Err(io::Error::other("Could not identify the window's focused tmux pane"));
    };
    if lines.next().is_some()
        || fields.next().is_some()
        || !pane.starts_with('%')
        || pane.len() < 2
        || !pane[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(io::Error::other("Could not identify the window's focused tmux pane"));
    }

    // Use the pane ID captured above, never tmux's implicit most-recent session.
    // Killing the final pane exits its session and the attached PTY client.
    run(&["-L", socket, "kill-pane", "-t", pane])?;
    Ok(windows.get() == 1 && panes.get() == 1)
}

/// Run only against the private server belonging to a Triterm window.
fn menu_run(window_id: u64, args: &[&str]) -> io::Result<String> {
    #[cfg(target_os = "macos")]
    let executable = executable()?;
    #[cfg(not(target_os = "macos"))]
    let executable = String::from("tmux");
    let output =
        Command::new(executable).args(["-L", &socket_name(window_id)]).args(args).output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn menu_entries(window: winit::window::WindowId) -> io::Result<Vec<crate::menu::Entry>> {
    let id = window.into();
    let panes = menu_run(id, &["list-panes", "-a", "-F",
        "#{pane_id}\t#{session_name}:#{window_index}.#{pane_index}\t#{pane_title}\t#{pane_current_path}\t#{pane_current_command}"])?;
    let mut entries = Vec::new();
    for line in panes.lines().take(128) {
        let mut fields = line.splitn(2, '\t');
        let pane = fields.next().unwrap_or_default();
        if !valid_pane(pane) {
            continue;
        }
        let metadata = fields.next().unwrap_or_default();
        let capture = menu_run(id, &["capture-pane", "-p", "-t", pane, "-S", "-2000"])?;
        entries.push(crate::menu::Entry {
            label: format!("Pane: {}", metadata.replace('\t', " | ")),
            context: capture,
            target: crate::menu::Target::Pane(window, pane.into()),
        });
    }
    Ok(entries)
}

fn valid_pane(pane: &str) -> bool {
    pane.starts_with('%') && pane.len() > 1 && pane[1..].bytes().all(|byte| byte.is_ascii_digit())
}

pub fn menu_command(window_id: u64, pane: Option<&str>, command: &str) -> io::Result<()> {
    let focused;
    let pane = match pane {
        Some(pane) => pane,
        None => {
            focused = menu_run(window_id, &["list-clients", "-F", "#{pane_id}"])?;
            let mut clients = focused.lines();
            let pane = clients.next().unwrap_or_default();
            if clients.next().is_some() {
                return Err(io::Error::other("Ambiguous attached tmux client"));
            }
            pane
        },
    };
    if !valid_pane(pane) {
        return Err(io::Error::other("No focused tmux pane"));
    }
    match command {
        "focus" => {
            // Resolve the session/window by immutable pane ID. A stale ID fails
            // instead of falling back to a different pane or session.
            let session =
                menu_run(window_id, &["display-message", "-p", "-t", pane, "#{session_id}"])?;
            menu_run(window_id, &["switch-client", "-t", session.trim()])?;
            menu_run(window_id, &["select-window", "-t", pane])?;
            menu_run(window_id, &["select-pane", "-t", pane])?;
        },
        "split-h" => {
            menu_run(window_id, &["split-window", "-h", "-t", pane])?;
        },
        "split-v" => {
            menu_run(window_id, &["split-window", "-v", "-t", pane])?;
        },
        "zoom" => {
            menu_run(window_id, &["resize-pane", "-Z", "-t", pane])?;
        },
        "close" => {
            menu_run(window_id, &["kill-pane", "-t", pane])?;
        },
        _ => return Err(io::Error::other("Unknown menu action")),
    }
    Ok(())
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
    fn menu_snapshots_and_actions_use_private_exact_panes() {
        if Command::new("tmux").arg("-V").output().is_err() {
            return;
        }
        let id = 919191u64;
        let socket = socket_name(id);
        struct Server(String);
        impl Drop for Server {
            fn drop(&mut self) {
                let _ = Command::new("tmux").args(["-L", &self.0, "kill-server"]).output();
            }
        }
        let _server = Server(socket.clone());
        menu_run(id, &["-f", "/dev/null", "new-session", "-d", "-s", "menu-test", "printf menu-retained-work; sleep 60"])
            .unwrap();
        let pane = menu_run(id, &["list-panes", "-F", "#{pane_id}"]).unwrap();
        let pane = pane.trim();
        menu_run(id, &["select-pane", "-t", pane, "-T", "menu-unique-metadata"]).unwrap();
        let entries = menu_entries(winit::window::WindowId::from(id)).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].context.contains("menu-retained-work"), "capture should include retained work");

        assert!(entries[0].label.contains("menu-unique-metadata"));
        assert!(
            matches!(&entries[0].target, crate::menu::Target::Pane(_, target) if target == pane)
        );
        let mut client = Command::new("tmux").args(["-L", &socket, "-C", "attach-session", "-t", "menu-test"])
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while menu_run(id, &["list-clients", "-F", "#{pane_id}"]).unwrap().trim().is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        menu_command(id, Some(pane), "focus").unwrap();
        menu_command(id, Some(pane), "split-h").unwrap();
        assert_eq!(menu_entries(winit::window::WindowId::from(id)).unwrap().len(), 2);
        menu_command(id, Some(pane), "zoom").unwrap();
        menu_command(id, Some(pane), "close").unwrap();
        assert!(menu_command(id, Some(pane), "split-v").is_err(), "stale pane must not redirect");
        assert!(menu_command(id, Some("not-pane"), "close").is_err());
        assert!(menu_command(id, Some("%1"), "unknown").is_err());
        assert_eq!(menu_entries(winit::window::WindowId::from(id)).unwrap().len(), 1);
        client.kill().unwrap();
        client.wait().unwrap();
    }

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

    #[test]
    fn close_dispatch_targets_the_attached_clients_pane() {
        let mut calls = Vec::new();
        let last_pane = close_pane("private-window", |args| {
            calls.push(args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>());
            Ok(if args[2] == "list-clients" { "%42 1 2\n".into() } else { String::new() })
        })
        .unwrap();
        assert!(!last_pane);
        assert_eq!(
            calls[0],
            ["-L", "private-window", "list-clients", "-F", "#{pane_id} #{session_windows} #{window_panes}"]
        );
        assert_eq!(calls[1], ["-L", "private-window", "kill-pane", "-t", "%42"]);
    }

    #[test]
    fn close_refuses_uncertain_clients_and_query_errors() {
        for clients in ["", "%1 1 1\n%2 1 1\n", "not-a-pane 1 1\n", "% 1 1\n", "%1 0 1\n"] {
            let mut calls = 0;
            assert!(
                close_pane("private-window", |_| {
                    calls += 1;
                    Ok(clients.into())
                })
                .is_err()
            );
            assert_eq!(calls, 1, "must not kill a pane for {clients:?}");
        }
        assert!(close_pane("private-window", |_| Err(io::Error::other("query failed"))).is_err());
    }

    #[test]
    fn close_multi_pane_then_final_pane() {
        use std::process::Stdio;
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        // Exercise actual tmux targeting when the optional executable is installed.
        if Command::new("tmux").arg("-V").output().is_err() {
            return;
        }
        let socket = format!(
            "alacritty-close-test-{}-{}",
            process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        );
        struct Server(String);
        impl Drop for Server {
            fn drop(&mut self) {
                let _ = Command::new("tmux").args(["-L", &self.0, "kill-server"]).output();
            }
        }
        let _server = Server(socket.clone());
        let run = |args: &[&str]| -> io::Result<String> {
            let output = Command::new("tmux").args(args).output()?;
            if !output.status.success() {
                return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
            }
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        };
        run(&["-L", &socket, "-f", "/dev/null", "new-session", "-d", "-s", "test", "sleep 60"])
            .unwrap();
        run(&["-L", &socket, "split-window", "-t", "test:", "sleep 60"]).unwrap();
        // A control-mode client gives the test a real attached client without a GUI/PTY.
        let mut client = Command::new("tmux")
            .args(["-L", &socket, "-C", "attach-session", "-t", "test"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let pane = loop {
            let pane = run(&["-L", &socket, "list-clients", "-F", "#{pane_id}"]).unwrap();
            if !pane.trim().is_empty() {
                break pane.trim().to_owned();
            }
            assert!(Instant::now() < deadline, "tmux client did not attach");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            run(&["-L", &socket, "display-message", "-p", "-t", "test:", "#{window_panes}"])
                .unwrap()
                .trim(),
            "2"
        );
        // A detached session on the same server must never become the close target.
        run(&["-L", &socket, "new-session", "-d", "-s", "unrelated", "sleep 60"]).unwrap();
        assert!(!close_pane(&socket, run).unwrap());
        let remaining =
            run(&["-L", &socket, "list-panes", "-t", "test:", "-F", "#{pane_id}"]).unwrap();
        assert_eq!(remaining.lines().count(), 1);
        assert_ne!(remaining.trim(), pane, "the focused pane must be removed");
        assert!(client.try_wait().unwrap().is_none(), "client must survive with a remaining pane");
        assert!(close_pane(&socket, run).unwrap());
        assert!(run(&["-L", &socket, "has-session", "-t", "test"]).is_err());
        run(&["-L", &socket, "has-session", "-t", "unrelated"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "final pane must terminate the attached client");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
