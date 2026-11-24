# BranchKite shell integration for zsh: rewritten on every app start, do not edit.
# See .zshenv in this folder.

ZDOTDIR="${BRANCHKITE_ORIG_ZDOTDIR:-$HOME}"
# /etc/zshrc ran with our ZDOTDIR: keep the history where the user's is.
if [[ "${HISTFILE-}" == "$__bk_zdotdir/.zsh_history" ]]; then
  HISTFILE="$ZDOTDIR/.zsh_history"
fi
if [[ -r "$ZDOTDIR/.zshrc" ]]; then
  builtin source "$ZDOTDIR/.zshrc"
fi
BRANCHKITE_ORIG_ZDOTDIR="$ZDOTDIR"
ZDOTDIR="$__bk_zdotdir"

# OSC 133 marks: C when a command line starts, D;<status> when it ended.
# The precmd hook runs first so `$?` is still the command's status; D is
# sent only after a preexec, so an empty Enter or Ctrl-C at the prompt
# ends nothing.
__bk_preexec() {
  typeset -g __bk_ran=1
  builtin print -rn -- $'\e]133;C\a'
}
__bk_precmd() {
  builtin local __bk_status=$?
  builtin emulate -L zsh
  if [[ -n "${__bk_ran-}" ]]; then
    typeset -g __bk_ran=
    builtin print -rn -- $'\e]133;D;'"$__bk_status"$'\a'
  fi
}
builtin autoload -Uz add-zsh-hook
add-zsh-hook preexec __bk_preexec
add-zsh-hook precmd __bk_precmd
precmd_functions=(__bk_precmd "${(@)precmd_functions:#__bk_precmd}")
