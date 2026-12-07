#!/bin/bash
set -euo pipefail

bundle=target/release/osx/Triterm.app
completions="$bundle/Contents/Resources/completions"
installer='target/release/osx/Install Triterm Completions.command'

for file in _triterm triterm.bash triterm.fish; do
    grep -q 'upgrade' "$completions/$file"
    grep -q 'ssh-audio' "$completions/$file"
done
zsh -n "$completions/_triterm"
bash -n "$completions/triterm.bash"

test -x "$installer"
zsh -n "$installer"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
export HOME="$scratch/home" ZDOTDIR="$scratch/dot"
app="$HOME/Applications/Triterm.app/Contents/Resources/completions"
mkdir -p "$app" "$ZDOTDIR"
cp "$completions/_triterm" "$app/"
printf '%s\n' '# Existing configuration' > "$ZDOTDIR/.zshrc"
zsh "$installer"
cp "$ZDOTDIR/.zshrc" "$scratch/first"
zsh "$installer"
cmp "$scratch/first" "$ZDOTDIR/.zshrc"
grep -Fxq '# Existing configuration' "$ZDOTDIR/.zshrc"
(cd "$HOME" && zsh -f -c 'source "$ZDOTDIR/.zshrc"; [[ ${_comps[triterm]} == _triterm ]]')

# Press Tab in a real Zsh editor and inspect the edit buffer without running upgrade.
cat >> "$ZDOTDIR/.zshrc" <<'ZSH'
bindkey -e
bindkey '^I' expand-or-complete
PROMPT='triterm-completion-ready> '
_capture_completion() { print -r -- "$BUFFER" > "$ZDOTDIR/buffer"; }
zle -N _capture_completion
bindkey '^X^V' _capture_completion
ZSH
export TERM=xterm-256color
python3 - <<'PY'
import os
from pathlib import Path
import pty
import select
import signal
import time

pid, fd = pty.fork()
if pid == 0:
    os.chdir(os.environ["HOME"])
    os.execl("/bin/zsh", "zsh", "-di")

received = b""
def wait_for(condition):
    global received
    deadline = time.monotonic() + 10
    while not condition():
        remaining = deadline - time.monotonic()
        assert remaining > 0, received.decode(errors="replace")
        if select.select([fd], [], [], min(remaining, 0.1))[0]:
            data = os.read(fd, 8192)
            assert data, received.decode(errors="replace")
            received += data

try:
    wait_for(lambda: b"triterm-completion-ready> " in received)
    os.write(fd, b"triterm upgr\t\x18\x16")
    buffer = Path(os.environ["ZDOTDIR"]) / "buffer"
    wait_for(lambda: buffer.exists() and buffer.stat().st_size > 0)
    assert buffer.read_text().strip() == "triterm upgrade", buffer.read_text()
finally:
    os.kill(pid, signal.SIGHUP)
    os.close(fd)
    os.waitpid(pid, 0)
PY
