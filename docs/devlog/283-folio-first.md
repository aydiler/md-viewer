# Folio first

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

md-viewer starts in Folio instead of Slate, and Folio is the first in the menus. The pictures of the README and the stores are taken in it, so they show what a new user sees.

## Architecture

- `Look`'s `#[default]` is `Folio`. `PersistedState::look` is `None` in state from 0.3.22 and before, so who updates gets Folio too; a font picked by hand stays, and a saved look stays.
- `Look::ALL` is the order the menus and the settings offer them in, no longer the enum's (`palette` still goes by the enum's).
- `ui_check` takes `Look::default()` for its windows of every size.

## Key Discoveries

- Folio's rows are taller than Slate's, so three tests that counted on a line being on screen, or on how far 60 frames scroll, asked for another line or more frames.
- Read beside a page without a word about them, the footnotes in the main picture were taken for comments. They have a picture and a line of their own now, and the main picture has none.
- `visual-regression.sh` took the page's background from one fixed pixel. A letter of Folio's taller rows stood there, and every pixel of the page counted as text. It takes the most frequent colour now; a planted shift of 38 px still fails it.
