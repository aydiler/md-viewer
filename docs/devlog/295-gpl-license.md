# Feature: GPL license and contributor agreement

**Status:** ✅ Complete (local, not published)
**Branch:** `feature/gpl-license`
**Date:** 2026-12-26

## Summary

The app moves from MIT to GPL-3.0-or-later, so that others cannot put new code into a closed app while the owner can still sell a version of their own.

## Key Discoveries

- Code already published under MIT stays available under MIT. Its notice has to stay with the code: it is the first entry of `THIRD_PARTY_NOTICES`, which every package already ships. It is kept word for word, including the name "Ahmet Yildirim".
- `crates/` keeps MIT OR Apache-2.0: forks of other projects, published separately.
- The licenses `cargo metadata` names for all dependencies are compatible with GPL version 3.
- Every file in `src/` and `tests/` starts with an SPDX line, so the license shows when one is copied alone. New files need it too.
- `CLA.md` lets the owner license contributions under other terms. Nothing enforces the box in the pull request template: check it before merging. The text has not been reviewed by a lawyer.

## Future Improvements

- [ ] A check that fails while the box is not ticked
