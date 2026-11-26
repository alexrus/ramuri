# Ramuri shell integration for zsh: rewritten on every app start, do not edit.
# See .zshenv in this folder.

ZDOTDIR="${RAMURI_ORIG_ZDOTDIR:-$HOME}"
if [[ -r "$ZDOTDIR/.zprofile" ]]; then
  builtin source "$ZDOTDIR/.zprofile"
fi
RAMURI_ORIG_ZDOTDIR="$ZDOTDIR"
ZDOTDIR="$__bk_zdotdir"
