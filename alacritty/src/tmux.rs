//! Launch an isolated tmux session inside the terminal PTY.

use std::collections::HashSet;
use std::io;
use std::process::{self, Command};
use std::sync::{Mutex, OnceLock};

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

    managed_windows().lock().unwrap().insert(window_id);
    Ok(Shell::new(String::from("tmux"), session_args(socket_name(window_id), program)))
}

fn managed_windows() -> &'static Mutex<HashSet<u64>> {
    static WINDOWS: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    WINDOWS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn socket_name(window_id: u64) -> String {
    format!("alacritty-{}-{window_id}", process::id())
}

/// Return false only for windows which were not launched with `--tmux`.
pub fn close_focused_pane(window_id: u64) -> io::Result<bool> {
    if !managed_windows().lock().unwrap().contains(&window_id) {
        return Ok(false);
    }

    close_pane(&socket_name(window_id), |args| {
        let output = Command::new("tmux").args(args).output()?;
        if !output.status.success() {
            return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    })?;
    Ok(true)
}

fn close_pane(socket: &str, mut run: impl FnMut(&[&str]) -> io::Result<String>) -> io::Result<()> {
    // The private server belongs to this terminal window. Require exactly one attached
    // client so a detached session or an unexpected second client cannot be selected.
    let panes = run(&["-L", socket, "list-clients", "-F", "#{pane_id}"])?;
    let mut lines = panes.lines();
    let pane = lines.next().unwrap_or_default();
    if lines.next().is_some()
        || !pane.starts_with('%')
        || pane.len() < 2
        || !pane[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(io::Error::other("Could not identify the window's focused tmux pane"));
    }

    // Use the pane ID captured above, never tmux's implicit most-recent session.
    // Killing the final pane exits its session and the attached PTY client.
    run(&["-L", socket, "kill-pane", "-t", pane])?;
    Ok(())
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
    fn close_dispatch_targets_the_attached_clients_pane() {
        let mut calls = Vec::new();
        close_pane("private-window", |args| {
            calls.push(args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>());
            Ok(if args[2] == "list-clients" { "%42\n".into() } else { String::new() })
        })
        .unwrap();
        assert_eq!(calls[0], ["-L", "private-window", "list-clients", "-F", "#{pane_id}"]);
        assert_eq!(calls[1], ["-L", "private-window", "kill-pane", "-t", "%42"]);
    }

    #[test]
    fn close_refuses_uncertain_clients_and_query_errors() {
        for clients in ["", "%1\n%2\n", "not-a-pane\n", "%\n"] {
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
    fn close_outside_tmux_falls_back_without_running_tmux() {
        assert!(!close_focused_pane(u64::MAX).unwrap());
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
        close_pane(&socket, run).unwrap();
        let remaining =
            run(&["-L", &socket, "list-panes", "-t", "test:", "-F", "#{pane_id}"]).unwrap();
        assert_eq!(remaining.lines().count(), 1);
        assert_ne!(remaining.trim(), pane, "the focused pane must be removed");
        assert!(client.try_wait().unwrap().is_none(), "client must survive with a remaining pane");
        close_pane(&socket, run).unwrap();
        assert!(run(&["-L", &socket, "has-session", "-t", "test"]).is_err());
        run(&["-L", &socket, "has-session", "-t", "unrelated"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "final pane must terminate the attached client");
            std::thread::sleep(Duration::from_millis(10));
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
