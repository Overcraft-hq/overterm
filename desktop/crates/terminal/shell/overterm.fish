# What fish tells Overterm. Fish 4 marks its prompts and commands (OSC 133) and
# says the folder (OSC 7) and the title itself; this does the first two for
# fish 3, and the cursor for both. Written from fish's manual.
#
# Overterm puts its folder before XDG_DATA_DIRS, where fish looks for files
# like this one; it is taken out again here.

if set -q OVERTERM_XDG_DATA_DIRS
    set -gx XDG_DATA_DIRS $OVERTERM_XDG_DATA_DIRS
    set -e OVERTERM_XDG_DATA_DIRS
else
    set -e XDG_DATA_DIRS
end
set -g __overterm_features (string split , -- "$OVERTERM_SHELL_FEATURES")
set -e OVERTERM_SHELL_FEATURES

if status is-interactive
    if contains -- cursor:blink $__overterm_features
        function __overterm_bar --on-event fish_prompt
            printf '\e[5 q'
        end
    else if contains -- cursor $__overterm_features
        function __overterm_bar --on-event fish_prompt
            printf '\e[6 q'
        end
    end
    if functions -q __overterm_bar
        function __overterm_block --on-event fish_preexec
            printf '\e[0 q'
        end
    end

    if string match -qr '^3\.' -- $version
        function __overterm_prompt --on-event fish_prompt
            printf '\e]7;file://%s%s\a\e]133;A\a' $hostname (string escape --style=url -- $PWD)
        end
        function __overterm_started --on-event fish_preexec
            # The terminal leaves out a mark of more than 2,048 bytes.
            printf '\e]133;C;cmdline_url=%s\a' (string escape --style=url -- "$argv" |
                string sub -l 1900 | string replace -r '%.?$' '')
        end
        function __overterm_ended --on-event fish_postexec
            printf '\e]133;D;%s\a\e[=0u' $status
        end
    end
end
