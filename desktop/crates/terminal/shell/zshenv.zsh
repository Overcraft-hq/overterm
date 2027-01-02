# Overterm starts zsh with ZDOTDIR on this folder, so that zsh reads this file
# for the person's own .zshenv. It puts ZDOTDIR back, reads theirs, and leaves
# the rest to zsh: every other file is read from where it always was.

if [[ -n ${OVERTERM_ZDOTDIR+set} ]]; then
  export ZDOTDIR=$OVERTERM_ZDOTDIR
else
  unset ZDOTDIR
fi
typeset -g _overterm_features=$OVERTERM_SHELL_FEATURES
unset OVERTERM_ZDOTDIR OVERTERM_SHELL_FEATURES

# Not inside a function: what they declare is global.
[[ -r ${ZDOTDIR-$HOME}/.zshenv ]] && source ${ZDOTDIR-$HOME}/.zshenv

# Whatever options and aliases they set.
if [[ -o interactive ]]; then
  () {
    emulate -L zsh
    setopt no_aliases
    source $1
  } ${${(%):-%x}:A:h}/overterm.zsh
fi
