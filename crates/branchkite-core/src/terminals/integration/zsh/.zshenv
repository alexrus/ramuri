# BranchKite shell integration for zsh: rewritten on every app start, do not edit.
#
# BranchKite starts `zsh -l` with ZDOTDIR pointing to this folder and the
# user's own ZDOTDIR (or $HOME) in BRANCHKITE_ORIG_ZDOTDIR. Each of these
# files sources the user's counterpart with the user's ZDOTDIR in place,
# then points ZDOTDIR back here so zsh reads our next file. `.zlogin`, the
# last one, leaves the user's value.

__bk_zdotdir="$ZDOTDIR"
ZDOTDIR="${BRANCHKITE_ORIG_ZDOTDIR:-$HOME}"
if [[ -r "$ZDOTDIR/.zshenv" ]]; then
  builtin source "$ZDOTDIR/.zshenv"
fi
# The user's .zshenv may move ZDOTDIR (e.g. to ~/.config/zsh): follow it.
BRANCHKITE_ORIG_ZDOTDIR="$ZDOTDIR"
ZDOTDIR="$__bk_zdotdir"
