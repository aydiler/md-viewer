# Fix: the regression scripts' fixtures get a folder of their own

**Status:** ✅ Complete
**Branch:** `fix/regression-fixtures`
**Date:** 2026-12-06
**Lines Changed:** `scripts/scroll-regression.sh`, `scripts/visual-regression.sh` (+12 / −1 each), `docs/LESSONS.md`

## Summary

`scripts/scroll-regression.sh` and `scripts/visual-regression.sh` wrote their generated fixture straight into `/tmp` (`mktemp /tmp/mdv-scrollreg-XXXXXX.md`) and never deleted it. md-viewer takes the opened file's folder as the Explorer root, so every run opened all of `/tmp` in the Explorer: it scanned it (1,338 folders on this machine), and the outline's "Linked from" list walked its notes, while the frames were captured. Each run also left its fixture there for the next run to scan: 25 of them had piled up. Whatever appeared in `/tmp` during a run (another tool's folder, a build's temp files) could change the window between two frames, and one run reported a false STUCK that way.

Each script now creates a folder of its own (`mktemp -d /tmp/mdv-scrollreg-XXXXXX`, `mdv-visreg-…`), writes `fixture.md` into it, and removes the folder in its EXIT trap. The Explorer then shows one file and the scripts no longer depend on what else is in `/tmp`.

## Features

- [x] The generated fixture lives in `FIXTURE_DIR`, a folder made by `mktemp -d` under `/tmp`.
- [x] `cleanup()` (the EXIT trap, after the app and Xvfb are killed) removes `FIXTURE_DIR`, and only when its path matches `/tmp/mdv-<tag>-?*`: a run given a document as its second argument sets no `FIXTURE_DIR`, so that document and its folder are left alone.
- [x] LESSONS: the guards' fourth trap, the document's folder as Explorer root.

## Key Discoveries

### A guard's document brings its folder into the window

The scripts crop the screenshots to the document pane, so the Explorer itself is not compared. But it does work during the run: the first scan of a large root, the note walk for backlinks and the watcher's events all happen on the UI thread's frames or wake it, and they change what the frames cost while the walk scrolls. A fixture folder holding one file takes all of that out.

### The old fixtures are not the script's to delete

The fixtures earlier runs left in `/tmp` (`/tmp/mdv-scrollreg-*.md`, `/tmp/mdv-visreg-*.md`) are not removed by the scripts: a pattern that deletes files it did not create is the wrong thing for a test script to carry. The 25 here were removed by hand after the verification runs.

## Architecture

### Script variables

| Variable | Meaning |
|----------|---------|
| `FIXTURE_DIR` | The folder holding the generated `fixture.md`; empty when a document was given as an argument |

## Testing Notes

Main's debug binary (b271d64), display `:103`, each script run three times one after another, `/tmp` listed 20 s into each run and after it:

| Script | Runs | Verdict | During the run | After it |
|--------|------|---------|----------------|----------|
| scroll-regression.sh | 3 | PASS ×3 (bottom at frame 56 of 150) | one `mdv-scrollreg-XXXXXX/` holding `fixture.md` | gone |
| visual-regression.sh | 3 | PASS ×3 (no blank frames, no drift) | one `mdv-visreg-XXXXXX/` holding `fixture.md` | gone |

A run of `visual-regression.sh` with a document as its second argument (a copy in the session's scratchpad): PASS, and the document is still there, byte for byte (same MD5). The 25 fixtures older runs had left in `/tmp` were still there after the six runs (the scripts did not touch them) and were removed by hand afterwards; the scripts' fixed `-config` / `-data` profile folders stay, as before.

`bash -n` passes for both scripts (shellcheck is not installed here).

## Future Improvements

- [ ] The scripts still keep their profile, frames and log under fixed `/tmp/mdv-<tag>-…` paths, so two runs of the same script at once read each other's captures (LESSONS, third trap). A per-run folder for those too would let a branch and a control run side by side.
