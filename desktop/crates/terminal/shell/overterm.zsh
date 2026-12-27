# What zsh tells Overterm: where a prompt, what is typed at it and a command's
# output begin and how it ended (OSC 133), the folder (OSC 7), the title, and
# the cursor at the prompt. Written from zsh's manual and the sequences' own
# descriptions. Everything here begins with _overterm_.

typeset -gi _overterm_running=0
typeset -g _overterm_a=$'%{\e]133;A;cl=line\a%}'
typeset -g _overterm_b=$'%{\e]133;B\a%}'
typeset -g _overterm_more=$'%{\e]133;P;k=s\a%}'
typeset -g _overterm_right=$'%{\e]133;P;k=r\a%}'

# To the terminal itself: a prompt may hold back what is printed meanwhile.
_overterm_say() {
  print -rn -- $1 2>/dev/null >$TTY
}

# As a part of a URL, in REPLY. Letters outside ASCII are left as they are.
_overterm_url() {
  REPLY=${1//\%/%25}
  REPLY=${REPLY//$'\n'/%0A}
  REPLY=${REPLY//$'\t'/%09}
  REPLY=${REPLY//;/%3B}
  REPLY=${REPLY//\#/%23}
  REPLY=${REPLY//\?/%3F}
  REPLY=${REPLY// /%20}
  REPLY=${REPLY//[[:cntrl:]]/}
}

# The terminal leaves out a mark of more than 2,048 bytes, and with it the start
# of the command: its line is cut, not in the middle of a %20.
_overterm_cut() {
  setopt local_options no_multibyte
  REPLY=${REPLY[1,1900]}
  [[ $REPLY[-2] == % ]] && REPLY=${REPLY[1,-3]}
  REPLY=${REPLY%\%}
}

# The first at a prompt, for the exit code. The last part takes the keyboard
# back from a program that asked for keys in Kitty's way and died.
_overterm_ended() {
  local -i code=$?
  emulate -L zsh
  (( _overterm_running )) || return 0
  _overterm_running=0
  _overterm_say $'\e]133;D;'$code$'\a\e[=0u'
}

# The marks around a prompt, which others may have set again since.
_overterm_wrap() {
  local text=${(P)1} open=$2
  text=${${text//$open/}//$_overterm_b/}
  # A lone % at the end would take ours for its own.
  [[ $text == *% && $text != *%% ]] && return
  typeset -g $1=$open$text$_overterm_b
}

_overterm_mark() {
  [[ -o prompt_percent ]] || return 0
  emulate -L zsh
  _overterm_wrap PS1 $_overterm_a
  _overterm_wrap PS2 $_overterm_more
  local name
  for name in RPS1 RPROMPT; do
    [[ -n ${(P)name} ]] && _overterm_wrap $name $_overterm_right
  done
  return 0
}

# The last at a prompt.
_overterm_prompt() {
  _overterm_mark
  emulate -L zsh
  local REPLY said
  _overterm_url $PWD
  said=$'\e]7;file://'$HOST$REPLY$'\a'
  case ,$_overterm_features, in
    *,cursor:blink,*) said+=$'\e[5 q' ;;
    *,cursor,*) said+=$'\e[6 q' ;;
  esac
  [[ ,$_overterm_features, == *,title,* ]] && said+=$'\e]2;'${(V)${(%):-%~}}$'\a'
  _overterm_say $said
}

_overterm_started() {
  emulate -L zsh
  local command=${1:-$3} REPLY said
  _overterm_running=1
  _overterm_url ${command[1,1900]}
  _overterm_cut
  said=$'\e]133;C;cmdline_url='$REPLY$'\a'
  [[ ,$_overterm_features, == *,cursor* ]] && said+=$'\e[0 q'
  [[ ,$_overterm_features, == *,title,* ]] && said+=$'\e]2;'${(V)command[1,256]}$'\a'
  _overterm_say $said
}

# At the first prompt, when all their files are read: around their own.
_overterm_first() {
  emulate -L zsh
  local others=(${precmd_functions:#_overterm_*})
  precmd_functions=(_overterm_ended $others _overterm_prompt)
  preexec_functions=(${preexec_functions:#_overterm_*} _overterm_started)
  _overterm_prompt
  # Theirs come after this one, this once, and may set the prompt again.
  (( $#others )) && autoload -Uz add-zle-hook-widget 2>/dev/null &&
    add-zle-hook-widget line-init _overterm_late 2>/dev/null
  return 0
}

_overterm_late() {
  # Not for the rest: the prompt is made again by the options they set.
  () {
    emulate -L zsh
    add-zle-hook-widget -d line-init _overterm_late
  }
  [[ $PS1 == *$_overterm_a* ]] && return 0
  _overterm_mark
  zle reset-prompt
}

precmd_functions+=(_overterm_first)
