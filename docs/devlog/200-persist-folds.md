# Feature: Folds survive a restart

**Status:** ✅ Complete
**Branch:** `feature/persist-folds`
**Date:** 2026-12-04

## Summary

Folded headings (devlog 195) and opened or closed `<details>` blocks (devlog
152) are kept per document across restarts. Fold a long report's sections,
quit, open it again: they are still folded. The same holds within a run when
a tab moves to another document and back, or a closed tab's file is opened
again.

## Features

- [x] Renderer: `CommonMarkCache::fold_states` / `restore_fold_states`
- [x] Restored states apply before the first pass; unknown keys ignored
- [x] App: `FoldMemory` (`src/fold_memory.rs`), 200 documents, most recently used first
- [x] `PersistedState::fold_states`
- [x] Recorded on leaving a document (navigation, Back/Forward, close) and for every open tab on save
- [x] Restored on every load, session restore included
- [x] A reload carries the states over the new cache

## Behaviour

- **What is kept:** for each region (heading section or `<details>` block)
  whose open state differs from its default, its key and open state. The key
  is the renderer's `DetailsRegion::key`: summary or heading text and its
  occurrence, so edits elsewhere in the file keep it. A region back at its
  default is not kept; a document with none is dropped from the list.
- **Which documents:** files only, keyed by the tab's (canonical) path.
  Standard input is never kept. The 200 most recently used documents are
  kept; recording a document's states moves it to the front.
- **When:** a tab leaving a document (`apply_loaded_content` with
  `reset_scroll`: link, Explorer, Quick Open, Back/Forward), a closed tab,
  and every open tab when eframe saves (on quit and its periodic save).
  Written with the rest of `PersistedState`.
- **Restoring:** every newly loaded document, before its first preview pass.
  Keys the document no longer has are ignored.

## Key Discoveries

### The renderer keeps the list, the app only copies it

The open state stays where devlog 195 put it, egui temp data under
`details_id` (viewer id, `fold_scope`, key). The app cannot build that id,
and reading temp data for every region on each save would need the regions.
So `apply_details_changes`, which already computes every region's state and
a digest of them each frame, records the non-default ones in the cache when
the digest changes (`record_fold_states`). Reading them is a slice borrow:
nothing per frame beyond the digest comparison it already made.

### Restore through a seed, not temp data

`restore_fold_states` stores a seed in the cache; the next
`apply_details_changes` writes it into temp data under the ids that pass
builds, then applies queued clicks, then reveals. Because that runs before
any pass reads a state, the first pass of a restored document is already
folded (`fold_states_restored_into_a_new_context_keep_the_fold` checks the
first frame). `show()` calls it before the events are parsed on a first
frame; there a seed meeting no regions waits for the next frame
(`regions_known`).

### States that are not the reader's yet

A tab loaded but not given its states yet, for example a background tab at
session restore, has an empty list in its cache. Recording that would erase
the document's remembered folds. `Tab::folds_wanted` marks such a tab;
nothing records it until `sync_folds` has seeded it. Seeding sets the list
at once, so a restored tab that is never shown saves its states back
unchanged.

### A reload replaces the cache

`apply_loaded_content` replaces the `CommonMarkCache` on a live reload too,
which would empty the list until the tab is shown again. A reload passes the
old list into the new cache with `restore_fold_states`; it writes the same
states into temp data, so nothing changes on screen.

### Why a Vec and not a map

`PersistedState::fold_states` is a `Vec<FoldEntry>` (path, states), most
recently used first, rather than a `HashMap`: the order decides which
documents the cap drops, and a map would lose it in the state file.

## Architecture

```rust
// backend misc.rs, CommonMarkCache
pub fn fold_states(&self) -> &[(u64, bool)];
pub fn restore_fold_states(&mut self, states: Vec<(u64, bool)>);
pub fn take_fold_seed / defer_fold_seed / record_fold_states  // renderer's
// renderer pulldown.rs
fn apply_details_changes(.., reveal: &[usize], regions_known: bool)
// app src/fold_memory.rs
pub const FOLD_MEMORY_CAP: usize = 200;
pub struct FoldEntry { path: PathBuf, states: Vec<(u64, bool)> }
pub struct FoldMemory { /* most recently used first */ }
// app src/main.rs
PersistedState::fold_states: Option<Vec<FoldEntry>>
MarkdownApp::fold_memory
Tab::left_folds, Tab::folds_wanted, take_left_folds, folds_to_remember
fn sync_folds(memory, tabs); fn remember_tab_folds(memory, tab)
```

| Function | Purpose |
|----------|---------|
| `apply_details_changes` | Writes a seed, records the non-default states when the digest changes |
| `Tab::apply_loaded_content` | Queues the left document's states; carries them over a reload |
| `sync_folds` | Records left documents, seeds newly loaded ones; before and after the document pass |
| `remember_tab_folds` | On close and on save |
| `FoldMemory::record` | Most recently used first, capped, forgets an empty list |

## Testing Notes

- Renderer (`tests/heading_fold.rs`, 3 new):
  `fold_states_restored_into_a_new_context_keep_the_fold` (fold, read the
  states, a new context and cache, restore: the first pass is folded;
  unfolding empties the list),
  `restored_fold_states_of_regions_the_document_lacks_are_ignored`,
  `an_opened_details_block_is_restored_open`.
- App: `fold_memory` unit tests (`record_keeps_the_most_recent_first_and_forgets_empty_choices`,
  `the_memory_keeps_the_200_most_recently_used_documents`) and
  `folds_are_remembered_per_document_and_survive_a_restart` (navigation
  records, the other document is unaffected, serde round trip through
  `PersistedState`, legacy state, a new context restores folded, a reload
  keeps the list, unfold + close forgets).
- Mutant: see the PR description / report.
- Xvfb: fold a heading, quit, relaunch on the same file: still folded; the
  same for an opened `<details>` block.

## Future Improvements

- Fold All / Unfold All, which would make large lists of states more common.
- Keep folds for standard input by a hash of its text.
- Forget a document's states when its file is deleted.
