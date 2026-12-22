# Triterm for agent-based development: analysis

Task: pctl `53d8cd4f-60a5-4193-af8f-6634c656ba89` (project `tri2b`).
Basis: `release/triterm-0.18.0` (`abfc949e`), read-only code review of
`alacritty/src/{tmux,menu,cli,polling/ipc,ssh_audio,upgrade}.rs` and
`alacritty_terminal/src/tty/unix.rs`. Nothing was built or run, so every
finding below is from reading code, not from measurement.

## 1. How Triterm is used today

Agent workflows (Claude Code, Codex, etc.) in a terminal look like: several
long-running agent sessions side by side, each in its own repo or worktree;
a human glancing between them to see who is working, who is blocked and who
has finished; and copying output or commands between them and the host.

What 0.18.0 already gives that workflow:

| Capability | Where | Agent value |
| --- | --- | --- |
| `--tmux`: isolated per-window tmux server (`-L alacritty-<pid>-<window>`), splits, focus-follows-mouse | `tmux.rs` | Several agents per window with no config |
| Cmd+K menu: fuzzy search over the last 2000 lines of every pane (cap 128 panes), focus/split/zoom/close | `menu.rs`, `tmux.rs::menu_entries` | Finds "which pane did the deploy" |
| OSC 52 writes on, queries off | `tmux.rs::session_args` | Agents can copy to the host clipboard, including over SSH, without being able to read it |
| `triterm msg create-window / config / get-config` over a Unix socket | `cli.rs`, `polling/ipc.rs` | Only external control surface |
| `ALACRITTY_WINDOW_ID`, `ALACRITTY_SOCKET` in child env | `tty/unix.rs`, `ipc.rs` | A process can find its own window and socket |
| `triterm upgrade`, `ssh-audio` | `upgrade.rs`, `ssh_audio.rs` | Not agent-specific |

## 2. Gaps (ranked by impact on agent work)

### G1. No machine-readable control plane (high)
`SocketMessage` has three variants: `CreateWindow`, `Config`, `GetConfig`.
Everything pane-related (split, focus, close, list) is reachable only through
the Cmd+K menu, which is human-only. The tmux socket name embeds the Triterm
pid and window id and is never exposed, so an agent inside a pane cannot
reliably address its siblings. (`TRITERM_APP_TMUX` is an internal marker
removed at startup, `cli.rs:91-94`.)

Consequence: an orchestrator agent cannot "open a pane in repo X running
command Y", "tell me which panes are idle", or "focus the pane that needs me".

### G2. No attention signal (high)
The only notification path is the visual bell and an optional `bell.command`.
No OSC 9 / 99 / 777 desktop-notification handling and no shell-integration
marks (OSC 133) were found in `alacritty_terminal`; the only OSC the code
mentions by name is 52. Agents signal "done / needs input" by emitting
exactly these. With several panes and `status off` in tmux
(`session_args` sets `status off`), nothing shows which pane changed.

### G3. Menu cost and shape (medium)
`menu_entries` runs one `tmux capture-pane -S -2000` per pane, synchronously
in sequence, each time the menu opens (the UI shows "Loading session text...").
Agent panes are the worst case: long scrollback, many panes. Search is plain
substring match with every query word required; there is no ranking, no
recency, and no distinction between "pane title" and "pane content" hits.
The 128-pane cap truncates silently.

### G4. No structured output capture (medium)
Agents benefit from "give me the last command's output / exit status".
Without OSC 133 marks, capture is "last N lines of scrollback" via tmux only,
and only through the human menu.

### G5. Pane identity is weak (medium)
Menu labels are `session:window.pane | title | cwd | command`. Agent CLIs
mostly leave the title generic. There is no way to name a pane ("api-agent",
"review-agent") or tag it with a pctl task id, so search relies on content.

### G6. Platform asymmetry (low-medium)
`upgrade`, `completions` and the audio/clipboard config are macOS-only;
`--tmux`, `msg` and the menu's pane actions are Unix-only; tmux must be 3.7+
(`supports_hover`), a recent version that many Linux distros do not ship, so
`--tmux` fails closed with an error on older tmux.

### G7. Spawn behaviour (low)
`CreateWindow` takes `WindowOptions` (working dir, command) but returns no
window id, so a caller cannot then address the window it just made.

## 3. Recommendations

Ordered by value per effort. Each is a candidate pctl subtask.

1. **Request/response IPC for panes (G1, G7).** Add `SocketMessage` variants
   `ListPanes`, `Split{pane,dir,cwd,command}`, `Focus`, `Close`, `Capture{pane,lines}`,
   `SetPaneName`. Return JSON on the existing reply channel (`GetConfig` already
   shows the pattern: `EventType::IpcGetConfig(Arc<UnixStream>)`). Have
   `CreateWindow` reply with the new window id. Implement by reusing
   `tmux::menu_command` rather than a second code path.
   *Done when:* from inside a pane, `triterm msg list-panes --json` and
   `triterm msg split --cwd X -- cmd` work and are covered by the existing
   private-tmux-socket style test.
2. **Export addressing to children (G1).** Set `TRITERM_WINDOW_ID`,
   `TRITERM_SOCKET` and `TRITERM_PANE` (`$TMUX_PANE` equivalent) in the pane
   environment so agents need no discovery.
3. **Attention signals (G2).** Handle OSC 9/777 (and OSC 99 if cheap) by
   marking the pane and raising a macOS/Linux notification when the window is
   unfocused; add an "attention" prefix or sort-first for those panes in Cmd+K.
   Optionally show a one-line tmux status or window-title badge ("2 waiting").
4. **Make the menu cheap (G3).** Capture lazily: list panes instantly, fetch
   content in a background thread per pane, cache with a generation counter
   (the menu already has `generation` and `loading`). Rank by recency and
   weight title/cwd above content. Make the pane cap and scrollback depth
   configurable and show "N more" instead of truncating silently.
5. **OSC 133 prompt marks (G4).** Parse A/B/C/D marks, store per-line marks,
   and expose "capture last command output" and "jump to previous/next
   prompt" as menu actions and IPC calls.
6. **Pane naming and tagging (G5).** `triterm msg set-pane-name`, shown in the
   menu label; allow a free-form tag so a pctl task id can be attached.
7. **Platform parity (G6).** Document the tmux 3.7 requirement prominently,
   fall back to splits without hover on older tmux, and port `upgrade` to
   Linux using the existing release workflow.

Suggested first slice: items 1 and 2 together. They unlock agent
self-orchestration, and every later item (attention, capture, naming) becomes
another IPC verb on the same plumbing.

## 4. Risks and constraints

- `get-clipboard off` and the per-window private tmux socket are deliberate
  isolation choices. New IPC verbs must stay on the Unix socket (created in the XDG
  runtime dir; no explicit mode is set in `ipc.rs`, so confirm it is
  owner-only before adding sensitive verbs) and must not expose clipboard reads or pane content to anything
  but the owning user; `Capture` is the sensitive one.
- Menu snapshots are explicitly "never persisted" (`menu.rs` header). Any
  caching in rec. 4 must stay in memory and be dropped on close.
- Changes to shared Alacritty files (`event.rs`, `input/`) increase merge
  cost against upstream; keep Triterm logic in `tmux.rs`/`menu.rs` and add
  thin hooks.

## 5. Not verified

- No runtime profiling of menu latency; G3 is inferred from the sequential
  `capture-pane` loop.
- OSC coverage was checked by grep only; confirm against the vte handler
  before starting rec. 3 and 5.
- No existing agent-specific analysis was found (searched worktrees, pctl,
  Notion), so this is not reconciled with any prior one.
