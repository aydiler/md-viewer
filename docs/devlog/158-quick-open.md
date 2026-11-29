# Feature: Ctrl+P quick open

**Status:** 🚧 In Progress
**Branch:** `feature/quick-open`
**Date:** 2026-11-29

## Summary

Ctrl+P (or File → Quick Open…) opens a palette over the document: type part of
a file name, pick a Markdown file under the Explorer's folder, Enter opens it in
the current tab, Ctrl+Enter in a new one. With no query it lists recent files,
then the folder's files.

## Plan

- `QuickOpenState` on `MarkdownApp`; the file list from
  `FileExplorer::note_paths` (the folder's walked notes merged with the loaded
  tree), rebuilt when `tree_version` changes.
- A pure fuzzy ranking (`quick_open_rank`): subsequence match, the file name
  before the path, contiguous runs and word starts first.
- `render_quick_open`: backdrop and centred `Area`, like the lightbox; keys
  handled in the shortcut block, other shortcuts suppressed while it is open.
