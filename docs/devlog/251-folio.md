# 251: Folio, a look with a book face

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The user chose the "Combined" design picture as a fourth look. This is its
style: colours, book type and the sheet. The picture also has the outline on
the left and notes in the margin, which would change the layout for every look.

## Key discoveries

- The document and the interface shared `FontFamily::Proportional`. A family of
  its own for the document lets one change without the other.
- A list marker's slot was four spaces wide. Literata's spaces are narrow, so a
  task's checkbox reached out of the column; the slot is now at least as wide
  as the box.
- Three static instances (text, strong, headings at their optical sizes) of
  about 135 KB each instead of the 1 MB variable font.

## Not done

- Italic text is slanted by egui, not Literata's own italic.
- Outline on the left, margin notes, tables with lines between rows only.
