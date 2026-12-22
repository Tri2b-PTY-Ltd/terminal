# Using Triterm with agents

Triterm's `--tmux` mode gives each window a private tmux server. Agents running
in a pane can inspect and control the other panes of the same window.

## Environment

| Variable | Meaning |
| --- | --- |
| `TRITERM_WINDOW_ID` | Id of the window (also printed by `triterm msg create-window`) |
| `TRITERM_TMUX_SOCKET` | The window's private tmux socket; used by `triterm panes` |
| `TMUX_PANE` | The pane the process runs in (set by tmux) |

## `triterm panes`

```sh
triterm panes list                                   # JSON: id, title, path, command, attention, tag, pid
triterm panes split --cwd ~/repo --name api --tag PJ-12 -- claude   # prints {"pane":"%3"}
triterm panes split --down -t %3 -- npm test         # stack below pane %3
triterm panes capture -t %3 --lines 100              # scrollback text
triterm panes name reviewer                          # rename the current pane
triterm panes tag PJ-12                              # attach a task id; an empty tag clears it
triterm panes focus -t %3
triterm panes close -t %3
```

Panes are always addressed by exact id (`%<number>`); `-t` defaults to `$TMUX_PANE`. The command only
reaches Triterm's own `alacritty-<pid>-<window>` tmux servers.

## Knowing which agent needs you

Agents that ring the terminal bell when they finish or ask for input are flagged in the `Cmd+K` menu as
`Pane [attention]` and listed first (type `attention` to filter). While Triterm is not the focused
application the bell also raises a desktop notification. Names and tags appear in the menu label and
are searchable, as is the last 2000 lines of each pane (`TRITERM_MENU_LINES`, `TRITERM_MENU_PANES`).

`Cmd+K` also has *Jump to previous/next shell prompt*, which uses tmux's OSC 133 prompt marks
(tmux 3.4+, shell integration required).

## Limits

- tmux does not forward OSC 9/777 desktop-notification sequences unless the application wraps them
  for `allow-passthrough`, so the bell is the supported attention signal.
- tmux 3.2 or newer is required; focus-follows-mouse and clipboard-query blocking need 3.7.
- Everything here is Unix-only.
