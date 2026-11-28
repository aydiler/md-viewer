# Feature: Long lists lay out only the items near the viewport

**Status:** 🚧 In Progress
**Branch:** `perf/list-item-splits`
**Date:** 2026-11-28

## Summary

A top-level list was one block for the viewport slice and for progressive
measurement: split points were recorded only outside lists, tables and
blockquotes, because a slice starts from a fresh renderer that has no list
state. So every frame with any part of a long list on screen laid out all of
its items (1 MB list: 54 ms per frame, 200 KB: 11 ms; prose of the same size
0.4 ms), and the first frame measured the whole list (0.5 s at 1 MB).

Now the measuring loop also records a split point between two items of a
top-level list, together with the state a pass needs to continue the list
there (`ScrollableCache::item_resumes`).

## Features

- [ ] Split points between top-level items, with `ItemResume`
- [ ] Slice and resumed measurement restore the list state
- [ ] Tests: items started per frame, positions vs one pass, progressive geometry
- [ ] Measured before/after
