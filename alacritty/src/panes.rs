//! `triterm panes`: programmatic control of the managed tmux panes of a window.
//!
//! Agents running inside a `--tmux` pane find their window through
//! `TRITERM_TMUX_SOCKET` (exported by `tmux::session_args`) and their own pane
//! through `TMUX_PANE`. Output is JSON on stdout, diagnostics on stderr.

use std::io;
use std::process::Command;

use clap::{Args, Subcommand};

use crate::tmux::{self, PaneInfo};

#[derive(Args, Debug)]
pub struct PanesOptions {
    /// Private tmux socket of the Triterm window (defaults to $TRITERM_TMUX_SOCKET).
    #[clap(long, env = "TRITERM_TMUX_SOCKET")]
    pub tmux_socket: Option<String>,

    #[clap(subcommand)]
    pub command: PanesCommand,
}

#[derive(Subcommand, Debug, PartialEq, Eq)]
pub enum PanesCommand {
    /// List every pane of the window as JSON.
    List,
    /// Open a new pane next to a pane and print its id as JSON.
    Split {
        /// Pane to split (defaults to $TMUX_PANE).
        #[clap(short, long)]
        target: Option<String>,
        /// Stack the new pane below instead of placing it to the right.
        #[clap(long)]
        down: bool,
        /// Working directory of the new pane.
        #[clap(long)]
        cwd: Option<String>,
        /// Title for the new pane.
        #[clap(long)]
        name: Option<String>,
        /// Free-form tag, e.g. a pctl task id.
        #[clap(long)]
        tag: Option<String>,
        /// Command to run (defaults to the login shell).
        #[clap(last = true)]
        command: Vec<String>,
    },
    /// Focus a pane.
    Focus {
        #[clap(short, long)]
        target: Option<String>,
    },
    /// Close a pane.
    Close {
        #[clap(short, long)]
        target: Option<String>,
    },
    /// Print the last lines of a pane's scrollback.
    Capture {
        #[clap(short, long)]
        target: Option<String>,
        /// Number of lines of history to include.
        #[clap(short, long, default_value_t = 200)]
        lines: u32,
    },
    /// Name a pane (shown in the Cmd+K menu).
    Name {
        name: String,
        #[clap(short, long)]
        target: Option<String>,
    },
    /// Tag a pane with free-form text such as a task id; an empty tag clears it.
    Tag {
        tag: String,
        #[clap(short, long)]
        target: Option<String>,
    },
    /// Raise a desktop notification for a pane that rang the bell (used by the tmux hook).
    #[clap(hide = true)]
    Notify,
}

/// Run a tmux command against the window's private server.
fn tmux(socket: &str, args: &[&str]) -> io::Result<String> {
    let output = Command::new(tmux::tmux_executable()?)
        .env_remove("TMUX")
        .args(["-L", socket])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Only Triterm's own `alacritty-<pid>-<window>` sockets are addressable.
fn valid_socket(socket: &str) -> bool {
    socket.starts_with("alacritty-")
        && socket.len() < 64
        && socket.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn resolve_pane(target: &Option<String>) -> io::Result<String> {
    let pane = target.clone().or_else(|| std::env::var("TMUX_PANE").ok()).unwrap_or_default();
    if !tmux::valid_pane(&pane) {
        return Err(io::Error::other(
            "no pane: pass --target %<id> or run inside a Triterm --tmux pane",
        ));
    }
    Ok(pane)
}

fn list(socket: &str) -> io::Result<Vec<PaneInfo>> {
    let output = tmux(socket, &["list-panes", "-a", "-F", tmux::PANE_FORMAT])?;
    Ok(output.lines().filter_map(PaneInfo::parse).collect())
}

/// Arguments for `tmux split-window`, kept separate so they can be unit tested.
fn split_args(pane: &str, down: bool, cwd: Option<&str>, command: &[String]) -> Vec<String> {
    let mut args: Vec<String> =
        ["split-window", "-P", "-F", "#{pane_id}", if down { "-v" } else { "-h" }, "-t", pane]
            .map(String::from)
            .into();
    if let Some(cwd) = cwd {
        args.extend(["-c".into(), cwd.into()]);
    }
    if !command.is_empty() {
        args.push("--".into());
        args.extend(command.iter().cloned());
    }
    args
}

/// Whether any attached client currently has focus (needs `focus-events on`).
fn any_client_focused(clients: &str) -> bool {
    clients.lines().any(|flags| flags.split(',').any(|flag| flag == "focused"))
}

fn notify_text(title: &str, path: &str) -> String {
    let clean = |text: &str| text.chars().filter(|c| !c.is_control()).take(120).collect::<String>();
    format!("Needs attention: {} ({})", clean(title), clean(path))
}

fn notify(socket: &str) -> io::Result<()> {
    let clients = tmux(socket, &["list-clients", "-F", "#{client_flags}"])?;
    if any_client_focused(&clients) {
        return Ok(());
    }
    let info = tmux(socket, &["display-message", "-p", "#{pane_title}\t#{pane_current_path}"])?;
    let (title, path) = info.trim_end().split_once('\t').unwrap_or((info.trim_end(), ""));
    let text = notify_text(title, path);
    #[cfg(target_os = "macos")]
    let status = Command::new("osascript")
        .args(["-e", "on run argv", "-e", "display notification (item 1 of argv) with title \"Triterm\"", "-e", "end run"])
        .arg(&text)
        .status();
    #[cfg(not(target_os = "macos"))]
    let status = Command::new("notify-send").args(["Triterm", &text]).status();
    status.map(|_| ())
}

pub fn run(options: PanesOptions) -> Result<(), Box<dyn std::error::Error>> {
    let socket = options.tmux_socket.unwrap_or_default();
    if !valid_socket(&socket) {
        return Err("not inside a Triterm --tmux window (TRITERM_TMUX_SOCKET is unset or invalid; \
                    pass --tmux-socket)"
            .into());
    }
    match options.command {
        PanesCommand::List => println!("{}", serde_json::to_string_pretty(&list(&socket)?)?),
        PanesCommand::Split { target, down, cwd, name, tag, command } => {
            let pane = resolve_pane(&target)?;
            let args = split_args(&pane, down, cwd.as_deref(), &command);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let created = tmux(&socket, &args)?.trim().to_owned();
            if let Some(name) = name {
                tmux(&socket, &["select-pane", "-t", &created, "-T", &name])?;
            }
            if let Some(tag) = tag {
                tmux(&socket, &["set-option", "-p", "-t", &created, "@triterm_tag", &tag])?;
            }
            println!("{}", serde_json::json!({ "pane": created }));
        },
        PanesCommand::Focus { target } => {
            let pane = resolve_pane(&target)?;
            let session = tmux(&socket, &["display-message", "-p", "-t", &pane, "#{session_id}"])?;
            tmux(&socket, &["switch-client", "-t", session.trim()])?;
            tmux(&socket, &["select-window", "-t", &pane])?;
            tmux(&socket, &["select-pane", "-t", &pane])?;
        },
        PanesCommand::Close { target } => {
            tmux(&socket, &["kill-pane", "-t", &resolve_pane(&target)?])?;
        },
        PanesCommand::Capture { target, lines } => {
            let start = format!("-{lines}");
            print!("{}", tmux(&socket, &["capture-pane", "-p", "-t", &resolve_pane(&target)?, "-S", &start])?);
        },
        PanesCommand::Name { name, target } => {
            tmux(&socket, &["select-pane", "-t", &resolve_pane(&target)?, "-T", &name])?;
        },
        PanesCommand::Tag { tag, target } => {
            let pane = resolve_pane(&target)?;
            if tag.is_empty() {
                tmux(&socket, &["set-option", "-p", "-u", "-t", &pane, "@triterm_tag"])?;
            } else {
                tmux(&socket, &["set-option", "-p", "-t", &pane, "@triterm_tag", &tag])?;
            }
        },
        PanesCommand::Notify => notify(&socket)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names_are_restricted_to_triterm_servers() {
        assert!(valid_socket("alacritty-123-4"));
        assert!(!valid_socket(""));
        assert!(!valid_socket("default"));
        assert!(!valid_socket("alacritty-1; kill-server"));
        assert!(!valid_socket("alacritty-../x"));
    }

    #[test]
    fn panes_must_be_exact_ids() {
        assert_eq!(resolve_pane(&Some("%12".into())).unwrap(), "%12");
        assert!(resolve_pane(&Some("-t".into())).is_err());
        assert!(resolve_pane(&Some("%1;kill".into())).is_err());
    }

    #[test]
    fn split_arguments_place_command_after_separator() {
        let args = split_args("%1", true, Some("/tmp"), &["claude".into(), "--resume".into()]);
        assert_eq!(
            args,
            ["split-window", "-P", "-F", "#{pane_id}", "-v", "-t", "%1", "-c", "/tmp", "--", "claude", "--resume"]
        );
        assert!(split_args("%1", false, None, &[]).contains(&"-h".to_string()));
    }

    #[test]
    fn notification_skipped_while_focused() {
        assert!(any_client_focused("attached,focused,UTF-8\n"));
        assert!(!any_client_focused("attached,UTF-8\n"));
        assert!(!any_client_focused(""));
    }

    #[test]
    fn notification_text_is_single_line() {
        assert_eq!(notify_text("a\nb", "/x"), "Needs attention: ab (/x)");
    }

    #[test]
    fn pane_info_parses_listing() {
        let line = "%3\ts:0.1\ttitle\t/home\tclaude\t1\t1700000000\tPJ-1\t0\t42";
        let info = PaneInfo::parse(line).unwrap();
        assert!(info.attention && !info.active);
        assert_eq!((info.pid, info.tag.as_str()), (42, "PJ-1"));
        assert!(info.label().starts_with("Pane [attention]: s:0.1"));
        assert!(info.label().ends_with("tag:PJ-1"));
        assert!(PaneInfo::parse("bad\tline").is_none());
    }

    #[test]
    fn controls_a_private_tmux_server() {
        if Command::new("tmux").arg("-V").output().is_err() {
            return;
        }
        let socket = format!("alacritty-{}-panes-test", std::process::id());
        struct Server(String);
        impl Drop for Server {
            fn drop(&mut self) {
                let _ = Command::new("tmux").args(["-L", &self.0, "kill-server"]).output();
            }
        }
        let _server = Server(socket.clone());
        tmux(&socket, &["-f", "/dev/null", "new-session", "-d", "-s", "t", "printf agent-output; sleep 60"])
            .unwrap();
        let first = list(&socket).unwrap();
        assert_eq!(first.len(), 1);

        let args = split_args(&first[0].id, false, Some("/tmp"), &["sleep".into(), "60".into()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let created = tmux(&socket, &args).unwrap().trim().to_owned();
        assert!(tmux::valid_pane(&created));
        tmux(&socket, &["select-pane", "-t", &created, "-T", "worker"]).unwrap();
        tmux(&socket, &["set-option", "-p", "-t", &created, "@triterm_tag", "PJ-9"]).unwrap();

        let panes = list(&socket).unwrap();
        let worker = panes.iter().find(|pane| pane.id == created).unwrap();
        assert_eq!((worker.title.as_str(), worker.tag.as_str()), ("worker", "PJ-9"));
        assert_eq!(worker.path, "/tmp");
        // Give the first pane a moment to print, then capture it.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let captured = tmux(&socket, &["capture-pane", "-p", "-t", &first[0].id, "-S", "-50"]).unwrap();
        assert!(captured.contains("agent-output"));
        tmux(&socket, &["kill-pane", "-t", &created]).unwrap();
        assert_eq!(list(&socket).unwrap().len(), 1);
    }
}
