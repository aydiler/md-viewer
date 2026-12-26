# Feature: Sidebar lines on hover, Windows and Mac faults

**Status:** ✅ Complete
**Branch:** `feature/hover-lines-windows-mac`
**Date:** 2026-12-26

## Summary

The lines the sidebars are dragged by were always in sight. They now show only when the pointer
rests on the edge. A run of the app on Windows and macOS machines had found three faults and one
test that was too strict; all four are fixed.

## Features

- [x] A sidebar's line fades in after 0.3 s on the edge, stays while dragging, and fades out. The
      resize pointer shows at once. With the keyboard on the edge the line shows in the link colour.
- [x] Windows: plain paths (`C:\…`) in the app, in saved state and in links of exports.
- [x] macOS: Cmd works the app's shortcuts beside Ctrl, and is what menus and hints name.
- [x] Windows: a message box when no window could be opened, which names OpenGL.
- [x] `arabic_is_drawn_by_a_face_that_joins_its_letters` takes Apple's `morx` table too.

## Key Discoveries

- `key_presses` is the one place all app shortcuts read, so Cmd is added there. Text fields read
  their own events: there a Mac's Ctrl+K and Ctrl+W delete, and must not become shortcuts.
- State saved by 0.3.22 on Windows holds the long paths. Left alone, a file would be open twice and
  its folds and bookmarks lost, so they are made plain when read.
- `file_uri` also takes the long form apart, for the names only that form can hold, and gives a
  share's server as the URI's host.

## Architecture

- `src/paths.rs`: `Canonical::canonical`, `make_plain`.
- `src/keys.rs`: `shortcut`, `named`.
- `src/page_line.rs`: `REST`, `FADE`; the time the pointer came is in egui's temp data.
- `PersistedState::with_plain_paths`, `no_window_text`.

## Not covered

- On Linux and macOS a failed start is still only on stderr.
- On macOS, Ctrl+↑ / ↓ belongs to the system.
