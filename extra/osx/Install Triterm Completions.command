#!/bin/zsh
set -eu

typeset -r completion_path=Contents/Resources/completions/_triterm
if [[ ! -r "/Applications/Triterm.app/$completion_path" && ! -r "$HOME/Applications/Triterm.app/$completion_path" ]]; then
    print -u2 'Install Triterm.app in Applications before setting up completion.'
    exit 1
fi

typeset -r config_dir=${ZDOTDIR:-$HOME}
typeset -r rc="$config_dir/.zshrc"
typeset -r marker='# >>> Triterm tab completion >>>'
mkdir -p -- "$config_dir"
if [[ -e "$rc" && ! -f "$rc" ]]; then
    print -u2 "Not a regular shell startup file: $rc"
    exit 1
fi
if [[ ! -f "$rc" ]] || ! grep -Fxq -- "$marker" "$rc"; then
    cat >> "$rc" <<'ZSH'

# >>> Triterm tab completion >>>
if [[ -r "$HOME/Applications/Triterm.app/Contents/Resources/completions/_triterm" ]]; then
    _triterm_completion="$HOME/Applications/Triterm.app/Contents/Resources/completions/_triterm"
else
    _triterm_completion="/Applications/Triterm.app/Contents/Resources/completions/_triterm"
fi
if [[ -r "$_triterm_completion" ]]; then
    if (( ! $+functions[compdef] )); then
        autoload -Uz compinit
        compinit
    fi
    source "$_triterm_completion"
fi
unset _triterm_completion
# <<< Triterm tab completion <<<
ZSH
fi
print 'Triterm tab completion is ready. Open a new Zsh window.'
