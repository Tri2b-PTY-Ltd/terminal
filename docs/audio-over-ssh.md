# Two-way audio over SSH from macOS

This playbook sends the Mac microphone to a remote PipeWire application and
returns remote playback to the Mac. It uses FFmpeg and two SSH stdio streams;
Triterm automatically supervises these streams for a directly typed `ssh audio-host`
in its default macOS zsh shell, including the initial pane and splits in its
isolated `--tmux` session. The manual recipe below also works without integration.

## Automatic audio in Triterm

Open a new Triterm window using `/bin/zsh` as its default shell and type
`ssh audio-host`, replacing the destination with your configured SSH alias.
Authenticate and handle host-key prompts normally. Once the remote login shell
and PTY are accepted, Triterm checks for the remote user's PipeWire socket,
`pw-cat`, `wpctl`, and a usable default sink. If available, it starts the Mac
microphone (`:0`, AVFoundation audio device 0) and returns that sink's playback
to the Mac system default output. Choose **Triterm Mac Microphone** in the remote
application. Triterm does not change the remote default source or install anything.
The sink is fixed for the session; reconnect to select a changed default sink.

Local FFmpeg must provide AVFoundation input and AudioToolbox output, and macOS
must allow its microphone capture. Verify the device index with the preflight
below before relying on automatic capture. Automatic capture has no separate
device selector; use the manual recipe for other devices.

The hook applies only to `ssh` with exactly one destination argument and all
three terminal streams attached to a TTY. SSH options, remote commands, explicit
`-e` launches, non-zsh shells, aliases/functions named `ssh`, and an external
`ssh` other than `/usr/bin/ssh` use ordinary SSH. SSH configurations requesting a
remote command, detached session, disabled stdin or noninteractive session also
fall through. Missing FFmpeg or unsupported OpenSSH options leave SSH ordinary.
After connection, unavailable PipeWire, unknown diagnostic formats, refused extra
channels (for example `MaxSessions=1`), or an audio child failure leave the login
shell working without audio. There is no automatic audio reconnect.

Each window holds a private temporary `ZDOTDIR` bootstrap. It restores the
original `ZDOTDIR` before sourcing the original `.zshenv` once; zsh then loads its
ordinary global/user `.zprofile`, `.zshrc`, and `.zlogin`. A one-shot first-prompt
hook installs the wrapper after login startup and macOS `path_helper`, only when
no user override exists. The isolated tmux server inherits the bootstrap for its
initial shell and later split panes. No global shell configuration is changed.
Existing windows/panes need reopening to gain the hook.

The foreground SSH keeps its normal login-shell request and original stdin,
stdout and stderr terminal descriptors. It uses an owned private ControlPath and
ten-second ControlPersist. A mode-0600 FIFO inside a mode-0700 directory receives
`-E` client diagnostics and is continuously drained. Only exact
`clientloop.c:client_status_confirm()` diagnostics confirming accepted PTY and
shell requests on the same channel enable the probe; remote terminal output can
never provide readiness. This follows the
[OpenSSH channel-success callback](https://github.com/openssh/openssh-portable/blob/master/clientloop.c).
Other diagnostics are forwarded to terminal stderr. The extra debug confirmations
are hidden. An unrecognized client format disables audio for that connection.

Probe and audio clients use only that owned control socket; a failing
`ProxyCommand` prevents them opening a fresh connection if multiplexing fails.
Exit, disconnect or an audio failure stops the owned sidecars. SSH exit also
closes the owned master and removes its FIFO/socket directory. Window closure
removes its shell bootstrap. Normal SSH exit status is returned to zsh. Abrupt
unrecoverable process termination can leave temporary files; ControlPersist
bounds the idle master lifetime. No remote service or persistent host change is
created.

The automatic path has compile/static verification only. Real microphone
permissions, foreground job control, client FIFO behavior across ControlPersist,
tmux startup, restricted `MaxSessions`, and a live remote audio pair remain
unverified end to end. The manual transport evidence below does not establish
those integration behaviors.

```text
Mac microphone -> FFmpeg -> SSH stdin -> PipeWire virtual source -> remote app
Mac output     <- FFmpeg <- SSH stdout <- PipeWire sink monitor <- remote app
```

The streams use signed 16-bit little-endian PCM at 48 kHz: mono upstream and
stereo downstream. They create no audio files, port forwards, or network
listeners. They use SSH connections to the existing SSH server. Raw payloads
are approximately 96 kB/s upstream and 192 kB/s downstream, before SSH overhead.

## Prerequisites and preflight

Run every command below in a **Mac-local shell pane**, including when Triterm
uses tmux. Create fresh local panes if your existing pane is already inside SSH.
The quoted commands following `ssh` run remotely; FFmpeg must run on the Mac.

You need:

- Local `ssh` and FFmpeg built with AVFoundation input and AudioToolbox output.
- A configured SSH alias, illustrated here as `audio-host`, for the intended
  remote user. Substitute your alias in every pane; use your SSH configuration
  rather than copying a test host address.
- Remote `pw-cat` and `wpctl`, plus a running PipeWire session and session
  manager for that same user. A usable sink must already exist, including a
  virtual sink on a headless host. Remote FFmpeg and Triterm are unnecessary.
- Mac microphone permission for the application/launcher running the capture.

Check the local build and list devices without starting a recording:

```sh
ffmpeg -version
ffmpeg -hide_banner -devices
ffmpeg -hide_banner -f avfoundation -list_devices true -i ""
ffmpeg -hide_banner -h muxer=audiotoolbox
```

AVFoundation device listing may finish with an input error after printing the
list; that is expected. In `:0`, the empty video part disables video and `0`
selects audio input index 0. Replace this audio index with the microphone you
intend to use. The tested index 0 was an OpenComm2 Shokz headset; indexes are
machine-specific and can change after reconnecting a device. AudioToolbox index
`-1` uses the Mac system default output. Its help shows output selection options.
See the [FFmpeg device reference](https://ffmpeg.org/ffmpeg-devices.html).

Authenticate interactively first, resolve host-key prompts normally, and exit:

```sh
ssh audio-host
# In the remote shell, type: exit
```

Then check noninteractive access and the remote audio session from the Mac:

```sh
ssh -nT -o BatchMode=yes -o ClearAllForwardings=yes audio-host \
  'command -v pw-cat; command -v wpctl; wpctl status -n'
```

Find the default entry (marked `*`) under Audio / Sinks in `wpctl status -n`.
Use its **node name**, not its numeric ID or friendly description, for the
downstream `--target`. The test host used `auto_null`; your host may use an
`alsa_output...` node or another name. Note the existing default source too if
you intend to change it. Keep noninteractive shell startup output off stdout:
any text emitted before the downstream PCM will corrupt the stream.

## Pane 1: Mac microphone to a remote source

Set your alias and microphone index in this local pane, then run:

```sh
audio_host=audio-host
mic_input=':0'
set -o pipefail
ffmpeg -nostdin -hide_banner -loglevel warning \
  -f avfoundation -i "$mic_input" -vn -ac 1 -ar 48000 -f s16le pipe:1 |
  ssh -T -o BatchMode=yes -o ClearAllForwardings=yes \
    -o ServerAliveInterval=15 -o ServerAliveCountMax=3 "$audio_host" \
    'exec pw-cat --playback --raw --rate 48000 --channels 1 --channel-map MONO --format s16 --target 0 --latency 50ms --properties '\''{ node.name = triterm_mac_mic node.description = "Triterm Mac Microphone" media.class = Audio/Source node.virtual = true }'\'' -'
```

Although `pw-cat` uses playback mode to consume stdin, `media.class = Audio/Source`
publishes an ephemeral source named `triterm_mac_mic`. `--target 0` prevents
automatic attachment to an existing target. In the remote application's input
selector choose **Triterm Mac Microphone** / `triterm_mac_mic` and speak normally.

For an application that only uses the default source, first inspect the new
source's numeric ID, then optionally select it:

```sh
ssh -nT audio-host 'wpctl status -n'
# Replace NEW_SOURCE_ID with the ID of triterm_mac_mic:
ssh -nT audio-host 'wpctl set-default NEW_SOURCE_ID'
```

Restart an existing application capture stream if it retains its old input.
Prefer selecting the source in the application so other applications keep their
existing default. If you change the default, retain the previous source name
and restore its current ID after stopping the bridge.

## Pane 2: Remote sink playback to the Mac

In a second **Mac-local** pane, set the alias again. Replace `auto_null` with
the default sink node name found during preflight. The example expects a normal
PipeWire node name with no shell metacharacters or single quotes.

```sh
audio_host=audio-host
remote_sink=auto_null
set -o pipefail
ssh -nT -o BatchMode=yes -o ClearAllForwardings=yes \
  -o ServerAliveInterval=15 -o ServerAliveCountMax=3 "$audio_host" \
  "exec pw-cat --record --raw --rate 48000 --channels 2 --format s16 --target '$remote_sink' --latency 50ms --properties '{ node.name = triterm_return stream.capture.sink = true }' -" |
  ffmpeg -nostdin -hide_banner -loglevel info \
    -f s16le -ar 48000 -ac 2 -i pipe:0 \
    -f audiotoolbox -audio_device_index -1 -
```

`stream.capture.sink = true` captures the chosen sink's monitor: audio that
applications play into that sink, rather than a remote microphone. Route the
remote application to the same sink. This captures all mixed playback on that
sink. The target remains fixed for this invocation; restart the return route
if the desired sink changes. Start playback remotely and confirm the Mac output
device and volume. An advancing FFmpeg counter confirms processing, but you
must listen to confirm audibility.

Both routes use `-T` to avoid PTY transformations of binary audio. The return
route also uses `-n` because it needs no stdin; **do not add `-n` to the microphone
route**, which carries PCM on stdin. `ClearAllForwardings=yes` suppresses
configured port forwards. See the [OpenSSH manual](https://man.openbsd.org/ssh).

## Stop and verify cleanup

Keep both pipelines in the foreground. Press **Ctrl-C in Pane 1 and Pane 2**;
stopping one direction does not supervise or stop the other. Wait for each local
prompt to return. Closing the SSH stream ends the remote `exec pw-cat` process
and removes its ephemeral node. These commands do not install a service or
persist a PipeWire configuration.

From a local pane, check the graph:

```sh
ssh -nT audio-host 'wpctl status -n'
```

`triterm_mac_mic` and `triterm_return` should disappear. If you changed the default
source, restore the previous source using its current numeric ID and
`wpctl set-default`. On a stalled connection, inspect the specific SSH/FFmpeg
jobs in the relevant local pane and stop those processes; avoid broad `pkill`
commands that could terminate unrelated sessions. A broken pipe or interrupt
message during intentional shutdown is expected.

## Troubleshooting and limits

- **No remote PipeWire connection:** run as the user owning the PipeWire session,
  without `sudo`. Check `ssh -nT audio-host 'id -u; printenv XDG_RUNTIME_DIR; wpctl status -n'`.
  If SSH lacks `XDG_RUNTIME_DIR`, use the actual runtime directory for that user
  (commonly `/run/user/<uid>`) and export it before `exec pw-cat` in each remote
  command. Confirm the socket/session exists; setting the variable alone does
  not start PipeWire. Do not point at another user's session.
- **Silent or missing Mac input:** verify the AVFoundation index, headset mute,
  and macOS System Settings > Privacy & Security > Microphone permissions for
  the launcher/application involved. Reconnects can change device indexes.
- **Silent return:** check that the application plays into the selected remote
  sink, its monitor has links, and the Mac default output is correct/unmuted.
  `auto_null` is a test-host sink name, not a portable default.
- **Wrong speed, noise or channel layout:** both ends must agree on raw format,
  rate and channels. Keep upstream mono and downstream stereo at 48 kHz s16le.
  Check remote shell stdout for banners or diagnostic text.
- **SSH authentication failure:** repeat the interactive preflight and make sure
  your key/agent works with `BatchMode=yes`. Do not put passwords in commands.
- **Echo or feedback:** use headphones and avoid routing the remote mic source
  back into the monitored sink. The bridge supplies no echo cancellation, noise
  suppression, or automatic gain control. Remote calls may need application-level
  echo handling.
- **Dropouts or delay:** `50ms` is a requested PipeWire buffer latency, not an
  end-to-end guarantee. Network jitter, SSH/TCP buffering, device clocks and
  Bluetooth modes can add delay or glitches. This manual recipe has no automatic
  reconnect, device hotplug handling or coordinated failure cleanup.

The [PipeWire pw-cat reference](https://docs.pipewire.org/page_man_pw-cat_1.html)
documents raw stdio, target and latency options. Check the installed version's
`pw-cat --help` if its options differ.

## Tested evidence

On 4 December 2026, the two directions worked with macOS FFmpeg 8.0.1
(AVFoundation and AudioToolbox), an OpenComm2 Shokz input selected with `:0`, the
Mac system default output, and remote PipeWire 1.4.2 / WirePlumber using sink
`auto_null`. A 96,000-sample mic check produced RMS 0.0739862 and peak 1.0, then
discarded the samples. A low-level 440 Hz tone passed through the remote sink
while the local AudioToolbox frame counter advanced. This verifies transport
and processing; it is not a general latency or acoustic-quality measurement.
No audio file was saved and socket inspection showed only SSH connections, with
no audio listener. The commands above express that tested path as foreground
pipelines; the test used temporary process supervisors for lifecycle management.

The macOS [Info.plist template](../extra/osx/Alacritty.app/Contents/Info.plist)
contains `NSMicrophoneUsageDescription`, while the
[Tri2b build workflow](../.github/workflows/tri2b-build.yml) packages a bare
executable. The plist alone does not establish microphone permission for a bare
launch or its FFmpeg child. Those packaging and permission paths still need
real-hardware validation for automatic audio.
