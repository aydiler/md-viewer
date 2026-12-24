# 263: The line the page's width is dragged by

**Status:** Trial, one of the designs is to be chosen
**Branch:** `trial/page-line`
**Date:** 2026-12-24

## Summary

The full-height accent line on both edges is loud for something used now and
then. `src/page_line.rs` holds six designs; `MDV_LINE_TRIAL=1` shows a bar to
switch between them: a short faint line that fades at both ends, the same line
at the pointer's height, one that comes up as the pointer gets near, a grip that
is always there, one that shows the width and holds at the named ones, and the
line as before.

## Key discoveries

- Wide tables and pictures reach the page's edge, so without a sheet the line
  stands `OUT` further out.

## Open

- In text narrower than its pictures the line crosses them.
- In a narrow document area the right line comes close to the scroll bar.
