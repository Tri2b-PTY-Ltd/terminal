//! Audio sidecars for one interactive OpenSSH session. The login shell's PTY
//! descriptors are inherited unchanged; only client diagnostics use a FIFO.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const VERBOSE: &str = "LogVerbose=clientloop.c:client_status_confirm():*";
const RUNTIME: &str = "export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}; ";

pub fn entry() -> i32 {
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    let destination = args.first().and_then(|arg| arg.to_str());
    let eligible = args.len() == 1
        && destination.is_some_and(|host| !host.is_empty() && !host.starts_with('-'))
        && [0, 1, 2].into_iter().all(|fd| unsafe { libc::isatty(fd) == 1 });
    if !eligible || !compatible(destination.unwrap_or_default()) {
        return fallback(&args);
    }
    match session(destination.unwrap()) {
        Ok(status) => status,
        Err(error) => {
            // Setup errors occur before foreground SSH is started. Once started,
            // session() always waits and returns its status rather than reconnecting.
            eprintln!("Triterm audio unavailable: {error}");
            fallback(&args)
        },
    }
}

fn fallback(args: &[std::ffi::OsString]) -> i32 {
    let error = Command::new("/usr/bin/ssh").args(args).exec();
    eprintln!("ssh: {error}");
    127
}

fn compatible(destination: &str) -> bool {
    // -G also catches older clients which don't understand LogVerbose. Settings
    // that change the requested session or detach the client use plain SSH.
    let Ok(output) = Command::new("/usr/bin/ssh")
        .args(["-G", "-o", VERBOSE, destination])
        .stderr(Stdio::null())
        .output() else { return false };
    if !output.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let config: HashMap<_, _> = text.lines().filter_map(|line| line.split_once(' ')).collect();
    config.get("forkafterauthentication") == Some(&"no")
        && config.get("sessiontype") == Some(&"default")
        && config.get("stdinnull") == Some(&"no")
        && matches!(config.get("requesttty"), Some(&"auto") | Some(&"yes"))
        && config.get("remotecommand").is_none_or(|value| *value == "none")
        && Command::new("ffmpeg").arg("-version")
            .stdout(Stdio::null()).stderr(Stdio::null()).status()
            .is_ok_and(|status| status.success())
}

struct Sidecars(Vec<Child>);

impl Sidecars {
    fn stop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
        }
        for child in &mut self.0 {
            let _ = child.wait();
        }
        self.0.clear();
    }

    fn failed(&mut self) -> bool {
        self.0.iter_mut().any(|child| !matches!(child.try_wait(), Ok(None)))
    }
}

impl Drop for Sidecars {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sidecar(socket: &Path, destination: &str) -> Command {
    let mut command = Command::new("/usr/bin/ssh");
    command.arg("-S").arg(socket).args([
        "-T", "-o", "ControlMaster=no", "-o", "BatchMode=yes",
        "-o", "ProxyCommand=/usr/bin/false", "-o", "ClearAllForwardings=yes",
        "-o", "PermitLocalCommand=no", "-o", "RemoteCommand=none", destination,
    ]);
    // If the mux socket vanishes, ProxyCommand=false makes fallback fail closed:
    // this process can never establish an independent network connection.
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn session(destination: &str) -> io::Result<i32> {
    // /tmp keeps ControlPath below the Unix socket length limit on macOS.
    let directory = tempfile::Builder::new().prefix("triterm-audio-").tempdir_in("/tmp")?;
    let socket = directory.path().join("control");
    let fifo = directory.path().join("diagnostics");
    let fifo_name = CString::new(fifo.as_os_str().as_bytes())?;
    if unsafe { libc::mkfifo(fifo_name.as_ptr(), 0o600) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // RDWR prevents writer-open deadlocks and EOF spinning across the master's
    // ControlPersist fork. Nonblocking reads keep supervision responsive.
    let mut log = OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NONBLOCK).open(&fifo)?;
    let interrupted = Arc::new(AtomicUsize::new(0));
    let mut signals = Vec::new();
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
        signals.push(signal_hook::flag::register_usize(signal, interrupted.clone(), signal as usize)?);
    }
    let spawn = Command::new("/usr/bin/ssh")
        .arg("-E").arg(&fifo).arg("-o").arg(VERBOSE)
        .args(["-o", "ControlMaster=yes", "-o", "ControlPersist=10s", "-o"])
        .arg(format!("ControlPath={}", socket.display()))
        .arg(destination).spawn();
    let mut foreground = match spawn {
        Ok(child) => child,
        Err(error) => {
            for signal in signals { signal_hook::low_level::unregister(signal); }
            return Err(error);
        },
    };

    let mut confirmations = Confirmations::default();
    let mut pending = Vec::new();
    let mut sidecars = Sidecars(Vec::new());
    let mut probe: Option<(Child, PathBuf, Instant)> = None;
    let mut attempted = false;
    let mut audio_active = false;
    let status = loop {
        // Always drain, including after audio starts and during authentication.
        drain(&mut log, &mut pending, &mut confirmations);
        match foreground_status(&foreground) {
            Ok(Some(status)) => break status,
            Err(_) => { let _ = foreground.kill(); let _ = foreground.wait(); break 255 },
            Ok(None) => (),
        }
        let signal = interrupted.swap(0, Ordering::Relaxed);
        if signal != 0 {
            unsafe { libc::kill(foreground.id() as i32, signal as i32); }
        }
        if !attempted && confirmations.ready() {
            attempted = true;
            let path = directory.path().join("probe");
            if let Ok(file) = File::create(&path) {
                let script = format!("{RUNTIME}test -S \"$XDG_RUNTIME_DIR/pipewire-0\" && command -v pw-cat >/dev/null && command -v wpctl >/dev/null && sink=$(wpctl inspect @DEFAULT_AUDIO_SINK@ | sed -n 's/^[[:space:]]*node.name = \"\\([^\"]*\\)\"$/\\1/p') && test -n \"$sink\" && printf 'TRITERM_PIPEWIRE:%s\\n' \"$sink\"");
                if let Ok(child) = sidecar(&socket, destination).arg(script)
                    .stdout(file).spawn() {
                    probe = Some((child, path, Instant::now()));
                }
            }
        }
        if let Some((child, path, started)) = probe.as_mut() {
            let result = child.try_wait();
            if !matches!(result, Ok(None)) || started.elapsed() > Duration::from_secs(5) {
                let success = matches!(result, Ok(Some(status)) if status.success());
                let _ = child.kill();
                let _ = child.wait();
                let sink = fs::read_to_string(path).ok().and_then(|text| {
                    let sink = text.strip_prefix("TRITERM_PIPEWIRE:")?.strip_suffix('\n')?;
                    (!sink.is_empty() && sink.bytes().all(|byte|
                        byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte)))
                        .then(|| sink.to_owned())
                });
                if success && interrupted.load(Ordering::Relaxed) == 0
                    && unsafe { libc::kill(foreground.id() as i32, 0) == 0 } {
                    if let Some(sink) = sink {
                        audio_active = start_audio(&socket, destination, &sink, &mut sidecars).is_ok();
                        if audio_active {
                            eprintln!("\r\nTriterm audio: starting Mac microphone and remote playback.\r");
                        } else {
                            sidecars.stop();
                        }
                    }
                }
                probe = None;
            }
        }
        if audio_active && sidecars.failed() {
            sidecars.stop();
            audio_active = false;
            eprintln!("\r\nTriterm audio stopped; SSH remains connected.\r");
        }
        thread::sleep(Duration::from_millis(20));
    };
    if let Some((mut child, _, _)) = probe { let _ = child.kill(); let _ = child.wait(); }
    sidecars.stop();
    // Only this invocation's master is addressed. Keep draining its FIFO until
    // the exit control request completes, then remove all private resources.
    if let Ok(mut close) = Command::new("/usr/bin/ssh").arg("-S").arg(&socket)
        .args(["-o", "ProxyCommand=/usr/bin/false", "-O", "exit", destination])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        let deadline = Instant::now() + Duration::from_secs(2);
        while matches!(close.try_wait(), Ok(None)) && Instant::now() < deadline {
            drain(&mut log, &mut pending, &mut confirmations);
            thread::sleep(Duration::from_millis(20));
        }
        let _ = close.kill();
        let _ = close.wait();
    }
    drain(&mut log, &mut pending, &mut confirmations);
    for signal in signals { signal_hook::low_level::unregister(signal); }
    Ok(status)
}

fn foreground_status(child: &Child) -> io::Result<Option<i32>> {
    let mut raw = 0;
    let result = unsafe {
        libc::waitpid(child.id() as i32, &mut raw, libc::WNOHANG | libc::WUNTRACED)
    };
    if result == -1 {
        if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            return Ok(None);
        }
        return Err(io::Error::last_os_error());
    }
    if result == 0 {
        return Ok(None);
    }
    if libc::WIFSTOPPED(raw) {
        // OpenSSH's ~^Z escape suspends the client itself. Suspend the helper as
        // well, letting the parent shell regain its usual job control. `fg`
        // continues both processes in the inherited foreground process group.
        unsafe { libc::raise(libc::SIGSTOP); }
        return Ok(None);
    }
    let status = std::process::ExitStatus::from_raw(raw);
    Ok(Some(status.code().unwrap_or(128 + status.signal().unwrap_or(1))))
}

#[derive(Default)]
struct Confirmations {
    channels: HashMap<u32, u8>,
}

impl Confirmations {
    fn observe(&mut self, line: &str) -> bool {
        let Some(tag) = line.strip_prefix("debug2: clientloop.c:client_status_confirm():") else {
            return false;
        };
        let Some((location, message)) = tag.split_once("): ") else { return false };
        // Accept the documented source tag, with either old pid-only or newer
        // bin/pid metadata. Unknown formats never enable audio.
        let Some((number, metadata)) = location.split_once(" (") else { return false };
        if number.parse::<u32>().is_err()
            || !(metadata.starts_with("pid=") || metadata.starts_with("bin=")) {
            return false;
        }
        let (bit, channel) = if let Some(channel) = message.strip_prefix("PTY allocation request accepted on channel ") {
            (1, channel)
        } else if let Some(channel) = message.strip_prefix("shell request accepted on channel ") {
            (2, channel)
        } else {
            return false;
        };
        if let Ok(channel) = channel.parse::<u32>() {
            *self.channels.entry(channel).or_default() |= bit;
            return true;
        }
        false
    }

    fn ready(&self) -> bool {
        self.channels.values().any(|bits| *bits == 3)
    }
}

fn drain(log: &mut File, pending: &mut Vec<u8>, confirmations: &mut Confirmations) {
    let mut buffer = [0; 4096];
    loop {
        match log.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                for byte in &buffer[..count] {
                    pending.push(*byte);
                    if *byte == b'\n' || pending.len() >= 16384 {
                        let line = String::from_utf8_lossy(pending);
                        if !confirmations.observe(line.trim_end_matches(['\r', '\n'])) {
                            let _ = io::stderr().write_all(pending);
                        }
                        pending.clear();
                    }
                }
            },
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn start_audio(socket: &Path, destination: &str, sink: &str, children: &mut Sidecars) -> io::Result<()> {
    let playback = format!("{RUNTIME}exec pw-cat --record --raw --rate 48000 --channels 2 --format s16 --target '{sink}' --latency 50ms --properties '{{ node.name = triterm_return stream.capture.sink = true }}' -");
    let mut remote = sidecar(socket, destination).arg(playback).stdout(Stdio::piped()).spawn()?;
    let output = remote.stdout.take().unwrap();
    children.0.push(remote);
    children.0.push(Command::new("ffmpeg").args([
        "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "s16le", "-ar", "48000",
        "-ac", "2", "-i", "pipe:0", "-f", "audiotoolbox", "-audio_device_index", "-1", "-",
    ]).stdin(output).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?);

    let capture = format!("{RUNTIME}exec pw-cat --playback --raw --rate 48000 --channels 1 --channel-map MONO --format s16 --target 0 --latency 50ms --properties '{{ node.name = triterm_mac_mic node.description = \"Triterm Mac Microphone\" media.class = Audio/Source node.virtual = true }}' -");
    let mut remote = sidecar(socket, destination).arg(capture).stdin(Stdio::piped()).spawn()?;
    let input = remote.stdin.take().unwrap();
    children.0.push(remote);
    children.0.push(Command::new("ffmpeg").args([
        "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "avfoundation", "-i", ":0",
        "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "pipe:1",
    ]).stdin(Stdio::null()).stdout(input).stderr(Stdio::null()).spawn()?);
    Ok(())
}
