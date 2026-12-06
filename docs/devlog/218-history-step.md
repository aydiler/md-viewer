# Fix: Alt+← / Alt+→ step once

**Status:** ✅ Complete
**Branch:** `fix/history-step`
**Date:** 2026-12-06

## Summary

Each Alt+← or Alt+→ press moved two steps through a tab's history, so after following two links Alt+← skipped the page in between. The toolbar's ◀ and ▶ buttons moved one step. The bug has been there since the navigation buttons were added (1b1b5a2), so released versions have it. It was found while checking devlog 217 on Xvfb.

## Key Discoveries

- `ui()` acts on the `go_back` / `go_forward` flags twice: once after reading the keys, and once after the menu bar, where the ◀ / ▶ buttons set the same flags. The first check read the keyboard's flag without clearing it, so the second check acted on it again. A button, set after the first check, was acted on once.

## Architecture

- The first check takes the flags (`std::mem::take`); the second still handles the buttons.

## Testing

- Xvfb with local files a → b → c (links followed): before the fix, one Alt+← from c lands on a; after it, on b, and a second Alt+← on a; two Alt+→ return to c.
