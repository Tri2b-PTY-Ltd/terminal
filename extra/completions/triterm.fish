# Print an optspec for argparse to handle cmd's options that are independent of any subcommand.
function __fish_triterm_global_optspecs
	string join \n print-events ref-test embed= config-file= socket= q v daemon working-directory= hold tmux e/command= T/title= class= o/option= h/help V/version
end

function __fish_triterm_needs_command
	# Figure out if the current invocation already has a command.
	set -l cmd (commandline -opc)
	set -e cmd[1]
	argparse -s (__fish_triterm_global_optspecs) -- $cmd 2>/dev/null
	or return
	if set -q argv[1]
		# Also print the command, so this can be used to figure out what it is.
		echo $argv[1]
		return 1
	end
	return 0
end

function __fish_triterm_using_subcommand
	set -l cmd (__fish_triterm_needs_command)
	test -z "$cmd"
	and return 1
	contains -- $cmd[1] $argv
end

complete -c triterm -n "__fish_triterm_needs_command" -l embed -d 'X11 window ID to embed Triterm within (decimal or hexadecimal with "0x" prefix)' -r
complete -c triterm -n "__fish_triterm_needs_command" -l config-file -d 'Specify alternative configuration file [default: $XDG_CONFIG_HOME/alacritty/alacritty.toml]' -r -F
complete -c triterm -n "__fish_triterm_needs_command" -l socket -d 'Path for IPC socket creation' -r -F
complete -c triterm -n "__fish_triterm_needs_command" -l working-directory -d 'Start the shell in the specified working directory' -r -F
complete -c triterm -n "__fish_triterm_needs_command" -s e -l command -d 'Command and args to execute (must be last argument)' -r
complete -c triterm -n "__fish_triterm_needs_command" -s T -l title -d 'Defines the window title [default: Triterm]' -r
complete -c triterm -n "__fish_triterm_needs_command" -l class -d 'Defines window class/app_id on X11/Wayland [default: Alacritty]' -r
complete -c triterm -n "__fish_triterm_needs_command" -s o -l option -d 'Override configuration file options [example: \'cursor.style="Beam"\']' -r
complete -c triterm -n "__fish_triterm_needs_command" -l print-events -d 'Print all events to STDOUT'
complete -c triterm -n "__fish_triterm_needs_command" -l ref-test -d 'Generates ref test'
complete -c triterm -n "__fish_triterm_needs_command" -s q -d 'Reduces the level of verbosity (the min level is -qq)'
complete -c triterm -n "__fish_triterm_needs_command" -s v -d 'Increases the level of verbosity (the max level is -vvv)'
complete -c triterm -n "__fish_triterm_needs_command" -l daemon -d 'Do not spawn an initial window'
complete -c triterm -n "__fish_triterm_needs_command" -l hold -d 'Remain open after child process exit'
complete -c triterm -n "__fish_triterm_needs_command" -l tmux -d 'Start an isolated tmux session with focus-follows-mouse panes (requires tmux 3.7+)'
complete -c triterm -n "__fish_triterm_needs_command" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_needs_command" -s V -l version -d 'Print version'
complete -c triterm -n "__fish_triterm_needs_command" -f -a "msg" -d 'Send a message to the Triterm socket'
complete -c triterm -n "__fish_triterm_needs_command" -f -a "panes" -d 'Control the panes of a `--tmux` window: list, split, focus, close, capture, name, tag'
complete -c triterm -n "__fish_triterm_needs_command" -f -a "migrate" -d 'Migrate the configuration file'
complete -c triterm -n "__fish_triterm_needs_command" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -s s -l socket -d 'IPC socket connection path override' -r -F
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -f -a "create-window" -d 'Create a new window in the same Triterm process'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -f -a "config" -d 'Update the Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -f -a "get-config" -d 'Read runtime Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and not __fish_seen_subcommand_from create-window config get-config help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -l working-directory -d 'Start the shell in the specified working directory' -r -F
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -s e -l command -d 'Command and args to execute (must be last argument)' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -s T -l title -d 'Defines the window title [default: Triterm]' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -l class -d 'Defines window class/app_id on X11/Wayland [default: Alacritty]' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -s o -l option -d 'Override configuration file options [example: \'cursor.style="Beam"\']' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -l hold -d 'Remain open after child process exit'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -l tmux -d 'Start an isolated tmux session with focus-follows-mouse panes (requires tmux 3.7+)'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from create-window" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from config" -s w -l window-id -d 'Window ID for the new config' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from config" -s r -l reset -d 'Clear all runtime configuration changes'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from config" -s h -l help -d 'Print help (see more with \'--help\')'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from get-config" -s w -l window-id -d 'Window ID for the config request' -r
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from get-config" -s h -l help -d 'Print help (see more with \'--help\')'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from help" -f -a "create-window" -d 'Create a new window in the same Triterm process'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from help" -f -a "config" -d 'Update the Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from help" -f -a "get-config" -d 'Read runtime Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand msg; and __fish_seen_subcommand_from help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -l tmux-socket -d 'Private tmux socket of the Triterm window (defaults to $TRITERM_TMUX_SOCKET)' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "list" -d 'List every pane of the window as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "split" -d 'Open a new pane next to a pane and print its id as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "focus" -d 'Focus a pane'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "close" -d 'Close a pane'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "capture" -d 'Print the last lines of a pane\'s scrollback'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "name" -d 'Name a pane (shown in the Cmd+K menu)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "tag" -d 'Tag a pane with free-form text such as a task id; an empty tag clears it'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "notify" -d 'Raise a desktop notification for a pane that rang the bell (used by the tmux hook)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and not __fish_seen_subcommand_from list split focus close capture name tag notify help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from list" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -s t -l target -d 'Pane to split (defaults to $TMUX_PANE)' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -l cwd -d 'Working directory of the new pane' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -l name -d 'Title for the new pane' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -l tag -d 'Free-form tag, e.g. a pctl task id' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -l down -d 'Stack the new pane below instead of placing it to the right'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from split" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from focus" -s t -l target -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from focus" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from close" -s t -l target -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from close" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from capture" -s t -l target -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from capture" -s l -l lines -d 'Number of lines of history to include' -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from capture" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from name" -s t -l target -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from name" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from tag" -s t -l target -r
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from tag" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from notify" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "list" -d 'List every pane of the window as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "split" -d 'Open a new pane next to a pane and print its id as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "focus" -d 'Focus a pane'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "close" -d 'Close a pane'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "capture" -d 'Print the last lines of a pane\'s scrollback'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "name" -d 'Name a pane (shown in the Cmd+K menu)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "tag" -d 'Tag a pane with free-form text such as a task id; an empty tag clears it'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "notify" -d 'Raise a desktop notification for a pane that rang the bell (used by the tmux hook)'
complete -c triterm -n "__fish_triterm_using_subcommand panes; and __fish_seen_subcommand_from help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -s c -l config-file -d 'Path to the configuration file' -r -F
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -s d -l dry-run -d 'Only output TOML config to STDOUT'
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -s i -l skip-imports -d 'Do not recurse over imports'
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -l skip-renames -d 'Do not move renamed fields to their new location'
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -s s -l silent -d 'Do not output to STDOUT'
complete -c triterm -n "__fish_triterm_using_subcommand migrate" -s h -l help -d 'Print help'
complete -c triterm -n "__fish_triterm_using_subcommand help; and not __fish_seen_subcommand_from msg panes migrate help" -f -a "msg" -d 'Send a message to the Triterm socket'
complete -c triterm -n "__fish_triterm_using_subcommand help; and not __fish_seen_subcommand_from msg panes migrate help" -f -a "panes" -d 'Control the panes of a `--tmux` window: list, split, focus, close, capture, name, tag'
complete -c triterm -n "__fish_triterm_using_subcommand help; and not __fish_seen_subcommand_from msg panes migrate help" -f -a "migrate" -d 'Migrate the configuration file'
complete -c triterm -n "__fish_triterm_using_subcommand help; and not __fish_seen_subcommand_from msg panes migrate help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from msg" -f -a "create-window" -d 'Create a new window in the same Triterm process'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from msg" -f -a "config" -d 'Update the Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from msg" -f -a "get-config" -d 'Read runtime Triterm configuration'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "list" -d 'List every pane of the window as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "split" -d 'Open a new pane next to a pane and print its id as JSON'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "focus" -d 'Focus a pane'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "close" -d 'Close a pane'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "capture" -d 'Print the last lines of a pane\'s scrollback'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "name" -d 'Name a pane (shown in the Cmd+K menu)'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "tag" -d 'Tag a pane with free-form text such as a task id; an empty tag clears it'
complete -c triterm -n "__fish_triterm_using_subcommand help; and __fish_seen_subcommand_from panes" -f -a "notify" -d 'Raise a desktop notification for a pane that rang the bell (used by the tmux hook)'
