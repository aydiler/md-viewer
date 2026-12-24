# 246: AI Memory

**Status:** Done
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

What an AI agent does depends on files the user rarely sees: instructions in
hidden folders, and notes the agent wrote for itself. The AI Memory section
below the Explorer's tree gathers them for the open folder. Editing, comments
(devlog 245) and the review (devlog 244) work on them as on any document.

## What is listed

From the programs' documentation, read on 2026-12-23:

| Program | Files |
|---|---|
| Claude Code | `CLAUDE.md`, `CLAUDE.local.md`, `.claude/CLAUDE.md` in the folder and those above it; `.claude/rules/**/*.md`; the same in `~/.claude`; `~/.claude/projects/<name>/memory/*.md` |
| Codex | `AGENTS.override.md`, `AGENTS.md` up to the repository, and in `~/.codex` |
| Gemini CLI | `GEMINI.md`, and in `~/.gemini` |
| GitHub Copilot | `.github/copilot-instructions.md`, `.github/instructions/**/*.instructions.md` |

Imports (`@path`) of `CLAUDE.md` and `GEMINI.md` are listed below their file,
four levels deep.

## Key discoveries

- Claude Code keeps one folder of notes for a repository and all its
  worktrees. The name comes from the folder that holds the shared Git folder
  (`commondir`), every character but ASCII letters and digits a `-`. The
  documentation does not spell the rule out; it was checked against existing
  folders, on Linux. A canonical Windows path begins with `\\?\`, which is not part
  of the name.
- Only the first 200 lines or 25 KB of `MEMORY.md` are loaded at the start.
  Whatever stands below is not read, so the row says so.
- `@name` in prose looks like an import. Only an existing Markdown or text
  file counts.

- A reviewer who had not built it saw the first version, one list with every
  file's folder behind its name: with 49 real files the names were cut off and
  the group out of sight. Now one group is open at a time, a folder is named
  only where two files share a name, the section takes half the Explorer at
  most, and a folded heading says that something needs a look.

## Limits

- No Cursor rules: its documentation could not be read.
- Imports that lead nowhere are not reported.
- Settings that rename files or move the notes (`autoMemoryDirectory`,
  `project_doc_fallback_filenames`, `context.fileName`) are not read.
- Files of subfolders, which agents read when they work there, are only in the
  tree.
