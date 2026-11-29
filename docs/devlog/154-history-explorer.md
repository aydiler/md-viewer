# Feature: Back and Forward update the Explorer's highlight

**Status:** ✅ Complete
**Branch:** `fix/history-explorer`
**Date:** 2026-11-29

## Summary

After ◀ Back or ▶ Forward (or Alt+Left/Right), the Explorer kept highlighting
the file the tab showed before, the window title kept the old name, and the old
file stayed watched while the new one was not. `navigate_active_history` loaded
the file into the tab but did none of the bookkeeping that opening or closing a
tab does: `refresh_open_tab_paths` (the Explorer's highlight set),
`title_dirty`, `update_watched_paths`.

## Fix

After a history step that changed the tab's file (`Ok(true)`), do that
bookkeeping.

## Testing

No app test constructs a `MarkdownApp` (it needs an eframe creation context),
so this is checked in the app on Xvfb: open `a.md`, follow its link to `b.md`,
press ◀ Back, and compare the Explorer's highlight and the window title on
`main` and the branch.

## Result (Xvfb, release builds)

| Step | `main`: title / Explorer | Branch: title / Explorer |
|---|---|---|
| Open `a.md` | a.md / a.md | a.md / a.md |
| Follow the link to `b.md` | b.md / b.md | b.md / b.md |
| ◀ Back | **b.md / b.md** | a.md / a.md |
