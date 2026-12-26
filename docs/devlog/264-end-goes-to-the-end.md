# 264: End goes to the end

**Status:** Complete
**Branch:** `fix/end-key`
**Date:** 2026-12-24

## Summary

End stopped about 40 points above the deepest position, with the last line half
under the page's fade. The view that follows the end now shows the padding below
the last block.

## Key discoveries

- The padding was left out of `ScrollAnchor::End` on purpose: it is in the extent
  floor, which every new layout resets and only a pass that shows the end learned
  again, so the view would have bounced by it. `leave_room_at_end` sets the floor
  as soon as the layout is measured to its end, before the target is computed.
- The floor learns from bottom slices up to the padding too, so formulas and
  pictures that grow later still move the end.
- Found because one picture of the window check differed between two runs of the
  same code. A difference nobody can explain is worth a look.
