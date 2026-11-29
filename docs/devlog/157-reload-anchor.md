# Feature: A live reload keeps the reading position

**Status:** 🚧 In Progress
**Branch:** `feature/reload-anchor`
**Date:** 2026-11-29

## Summary

md-viewer is used to watch documents that agents write, so a live reload
happens while the reader is reading. The pixel scroll offset survived a reload
only by accident: egui keeps the ScrollArea's state, while
`apply_loaded_content` throws the whole `CommonMarkCache` away. Text inserted
or removed above the reader moved what they were reading, and nothing showed
what had changed.

Now the text at the top of the pane stays there. At the very end of the
document the view follows appended text. A thin bar marks every block the
reload changed, and a tick marks where text was removed, until the next change.

## Features

- [ ] Renderer: `CommonMarkCache::block_at` (content y to source offset)
- [ ] Renderer: `CommonMarkViewer::scroll_anchor`: measure through the anchor,
      scroll to it on the next pass, discard the stale pass
- [ ] App: line diff of the old and new text (`similar`), anchor mapping,
      change ranges
- [ ] App: capture and arm the anchor on reload; same bytes do not reload
- [ ] App: pending jumps dropped and the find bar kept in place on reload
- [ ] Renderer + app: change bars and deletion ticks
- [ ] Docs: ARCHITECTURE, LESSONS, CHANGELOG, README

## Key Discoveries

## Architecture

## Testing Notes

## Future Improvements
