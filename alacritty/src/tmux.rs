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
    // tmux 3.2 added `new-session -e`, which exports the window's addressing variables;
    // focus-follows-mouse needs 3.7 and is simply left off on older versions.
    if !output.status.success() || !supports_environment(&version) {
        return Err(io::Error::other(format!(
            "--tmux requires tmux 3.2 or newer (version check returned {:?})",
            version.trim(),
        )));
    }
    let hover = supports_hover(&version);

    let socket = socket_name(window_id);
    #[cfg(target_os = "macos")]
    let clipboard = macos_clipboard_config();
    #[cfg(not(target_os = "macos"))]
    let clipboard: Option<String> = None;
    let notify_exe = std::env::current_exe().ok().and_then(|exe| exe.into_os_string().into_string().ok());
    let args = session_args(
        socket,
        pane_program(command, configured_shell),
        clipboard.as_deref(),
        window_id,
        notify_exe.as_deref(),
        hover,
    );
    Ok(Shell::new(executable, args))
}

pub fn socket_name(window_id: u64) -> String {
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
pub fn menu_run(window_id: u64, args: &[&str]) -> io::Result<String> {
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

/// Path of the tmux binary used for managed sessions.
pub fn tmux_executable() -> io::Result<String> {
    #[cfg(target_os = "macos")]
    return executable();
    #[cfg(not(target_os = "macos"))]
    Ok(String::from("tmux"))
}

const DEFAULT_MENU_PANES: usize = 128;
const DEFAULT_MENU_LINES: usize = 2000;

/// Limit read from the environment so agent-heavy setups can raise it.
fn menu_limit(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).filter(|n| *n > 0).unwrap_or(default)
}

pub fn menu_entries(window: winit::window::WindowId) -> io::Result<Vec<crate::menu::Entry>> {
    let id = window.into();
    let max_panes = menu_limit("TRITERM_MENU_PANES", DEFAULT_MENU_PANES);
    let lines = menu_limit("TRITERM_MENU_LINES", DEFAULT_MENU_LINES);
    let panes = menu_run(id, &["list-panes", "-a", "-F", PANE_FORMAT])?;
    let mut infos: Vec<PaneInfo> = panes.lines().filter_map(PaneInfo::parse).collect();
    let total = infos.len();
    infos.truncate(max_panes);

    // Capture panes concurrently: each capture is a separate tmux process, so the
    // sequential cost grew linearly with the number of agent sessions.
    let start = format!("-{lines}");
    let captures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = infos
            .iter()
            .map(|info| {
                let start = start.as_str();
                scope.spawn(move || {
                    menu_run(id, &["capture-pane", "-p", "-t", &info.id, "-S", start])
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().ok().and_then(Result::ok).unwrap_or_default()).collect()
    });

    let mut entries = Vec::new();
    for (info, capture) in infos.into_iter().zip(captures) {
        entries.push(crate::menu::Entry {
            label: info.label(),
            context: capture,
            target: crate::menu::Target::Pane(window, info.id),
        });
    }
    if total > max_panes {
        entries.push(crate::menu::Entry {
            label: format!(
                "Note: {} more panes not shown (raise TRITERM_MENU_PANES, now {max_panes})",
                total - max_panes
            ),
            context: String::new(),
            target: crate::menu::Target::Note,
        });
    }
    Ok(entries)
}

/// Format shared by the menu and `triterm panes list`. Fields are tab separated.
pub const PANE_FORMAT: &str = "#{pane_id}\t#{session_name}:#{window_index}.#{pane_index}\t#{pane_title}\t#{pane_current_path}\t#{pane_current_command}\t#{window_bell_flag}\t#{window_activity}\t#{@triterm_tag}\t#{pane_active}\t#{pane_pid}";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PaneInfo {
    pub id: String,
    pub location: String,
    pub title: String,
    pub path: String,
    pub command: String,
    pub attention: bool,
    pub last_activity: u64,
    pub tag: String,
    pub active: bool,
    pub pid: u32,
}

impl PaneInfo {
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(10, '\t');
        let id = fields.next()?;
        if !valid_pane(id) {
            return None;
        }
        let mut next = || fields.next().unwrap_or_default().to_owned();
        let location = next();
        let title = next();
        let path = next();
        let command = next();
        let attention = next() == "1";
        let last_activity = next().parse().unwrap_or(0);
        let tag = next();
        let active = next() == "1";
        let pid = next().parse().unwrap_or(0);
        Some(Self { id: id.into(), location, title, path, command, attention, last_activity, tag, active, pid })
    }

    pub fn label(&self) -> String {
        let mut label = format!(
            "Pane{}: {} | {} | {} | {}",
            if self.attention { " [attention]" } else { "" },
            self.location,
            self.title,
            self.path,
            self.command
        );
        if !self.tag.is_empty() {
            label.push_str(&format!(" | tag:{}", self.tag));
        }
        label
    }
}

pub fn valid_pane(pane: &str) -> bool {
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
        // tmux itself tracks OSC 133 prompt marks (tmux 3.4+) in copy mode.
        "prev-prompt" | "next-prompt" => {
            menu_run(window_id, &["copy-mode", "-t", pane])?;
            let action = if command == "prev-prompt" { "previous-prompt" } else { "next-prompt" };
            menu_run(window_id, &["send-keys", "-t", pane, "-X", action])?;
        },
        _ => return Err(io::Error::other("Unknown menu action")),
    }
    Ok(())
}

/// Launch Services may provide only the system PATH, without Homebrew.
#[cfg(target_os = "macos")]
pub fn executable() -> io::Result<String> {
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
    window_id: u64,
    notify_exe: Option<&str>,
    hover: bool,
) -> Vec<String> {
    let session_env = [
        format!("TRITERM_WINDOW_ID={window_id}"),
        format!("TRITERM_TMUX_SOCKET={socket}"),
    ];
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
            "-s",
            "exit-unattached",
            "on",
            ";",
            "set-option",
            "-s",
            "set-clipboard",
            "on",
            ";",
            // Attention signals: forward focus, flag windows that ring the bell and let
            // `triterm panes notify` raise a desktop notification while unfocused.
            "set-option",
            "-g",
            "focus-events",
            "on",
            ";",
            "set-option",
            "-g",
            "monitor-bell",
            "on",
            ";",
            "set-option",
            "-g",
            "bell-action",
            "any",
            ";",
        ]
        .map(String::from),
    );
    if hover {
        // Both options first appeared in tmux 3.7; older servers reject them.
        args.extend(
            [
                "set-option", "-g", "focus-follows-mouse", "on", ";", "set-option", "-s",
                "get-clipboard", "off", ";",
            ]
            .map(String::from),
        );
    }
    if let Some(exe) = notify_exe.filter(|exe| !exe.contains([';', '\n', '\'', '"'])) {
        args.extend(
            [
                String::from("set-hook"),
                String::from("-g"),
                String::from("alert-bell"),
                format!("run-shell -b '\"{exe}\" panes notify'"),
                String::from(";"),
            ],
        );
    }

    if let Some(config) = clipboard_config {
        // The private pane server uses -f /dev/null and never sees the User0 binding
        // from ~/.tmux.conf. Load the clipboard-only config before it receives input.
        args.extend(["source-file", "-q", "--", config, ";"].map(String::from));
    }
    // Hide the status row only on Triterm's private tmux server.
    args.extend(["set-option", "-g", "status", "off", ";", "new-session"].map(String::from));
    for var in session_env {
        args.extend([String::from("-e"), var]);
    }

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

fn tmux_version(version: &str) -> Option<(u32, u32)> {
    let version = version.trim().strip_prefix("tmux ")?;
    let (major, minor) = version.split_once('.')?;
    let minor = minor.trim_end_matches(|ch: char| !ch.is_ascii_digit());
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn supports_environment(version: &str) -> bool {
    tmux_version(version).is_some_and(|version| version >= (3, 2))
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
        let ready = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !menu_run(id, &["capture-pane", "-p", "-t", pane]).unwrap().contains("menu-retained-work") {
            assert!(std::time::Instant::now() < ready, "pane never printed");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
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
            let args = session_args(String::from("status-test"), None, config, 7, None, true);
            let session = args.iter().position(|arg| arg == "new-session").unwrap();
            assert_eq!(&args[session - 5..=session], ["set-option", "-g", "status", "off", ";", "new-session"]);
            assert_eq!(
                &args[session + 1..],
                ["-e", "TRITERM_WINDOW_ID=7", "-e", "TRITERM_TMUX_SOCKET=status-test"],
            );
            assert!(!args.iter().any(|arg| arg == "MouseDown1StatusRight"));
        }
    }

    #[test]
    fn bell_hook_notifies_through_triterm_and_rejects_unsafe_paths() {
        let args = session_args(String::from("hook"), None, None, 7, Some("/Applications/Triterm.app/triterm"), true);
        let hook = args.iter().position(|arg| arg == "alert-bell").unwrap();
        assert_eq!(args[hook + 1], "run-shell -b '\"/Applications/Triterm.app/triterm\" panes notify'");
        let args = session_args(String::from("hook"), None, None, 7, Some("/tmp/a'; rm -rf ~"), true);
        assert!(!args.iter().any(|arg| arg == "alert-bell"));
    }

    #[test]
    fn older_tmux_keeps_working_without_hover() {
        for version in ["tmux 3.2", "tmux 3.5a\n", "tmux 3.6"] {
            assert!(supports_environment(version) && !supports_hover(version), "{version}");
        }
        assert!(!supports_environment("tmux 3.1c"));
        assert!(!supports_environment("tmux next-3.7"));
        let args = session_args(String::from("old"), None, None, 7, None, false);
        assert!(!args.iter().any(|arg| arg == "focus-follows-mouse" || arg == "get-clipboard"));
        let args = session_args(String::from("new"), None, None, 7, None, true);
        assert!(args.iter().any(|arg| arg == "focus-follows-mouse"));
    }

    #[test]
    fn real_tmux_accepts_session_and_exports_addressing() {
        let Ok(output) = Command::new("tmux").arg("-V").output() else { return };
        let version = String::from_utf8_lossy(&output.stdout).into_owned();
        if !supports_environment(&version) {
            return;
        }
        let socket = format!("alacritty-{}-session-test", std::process::id());
        let out = std::env::temp_dir().join(format!("{socket}.env"));
        let program = Program::WithArgs {
            program: String::from("sh"),
            args: vec![
                String::from("-c"),
                format!("printenv TRITERM_WINDOW_ID TRITERM_TMUX_SOCKET > '{}'; sleep 30", out.display()),
            ],
        };
        let args = session_args(socket.clone(), Some(&program), None, 7, Some("/bin/true"), supports_hover(&version));
        // Detach so the test needs no terminal.
        let session = args.iter().position(|arg| arg == "new-session").unwrap();
        let mut args = args;
        args.insert(session + 1, String::from("-d"));
        // The app always has an attached client; without one this option would stop the server.
        let unattached = args.iter().position(|arg| arg == "exit-unattached").unwrap();
        args[unattached + 1] = String::from("off");
        let status = Command::new("tmux").args(&args).output().unwrap();
        let _cleanup = scopeguard(socket.clone(), out.clone());
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !out.exists() || std::fs::read_to_string(&out).unwrap_or_default().lines().count() < 2 {
            assert!(std::time::Instant::now() < deadline, "pane never exported its environment");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("7\n{socket}\n"));
        let hooks = Command::new("tmux").args(["-L", &socket, "show-hooks", "-g"]).output().unwrap();
        assert!(String::from_utf8_lossy(&hooks.stdout).contains("alert-bell"));
    }

    fn scopeguard(socket: String, file: std::path::PathBuf) -> impl Drop {
        struct Guard(String, std::path::PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = Command::new("tmux").args(["-L", &self.0, "kill-server"]).output();
                let _ = std::fs::remove_file(&self.1);
            }
        }
        Guard(socket, file)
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
        let args = session_args(String::from("clipboard-test"), None, None, 7, None, true);
        let session = args.iter().position(|arg| arg == "new-session").unwrap();
        for option in [
            ["set-option", "-s", "set-clipboard", "on", ";"],
            ["set-option", "-s", "get-clipboard", "off", ";"],
        ] {
            assert!(args[..session].windows(option.len()).any(|args| args == option));
        }
        assert_eq!(
            args[session..],
            [
                "new-session",
                "-e",
                "TRITERM_WINDOW_ID=7",
                "-e",
                "TRITERM_TMUX_SOCKET=clipboard-test"
            ]
        );
        assert!(args.windows(3).any(|w| w == ["set-option", "-g", "monitor-bell"]));
        assert!(args.windows(3).any(|w| w == ["set-option", "-g", "focus-events"]));
    }

    #[test]
    fn installed_clipboard_bridge_precedes_session_without_loading_general_config() {
        let bridge = "/Users/Example User/.local/share/tri2b-terminal/ssh-image-paste/tmux.conf";
        let args = session_args(String::from("clipboard-test"), None, Some(bridge), 7, None, true);
        assert_eq!(&args[..4], ["-L", "clipboard-test", "-f", "/dev/null"]);
        assert!(
            args.ends_with(
                &[
                    "source-file", "-q", "--", bridge, ";", "set-option", "-g", "status", "off",
                    ";", "new-session", "-e", "TRITERM_WINDOW_ID=7", "-e",
                    "TRITERM_TMUX_SOCKET=clipboard-test",
                ]
                .map(String::from),
            )
        );
        let args = session_args(String::from("clipboard-test"), None, None, 7, None, true);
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
        let args = session_args(String::from("test"), Some(&program), None, 7, None, true);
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
