# Fix: A deleted document's folds are forgotten

**Status:** ✅ Complete
**Branch:** `feature/fold-memory-prune`
**Date:** 2026-12-05

## Summary

The fold memory (devlog 200) keeps the folds of the 200 most recently used documents. A document that was deleted kept its entry until 200 newer ones pushed it out. At startup the memory now drops the entries of documents that no longer exist; the next save writes the shorter list.

## Features

- [x] At startup, entries for documents that no longer exist are dropped, the rest keep their order
- [x] Paths on GVFS are not checked (a network mount can be slow to answer), as the note walk leaves them alone

## Key Discoveries

- Once per launch is enough: a file deleted while the viewer runs is forgotten the next time it starts. At most 200 `stat` calls, local only.

## Architecture

- `fold_memory.rs`: `FoldMemory::forget_missing(exists)`.
- `main.rs`: `restored_fold_memory(saved)` (`from_saved`, then `forget_missing(|p| is_gvfs_path(p) || p.exists())`), used by `MarkdownApp::new`.

## Testing

- `missing_documents_are_forgotten_in_order`, `a_deleted_documents_folds_are_forgotten_at_start` (a temp folder, one file deleted after it was recorded, a GVFS path kept).
- Mutants caught: the predicate inverted; the prune skipped.

## Future Improvements

- None planned.
