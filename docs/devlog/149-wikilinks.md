# Feature: Obsidian-style `[[wikilinks]]`

**Status:** ✅ Complete
**Branch:** `feature/wikilinks` (PR #325)
**Date:** 2026-11-28
**Lines Changed:** `src/main.rs` +1147 / −5 (more than half of it tests; the
folder walk is about 320 lines of code and 390 of tests); renderer
+100 / −26 in `lib.rs`, `parsers/latex_delimiters.rs`, `parsers/pulldown.rs`,
`parsers/mod.rs` and backend `misc.rs`, plus `parsers/wikilinks.rs` (new, 235
lines with its tests); `tests/wikilinks.rs` (new, 143)

## Summary

Obsidian vaults, Foam notes and Claude Code memory folders link notes with
`[[name]]`, which md-viewer showed as literal brackets. It now renders them as
links and follows them: next to the document first, then anywhere in the
folder opened in the Explorer, including folders the Explorer has not
expanded (a background walk of the folder, made once, when a link needs it).

| Written | Shows | Opens |
|---|---|---|
| `[[name]]` | name | `name.md` (or `name.markdown`) |
| `[[name\|label]]` | label | `name.md` |
| `[[name#Heading]]` | name#Heading | `name.md`, scrolled to the heading |
| `[[#Heading]]` | #Heading | the heading in this document |
| `[[name.md]]`, `[[folder/name]]` | as written | that file |
| `![[note]]` | note | a link, like `[[note]]` (notes are not embedded) |
| `![[pic.png]]` | the image | (an image next to the document) |

A click opens the note in the same tab, Ctrl+Click in a new tab (or focuses
the tab that has it), and Back returns. A note that is not found reports
`Unable to open [[name]]: name.md is not next to this document or in the
folder opened in the Explorer` in the error bar, like a broken Markdown link.

## Features

- [x] `CommonMarkViewer::wikilinks(true)` (off by default) turns on
  pulldown-cmark's `ENABLE_WIKILINKS` in the renderer's parse.
- [x] A wikilink's destination is `wikilink_destination(target)` =
  `[[target]]`; md-viewer registers a link hook for each wikilink the viewer
  draws as a link, found by the viewer's own parse (`wikilink_destinations`).
- [x] Embeds that do not name an image become links; `[[…]]` whose target
  holds a bracket goes back to text (`settle_wikilinks`).
- [x] Resolution: same folder, then the open folder's root, then the open
  folder's notes by name or path suffix, ignoring case: the Explorer's loaded
  files plus, once walked, every note in the folder.
- [x] Notes in folders the Explorer has not loaded: `FolderNotes`, a
  breadth-first walk of the open folder on a background thread, started the
  first time a document in it has a wikilink nothing else finds, and bounded
  at 50,000 directory entries (`NOTE_WALK_BUDGET`). No file watches.
- [x] The walk goes stale on Explorer Refresh and when the watcher reports a
  note or folder added or removed under the root; it is dropped when the root
  changes or closes. A stale list walks again on the next link it misses.
- [x] Re-resolved when the document is parsed again, the Explorer's tree
  changes or a walk lands (`FileExplorer::tree_version`), never per click.
- [x] Plain click, Ctrl+Click, heading jumps, Back, error bar.
- [x] Left-to-right and right-to-left text, headings, tables (`\|` before the
  label).

## Key Discoveries

### Every parse already had wikilinks but the renderer's

pulldown-cmark 0.13 has `Options::ENABLE_WIKILINKS`, and `Options::all()`
includes it, so `parse_document` (the app's outline and link-hook parse)
already saw `[[name]]` as `Tag::Link { link_type: WikiLink { has_pothole },
dest_url: "name" }`. Only the renderer, which builds its options from
`parser_options()` plus math and frontmatter, showed brackets. The renderer
has two more parses: `context_ranges` in `latex_delimiters.rs` (protected code
and HTML ranges for the `\(…\)` rewrite, unaffected by wikilinks) and the
`commonmark!` macro generator (compile-time, left without wikilinks). The one
that must agree with `parse_document` is `parse_events`, which now takes a
`wikilinks_enabled` flag from `CommonMarkOptions::wikilinks`.

### What pulldown-cmark 0.13.4 makes of `[[…]]`

Checked with a probe over 35 inputs:

- `dest_url` is the raw text between the brackets: no entity decoding, no
  percent decoding (`[[a%20b]]` targets `a%20b`), whitespace kept
  (`[[ spaced ]]`), `#` kept (`[[name#Heading]]`). Resolution trims the parts.
- Without a pipe the shown text is the same raw slice, one `Text` event. After
  a pipe the label is parsed inline, so `[[name|**bold** label]]` is bold.
- `![[x]]` is a `Tag::Image` with `LinkType::WikiLink`, `x` as alt text.
- Code spans, fenced and indented code keep `[[name]]` as code. `\[[x]]`,
  `[[x]`, `x]]`, `[[]]` and `[[|x]]` stay text.
- **`[[1, 2], [3, 4]]` becomes a link** to `1, 2], [3, 4`: the parser pairs the
  first `[[` with the last `]]`, and the page loses the outer brackets.
  `[[a]b]]` likewise targets `a]b`. Obsidian forbids `[` and `]` in note
  names, so `settle_wikilinks` turns such a link back into its source text
  (`[[` + label events + `]]`, byte-exact ranges, then coalesced with the
  prose around it).
- In a table `[[name\|label]]` (Obsidian's escape) gives target `name\`, so
  resolution drops one trailing backslash.
- `[[a|]]` gives a link whose text is `]]` (the empty label swallows the
  closing brackets), and a line break between `[[` and `]]` stays inside the
  link's target and text. Both are left as pulldown-cmark makes them.
- 0.13.0 ends a wikilink's range one byte early (fixed in 0.13.4:
  `item.end = end_ix + 2`). The app's lockfile has 0.13.4, the renderer
  workspace's has 0.13.0, so nothing here depends on the end of that range:
  restored text closes its `]]` after the last event inside.

### Hooks come from the viewer's parse, not the app's

The first version registered a hook for every `WikiLink` link and image of
`parse_document`'s parse. That parse runs pulldown-cmark with
`Options::all()`, not the viewer's `parse_events`. So it neither settles the
wikilinks nor rewrites `\(…\)` delimiters, and it hooked three kinds of
`[[…]]` the viewer never draws as links:
- the target `1, 2], [3, 4` of `[[1, 2], [3, 4]]`, which the viewer shows as
  text;
- `[[a]]` inside a `\(…\)` formula;
- image embeds such as `![[pic.png]]`.

A hook that nothing draws is never clicked, but `resolve_wikilinks` resolves
every hook. One it cannot find makes a document in the open folder walk the
folder, so a page of matrices walked it for a note named `1, 2], [3, 4`
(release review of #325).

`parse_document` now takes these hooks from the renderer's
`wikilink_destinations(text, math, frontmatter)`. It runs `parse_events` with
the viewer's flags and returns the destination of each `WikiLink` link left
after settling. It parses only text that holds `[[`, so a document without
wikilinks costs nothing more. One with wikilinks is parsed once more on load,
twice with math on (`context_ranges` first). The collector's `WikiLink` arm
stays, empty, so a `[[note.md]]` does not also register `note.md` as a
Markdown link.

### A link hook is also an auto-link pattern

md-viewer registers local Markdown paths as link hooks, and the renderer links
every prose occurrence of a registered hook (`registered_auto_link_ranges`)
and any inline code that equals one (`registered_exact_auto_link`). A hook for
`notes` would have turned every word "notes" into a link. Hence the bracketed
destination, which no prose word spells, and both auto-link paths skip it
outright: `[[notes]]` in inline code stays code even when the document also
links `[[notes]]`. `follow_link` does not hand a wikilink without a hook to the
desktop URL handler. Right-click → Copy Link Address copies `[[notes]]`, the
link as written without its label, in keeping with copying a link's source
spelling (#169).

### The Explorer's tree is lazy, so the folder is walked

`FileExplorer.tree` lists a folder's files only once the folder has been
expanded, restored from the last session, or loaded by Expand All. Searching
the tree alone, `[[Alpha]]` for `Projects/Alpha.md` reported "not found" right
after opening a vault until Projects was expanded; in a manual test that
tripped two of eight steps (`[[Alpha]]`, `[[Beta#Second Section]]`). A path
(`[[Projects/Alpha]]`) was always found, with a stat from the open folder's
root.

`FolderNotes` lists every note under the open folder. `FolderNotes::walk`
reads it breadth first on a `note-walk` thread by the Explorer's own rules:
`FileExplorer::is_markdown_file` (`.md`, `.markdown`, `.txt`), hidden entries
skipped, folders entered down to `MAX_EXPAND_DEPTH` (10) levels, and links
followed, as `scan_directory_shallow`'s `is_dir` follows them (the entry type
comes with `read_dir`, so only links cost a stat). A test checks that the walk
lists exactly the files Expand All loads. The list is sorted by path and
indexed by lower-cased file name on the walk thread. It adds no file watches.

### Walking only when a link needs it

`Tab::resolve_wikilinks` still runs only when its stamp
`(content_version, tree_version)` changes. It now also says whether a document
inside the open folder has a note that nothing found, and only then does
`render_tab_content` call `FileExplorer::request_folder_notes`, which starts a
walk unless:

- the current root's list exists and is not stale: a note missing from a
  fresh list does not walk again;
- a walk of the root is running;
- an Explorer scan is loading the tree (startup, Open Folder, Refresh, Expand
  All), which may hold the note. `poll_pending_scan` now bumps `tree_version`
  whenever a pending scan ends, applied or dropped, so a document that waited
  resolves again;
- the root is a GVFS mount (`is_gvfs_path`), where each directory read is a
  network round trip. There the loaded tree is all that is searched, as
  before.

A document without wikilinks, or whose wikilinks sit next to it or are paths
from the root, therefore never walks. `poll_note_walk`, called from `ui()`
every frame while a walk is pending (100 ms repaints, as for the Explorer
scan), drops a result whose root is no longer the Explorer's, else stores it
and bumps `tree_version`, so the active document resolves again.

### The walked notes and the loaded tree together

`NoteIndex` looks a name up in both: the loaded tree's files, indexed per
resolve as before, and the walked list. The tree still counts after a walk:
it holds folders expanded past the walk's depth or budget, and folders the
watcher refreshed since. `NoteIndex::find` returns every match, fewest folders
down first, then by path, and `resolve_wikilink` takes the first that still
exists, so a note deleted since the walk falls through to the next match. A
list walked for another root is never used (`FileExplorer::folder_notes`
checks the root) and does not count as the current root's list.

### Budget

`NOTE_WALK_BUDGET` is 50,000 directory entries read, hidden ones included:
each costs a slot in a directory read whether or not it is followed. Breadth
first, a cut walk keeps the notes nearest the root, which are also the ones a
duplicate name resolves to. When the budget runs out the walk keeps what it
found and logs a warning; resolution still looks in the loaded tree, so a note
past the budget is found once its folder is expanded. A cut list that is not
stale does not walk again on a miss; Refresh walks it again.

Measured with the debug build on Xvfb: the test vault (17 to 21 entries)
walked in 0.2 to 2 ms. With the Explorer rooted at the home folder that froze
startup in devlog 041, the walk read 50,000 entries and found 2,338 notes in
892 ms the first time and 88 ms warm (after Refresh), on its own thread; the
frame loop only polls the channel with `try_recv`.

### When the walked notes go stale

- **Root changed or closed** (`set_root`, also reopening the same folder;
  `close_root`): the list and any walk in flight are dropped
  (`forget_folder_notes`).
- **Explorer Refresh**: the list, or the walk in flight, is marked stale
  (`folder_notes_changed`).
- **Watcher events**: `reload_changed_tabs` passes every reported path to
  `watched_path_changed`. notify-debouncer-mini reports no kind (a create, a
  write and a remove are all `DebouncedEventKind::Any`), so the change is read
  off the disk against the list: a Markdown path that exists but is not
  listed, or is listed but gone, is a note added or removed; an existing
  folder may hold new notes; a vanished path is a removed folder when the list
  has notes inside it. An edited note (listed before and after), an image, a
  vanished temporary file (Vim's `4913`), hidden paths and paths deeper than
  the walk goes leave the list alone, so saving notes in a vault costs no
  walks.
- **Watcher events during a walk**: the walk has no list yet, so it keeps the
  reported paths (`PendingNoteWalk::changed`). When it lands,
  `poll_note_walk` judges them against its list by the same rule. More than
  `NOTE_WALK_CHANGES_KEPT` (256) mark it stale without being kept. The first
  version marked a walk stale on any Markdown or vanished path. An agent
  rewriting the open note while the walk ran then made the list land stale,
  so the next missing note walked again (release review of #325).

A stale list keeps resolving until a document misses a note, which walks
again. Dropping it at once would turn every link it resolved into "not found"
for as long as the new walk takes.

The watcher covers the root and expanded folders only (devlog 041), so a note
added inside a collapsed folder is not reported: its link stays "not found"
until Refresh, or until that folder is expanded, which loads it into the
tree.

### Several matches: nearest the top

When the name matches several notes, the one with the fewest folders
between it and the open folder wins, ties by path order (`a/Dup.md` before
`c/Dup.md` before `a/b/Dup.md`). A file next to the document beats all of
them, and a note at the root is found by its stat before any walk. Obsidian's "shortest path when possible" link format writes a bare name
only when it is unique, so the tie rule rarely decides anything.

## Architecture

### Renderer (`crates/egui_commonmark`)

```rust
// backend misc.rs
pub struct CommonMarkOptions { /* … */ pub wikilinks: bool }
pub fn wikilink_destination(target: &str) -> String; // "[[target]]"
pub fn wikilink_target(destination: &str) -> Option<&str>;
```

| Function | Purpose |
|----------|---------|
| `CommonMarkViewer::wikilinks()` | Opt in; changes the parse, like `render_frontmatter` |
| `parse_events(.., wikilinks_enabled)` | Adds `ENABLE_WIKILINKS`, runs `settle_wikilinks` before coalescing |
| `settle_wikilinks()` (`parsers/wikilinks.rs`) | Non-image embed → link; bracketed target → source text |
| `wikilink_destinations(text, math, frontmatter)` | The viewer's parse of `text` (none without `[[`): each wikilink link's destination, sorted, for the app's hooks |
| `start_tag(Tag::Link)` | A `WikiLink` gets `wikilink_destination(dest_url)`; LTR, RTL and heading links all read it from there |
| `registered_auto_link_ranges`, `registered_exact_auto_link` | Skip wikilink destinations |
| `follow_link` | A wikilink without a hook does nothing |

### App (`src/main.rs`)

```rust
const NOTE_WALK_BUDGET: usize = 50_000; // directory entries a walk reads
struct FolderNotes {
    root: PathBuf,
    notes: Vec<PathBuf>,                // sorted by path
    by_name: HashMap<String, Vec<usize>>, // lower-cased file name → indices
    entries_read: usize,
    truncated: bool,                    // the budget ran out
    stale: bool,                        // files came or went since the walk
}
struct PendingNoteWalk {
    root: PathBuf,
    receiver: Receiver<FolderNotes>,
    stale: bool,          // Refresh pressed while it ran
    changed: Vec<PathBuf>, // watcher reports while it ran, judged when it lands
}
const NOTE_WALK_CHANGES_KEPT: usize = 256; // more reports mark the walk stale
struct FileExplorer {
    /* … */
    tree_version: u64, // bumped by set_root, close_root, a pending scan ending,
                       // refresh, refresh_directory, load_children, a walk landing
    folder_notes: Option<FolderNotes>,
    pending_note_walk: Option<PendingNoteWalk>,
}
struct Tab {
    /* … */
    wikilink_paths: HashMap<String, PathBuf>,   // hook key → canonical file
    wikilinks_resolved_for: Option<(u64, u64)>, // (content_version, tree_version)
}
```

| Function | Purpose |
|----------|---------|
| `LinkCollector::add_wikilinks()` | From `parse_document`: hooks `wikilink_destinations(content, true, true)` (the `math` feature, `render_frontmatter(true)`); `event` skips `WikiLink` links |
| `Tab::resolve_wikilinks()` | Called each frame before the hook check; recomputes only when the stamp changed; returns whether a note of a document in the open folder was not found |
| `split_wikilink()` | Hook key → note and heading (`#Parent#Child` → `Child`) |
| `NoteIndex` | The loaded tree's files by lower-cased name plus the walked notes; `find` returns every path-suffix match, nearest the root first |
| `resolve_wikilink()` | Same folder, open folder's root, then the first `NoteIndex::find` match that exists |
| `handle_wikilink_click()` | Plain click: `navigate_to_path` + `apply_fragment_navigation`; Ctrl+Click: path and heading for a new tab; else the error |
| `FolderNotes::walk(root, budget)` | Breadth-first walk by the Explorer's rules, sorted and indexed by name |
| `FileExplorer::request_folder_notes()` | Starts the `note-walk` thread unless the root's list is fresh, a walk runs, a scan is loading the tree, or the root is GVFS |
| `FileExplorer::poll_note_walk()` | From `ui()`: stores a landed walk for the current root, bumps `tree_version` |
| `FileExplorer::watched_path_changed()` | From `reload_changed_tabs`: marks the list stale when a note or folder came or went; a walk in flight keeps the path for `poll_note_walk` to judge |
| `FileExplorer::folder_notes_changed()`, `forget_folder_notes()` | Refresh marks stale; a root change or close drops |

The open folder is searched only for a document inside it, so a note opened
from elsewhere does not link into an unrelated folder.

## Testing Notes

- `src/main.rs`: `wikilink_keys_name_a_note_and_a_heading`,
  `wikilinks_resolve_next_to_the_document_then_in_the_explorer` (same folder,
  `.md` and `.markdown`, tree match ignoring case, path and path suffix,
  duplicates, missing, no open folder),
  `wikilinks_resolve_again_when_the_explorer_loads_a_folder`,
  `wikilink_clicks_open_notes_in_place_or_in_a_new_tab` (label, Ctrl+Click
  with heading, unresolved error, same-document heading, Back, heading in
  another note), `wikilinks_are_hooked_by_their_brackets_not_by_prose_words`
  (also through `parse_document`), `only_the_wikilinks_the_viewer_draws_are_hooked`
  (bracketed prose, `\(…\)` and `\[…\]` math, image embeds: no hook).
- `src/main.rs`, the walk: `note_walk_lists_notes_by_the_explorer_rules`
  (nested folders, `.txt` and `.MD`, hidden files and folders, an image, a
  file without extension, a folder named `folder.md`, a note ten folders down
  listed and one eleven down not; the same files as Expand All),
  `note_walk_stops_at_its_budget_keeping_the_nearest_notes` (budgets 6, 5 and
  3 on a six-entry tree), `wikilinks_find_notes_in_folders_the_explorer_has_not_loaded`
  (a note two folders into an unloaded folder, duplicates by fewest folders
  then path, a path suffix, no second walk for a note still missing, the tree
  left unloaded, a deleted walked note falling through to the next match),
  `only_a_note_missing_from_the_open_folder_asks_for_a_walk` (no wikilinks,
  direct ones, a document outside the folder), `walked_notes_of_another_folder_are_ignored`
  (a list for a subfolder neither resolves nor counts as walked; a walk
  landing for another root is dropped; Close Folder drops the list),
  `watched_changes_make_walked_notes_stale_only_when_notes_come_or_go` (also
  during a walk: a note edited meanwhile leaves the landed list fresh, a note
  created after the walk listed its folder makes it stale, 257 reports mark it
  stale),
  `a_note_added_under_the_folder_resolves_once_the_watcher_reports_it`,
  `a_loading_explorer_tree_defers_the_note_walk`. Mutants checked to fail
  them: `find` ignoring the walked notes (3 tests), no root check on the list,
  one level deeper than Expand All, a stale list counting as fresh, no wait
  for a loading tree.
- Renderer `parsers/wikilinks.rs`: every form's destination and shown text,
  off unless enabled, embeds, bracketed prose restored byte for byte, code;
  `wikilink_destinations` gives each drawn link once and nothing for
  bracketed prose, math, image embeds, code and frontmatter, and the math and
  frontmatter flags change what it finds.
- `tests/wikilinks.rs` (root workspace, patched epaint): clicking each form
  fires its `[[target]]` hook; a wikilink in a Hebrew paragraph follows on a
  click on its glyphs and not on the prose; `[[1, 2], [3, 4]]` and
  `` `[[name]]` `` fire nothing even with hooks registered for them. With the
  two auto-link guards removed, the last test fails.
- On Xvfb, a small vault (nested folders, duplicate names, an image): every
  form renders as a link; Ctrl+Click on `[[Beta#Second Section]]` opened a tab
  at the heading; Back (Alt+Left and the toolbar button) returned; the RTL and
  table wikilinks navigated; `![[pic.png]]` showed the image and `![[Beta]]` a
  link. Before the walk, a click on `[[Alpha]]` reported not found until
  Projects was expanded.
- On Xvfb with the walk, a fresh copy of that vault and fresh state, nothing
  expanded: `[[Alpha]]` opened `Projects/Alpha.md`, Ctrl+Click on
  `[[Beta#Second Section]]` opened a new tab at the heading, `[[Gamma]]`
  opened `Areas/Deep/Gamma.md`, `[[No Such Note]]` reported not found. The
  walk started after the Explorer's scan completed (11 notes, 17 entries,
  2 ms). Plain.md (no wikilinks) and `Projects/Alpha.md` (`[[Beta]]` beside
  it, `[[Home#Tail]]` at the root) logged no walk; following `[[Home#Tail]]`
  to Home.md logged one, and none more while `[[No Such Note]]` stayed
  missing. Creating `Inbox/No Such Note.md` while the app ran: the root's
  watch reported `Inbox`, one more walk ran and the link opened the new note.
  `Areas/Deep/Epsilon.md`, added inside collapsed Areas, started no walk and
  `[[Epsilon]]` reported not found until Explorer Refresh; then one walk, and
  it opened.
- Toolbar Back and Forward (`navigate_active_history`) do not call
  `update_watched_paths` (not changed here), so the file a tab showed before
  Back stays watched as a tab file: moving `Inbox/No Such Note.md`, which had
  just been open, was reported through that watch, and the walk found its new
  place in Projects.
- Seen on Xvfb and not caused by this branch (ordinary links do the same):
  one Alt+Left sent with `xdotool keydown alt; key Left` steps back twice
  (the toolbar ◀ steps once); a link right after an inline image sits at the
  top of the image's row instead of on the text's baseline.

## Future Improvements

- [x] Find notes in folders the Explorer has not loaded (`FolderNotes`).
- [ ] A note added inside a collapsed folder is found only after Refresh (or
  expanding the folder): no watch covers it. A slow periodic recheck while a
  link stays unresolved would cover it without watches.
- [ ] Patch the walked list from watcher events (insert or remove the path)
  instead of walking again when a note comes or goes.
- [ ] A click during a walk (seconds on a large, cold folder) reports "not
  found"; it could wait for the walk and follow the link when it lands.
- [ ] Find the vault root from a `.obsidian/` folder above the document, so a
  note opened from the command line resolves across its vault.
- [ ] `![[image.png]]` from an attachments folder (Obsidian's default puts
  them at the vault root), and `![[image.png|200]]` as a width.
- [ ] Show `[[note#Heading]]` as "note > Heading", as Obsidian does.
- [ ] Find bar: skip the hidden target of `[[target|label]]`, as it skips a
  link's URL.
- [ ] Block references `[[note#^id]]` open the note but land at the top.
- [ ] Style unresolved wikilinks differently (Obsidian dims them).
