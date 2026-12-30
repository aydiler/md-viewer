# Feature: Saving loses nothing

**Status:** ✅ Complete
**Branch:** `feature/safe-saving`
**Date:** 2026-12-29
**Lines Changed:** +1081 / -68 in `src/` (`main.rs`, `save_file.rs`, `backlinks.rs`, `block_edit.rs`, `ui_check/screens.rs`), most of it tests

## Summary

Four faults in how files are saved, and the tests saving lacked. 24 mistakes planted one at a time in the saving code showed the gaps: the suite missed 14 of them. A review of the fixes found more, one of them a loss of text (two tabs on one file).

## Features

- [x] Tests for the 14 mistakes the suite missed
- [x] The "Link" button of a mention keeps the note's permissions
- [x] A full disk leaves no temporary file behind
- [x] A read-only file is not overwritten, nor one that cannot be read
- [x] A file that changed on disk is overwritten only after a question
- [x] Two tabs on the same file are told apart
- [x] A saved file stays with its group
- [x] The message about a failed save goes away once the file is saved

## The question

*Replaced the same day: the two versions are merged now, and the question is only about a place both changed (devlog 300).*

"notes.md has changed on disk. Which version do you want to keep?", with a line on what each answer loses.

- Ctrl+S always asks when the file changed, also when the error bar has said so before. "Load Other Version" shows the file's text.
- Closing, Back / Forward and quitting ask at once when one document is concerned, without Save / Don't Save first. The label is "Keep Other Version" there: nothing is loaded into a tab that closes. With several documents, Save writes those it may and asks about the others one after the other.
- Either answer loses somebody's text, so Enter alone gives none. Esc cancels.
- An edit written without a key press (a block closed, a checkbox) does not ask. It leaves the file alone and says so in the error bar, as before.

## Key Discoveries

### A tab's id was its path

`Tab::id` hashed the path alone, so two tabs on one file had the same. Whatever looks a tab up by id found the first: Ctrl+S in the second did nothing, Close Others dropped the twin's edits without asking, and with the new question quitting asked for ever, about the wrong tab. `document_id` hashes a number of the tab with the path.

### Renaming does not ask for permission to write

A rename needs the folder's permission only, so a read-only file was replaced. `refuses` opens the file for writing (without changing it): that also covers someone else's file and access lists.

### The next dialog inherits the keyboard

With one `egui::Modal` id for all, the question about the next file opened with the keyboard on the button that answered the last one. The id is now per tab.

### A full disk without one

A symbolic link to `/dev/full` where the temporary file goes makes every write fail with "No space left on device".

## Architecture

| Function | Purpose |
|----------|---------|
| `save_file::replace_file` | The only way a document's file is written: refuse, write beside, rename, clean up |
| `Tab::changed_on_disk` | Would a save overwrite another program's text? An error when the file cannot be read |
| `save_unsaved_tabs` | Writes what it may, returns the first tab to ask about |
| `MarkdownApp::save_then` | Saves, asks, and runs the action held when nothing is left to ask |
| `render_disk_conflict`, `answer_disk_conflict` | The question (`DiskConflict`, `ConflictChoice`) and what the answers do |
| `document_id` | The id of a document in one tab |

## Testing Notes

The 14 mistakes were planted again, adapted to the new code, with 14 more for the four faults and the review's findings. Each one fails at least one test. The full disk, the second drive (`/dev/shm`), the group and someone else's file (`/etc/passwd`) are tested on Linux only; the last two skip themselves when the computer has no second group or the tests run as root.

`scripts/ui-check.sh` has two new screens, "changed on disk question" and "changed on disk closing".

## Future Improvements

- [ ] A power cut right after a save can still cost the new text: it is not forced onto the disk (`sync_all`) before the rename. Left out because it would run in the window's thread at every block closed, and can take seconds on a busy computer. Saving in the background would make it possible.
- [ ] Extended access lists are not carried over to the saved file, only its group and permissions.
- [ ] Showing the difference between the two versions in the question.
