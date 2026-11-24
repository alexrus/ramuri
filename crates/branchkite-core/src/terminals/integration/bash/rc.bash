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
# does not fire and the line gets no marks. The trap also ignores commands
# run in a subshell and, on bash >= 4, `bind -x` widgets (READLINE_LINE is
# set, e.g. fzf Ctrl-R / Ctrl-T). bash 3.2 has no such variable, so there a
# `bind -x` widget run at the prompt counts as a command line.
__bk_armed=
__bk_ran=
__bk_status=0
__bk_debug() {
  if [ "${BASH_SUBSHELL:-0}" -gt 0 ] || [ -n "${READLINE_LINE+x}" ]; then
    return
  fi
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
  __bk_pc_array=
  if [ "${BASH_VERSINFO[0]}" -gt 5 ] ||
    { [ "${BASH_VERSINFO[0]}" -eq 5 ] && [ "${BASH_VERSINFO[1]}" -ge 1 ]; }; then
    __bk_pc_array=1
  fi
  case "$__bk_pc_array$(builtin declare -p PROMPT_COMMAND 2>/dev/null)" in
    '1declare -a'*)
      # bash >= 5.1 runs every element of an array PROMPT_COMMAND (older
      # bash runs only element 0, so it takes the scalar branch).
      PROMPT_COMMAND=(__bk_prompt_start "${PROMPT_COMMAND[@]}" __bk_prompt_end)
      ;;
    *)
      # Newlines, not `;`: the user's value may end with `;` or a comment.
      PROMPT_COMMAND=$'__bk_prompt_start\n'"${PROMPT_COMMAND-}"$'\n__bk_prompt_end'
      ;;
  esac
  builtin unset __bk_pc_array
  builtin trap '__bk_debug' DEBUG
fi
