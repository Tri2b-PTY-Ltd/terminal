<p align="center">
    <img width="200" alt="Alacritty Logo" src="https://raw.githubusercontent.com/alacritty/alacritty/master/extra/logo/compat/alacritty-term%2Bscanlines.png">
</p>

<h1 align="center">Alacritty - A fast, cross-platform, OpenGL terminal emulator</h1>

<p align="center">
  <img alt="Alacritty - A fast, cross-platform, OpenGL terminal emulator"
       src="https://raw.githubusercontent.com/alacritty/alacritty/master/extra/promo/alacritty-readme.png">
</p>

## About

Alacritty is a modern terminal emulator that comes with sensible defaults, but
allows for extensive [configuration](#configuration). By integrating with other
applications, rather than reimplementing their functionality, it manages to
provide a flexible set of [features](./docs/features.md) with high performance.
The supported platforms currently consist of BSD, Linux, macOS and Windows.

The software is considered to be at a **beta** level of readiness; there are
a few missing features and bugs to be fixed, but it is already used by many as
a daily driver.

Precompiled binaries are available from the [GitHub releases page](https://github.com/alacritty/alacritty/releases).

Join [`#alacritty`] on libera.chat if you have questions or looking for a quick help.

[`#alacritty`]: https://web.libera.chat/gamja/?channels=#alacritty

## Features

You can find an overview over the features available in Alacritty [here](./docs/features.md).

## Further information

- [Announcing Alacritty, a GPU-Accelerated Terminal Emulator](https://jwilm.io/blog/announcing-alacritty/) January 6, 2017
- [A talk about Alacritty at the Rust Meetup January 2017](https://www.youtube.com/watch?v=qHOdYO3WUTk) January 19, 2017
- [Alacritty Lands Scrollback, Publishes Benchmarks](https://jwilm.io/blog/alacritty-lands-scrollback/) September 17, 2018

## Installation

**macOS tab completion:** drag Triterm into Applications, then double-click
**Install Triterm Completions.command** on the disk image. This opt-in step
adds a marked block to your Zsh startup file. Open a new shell, type
`triterm upgr`, then press Tab. The command must be on your PATH. The
completion definitions follow the installed app when you upgrade it.

For Bash, source `/Applications/Triterm.app/Contents/Resources/completions/triterm.bash`
from your Bash startup file. For Fish, link the bundled `triterm.fish` into
`~/.config/fish/completions/`. You can also print definitions with
`triterm completions zsh`, `triterm completions bash`, or `triterm completions fish`.

On macOS, run `triterm upgrade` from an installed Triterm.app. If the CLI is
not on your PATH, run `/Applications/Triterm.app/Contents/MacOS/triterm upgrade`
instead (adjust the path if installed elsewhere). The command uses GitHub CLI
(`gh`; sign in with `gh auth login` if necessary). It prefers the latest stable
release, or the latest published prerelease if there is no stable release. The
release must be newer than the installed build in Git history; older and equal
releases leave the app unchanged. The DMG checksum and app signature are
verified before replacing the installed app.
The installer does not quit Triterm or modify your settings. Quit and reopen
when ready to use the new version. Older builds need a one-time manual install
of a version that includes the command.

Alacritty can be installed by using various package managers on Linux, BSD,
macOS and Windows.

Prebuilt binaries for macOS and Windows can also be downloaded from the
[GitHub releases page](https://github.com/alacritty/alacritty/releases).

For everyone else, the detailed instructions to install Alacritty can be found
[here](INSTALL.md).

### Triterm releases

Publish each Triterm release with a fresh `triterm-vMAJOR.MINOR.PATCH` tag,
for example `triterm-v0.18.0`. Components are nonnegative integers without
leading zeros. The release workflow rejects suffixes such as `-dev.2`,
prerelease identifiers, and build metadata before installing dependencies or
building the universal macOS installer.

The workflow creates a stable GitHub release for the exact triggering tag and
attaches `Triterm.dmg`. A rerun for an existing release fails without replacing
its assets; use a new version and tag for the next release. Existing prereleases
and their tags remain unchanged. Cargo and app bundle versions are maintained
separately from the release tag.

### Requirements

- At least OpenGL ES 2.0
- [Windows] ConPTY support (Windows 10 version 1809 or higher)

## Configuration

You can find the documentation for Alacritty's configuration in `man 5
alacritty`, or by looking at [the website] if you do not have the manpages
installed.

[the website]: https://alacritty.org/config-alacritty.html

Alacritty doesn't create the config file for you, but it looks for one in the
following locations:

1. `$XDG_CONFIG_HOME/alacritty/alacritty.toml`
2. `$XDG_CONFIG_HOME/alacritty.toml`
3. `$HOME/.config/alacritty/alacritty.toml`
4. `$HOME/.alacritty.toml`
5. `/etc/alacritty/alacritty.toml`

On Windows, the config file will be looked for in:

* `%APPDATA%\alacritty\alacritty.toml`

## Contributing

A guideline about contributing to Alacritty can be found in the
[`CONTRIBUTING.md`](CONTRIBUTING.md) file.

## tmux panes

On Unix, run `triterm --tmux` to open a window with an isolated session. This
mode uses [tmux] 3.7 or newer and starts with tmux's default
bindings. Its isolated server enables OSC 52 clipboard writes (`set-clipboard on`)
and disables clipboard queries (`get-clipboard off`), so tmux copy mode and OSC 52
writes from applications can copy text to the local system clipboard, including
through SSH. Alacritty's `terminal.osc52` setting must allow copying (the default).
Clipboard image transfer is separate from this text-only mechanism.

On macOS, an isolated window also loads the optional clipboard helper's
`~/.local/share/tri2b-terminal/ssh-image-paste/tmux.conf` if installed. This
lets its configured paste shortcut handle clipboard text and, in a supported
local or direct-SSH session, attach an image. The window still ignores the
general `~/.tmux.conf`. Without the helper, keep Cmd+V bound to the native
`Paste` action for text rather than sending the helper's private key sequence.

Launching Triterm.app through Finder, Dock, or `open -a Triterm` enables this mode
by default, including new windows created by the running app. Direct command-line
launches still require `--tmux`. On macOS, tmux lookup checks PATH first, then
`/opt/homebrew/bin` and `/usr/local/bin` for GUI launches without Homebrew in PATH.

A configured `terminal.shell.program` of `tmux` (including an absolute path) is
handled by the isolated session itself, which starts the default user shell.
Other configured shells and explicit `-e` commands are preserved; an explicit
`-e tmux` still requests a nested tmux invocation.

- Press `Ctrl+b`, then `%`, to split the active pane side by side.
- Press `Ctrl+b`, then `"`, to split the active pane into top and bottom panes.
- Press `Ctrl+b`, then `x`, and confirm with `y` to close the active pane.
  You can also type `exit` in its shell.
- Move the pointer into a pane to focus it without clicking. Drag a border to
  resize the panes.

On macOS, these shortcuts are also available in `--tmux` windows:

| Shortcut | Action |
| --- | --- |
| `Cmd+D` | Split the active pane side by side. |
| `Cmd+Shift+D` | Split the active pane into top and bottom panes. |
| `Cmd+Option+Arrow` | Resize the active pane in the arrow's direction. |
| `Cmd+Enter` | Zoom the active pane; press again to restore the pane layout. |

Triterm hides the status bar in its own tmux sessions. Use `Cmd+Enter` to zoom or
restore a pane. Your other tmux sessions are unaffected.
This control is shared by the window and acts on the currently focused pane.

Use `triterm msg create-window --tmux` to open a pane-enabled window in an
existing Alacritty process. Closing or detaching from the window ends its tmux
session and closes its panes.

On macOS, explicitly run `triterm ssh-audio audio-host` to start a microphone
and playback bridge for one compatible SSH session. Ordinary `ssh` never starts
the bridge. FFmpeg is required locally. See [two-way audio over SSH](docs/audio-over-ssh.md).

### Optional Zsh prompt navigation

To edit a long command that wraps across several screen rows, add this after
your Zsh key bindings in `~/.zshrc` and open a fresh Triterm pane:

```zsh
source /Applications/Triterm.app/Contents/Resources/triterm-prompt-navigation.zsh
```

For a source build, use the path to
[`extra/zsh/triterm-prompt-navigation.zsh`](extra/zsh/triterm-prompt-navigation.zsh)
instead. Up and Down navigate the visible rows of a wrapped command; on a
single row the original arrow bindings still apply. Click on the command to
place its real insertion cursor. Hold Shift for ordinary terminal selection,
or set `TRITERM_PROMPT_NAV_MOUSE=0` before sourcing for arrow navigation only.
Remove the source line to turn the feature off.

The helper is off unless sourced and only acts in Zsh’s insert keymaps when
the shell is running directly inside tmux: Triterm.app's default pane mode or `triterm --tmux`. Standalone
sessions and a plain SSH shell are unchanged. It maps printable ASCII input
with soft line wraps when the command fits in the pane. Text containing hard
newlines, Unicode or tabs retains normal Zsh editing. It turns off mouse reporting when a command runs so
full-screen apps keep their own keys and clicks.

## FAQ

**_Is it really the fastest terminal emulator?_**

Benchmarking terminal emulators is complicated. Alacritty uses
[vtebench](https://github.com/alacritty/vtebench) to quantify terminal emulator
throughput and manages to consistently score better than the competition using
it. If you have found an example where this is not the case, please report a
bug.

Other aspects like latency or framerate and frame consistency are more difficult
to quantify. Some terminal emulators also intentionally slow down to save
resources, which might be preferred by some users.

If you have doubts about Alacritty's performance or usability, the best way to
quantify terminal emulators is always to test them with **your** specific
usecases.

**_Why isn't feature X implemented?_**

Alacritty has many great features, but not every feature from every other
terminal. This could be for a number of reasons, but sometimes it's just not a
good fit for Alacritty. The Tri2b fork provides optional [tmux panes](#tmux-panes)
for split layouts.

[tmux]: https://github.com/tmux/tmux

## License

Alacritty is released under the [Apache License, Version 2.0].

[Apache License, Version 2.0]: https://github.com/alacritty/alacritty/blob/master/LICENSE-APACHE


### Action menu

Press **Cmd+K** on macOS or **Ctrl+K** on other platforms to open the action
menu. Type to filter actions and running sessions, use Up/Down (or Tab/Shift+Tab)
to select, Enter to run, and Escape (or the shortcut again) to close. Clipboard
paste and committed IME text work in the query.

Session results search window titles and up to 2,000 lines of retained terminal
text. Managed tmux windows also search pane titles, working directories, current
commands and up to 2,000 lines of pane history, collected in the background.
Selecting a result focuses its window and exact tmux pane. Closed sessions are
not restored, and snapshots are kept only while the menu is open.

Pane actions include paste plus split, zoom and close for managed tmux panes.
Terminal actions include selection copy, terminal scrollback search/clear, a new
window, fullscreen and font sizing. Cmd+K replaces the previous macOS clear-history shortcut;
clear scrollback remains available in the menu.

Search for **Theme: Light** or **Theme: Dark** to change the colours in all
windows. The choice is saved in `~/.config/triterm/theme` (or under
`$XDG_CONFIG_HOME/triterm/theme`) and restored when Triterm starts. These
built-in themes replace configured terminal colours while selected. Text size
changes also persist across launches; the reset-font-size shortcut restores the
configured size.

Applications that subscribe to colour-scheme changes (mode 2031), including
tmux 3.8 in Triterm's managed panes, are notified when switching between light
and dark. Older tmux versions may not support these notifications.
This refreshes tmux's cached default colours for subsequent OSC 10/11 queries.
Application-specified RGB colours remain unchanged. Some applications cache
colours for their entire session: Codex CLI 0.177.4, for example, does not reload
its palette live inside tmux. Once Codex is idle, exit normally and run
`codex resume <SESSION_ID>` after changing Triterm's theme so it can query the
new colours. Finish or cancel pending approvals and commands first; resuming
a conversation does not guarantee restoration of an in-flight operation.
A redraw alone does not refresh its palette. While an approval is pending,
keep Triterm's theme matched to the palette Codex started with (for example,
**Theme: Light** for a pale panel) until it is safe to resume.
