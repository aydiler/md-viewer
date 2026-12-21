# Feature: Follow the system theme

**Status:** ✅ Complete
**Branch:** `feat/follow-system-theme`
**Date:** 2026-12-13

## Summary

View → Theme offers Light, Dark and System. System follows desktop appearance changes; Ctrl+D chooses the opposite appearance and stops following the system. The choice is saved.

## Features

- [x] Linux appearance changes read on a background thread
- [x] Existing manual preferences preserved
- [x] Checked menu entries and a shortcut hint at its destination
- [x] Review, simplify and check typography across theme changes

## Key Discoveries

- winit does not report the system theme on Linux. Read the XDG appearance portal and subscribe before reading, so a change during startup is not missed.
- The old portal `Read` wraps its value twice; `ReadOne` wraps it once. `downcast_ref` accepts both.
- Text sizes must be applied to both egui styles. The review test reproduced a switch from 24 px to the inactive style's default 13 px; `all_styles_mut` keeps the chosen size across switches.
- The menu can use `Some(false)` / `Some(true)` / `None` for Light / Dark / System instead of translating the existing state through another enum. Portal signal arguments are filtered by D-Bus; the initial value and changes share one delivery path.

## Architecture

`system_theme.rs` sends appearance changes through a channel and requests a repaint. The UI polls without blocking. The existing dark-mode state remains the effective appearance; the saved system preference controls whether it follows updates.

## Testing Notes

Portal values, both read formats, live updates, manual overrides, persistence and text-size preservation have tests. The review removed 25 production lines without removing tests. Full suite: 422 passed, 16 ignored; formatting and Clippy passed. An Xvfb window started, received Ctrl+D and exited cleanly with Ctrl+Q. System changes and Ctrl+D were also tried on Linux.

## Future Improvements

- Reconnect the portal monitor if the desktop portal restarts.
