# BranchKite shell integration for fish: rewritten on every app start, do not edit.
#
# Sourced through `fish -l --init-command`, after the user's config. OSC 133
# marks: C before a command line runs, D;<status> after it ended.

function __bk_preexec --on-event fish_preexec
    printf '\e]133;C\a'
end

function __bk_postexec --on-event fish_postexec
    set -l __bk_status $status
    printf '\e]133;D;%s\a' $__bk_status
end
