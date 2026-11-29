# Feature: The outline's visible rows in one pass

**Status:** ✅ Complete
**Branch:** `perf/outline-visible-rows`
**Date:** 2026-11-29

## Summary

Every frame, `render_outline` built the list of rows no collapsed ancestor hides
by calling `header_is_hidden` for each heading. That function walks back from a
heading to its ancestors, crossing every earlier sibling, so a long outline of
same-level headings cost O(n²): 95 ms per frame on a document with 16,654
headings (found in the 2026-11-28 review).

## Change

`visible_header_indices`: one forward pass. A collapsed heading that is shown
hides every heading after it until one of its own level or higher. The row list
is computed per frame as before, now in O(n). `header_is_hidden` is kept under
`#[cfg(test)]` as the reference.

## Testing

- `visible_header_indices_match_the_ancestor_walk`: 500 random outlines (levels
  1–6, random collapse sets) give the same rows as the ancestor walk.
- `visible_header_indices_of_a_long_outline_take_one_pass`: 20,001 sibling
  headings under 200 ms in a debug build. With the ancestor walk put back it
  takes 3.9 s and fails.
- `a_hidden_active_heading_lights_its_collapsed_ancestor` (#315) uses the new
  function and passes.
