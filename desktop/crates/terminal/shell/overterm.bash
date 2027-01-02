# What bash tells Overterm: where a prompt, what is typed at it and a command's
# output begin and how it ended (OSC 133), the folder (OSC 7), the title, and
# the cursor at the prompt. Written from bash's manual and the sequences' own
# descriptions, for bash 3.2 and up. Everything here begins with _overterm_.
#
# Bash gives a login shell no file besides the person's own, so Overterm starts
# one that isn't a login's with this for its --rcfile, and it reads what a
# login shell would.

_overterm_features=$OVERTERM_SHELL_FEATURES
unset OVERTERM_SHELL_FEATURES

# As in a login shell.
logout() { exit "${1-$?}"; }

[ -r /etc/profile ] && . /etc/profile
if [ -r ~/.bash_profile ]; then
  . ~/.bash_profile
elif [ -r ~/.bash_login ]; then
  . ~/.bash_login
elif [ -r ~/.profile ]; then
  . ~/.profile
fi

[ -n "$(trap -p EXIT)" ] || trap '[ -r ~/.bash_logout ] && . ~/.bash_logout' EXIT

_overterm_running=
_overterm_history=
_overterm_waiting=
_overterm_none=-
_overterm_a='\[\e]133;A;redraw=last;cl=line\a\]'
_overterm_b='\[\e]133;B\a\]'
_overterm_more='\[\e]133;P;k=s\a\]'

# As a part of a URL, in _overterm_reply. Letters outside ASCII are left as
# they are.
_overterm_url() {
  _overterm_reply=${1//\%/%25}
  _overterm_reply=${_overterm_reply//$'\n'/%0A}
  _overterm_reply=${_overterm_reply//$'\t'/%09}
  _overterm_reply=${_overterm_reply//;/%3B}
  _overterm_reply=${_overterm_reply//\#/%23}
  _overterm_reply=${_overterm_reply//\?/%3F}
  _overterm_reply=${_overterm_reply// /%20}
  _overterm_reply=${_overterm_reply//[[:cntrl:]]/}
}

# The terminal leaves out a mark of more than 2,048 bytes, and with it the start
# of the command: its line is cut, not in the middle of a %20.
_overterm_cut() {
  local LC_ALL=C
  _overterm_reply=${_overterm_reply:0:1900}
  case $_overterm_reply in
    *%) _overterm_reply=${_overterm_reply%?} ;;
    *%?) _overterm_reply=${_overterm_reply%??} ;;
  esac
}

# The folder as a part of a URL, in _overterm_reply.
_overterm_here() { _overterm_url "$PWD"; }

# Git's bash, MSYS2's and Cygwin's have names of their own for Windows' folders,
# which only they know: they are asked for the usual one, once a folder, as that
# starts a process.
_overterm_at=
_overterm_there=
case $OSTYPE in
  msys | cygwin)
    _overterm_here() {
      if [ "$PWD" != "$_overterm_at" ]; then
        _overterm_at=$PWD
        _overterm_url "$(builtin pwd -W 2>/dev/null || command cygpath -m "$PWD" 2>/dev/null)"
        case $_overterm_reply in '' | /*) ;; *) _overterm_reply=/$_overterm_reply ;; esac
        _overterm_there=$_overterm_reply
      fi
      _overterm_reply=$_overterm_there
    } ;;
esac

# The last line of the history in _overterm_reply, its number in
# _overterm_number.
_overterm_last() {
  _overterm_reply=$(HISTTIMEFORMAT= builtin history 1 2>/dev/null)
  _overterm_number=${_overterm_reply#"${_overterm_reply%%[! ]*}"}
  _overterm_number=${_overterm_number%%[!0-9]*}
  _overterm_reply=${_overterm_reply#*"$_overterm_number"}
  _overterm_reply=${_overterm_reply:2}
}

# The first at a prompt, for the exit code, which it hands on. It is given $_,
# which is any command's last word: the prompt's own commands would change it,
# and it is the last word of the last of them for that. The end of what it says
# takes the keyboard back from a program that asked for keys in Kitty's way and
# died.
_overterm_ended() {
  local code=$?
  _overterm_word=${1-}
  if [ -n "$_overterm_running" ]; then
    _overterm_running=
    builtin printf '\e]133;D;%s\a\e[=0u' "$code"
  fi
  return "$code"
}

# The marks around a prompt, which others may have set again since.
_overterm_mark() {
  local text=$PS1
  text=${text//"$_overterm_a"/}
  text=${text//"$_overterm_b"/}
  # A lone \ at the end would take ours for its own.
  case $text in *\\) ;; *) PS1=$_overterm_a$text$_overterm_b ;; esac
  text=${PS2-}
  text=${text//"$_overterm_more"/}
  text=${text//"$_overterm_b"/}
  case $text in *\\) ;; *) PS2=$_overterm_more$text$_overterm_b ;; esac
}

# The last at a prompt.
_overterm_prompt() {
  local code=$? _overterm_reply _overterm_number folder=$PWD
  _overterm_mark
  _overterm_here
  [ -z "$_overterm_reply" ] ||
    builtin printf '\e]7;file://%s%s\a' "$HOSTNAME" "$_overterm_reply"
  case ,$_overterm_features, in
    *,cursor:blink,*) builtin printf '\e[5 q' ;;
    *,cursor,*) builtin printf '\e[6 q' ;;
  esac
  case ,$_overterm_features, in *,title,*)
    case $folder in "$HOME" | "$HOME"/*) folder="~${folder#"$HOME"}" ;; esac
    builtin printf '\e]2;%s\a' "${folder//[[:cntrl:]]/ }" ;;
  esac
  _overterm_last
  _overterm_history=$_overterm_number
  _overterm_begin
  _overterm_waiting=1
  return "$code"
}

# Says that a command starts, with its line where the history has it: one that
# is kept out of the history has none.
_overterm_started() {
  local _overterm_reply _overterm_number command=
  _overterm_last
  [ "$_overterm_number" = "$_overterm_history" ] || command=$_overterm_reply
  _overterm_url "${command:0:1900}"
  _overterm_cut
  builtin printf '\e]133;C;cmdline_url=%s\a' "$_overterm_reply"
  case ,$_overterm_features, in *,cursor*) builtin printf '\e[0 q' ;; esac
  case ,$_overterm_features, in *,title,*)
    command=${command:0:256}
    [ -z "$command" ] || builtin printf '\e]2;%s\a' "${command//[[:cntrl:]]/ }" ;;
  esac
}

if [ "${BASH_VERSINFO[0]}" -gt 4 ] || { [ "${BASH_VERSINFO[0]}" = 4 ] && [ "${BASH_VERSINFO[1]}" -ge 4 ]; }; then
  # Bash prints PS0 when it has read a command and before it runs it. The
  # arithmetic is done in this shell, the function in one of its own.
  _overterm_ps0='${_overterm_none:0:$((_overterm_running=1,0))}$(_overterm_started)'
  _overterm_begin() {
    case ${PS0-} in *"$_overterm_ps0"*) ;; *) PS0=${PS0-}$_overterm_ps0 ;; esac
  }
else
  # Bash of a Mac. A trap runs before every command: the first after a prompt
  # is the line's. $_ stays what it was by being the trap's own last word.
  # Someone else's trap stays, and commands go untold; so does a line that is
  # one subshell, ( … ), before which this bash runs no trap.
  _overterm_begin() { :; }
  _overterm_debug() {
    if [ -n "$_overterm_waiting" ] && [ -z "${COMP_LINE-}" ]; then
      case $1 in
        _overterm_*) _overterm_waiting= ;;
        *)
          _overterm_waiting=
          _overterm_running=1
          _overterm_started >/dev/tty 2>/dev/null ;;
      esac
    fi
  }
  [ -n "$(trap -p DEBUG)" ] || trap '_overterm_debug "$BASH_COMMAND" "$_"' DEBUG
fi

# Around their own, which may be a list of commands (bash 5.1) or their text.
_overterm_before='_overterm_ended "$_"'
_overterm_after='_overterm_prompt "$_overterm_word"'
case $(builtin declare -p PROMPT_COMMAND 2>/dev/null) in
  'declare -a'*)
    PROMPT_COMMAND=("$_overterm_before" "${PROMPT_COMMAND[@]}" "$_overterm_after") ;;
  *)
    PROMPT_COMMAND=$_overterm_before${PROMPT_COMMAND:+$'\n'$PROMPT_COMMAND}$'\n'$_overterm_after ;;
esac
unset _overterm_before _overterm_after
