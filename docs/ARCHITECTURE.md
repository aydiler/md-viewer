# Architecture

Single-file Rust desktop application (`src/main.rs`, ~1300 lines) for viewing markdown files using egui + egui_commonmark with a custom tab system.

## Core Components

- **MarkdownApp**: Main struct implementing `eframe::App`. Holds:
  - `tabs: Vec<Tab>` - list of open tabs
  - `active_tab: usize` - index of the currently active tab
  - `dark_mode: bool` - global theme setting
  - `zoom_level: f32` - global zoom (0.5 to 3.0)
  - `show_outline: bool` - toggle outline sidebar visibility
  - `outline_revealed: Option<(egui::Id, usize)>` - the highlighted outline row last scrolled into view (tab id, heading index); the outline follows the active heading only when this changes (devlog 145)
  - `show_tab_bar: bool` - tab bar visibility (#208); the bar still shows while the active tab is in Edit mode (`tab_bar_visible`)
  - `show_explorer: bool` - toggle file explorer visibility
  - `explorer_width`, `outline_width: f32` - the sidebar widths the user chose by dragging a divider; drawn capped by the window (`SidebarSizing`, devlog 148)
  - `file_explorer: FileExplorer` - file explorer state
  - `watch_enabled: bool` - file watching state
  - `watcher` + `watcher_rx` - file watching via mpsc channel
  - `watched_paths: HashSet<PathBuf>` - unified watcher for all open tabs
  - `hovered_tab: Option<usize>` - for showing close button on hover
  - `recent_files: Vec<RecentEntry>` - recently opened files for the welcome page
  - `recent_folders: Vec<PathBuf>` - folders opened explicitly, newest first, capped at `RECENT_FOLDERS_CAP` (#297)
  - `welcome_show_all: bool` - whether the welcome page's recent list is expanded

- **Tab**: Per-tab state for a document. Each tab has:
  - `id: egui::Id` - unique identifier
  - `path: PathBuf` - file path
  - `content: String` - markdown text
  - `cache: CommonMarkCache` - **must persist across frames** (never recreate per-frame, only reset on file load)
  - `document_title: Option<String>` - first h1 used as sidebar title
  - `outline_headers: Vec<Header>` - parsed headers for outline
  - `active_header: Option<usize>` - the outline heading whose section is being read (devlog 145)
  - `jumped_header: Option<JumpedHeader>` - the heading the reader jumped to and where the jump landed; it stays active until they scroll (devlog 145)
  - `outline_stale: bool` - the editor changed `content` after the outline was parsed, so the outline's offsets are from an older text (devlog 146)
  - `scroll_offset`, `pending_scroll_offset`, `last_content_height`, `last_viewport_height` - scroll state
  - `local_links: Vec<String>` - cached local markdown links, and the `[[target]]` hook of each wikilink
  - `wikilink_paths: HashMap<String, PathBuf>` - the file each wikilink resolved to, kept by `resolve_wikilinks` (devlog 149)
  - `history_back`, `history_forward: Vec<PathBuf>` - per-tab navigation history
  - `stdin_markdown: Option<String>` - the text of a tab opened from standard input (`md-viewer -`), kept so Back can return to it; see "Command line"

- **PersistedState**: Serializable struct for session persistence:
  - `dark_mode: Option<bool>`
  - `zoom_level: Option<f32>`
  - `show_outline: Option<bool>`
  - `show_tab_bar: Option<bool>` - `None` (state written before #208) shows the bar
  - `show_explorer: Option<bool>` - file explorer visibility
  - `explorer_root: Option<PathBuf>` - file explorer root directory
  - `explorer_closed: Option<bool>` - the user closed the folder; the Explorer then starts empty, even with a file on the command line (#297)
  - `recent_folders: Option<Vec<PathBuf>>` - Recent Folders history; `None` in older state means empty
  - `expanded_dirs: Option<Vec<PathBuf>>` - expanded directories in explorer
  - `open_tabs: Option<Vec<PathBuf>>` - restore tabs on startup; only tabs showing a file that exists (`Tab::has_file`), so no stdin tab
  - `active_tab: Option<usize>` - restore active tab position, counted among the saved tabs (`saved_tab_index`)
  - `recent_files: Option<Vec<RecentEntry>>` - recently opened files (welcome page)
  - `explorer_width`, `outline_width: Option<f32>` - the chosen sidebar widths, never a capped one (`restored_sidebar_width` sanitizes them on load)

- **FileExplorer**: Left sidebar showing markdown files in a directory tree:
  - `root: Option<PathBuf>` - root directory to display; `None` after File → Close Folder
  - `tree: Vec<FileTreeNode>` - hierarchical file tree
  - `expanded_dirs: HashSet<PathBuf>` - which directories are expanded
  - `tree_version: u64` - bumped whenever the root, the loaded files or the walked notes may have changed, or a pending scan ended, so documents resolve their wikilinks again
  - `folder_notes: Option<FolderNotes>` - every note under the root, walked in the background the first time a wikilink needs it (devlog 149); `pending_note_walk` - the walk in flight

- **FileTreeNode**: Enum representing a node in the file explorer tree:
  - `File { path, name }` - a markdown file
  - `Directory { path, name, children }` - a directory containing markdown files

- **Command line (devlog 147)**: `Args::file` is one optional `PATH`. `startup_target` turns it into a `StartupTarget` for `MarkdownApp::new`: `Session` (no path: restore the previous tabs), `Folder` (a directory, canonicalized: the Explorer root even after Close Folder, Explorer shown, added to Recent Folders, its README from `folder_readme` the only tab, no session restore), `Stdin` (`-`) or `File` (anything else; a missing path fails to open with the usual error). For `-`, `main` reads all of stdin (`read_stdin_markdown`) before deciding to detach; `launched_from_terminal` counts a piped stdin with stdout on a terminal as a terminal launch, and `spawn_detached_child` then gives the child a piped stdin and writes the text into it (`hand_off_markdown`), so the child reads it as its own `-`. `Tab::from_stdin` backs the tab with the pseudo path `<cwd>/<stdin>` (`STDIN_DOCUMENT_NAME`), whose folder makes links and images resolve against the current directory (the Explorer keeps its saved folder); `Tab::is_stdin` gates the title ("stdin"), `reload`, `save_to_disk` (refused), Edit mode (off) and `has_file` (not watched or saved in the session; `check_file_changes` does not retry the watcher for it), and `load_file` restores the text from `stdin_markdown` when Back returns to the pseudo path.

- **File Watching**: Uses `notify-debouncer-mini` with 200ms debounce. Watches all open tab paths. On change, reloads matching tabs. Auto-recovers up to 3 times on watcher failure.

- **Reload keeps the reading position (devlog 157)**:
  - `Tab::reload` does nothing for the same bytes.
  - Otherwise it diffs the old and new text line by line (`src/reload_diff.rs`, `TextChange`: lines compared without their line ending; the lines both texts start and end with paired first, and the stretch between them diffed by `similar` with patience and a 50 ms timeout). Before `apply_loaded_content` replaces the cache, `reload_anchor_for` picks where to keep the reader:
    - an anchor the viewer has not released (`ReloadAnchor`), mapped on; one that sits on a guess (its text removed or rewritten) keeps the text it was taken from (`AnchorBase`) and is mapped from there, so a file rewritten in stages brings the reader back;
    - nothing at offset 0;
    - `ScrollAnchor::End` within `OUTLINE_BOTTOM_BODY_LINES` body lines of the end of a fully measured document;
    - otherwise, from `CommonMarkCache::measured_units` on screen (a table's rows or a code block's lines, which the renderer records per layout in `ScrollableCache::block_rows`, devlog 162; else measured blocks), the first unit the diff left unchanged (`TextChange::changed`), mapped (`map`: column kept on unchanged lines, proportional inside a replaced stretch, the next text after a deletion), with its distance from the top of the pane (negative when it starts below); when every unit on screen changed, the top one with the reader's distance into it (0 if its text was removed).
  - The tab passes `Tab::reload_anchor` to `CommonMarkViewer::scroll_anchor` each frame until `scroll_anchor_status` is `Released`. `take_scroll_requests` drops it for an offset or a jump the app asks for, and so do Edit mode and navigation.
  - In `show_scrollable` the renderer:
    - measures toward the anchor (`MeasureStop::to_source`, capped at 100 ms on a bootstrap pass, then at the 32 ms target budget);
    - computes the target (`measured_unit_span` + delta, or the deepest offset without the extent floor for `End`) and measures two screens past it;
    - at the end of the pass, stores it in `AnchorState::pending_move` (taken by the next pass even when that pass is a bootstrap) and calls `request_discard`, so the pass painted at the old offset is never shown.
  - It releases the anchor when a pass starts away from where the last one left the view, ends away from where it started (the reader's input), or the layout signature changes. After `MAX_ANCHOR_DISCARDS` moves in a row, moves wait for the next frame.
  - Heading and find-bar jumps in progress, and the outline's pinned heading (`jumped_header`, landing anew once no anchor move is pending: `scroll_anchor_moving`), survive when their line did. `reload_tabs_showing` reloads every tab on the changed file; with the find bar open, the active tab's `rebuild_search_after_reload` keeps the active match.
  - `TextChange::marks` (inserted or replaced lines; an empty range where text was only removed) go to `CommonMarkCache::set_change_marks`. `paint_change_marks` draws a bar left of the column beside each block on screen a mark touches, and a wedge at the block after removed text (above the first block, or below the last, for text removed at the very start or end). `Tab::change_marks` keeps them: replaced by the next reload once a preview pass has shown the tab (`shown_since_reload`), composed through each diff (`map_range`, `merge_marks`) until then, cleared by Edit mode and navigation. While the anchor has a base, the marks are the base's diff to the new text instead.

- **Header Outline**: `parse_headers()` returns a `ParsedHeaders` struct containing `document_title` (first h1, matched first by `#fragment` links) and `outline_headers` (every titled heading, the first h1 included). Rendered by `render_outline` as a resizable right sidebar: `show_rows` over the headings no collapsed ancestor hides.

- **Outline follows the reader (devlog 145)**: after each preview pass `Tab::update_active_header` picks the heading whose section is being read: the last one whose recorded position is at or above `OUTLINE_READING_LINE` (75 pt below the pane top, below the 50 pt a heading jump leaves), or, within `OUTLINE_BOTTOM_BODY_LINES` of the end of the scroll range, the last one whose top is in view. `active_heading` binary-searches the measured headings (the ones before `measured_source_end`), so a frame costs O(log n) position lookups; when nothing is recorded yet (after a reload) the previous heading stays. A heading the reader jumps to (an outline click or a `#fragment` link) is pinned as `Tab::jumped_header` and stays active until the scroll offset leaves where the jump landed: near the end of the document the jump's scroll is clamped, and the bottom rule would pick a later heading. The outline, drawn before the document pass, shows it on the next frame (`request_repaint` on change). `outline_row_of` maps a heading hidden by a collapsed ancestor to that ancestor's row, and when the highlighted row changes `outline_reveal_offset` scrolls the outline to it through `vertical_scroll_offset`. A fold toggle (− / +) never moves the list: the frame after one records the new highlighted row without scrolling (`outline_toggled`), and after a collapse `OutlineHold` gives `show_rows` blank rows below the last one (`outline_hold_padding`), as many as keep the content reaching the bottom of the view, so egui does not clamp the offset; they only shrink, as the user scrolls back up. Edit mode shows no highlight.

- **Copy Section as Markdown (devlog 146)**: an outline row's context menu sets `copy_section_index`; after the panel, `render_outline` copies `Tab::section_source(idx)` with `copy_text`. `HeaderCollector::finish` gives every `Header` a `section` byte range, from the start of the heading's line to the start of the line of the next heading of the same or a higher level (an untitled `##` counts), or to the end of the text; `section_markdown` slices it and drops trailing blank lines. The first h1's row copies up to the next h1. The editor's `TextEdit` edits `content` itself, and nothing parses the outline again before a load or reload: an edit sets `Tab::outline_stale`, and `section_source` then parses the current text (`parse_headers`) and finds the row's heading there by its title and the number of earlier headings with that title.

- **Link Navigation**: Uses egui_commonmark's link hook mechanism. Ctrl+Click opens links in new tabs, regular click navigates within the current tab.
  - **Wikilinks (devlog 149)**: `CommonMarkViewer::wikilinks(true)` adds pulldown-cmark's `ENABLE_WIKILINKS` to the renderer's parse (`parse_events`), which `parse_document`'s `Options::all()` already includes. `settle_wikilinks` (renderer `parsers/wikilinks.rs`) shows an embed `![[x]]` that names no image as a link and turns a "wikilink" whose target holds `[` or `]` (`[[1, 2], [3, 4]]`) back into text. A wikilink's destination is `wikilink_destination(target)` = `[[target]]`. `parse_document` registers that as a hook for each wikilink the viewer draws as a link, found by the viewer's own parse (`wikilink_destinations`, only for text holding `[[`), so bracketed prose, `\(…\)` math and image embeds get none. The renderer's auto-linking of registered hooks in prose and inline code skips such a destination, so a target such as `notes` does not link every word "notes". `Tab::resolve_wikilinks` runs before the hook check each frame and resolves only when `content_version` or `FileExplorer::tree_version` changed: `name.md` or `name.markdown` next to the document, then that path from the open folder's root, then a note whose path ends with it among the Explorer's loaded files and the walked notes (`NoteIndex`, case-insensitive, fewest folders down first, the first that still exists). When a document inside the open folder has a note nothing found, `FileExplorer::request_folder_notes` starts one `note-walk` thread (`FolderNotes::walk`: breadth first, the Explorer's rules — `is_markdown_file`, no hidden entries, `MAX_EXPAND_DEPTH` levels — and at most `NOTE_WALK_BUDGET` = 50,000 directory entries; no file watches), unless the root's list exists and is not stale, a walk runs, an Explorer scan is loading the tree, or the root is on GVFS. `poll_note_walk` takes the result in `ui()` and bumps `tree_version`. Refresh and watcher events that add or remove a note or folder under the root (`watched_path_changed`, judged against the list since notify-debouncer-mini reports no event kind) mark the list stale, so the next miss walks again; a walk in flight keeps the reported paths (`PendingNoteWalk::changed`) and `poll_note_walk` judges them against its list when it lands; a root change or Close Folder drops it. `handle_wikilink_click` navigates (`navigate_to_path` + `apply_fragment_navigation` for `#Heading`), returns the path for Ctrl+Click, or reports a note that was not found.

- **Quick open (Ctrl+P, devlog 158)**: `QuickOpenState` on `MarkdownApp`. Opening it (`open_quick_open`, also File → Quick Open…) calls `FileExplorer::request_folder_notes`, so the folder's notes are walked in the background if they are not listed yet. `refresh_quick_open` rebuilds `entries` when the root or `tree_version` changed: `quick_open_entries` puts the recent files that exist (not the current document) before `FileExplorer::note_paths` (the loaded tree's files and the walked notes, sorted, each once), and ranks them with `quick_open_rank` when the query changed: `fuzzy_score`, the best alignment of the query as a subsequence (word starts and runs score, gaps cost up to 10), in the file name before the path, then the shorter name. `render_quick_open` draws a dimmed backdrop and a centred `Area` with the text field and at most `QUICK_OPEN_ROWS` rows, the list sized from the row height up front. While it is open the shortcut block handles only its keys (Esc, Ctrl+P, ↑/↓, Enter, Ctrl+Enter) and returns before the document shortcuts and scroll keys. `apply_quick_open` opens the choice as an Explorer click does: `navigate_active_tab_to`, or `open_in_new_tab` with Ctrl.

- **Search (Ctrl+F)**: Current-document find bar with inline highlights. `SearchState` lives on `MarkdownApp`; per-tab `search_matches: Vec<SearchMatch>` cache match byte ranges. Highlights are painted by the vendored `egui_commonmark` renderer via a new `CommonMarkCache::set_search_ranges` API; the renderer splits `Event::Text` and (non-wrapped) `Event::Code` at range boundaries and applies a background color to the matching segments. Enter/Shift+Enter cycle matches; Esc closes the bar and clears highlights on all tabs. A jump (also a new query or a tab switch) arms `Tab::pending_search_jump`; the renderer measures toward the match (`measure_to_source`) and records its position (`active_search_y`) wherever it lays the match out, measuring passes included. After each frame `resolve_search_jump` scrolls the match about a third of the way down the pane once that position exists, waits while measurement has not reached it, or first scrolls to its measured block (`CommonMarkCache::measured_block_top`) so the viewport slice lays it out. Nothing lays out the whole document (devlog 130). A table records a match's row even when egui_extras skips that row: at the start of its body it sums the row heights and item spacing above the matching row (`table_row_at`, `table_row_top`, with `ParsedTable::row_starts` and `source_range`), and a row that is laid out overwrites the value with its text's own (devlog 135).

- **Markdown strong text**: md-viewer registers the renderer's `STRONG_FONT_FAMILY` (`MarkdownStrong`) during `setup_fonts`, then enables `CommonMarkViewer::use_strong_font_family(true)` so `**strong**` spans can use a real bold face while generic `egui_commonmark` consumers remain opt-in.

- **Inline text beside a tall image (devlog 150)**: egui grows a wrapping row only downward as widgets are added, and a label is laid out in the row's height so far, so the words before an inline image taller than the text sit at the row's top. After `Image::end` the left-to-right path records such a row (`tall_image_row`: ui scope id and row top), and `inline_text_valign` top-aligns the text `emit_text` adds to it (prose, list items, table cells), where the words before the image and links (`Link::end`, always top-aligned: a link has no extra line height) are. `first_line_baseline` keeps the valign of the text's own format, so a bullet follows. Other rows keep `ui.text_valign()` (egui's default, centred): ordinary rows, where it makes no difference, and rows a formula made taller, whose baseline `render_math_with_layout` places for centred text after it.

- **Startup fonts (devlog 100)**: `MarkdownApp::new` installs a base font set (primary sans, its bold, preset mono, egui's bundled faces) via `system_fonts::FontLoader`. `finish_startup_fonts` then checks the active document, tab paths and recent files with `base_covers`. When the base set lacks a character it installs the full set (script, symbol and color-emoji fallbacks) before the first frame; otherwise a `font-fallbacks` thread builds it and `update()` installs it from `pending_full_fonts`, unless the font config changed meanwhile. Runtime family, preset and size changes still go through `setup_fonts`, which builds the full set synchronously.

- **Font picker family list (devlog 109)**: `FontFamilyList` on `MarkdownApp` holds the names the View → Fonts dialog offers. `render_font_settings` calls `request(spawn_font_family_scan)` when the dialog opens, which starts the `font-family-scan` thread (`scan_pickable_font_families`) at most once per run; `update()` collects the result with `poll()`. Nothing scans at startup.

- **Off-screen code blocks (devlog 101)**: `CodeBlock::end` gives a code block that lies wholly outside the clip rect (`code_block_is_offscreen`) a plain layout job and does not cache it; the syntect job is built and cached in `syntax_layouts` the first time the block is painted where it shows. Highlighting only sets colors, so both jobs have the same size and the bootstrap's measurements stay valid.

- **Table cell measurement (devlog 102)**: the column-width optimizer measures cells at many candidate widths. `replay_wrap` answers a cell's row count and last-row width by replaying epaint's line breaking (`line_break`, `RowBreakCandidates`) over the glyphs of the unwrapped galley, which is cached for the frame; it falls back to a full layout for text with a newline, right-to-left text, and labels that start after other content in the row. A change to epaint's line breaking must be mirrored there. A table keeps its measurements across frames in `TableMeasurements` (egui temp data, `table_id.with("_measurements")`): its digest and column widths per content (the cached parse's content hash and the table id) and text style (`table_style_key`), and the row heights for the last reserved and body widths, so a settled table measures nothing while it scrolls (devlog 131). Row heights are reused for column widths within 0.01 pt of those they were measured at (`row_keys_match`; egui_extras hands its stored widths back a float ulp off), and the body takes the reserved heights when both have the same widths, so a new table measures each row once (devlog 142). The table is laid out in a child ui and the cursor advanced by its rect, less one `item_spacing.y` when egui_extras skipped the last row: `heterogeneous_rows` adds that spacing after a skipped last row only (devlog 139). Its parsed rows are kept as well: `CommonMarkCache` holds a `ParsedTable` per table id for the cached event stream (emptied when that stream changes to another text), and a later pass skips the table's events with `nth` instead of copying them into rows. The viewport slice and the measuring passes iterate the shared stream through `SharedEvents`, whose `nth` jumps without cloning; the std adapters clone every event they skip (devlog 134). Cells are measured from width bounds where they settle the answer (devlog 160): `WidthBound` sums `glyph_width` over the characters (+1 % + 1 pt; `None` for a newline, a character outside `shapes_one_glyph_per_char`, or one without a glyph), `max_by_bounds` shapes a cell for a column's desired width or code floor only while its bound beats the widest exact width so far, a table past the height optimizer's 4,096 cells takes the bound itself as the desired width (`bounded_desired_widths`), and `one_line_cell` gives a cell of text and short code whose bounds fit its column one row's height without shaping. The height-aware column widths (`cached_height_aware_widths`) are keyed on content and style, not the column budget, so a painted table keeps a reader's arrangement across sidebar drags (`bound_changed` refits on a real pane change); a table not painted yet fits them again when the budget moved, since measuring passes can lay it out while the pane is still settling at startup (devlog 161).

- **One parse per document (devlog 110)**: `CommonMarkViewerInternal::parsed_events` parses the text (or returns the cached stream for an unchanged text hash) and stores it in `CommonMarkCache` as an `Arc` (`ParsedEvents`), together with its right-to-left block starts. `show()` and `show_scrollable` both take the stream from there, so `ScrollableCache::events` is the same allocation and the two cannot diverge (devlog 027). On the app side, `parse_document` feeds one `pulldown_cmark` pass to `HeaderCollector` (outline) and `LinkCollector` (link hooks); `is_local_markdown_link` rejects a destination without a `.` before classifying it.

- **Progressive measurement (devlog 103)**: with `CommonMarkViewer::progressive_measure(true)` (md-viewer sets it), `show_scrollable`'s first frame measures only until two screens are covered and 8 ms have passed, records `ScrollableCache::measure_frontier`, and reports an extent extrapolated by source length. Later frames paint the viewport slice, capped at the frontier, catch up synchronously when the viewport comes within a screen of it, and measure 4 ms more per frame in an invisible child (`measure_from_frontier`) until the stream ends. The child resumes on the bootstrap's own cursor row (`row_top`, `min_rect_bottom`) with the first-block flag cleared, so the final split points, extent and heading positions equal a one-frame bootstrap. Measuring always happens in invisible children laid out below the window near `MEASURE_ORIGIN_Y`, in chunks of at most `MEASURE_CHUNK`, each at the frontier's content y modulo the chunk so it keeps the pixel phase of one pass from the top, with the frontier's anchor in f64 (devlog 122): a layout at million-point screen coordinates rounds every row. The bootstrap frame measures in such a child (`measure_document`) and then paints the viewport slice like any other frame. A pending offset past the estimate and `force_full_render` take the full measurement. A requested offset never goes past the deepest position, and on a bootstrap frame it is applied on the next frame, because egui turns an offset past its bounds into an overscroll whose velocity outlives a later clamp. A heading jump (outline click, `#fragment`) to a heading not measured yet does not: md-viewer passes the heading's source offset as `measure_to_source`, the renderer measures 32 ms per frame instead of 4 ms until the frontier passes it, and `resolve_header_jump` scrolls once `get_header_position` has it, falling back to the line-ratio estimate if the document is measured past the heading without a position (devlog 115). Find-bar jumps take the same path (devlog 130); md-viewer no longer sets `force_full_render`. Split points lie outside lists, tables, blockquotes and footnote definitions (`in_footnote`, devlog 138), with two exceptions. One is between two items of a top-level list. There the measuring loop opens the next item's row itself (`List::open_next_item_row`), records the row's top as the boundary and stores the list's next number and newline rules in `ScrollableCache::item_resumes`; a slice or resumed measurement that starts there restores them (`restore_item_resume`), so a long list is laid out a few items at a time (devlog 132). A left-to-right top-level item keeps its wrapping flow open (`OpenItem`, a child ui from `new_child`) and `process_event` lays its events out there one at a time (`item_event`); nested items are still laid out whole. Between two of its nested items the loop opens the next row in the flow and records `ScrollableCache::nested_item_resumes` (both levels' numbers, the newline rules, the flow's left edge); a pass that starts there rebuilds the list (`List::resumed_nested`) and reopens the flow (`resume_nested_item`). The top-level boundary is then recorded when the item's flow closes (devlog 151). The other is between two top-level blocks of a top-level blockquote that is no alert, outside list items, definitions and footnotes: such a quote keeps its `egui::Frame` open (`Frame::begin`, `OpenQuote`) and `process_event` lays its events out in the frame one at a time (`quote_event`); a boundary goes into `ScrollableCache::quote_boundaries`, and a pass that starts there reopens the frame (`resume_quote`). The bar is painted per pass (`paint_blockquote_bar`), with no inset where a pass starts or stops inside the quote (devlog 136).

- **Sidebar widths (devlog 148)**: `render_file_explorer` and `render_outline` size their panels through `SidebarSizing`. `sidebar_cap(window, shown)` keeps the document `CONTENT_OPTIMAL_WIDTH` (or 60 % of a window narrower than 1000 pt) and splits the rest between the sidebars drawn (`current_sidebar_cap`: the window from `ctx.content_rect()`, the outline counted only when `outline_shown()`), each at least `SIDEBAR_MIN_WIDTH`. A sidebar is drawn at `min(chosen width, cap)`: `SidebarSizing::size` sets `default_size` to it and the drag range to `SIDEBAR_MIN_WIDTH..=cap`, and `begin` removes the panel's `egui::PanelState` first, because egui draws a panel at the width it remembers and uses `default_size` only without one. While the user resizes (the divider's response at `panel_id.with("__resize")` is dragged or just released, or an AccessKit Increment/Decrement/SetValue targets it) the remembered width stays, and `chosen_after` takes the drawn width as the new chosen width when it differs by more than 0.5 pt; nothing else changes it, so a narrow window never overwrites it. Not `exact_size`: its one-point range gives a one-way resize cursor and an AccessKit node that cannot move. The Explorer's sort row and the outline's Expand/Collapse All row wrap, because egui moves a right panel whose content overflows its capped width into the document.

- **Document scrollbar (devlog 148)**: `show_scrollable` shows the bar only when the document is taller than the pane (`VisibleWhenNeeded`) when the bar takes no width (`ScrollStyle::allocated_width() == 0`, egui's floating default and md-viewer's style), and keeps it `AlwaysVisible` otherwise: a solid bar appearing at the scroll edges would change the column width and re-measure the document (b84b163). The `scrollbar_gutter` (devlog 111) is reserved either way, so the column does not depend on the bar being shown.

- **Keyboard document scrolling**: Plain document scroll keys are handled in `MarkdownApp::update` after mode-specific shortcuts are checked. `KeyboardScrollAction` maps Up/Down to fixed line steps and Page Up/Page Down to viewport-relative page steps through `keyboard_scroll_target`, which clamps against the active tab's `last_content_height`. The chosen target is assigned to the tab's `pending_scroll_offset`, so keyboard scrolling uses the same renderer-owned `ScrollArea` pipeline as outline and search jumps. Arrow keys are reserved for search-result navigation while the find bar is open, and document scrolling ignores Ctrl/Alt/Command-modified keypresses so it does not steal existing shortcuts.

- **Wide table scrolling**: Wide markdown / HTML tables are wrapped in a nested `egui::ScrollArea::horizontal()` so columns wider than the content area can still be reached. Plain vertical wheel stays with the outer document scroller; table horizontal movement uses the bottom scrollbar, native horizontal input, or `Shift+vertical-wheel` (egui turns it into a horizontal delta via `horizontal_scroll_modifier`, which the table's ScrollArea consumes; `tests/shift_wheel_table.rs`) so the cursor crossing a wide table during normal scrolling does not change its horizontal offset.

- **Right-to-left blocks (#108)**: when the cached events are parsed, `rtl_block_starts` records every top-level or blockquote paragraph/heading, list item (judged by its lead text), paragraph after an item's lead (drawn against `rtl_item_text_right` in an RTL item, the column's edge in an LTR one; devlog 137) and table cell whose first strong character is right to left (and that holds no HTML, footnote reference, remote image, nor in a table cell any image; a task checkbox may lead an item, and inline math is allowed, inside links too). The renderer collects such a block's text and links instead of emitting a label per piece, then `render_rtl_block` draws it as one right-aligned, selectable galley and hit-tests clicks against the links' character ranges. An RTL list item reserves no marker slot on the left (`List::start_item(.., rtl)`); `render_rtl_item` puts the marker to the right of the text and indents nested items from the right. Table cells right-align within their column; column order is unchanged (devlogs 091, 092). A task item's checkbox sits between its text and marker (devlog 128). An inline formula reserves its box with U+FFFC placeholder glyphs whose font size sets their width (capped at twice the body size, more glyphs for wider formulas) and whose `line_height` sets the height; `paint_rtl_math` paints a patch of the page background (and a striped table row's stripe over it, `RtlBlock::stripe`, devlog 140) and the formula's texture over them (`inline_math_piece` in the backend; devlog 129). A formula inside a link records its place among the link's text (`RtlMath::in_link`), and `push_link` appends its placeholders there, so the link's character range covers it (devlog 144). A local inline image is reserved and painted the same way, at the size `egui::Image` gives it (`rtl_image_size`, a spinner's square until it loads), and `paint_rtl_image` gives it the click, hover cursor and alt text `Image::end` would (devlog 141). Inside a link it records its place among the link's text like a formula (devlog 155). Formula images are transparent where they have no ink.

- **Math (`$…$`, `$$…$$`)**: `render_math_formula` (renderer backend, `misc.rs`) converts LaTeX to Typst with `mitex::convert_math`, rewrites the few names Typst cannot take (`fix_mitex_names`), compiles `MITEX_PREAMBLE` plus the formula with typst's embedded fonts, and rasterizes it as an alpha mask in the theme's text colour, on a worker pool. The preamble defines the functions MiTeX's `standard.typ` would provide; `every_mitex_command_resolves` renders every command of MiTeX's spec (devlog 124).

- **Global Allocator**: mimalloc for performance

## Key Libraries

| Crate | Purpose |
|-------|---------|
| eframe/egui 0.37 | GUI framework (glow backend for Wayland); text shaping via harfrust |
| epaint 0.37 (vendored) | Text layout; carries the emoji-presentation patch and upstream bidi layout (emilk/egui#8822): mixed-direction lines in visual order (devlog 090) |
| egui_commonmark 0.22 | Markdown rendering with syntax highlighting |
| notify 6.1 + notify-debouncer-mini 0.4 | File watching |
| rfd | Native file dialogs |
| clap | CLI argument parsing |
| regex | Header parsing for outline |

## Rendering Flow

```
update() → check_file_changes() → reload affected tabs
         → request_repaint_after(100ms) if watching
         → Apply theme, zoom settings
         → TopBottomPanel (menu bar + LIVE indicator + file path)
         → TopBottomPanel (error bar, if any)
         → TopBottomPanel (tab bar) → render_tab_bar()
         → SidePanel::left (file explorer) → render_file_explorer()
           → visible_rows() → show_rows → render_tree_row() (rows in view only, devlog 120)
         → SidePanel::right (outline, if show_outline && headers exist) → render_outline()
           → show_rows (active row highlighted, scrolled to when it changes, devlog 145)
         → CentralPanel → render_tab_content()
           → show_scrollable → CommonMarkViewer
           → Tab::update_active_header() (the outline's active heading for the next frame)
           → check_link_hooks() → handle navigation
         → Drag-and-drop overlay
```

Uses `show_viewport` for optimized rendering - egui clips content outside the visible area.

## Custom Tab System

The tab system uses a simple `Vec<Tab>` with an `active_tab` index:
- Tab bar rendered using `ui.selectable_label()` in a horizontal scroll area
- Close button (×) shown on hover or for active tab
- Context menu with "Close" and "Close Others" options
- Middle-click to close tabs
- Ctrl+Click on links opens in a new tab
- Regular click navigates within the current tab
- Each tab maintains independent navigation history (Alt+Left/Right)
- Session restore opens previously open tabs and restores active tab, unless a file, folder or `-` is given on the command line
- Closing the last tab is allowed; `tabs` may be empty, which renders the **welcome page** (issue #28). `render_welcome` (shown from `render_tab_content` when no tab is active) has Open File / Open Folder buttons and a recent-files list. `push_recent`/`record_recent` maintain `recent_files` (deduped, capped at `RECENT_FILES_CAP`, persisted). A fresh launch with no file shows it too — the old built-in sample document was removed.

## File Explorer

Left sidebar showing all markdown files in a hierarchical directory tree:
- Root directory determined by `initial_explorer_root`: a folder given on the command line, even if the folder was closed; else none if the folder was closed (`explorer_closed`); else CLI file's folder → persisted state → first open tab → cwd; `-` takes the persisted state, never its tab's folder (`startup_explorer_root`)
- Can be re-pointed at runtime via File → Open Folder… or a Recent Folders entry (`open_folder` → `FileExplorer::set_root`, recorded by `push_recent_folder`)
- File → Close Folder (`close_folder`) clears the root, tree and pending scan (`FileExplorer::close_root`) and reconciles the directory watches; open documents keep their file watches. With no root, `render_empty_explorer` shows Open Folder… and the Recent Folders list (devlog 125)
- Recursive scanning with 10 level depth limit
- Filters: .md, .markdown, .txt files only
- Skip hidden files (starting with .)
- Only shows directories containing markdown files
- Sorted: directories first, then files, alphabetically
- Toggle visibility with Ctrl+Shift+E
- Click file to open in new tab (or focus if already open)
- Expand/collapse directories with arrow buttons
- Refresh button to rescan directory
- Session persistence for: visibility, root directory, expanded directories
