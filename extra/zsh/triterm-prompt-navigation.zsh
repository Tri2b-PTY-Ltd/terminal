# Opt-in editing for a visually wrapped Zsh prompt, not terminal copy mode.
# This file is sourced, never executed as a command.
[[ -o interactive && -t 1 ]] || return 0
[[ -n ${TMUX:-} && ${TMUX_PANE:-} == %<-> ]] || return 0
(( $+commands[tmux] )) || return 0
(( ${+_triterm_prompt_nav_loaded} )) && return 0

autoload -Uz add-zle-hook-widget
zmodload zsh/datetime || return 0
[[ $(command tmux display-message -p -t "$TMUX_PANE" '#{pane_tty}' 2>/dev/null) == "$TTY" ]] || return 0
typeset -g _triterm_prompt_nav_loaded=1
typeset -gi _triterm_prompt_mouse_active=0
typeset -gA _triterm_prompt_original_widgets

_triterm_prompt_mouse_sync() {
    # The insert keymaps can read the packet. Do not leave reporting on in
    # command/visual vi mode, or when running Vim, a pager or any other app.
    if [[ ${TRITERM_PROMPT_NAV_MOUSE:-1} != 0 && ! -o singlelinezle &&
          $KEYMAP == (main|emacs|viins) && $CONTEXT == (start|cont) ]]; then
        if (( ! _triterm_prompt_mouse_active )); then
            print -rn -- $'\e[?1000h\e[?1006h'
            _triterm_prompt_mouse_active=1
        fi
    else
        _triterm_prompt_mouse_off
    fi
}

_triterm_prompt_mouse_off() {
    if (( _triterm_prompt_mouse_active )); then
        print -rn -- $'\e[?1000l\e[?1006l'
        _triterm_prompt_mouse_active=0
    fi
}

_triterm_prompt_linear_buffer() {
    # This path is deliberately conservative: a byte is a screen cell for a
    # printable ASCII command without hard newlines or an inserted prefix.
    # Don't guess offsets for tabs, emoji, wide text or horizontal scrolling.
    [[ $CONTEXT == (start|cont) && ! -o singlelinezle && -n $BUFFER &&
       $BUFFER != *[^\ -\~]* && -z $PREDISPLAY ]] &&
        (( COLUMNS > 1 && LINES > 1 && BUFFERLINES < LINES ))
}

_triterm_prompt_position() {
    emulate -L zsh
    # Let the pane server report its cursor, never request a terminal reply on
    # the editor's input stream. Verify we're querying this shell's own pane.
    local position tty x y width height
    zle -R
    local pane_format='#{pane_tty} #{cursor_x} #{cursor_y} #{pane_width} #{pane_height}'
    position=$(command tmux display-message -p -t "$TMUX_PANE" "$pane_format" 2>/dev/null) || return 1
    local -a fields=( ${=position} )
    (( ${#fields} == 5 )) || return 1
    tty=$fields[1] x=$fields[2] y=$fields[3] width=$fields[4] height=$fields[5]
    [[ $tty == "$TTY" && $x == <0-99999> && $y == <0-99999> &&
       $width == <1-99999> && $height == <1-99999> ]] || return 1
    (( width == COLUMNS && height == LINES && x < width && y < height )) || return 1
    _triterm_row=$(( y + 1 ))
    _triterm_col=$(( x + 1 ))
}

_triterm_prompt_mouse() {
    [[ -o singlelinezle ]] && return 0
    emulate -L zsh
    local LC_NUMERIC=C
    local packet='' byte='' pattern='^([0-9]{1,3});([0-9]{1,5});([0-9]{1,5})([Mm])$'
    local MATCH MBEGIN MEND
    local -a match mbegin mend
    local -F deadline=$(( EPOCHREALTIME + 0.15 )) remaining
    integer i
    # ZLE consumed ESC [ <; only read the rest of a single SGR mouse packet.
    for (( i = 0; i < 16; i++ )); do
        remaining=$(( deadline - EPOCHREALTIME ))
        (( remaining > 0 )) || break
        IFS= read -rs -k 1 -t "$remaining" byte || break
        packet+=$byte
        [[ $byte == [0-9\;] ]] && continue
        break
    done
    if [[ ! $packet =~ $pattern ]]; then
        [[ -n $packet ]] && zle -U "$packet"
        return 0
    fi
    # Plain left press only. Release, wheel and modified clicks never move it.
    [[ $match[1] == 0 && $match[4] == M ]] || return 0
    integer target_col=$(( 10#$match[2] )) target_row=$(( 10#$match[3] ))
    (( target_col >= 1 && target_col <= COLUMNS &&
       target_row >= 1 && target_row <= LINES )) || return 0
    _triterm_prompt_linear_buffer || return 0
    integer _triterm_row=0 _triterm_col=0
    _triterm_prompt_position || return 0
    integer target=$(( CURSOR + (target_row - _triterm_row) * COLUMNS + target_col - _triterm_col ))
    # Ignore output, the prompt prefix, and clicks after the editable text.
    if (( target >= 0 && target <= ${#BUFFER} )); then
        CURSOR=$target
    fi
    return 0
}

_triterm_prompt_vertical() {
    integer direction=$1
    local fallback=${_triterm_prompt_original_widgets[$KEYMAP:$KEYS]:-$2}
    if ! _triterm_prompt_linear_buffer || (( BUFFERLINES <= 1 )); then
        zle "$fallback"
        return $?
    fi
    emulate -L zsh
    integer _triterm_row=0 _triterm_col=0
    _triterm_prompt_position || return 0
    integer left=$(( CURSOR + direction * COLUMNS - _triterm_col + 1 ))
    integer right=$(( left + COLUMNS - 1 ))
    integer target=$(( CURSOR + direction * COLUMNS ))
    # Only move if the adjacent display row actually contains editable text.
    # Clamp to the beginning/end on partial rows. Never recall history from a
    # visibly wrapped command, even when already on its first/last row.
    if (( right >= 0 && left <= ${#BUFFER} )); then
        (( CURSOR = target < 0 ? 0 : target > ${#BUFFER} ? ${#BUFFER} : target ))
    fi
    return 0
}

_triterm_prompt_up() { _triterm_prompt_vertical -1 .up-line-or-history; }
_triterm_prompt_down() { _triterm_prompt_vertical 1 .down-line-or-history; }

zle -N triterm-prompt-mouse _triterm_prompt_mouse
zle -N triterm-prompt-up _triterm_prompt_up
zle -N triterm-prompt-down _triterm_prompt_down
add-zle-hook-widget line-init _triterm_prompt_mouse_sync
add-zle-hook-widget keymap-select _triterm_prompt_mouse_sync
add-zle-hook-widget line-finish _triterm_prompt_mouse_off
# Capture history widgets before replacing a key binding (main is an
# alias for the current insert keymap). Leave key-string macros alone.
_triterm_prompt_install_bindings() {
    emulate -L zsh
    local keymap key binding widget
    local -a parts
    for keymap in main emacs viins; do
        for key in $'\e[A' $'\e[B' $'\eOA' $'\eOB'; do
            binding=$(bindkey -M "$keymap" "$key")
            parts=( ${(z)binding} )
            widget=${parts[2]:-undefined-key}
            if [[ ${(Q)widget} == "$widget" ]]; then
                _triterm_prompt_original_widgets[$keymap:$key]=$widget
            fi
        done
    done
    for keymap in emacs viins; do
        if [[ ${TRITERM_PROMPT_NAV_MOUSE:-1} != 0 ]]; then
            bindkey -M "$keymap" $'\e[<' triterm-prompt-mouse
        fi
        for key in $'\e[A' $'\e[B' $'\eOA' $'\eOB'; do
            if (( ${+_triterm_prompt_original_widgets[$keymap:$key]} )); then
                widget=triterm-prompt-up
                [[ $key == *B ]] && widget=triterm-prompt-down
                bindkey -M "$keymap" "$key" "$widget"
            fi
        done
    done
}
_triterm_prompt_install_bindings
unfunction _triterm_prompt_install_bindings
