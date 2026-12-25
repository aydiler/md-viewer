# README and pictures for the new design

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

The README is ordered by what a reader wants to do instead of by component, says how to install above the features, and names what it left out before: footnotes beside the text, folder search, folds, bookmarks, export, print, web addresses, code themes. Its shortcuts are the ones to know, with a link to the full list. All pictures are taken anew.

## Key Discoveries

- **"200+ languages" was never true.** syntect's own set has 68 entries, without TypeScript, TOML, Kotlin, Swift, PowerShell, Zig and Dockerfile. README, store page and snap now say "more than 60".
- With several files on the command line, the last one is in front.
- "Linked from" cuts its excerpt in the middle of a word when the line is long, so the demo's README has a line per link.
- `readme-screenshots.sh` can be split over several calls side by side, each on a display of its own: under a minute instead of three.

## Left as they are

- The store page shows editing and changes instead of `syntax-highlighting.png` and `tables.png`. Those two, `frontmatter.png` and `view-menu.png` stay until the next release, because the published version links to them.
- Flathub: the section with an install command that does not work yet is gone from the README.
- The hints in the settings still call Folio "a sheet in a warm frame" and Forest "green panels"; that holds only with the framed page.
