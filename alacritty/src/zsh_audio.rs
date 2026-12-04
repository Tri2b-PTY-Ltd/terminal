//! Per-window zsh bootstrap. No files in the user's startup directory are changed.

use std::{env, fs};

use alacritty_terminal::tty::Options;
use tempfile::TempDir;
use crate::config::ui_config::Program;

pub fn configure(options: &mut Options, shell: Option<&Program>, tmux: bool) -> Option<TempDir> {
    let default_shell = env::var("SHELL").unwrap_or_default();
    let supported = match shell {
        Some(shell) if tmux && shell.program().rsplit('/').next() == Some("tmux") => {
            default_shell == "/bin/zsh"
        },
        Some(shell) => shell.program() == "/bin/zsh" && shell.args().is_empty(),
        None => default_shell == "/bin/zsh",
    };
    if !supported {
        return None;
    }
    let directory = tempfile::Builder::new().prefix("triterm-zsh-").tempdir().ok()?;
    let executable = env::current_exe().ok()?;
    fs::write(directory.path().join(".zshenv"), BOOTSTRAP).ok()?;
    let original = options.env.get("ZDOTDIR").cloned().or_else(|| env::var("ZDOTDIR").ok());
    options.env.insert(String::from("TRITERM_AUDIO_ZDOTDIR_SET"),
        if original.is_some() { "1" } else { "0" }.into());
    options.env.insert(String::from("TRITERM_AUDIO_ZDOTDIR"), original.unwrap_or_default());
    options.env.insert(String::from("TRITERM_AUDIO_EXE"), executable.to_string_lossy().into());
    options.env.insert(String::from("ZDOTDIR"), directory.path().to_string_lossy().into());
    Some(directory)
}

// Restore ZDOTDIR before sourcing the user's .zshenv, so subsequent global and
// user .zprofile/.zshrc/.zlogin files run through zsh's ordinary startup machinery.
// The first prompt comes after all login startup, including macOS path_helper.
const BOOTSTRAP: &str = r#"
if [[ $TRITERM_AUDIO_ZDOTDIR_SET == 1 ]]; then
    export ZDOTDIR=$TRITERM_AUDIO_ZDOTDIR
else
    unset ZDOTDIR
fi
[[ -r ${ZDOTDIR-$HOME}/.zshenv ]] && source "${ZDOTDIR-$HOME}/.zshenv"
if [[ -o interactive ]]; then
    function _triterm_audio_init {
        precmd_functions=(${precmd_functions:#_triterm_audio_init})
        if (( ! ${+aliases[ssh]} && ! ${+functions[ssh]} )) &&
           [[ ${commands[ssh]} == /usr/bin/ssh ]]; then
            function ssh {
                if (( $# == 1 )) && [[ $1 != -* && -t 0 && -t 1 && -t 2 ]]; then
                    "$TRITERM_AUDIO_EXE" --triterm-ssh-audio "$1"
                else
                    command /usr/bin/ssh "$@"
                fi
            }
        fi
        unfunction _triterm_audio_init
    }
    typeset -ga precmd_functions
    precmd_functions+=(_triterm_audio_init)
fi
"#;
