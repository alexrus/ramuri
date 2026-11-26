# Ramuri shell integration for zsh: rewritten on every app start, do not edit.
# See .zshenv in this folder. Last startup file: ZDOTDIR stays the user's.

ZDOTDIR="${RAMURI_ORIG_ZDOTDIR:-$HOME}"
if [[ -r "$ZDOTDIR/.zlogin" ]]; then
  builtin source "$ZDOTDIR/.zlogin"
fi
# Ramuri passes $HOME when the user had no ZDOTDIR: leave none then.
if [[ "${ZDOTDIR-}" == "${HOME-}" ]]; then
  builtin unset ZDOTDIR
fi
builtin unset RAMURI_ORIG_ZDOTDIR __bk_zdotdir
