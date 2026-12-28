# Feature: A quick build profile

**Status:** ✅ Complete (local, not published)
**Branch:** `feature/quick-builds`
**Date:** 2026-12-28

## Summary

`cargo build --profile quick` gives an optimised app to try a change out. It rebuilds in about 11 s, where `release-dev` takes about 93 s. `release-dev` stays the profile for speed measurements, `release` the one that ships. Neither changed.

## Why

In December 200 `release-dev` builds with a recorded time took 7.2 hours together, half of them 108 s or more. Thin link-time optimisation goes over all crates again after every edit.

## Measurements

On a clone of main (48ca317), nightly 1.101.0, a computer busy with other jobs (load 24 to 43), profiles in random order after the same edit. Median and range:

| | release-dev | quick |
|---|---|---|
| Edit in `src/main.rs`, 4 edits | 92.9 s (78.7-111.4) | 10.7 s (7.8-15.7) |
| Edit in `crates/egui_commonmark`, 3 edits | 111.1 s (78.5-119.4) | 9.1 s (4.8-12.3) |
| Test binary after an edit, 2 edits | 67.3 and 70.6 s | 8.3 and 8.4 s |
| First build, once | 164 s | 237 s, at a higher load |
| Size of the app | 71 MB | 75 MB |

The app's own cost tests, six rounds, the profiles in random order within each. The ratio is the median over the rounds:

| | release-dev | quick | Ratio |
|---|---|---|---|
| `scroll_cost`, down, 95 % of frames | 1.2 ms | 2.3 ms | 1.7 |
| `scroll_cost`, middle frame of the three passes | 0.6-0.8 ms | 0.9-1.2 ms | 1.35-1.5 |
| `in_place_typing_cost`, a letter | 4.7 ms | 4.7 ms | 1.0 |
| `reload_cost`, `reload()` of 3 MB | 78.5 ms | 95.3 ms | 1.2 |

## Key Discoveries

- **Link-time optimisation is what costs the time.** With it off and nothing else but 16 codegen units, an app edit took 12.8 s. Incremental compilation brings that to 10.7 s and an edit in the renderer from 21.7 to 9.1 s.
- `lto = false` is not off: it still optimises across the units of each crate. With incremental compilation that took 21.6 s after an app edit. `lto = "off"` turns it off.
- The first `quick` build in a worktree compiles everything once and needs about 1.7 GB, in Cargo's build folder (`cargo metadata` names it as `build_directory`).

## Testing Notes

- `typing-regression.sh target/quick/md-viewer` passes: saved 0.13 and 0.14 s after the last key, limit 0.8 s.
- Two rebuilds in this worktree after an edit of `src/main.rs`: 8.9 and 9.3 s.
- Not run against a `quick` build: `scroll-regression.sh` and `visual-regression.sh`.
