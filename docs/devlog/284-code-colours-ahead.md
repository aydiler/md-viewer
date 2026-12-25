# Code colours ahead of the reader, and a `/` menu that grows back

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

Scrolling fast through a document for the first time stuttered at its code blocks, and on a busy computer it stopped now and then anywhere. And the `/` menu, once a longer word had made it short, stayed one row high.

## Features

- [x] Code blocks are coloured on threads of their own, before the reader reaches them
- [x] The app no longer waits for Linux to put large memory pages together
- [x] The `/` menu is as high as its list again when the word is taken back or typed anew

## Key Discoveries

- `scroll_cost` (an ignored test) turns the wheel through a document and times each frame. Before: 1 to 3 ms in the middle, but single frames of 28 to 84 ms on the way down, none on the way up or the second time down. The same documents without languages on their code blocks had none at all. The first block of a language makes syntect compile its expressions, and `CodeBlock::end` did that in the frame the block came into view in (devlog 101 had moved it there from the opening).
- What was left after that were single frames of 20 to 160 ms at random places, all of it time at work in the kernel, none of it waiting for a processor (`/proc/thread-self/schedstat`, which `scroll_cost` now prints and leaves the waiting out of). mimalloc asks for large pages with `madvise(MADV_HUGEPAGE)`; with the kernel's usual `defer+madvise` such a page is put together while the program waits. Eight runs each at the same time, scrolling frames over 16 ms: 6 with (worst 163 ms), none without (worst 6.7 ms), and the frame in the middle took the same 1.8 ms.
- `MIMALLOC_ALLOW_THP=0` does it too, but through `prctl`, which every program md-viewer starts would inherit. The crate's `no_thp` feature only leaves the `madvise` out.
- An `egui::Area` lays its contents out in the size they had in the last frame, also when it is shown again later. A `ScrollArea` in it takes no more than that, so its list can shrink but never grow. The height has to be given: `ui.set_height`.
- Two threads on one queue: the one that leaves the blocks further on alone must not take them off the queue either. `no_block_ahead_is_forgotten` holds that.
- The threads are shared by the whole app, and by all tests of a binary: a test that asked for a megabyte of code held up the one beside it for 20 seconds, on GitHub's slower computers only. The app had the same flaw, so a block is given up line by line once its document is closed (`coloured_while`).

## Architecture

- `code_colours.rs` in the renderer's backend, on with `CommonMarkViewer::colour_code_ahead(true)`. Two threads for the whole app: one takes blocks on screen first and then those further on, the other only those on screen, so none waits for a long one further on.
- `CodeBlock::end` asks for the colours of every block it lays out off screen (`CodeColours::ahead`, at most `AHEAD_MAX` bytes for each style), which the measuring passes do long before the reader is there.
- A block on screen without colours (`CodeColours::shown`) is waited for: 4 ms in a frame while the page moves, 100 ms while it rests, so a block that is edited or reloaded does not flicker. After that it is drawn in one colour, and a repaint follows when its own are there. Its size is the same either way.
- `md_edit.rs`: `show_menu` sets the list's height, and a changed height asks for a second pass, as the menu is placed by the height it had.

## Future Improvements

- Pictures are decoded on threads, but each one that arrives lays the document out again; only the opening of a document with many pictures notices.
