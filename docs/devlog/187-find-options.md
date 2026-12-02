# Feature: find options (match case, whole word, regex)

**Status:** ✅ Complete
**Branch:** `feature/find-options`
**Date:** 2026-12-02

## Summary

Item 3 of the third gap review (2026-12-02): Typora, VS Code and Zed let a find bar match case, whole words or a
regular expression; md-viewer's find bar always folded ASCII case and matched the text anywhere. The find bar now has
three toggles beside the field, **Aa** (match case), **ab** (whole word) and **.\*** (regular expression), also on
Alt+C, Alt+W and Alt+R while the bar is open. They combine, stay on across runs, and an invalid pattern turns the
field red with "Invalid pattern" (its reason on hover) and finds nothing.

## Architecture

- `SearchOptions { case_sensitive, whole_word, regex }` (serde; `PersistedState::search_options`, `None` in older
  state). `SearchState` holds the three flags, `options()`, `toggle_option(key)`, `last_options` (a changed option
  rebuilds the matches like a changed query) and `pattern_error`, set with the matches.
- `find_matches_with(content, query, options, hidden)` replaces `find_matches` (kept in tests as the default
  options). Candidates come from:
  - a regex (`search_regex`: `RegexBuilder`, case folded unless match case; Unicode folding, so `É` finds `é`),
    empty matches dropped;
  - else `match_indices` on the text as is (match case) or ASCII-lowercased (as before, offsets unchanged).
  Then the existing filters apply (no match across a source line break, link URLs and image alt text, hidden
  `<details>` spans), and whole word keeps a match only when the characters right before and after it are not a
  letter, digit or `_` (`is_whole_word`, on characters, so `é` counts as a letter).
- `Tab::rebuild_search` and `rebuild_search_after_reload` take the options.
- Alt+C / Alt+W / Alt+R are handled in `raw_input_hook`, by each key event's own modifiers (`key_presses`, devlog
  182): the key event and the letter X11 sends with it are removed there, before the focused find field could type
  it. The toggles are `selectable_label`s registered for MCP as checkboxes.

## Key Discoveries

- **Alt+letter also arrives as text.** egui-winit passes the key's text on with Alt held (it filters only Ctrl and
  Cmd), so a shortcut read in `update` would toggle the option and type "c" into the focused field. Taking both
  events out in `raw_input_hook` keeps the field as it was.

## Testing

- Unit tests: match case; whole word (punctuation, `_`, a hyphen, an accented letter before); regex, with and
  without match case, and Unicode folding; regex + whole word; an invalid regex (nothing found, `search_regex` says
  why, a literal "(b" still found); no empty regex match and none across a soft line break; options still skip link
  URLs and hidden spans; the Alt keys' mapping.
- Mutants, each caught: match case ignored, whole word ignored, regex ignored, regex always folding case, Alt+C
  toggling whole word.
- Xvfb (:104, bus that does not exist): "rust" 1/3 → Alt+C 1/1 with no "c" typed; "cat" whole word 2 matches;
  `e\d+` regex E42 and e7; `(e` red "Invalid pattern".
