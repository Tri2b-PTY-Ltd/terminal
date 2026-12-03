#!/usr/bin/env python3
"""Exercise the optional prompt editor through a disposable tmux client.

Run with zsh and tmux 3.7+ installed. No user's shell config, pane or history is
loaded, and no test command invokes network access.
"""

import fcntl
import os
from pathlib import Path
import pty
import select
import shlex
import shutil
import struct
import subprocess
import tempfile
import termios
import time
import unittest


class PromptNavigationTests(unittest.TestCase):
    def _start(self, *, enable=True, mouse=True):
        self.tmp = tempfile.TemporaryDirectory(prefix="triterm-prompt-")
        self.addCleanup(self.tmp.cleanup)
        directory = Path(self.tmp.name)
        self.socket = str(directory / "tmux")
        env = os.environ.copy()
        env.pop("TMUX", None)
        env.update(TERM="xterm-256color", ZDOTDIR=self.tmp.name)
        self.env = env
        self.columns = 40
        self.lines = 14
        self.state = directory / "state"
        plugin = Path(__file__).resolve().parents[1] / "extra/zsh/triterm-prompt-navigation.zsh"
        config = f"source {shlex.quote(str(plugin))}\n" if enable else ""
        if not mouse:
            config = "TRITERM_PROMPT_NAV_MOUSE=0\n" + config
        (directory / ".zshrc").write_text(
            "PROMPT='test> '\nRPROMPT=''\nHISTFILE=/dev/null\n"
            "bindkey -e\n"
            + config
            + f"_fixture_snapshot() {{ print -r -- \"$CURSOR/$BUFFERLINES/$BUFFER\" > {shlex.quote(str(self.state))}; }}\n"
            "zle -N _fixture_snapshot\n"
            "bindkey '^X^V' _fixture_snapshot\n"
            "_fixture_select_mode() { zle -K vicmd; }\n"
            "_fixture_insert_mode() { zle -K emacs; }\n"
            "zle -N _fixture_select_mode; zle -N _fixture_insert_mode\n"
            "bindkey -M emacs '^X^K' _fixture_select_mode\n"
            "bindkey -M vicmd '^X^K' _fixture_insert_mode\n"
        )

        self.child, self.master = pty.fork()
        if self.child == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", self.lines, self.columns, 0, 0))
            cmd = [
                shutil.which("tmux"), "-S", self.socket, "-f", "/dev/null",
                "new-session", shlex.join([shutil.which("zsh"), "-d"]),
                ";", "set-option", "-g", "mouse", "on",
                ";", "set-option", "-g", "status", "on",
                ";", "set-option", "-g", "status-position", "top",
            ]
            os.execve(cmd[0], cmd, env)
        self.addCleanup(self._stop)
        self._drain()

    def _stop(self):
        subprocess.run(
            ["tmux", "-S", self.socket, "kill-server"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=self.env,
        )
        os.close(self.master)
        try:
            os.waitpid(self.child, os.WNOHANG)
        except ChildProcessError:
            pass

    def _drain(self, seconds=0.18):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            readable, _, _ = select.select([self.master], [], [], max(0, deadline - time.monotonic()))
            if readable:
                try:
                    os.read(self.master, 65536)
                except OSError:
                    break

    def _tmux(self, *args):
        return subprocess.check_output(
            ["tmux", "-S", self.socket, *args], env=self.env, text=True
        ).strip()

    def _send(self, data, settle=0.10):
        os.write(self.master, data)
        self._drain(settle)

    def _snapshot(self):
        self.state.unlink(missing_ok=True)
        self._send(b"\x18\x16")
        for _ in range(15):
            if self.state.exists():
                cursor, lines, text = self.state.read_text().rstrip("\n").split("/", 2)
                return int(cursor), int(lines), text
            self._drain(0.05)
        self.fail(f"ZLE didn't report fixture state. Pane: {self._tmux('capture-pane', '-p')}")

    def _mouse(self, relative_to_cursor, button=0, release=False):
        # cursor_x/y are pane-relative and zero-based. Add the leading status
        # row before emitting the same 1-based report that Triterm sends tmux.
        fmt = "#{cursor_x} #{cursor_y} #{pane_width} #{pane_left} #{pane_top}"
        x, y, width, left, top = map(int, self._tmux("display-message", "-p", fmt).split())
        target = y * width + x + relative_to_cursor
        tx, ty = target % width + left + 1, target // width + top + 2
        self._send(f"\x1b[<{button};{tx};{ty}{'m' if release else 'M'}".encode())

    def test_wrapped_movement_targets_the_edit_buffer(self):
        self._start()
        command = "echo " + "q" * 100
        self._send(command.encode())
        cursor, lines, value = self._snapshot()
        self.assertGreater(lines, 1)
        self.assertEqual((cursor, value), (len(command), command))

        self._send(b"\x1b[A")
        self.assertEqual(self._snapshot()[0], len(command) - self.columns)
        self._send(b"\x1b[B")
        self.assertEqual(self._snapshot()[0], len(command))
        self._send(b"\x1b[B")
        self.assertEqual(self._snapshot()[0], len(command))

        self._mouse(-57)
        self.assertEqual(self._snapshot(), (len(command) - 57, lines, command))
        self._send(b"X")
        i = len(command) - 57
        self.assertEqual(self._snapshot()[2], command[:i] + "X" + command[i:])
        self._mouse(-i - 3)  # The prompt prefix, not editable text.
        self.assertEqual(self._snapshot()[0], i + 1)
        self._mouse(len(command) - i + 7)  # After the editable text.
        self.assertEqual(self._snapshot()[0], i + 1)

        self._send(b"\x05\x1b[A\x1b[AY")  # End, two immediate Up keys, type.
        cursor, _, value = self._snapshot()
        offset = len(command) + 1 - 2 * self.columns
        expected = command[:i] + "X" + command[i:]
        self.assertEqual((cursor, value), (offset + 1, expected[:offset] + "Y" + expected[offset:]))

    def test_short_command_and_outside_prompt(self):
        self._start()
        self._send(b"echo ABC")
        self._mouse(-2)
        self.assertEqual(self._snapshot()[0], 6)
        self._mouse(-2, release=True)
        self.assertEqual(self._snapshot()[0], 6)

        # A long-running command receives no prompt mouse tracking, and the
        # next ZLE prompt enables it again. The fixture is sandbox-local.
        self._send(b"\x15sleep 5\r")
        mode = self._tmux("display-message", "-p", "#{mouse_standard_flag} #{mouse_sgr_flag}")
        self.assertEqual(mode, "0 0")
        self._send(b"\x03")
        mode = self._tmux("display-message", "-p", "#{mouse_standard_flag} #{mouse_sgr_flag}")
        self.assertEqual(mode, "1 1")

    def test_normal_history_and_vi_command_mode(self):
        self._start()
        self._send(b"echo previous\r")
        self._send(b"echo current")
        self._send(b"\x1b[A")
        self.assertEqual(self._snapshot()[2], "echo previous")
        self._send(b"\x1b[B")
        self.assertEqual(self._snapshot()[2], "echo current")

        mode = "#{mouse_standard_flag} #{mouse_sgr_flag}"
        self._send(b"\x18\x0b")
        self.assertEqual(self._tmux("display-message", "-p", mode), "0 0")
        self._send(b"\x18\x0b")
        self.assertEqual(self._tmux("display-message", "-p", mode), "1 1")

    def test_exact_wrap_boundaries_and_adjacent_panes(self):
        self._start()
        # A nonzero pane offset must be translated by tmux before it arrives
        # at the shell. Move this pane to the right of a newly created pane.
        self._tmux("split-window", "-hb", "-d", "sleep 5")
        self._tmux("select-pane", "-t", "%0")
        width, left = map(
            int, self._tmux("display-message", "-p", "#{pane_width} #{pane_left}").split()
        )
        self.assertGreater(left, 0)
        base = "echo "
        for length in (width - len("test> "), 2 * width - len("test> ")):
            with self.subTest(length=length):
                self._send(b"\x15")
                command = base + "a" * (length - len(base))
                self._send(command.encode())
                self.assertEqual(self._snapshot()[0], length)
                self._mouse(-3)
                self.assertEqual(self._snapshot()[0], length - 3)

    def test_no_mouse_option_keeps_arrows_without_reporting(self):
        self._start(mouse=False)
        self.assertEqual(self._tmux("display-message", "-p", "#{mouse_standard_flag} #{mouse_sgr_flag}"), "0 0")
        command = "echo " + "q" * 60
        self._send(command.encode())
        self._send(b"\x1b[A")
        self.assertEqual(self._snapshot()[0], len(command) - self.columns)

    def test_opt_in_is_off_by_default(self):
        self._start(enable=False)
        self.assertEqual(self._tmux("display-message", "-p", "#{mouse_standard_flag} #{mouse_sgr_flag}"), "0 0")
        self._send(b"echo previous\r")
        command = "echo " + "q" * 60
        self._send(command.encode())
        self._send(b"\x1b[A")
        self.assertEqual(self._snapshot()[2], "echo previous")

    def test_unicode_remains_ordinary_editing(self):
        self._start()
        word = "echo café"
        self._send(word.encode())
        before = self._snapshot()
        self._mouse(-3)
        self.assertEqual(self._snapshot(), before)
        self._send(b"\x1b[D")
        self.assertEqual(self._snapshot()[2], word)


if __name__ == "__main__":
    if not shutil.which("tmux") or not shutil.which("zsh"):
        raise SystemExit("Install zsh and tmux to run the prompt-navigation tests.")
    unittest.main()
