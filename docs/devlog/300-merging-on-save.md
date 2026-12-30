# Feature: An edit and an agent's change are both kept

**Status:** ✅ Complete
**Branch:** `feature/safe-saving`
**Date:** 2026-12-29 to 2026-12-30
**Lines Changed:** +2534 / -303 in `src/` (`merge.rs`, `main.rs`, `block_edit.rs`, `save_file.rs`, `commands.rs`, `ui_check/screens.rs`); 42 new tests

## Summary

Agents write most of the documents md-viewer shows. When one wrote to a file while a block was being edited, devlog 299 asked which whole version to keep, so one side's text was lost even when the two changes had nothing to do with each other. Now both are merged when the edit is saved, and only a sentence, table cell or line both changed is asked about.

## Features

- [x] Merging when a block is left, on Ctrl+S, when a tab closes, on Back / Forward and on quitting; never while a block is open
- [x] The question shows only the disputed place, in both versions
- [x] A file written to a moment ago is waited for
- [x] Ctrl+Z after a merge takes back the reader's edit alone; the change marks show only the other program's changes
- [x] After Ctrl+S in an open block, typing goes on where the caret was

## Why sentences

1,749 changes to Markdown files were taken from the git history of three repositories. Into the text before each one, one word was put at a random place, as the reader's edit, and the two were merged:

| Counts as the same place | Asked, edit anywhere | Asked, edit in or near what changed |
|---|---|---|
| Same or touching line | 6.1 % | 63.5 % |
| **Same or touching sentence, cell or line** | **4.2 %** | **39.1 %** |
| Same or touching word | 1.6 % | 11.0 % |

The word and the other text both came through every merge. Words would ask least, but make sentences nobody meant: "We need the keys" became "We do not need the keys" for one side and "We need the spare keys" for the other, and the merge "We do not need the spare keys".

`similar`'s own `TextMerge` does this line by line. It has no time limit (about 4 s for a 3 MB file rewritten from end to end), so `merge.rs` walks two diffs with a limit of 100 ms each. Past the limit the differences are coarser: more is asked, nothing is lost. A test compares both over 4,000 random edits.

## Key Discoveries

### A save in the middle of an agent's write loses the rest

A program that writes in parts holds the file open. A save renames a new file over it, and the rest goes into the old one, which nobody sees any more. So a file is left alone until it was not written to for 500 ms (`WRITING_REST`), for at most 3 s (`WRITING_MOST`). Leaving a block saves later then; closing and quitting wait. Going on typing, or to another tab, drops a waiting close or step back, and only the edits are saved.

### What the review found

The merge itself held. The faults were around it: a wait begun by an earlier Ctrl+S had used up the 3 s; a merge between deleting a selection and opening the block it was in lost the keys typed; the caret went to the start of a longer line with the same beginning; the space typed right before Ctrl+S was dropped with the block's end; a waiting close shut the blocks of other tabs. Each has a test.

### The second review found four more

A smaller model went over the eight fixes and named seven points. Four were real, and each has a test: keys still on their way into a block were lost when a close, a quit or Ctrl+S came a frame later; a tick and a save over a missing file were written without the last look at the file; the caret of a block opened again went to the start of the line when the other side had rewritten its very sentence; F2 opened a block under a question. The other three are as meant, and stand with the limits.

### The keyboard stays on a button with the same id

Asked again because the file had changed under the question, the new one opened with the keyboard on the button that had answered the old one. The id of the question holds a hash of the other version (`Versions::id`).

## Architecture

| Part | Purpose |
|------|---------|
| `merge::Merge` | Two versions of a text as settled and disputed parts; `answer` settles the first dispute, `text` is `Some` once none is left |
| `merge::follow` | Where the caret is in the merged text |
| `save_edits`, `put_merged` | The one way edits are saved: `SaveStep::{Saved, Merged, Wait, Ask}` |
| `save_file::replace` with `Holds` | Writes the file whole or not at all, and only while it still holds what was seen in it, last thing before the rename; `Tab::save_as_found` for what `on_disk` found, `tick_task` for the bytes it read |
| `InPlace::save_wanted` | An edit waits for the end of the pass, or for the other program; `Asking` after Ctrl+S, `Quietly` after leaving a block, where the error bar tells instead of a question |
| `MarkdownApp::finish_saves` | Once per frame, before the document: saves what waits, also the Ctrl+S made in an open block once the file is not written to, and goes on with a `held_action` that waited for a file or for keys on their way into a block (`Waiting`) |
| `Tab::keys_pending` | Keys are held for a block that is about to open or has no keyboard yet: nothing is closed or saved over them |
| `Tab::steps_after`, `take_steps` | Undo and redo steps moved into the merged text; one whose place is gone drops those before it |

## Testing Notes

The tests write a file as another program would (`write_by_other`) and set its time back by a minute; `write_all_the_time` sets it ahead, so a file seems to be written to all through a test and no test sleeps.

In `merge.rs`: different places, the same place, the same change on both sides, a file emptied by the other program, other line ends, where a caret goes, and 4,000 rounds of random edits checked for lost or doubled words and against `similar::TextMerge`.

In `main.rs`: a merge on leaving a block with the change marks on the other program's text and Ctrl+Z taking back the reader's edit alone; Ctrl+S with typed keys around it and the caret kept; closing and quitting without a question; waiting for a fresh file from each of the four ways, and not for ever; a wait that starts with the block left, not with an earlier Ctrl+S, and ends with its save instead of starting anew at its next look; Ctrl+S in a block whose file is written to, merged in a later frame with the block open again; a waiting close or step back dropped when the reader goes on; other tabs' blocks left alone; keys typed over a selection; keys still on their way into a block saved with it by Ctrl+S, Ctrl+W and Ctrl+Q, not merged past, and waited for by a step back; keys typed in the frame of a Ctrl+Q or of the window's close button; a close that waited and then asks, as a close does whose save fails; undo after a merge above the edit; an answer that writes nothing over text changed under the question; a wait ended by a question or put off; the space typed before Ctrl+S; a file compared once more right before the rename, also by a tick and over a missing file; F2 under a question; several places asked about one after the other; no question on leaving a block; a file changed or deleted under the question; the find bar's matches.

Mistakes planted one at a time, 73 in all: the 14 the suite once missed, the 4 the user reported, those the two reviews found, and 13 for the code of the second round. 72 make a test fail; one (`M01`, an endless loop in the merge) is caught only as the whole suite hanging. Three planted ones were taken off the list: one cannot fail by design (the look at the file and its write are one call apart in `write_in_place`; the compare itself is covered through `save_file` and `Tab::save_over`), and two have the same outcome as the right code (a step back in another tab, since history acts on the tab shown; the wait for held keys in `finish_saves`, since `request_unsaved_action` holds the action again). The first run of the second round left 12 uncaught. They led to the fix for keys typed in the frame of a close and to eight tests.

`scripts/ui-check.sh`: the screens "changed on disk question" and "changed on disk closing" show the new question, the second with texts longer than their boxes.

## Limits

- An agent that writes the whole file from an old copy still erases an edit saved before. A local history of each file would bring it back.
- Two changes in different sentences can contradict each other. No text is lost then, but nobody is told.
- Ticking a checkbox in a file that changed meanwhile is still refused, not merged: the page reloads and one more click does it.
- Ctrl+S in an open block closes it for the merge, so the spaces at its end go as when leaving it, also when a question follows. Typing goes on where the caret was.
- A save that fails after an answer to the question leaves the tab open with the error, as any failed save on closing does.
- A waiting step back is dropped when the reader switches tabs. Keys held for a block in a tab that is not shown cannot arrive: it is not rendered.
- Ctrl+W in an open block deletes the last word typed, by egui's own binding, before the tab closes. Older than this work.

## Future Improvements

- [ ] A local history of each document
