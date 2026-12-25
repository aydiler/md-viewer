#!/bin/bash
# Prevent edits on protected branches (main, master) of this repository.
# Only the bare layout described in CLAUDE.md is guarded: other repositories and
# ordinary clones of this one are left alone.
# Reads file_path from Claude Code JSON input via stdin

# Read JSON from stdin
input=$(cat)

# This repository, found from where the script lies, so it survives a move of the folder
repo=$(git -C "$(dirname "$(realpath "$0")")" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)
if [ -z "$repo" ]; then
    echo "branch-protect.sh is not inside a git repository, so it guards nothing" >&2
    exit 1
fi
[ "$(git -C "$repo" rev-parse --is-bare-repository 2>/dev/null)" = true ] || exit 0

# Extract file_path using jq (or grep/sed fallback)
if command -v jq &>/dev/null; then
    file_path=$(echo "$input" | jq -r '.tool_input.file_path // empty')
else
    file_path=$(echo "$input" | grep -oP '"file_path"\s*:\s*"\K[^"]+')
fi

# Follow links (the project folder links into worktrees/main), then take the nearest
# folder that exists, because a new file may be in a new folder
dir=$(dirname "$(realpath -m -- "${file_path:-$PWD/x}")")
while [ ! -d "$dir" ]; do dir=$(dirname "$dir"); done

# Repository and branch of the file, not of the current folder
{ read -r file_repo; read -r in_worktree; read -r branch; } < <(
    git -C "$dir" rev-parse --path-format=absolute --git-common-dir --is-inside-work-tree --abbrev-ref HEAD 2>/dev/null)
[ "$file_repo" = "$repo" ] && [ "$in_worktree" = true ] || exit 0

if [ "$branch" = "main" ] || [ "$branch" = "master" ]; then
    cat << DENY
{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"Cannot edit files on '$branch' branch. Create a feature worktree first:\n\ngit -C $repo worktree add $(dirname "$repo")/worktrees/<name> -b feature/<name> main"}}
DENY
fi

exit 0
