# 244 — Review what another program changed

People let an AI agent write their Markdown files and read the result here. The bars of devlog 157 say where a file changed, not what was there before. The review shows the old and the new text of each change and lets the reader keep it or take it back.

Branch `feature/change-review`, on top of the redesign (draft PR #436).

## How it works

- `src/review.rs`. `Review::base` is the text as the reader last accepted it. It starts as the text before a live reload and stays while the file changes again, so several saves in a row are one review. The bars and F7 still show the last reload only; while the review is open they show what is left to review.
- `TextChange::hunks` gives the changed whole lines of both texts, leaving out stretches of blank lines alone, like `marks`.
- **Keep** splices the new lines into the base. **Undo** (Restore Old, Remove or Bring Back, by the kind of change) puts the base's lines into the document with `Tab::replace_in_place`: the file is written as after an edit in the preview, and Ctrl+Z takes it back. `undone` keeps the base from before, by the hash of the text, so the change is open again after Ctrl+Z.
- The reader's own edits are not to review. `settle_review` compares the text with the one last seen and `absorb`s the difference into the base, unless it lies in a change still open.
- Before an Undo the file is read once more (`differs_on_disk`). If it changed a moment ago, it is reloaded and nothing is overwritten.
- A tab that goes to another document keeps the base (`Reviews::left`, 10 documents) for when it returns. Closing the tab or md-viewer drops it.

## The panel

- `egui::Panel::bottom` between the sidebars. From 620 pt on two columns, below that one text with the old words struck through (`Hunk::joined`), so a small window shows both before the reader decides.
- Words are marked only when the sides share at least 35 % of their text, or the shorter one is nearly all in the other.
- The panel keeps its height from one change to the next, so Keep stays under the pointer; the reader can drag it.
- At 3 MB with 21 changes: 147 ms to compare, about 155 ms for Keep or Undo, under 1 ms to go to the next (`review_cost_on_a_large_document`, release-dev).
- `CommonMarkCache::set_active_change` widens the bar of the change shown and pales the others.
- F8 opens and closes it, Alt+K keeps, Alt+U takes back, Esc closes. Not Alt+Enter: egui also clicks the focused button on Enter, whatever the modifiers.

## Learned

- **A line without an ending.** Inserting `b` after a last line `a` made `ab`. `fitted` adds the line ending where the text around needs one; a test keeps and undoes every change of texts with and without a last ending, and with `\r\n`.
- **`with_layout(right_to_left(Align::TOP))` takes the whole height left.** The text under the button row was pushed out of the panel, and the window check found nothing wrong, since what is not drawn has no faults. The screens now assert that the text is there.
- **A `ScrollArea` is at least 64 points high.** In a 40-point panel it pushed the row below the window's edge.
- **`ui.columns` justifies text.** Prose in it needs a `top_down(Align::Min)` layout.

## Not done

- Nothing is kept across restarts, and a file that changed while md-viewer was closed has no review.
- Two paragraphs replaced together are one change.
- No comments back to the agent yet.
