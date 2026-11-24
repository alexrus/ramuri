# BranchKite shell integration for bash: rewritten on every app start, do not edit.
#
# BranchKite starts `bash --rcfile <this file> -i` (bash ignores --rcfile in
# a login shell), so this file gives login semantics itself: /etc/profile,
# then the first of ~/.bash_profile, ~/.bash_login, ~/.profile. Then it adds
# the OSC 133 hooks.

if [ -r /etc/profile ]; then
  builtin source /etc/profile
fi
for __bk_file in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -r "$__bk_file" ]; then
    builtin source "$__bk_file"
    break
  fi
done
builtin unset __bk_file

# OSC 133 marks: C when a command line starts (the DEBUG trap, once per
# line: `__bk_armed` is set only while at the prompt), D;<status> from the
# front of PROMPT_COMMAND, only after a C. The user's PROMPT_COMMAND runs
# in between and still sees the command's `$?`. A DEBUG trap the user
# already set is left alone (no marks then). Known gap: a line that is only
# a subshell, `( ... )`, runs no simple command in this shell, so the trap
# does not fire and the line gets no marks.
__bk_armed=
__bk_ran=
__bk_status=0
__bk_debug() {
  # An empty line runs no command: PROMPT_COMMAND is the next thing run.
  if [ "$BASH_COMMAND" = __bk_prompt_start ]; then
    __bk_armed=
  elif [ -n "$__bk_armed" ] && [ -z "${COMP_LINE-}" ]; then
    __bk_armed=
    __bk_ran=1
    builtin printf '\033]133;C\007'
  fi
}
__bk_prompt_start() {
  __bk_status=$?
  if [ -n "$__bk_ran" ]; then
    __bk_ran=
    builtin printf '\033]133;D;%s\007' "$__bk_status"
  fi
  return "$__bk_status"
}
__bk_prompt_end() {
  __bk_armed=1
  return "$__bk_status"
}
if [ -z "$(builtin trap -p DEBUG)" ]; then
  # Newlines, not `;`: the user's value may end with `;` or a comment.
  PROMPT_COMMAND=$'__bk_prompt_start\n'"${PROMPT_COMMAND-}"$'\n__bk_prompt_end'
  builtin trap '__bk_debug' DEBUG
fi
