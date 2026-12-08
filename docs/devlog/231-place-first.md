# Feature: Show the reader's place before the measurement reaches it

**Status:** 🚧 In Progress
**Branch:** `perf/place-first`
**Date:** 2026-12-08
**Lines Changed:** (at completion)

## Summary

The first Preview→Split on a 3 MB document showed the preview's top for 7 s before the reader's place appeared. The narrower pane needs a new layout, and the viewer showed a place only once everything above it was measured: about 84 frames of 32 ms measuring each. The same wait hit every scroll anchor into an unmeasured part of a long document: End on a fresh document, session restore, Back/Forward to another document, bookmarks, zoom, Fold All, and the Split sync when the editor jumps far.

The viewer now lays the anchor's place out first, in a layout of its own (the *place layout*) at an estimated position, and shows it within a frame. The measurement from the top goes on in the background. When it reaches the place, the view moves into the measured coordinates with the same text in the same spot on screen; only the scrollbar thumb jumps.

Second of two steps; devlog 230 kept the measured layouts across mode switches.

## Features

- [ ] Recording routed to the layout being laid out (main or place)
- [ ] Index of top-level block starts
- [ ] Place layout made, painted and placed for a far anchor
- [ ] Leaving the place when the measurement arrives
- [ ] The reader scrolling in the place (down, up, explicit offsets, moving down)
- [ ] Readers the app uses; outline highlight in the place
- [ ] Tests, mutants, measurements

## Key Discoveries

(during implementation)

## Architecture

(during implementation)

## Testing Notes

(during implementation)

## Future Improvements

- [ ] Outline, find-bar, F7 and footnote jumps as anchors, so they use the place too.
- [ ] A scrollbar drag far past the measured part making a place instead of the synchronous catch-up.
- [ ] The editor's own first layout of 3 MB (1.1 s) on every Edit/Split entry.
