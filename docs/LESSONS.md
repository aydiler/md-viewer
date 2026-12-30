# Lessons Learned

Reusable fixes and non-obvious solutions discovered during development. Check here before debugging similar issues.

---

## egui_commonmark

### A test that passes here and fails in CI: the fonts, the system, the compiler
**Context:** Three CI jobs failed at once on a commit whose tests all passed locally (PR #436)
**Gotcha:** CI's Ubuntu has hardly any fonts, so letters are wider and the last column of a wide table was out of view; the window check asked for a setting Windows does not have; and `dtolnay/rust-toolchain@stable` had moved to Rust 1.101, whose diagnostics have a line more than the macro crate's `.stderr` files.
**Fix:** Run the tests with CI's fonts: a `fonts.conf` whose only `<dir>` holds DejaVu Sans, its bold and DejaVu Sans Mono, given as `FONTCONFIG_FILE`. Click what is in view at any letter width. Compare the `rustc` version in the last green log before looking for the cause in a change. A test of progressive measurement waits for `measured_source_end` to be `None`, never for a number of frames: a busy runner measures less in each.

### A small panel: what pushes its content out of view
**Context:** A low panel under the document, tried during the redesign
**Gotcha:** `with_layout(right_to_left(Align::TOP))` takes all the height left, and a vertical `ScrollArea` is at least 64 points high. Either one pushed the rest of a low panel below its edge, and the window check found nothing, because what is not drawn has no faults.
**Fix:** Give a button row its size with `allocate_ui_with_layout`, leave the `ScrollArea` out when there is nothing to scroll, and let the check assert that the text is on screen.
**Files:** `src/ui_check/screens.rs`

### Link hooks reset automatically
**Context:** Implementing link navigation
**Gotcha:** Hooks registered with `cache.add_link_hook()` reset to `false` before each `show()` call automatically. No need to manually reset them.
**Files:** `src/main.rs`

### Anchor-only links cause browser errors
**Context:** Links like `#section` passed to browser open `file:///path/#section` and fail
**Fix:** Register hooks for anchor-only links too, but ignore them in navigation handler
```rust
// Register ALL local links including anchors
cache.add_link_hook("#section");
// In navigate_to_link(), skip if path starts with #
```
**Files:** `src/main.rs`

### Code in a pass egui discards still runs: don't latch a position there
**Context:** Devlog 157 — the outline's pinned heading was dropped when a reload anchor moved the view.

**Root cause:** the anchor's move is found inside the scroll area, so it applies on the next pass, and the pass that found it is discarded (`request_discard`). The app's code still ran in that pass: the outline settled its pin at the old offset, and the rerun's new offset unpinned it. A test that updated the outline once per frame, after both passes, never saw that pass.

**Fix:** settle only when no move is pending (`scroll_anchor_moving`). In tests, run per-pass app logic inside the pass closure, as the app does.

### A test that looks a tab up by path must use the tab's own path
**Context:** Devlog 157 — two reload tests passed on Linux and failed on windows-latest, with nothing reloaded.

**Root cause:** `Tab::new` canonicalizes its path, and code that finds a tab by path (`reload_tabs_showing`, as the watcher's events do) compares with that. On Windows the canonical form is `\\?\C:\…`, not the path the test wrote to. Linux's temp dir is canonical already, which hid it.

**Fix:** hand the code `tab.path`, not the path the test built. To see such a failure on Linux, run the tests with `TMPDIR` pointing at a symlink: canonical paths then differ there too.

### Map a held position from the text it was exact on, not through every version since
**Context:** Devlog 157 — a file emptied and then rewritten threw the reader to its last line.

**Root cause:** the reload anchor was mapped through each reload's diff. The empty version had nowhere to put it but the end, and the next diff mapped that guess as if it were the reader's place.

**Fix:** keep the text the anchor was last exact on (`AnchorBase`) and map from it until the anchor lands on an unchanged line again. The same holds for anything carried across versions of a text, such as marks or jump targets: a guess must not become the next mapping's input.

### A scroll move found inside a scroll area applies one pass later: discard the pass
**Context:** the scroll anchor of a live reload (devlog 157).
**Gotcha:** `ScrollArea::begin` fixes the pass's offset before the content closure measures anything, so an offset computed from the new layout can only apply to the next pass, and the pass at the old offset would be shown. `ctx.request_discard(reason)` runs the next pass at once (egui's default `max_passes` is 2) and never shows the first; that pass gets no input events. The next pass can itself be a bootstrap: images first seen in the pass before (in invisible measuring children too) bump `layout_revision`. The renderer's `pending_clamp` is taken only on non-bootstrap passes, so a move must not ride on it; the anchor has its own `pending_move`, and clears a left-over `pending_clamp` when it applies on a bootstrap pass.
**Also:**
- `MeasureStop`'s budget is a minimum ("reach `min_y`, then spend at least this"). To measure toward a target without overrunning, the budget must be a cap: `MeasureStop::to_source`.
- A line diff of Markdown with Myers can pair a deleted paragraph with the next one across the blank lines between them (equal-length edit scripts); patience diff (`similar::Algorithm::Patience`) pairs unique lines first and gets it right.
- An anchor kept by an absolute target fights a reader who scrolls unless the renderer releases it when a pass ends away from where it started.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `src/reload_diff.rs`, `src/main.rs`, `docs/devlog/157-reload-anchor.md`

### A link hook is also an auto-link pattern
**Context:** `[[wikilinks]]` (devlog 149).
**Gotcha:** the renderer links every prose occurrence of a registered hook (`registered_auto_link_ranges`) and inline code equal to one (`registered_exact_auto_link`); that is how a bare `guide.md` mention becomes clickable. Registering a hook for a wikilink target such as `notes` would link every word "notes". Wikilinks therefore carry the destination `[[notes]]` (`wikilink_destination`), which both auto-link paths skip.
**Also:**
- pulldown-cmark 0.13 with `ENABLE_WIKILINKS` pairs the first `[[` with the last `]]`: `[[1, 2], [3, 4]]` is a link to `1, 2], [3, 4`. `settle_wikilinks` turns a target holding `[` or `]` back into text.
- `Options::all()` includes `ENABLE_WIKILINKS`, so the app's own parse had wikilinks before the renderer did. Check what `all()` turns on before assuming two parses agree. Even with the same options they differ: the viewer's `parse_events` also settles wikilinks and rewrites `\(…\)` math. Anything that must match what the viewer draws, such as wikilink hooks, comes from the renderer's parse (`wikilink_destinations`).
- 0.13.0 ends a wikilink's range one byte early (0.13.4 fixed it); the renderer workspace locks 0.13.0, the app 0.13.4.
- `FileExplorer.tree` is lazy: a folder's files are there only after it was expanded, restored or loaded by Expand All. Anything that searches "the open folder" through it misses collapsed folders; wikilinks walk the folder separately (`FolderNotes`).
- notify-debouncer-mini reports every change as `DebouncedEventKind::Any`: a create, a write and a remove look the same. To tell whether a file came or went, compare its existence now with what you listed (`FolderNotes::changed_by`). And the Explorer watches only the root and expanded folders, so nothing is reported from inside a collapsed folder. Reports that arrive while a background walk runs have no list to compare with yet: keep them and judge them when the walk lands (`PendingNoteWalk::changed`), or an agent saving the open note marks every walk stale.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/wikilinks.rs`, `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `src/main.rs`, `docs/devlog/149-wikilinks.md`

### Inline code keeps the body's font size
**Context:** Monospace faces look larger than prose at the same size, so 0.92 em is tempting.
**Problem:** The smaller label's baseline sits 1 pt above the words beside it (#46 again); `tests/inline_alignment.rs` fails.
**Fix:** Keep `.code().size(selected_font_size)`; change the chip around it instead (devlog 237).

### `with_layout` with a centred cross axis takes all the height left
**Context:** A right-to-left row of buttons in a vertical panel.
**Problem:** `ui.with_layout(Layout::right_to_left(Align::Center), ..)` centres the row in the rest of the panel and leaves no room below it.
**Fix:** `ui.allocate_ui_with_layout(vec2(ui.available_width(), row_height), ..)`, or put it inside `ui.horizontal` (devlog 237).

### Line height not exposed by default
**Context:** Wanted to set 1.5x line height for readability
**Problem:** egui_commonmark doesn't expose `line_height` configuration despite egui's `TextFormat.line_height` existing
**Fix:** Fork egui_commonmark and wire up the API
**Files:** `crates/egui_commonmark/`

### TextFormat::simple() ignores line height
**Context:** Setting line height on code blocks
**Problem:** `TextFormat::simple(font_id, color)` doesn't support line height
**Fix:** Create format manually:
```rust
let mut format = egui::TextFormat::simple(font_id, color);
format.line_height = Some(line_height);  // Must set explicitly
```
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs`

### default_width overflows at narrow widths
**Context:** Text was cut off instead of wrapping when window narrowed below 600px
**Problem:** `CommonMarkOptions::max_width()` returned `default_width` even when larger than `available_width`
**Fix:** Cap the width at `available_width`:
```rust
// Before (buggy):
if default_width as f32 > max_width { default_width as f32 }

// After (fixed):
(default_width as f32).min(available_width)
```
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs`

### Line ratio scroll calculation is inaccurate
**Context:** Clicking outline headers scrolled to wrong position
**Problem:** Using `line_number / content_lines * content_height` assumes linear relationship between line count and rendered height, but markdown has variable heights (headers, code blocks, spacing).
**Fix:** Track actual header positions during rendering by adding position tracking to `CommonMarkCache`:
```rust
// In CommonMarkCache - track positions
cache.set_scroll_offset(viewport.min.y);  // Before render
cache.record_header_position(title, y);   // During render
let pos = cache.get_header_position(title); // For scroll
```
**Key insight:** `ui.cursor().top()` inside `show_viewport` is viewport-relative, not content-relative. Add `viewport.min.y` to convert.
**Files:** `crates/egui_commonmark/`, `src/main.rs`

### SVG text requires svg_text feature
**Context:** Shields.io badges rendered as colored rectangles without text
**Problem:** `egui_extras/svg` feature only enables basic SVG rendering. Text in SVGs requires system fonts to be loaded by resvg.
**Fix:** Enable `egui_extras/svg_text` feature which calls `fontdb.load_system_fonts()`:
```toml
# In egui_commonmark Cargo.toml
svg_text = ["egui_extras/svg_text"]

# In app Cargo.toml
egui_commonmark_extended = { features = ["svg", "svg_text", ...] }
```
**Requires:** System fonts like Verdana, Arial (install `ttf-ms-fonts` on Arch)
**Files:** `Cargo.toml`, `crates/egui_commonmark/egui_commonmark/Cargo.toml`

### fontdb takes the generic SVG families from fontconfig without checking they exist
**Context:** #274. SVG text in `sans-serif` disappeared on a machine with Arial installed.
**Root cause:** `fontdb::Database::load_system_fonts` reads fontconfig's preferences and sets the generic families from them. Here they named FreeSans and FreeSerif, neither installed, so `sans-serif` and `serif` resolved to nothing. egui_extras' built-in SVG loader (which handled every `.svg` URI) loads the system fonts but never checks the mapping.
**Fix:** md-viewer's `SvgImageLoader` (`mime_svg_loader.rs`) handles `.svg` paths too and replaces an unloaded generic family with `fc-match`'s answer, or the first installed face.
**Testing:** fontdb honours `FONTCONFIG_FILE`, so a fonts.conf with one font directory reproduces font-dependent SVG behaviour without touching the system. A config whose aliases point at installed fonts is a control, not a reproduction: it has nothing to repair.
**Files:** `crates/egui_commonmark/egui_commonmark/src/mime_svg_loader.rs`, PR #274

### An image loader must pass on what it does not handle, before loading bytes
**Context:** GIF files showed "No such file or directory".
**Root cause:** egui asks for a frame of a GIF or WebP as `file.gif#0`. `SvgImageLoader` is asked first and called `try_load_bytes` on every URI, so the file loader looked for a file of that name, and its error ended the search for a loader.
**Fix:** return `LoadError::NotSupported` for such URIs before loading anything.
**Files:** `crates/egui_commonmark/egui_commonmark/src/mime_svg_loader.rs`

### SVG badges with embedded logos don't render
**Context:** GitHub stars badge shows broken icon, but License MIT badge works
**Problem:** resvg doesn't fully support `<image>` elements with embedded SVG data URIs (nested SVGs)
**Example of failing badge:**
```xml
<!-- GitHub stars badge contains embedded logo -->
<image href="data:image/svg+xml;base64,..." />
```
**What works:** Simple text-only badges (no logos)
**What fails:** Badges with `?logo=` parameter or embedded images
**Workaround:** Use badges without logos, or accept the limitation
```markdown
<!-- Fails (has logo) -->
![](https://img.shields.io/badge/snap-app-blue?logo=snapcraft)

<!-- Works (no logo) -->
![](https://img.shields.io/badge/License-MIT-blue.svg)
```
**Status:** Upstream limitation in resvg - no fix available
**Files:** N/A (external limitation)

### Strong markdown needs a registered bold family for visible weight
**Context:** Issue #39 reported that `**bold**` rendered with no visible bold difference.
**Problem:** The renderer already called `RichText::strong()`, but egui can still lay the text out with the same regular font face. For md-viewer, visible bold requires selecting a distinct font family backed by a bold face.
**Fix:** Keep `RichText::strong()` for the semantic hint, add an opt-in `use_strong_font_family` option, register `STRONG_FONT_FAMILY` (`MarkdownStrong`) in `setup_fonts`, and enable the option only in md-viewer's viewer builder:
```rust
CommonMarkViewer::new()
    .use_strong_font_family(true)
    .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
```
**Gotchas:** Default must stay `false` for generic library consumers that did not register `MarkdownStrong`. Strong inline code must skip the strong family override so `**`code`**` keeps the monospace code font.
**Files:** `src/main.rs`, `crates/egui_commonmark/egui_commonmark/src/lib.rs`, `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs`

---

### A font family built by copying a chain misses faces added later
**Context:** `**Bold 💻**` drew a missing-glyph box (devlog 234).
**Problem:** `install_strong_font_family` builds `MarkdownStrong` from a copy of the `Proportional` chain; the bundled fallbacks (color emoji, Noto Emoji, UI symbols) are appended to `Proportional` and `Monospace` afterwards, so the copy never had them. Nothing failed: egui just found no face for the character.
**Fix:** Every bundled fallback goes into `fallback_families()` (`Proportional`, `Monospace`, the strong family). A new family derived from another chain belongs in that list; `strong_family_gets_the_bundled_fallbacks` checks the strong one holds every face of the regular chain.
**Files:** `src/system_fonts.rs`

---

### A painted size cached per URI is wrong once one picture has two sizes
**Context:** Devlog 235. An HTML table with the same picture at `width="300"` and `width="100"` clipped the larger one.
**Problem:** `observe_image_size` kept one size per URI, and table rows reserve their height from it before painting. Each frame the size last painted won, so both rows got it. Two HTML blocks with the same picture looked right (headless and in the app): a block is sized as it paints, and reads the cache only to centre a row.
**Fix:** `Image::size_key`: the URI plus the `width` / `height` an HTML `<img>` asks for. Every reader of `observed_image_size` must build the same key as the painter (`html_image(..).size_key()`), as `Image::new` must resolve the same URI (#124).
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs`, `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`

---

### Emoji shortcode expansion must preserve raw source identity
**Context:** Issue #38 — render recognized GitHub shortcodes such as `:pushpin:` as emoji glyphs.
**Problem:** Replacing shortcodes in the whole Markdown string changes byte offsets and can mutate code, links, image syntax, and heading identity before pulldown-cmark parses them. Replacing text without retaining raw spelling also breaks search ranges and duplicate-heading keys because `:pushpin:` is 9 source bytes while `📌` is 4 UTF-8 bytes.
**Fix:** Expand only eligible `Event::Text` segments inside the renderer. Each scanner segment carries rendered text, raw spelling, and its absolute original source range. Advance the cursor by raw bytes. Keep replacement segments indivisible for painting: any search-range overlap highlights the whole glyph, with Active taking precedence. Feed the rendered glyph to `current_heading_rich_texts`, but feed the raw shortcode to `current_heading_text`. Skip image alt text and code blocks; route `Event::Code` through a separate literal-only highlight path so inline code keeps both source text and search highlights. Destinations, URLs, and malformed/unknown candidates remain literal.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `src/main.rs`, `docs/devlog/045-emoji-shortcodes.md`

---

### Every MiTeX handler the preamble lacks breaks the whole formula
**Context:** #298 and devlog 124. A formula with `\big` (#298), or with any of 124 other commands such as `\pmod` and `\phantom`, showed `unknown variable: <name>` in place of the formula.
**Root cause:** `mitex::convert_math` emits a call for each command (`pmod(b)`). In the MiTeX Typst package the function lives in its `standard.typ` scope; md-viewer compiles with its own `MITEX_PREAMBLE`, so a function it leaves out is an unknown variable.
**Fix:** port the handler from `standard.typ` into the preamble. `every_mitex_command_resolves` renders every command of `mitex_spec_gen::DEFAULT_SPEC`, so a mitex upgrade that adds commands fails it.
**Traps:**
- *The spec argument does not rename anything.* `convert_math(input, Some(spec))` parses with `spec` but takes command names from its built-in spec (mitex 0.2.4, `convert_inner`). A name no `#let` can define (`set` is a Typst keyword; `brace` is a Typst symbol and compiled to a stray `{`) has to be rewritten in the output: `fix_mitex_names`.
- *A name can resolve to the wrong thing.* `\brace` passed every "does it compile" check while drawing the wrong formula. Check the rendering of a command whose name is also a Typst builtin.
- *`stretch` needs an extensible glyph.* New Computer Modern Math stretches `→` but not `⟶`, and a formula-width check cannot tell, because the label sets the width either way. Measure the arrow's own ink.
- *A zero-width box wraps its content.* `box(width: 0pt, $…$)` lays an inline equation out in no room, so it breaks at every relation (a `\vphantom` 279pt tall for one line of 27pt). Give the content a wide box of its own when it may overflow.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs` (`MITEX_PREAMBLE`, `MITEX_NAME_FIXES`, `fix_mitex_names`), `docs/devlog/124-mitex-commands.md`

---

## egui

### CommonMarkCache must persist across frames
**Context:** Markdown rendering was flickering/broken
**Problem:** Recreating `CommonMarkCache` every frame breaks rendering state
**Fix:** Store cache in app struct, only reset on file load (not per-frame)
```rust
struct MarkdownApp {
    cache: CommonMarkCache,  // Persist this!
}
```
**Files:** `src/main.rs`

### Typography multipliers are context-dependent
**Context:** Line height of 1.5 produced different pixel values for body vs code
**Explanation:** Multipliers resolve against the font size of that context:
- Body text (16px): 1.5x = 24px
- Code blocks (14px): 1.3x = 18.2px

**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/typography.rs`

### Font fallback for Unicode support
**Context:** Red triangles appearing for emojis, CJK, and non-Latin scripts
**Problem:** egui's default fonts don't include most Unicode characters
**Fix:** Load system fonts (Noto family) as fallbacks at startup:
```rust
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Load font file
    let font_data = fs::read("/usr/share/fonts/noto/NotoSans-Regular.ttf")?;
    fonts.font_data.insert(
        "NotoSans".to_string(),
        egui::FontData::from_owned(font_data).into(), // .into() for Arc
    );
    // Add as fallback (after default fonts)
    fonts.families.get_mut(&egui::FontFamily::Proportional)
        .unwrap().push("NotoSans".to_string());
    ctx.set_fonts(fonts);
}
```
**Files:** `src/main.rs`

### Windows CJK fallback needs Windows font paths
**Context:** Issue #40 reported Chinese text missing on Windows 11 even though Linux Noto CJK fallback paths existed.
**Problem:** `setup_fonts()` only loads files from paths listed in `SYSTEM_FONT_PATHS`. Linux Noto paths do nothing on Windows, so Windows builds can still miss CJK glyphs.
**Fix:** Add common Windows CJK font files to the same fallback list, keeping the existing loader and no manual config:
```rust
("MicrosoftYaHei", "C:/Windows/Fonts/msyh.ttc"),
("SimSun", "C:/Windows/Fonts/simsun.ttc"),
("DengXian", "C:/Windows/Fonts/Deng.ttf"),
("MicrosoftJhengHei", "C:/Windows/Fonts/msjh.ttc"),
```
**Scope:** This is automatic fallback only. User-configurable font paths are a separate feature because they need UI/persistence/design work.
**Files:** `src/main.rs`

### fontconfig's per-script fallback can be one unusable family
**Context:** While measuring #108, Thai rendered as tofu with Noto Sans Thai installed, and Hebrew prose was set in Liberation Mono.
**Root cause:** fontique 0.11.1's fontconfig backend answered `fallback_families((script, locale))` with a single family per script: `Misc Fixed` (a PCF bitmap font, not loadable) for Thai and `Liberation Mono` for Hebrew. The installer took the first face covering the sample, so Thai got nothing and Hebrew got a monospace face.
**Fix:** `select_script_fallback` (`src/system_fonts.rs`): platform list without monospace faces, then families named after the script (`name_hint`, Sans first, base family before variants), then generic sans-serif, then the platform's monospace answer as a last resort.
**Testing gotcha:** a mutant must not touch a helper the assertion itself calls. Making `face_is_proportional` always true left the "is monospace" assertion green, because the assertion used the same function.
**Files:** `src/system_fonts.rs`, `docs/devlog/087-script-font-fallback.md`

### fontique 0.11.1 panicked when fontconfig had no fonts at all
**Context:** Checking #255 with an empty `fonts.conf` killed md-viewer at startup: `fontique-0.11.1/src/backend/fontconfig.rs:685:61: called Result::unwrap() on an Err value: NoMatch`.
**Root cause:** `Collection::new` unwraps `FcFontSort` for each generic family; an empty font set answers `NoMatch`. md-viewer's own no-fonts fallback never got a chance to run.
**Fix:** fontique 0.12+ skips the generic family instead (bumped to 0.13.0, devlog 114). `catch_unwind` is no workaround here, because release builds abort on panic.
**Testing:** fontconfig reads `FONTCONFIG_FILE` once per process, so a test of font discovery under a different config must run in a child process (re-exec the test binary with `--exact` and require a marker line from the child).
**Files:** `Cargo.toml`, `src/system_fonts.rs` (`startup_fonts_survive_a_fontconfig_with_no_fonts`), `docs/devlog/114-no-system-fonts.md`

### egui 0.33 FontData requires Arc wrapper
**Context:** Compiler error when adding fonts
**Problem:** `fonts.font_data.insert()` expects `Arc<FontData>`, not `FontData`
**Fix:** Add `.into()` to convert:
```rust
egui::FontData::from_owned(font_data).into()
```
**Files:** `src/main.rs`

### Color emojis need the vendored epaint (stock egui renders them blank)
**Superseded by the egui 0.37 upgrade (devlog 089, 2026-11-13):** epaint 0.37 rasterizes CBDT, sbix and COLR glyphs itself (`color_fonts`), so the swash path and `FontData::emoji_only` are gone. What remains vendored is a small patch to font fallback, because stock 0.37 picks a face by a cluster's first char only: emoji-presentation clusters (default emoji, U+FE0F) prefer a face with color glyphs, everything else (U+FE0E, ▶ ⚠ ✔) prefers one without (`crates/epaint/PATCH.md`). The VS15/VS16 history below is the reason the patch exists.
**Context:** Emojis rendered as monochrome outlines despite loading NotoColorEmoji.
**Root cause:** stock epaint rasterizes with ab_glyph, which does not support color font formats (COLR/CPAL, CBDT/CBLC).
**Fix (since 0.3.0):** `crates/epaint` is a vendored epaint 0.33.3, wired in via `[patch.crates-io]`, that rasterizes CBDT bitmap glyphs through swash. It also adds `FontData::emoji_only` so the color face only claims default-emoji characters and leaves UI symbols (▶ ⚠ ✔) to the text fonts. Only CBDT `NotoColorEmoji.ttf` builds work; Fedora's COLRv1 `Noto-COLRv1.ttf` does not.
**Gotcha:** all of this is behind the `color-emoji` cargo feature, because the crates.io build cannot see the patch (next entry).
**Gotcha 2, VS16:** `emoji_only` alone turns `❤️` (U+2764 U+FE0F) white, because U+2764 is not a default emoji. Layout now peeks for U+FE0F and asks only the emoji-only faces, with separate caches; the normal caches are keyed by `char` and checked before the gate, so sharing them makes every bare `❤` color too (devlog 074).
**Gotcha 3, VS15:** U+FE0E is the mirror case: the lookup skips the `emoji_only` faces, again with its own family cache (devlog 084). ZWJ sequences render as their components; U+200D already has zero advance.
**Files:** `crates/epaint/`, `src/system_fonts.rs` (`install_emoji_fonts`)

### A field added by a `[patch]`ed crate breaks the crates.io build
**Superseded by the egui 0.37 upgrade (devlog 089, 2026-11-13):** the `color-emoji` feature and its manifest rewrite are gone; the app calls no API that only the patched epaint has, and the crates.io build gets color emoji from stock epaint. The general lesson stands, and `crates-package-check` still builds against stock epaint.
**Context:** Preparing 0.3.1. The color-emoji code set `FontData::emoji_only`, which exists only in the vendored epaint.
**Problem:** `cargo publish` ignores `[patch.crates-io]` and verifies against the registry's epaint, so the published md-viewer did not compile (`error[E0609]: no field emoji_only on type FontData`). Every other channel builds from the git tree with the patch, so CI, snap, AUR and the release binaries all stayed green. Nothing failed except the one channel nobody builds locally. `scripts/check-fork-publishable.sh` only guards the egui_commonmark fork, which *is* published under its own name; epaint is patched in place and cannot be.
**Fix:** a `color-emoji` feature, on by default in the repo. The release workflow's `publish-crates` job rewrites `default = ["color-emoji"]` to `default = []` before `cargo publish`, and fails if that line is missing. Without the feature, emoji fall back to the bundled monochrome Noto Emoji face.
**General lesson:** anything a patched crate *adds* (a field, a function, a feature) is only reachable from code gated on a feature that the published manifest turns off. Before tagging, run `cargo publish --dry-run -p md-viewer`. It is the only local command that builds what crates.io users get.
**Now automated (devlog 077):** the release dry run's `crates-package-check` job runs that command after `scripts/prepare-crates-manifest.py`, with the egui_commonmark fork (not epaint) patched in via `--config`. The verify build ignores the manifest's `[patch]` but honours a config-level one, which is what lets it build before a bumped fork is on crates.io.
**Files:** `Cargo.toml` (`[features]`), `src/system_fonts.rs`, `.github/workflows/release.yml` (`publish-crates`), `docs/devlog/072-crates-color-emoji-gate.md`

### `Frame::total_margin()` already includes the stroke
**Context:** Devlog 123. Every column of a table that filled its pane shrank by 2 pt on the third painted frame.
**Root cause:** the separator-drag caps used `table_bound - frame.total_margin().sum().x - frame.stroke.width * 2.0`. `total_margin()` is inner margin + stroke + outer margin, so the stroke was subtracted twice, and the bound came out 2 pt smaller than the budget the fitted widths fill. egui_extras clamps its stored widths to `Column::at_most` on every frame, not only during a drag, so caps a little under the widths shrink the table with nobody touching it.
**Fix:** compute a budget once (`framed_table_widths`) and use that same value everywhere the widths are compared against it.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (both table cap sites), `crates/egui_commonmark/egui_commonmark/tests/table_measure_state.rs`, `docs/devlog/123-table-cap-bound.md`

### egui 0.33 Painter API changes
**Context:** Implementing minimap with custom drawing
**Changes:**
- `screen_rect()` deprecated - use `available_rect()` or `content_rect()`
- `rect_stroke()` now requires 4th argument: `StrokeKind` (Inside, Outside, Middle)
```rust
painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Outside);
```
**Files:** `src/main.rs`

### allocate_painter for custom drawing
**Context:** Drawing minimap blocks
**Pattern:** Use `ui.allocate_painter(size, sense)` to get painter and response:
```rust
let (response, painter) = ui.allocate_painter(
    egui::vec2(width, height),
    egui::Sense::click_and_drag(),
);
painter.rect_filled(rect, rounding, color);
```
**Files:** `src/main.rs`

### Every label is part of a selection, a label of blanks too
**Context:** Selected text in Preview lost the first letter of its rows (devlog 275)
**Gotcha:** egui marks each selectable label the selection passes, also one that is only there for room (`ui.label("\n")`): its mark is painted over what was drawn before it in that place. A text painted with `painter().galley(..)` is the opposite: neither marked nor copied.
**Fix:** `Label::new(..).selectable(false)` for room, `LabelSelectionState::label_text_selection` for text painted by hand.
**Files:** `egui_commonmark_backend/src/elements.rs` (`blank`), `misc.rs` (`Link::end_before`)

### Text selection clears when content leaves viewport (BY DESIGN)
**Context:** Implementing scroll-while-selecting feature
**Problem:** Text selection disappears when selected content scrolls out of view
**Root cause:** egui intentionally clears selection in `label_text_selection.rs`:
```rust
if !state.has_reached_primary || !state.has_reached_secondary {
    // We didn't see both cursors this frame - deselect to avoid glitches
    let prev_selection = state.selection.take();
}
```
**Why:** egui validates selection every frame by checking if cursor endpoints were "seen" during rendering. When labels scroll out of view, they aren't rendered, endpoints aren't reached, selection is cleared.
**Workarounds:**
- Accept limitation (selection works if content stays in viewport)
- Disable selection: `ui.style_mut().interaction.selectable_labels = false;`
- Use TextEdit instead of Labels (handles own selection state)
- Implement custom selection tracking (significant effort)
**Files:** `src/main.rs`, `docs/devlog/009-drag-scroll.md`

### Scroll during selection requires post-render state modification
**Superseded by the egui 0.37 upgrade (devlog 089, 2026-11-13):** egui 0.37 keeps `scroll_area::State::offset` private and removed `raw_scroll_delta`; the workaround below was deleted. Measured on Xvfb: wheel during a drag-selection scrolls by the same amount on 0.33 with the workaround and on 0.37 without it, and the selection survives in both.
**Context:** Mouse wheel scroll while selecting text
**Problem:** Setting `scroll_area.vertical_scroll_offset()` BEFORE rendering breaks selection
**Fix:** Modify scroll state AFTER `show_viewport()`:
```rust
let mut scroll_output = scroll_area.show_viewport(ui, |ui, viewport| { ... });

// Apply scroll AFTER rendering
if raw_scroll.abs() > 0.0 {
    scroll_output.state.offset.y = new_offset;
    scroll_output.state.store(ui.ctx(), scroll_output.id);
}
```
**Gotcha:** Avoid `state.store()` at scroll boundaries (offset near 0 or max) - can still break selection
**Files:** `src/main.rs`

### Document-level keyboard shortcuts must not steal mode-specific keys
**Context:** Issue #29 keyboard document scrolling added Up/Down and Page Up/Page Down document movement.
**Problem:** Arrow keys already have a mode-specific meaning in the find bar: Up/Down cycle search matches. A global document-scroll handler that consumes the same keys unconditionally would make focused/mode shortcuts feel broken.
**Fix:** Gate document-level shortcut handling on UI state and modifiers. Let search consume arrows while the find bar is open, and ignore Ctrl/Alt/Command-modified keypresses so existing app and system shortcuts keep priority. Defer the chosen scroll action through `pending_scroll_offset` rather than mutating renderer-owned scroll state directly.
**Files:** `src/main.rs`, `docs/devlog/035-keyboard-scroll-keys.md`

### An unfocused TextEdit collapses its selection; a scrollbar click unfocuses it
**Context:** #258. In Edit mode a click on the editor's scrollbar *track* cleared the selection; dragging the thumb did not.
**Root cause:** the track click is a press outside the TextEdit, so egui moves the focus away, and `TextEdit::show` collapses the cursor range to its primary end on every frame it does not own the IME events. Restoring the focus alone brings back a bare cursor.
**Fix:** `EditorFocus` (`src/main.rs`) saves the selection on every focused frame; when a press in the scrollbar strip takes the focus, it writes the selection back into `TextEditState` and calls `request_focus`.
**Gotchas:** a quick click (press and release in one frame) has no `press_origin()`, so use `latest_pos()`; read focus with `ctx.memory(|m| m.has_focus(id))`, not from the response; on Xvfb, `xdotool key` reaches the app only after `xdotool windowfocus --sync`, otherwise every build looks like it lost focus.
**Also:** a TextEdit scrolls to its cursor only when the cursor moves, so a drag held still past the edge never scrolls. Drive the offset yourself while the response is `dragged()` (`edge_autoscroll_speed`).
**Files:** `src/main.rs`, `docs/devlog/107-edit-selection-scroll.md`

### A floating scrollbar is drawn over the content, so the column must leave room for it
**Context:** devlog 111. In Full Width, code-block backgrounds, table frames and long lines ran under the document's scrollbar.
**Root cause:** egui's floating scrollbar is painted on top of the scroll area's content and takes no layout space (a solid bar does). With no `default_width`, the renderer's column was the whole scroll area.
**Fix:** `show_scrollable` sets `scrollbar_gutter` (`bar_inner_margin + bar_width + bar_outer_margin`, 0 for a solid bar) and `show_measuring` caps the column at `max_rect().right() - gutter`; the width flows into `ContentGeometry`, so slices and progressive measurement agree.
**Three traps on the way, each caught by a measurement rather than by reading:**
- *Centering moves a narrowed column.* The column is centred in the viewport, so narrowing it by 14 px moved it 7 px right instead of freeing the right side. The margin is now the old centred margin, clamped so the column never reaches into the gutter.
- *Inside the column, `max_rect` is already the column.* A table cap of `max_rect().right() - gutter` subtracted the gutter twice and left tables 14 px short. Print `max_rect`, cursor and bound before reasoning about which coordinate space a `Ui` is in.
- *A cap that applies with no gutter changes other callers.* Capping tables at `max_rect` unconditionally changed plain `show()` layouts (`html_table_uses_height_aware_column_widths` went red), so the cap applies only when a gutter is reserved. That failure surfaced only on a `--no-fail-fast` run: a plain `cargo test` stopped at the first failing target.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`floating_scrollbar_reach`, `show_measuring`, both table sites), `crates/egui_commonmark/egui_commonmark/tests/scrollbar_gutter.rs`, `docs/devlog/111-scrollbar-gutter.md`

### A panel sized by the app must forget the width egui remembers
**Context:** Devlog 148 caps the sidebars by the window and gives them their chosen width back when the window widens.
**Problem:** egui draws a panel at `clamp(remembered width, size range)`; `default_size` applies only when the panel's `PanelState` is missing (`Panel::outer_size`). The sidebars' `default_size(self.explorer_width)` therefore only mattered on the first frame. A capped frame stores the capped width, and the panel stayed capped after the window widened.
**Fix:** remove the panel's state before showing it, unless the user is resizing it: `ctx.data_mut(|d| d.remove::<egui::PanelState>(panel_id))` with `panel_id = ui.scope_id().with_salt(egui::IdSalt::new(salt))` (`SidebarSizing::begin`). A test that widens the window after a capped frame catches the panel keeping the capped width.
**Not `exact_size`:** its one-point range makes `Panel::cursor_icon` treat the panel as being at its minimum, so hovering the divider shows a one-way resize cursor, and the AccessKit node gets min = max and no Increment/Decrement.
**Also:** decide "the user resized it" from the divider's response (`panel_id.with("__resize")`: `dragged() || drag_stopped()`) plus AccessKit Increment/Decrement/SetValue requests for that id. Taking any drawn width that differs from the planned one as a choice records egui squeezing the panel into a tiny window.
**Files:** `src/main.rs` (`SidebarSizing`, `sidebar_cap`), `docs/devlog/141-sidebar-space.md`

### A right panel whose content overflows moves into the document
**Context:** Devlog 148, a capped outline narrower than its Expand All / Collapse All row.
**Problem:** after `Frame::show`, egui clamps a panel's rect to the size range's maximum with `set_rect_size`, which keeps the panel's *fixed* side. For a right panel that is the right edge, and an overflowing row has already moved it past the window. The left edge moves right by the overflow, the document starts there and paints over the outline's first columns (fold markers and the start of Expand All vanished at 800 px). A left panel only clips the row at its divider.
**Fix:** rows outside a scroll area in a panel that can be narrower than them use `ui.horizontal_wrapped`.
**Files:** `src/main.rs` (`render_outline`, `render_file_explorer`), `docs/devlog/141-sidebar-space.md`

### Resize handle and scrollbar overlap causes jitter
**Context:** Resizing outline panel caused mouse jitter when near content scrollbar
**Problem:** The SidePanel resize handle sensing area overlaps with the adjacent ScrollArea scrollbar, causing rapid switching between resize and scroll modes.
**Original fix (no longer what the code does):** shrink the grab radius to 2.0 and add a 3 px right margin. Reduced radius alone was not enough; the margin provided physical separation without a visible gap.

**Superseded by #79 (`616989e`), which inverted the strategy.** Sidebars became freely resizable with full labels, and the geometry is now a *large* grab radius plus named gutters wider than it:

```rust
const SIDEBAR_RESIZE_GRAB_RADIUS: f32 = 8.0;   // was 2.0; egui's default is ~5.0
const EXPLORER_RIGHT_RESIZE_GUTTER: i8 = 12;   // explorer's right edge
const CONTENT_RIGHT_RESIZE_GUTTER: i8 = 10;    // document's right edge
```

Current geometry at each boundary — both gutters exceed the grab radius:

| boundary | adjacent margins | grab radius |
|---|---|---|
| explorer ↔ document | explorer right **12**, document left 8 | 8.0 |
| document ↔ outline | document right **10**, outline left 8 | 8.0 |

**Do not "restore" the 2.0 radius from the old entry.** It would make the divider hard to grab, which is what #79 widened it to fix. If the jitter returns (see #139), the lever is the gutter-to-radius ratio at the specific boundary, not the radius alone — and note the asymmetry: #139 reports the *left* boundary reproducing more readily even though it has the *wider* gutter, which a pure ratio model does not explain.

**Files:** `src/main.rs` (the three constants above), issue #139

### `scroll_to_rect` while a scroll animation runs overshoots (egui 0.37)
**Context:** Devlog 145. The outline brought its active row into view with `ui.scroll_to_rect` from inside `show_rows`. On a document with 16,654 headings, where the active heading changed on consecutive frames while measurement caught up, the outline ended about 3,900 rows past the row.
**Cause:** `ScrollArea::begin` lays out the content at the stored offset and only then advances a running scroll animation (`offset_target`). `Prepared::end` computes the scroll-to delta from that layout but adds it to the advanced offset, so a target issued while an earlier one still animates counts the earlier step a second time. Repeating one target every frame converges; a target that moves every frame drifts further each time.
**Fix:** set the offset with `ScrollArea::vertical_scroll_offset`, which `begin` applies before laying out. Compute it from the stored state (`State::load(ctx, ui.make_persistent_id(IdSalt::new(salt)))`) and the row geometry (`outline_reveal_offset`). On frames without a reveal, pass the stored offset back: that changes nothing and keeps the builder chain unconditional.
**Files:** `src/main.rs` (`render_outline`, `outline_reveal_offset`), `docs/devlog/138-outline-follow.md`

### Content that shrinks under the view slides every row (egui ScrollArea)
**Context:** Devlog 145. With the outline scrolled to its end, collapsing a heading made every row slide down, so the clicked row moved under the pointer.
**Cause:** after the rows below a collapsed heading disappear, the content ends above offset + view height; egui clamps the offset to the new end, which moves everything that was in view.
**Fix:** keep the content reaching the bottom of the view: after a collapse, `show_rows` gets blank rows past the last real one (`OutlineHold`, `outline_hold_padding`), as many as the current offset needs and never more than the frame before, so they cannot grow while scrolling down and are used up while scrolling back up. Slice the real rows with the range clamped to their count. A toggle that moves a highlighted row must not trigger a scroll-into-view either (`outline_toggled`).
**Files:** `src/main.rs` (`render_outline`, `outline_hold_padding`), `docs/devlog/138-outline-follow.md`

---

## Custom Tab System

### Avoid iterating and mutating tabs simultaneously
**Context:** Rendering tab bar while handling close actions
**Problem:** Can't mutate `self.tabs` while iterating over it in a closure
**Fix:** Collect tab info (title, active state) before iterating, then process actions after:
```rust
// Collect data first
let tab_info: Vec<(String, bool)> = self.tabs.iter()
    .enumerate()
    .map(|(idx, tab)| (tab.title(), idx == self.active_tab))
    .collect();

// Then iterate over collected data
for (idx, (title, is_active)) in tab_info.iter().enumerate() {
    // Render without borrowing self.tabs
}

// Handle mutations after the loop
if let Some(idx) = tab_to_close {
    self.close_tab(idx);
}
```
**Files:** `src/main.rs`

### ui.close() replaces ui.close_menu()
**Context:** Closing context menus in egui 0.33
**Problem:** `ui.close_menu()` is deprecated
**Fix:** Use `ui.close()` instead
**Files:** `src/main.rs`

### Outline offsets describe the loaded text, not the edited one
**Context:** Copy Section as Markdown (devlog 146) slices `Tab::content` with the outline's byte offsets.
**Gotcha:** In Edit mode the `TextEdit` edits `tab.content` in place, but `outline_headers` (`source_start`, `section`) is parsed only by `Tab::new` and `apply_loaded_content`. Neither an edit, nor leaving Edit mode, nor Ctrl+S parses it again; after a save only the watcher's reload does, and not under `--no-watch`. Offsets from the outline can then point into the middle of other text, or past a char boundary, where slicing panics.
**Fix:** The editor sets `Tab::outline_stale` when its response reports `changed()`; a load or reload clears it. Code that applies outline offsets to `content` checks it, as `Tab::section_source` does (it parses the current text again on the click). Outline clicks still use the stale `source_start` keys after an unsaved edit.
**Files:** `src/main.rs`

---

## notify / File Watching

### notify-debouncer-mini 0.4 requires notify 6.x
**Context:** Dependency resolution failed
**Problem:** Version mismatch between notify crate versions
**Fix:** Pin `notify = "6.1"` when using `notify-debouncer-mini = "0.4"`
**Files:** `Cargo.toml`

### File watcher can fail silently
**Context:** Live reload stopped working after system sleep
**Fix:** Implement auto-recovery with retry limit:
```rust
// Auto-recover up to 3 times on watcher failure
if watcher_error && recovery_count < 3 {
    self.setup_watcher();
    recovery_count += 1;
}
```
**Files:** `src/main.rs`

### Recursive watch of the explorer root froze startup (~6s) proportional to tree size
**Context:** Launching md-viewer hung ~6s before the first frame whenever the file explorer root was a large tree. With `explorer_root = /home/ahmet` (454,709 dirs), KDE DrKonqi recorded an "application-not-responding" marker at the exact launch time.
**Root cause:** `start_watching()` registered the explorer root with `notify::RecursiveMode::Recursive`. notify's inotify backend implements recursive watching by **walking the entire subtree and issuing one `inotify_add_watch` per directory, synchronously on the calling thread**. `start_watching()` runs inside `MarkdownApp::new()` *before* the eframe event loop, so the walk blocked the first paint. A cache-warm walk of `/home/ahmet` alone measured 6.11s; the watch also consumed ~87% of `max_user_watches` (524,288). The document being opened was irrelevant — any file triggered it.
**Two things to keep separate:** the explorer *scan* (`scan_directory_shallow`) is already lazy/one-level and fine; only the *watch* recursed everything.
**Fix:** Watch the root **plus each currently-expanded directory, non-recursively** — mirroring the lazy tree. A non-recursive inotify watch on dir `D` reports create/delete/modify of `D`'s direct entries, which is exactly what's visible. Keep watches in sync on expand/collapse via a new `reconcile_explorer_watches()` (incremental add/remove diff, same pattern as `update_watched_paths`), called after `toggle_expanded`/`expand_all`/`collapse_all`.
**Why nothing breaks:** open-tab reload uses individual per-tab watches (independent of the root watch); the `path.starts_with(root)` tree-refresh trigger still fires for all visible dirs. Bonus: eliminates spurious whole-tree refreshes from invisible deep changes.
**Result (Xvfb, isolated `XDG_DATA_HOME`):** time-to-window 6s → 0.11s; inotify watches ~455,000 → ~10 (root + tab + expanded dirs).
**General lesson:** `notify`'s `RecursiveMode::Recursive` is O(directories) synchronous work at `watch()` time — never call it on an arbitrarily large/user-chosen root on a UI-blocking path. Watch only what's visible, or watch off-thread *and* bound the set.
**Files:** `src/main.rs` (`start_watching`, `reconcile_explorer_watches`, `watched_explorer_dirs`), `docs/devlog/041-explorer-watch-nonrecursive.md`

**The same mistake came back through Expand All (#287).** It read and watched every folder under the root on the UI thread, and the expanded set was saved, so each start rebuilt it: 21,506 watches, a 115 s freeze, then a full core while idle. #288 bounds Expand All and the restore to 256 folders and scans in the background. **A budget needs an order:** spent depth first, one deep subfolder took all 256 and left its siblings closed, and a saved list cut by depth and name alone kept folders of a root opened earlier instead of the current one. Spend it level by level, current root first (devlog 118). **And count what costs:** folders bound reads and watches, but the Explorer lays out every listed row each frame. Level by level, 256 folders listed 6,400 rows on a wide tree and took 72 % of a core during pointer motion (22 % unexpanded), so Expand All also stops at 2,048 rows. That difference only showed in an optimized build against an unexpanded control; the debug build saturated either way. Since devlog 120 the Explorer draws only the rows in view, which took the restored 6,400-row case from 73 % to 18 %.

---

## Path Resolution

### Relative links need canonicalize()
**Context:** Links like `../other/file.md` weren't resolving
**Fix:** Use `canonicalize()` to resolve `../` in paths:
```rust
let target_path = current_dir.join(path_part);
let target_path = target_path.canonicalize()?;  // Resolves ../
```
**Files:** `src/main.rs`

### `env!("CARGO_MANIFEST_DIR")` in a runtime path is the build machine's path
**Context:** #204 bundled a monochrome emoji font and loaded it with `std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/NotoEmoji-Regular.ttf"))`.
**Problem:** `env!` is expanded at compile time, so the string is wherever the checkout sat during the build: a CI runner directory for the snap, the tarball and `md-viewer-bin`, and a cargo-registry directory for `cargo install`. On every user's machine the read failed, and the only symptom was a `warn!`. It passed every local test because the path exists on the machine that built it.
**Fix:** embed the asset with `include_bytes!("../assets/…")` and load it with `FontData::from_static`. Confirm the asset is in `cargo package --list`, or crates.io builds fail to compile. Embedding a font makes the binary a redistributor, so its license text goes into `THIRD_PARTY_NOTICES` (which ships in every channel), not only next to the asset.
**Testing:** a test that reads the asset passes on the build machine whether the code is right or wrong. Prove the guard by mutating the loader to read a path that does not exist (what users see) and watching the test go red.
**Files:** `src/system_fonts.rs` (`EMOJI_FONT_BYTES`, `install_emoji_fonts`), `docs/devlog/070-emoji-font-loading.md`

---

## Vendoring Dependencies

### Prefer in-repo vendoring over git dependencies
**Context:** Forking egui_commonmark for typography
**Decision:** Vendor in `crates/egui_commonmark/` rather than git dependency
**Why:**
- Easier to modify and debug
- No network dependency for builds
- Clear diff of changes vs upstream
- Simpler rebasing when upstream updates

**Files:** `Cargo.toml`, `crates/`

---

## Typography Research

### WCAG 2.1 SC 1.4.12 line height requirement
**Context:** Accessibility compliance
**Standard:** Must support 1.5x line height minimum
**Source:** Rello et al. (CHI 2016) eye-tracking study confirmed 1.5x optimal

### Optimal line length is 55-75 CPL
**Context:** Setting max content width
**Finding:** ~600px max width for 16px body text
**Source:** Dyson & Haselgrove (2001)

### Off-white reduces eye strain
**Context:** Background color selection
**Fix:** Use `#F8F8F8` instead of pure white (anti-halation)
**Source:** Material Design guidelines

---

## Git Worktrees

### Branch protection via Claude Code hook
**Context:** Preventing accidental edits to main
**Solution:** Hook in `.claude/hooks/` that blocks edits on main branch
**Files:** `.claude/hooks/`

### Bare repo structure for worktrees
**Context:** Managing multiple feature branches
**Structure:**
```
~/markdown-viewer/
├── .bare/           # Git database
└── worktrees/
    ├── main/        # Main branch
    └── feature-x/   # Feature branches
```
**Benefit:** Each worktree is fully isolated with own working directory

### Sharing one `CARGO_TARGET_DIR` between worktrees can skip the rebuild
**Context:** Reviewing #288, the PR worktree was built into `worktrees/main/target` to reuse the dependencies. Its "build" finished in 0.6 s with no `Compiling md-viewer` line, and the binary copied out as the PR build was main's.
**Root cause:** cargo records dep-info paths relative to the package, so after building main it checked the PR worktree's `src/main.rs` against the same fingerprint by mtime. The worktree had been checked out before main's build, so its sources looked older and nothing was rebuilt. Its test run passed too, with main's test list.
**Fix:** `touch src/main.rs` in the worktree before every build into the shared directory, and check the binary for a string only that branch has (`strings mdv-pr | grep -c '<new message>'`). A separate target directory avoids it at the cost of a full dependency build.
**The renderer crates are skipped the same way.** Reviewing #298 (a renderer-only change), main's control binary already carried the PR's preamble, so main seemed to render `\big`: the renderer backend had been compiled from the PR worktree and was not rebuilt for main. Touch the renderer sources you changed too (`crates/egui_commonmark/egui_commonmark_backend/src/misc.rs`), and check both binaries: the branch string present in one and absent from the control.
**Files:** N/A (build discipline), `docs/devlog/118-explorer-expand-order.md`

---

## egui MCP / Virtual Display Testing

### Keys sent right after a click can be lost
**Context:** The typing guard failed on a busy machine with "no save held the typed text" (devlog 243)
**Gotcha:** Keys that reach the app in the same frame as the click that focuses a text field are dropped, and one frame can take seconds (a 3 MB editor's first one under load). A fixed `sleep` after the click is not enough.
**Fix:** Type a letter, wait until a save holds it, undo it, then start the test (`editor_ready`).
**Files:** `scripts/typing-regression.sh`

### Wayland systems ignore DISPLAY env var
**Context:** Testing egui apps on virtual X11 display (Xvfb)
**Problem:** Setting `DISPLAY=:99` doesn't work on Wayland systems - app still opens on real screen
**Root cause:** egui/winit defaults to Wayland when available, ignoring DISPLAY
**Solution:** Use `egui_launch` MCP tool which auto-detects this and forces X11 mode:
```
egui_launch({
  applicationPath: "./target/debug/app",
  env: { "DISPLAY": ":99" }  // Tool auto-adds WINIT_UNIX_BACKEND=x11
})
```
**Manual workaround:**
```bash
DISPLAY=:99 WINIT_UNIX_BACKEND=x11 WAYLAND_DISPLAY= ./app
```
**Files:** `~/.claude/CLAUDE.md`, `~/egui-mcp/`

### Inline code in headers renders incorrectly
**Context:** Headers like `### Title (`code`)` rendered garbled text
**Problem:** Each text fragment in a heading was getting its own `allocate_ui_at_rect()` call to force left alignment, causing each fragment to reset to x=0 instead of flowing inline.
**Fix:** Accumulate all heading RichText fragments, render once at end:
```rust
// Add field to accumulate fragments
current_heading_rich_texts: Vec<egui::RichText>,

// In event_text (heading case) - accumulate, don't render
self.current_heading_rich_texts.push(rich_text);

// In end_tag(Heading) - render all at once
let rich_texts = std::mem::take(&mut self.current_heading_rich_texts);
ui.allocate_ui_at_rect(heading_rect, |ui| {
    for rt in rich_texts {
        ui.label(rt);
    }
});
```
**Key insight:** Single `allocate_ui_at_rect` for left alignment + multiple labels inside for inline flow.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`

### High CPU on virtual displays (Xvfb)
**Context:** E2E testing on Xvfb uses 500%+ CPU
**Problem:** Virtual displays lack vsync, so egui renders at unlimited FPS
**Root cause:**
1. `ctx.request_repaint()` (without delay) triggers unlimited repaints
2. Even with `request_repaint_after()`, the rendering loop runs continuously because Xvfb doesn't block on vsync
**Fix:** Detect virtual display and add explicit sleep:
```rust
// In struct
is_virtual_display: bool,

// In constructor
let is_virtual_display = std::env::var("DISPLAY")
    .map(|d| d != ":0" && d != ":0.0" && !d.is_empty())
    .unwrap_or(false);

// In update()
if self.is_virtual_display {
    std::thread::sleep(Duration::from_millis(16)); // ~60 FPS cap
}

// For MCP polling, use delay:
ctx.request_repaint_after(Duration::from_millis(50)); // NOT request_repaint()
```
**Result:** CPU drops from 500%+ to ~220%
**Files:** `src/main.rs`

### The egui MCP bridge does not build against egui 0.37
**Context:** Devlog 100 wanted to type into the find bar via `egui_type` after enabling the `mcp` feature.
**Problem:** `egui-mcp-bridge` (path dependency, commented out in `Cargo.toml`) is built against an older egui. With the feature on, every `register_widget` call fails with `expected egui::response::Response, found egui::Response`.
**Workaround:** drive the behaviour without input. For "text that appears after startup renders", rewrite the open file and let live reload show the new text, then screenshot with `import -window` on Xvfb. Revert `Cargo.toml` and `Cargo.lock` after trying the feature.
**Files:** `Cargo.toml`, `docs/devlog/100-lazy-fallback-fonts.md`

### "Connection reset by peer" during egui_launch
**Context:** Bridge logs errors during MCP connection polling
**Problem:** `egui_launch` polls every 200ms to check if bridge is ready, connecting then disconnecting
**Explanation:** This is normal behavior during startup - not an actual error
**Note:** The error can be ignored; it's just polling to detect when the app is ready
**Files:** `~/egui-mcp/crates/egui-mcp-bridge/src/server.rs`

### A modifier shortcut sent by `xdotool` is lost when the whole chord lands in one frame
**Context:** Measuring #287's freeze with a responsiveness probe: click Expand All, press Ctrl+D, time until the theme flips.
**Problem:** the probe never fired, on the fixed build as well. md-viewer's shortcuts check `i.modifiers.ctrl && i.key_pressed(Key::D)`, and `i.modifiers` is the state *after* all of the frame's events. `xdotool key ctrl+d` presses and releases within a few milliseconds, so on an idle window (one frame per 100 ms) Ctrl is often already up when the frame reads it. On a frozen window every queued event lands in the same frame, so the chord can never register: the probe fails on exactly the build it is there to measure.
**Fix:** hold the modifier: `xdotool keydown ctrl; xdotool key --delay 100 d`, wait for the response, then `xdotool keyup ctrl`. Ctrl+Q worked with the fast form by luck of timing, which is what made the failure look like a broken shortcut.
**Files:** N/A (test harness), `docs/devlog/118-explorer-expand-order.md`

### An Xvfb test instance opens its file dialog on the real desktop
**Context:** Devlog 148, toggling the outline on Xvfb with `xdotool keydown ctrl keydown shift key o …` under a load average of 23.
**Problem:** one chord arrived as Ctrl+O (the modifier race above). md-viewer's file picker goes through the XDG desktop portal on the session bus, and the test instance had the desktop's `DBUS_SESSION_BUS_ADDRESS`, so the portal showed the dialog on the real desktop. The instance blocked in `pick_file` and stopped repainting, which looked like a hang. `busctl --user tree org.freedesktop.portal.Desktop` listed the open `rfd_…` request; `Request.Close` from another client is refused, and stopping the instance closed it.
**Fix:** start test instances without the session bus, e.g. `DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent`. The portal probe then fails and the picker falls back to Tk on the virtual display. Set it to a bus that does not exist; do not unset it: without the variable, zbus (the probe) connects to `$XDG_RUNTIME_DIR/bus`, the real bus, and the dialog goes to the real desktop again (devlog 181). In `env`, the `-u` options come before the assignment. Prefer menu clicks to modifier chords where either works.
**Files:** N/A (test harness), `docs/devlog/141-sidebar-space.md`

---

## Distribution / CI / Packaging

### GitHub Actions blocks `secrets.*` AND `env.*` in job-level `if:`
**Context:** Wiring an optional `publish-aur` job gated on `AUR_SSH_PRIVATE_KEY` being set
**Problem:** `if: ${{ secrets.AUR_SSH_PRIVATE_KEY != '' }}` caused the whole workflow file to fail validation (no jobs run, "workflow file issue" with 0s duration). Switching to `if: ${{ env.AUR_SSH_KEY != '' }}` also fails — only `github`, `needs`, `vars`, and `inputs` contexts are allowed in job-level `if:`.
**Fix:** Gate at step level instead. First step always succeeds, reads the secret, writes `proceed=true|false` to `$GITHUB_OUTPUT`. Every subsequent step has `if: steps.check.outputs.proceed == 'true'`. The job shows green with a notice when the secret is unset.
```yaml
- name: Check secret
  id: check
  env:
    AUR_SSH_KEY: ${{ secrets.AUR_SSH_PRIVATE_KEY }}
  run: |
    if [ -z "$AUR_SSH_KEY" ]; then
      echo "proceed=false" >> "$GITHUB_OUTPUT"
    else
      echo "proceed=true" >> "$GITHUB_OUTPUT"
    fi
- uses: actions/checkout@v4
  if: steps.check.outputs.proceed == 'true'
```
**Files:** `.github/workflows/release.yml`

### A probe that can never pass is worse than no probe
*Part of the family indexed under "Before trusting a check, ask which way it cannot fail".*
**Context:** #135 added a crates.io token pre-flight to catch the dead credential that had left the registry four versions behind. #151 moved it into its own job so one bad token would not cost four channels. Both changes were right about the *structure* and wrong about the *check*.
**The check could never succeed.** It called `GET /api/v1/me` with the token in an `Authorization` header. That endpoint is session-only — crates.io answers **any** API token with:
```
403 {"errors":[{"detail":"this action can only be performed on the crates.io website"}]}
```
So a perfectly valid token failed the gate, `publish-crates` was skipped, and the pipeline manufactured exactly the silent crates.io gap the job existed to prevent.
**Why it survived two PRs and a code review:** the token really was dead when the check landed, so its failure looked like a success — the probe reported what the author expected, for the wrong reason. It was never once exercised against a working token, which is the only run that could have distinguished the two.
**The cost was not theoretical.** It rejected two freshly minted tokens on the maintainer's behalf and reported them as "rejected by crates.io", sending him to mint a replacement that was then rejected the same way. A separate ad-hoc `curl` compounded it: crates.io returns `403` to a generic `curl/8.x` User-Agent even on public endpoints, so the same status code had two unrelated causes in the same investigation.
**crates.io has no read-only endpoint that authenticates with an API token.** There is nothing to probe. The gate is now a shape check (`^cio[A-Za-z0-9]{32}$`), which still catches the two failure modes that actually occur — an unset secret and a paste that lost characters — in a second, before anything is built. A genuinely revoked token fails in `publish-crates`, which since #151 gates nothing else.
**General lesson, and it generalizes past credentials:** a check whose passing condition has never been observed is not a check. Before trusting a new guard, make it succeed once on input known to be good — the same discipline as "never trust a test that has not been observed red", in the other direction. Both halves are needed: a guard must be seen to pass on the good case *and* fail on the bad one. This one was only ever seen to fail.
**Files:** `.github/workflows/release.yml` (`check-crates-token`), `~/.local/bin/mdv-set-crates-token`, PRs #135 / #151

### A fail-fast check belongs in its own job, not in a gate everything needs
**Context:** crates.io publishing had been silently broken since 2026-07-23 — `md-viewer` stuck at 0.1.15 — because the token expired and `publish-crates` runs last, after the snap, both AUR packages and the GitHub Release have already published. The release *looked* delivered. #135 added a one-second `GET /api/v1/me` pre-flight so a dead token fails immediately instead of twenty minutes in.

**The mistake:** the check went into `validate`, which every other job declares in `needs`. So an expired token stopped being a crates.io problem and became a **total** release outage — no snap, no AUR, no GitHub Release, no binaries. The fix for a silent partial failure created a loud complete one.

It surfaced the same day: the token really was expired, so `v0.2.0` could not be tagged at all.

**The rule:** placing a check where it fails fast and placing it where it fails *narrowly* are different decisions, and CI's `needs` graph couples them. Before adding a validation step, ask what depends on the job it lands in. A check for channel X belongs in its own job that only X's publish step needs:

```yaml
check-crates-token:
  needs: —                                   # gates nothing by itself
publish-crates:
  needs: [validate, build, check-crates-token]
publish-snap:
  needs: [validate, build]                   # unaffected
```

The fast-fail benefit is fully preserved — it still fails in a second, and the run still goes red under an obvious name — while one dead credential costs one channel instead of four.

**Corollary for `validate`:** it should only hold checks whose failure genuinely invalidates *every* channel. Today that is the tag/`Cargo.toml`/snapcraft version comparison and the vendored-fork publishability check; both are true release-wide contracts.

**Files:** `.github/workflows/release.yml`, PRs #135 and #151

### Docker bind-mount `chown` breaks host runner ownership
**Context:** Regenerating `.SRCINFO` inside a containerized `archlinux/archlinux:base-devel` because `makepkg` refuses to run as root
**Problem:** After `docker run --rm -v "$PWD/aur-repo:/pkg" ... bash -c 'useradd -m builder && chown -R builder /pkg && sudo -u builder makepkg --printsrcinfo'`, the next host step failed with `error: could not lock config file .git/config: Permission denied`. The container's `chown -R builder` propagates through the bind mount, so the host runner can no longer write inside `aur-repo`.
**Fix:** Restore ownership to the runner immediately after the container exits:
```yaml
- name: Restore aur-repo ownership to runner
  run: sudo chown -R "$(id -u):$(id -g)" aur-repo
```
**Files:** `.github/workflows/release.yml`

### GitHub macos-13 (Intel) runners have multi-minute queue waits
**Context:** Cross-platform release matrix including `macos-13` for Intel Mac users
**Problem:** v0.1.3 release run sat queued 24+ minutes for an Intel Mac runner while linux/macos-arm64/windows finished. The free macOS-13 runner pool is heavily contended.
**Fix:** Drop Intel Mac from the matrix. Modern Macs are all Apple Silicon — `aarch64-apple-darwin` covers the bulk. Direct Intel Mac users to `cargo install`.
**Files:** `.github/workflows/release.yml`

### Vendored forks must publish to crates.io with feature parity, under renamed identifiers
**Context:** Restoring crates.io auto-publish after it was removed in PR #11.
**Problem:** `cargo publish` ignores `[patch.crates-io]` during its verify step (resolves deps against the registry directly). If the registry version of a patched crate lacks a feature the consumer asks for, publish fails:
```
package `md-viewer` depends on `egui_commonmark_extended` with feature `math`
but `egui_commonmark_extended` does not have that feature
```
**Fix:** Publish the vendored fork under renamed identifiers (`*_extended` suffix here) so they don't conflict with upstream `lampsitter/egui_commonmark`, and *keep registry feature parity*. When you add a feature to the local fork, bump the fork's workspace version and publish the new version *before* tagging md-viewer — otherwise md-viewer's publish-verify will fail against the older registry version.
**Operational details (see `scripts/publish-crates.sh` + `publish-crates` job in `release.yml`):**
- Publish order: backend → macros → extended → md-viewer.
- Sparse-index settle delay (45 s) between publishes — otherwise dependents fail to resolve the new version.
- "Already uploaded" treated as success → idempotent on re-tags.
- `[patch.crates-io]` stays in root `Cargo.toml`. It's neutral for publish (ignored) and keeps local dev fast when iterating between fork bumps.
- Pitfall: git URLs are NOT a workaround — `cargo publish` rejects any dep not on crates.io.
**Files:** `Cargo.toml`, `crates/egui_commonmark/Cargo.toml`, `.github/workflows/release.yml`, `scripts/publish-crates.sh`, `PUBLISHING.md`

### Flathub linter rejects `--filesystem=home:ro` (exception pattern)
**Context:** Tightening sandbox permissions for the Flatpak manifest
**Problem:** `flatpak-builder-lint` flags `finish-args-home-ro-filesystem-access` as an error for `--filesystem=home:ro`. Stricter alternatives (`xdg-documents` only) break CLI invocation outside `~/Documents` and live reload for arbitrary paths. `--filesystem=host:ro` is also flagged (worse — exposes `/etc`, `/usr`).
**Fix:** Keep `--filesystem=home:ro` (functional priority) and document the exception in the Flathub PR body. For a read-only markdown viewer that needs CLI invocation + `notify` watcher access, this is a defensible exception — reviewers grant it for similar markdown editors/viewers. Document in `PUBLISHING.md` so the next person knows the lint error is expected.
**Files:** `flatpak/io.github.aydiler.md-viewer.yaml`, `PUBLISHING.md`

### Default-detached GUI CLIs still need a foreground escape hatch
**Context:** Issue #30 — launching `md-viewer README.md` from a terminal kept the shell occupied until the GUI closed.
**Root cause:** `eframe::run_native` runs in the foreground process. Desktop launch was unaffected because the `.desktop` file uses `Terminal=false`, but direct CLI launch behaved like any foreground command.
**Fix:** Detect terminal launch, respawn the same executable with a hidden child marker (`--no-detach`) and null stdio, run Unix children in a new session with `setsid()`, then let the parent exit. Keep a documented `--foreground` flag so startup errors, logs, and scripts can still use blocking behavior. Insert the hidden marker before `--` so clap does not treat it as a positional file argument.
**Files:** `src/main.rs`, `README.md`

### The detached child never sees the user's stdin
**Context:** `md-viewer -` (devlog 147) reads Markdown from standard input.
**Problem:** `cat x.md | md-viewer -` is a terminal launch: `launched_from_terminal()` is true when *any* standard stream is a terminal, and stdout and stderr still are. So md-viewer detaches, and the child is spawned with `Stdio::null()`: it reads an empty document, while the parent, the only process holding the pipe, exits. Letting the child inherit stdin instead is no fix either: when stdin is the terminal itself, a child in its own session would read keystrokes meant for the shell that just got its prompt back.
**Fix:** read all of stdin in the parent before the detach decision, then give the child a piped stdin and write the text into it (`hand_off_markdown`); the child, started with the same `-`, reads it as usual. The parent's write returns once the child has read all but a pipe buffer (64 KiB on Linux), so the child must read stdin first thing in `main`. Nothing touches the disk, unlike a temp-file hand-off.
**General lesson:** the detached child inherits the arguments, environment and working directory, but its stdio is replaced: whatever it needs from stdin has to be read in the parent and passed on before `spawn_detached_child`.
**Files:** `src/main.rs` (`main`, `spawn_detached_child`, `hand_off_markdown`), `docs/devlog/140-cli-folder-stdin.md`

### `--talk-name=*portal*` is unnecessary for Flatpak XDG portals
**Context:** First-pass Flatpak manifest included `--talk-name=org.freedesktop.portal.FileChooser` and `.Desktop`
**Problem:** `flatpak-builder-lint` flags `finish-args-portal-talk-name`. Flatpak apps reach XDG portals through the standard sandbox mechanism without explicit D-Bus talk-name permissions.
**Fix:** Remove the `--talk-name=*portal*` lines entirely. Native file dialogs (via `rfd` crate) still work through the portal mechanism.
**Files:** `flatpak/io.github.aydiler.md-viewer.yaml`

### Pollinations.ai is the keyless image-gen fallback
**Context:** Replacing a placeholder app icon without a Gemini/OpenAI API key
**Problem:** The `gemini` CLI's OAuth-personal auth (free tier) only grants access to text models. Image-gen models (`gemini-3.1-flash-image-preview`, `gemini-2.5-flash-image`, etc.) return `ModelNotFoundError: Requested entity was not found` (HTTP 404). Setting `GEMINI_API_KEY` in `~/.gemini/.env` would fix it but requires user action.
**Fix:** Pollinations.ai requires no key:
```bash
PROMPT="..."
ENC=$(python3 -c "import urllib.parse,sys; print(urllib.parse.quote(sys.argv[1]))" "$PROMPT")
curl -fsSL --max-time 90 -o /tmp/icon.png \
    "https://image.pollinations.ai/prompt/${ENC}?width=1024&height=1024&model=flux&nologo=true&seed=42"
```
Returns JPEG despite `.png` extension; convert via ImageMagick. Flux is default model. Image often has a margin around any "rounded card" subject — crop to remove:
```bash
magick X.png -gravity center -crop 540x540+0+0 +repage -resize 256x256 -strip out.png
```
**Files:** N/A (one-off icon generation pattern)

### GitHub user-level block stops Flathub PRs entirely
**Context:** Attempting to open a PR against `flathub/flathub` from the `aydiler` account
**Problem:** `gh pr create` returned HTTP 422 with `{"resource":"Issue","code":"custom","field":"user","message":"user is blocked"}`. Direct `curl` against the GitHub API confirms the block; org-block check (`/orgs/flathub/blocks/aydiler`) returns 404 (not org-level) so the block is at the GitHub user level — likely auto-triggered by previous activity (the account had 3 close/reopen PRs for `io.github.aydiler.msigd-gui` in January 2026).
**Workaround:** Open a topic on Flathub Discourse (https://discourse.flathub.org/) asking for unblock; reference the closed prior PRs and the new app. The push to `aydiler/flathub:io.github.aydiler.md-viewer` branch succeeds before the PR step, so once unblocked the PR can be opened from the GitHub web UI without redoing branch work.
**Files:** N/A (account-level state)

### Strict snaps: winit dlopens its X11 stack — snapcraft staging can't see it, and staged files aren't reachable at compiled-in paths
**Context:** Issue #55 — snap 0.1.14 aborted at startup on every X11 session (`Library libxkbcommon-x11.so could not be loaded`). Wayland unaffected, so no release since the snap's introduction caught it. Reporter (@HartmutLeister) root-caused all three layers and verified the fix combination on Ubuntu 24.04/X11.
**Three independent gaps, all X11-only:**
1. **dlopen'd libraries are invisible to `stage-packages` dependency resolution.** snapcraft walks the ELF `DT_NEEDED` graph; winit loads `libxkbcommon-x11.so.0` (and via it `libxcb-xkb1`/`libX11`/`libXau`/`libXdmcp`) with `dlopen()` at runtime, so none were staged. Must be listed explicitly: `libxkbcommon-x11-0`, `libx11-6`.
2. **Data directories aren't dependencies at all.** `/usr/share/X11/xkb` (package `xkb-data`) exists in neither the snap nor core22 → winit panics `XKBNotFound` once the libs load. `libx11-data` provides Compose files (cosmetic warning otherwise).
3. **Staged ≠ reachable.** Mesa's DRI drivers *were* staged (dep of `libgl1`) at `$SNAP/usr/lib/x86_64-linux-gnu/dri`, but Mesa searches its compiled-in absolute path `/usr/lib/x86_64-linux-gnu/dri`, which inside the strict-confinement mount namespace is the **empty core22 base** → `GLXBadFBConfig`. Anything with a baked-in search path needs its env override pointed into `$SNAP`: `LIBGL_DRIVERS_PATH=$SNAP/usr/lib/x86_64-linux-gnu/dri`, `XKB_CONFIG_ROOT=$SNAP/usr/share/X11/xkb`.
**Fix shipped (v0.1.15, PR #56):** 4 stage-packages + 2 env vars in `snap/snapcraft.yaml`. Chosen over `extensions: [gnome]` (would fix the same gaps but drags in the whole gnome-42-2204 content snap; targeted staging keeps the snap ~7 MB).
**Verification without an Ubuntu box:** download the published revision from the store API (`https://api.snapcraft.io/v2/snaps/info/<name>` → `channel-map[].download.url`), then `unsquashfs -l` to confirm the libs/data and check `meta/snap.yaml` carries the env block.
**General lesson:** for any winit/egui app packaged as a strict snap without a desktop extension, smoke-test *both* display-server backends — every dlopen-based backend is a staging blind spot, and a Wayland-only test run proves nothing about X11.
**It came back in 0.3.9 (#272), through a removal.** Dropping `libgtk-3-0` as unused also dropped libXcursor, libXrender and libXi, which GTK had pulled in and winit's `XConnection::new` dlopens. The contents check from #55 stayed green because it listed only three libraries. Now every library the X11 backend dlopens is staged explicitly and listed in `check_contents`. **Before removing a stage-package, diff the snap's file list before and after** (`unsquashfs -l`); anything that vanished and is dlopened is a startup crash on some backend.
**The launcher was missing all along (#281).** The snap never declared a desktop entry (`apps.<app>.desktop`), so it registered no launcher, and nothing failed: the app ran fine from a terminal. snapcraft copies the declared file to `meta/gui/` and rewrites an absolute `Icon=` path to `${SNAP}/…`, which snapd expands at install; `desktop-file-validate` rejects that `${SNAP}` form, so validate the source file, not the one in `meta/gui/`. `check_contents` now requires `meta/gui/md-viewer.desktop`.
**Now a CI gate (devlog 117):** `scripts/snap-smoke.sh` starts every built snap in its base before upload, with fonts and without. A contents check only protects what is on its list; starting the app protects what the list forgot. Proven both ways on published revisions: rev 33 (#272) and rev 34 (#279) fail it, rev 35 passes.
**Reproducing without Ubuntu:** `unsquashfs` the published snap and the core22 base, then run the binary under `bwrap --ro-bind core22 / --tmpfs /snap --ro-bind <snap> /snap/md-viewer/x1 …` with `LD_LIBRARY_PATH=$SNAP/usr/lib:$SNAP/usr/lib/x86_64-linux-gnu` and a private Xvfb. It reproduced #272's exact error and showed which libraries were needed (devlog 113).
**Files:** `snap/snapcraft.yaml`, `scripts/snap-ci.sh` (`check_contents`), `docs/devlog/051-snap-x11-libs.md`, `docs/devlog/113-snap-x11-libs.md`

### Never `snapcraft --destructive-mode` for releases on a glibc-newer-than-base host
**Context:** Issue #3 — v0.1.2 snap (revision 4) failed to start on Ubuntu 24.04 with `GLIBC_2.43 not found` errors. The snapcraft.yaml declared `base: core22` (glibc 2.35), but the actual binary required GLIBC_2.43.
**Root cause:** v0.1.2 release CI run failed; the snap was manually uploaded with `snapcraft --destructive-mode` from this Arch host (glibc 2.43). Destructive mode builds directly on the host without LXD/multipass isolation, so cargo links against host glibc — `atan2f@GLIBC_2.43`, `acosf@GLIBC_2.43` etc. get baked into the binary regardless of the declared `base:`.
**Fix:** Only publish snaps via CI (`snapcore/action-build@v1` uses LXD with the declared base). If CI fails, fix CI — never fall back to destructive-mode upload. The v0.1.3 CI run produced revision 6, which only requires up to `GLIBC_2.35` and works on Ubuntu 22.04+.
**Verify before upload:**
```bash
objdump -T target/release/md-viewer | grep -oE 'GLIBC_[0-9.]+' | sort -u | tail
# Must not exceed the glibc of the declared `base:` in snapcraft.yaml
# core22 → 2.35, core24 → 2.39
```
**Files:** `snap/snapcraft.yaml`, `.github/workflows/release.yml`

### A snap job failing at `snap install lxd` is the runner's store connection, not the build
**Context:** v0.3.2. The snap job failed six times in a row (dry run and tag), always before our code was built: `unable to contact snap store`, HTTP 408 or `EOF` on `POST https://api.snapcraft.io/v2/snaps/refresh`, `cannot install system snap "snapd"`. Every other channel published.
**Reading it:** if the failing step is the LXD/snapcraft install, nothing in the release commit is at fault. The Snap Store was dropping requests (probes from a workstation lost 2 of 24 across its six IPs). `create-release` needs only `[validate, build]`, so the GitHub Release is not blocked.
**What worked:** wait, then re-dispatch `snap-publish.yml -f tag=vX.Y.Z -f upload=true` from main. It took two dispatches 45 minutes apart (devlog 078). Do **not** `gh run rerun` the tag's run: that replays the workflow as it was at the tag, without later fixes. `scripts/snap-ci.sh` retries each store call six times over about 8 minutes, which covers single dropped requests but not a longer outage.
**Never** fall back to a local `--destructive-mode` build (glibc trap, entry below).
**Files:** `scripts/snap-ci.sh`, `.github/workflows/snap-publish.yml`, `.github/workflows/release.yml` (`publish-snap`), `docs/devlog/078-snap-store-retry.md`

### snapcraft renamed `push-metadata` → `upload-metadata` (the whole `push` verb family)
**Context:** v0.1.14 release. The **Publish to Snap Store** job went red, but the snap itself published fine — `snapcore/action-publish@v1` logged `Revision 17 created for 'md-viewer' and released to 'stable'`. The failure was the *next* step, "Push snap store listing metadata", which runs `snapcraft push-metadata "${SNAP_FILE}" --force`:
```
Error: no such command 'push-metadata', maybe you meant 'upload-metadata'
```
**Root cause:** the step does `sudo snap install snapcraft --classic` (tracks *latest*), and newer snapcraft renamed the entire `push` verb family to `upload` (`push` → `upload`, `push-metadata` → `upload-metadata`). This worked at v0.1.13 (~5 weeks earlier) because the runner's snapcraft was older — **environmental drift**, not anything the release commit changed. It would now fail on every release.
**Fix:** `snapcraft upload-metadata "${SNAP_FILE}" --force` — identical positional `<snap-file>` and `--force` flag, just the renamed verb.
**Non-impact:** the snap upload is a *separate* step (`action-publish`) that already succeeded, so users got the new revision regardless; only the store-listing description sync (unchanged from prior releases anyway) was skipped. The overall run still shows red because of the one trailing step.
**Guard for next time:** consider pinning `snap install snapcraft --classic --channel=8.x/stable` in this step so the verb surface can't drift out from under the release again.
**Files:** `.github/workflows/release.yml` (Push snap store listing metadata step), `docs/devlog/050-snap-upload-metadata-verb.md`

### `to_ascii_lowercase` preserves byte offsets; `to_lowercase` doesn't
**Context:** Implementing case-insensitive substring search (`find_matches`) that returns byte ranges into the original content.
**Problem:** `str::to_lowercase` does Unicode case folding which can *change byte length* (e.g. `"İ".to_lowercase() == "i̇"` — adds a combining mark). Any match offsets computed against the folded string would point at the wrong bytes in the original.
**Fix:** Use `str::to_ascii_lowercase` on both sides. It only rewrites A–Z; non-ASCII bytes pass through untouched, so byte offsets stay 1:1 with the original.
```rust
let content_lc = content.to_ascii_lowercase();
let query_lc = query.to_ascii_lowercase();
for (byte_start, _) in content_lc.match_indices(&query_lc) {
    // byte_start is a valid offset into the original `content`
}
```
**Trade-off:** Non-ASCII case folding doesn't work (`É` won't match `é`). For a v1 simple search this was the right cut; the case-toggle and full Unicode folding are tracked in `docs/devlog/019-search-find.md` Future Improvements.
**Files:** `src/main.rs` (`find_matches`)

### Search-highlight in headings must go through `current_heading_rich_texts`
**Context:** Search-match highlighting in `pulldown.rs` `Event::Text`
**Gotcha:** The existing "Inline code in headers renders incorrectly" lesson taught that heading text fragments must accumulate into `current_heading_rich_texts` and render in `end_tag(Heading)` inside a single `allocate_ui_at_rect`. The new `emit_text` helper that applies highlight background colors MUST preserve this routing, otherwise highlighted segments in headings reset to x=0 individually and the header is rendered as fragmented overlapping text.
**Fix:** `emit_text` keeps the same `if self.text_style.heading.is_some()` branch the original `event_text` had — only the per-segment `RichText` gets a `.background_color(...)` applied. The accumulator routing is identical.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`

### MCP bridge has no keystroke injection; menus aren't in AccessKit
**Context:** Verifying Ctrl+F end-to-end via the egui MCP bridge on Xvfb
**Problem:** `xdotool key --window <id> ctrl+f` doesn't route to the egui app on Xvfb because there's no window manager to handle focus, AND the egui MCP bridge only exposes `egui_click` / `egui_type` (no `egui_keystroke`). Egui's `MenuBar::menu_button("File", ...)` widgets also don't surface their sub-buttons in the AccessKit tree, so triggering search via `File → Find...` click also fails.
**Workaround:** For E2E testing of keyboard-shortcut-only features, either run on a real X11/Wayland session, or add a debug CLI flag that pre-opens the relevant UI state. For PRs, lean harder on unit tests + a no-regression AccessKit snapshot (count nodes before/after).
**Files:** N/A (external limitation)

### Search matches must skip non-renderable markdown spans (alt-text + URLs)
**Context:** Find-feature cycling appears "stuck" — user presses Enter but the active highlight doesn't visibly move; sometimes the view scrolls to a position where the matched text isn't visible.
**Root cause:** `find_matches` scans raw byte content. A query like "syntax" against the README returned 10 matches, but **several were inside `![alt-text](url)` markdown** — alt text is hover/screen-reader only, URLs are never visible. Cycling to those matches:
- Painted the active highlight at bytes that don't appear on screen → no visible color change
- Scrolled to the markdown source line of the `![...](...)` (which is where the *image* renders, not where the matched bytes are) → wrong position
The user perceives "highlight stuck on first result" because the visible (non-active) matches all wear the dim color while the actual active match is invisible.
**Fix:** In `find_matches`, regex-match `(!?)\[([^\]]*)\]\(([^)]*)\)` and filter out matches whose byte range falls in:
- The URL portion (group 3) — always, for both images and links
- The alt portion (group 2) — only when group 1 is `!` (image)
Link *text* stays in scope because it IS rendered.
**Files:** `src/main.rs` (`find_matches`)

### Line-ratio scroll is unreliable in image-heavy docs — record actual y during paint
**Context:** Auto-scroll to the active search match lands the wrong content on screen for matches past several images.
**Root cause:** `(line_number / total_lines) * content_height` assumes uniform per-line height. In a README with multiple 400 px+ images, the actual rendered y of a text line is far below what the ratio estimates. Even subtracting 35% of viewport height as a margin isn't enough — match 4 of "syntax" in the README is past three large images and ends up off-screen below the viewport.
**Fix:** Two-stage scroll.
1. `scroll_to_active_match()` (called from `jump_match` and `maybe_rebuild_search`) sets `pending_scroll_offset` from the line-ratio estimate — gets the view roughly in the right area.
2. During render, when `emit_text` paints an `Active` highlight segment, the renderer calls `cache.record_active_search_y_viewport(ui.cursor().top())`. The cache stores `current_scroll_offset + viewport_y` as content-relative y.
3. After `show_viewport()` returns, `render_tab_content` reads `cache.active_search_y()`. If the recorded y is outside the visible viewport, schedule a corrective `pending_scroll_offset` for next frame.
Visual effect: one frame lands close (line-ratio), the next frame snaps precise (recorded y). The active match is always in viewport after at most two frames.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs` (`record_active_search_y_viewport`, `active_search_y`), `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`event_text_with_highlights`), `src/main.rs` (`scroll_to_active_match`, `render_tab_content` corrective block)

### Heading bg-color rendering wasn't the bug — `allocate_ui_at_rect` is fine
**Context:** Active highlight in h3 heading rendered as `HL_DARK` instead of `HL_ACTIVE_DARK`. Spent ~30 min suspecting `allocate_ui_at_rect` in `end_tag(Heading)` suppressed `RichText.background_color`.
**What was actually happening:** The "active" match's byte range pointed inside an image alt-text — so the active *was* applied but to invisible bytes; the visible heading "Syntax" got the regular (Match) color because it was a *different* search range. Pixel sampling showed only `HL_DARK` pixels because there were no visible Active spans on that frame.
**Diagnostic that would have caught it sooner:** log the active range's byte position AND a content-context window around it before chasing renderer-side hypotheses. If `active = Some(2823..2829)` and `content[2790..2870]` is `![Syntax Highlighting](...)`, you know the match is in alt text *before* touching the renderer.
**Files:** N/A (debugging discipline)

### TableBuilder fixed-height rows clip multi-line cell content
**Context:** Refactor of markdown-table renderer from `egui::Grid` to `egui_extras::TableBuilder`.
**Symptom:** Long inline-code paths in table cells render only their first 56-char chunk. `inline_code_wrap_segments` still produces multiple chunks and `ui.end_row()` inside the cell still advances the cursor, but chunks 2+ are invisible.
**Root cause:** `body.row(h, ...)` declares a *fixed* row height. The row's bounding clip rect is `h` tall. Cell content rendered at y > clip rect bottom is hidden. Grid had variable-height rows that grew to content; TableBuilder doesn't.
**Fix:** Pre-compute per-row height from content, pass per-row to `body.row(h, ...)`. Helper:
```rust
fn cell_visual_lines(cell: &[(Event, Range<usize>)]) -> usize {
    let mut max_lines = 1usize;
    for (event, _) in cell {
        if let Event::Code(text) = event {
            let chunks = inline_code_wrap_segments(text).len();
            if chunks > max_lines { max_lines = chunks; }
        }
    }
    max_lines
}

let body_heights: Vec<f32> = rows.iter().map(|row| {
    let max_lines = row.iter().map(|c| cell_visual_lines(c)).max().unwrap_or(1);
    cell_h * max_lines as f32
}).collect();

table.body(|mut body| {
    for (idx, row) in rows.into_iter().enumerate() {
        let h = body_heights.get(idx).copied().unwrap_or(cell_h);
        body.row(h, |mut row_ui| { /* render */ });
    }
});
```
**Edge case:** Cells with multiple wrapping codes — use `max(chunks)` not `sum(chunks)`. The rare case of two separate wrapping codes in one cell renders the second below the first; `sum` would over-allocate, `max` may under-allocate by 1-2 chunks. Pragmatic trade-off for the common case.
**HTML tables:** No event stream, just plain strings. Use a heuristic: `cell.lines().count() + cell.len()/60`. Over-estimates → extra row height (safe). Documented approximation.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`cell_visual_lines`, `html_cell_visual_lines`, `fn table`, `fn render_html_table`)

### TableBuilder columns clip on narrow window without outer ScrollArea::horizontal
**Context:** Same refactor.
**Symptom:** A wide 10-column table renders only C1-C8 when the window narrows; C9, C10 are clipped at the panel edge with no scrollbar.
**Root cause:** Two factors compound:
1. `Column::auto()` stores measured widths in egui's `TableState` keyed by `id_salt`. On subsequent frames the widths are reloaded from state — **they don't re-shrink when the parent narrows.**
2. TableBuilder's `body()` has its own internal `ScrollArea::new([false, vscroll])` — `false` on horizontal. No horizontal scroll mechanism inside TableBuilder.

The original Grid code was wrapped in `egui::ScrollArea::horizontal()`. Grid let columns grow without bound → outer scroll area handled overflow.
**Fix:** Restore the outer `ScrollArea::horizontal()` wrapper around the TableBuilder chain:
```rust
egui::ScrollArea::horizontal()
    .id_salt(id.with("_scroll"))
    .max_width(max_width)
    .auto_shrink([false, true])
    .show(ui, |ui| {
        ui.vertical(|ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui_extras::TableBuilder::new(ui).columns(...)...;
            });
        });
    });
```
`auto_shrink([false, true])`: horizontal=false → ScrollArea takes max_width; vertical=true → shrinks to content. Keep `ui.vertical()` for the body/header alignment fix.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`fn table`, `fn render_html_table`)

### TableBuilder body overlaps header when the parent ui isn't vertical-flow
**Context:** Swapping `egui::Grid` for `egui_extras::TableBuilder` in the vendored markdown renderer.
**Symptom:** Header row and first body row rendered on the same Y position; subsequent body rows correctly stacked below. With 2-column markdown tables this looked like a 4-column row at the top of the table.
**Root cause:** `TableBuilder::header()` returns `Table<'_>`; `Table::body()` then captures `cursor_position = ui.cursor().min` for the body's internal `ScrollArea`. If the parent `Ui` isn't a clean vertical-flow scope (the markdown renderer's parent is a multi-purpose `Ui` from pulldown_cmark event processing where line/blockquote/etc. machinery has its own cursor logic), the cursor after the header doesn't advance vertically and the body's `ScrollArea` starts at the same Y as the header.
**Fix:** Wrap the whole TableBuilder chain in `ui.vertical(|ui| { TableBuilder::new(ui)... })`. The vertical scope forces a fresh vertical-flow Ui whose cursor advances as expected between header and body.
```rust
ui.vertical(|ui| {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let table = egui_extras::TableBuilder::new(ui)
            .columns(Column::auto().resizable(true), num_cols)
            .header(row_h, |row| { /* ... */ });
        table.body(|body| { /* ... */ });
    });
});
```
**Diagnostic discipline:** Replace recursive cell rendering with stub labels (`ui.label(format!("R{}C{}", ri, ci))`) when debugging TableBuilder layout. Rich content hides whether the problem is in the data path or the layout path.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`table`, `render_html_table`)

### parse_table's `header` is Vec<Cell>, not Vec<Row>
**Context:** Computing the column count from a parsed markdown table.
**Pitfall:** `parse_table(events).header` is a `Vec<Cell>` representing the cells of a *single* header row — not multiple rows. `header.first().map(|h| h.len())` therefore returns the **event count of the first cell** (e.g., `[Text("Status")]` has 1 event), NOT the column count. Using that as the TableBuilder column count panics with `Added more Table columns than were pre-allocated` as soon as `row.col()` is called more times than the wrong-counted columns.
**Fix:** `num_cols = if !header.is_empty() { header.len() } else { rows.first().map(|r| r.len()).unwrap_or(0) }`.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`table`)

### parse_table trailing empty row from pulldown_cmark
**Context:** Debug-printing `rows.len()` after `parse_table(events)`.
**Observation:** A markdown table with 3 data rows is returned as 4 rows from `parse_table` — the last one has 0 cells. Likely from how pulldown_cmark emits the closing `TableEnd`/blank-line events.
**Mitigation:** Filter empty rows before rendering: `rows.into_iter().filter(|r| !r.is_empty()).collect::<Vec<_>>()`. Without this, TableBuilder's `body.row()` runs with no cells and may render a 0-cell phantom row (no visible effect, but wasted work).
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`table`)

### A structural parser event that reaches the painter becomes invisible content
**Context:** Issue #116 — table cells wrapped a line early and clipped their last line near a wrap boundary, and the PR's CI failed a multi-link regression that looked unrelated.

**Root cause, one missing `continue`.** `parse_row` (`egui_commonmark_backend/src/pulldown.rs`) closed a cell on `Event::End(TagEnd::TableCell)` by pushing `column` and resetting it — then fell through the rest of the loop body, which appended the same event to the *new* column. Every column after the first therefore began with an `End(TableCell)` marker it did not own.

The renderer's TableCell-end handler paints that event as a two-space label. Result: roughly 6 px of first-line indent on every column but the first, present in the paint pass and **absent from the height measurement**, which walks the same events but ignores structural ones. Near a wrap boundary those 6 px push one word onto a new line, the row is one line taller than reserved, and the last line is clipped.

**Why it is worth a lesson rather than a footnote:** the symptom is a *layout* bug, the measurement and paint passes disagree, and the cause is in neither of them — it is in the parser handing the painter something that is not content. Two independent rewrites of the row-height logic (#98, #116's own galley measurement) could not have fixed it, because both measure what they are given.

**The diagnostic:** when paint and measurement disagree about a cell, dump the event stream the painter actually receives and check for `Event::End(..)` markers inside it. `parse_table`'s cells should contain only content events. #116 added exactly that as a test:

```rust
for cell in table.header.iter().chain(table.rows.iter().flatten()) {
    assert!(!cell.iter().any(|(event, _)| matches!(event, Event::End(TagEnd::TableCell))));
}
```

**Related trap already recorded above:** `parse_table trailing empty row from pulldown_cmark`. Both come from the same place — the boundary between "events the parser emits" and "events a cell contains" is not enforced by a type, so every consumer has to get it right by hand.

**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`parse_row`), PR #116

### Inline-code wrap segmentation: blind char-count cut, not break-friendly chars
**Context:** Issue #5 — long inline-code tokens (file paths) overflowed the content column, clipping leading characters and overlapping adjacent text. Fixed by splitting long tokens into chunks separated by `ui.end_row()` in `Event::Code` handling.
**First attempt that regressed:** Splitting at break-friendly characters (`/ \ - _ . :`) past 56 chars to keep paths readable. At narrow window widths the variable-length segments (60-120 chars) still exceeded the column width, and egui's intra-widget wrap re-introduced the original clipping bug.
**Fix:** Blind fixed-size char-count cut. Each chunk has a known upper bound (56 chars) so it always fits the column. Mid-identifier breaks are a cosmetic cost, but functionally correct at every width.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`inline_code_wrap_segments`)

### `publish-aur-bin` races `create-release` — pull tarball sha256 from build artifact, not Release URL
**Context:** v0.1.8 first run. The new `publish-aur-bin` job was wired as `needs: build` so it could parallelise with `publish-snap` and `publish-aur`. Its first step `curl -fsSL ".../releases/download/v${VERSION}/md-viewer-${VERSION}-linux-x86_64.tar.gz.sha256"` failed with curl exit 22 (HTTP 4xx) in 12 seconds.
**Root cause:** The GitHub Release isn't *created* until `create-release` runs, which is `needs: [build, publish-snap]`. publish-aur-bin had no dependency on either snap or create-release, so it raced ahead of the Release URL existing. publish-aur doesn't hit this because the source-build PKGBUILD has `sha256sums=('SKIP')` — it never fetches the release asset.
**Fix:** Use `actions/download-artifact@v4` to pull the `release-linux-x86_64` artifact (uploaded by the `build` matrix) directly inside `publish-aur-bin`. The artifact already contains `md-viewer-VERSION-linux-x86_64.tar.gz.sha256` — the same file that later ends up on the Release page. No ordering dependency on snap or create-release.
**Alternative considered:** `needs: create-release` — adds ~20 min serial latency (snap is slow); rejected.
**Aux files** (`.desktop`, icon, LICENSE) still come from `raw.githubusercontent.com/aydiler/md-viewer/v${VERSION}/...` — those URLs are valid as soon as the tag is pushed, no race.
**Recovery for the failed v0.1.8 run:** rerunning the failed job from GitHub doesn't help — `gh run rerun` uses the workflow code as it existed at tag time. Either re-tag (destructive) or push the package manually. I did the manual push; CI fix landed as `c552f10` on main for v0.1.9+.
**Files:** `.github/workflows/release.yml` (`publish-aur-bin`)

### `sed 's/^version = "0.1.7"$/.../' Cargo.lock` bumps unrelated crates
**Context:** Releasing v0.1.8 — needed to bump `md-viewer`'s entry in `Cargo.lock` to match the new `Cargo.toml` version.
**Pitfall:** `sed -i 's/^version = "0.1.7"$/version = "0.1.8"/' Cargo.lock` rewrote 5 lines, not 1. Four other crates (`crypto-common`, etc.) happened to be at `0.1.7` and silently bumped to `0.1.8` — invalid versions, would have broken builds.
**Fix:** Use `Edit` with surrounding context to scope to the `md-viewer` block:
```
old: name = "md-viewer"\nversion = "0.1.7"
new: name = "md-viewer"\nversion = "0.1.8"
```
Or run `cargo update -p md-viewer --precise 0.1.8` from a clean tree (slower but unambiguous).
**Recovery:** `git checkout Cargo.lock` and redo surgically. Always `git diff Cargo.lock` after touching it — anything other than one line under `[[package]] name = "md-viewer"` is a mistake.
**Files:** `Cargo.lock`

### MCP-strip Python transform must anchor regex to start-of-line
**Context:** v0.1.9 release. After publishing the 3 fork crates, `publish-crates` failed at md-viewer's `cargo publish` with `1 files in the working directory contain changes that were not yet committed into git: Cargo.toml`.
**Root cause:** the "Remove local-only MCP dependency" CI step used plain `str.replace`:
```python
t = t.replace('mcp = ["dep:egui-mcp-bridge"]', 'mcp = []')
```
The target string is a *substring* of the commented line `# mcp = ["dep:egui-mcp-bridge"]`, so the replace rewrites it to `# mcp = []`. The line is still a comment (identical effect on the build), but git sees it as a change → `cargo publish` dirty-check aborts the upload.
**Fix:** anchor at start-of-line with a regex so commented lines (starting with `#`) are skipped:
```python
t = re.sub(r'(?m)^mcp\s*=\s*\["dep:egui-mcp-bridge"\]', 'mcp = []', t)
t = re.sub(r'(?m)^egui-mcp-bridge\s*=\s*.*\n', '', t)
```
Belt-and-suspenders: keep `cargo publish --allow-dirty` in `scripts/publish-crates.sh` so a future maintainer who DOES uncomment the dep for local MCP testing (and forgets to recomment before tagging) still gets a clean publish — the transform strips the uncommented lines, working dir becomes dirty, `--allow-dirty` lets the publish through.
**Recovery for v0.1.9:** the fork crates DID publish (their working dirs were unaffected by the root Cargo.toml mutation); only md-viewer's publish failed. Manual `cargo publish` from a clean local checkout shipped 0.1.9.
**Files:** `.github/workflows/release.yml` (build job + publish-crates job — both have the transform), `scripts/publish-crates.sh`

### A missing `required-features` makes the obvious command look like a broken checkout

**Context:** Issue #122 recorded that a plain `cargo test` in the renderer
workspace fails with `cannot find macro commonmark in this scope`, and named
that — not the extra typing — as the real cost of the two-workspace split:
"a mistake in *how* you invoke the tests is hard to distinguish from a genuine
failure". It cost a wrong "renderer tests run" claim once, and cost this author
a second detour months later, working around it with the feature list out of
`ci.yml` instead of noticing what was actually wrong.

**It had nothing to do with the workspace layout.** `commonmark!` and
`commonmark_str!` exist only under the `macros` feature, and **not one
`[[example]]` section declared `required-features`**, so Cargo built
`examples/macros.rs` and `examples/mixing.rs` in every configuration:

```toml
[[example]]
name = "macros"
required-features = ["macros"]
```

Before: 16 errors, zero tests run. After: **148 tests, all green, with no
features at all.**

**The doctest half is the non-obvious part.** The same crate had a `commonmark!`
example in its crate-level docs as a plain fence, while the `commonmark_str!`
example right below it was already `rust,ignore`. Doctests cannot take
`required-features` — but **rustdoc compiles a doctest with the crate's own
cfgs**, so the example can be gated rather than un-tested:

```rust
//! ```
//! # #[cfg(feature = "macros")]
//! # fn main() {
//! use egui_commonmark_extended::{CommonMarkCache, commonmark};
//! # }
//! # #[cfg(not(feature = "macros"))]
//! # fn main() {}
//! ```
```

Marking it `ignore` to match its sibling would have been one character of work
and would have silently dropped a check that CI currently runs. The gate keeps
it compiled and executed wherever the macro exists.

**Both directions have to be measured, or the fix is worse than the defect.**
`required-features` could just as easily stop building the examples in the
configuration where they *should* build — trading a loud failure for a silent
skip:

| check | result |
|---|---|
| with `macros`: are the example binaries actually produced? | `macros` ✓ `mixing` ✓ |
| without: skipped cleanly, and the other seven still built? | 0 errors, `hello_world` ✓ |
| gated doctest, body deliberately broken, **with** the feature | `FAILED. 15 passed; 1 failed` |
| same broken body, **without** the feature | `ok. 16 passed` |

The last two rows are the ones that prove the gate is a gate and not a mute
button. Counts alone cannot: 16 doctests pass either way.

**A measurement trap met on the way, worth its own line:** `cargo clippy` emits
**nothing** on a cached build. A before/after warning count is meaningless
unless the sources are touched first — an uncritical reading gave "0 warnings"
for both trees and briefly looked like a clean result. Forced, both are 23.

**General lesson:** when a crate has feature-gated macros, every target that
uses them needs its gate declared — `required-features` for examples, benches
and integration tests, a `cfg` for doc examples. Otherwise the default
invocation fails on a target nobody asked for, in a message that names a
missing macro rather than a missing flag, and every newcomer reads it as a
broken repository.

**Files:** `crates/egui_commonmark/egui_commonmark/Cargo.toml`,
`crates/egui_commonmark/egui_commonmark/src/lib.rs`, PR #185, issue #122

### `CHANGELOG.md` is hand-curated — do NOT `git-cliff -o CHANGELOG.md`
**Context:** `.claude/rules/release-workflow.md` suggests running `git-cliff -o CHANGELOG.md` to generate changelog entries before tagging.
**Problem:** git-cliff parses conventional commits. This repo's commit history doesn't conform (171/N commits skipped on the v0.1.8 attempt), so the generated CHANGELOG is sparse and drops entire versions (e.g. v0.1.4, v0.1.6, v0.1.7 vanished). Running `-o` overwrites the existing rich hand-written prose with the degraded version.
**Fix:** For new versions, prepend a `## [X.Y.Z] - YYYY-MM-DD` section manually using the existing entry style (rich prose with PR refs, root-cause + fix structure). git-cliff can be used as a *starting point* (`git-cliff --tag vX.Y.Z` to stdout) but the output requires heavy editing and shouldn't overwrite the file.
**Recovery:** `git checkout CHANGELOG.md` if you accidentally regenerated.
**Files:** `CHANGELOG.md`, `.claude/rules/release-workflow.md` (rule could be tightened with a "git-cliff for inspiration only" note).

### Renderer transformations need borrowed unchanged fast paths
**Context:** GitHub emoji shortcode expansion originally built a `Vec<EmojiTextSegment>` plus owned raw/rendered `String` values for every eligible `Event::Text`, then built another owned highlight vector.
**Problem:** Most text events contain no recognized shortcode, so paint-time allocation churn paid transformation costs for unchanged content.
**Fix:** Use direct visitor callbacks. Plain/raw slices borrow parser input, recognized emoji borrow static `Emoji::as_str()` values, and highlight splitting emits borrowed slices directly. Capture active-match Y during emission, then mutate cache only after immutable search-range borrows end. Tests collect owned snapshots only at the test boundary and use pointer identity to prove no-colon and unknown-only paths borrow original input.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`

### makepkg LTO poisons cc-compiled C deps — `options=('!lto')` in the AUR PKGBUILD
**Context:** AUR comment on `md-viewer-git` (djboris): linking failed with undefined symbols on a fresh Arch system unless `options=('!lto')` was set. Our PKGBUILD didn't set it.
**Root cause:** Arch's default `makepkg.conf` enables LTO and appends `-flto=auto` to `CFLAGS`/`LDFLAGS`. Cargo ignores those, but the `cc` crate does not — so `libmimalloc-sys` (the only C dependency, via `mimalloc`) compiles to GCC LTO objects. The final link is driven by rustc: with `lto = true` in `[profile.release]` it runs its own LLVM LTO and never passes `-flto` to the linking driver, so the GCC LTO object's symbols are invisible → `undefined symbol: mi_*`. Reproduced in isolation: `gcc -c -flto=auto` + `rustc -C lto=yes -C link-arg=foo.o` → `ld.lld: error: undefined symbol`; the same object built without `-flto` links and runs.
**Fix:** `options=('!lto')` in `aur/PKGBUILD` (+ pkgrel bump). `!lto` only neutralizes makepkg's injected flags; cargo's own `lto = true` still fat-LTOs all Rust code, so binary size/performance are unchanged. This is the standard pattern in Arch Rust PKGBUILDs. `md-viewer-bin` is unaffected (prebuilt binary, no build step). Any future PKGBUILD for a Rust crate that compiles C through the `cc` crate needs the same line.
**Files:** `aur/PKGBUILD`

### A PKGBUILD source with a fixed local name fails the first release that changes the file
**Context:** #282. `md-viewer-bin` 0.3.11-1 failed with `THIRD_PARTY_NOTICES ... FAILED` for a user, while the same PKGBUILD built cleanly here.
**Root cause:** the checksum was right. The source was `"THIRD_PARTY_NOTICES::https://…/v${pkgver}/THIRD_PARTY_NOTICES"`: the URL carries the version, the local name does not. makepkg does not download a source whose file already exists in the build directory, and AUR helpers (yay, paru) keep that directory between upgrades. The file changed in 0.3.9 (#255), so anyone with a copy from 0.3.8 or earlier still cached had the old file checked against the new sum. Reproduced by putting the v0.3.8 file into a clean clone of the AUR repo: the log shows no `Downloading THIRD_PARTY_NOTICES` line, then `FAILED`.
**Fix:** every source's local name carries `${pkgver}` (`THIRD_PARTY_NOTICES-${pkgver}::…`, `md-viewer-${pkgver}.desktop::…`); `package()` installs them under the usual names. The `.desktop` file, icon and `LICENSE` had the same fixed names and only passed because they had not changed since.
**Why it hid:** a fresh build always downloads, so CI, a clean local build and anyone installing for the first time all pass. Only an upgrade with a populated cache fails. To test a PKGBUILD change, build it once in a directory that already holds the previous version's sources.
**Files:** `aur-bin/PKGBUILD`, `PUBLISHING.md`, `docs/devlog/116-aur-bin-versioned-sources.md`

---

## Virtualization

### show_scrollable was "buggy" because split_points were list-only
**Context:** Adopting `CommonMarkViewer::show_scrollable` to fix scroll jank on large docs. Upstream the API was marked `#[doc(hidden)] // Buggy in scenarios more complex than the example application`.
**Root cause:** The split_points-population gate at `parsers/pulldown.rs:347` was `self.list.is_inside_a_list() && is_element_end` — waypoints were only added for events ending *inside lists*. A doc that's mostly headings + paragraphs + code blocks produced *no* split_points. The viewport-skip math then fell back to `Pos2::ZERO` and rendered content overlapped its own tail.
**Fix:** Add a split point at every block-level `Event::End` (Paragraph, Heading, BlockQuote, CodeBlock, List, Item, FootnoteDefinition, Table, HtmlBlock, MetadataBlock, DefinitionList*). Inline ends (Emphasis/Strong/Link/Image/Sup/Sub) stay rejected — splitting mid-paragraph would orphan inline formatting state. Table-internal ends (TableHead/Row/Cell) also rejected since tables are pre-parsed atomically.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`is_block_end_tag`)

### Cache invalidation must include zoom and theme, not just width
**Context:** `show_scrollable`'s split_points y-coords are layout-dependent. The original invalidator only watched `available_size`.
**Problem:** Zoom (Ctrl+/-) and dark-mode toggle leave stale split_points; viewport-skip then picks the wrong event range and renders garbage.
**Fix:** `compute_layout_signature(ui, options)` hashes width, body font height, monospace font height, `dark_mode`, `default_width`, and `indentation_spaces`. ScrollableCache stores `layout_signature: u64`; mismatch clears `split_points` and `page_size`. The body-font-height term captures egui's zoom factor implicitly — no need to read `pixels_per_point` separately.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`compute_layout_signature`)

### show_scrollable parsed pulldown on every frame
**Context:** Naive switch to `show_scrollable` would have made scroll *slower* than `show()` did.
**Root cause:** `show()` caches parsed events in `CommonMarkCache::cached_events` keyed by content hash (parsers/pulldown.rs:318-327). `show_scrollable` did not — it ran `Parser::new_ext(text).into_offset_iter().collect()` at line 410-413 every paint, ~52 ms at 100k lines.
**Fix:** Extend `ScrollableCache` with `events`, `content_version`, `layout_signature`. The caller (md-viewer's `Tab`) provides a monotonic `content_version: u64` bumped on every load/reload via the new `CommonMarkViewer::content_version(v)` builder. The renderer reads it via `content_version: Option<u64>` and falls back to `hash_content(text)` when omitted. Either way, parsing happens at most once per content change — clone is ~11 ms at 100k.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`ScrollableCache`), `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable` cache-population branch)

### Selection-preserving wheel hack needs ScrollAreaOutput
**Context:** The post-render `state.offset.y = …; state.store(...)` workaround documented above ("Scroll during selection requires post-render state modification") needs access to the underlying `ScrollAreaOutput`. After switching to `show_scrollable` the renderer owns the ScrollArea internally, so the caller can no longer build one.
**Fix:** `CommonMarkViewer::show_scrollable` now returns `egui::scroll_area::ScrollAreaOutput<()>`. New builder methods `pending_scroll_offset(Option<f32>)` and `scroll_source(ScrollSource)` let the caller drive the renderer-owned ScrollArea without giving up the post-render hook. `tab.scroll_offset` / `tab.last_viewport_height` / `tab.last_content_height` now read from `scroll_output.state.offset.y` / `inner_rect.height()` / `content_size.y`.
**Files:** `crates/egui_commonmark/egui_commonmark/src/lib.rs` (builder + return type), `src/main.rs` (`render_tab_content`)

### Outline scroll-to: virtualization breaks the corrective y-record loop
**Context:** Outline-click and search-jump used to be a two-stage scroll: frame 1 lands close (line-ratio estimate via `pending_scroll_offset`), frame 2 snaps precise (via `cache.active_search_y()` recorded during paint). Post-virtualization, blocks *off-screen* don't paint and don't record their y, so the corrective scroll can't fire for far targets.
**Fix idea (not yet implemented):** When `pending_scroll_offset` is set for a target outside the viewport, also clear `ScrollableCache::split_points` for that frame so the renderer does one full pass, populates positions, then the *next* frame snaps precisely. Same pattern the existing width-change invalidation uses.
**Files:** TODO if it shows up in practice — flagged in `docs/devlog/020-virtualize-large-docs.md`
**Resolved differently (devlogs 115, 130):** the full pass this idea describes (`force_full_render`) froze the window for the whole layout on every jump, 1.9 s per find-bar step on 5 MB. Jumps now measure toward their target (`measure_to_source`), whose measuring passes record its position; a target already measured but not laid out is reached by scrolling to its block (`CommonMarkCache::measured_block_top`), after which the viewport slice lays it out.

### Large-document fixtures need unique text
**Context:** Devlog 130 measured find-bar jumps on a 5 MB fixture built by repeating a 1 MB document five times. A full layout of it took 0.5 s against 1.9 s for 5 MB of unique prose.
**Cause:** egui's galley cache keys on the text and its format, so each repeated paragraph is shaped once and every copy after it is a cache hit. The fixture measured the cache, not the layout.
**Fix:** generate large fixtures with random text throughout (`random.seed` for repeatability) and check the unique-block count before trusting a timing.

### A stale table row height does not show in the document's extent
**Context:** Devlog 131 cached a table's row heights. A test that compared the document's height after an edit with a fresh layout passed even with the cache's content key removed.
**Cause:** the cell's text is laid out where it really wraps, and the extent follows the laid-out content, so a row reserved too short still produces the right document height. The defect is visual: the overflowing cell paints over the next row.
**Fix:** test row geometry, not the extent: every painted row's first cell starts below the text of the row above it (`assert_rows_stacked` in `tests/table_measure_cache.rs`). Pin cache keys with unit tests too: after an edit, the first column's width differs by one ulp between the measuring and the painted pass, which re-measures by coincidence and can hide a missing key from any rendered test.

### Timing comparisons on a shared machine: interleave the builds
**Context:** Devlog 131's branch run showed the prose control 2.5 times slower than main's earlier run, on code the branch did not touch. Another session was running a dozen CPU-bound jobs (load average 29 on 16 cores).
**Fix:** check `uptime` before trusting a timing, and compare builds by alternating them run by run on the same fixtures, so both see the same load; report the control alongside. Callgrind instruction counts are unaffected by load.

### show_rows for the outline drops O(headers) per frame to O(visible)
**Context:** The outline `ScrollArea::show` iterated all of `tab.outline_headers` every frame; on a 100k-line doc with ~15k headers this dominated the right-panel cost.
**Fix:** Pre-compute `visible_indices: Vec<usize>` (skip collapsed-ancestor rows) once per frame, then use `ScrollArea::show_rows(ui, row_height, visible_indices.len(), |ui, range| ...)`. Outline rows have uniform height (fold indicator is 20px, others use `interact_size.y` which is also ~20px), so the row-height assumption holds.
**Gotcha:** MCP widget registration now only fires for actually-rendered rows. That's correct — off-screen widgets aren't testable via MCP anyway — but means a "register every fold indicator up-front" approach won't work if you ever need a registration of every row regardless of visibility.
**Files:** `src/main.rs` (`render_outline`)

### Lazy syntect: cache LayoutJob, key by content + theme + font size
**Context:** Syntect re-highlighted every code block on every paint (`egui_commonmark_backend/src/misc.rs:1209`). On a 100k-line doc with ~1500 code blocks this dominated first paint (~15 s of CPU) and continued to dominate during scroll.
**Fix:** `CommonMarkCache::syntax_layouts: HashMap<u64, LayoutJob>` keyed by hash of `(content, lang, theme_is_dark, mono_font_size, code_line_height)`. `CodeBlock::end` checks the cache before running syntect. Cache hit clones the stored LayoutJob (cheap — text + format ranges).
**Theme/zoom changes** key in new entries naturally because they're part of the key; old entries become dead weight until cache reset on file load. Bounded by unique-code-block count, typically <5 MB for real docs. LRU eviction is deferred until measured pathology.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs` (`CommonMarkCache::syntax_layouts`, `CodeBlock::end`)

### Removing a layout can move its cost to a galley-cache miss elsewhere
**Context:** Devlog 102. The table column optimizer spent 53 % of a table-heavy document's first frame in `wrapped_text_height`, laying cell text out at candidate widths.
**What happened:** replacing that layout with an exact row count left the profile unchanged (11.31 G → 11.32 G instructions). `cell_visual_lines` lays the same text out at the same width, and had cost 0.1 % only because egui's galley cache already held the galley `wrapped_text_height` had just built. Removing the first layout turned the second one into a miss, and it rose to 52 %.
**Rule:** in egui, a cheap layout call can be cheap only because something earlier in the frame laid out the identical job. Before removing an expensive layout, find every other call that lays out the same text at the same width; after the change, profile again rather than assuming the saving. The benchmark alone said "no effect" twice, and only the profile said why.
**A second trap from the same work:** a fast path for the easy case (cells that fit on one row) was exact and well tested, and answered 30 % of measurements, so it moved the total by 2 %. Count how often a shortcut fires on the real workload before building it.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`replay_wrap`, `wrapped_text_height`, `cell_visual_lines`), `docs/devlog/102-table-row-count-shortcut.md`

### Vertical-wheel → horizontal table offset must be modifier-gated
**Superseded by the egui 0.37 upgrade (devlog 089, 2026-11-13):** `forward_shift_wheel_to_horizontal_scroll` never acted. egui converts Shift+wheel into a horizontal delta during input processing (`InputOptions::horizontal_scroll_modifier`, default Shift, in 0.33 as in 0.37), so the helper's vertical delta was always 0 while Shift was held; the table's own `ScrollArea::horizontal` did the scrolling. Removed; `tests/shift_wheel_table.rs` pins Shift+wheel scrolling and plain wheel not scrolling, and goes red if egui's conversion is switched off.
**Context:** Issue #4 wanted wheel-over-table to scroll wide tables horizontally without grabbing the bottom scrollbar. The first shipped fix (`forward_wheel_to_horizontal_scroll`) redirected any hovered-table `smooth_scroll_delta.y` into `out.state.offset.x`. Issue #22 then reported that ordinary document scrolling nudged wide tables left/right whenever the cursor crossed one — the cost of the unconditional redirect was higher than the benefit. PR #23 removed the helper entirely.
**Current state (`forward_shift_wheel_to_horizontal_scroll`):** the helper is back but only acts when `ui.ctx().input(|i| i.modifiers.shift)` is true. Plain wheel always goes to the outer document scroller; Shift+wheel is the explicit opt-in for sideways table scrolling. Edge pass-through is preserved so Shift+wheel at the table's left/right edge keeps moving the page.
**Why the gate works:** Shift is unused elsewhere in the document scroller's wheel handling (Ctrl is taken by zoom), and aligns with the common browser convention of Shift+wheel for horizontal scroll. Users who don't know about it still get correct default behavior (#22); those who want #4's UX have a discoverable opt-in.
**Lesson:** when adding a "redirect" of an input that already has a default consumer, gate it on a modifier or another explicit signal — otherwise the redirect competes with the default for every event and the user perceives "input was eaten" or "the thing under my cursor moves when I didn't ask it to."
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`forward_shift_wheel_to_horizontal_scroll`, both table call sites)

### `delayed_events_list_item` must depth-track nested items
**Context:** v0.1.8 — `panicked at lib.rs:566 unreachable!()` in `List::start_item` when scrolling past a nested list in `show_scrollable`. Reproduced on `Recent-Changes.md` (7481 lines, 272 nested-list items).
**Root cause:** `delayed_events_list_item` at `egui_commonmark_backend/src/pulldown.rs:52-74` stopped at the **first** `TagEnd::Item`. For an outer item containing a nested sub-list, that's the *inner* item's close — the rest of the outer item (more inner items, the inner `TagEnd::List`, and the outer `TagEnd::Item`) leaked back to the outer `show()` event loop, where they were registered as `show_scrollable` split-points. On later paints the viewport-skip path landed iteration at one of those mid-list events; `CommonMarkViewerInternal::new()` produced a fresh `self.list` per frame, so `Tag::Item` hit `start_item` with an empty stack and panicked.
**Half-mitigation that didn't work:** the existing line 64-67 early-exit on inner `Tag::List` start; by the time it fired the renderer already had the inner level pushed and the leak was set up.
**Fix:** depth-track. Start depth at 1 (caller already consumed the outer `Tag::Item`), `Tag::Item` increments, `TagEnd::Item` decrements, return when depth ≤ 0:
```rust
let mut depth: i32 = 1;
let mut total_events = Vec::new();
for (_, (event, range)) in events {
    let is_item_start = matches!(&event, Event::Start(Tag::Item));
    let is_item_end   = matches!(&event, Event::End(TagEnd::Item));
    total_events.push((event, range));
    if is_item_start { depth += 1; }
    else if is_item_end { depth -= 1; if depth <= 0 { return total_events; } }
}
total_events  // EOF before balance — defensive, can't crash
```
**Apply to `delayed_events` (generic) too:** the same structural bug exists for nested blockquotes and nested def-list-definitions; it produces visible rendering glitches rather than panics (those containers don't have a stack that can be popped past zero). Deferred — track in `docs/devlog/027`.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`delayed_events_list_item`)

### Math-feature parser-options mismatch between `show()` and `show_scrollable()`
**Context:** Same panic class as the nested-list bug above. Even after depth-tracking was applied, a second independent path produced the same `lib.rs:566 unreachable!()` crash.
**Root cause:** `show()` parses with `parser_options_math(options.math_fn.is_some() || cfg!(feature = "math"))` (parsers/pulldown.rs:461). `show_scrollable()` parses with `parser_options_math(options.math_fn.is_some())` (parsers/pulldown.rs:565). md-viewer enables the `math` cargo feature, so the two parses produced *different* event streams for any document containing `$…$` (currency `$0.02`, env vars `${ENV}`, regex). Split-points were registered with indices into `cache.cached_events` (with-math, from `show()`); the viewport-skip path consumes `sc.events` (without-math, from `show_scrollable()`). The two indices diverge on real docs; iteration jumps to an unrelated event — often `Tag::Item` with no matching `Tag::List` start — panic.
**Fix:** mirror `show()`'s derivation in `show_scrollable()`'s parse so the two event streams are identical:
```rust
let math_enabled = options.math_fn.is_some() || cfg!(feature = "math");
sc.events = Parser::new_ext(text, parser_options_math(math_enabled)).into_offset_iter()...;
```
**Diagnostic that would have caught it sooner:** dump `sc.events[ev_idx]` for each entry in `sc.split_points`. If the kind is `Tag::*` (Start) rather than `Event::End`, the two parses have diverged — they were populated against different event streams.
**Better long-term:** consolidate the two parses into one source so the divergence can't reappear. An `Arc<Vec<…>>` shared field on `CommonMarkCache` would also save the duplicated event storage (~tens of MB on large docs).
**Done in devlog 110 (2026-11-21):** `parsed_events` is the only parse; `show()` and `show_scrollable` hold the same `Arc`, which `scrollable_and_bootstrap_share_one_parsed_stream` pins with `Arc::ptr_eq`. Measured on the 6 MB changelog: the second parse was 117–284 ms of time to first content and 34 MB of peak memory.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable` cache-population branch)

### Split-points must be gated on renderer container state
**Context:** Defense-in-depth for the two bugs above. Even with `delayed_events_list_item` correctly depth-tracking and the math options aligned, if a future helper leaks events back to the outer loop or a similar discrepancy appears, `show_scrollable`'s viewport-skip path can still land iteration mid-container — and the renderer state isn't replayed.
**Root cause:** `is_block_end_tag` accepts `TagEnd::Item`, `TagEnd::List`, etc. unconditionally as block-end sites. The push gate didn't check whether the renderer (after `process_event` ran) was *currently inside* a list/table/blockquote.
**Fix:** AND in the container-state check **after** `process_event` runs (since that's where the state updates):
```rust
let is_block_end = matches!(&e, Event::End(end) if is_block_end_tag(end));
self.process_event(ui, &mut events, e, src_span, cache, options, max_width);
let safe_for_split = is_block_end
    && !self.list.is_inside_a_list()
    && !self.is_table
    && !self.is_blockquote;
if safe_for_split && let Some(source_id) = split_points_id { /* push */ }
```
**Trade-off:** very long top-level lists (10k+ items) lose their internal split-points and fall back to bootstrap-full-paint for every viewport. Slow but correct — strictly preferable to a `unreachable!()` panic. Long-list virtualization (allow outer-`TagEnd::List` with paired `Tag::List` replay) is tracked as a future improvement in `docs/devlog/027`.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show`'s split-point push block)

### Slice-clone, not Vec-clone-then-skip
**Context:** `show_scrollable`'s viewport-clipped branch was cloning the entire parsed-events Vec every paint, then iterator-`skip`ping all but ~100 visible events. On a 29 676-event doc that was ~1565 µs/frame of allocation churn — ~9.4 % of a 60 fps frame budget — and the dominant component of "scroll feels laggy".
**Misleading initial framing:** an `Arc<Vec<…>>` wrap looks attractive — Arc::clone is O(1). But iteration still needs to yield owned events to `process_event` (which takes `Event` by value), so each event gets cloned during iteration anyway. Total clone work is unchanged unless `process_event` is refactored to take `&Event` (which cascades through `start_tag`, `end_tag`, `event_text`, etc. — a large refactor).
**Better insight:** `first_event_index` and `last_event_index` are computed *inside* the `show_viewport` closure from the binary-searched split-points. Move the clone inside the closure too and clone only the slice:
```rust
let range_end = last_event_index.min(scroll_cache.events.len());
let events_range: Vec<_> = if first_event_index < range_end {
    scroll_cache.events[first_event_index..range_end].to_vec()
} else {
    Vec::new()
};
// re-attach original indices for downstream consumers:
let iter = events_range.into_iter().enumerate()
    .map(|(offset, ev)| (offset + first_event_index, ev));
```
**Result:** 1565 µs → 8 µs (~196× speedup) on Recent-Changes.md. The slice-clone still clones the visible events but skips the ~29 500 we'd have thrown away. NLL releases the `scroll_cache` borrow before `process_event` re-borrows the cache mutably inside the loop.
**Gotcha:** enumerate's counter starts at 0; the original `skip(first_event_index)` preserved absolute indices. Need `.map(|(offset, ev)| (offset + first_event_index, ev))` to keep the `if i == 0 { ... }` bootstrap-newline gate working.
**Lesson:** before reaching for a refactor (Arc, RefCell, splitting cache layout), look at whether existing code is doing work that gets immediately discarded. *"Clone-then-skip"* is a smell.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable` viewport-clipped branch)

### `split_points` coord system: screen-y works, content-y conversion broke deep scrolling (REGRESSION TRACKING)
**Context:** Outline-click on a far heading lands the scroll target ~hundreds of px off. `pulldown.rs:486` and `:528` push split_points using `ui.next_widget_position()`, which returns **screen-y** coordinates. The skip-paint at `:701` and `:713` then compares those screen-y values against `viewport.min.y` (a content-y). At scroll=0 the two coord systems differ only by panel chrome height (~44px — small enough that outline-click is *slightly* imprecise but works); when the bootstrap is *forced* at non-zero scroll via `pending_scroll_offset.is_some()` clearing split_points, the new storage is at the scroll-shifted screen-y, off from content-y by the scroll amount. Subsequent skip-paints land at the wrong anchor.

**Attempted fix that regressed**: converting both `start_position` and `end_position` to content-y by subtracting `ui.min_rect().top()` at storage. This made outline-click land correctly. **BUT** it caused blank-content rendering at deep scroll positions in `full_width_content=true` mode on docs with mixed tables / code blocks / ASCII art. The cursor math after `allocate_space(first_end_position.to_vec2())` landed differently — apparently the consumer side wasn't fully content-y-aware, or there's a width-dependent layout interaction the fix didn't account for. Build at commit 4b13e25 had the content-y conversion; commit reverted in a follow-up. Lesson: the screen-y storage was a load-bearing pseudo-constant that other code paths depended on — full audit of all consumers needed before changing.

**Empirical evidence** (in-renderer DIAG_RENDER log on Recent-Changes.md):

| Path | Scroll | Title screen_y | Title content_y per fmla | Visible? |
|------|--------|----------------|--------------------------|----------|
| First bootstrap | 0 | 323 | 279 | ✓ mid-viewport |
| Wheel-scroll to 230 | 230 | 117 | 303 | ✓ visible |
| Forced bootstrap after outline-click | 229 | 118 | 303 | ✓ (this frame) |
| **Subsequent skip-paint** | 229 | **-67** | **118** | **off-screen above** |

Same scroll=229, but the skip-paint after an outline-click renders title 185px higher than the same scroll position via wheel — because the split_points used by the skip-paint were stored at scroll=229 with screen-y values.

**Pragmatic fix shipped (the one-line removal):**
The pending_scroll_offset invalidation block (lines 630-634 area) previously cleared `sc.split_points` in addition to `sc.page_size = None`. The page_size clear forces bootstrap to fire; the split_points clear was THERE to re-populate them with the new scroll's positions. Removing the split_points.clear() means:
- `page_size = None` still forces bootstrap → all events painted → header / search positions recorded.
- The push-site dedup-by-event-index in `show()`'s loop keeps the existing (good, scroll=0) split_points intact during the forced re-bootstrap.
- Subsequent skip-paints use the consistent original values, so partition_point and allocate_space math stays correct.

Verified: outline-click on far heading lands the heading at viewport top; scroll-up after outline-click no longer leaves blank space at top; search Ctrl+F + Enter still works (bootstrap still records active_search_y).

**Known remaining edge case** (acceptable, documented):
When the user changes layout_signature (Ctrl+/-, theme toggle, window resize) while scrolled deep, the *layout_signature change* branch (above) clears split_points (correctly — they're for the old layout). The next paint is a bootstrap at the user's current non-zero scroll, repopulating with new bad screen-y values. Outline-click after that scenario will be off until the user scrolls back to top and the original bootstrap-style split_points are re-established. Workaround: scroll to top before zooming/theming. Real fix requires the deeper coord-system work tracked below.

**Open future work:**
1. Audit ALL split_points consumers to confirm whether they interpret values as screen-y or content-y. The `allocate_space(first_end_position.to_vec2())` call at `:737` advances the cursor by Y; the right value depends on whether the cursor's reference frame uses screen-y or content-y semantics. Compile-time enforcement of the coord system (newtype wrapper around `f32`) would prevent future regressions.
2. Alternative outline-click fix: avoid forced bootstraps at non-zero scroll. E.g., scroll-to-zero, run bootstrap, then snap back to target scroll. Costs two extra frames but the split_points stay valid forever, including across layout_signature changes.
3. Alternative fix: store the bootstrap scroll alongside each split_point (4-tuple instead of 3-tuple), have skip-paint compensate via `end.y - bootstrap_scroll + viewport.scroll`. More complex but doesn't change semantic.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (the pending_scroll_offset invalidation block + the `show` split-point push at lines 486 + 528)

### `layout_signature` must quantize floats — sub-pixel jitter caused massive jitter on slow CPUs
**Context:** On T470 (i5-7200U, 2 cores), scrolling a 3800-line doc with embedded images felt extremely janky — visible stuttering, dropped frames throughout the first ~30 seconds. Measured with per-frame timing eprintln: **32 full bootstraps** fired during 30s of scrolling, each taking 100-800 ms on T470 (vs 5 ms for skip-paint). After ~30s, things settled and steady-state was sub-millisecond per frame.

**Root cause:** `compute_layout_signature` at `pulldown.rs:336` hashed `f32.to_bits()` of `ui.available_width()`, body font height, and monospace font height. Async image loading and font fallback resolution caused these floats to fluctuate by *sub-pixel amounts* every frame. Since `to_bits()` exposes every bit, even a 0.0001-px change flipped the hash, invalidating `split_points` + `page_size` → next paint routed to bootstrap branch → ~14k events re-iterated → 100-800 ms wasted. After all images finished decoding (~30s on slow hardware), the floats stopped fluctuating, signature stabilized, skip-paint resumed.

**Empirical evidence:** with quantized signature, same workload on same T470:
- Bootstraps during 30s scroll: 32 → **1**
- SLOW frames: 35 → **1** (just the unavoidable initial-load frame)
- Steady-state frame time: 100-800 ms → **0.4-1.1 ms**

**Fix:** quantize the float inputs before hashing — round width to nearest pixel (`(w.round() as i32).hash(&mut h)`), round font heights to 0.1 px (`((h*10.0).round() as i32).hash(&mut h)`). Real changes (window resize, zoom, theme toggle) shift the int bucket by enough to invalidate; sub-pixel async-load jitter stays in one bucket.

**Lesson:** `f32.to_bits()` is a footgun for cache-keys in immediate-mode UI. Float values participating in layout will fluctuate sub-pixel between paints whenever ANY async resource loads (images, fonts, possibly even GPU pipeline first-frame compilation). Quantize to a granularity that matches the layout's actual sensitivity.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`compute_layout_signature` at line 336)

### content_h-drift detection needs HYSTERESIS, not bucketing
**Context:** After the quantize-layout_signature fix above, scrolling still showed empty viewport edges. Diagnostic logs revealed split_points stored at the initial bootstrap had stale y values — async image loading after the initial paint had shifted blocks down (~1100 px by the time the user scrolled to mid-doc on a 14k-event changelog).

**First attempt that didn't work**: fold the previous frame's `content_size.y` into `layout_signature`, bucketed at 1024 px. The intent was that when async loads grew content significantly, a bucket boundary crossing would trigger ONE re-bootstrap with refreshed positions.

**Why it failed**: egui's `ScrollArea::show()` (bootstrap path) and `ScrollArea::show_viewport()` (skip-paint path) report `content_size.y` differing by ~44 px (panel chrome offset) for the same content. Any quantization that puts those two values in adjacent buckets enters a perpetual bootstrap loop: bootstrap reports 146916 → bucket A; next skip-paint reports 146960 → bucket B; bucket mismatch → invalidate → bootstrap reports 146916 → bucket A; ... forever. Measured 76 bootstraps in a 30-second test on T470.

**Fix**: replace bucketing with **absolute-drift hysteresis**. Track `bootstrap_content_h` on `ScrollableCache` — the content height captured at the most recent bootstrap. Each paint, compare `|last_content_h - bootstrap_content_h|` against `CONTENT_H_DRIFT_THRESHOLD = 1024.0`. Only when the drift EXCEEDS the threshold do we invalidate split_points. The 44-px egui oscillation falls under the threshold; real image-load growth (typically thousands of px on a content-rich doc) exceeds it once, triggers ONE re-bootstrap, then the new baseline stabilizes.

**Empirical evidence** (same T470 + same 7-step scroll test, comparing the two approaches):

| Approach | Bootstraps | Slow frames | Visual artifacts |
|---|---|---|---|
| Quantize-bucket only (round to 1024) | 76 | 77 | empty viewport edges |
| Quantize + abs-drift hysteresis | **2** | **3** | none across 7 screenshots |

The 2 bootstraps are the initial paint + one image-load convergence. After that, drift stays under threshold for the remainder of the session.

**General lesson**: when a fluctuating value drives cache invalidation, NEVER use round/floor bucketing if the fluctuation amplitude is comparable to the bucket size. Use a Schmitt-trigger-style threshold (only flip state if change exceeds a hysteresis band wider than the noise). Bucketing fails on values that sit exactly at a boundary; hysteresis is unconditionally stable.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (drift check in show_scrollable's invalidation block, `CONTENT_H_DRIFT_THRESHOLD` constant), `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`bootstrap_content_h` field on ScrollableCache)

### Skip-paint's `out.content_size.y` is unreliable — don't feed it to drift detection, AND clamp scroll against it
**Context:** With hysteresis-drift detection working for the 44-px egui-internal oscillation (entry above), a separate failure mode appeared on the Dockerfile Deep Dive doc (1574 lines, mixed code blocks + tables): panel flickered between blank and rendered with weird styling when scrolling deep. The hysteresis fix prevented the bucketing oscillation but didn't address THIS pattern.

**DIAG data** (619 bootstraps in 30 s of scroll, vs the previous fix's 2-3):
```
[SKIP_END] scroll=30911 content_h=62527 drift=27966    ← skip-paint reports double the real content_h
[BOOT]     scroll=30924 content_h=34539 first_sp_y=-30846  ← invalidation fires → bootstrap at non-zero scroll
[SKIP]     vp=[30924,31648] evt=[2503,2514]/2514 sp_y=[3612,0]  ← new split_points have garbage screen-y
[SKIP_END] scroll=2948 content_h=3672 drift=-30867     ← scroll bounced back, content_h collapsed
[BOOT]     scroll=2954 ...
... 600+ more ...
```

**Why content_size.y inflates to ~2×:** `show_viewport`'s closure does `ui.set_height(page_size.y)` (sets minimum) then `ui.allocate_space(first_end_position.to_vec2())` (advances cursor by `first_end_position.y` which is the stored split_point y, e.g. 30775 at deep scroll). The two together extend the inner UI's content size past `page_size.y`. egui reports `out.content_size.y = first_end_position.y + rendered_events_height + chrome ≈ 68246` when real content is ~34604.

**Two cascading failures from that one inflation:**
1. **Drift-detection death spiral.** The inflated 68246 vs the bootstrap 34608 produces drift ≈ +33000, way past the 1024 hysteresis threshold → invalidate split_points + page_size → re-bootstrap fires at the current non-zero scroll → bootstrap repopulates split_points with screen-y values that include the negative scroll offset (e.g., `first_sp_y=-30846`) → the next skip-paint's `partition_point` against these garbage y-coords picks events from the END of the doc instead of the middle → renders ~10 events when it should render ~100 → content_size.y now collapses to a few thousand → drift spikes the other way → re-bootstrap fires again. Steady-state of ~20 BOOT cycles/sec. User sees flicker + scrambled rendering.
2. **Scroll-overshoot blank panel.** Even without invalidation firing, the inflated content_size.y lets egui's ScrollArea accept scroll offsets up to `content_size.y - viewport_height ≈ 67500` — much larger than the real maximum (real_content - viewport ≈ 33880). User wheel-scrolls past 33880, the viewport falls into the "phantom" lower half of the inflated content where no events render → blank middle panel.

**Fix (two complementary one-liners; both are required):**
```rust
// Skip-paint exit:
// 1. Do NOT update last_content_h from out.content_size.y.
//    last_content_h is set only by bootstrap. Drift detection then
//    compares bootstrap-to-bootstrap content_h only, never false-positives
//    on skip-paint's inflated value.
// (the previous `scroll_cache(cache, &source_id).last_content_h = out.content_size.y;` line is removed)

// 2. Clamp scroll against the bootstrap-authoritative `page_size.y`.
let real_max_scroll = (page_size.y - out.inner_rect.height()).max(0.0);
if out.state.offset.y > real_max_scroll {
    let mut state = out.state;
    state.offset.y = real_max_scroll;
    state.store(ui.ctx(), out.id);
    ui.ctx().request_repaint();
}
```

**Empirical verification** (T470, Dockerfile Deep Dive, 350-wheel-deep scroll test):

| Build | BOOT count | Max content_h seen | Max scroll | Flicker |
|---|---|---|---|---|
| Pre-fix (hysteresis only) | **619** | 62527 | 34030 (overshoot) | Yes, ~20 cycles/sec |
| Fix 1 only (no drift signal from skip) | 3 | 68246 | 34030 (still overshoots) | No, but blank at scroll>33880 |
| Fix 1 + Fix 2 (clamp) | 3 | 68246 | 34022→clamped to 33880 | No |

**Verified under the condition it defends against, 2026-09-07.** The clamp was
added from a failure trace; nobody had since watched it work while the document
actually shrank underneath a deep offset. A fixture of eighty 12000×120 noise
PNGs (4 MB each, incompressible so decode costs real time, wide-and-flat so each
renders ~4 px against a ~160 px placeholder reservation) collapses the document
as rows finish decoding:

| | |
|---|---|
| extent | **21973 → 14464 → 12631**, a 43 % collapse |
| viewport bottom at those transitions | 8430, then 8585 — deep, not at the top |
| deepest viewport bottom over the run | **12631** |
| smallest extent over the run | **12631** |

The offset tracks the shrinking document exactly to its new end and never past
it — the two extremes are the same number. Over 1767 instrumented frames,
`MDV_DIAG_SPLIT` reported zero offset-exceeds-extent frames and zero degenerate
slice ranges.

Two traps on the way to that fixture, both worth avoiding next time: small local
images do not work at all (a 296-byte PNG is decoded before its row is painted,
so the placeholder phase never persists), and *large square* images make the
document **grow** rather than shrink — 2600×2600 noise took it from 16020 to
38482, the wrong direction entirely. The reservation is
`column_width.min(line_height * 8.0)`, so the image must render *shorter* than
that to shrink anything.

**General lesson:** when one stored quantity is the authoritative source of truth (here: `page_size.y` from bootstrap), don't let derived/observed values from a different code path (here: `out.content_size.y` from skip-paint) feed back into anything that affects state. Treat the skip-paint output as a paint-only artifact, not a measurement.

**Why simpler alternatives don't work:**
- Removing `ui.allocate_space(first_end_position.to_vec2())` — events would render at content-y=0 in the inner UI, but the scroll position math expects them at first_end_position.y. Content would appear pinned to the top regardless of scroll.
- Replacing `set_height` with `set_max_size` — egui doesn't enforce strict max on Ui sizing; widgets that exceed allocation just overflow.
- Setting `state.offset.y` clamp BEFORE rendering — would clamp every frame even when content_size.y is accurate, breaking edge cases (e.g., during a real layout_signature change). Post-render clamp keeps the per-frame invariant correct.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (skip-paint exit block in `show_scrollable`)

### Skip-paint virtualization had unfixable-in-band layout bugs; disabled in favor of always-bootstrap
**Context:** Session 029 — user reported persistent flicker + wrong spacing + code-block indentation shifted right during scroll on T470, even after fixes B+C+D from the previous LESSONS entry. DIAG showed the renderer was in steady state (no death spiral, no clamp firing, drift = 0) yet the visual output was wrong.

**Root cause** (three compounding bugs):
1. **Orphaned `Start` events**: `show_scrollable`'s slice often started at an `End(SomeBlock)` event whose matching `Start` was outside the slice. That block then didn't render. `allocate_space` advanced the cursor past where the block *would have been*, so subsequent events still landed at their bootstrap-relative y — but the missing block left a visual hole. When the hole intersected the viewport: blank patches.
2. **`content_size.y` inflation** (already covered in prior LESSONS entry but persists): skip-paint reports content height up to 2× the real value. Even with the post-render clamp from session 028, ScrollArea's internal max-scroll math accepts overshoot before the clamp can fire next frame.
3. **Container state at slice boundary**: existing gate excluded list/table/blockquote split-points, but not code-block end split-points or def-lists. Slicing mid-container left renderer state empty for that block.

**Why patches B/C/D didn't fully resolve it:** they addressed symptoms (drift false-positives, scroll overshoot, horizontal allocate_space leak) without touching the underlying slice-orphan-Start mechanic. Visual rendering was correct at *steady-state* scroll positions where the slice happened to start at a clean boundary, but the boundary shifted with every wheel event during motion, hitting bad positions frequently enough to be perceived as continuous flicker.

**Fix shipped:** force `show_scrollable` to always run the bootstrap path (`ScrollArea::show(...)` rendering the full event stream in order). Skip-paint code preserved as `unreachable!` for future restoration. Performance measured on T470:

| Doc | Events | avg paint | FPS |
|-----|--------|-----------|-----|
| Tiny | 348 | 1.2 ms | 800+ |
| Dockerfile (1574 lines) | 2,514 | 5.7 ms | 175 |
| Medium synth | 3,453 | 11.4 ms | 88 |
| Large synth (7k lines) | 20,703 | 39.0 ms | 26 |
| Huge synth (36k lines) | 103,503 | 229 ms | 4 |

Smooth ≤ ~3k events; borderline ~5–10k; laggy ~20k; near-unusable at 100k. Acceptable for typical personal use; future skip-paint rewrite needed for docs over ~10k events. Design plan in `docs/devlog/030-skip-paint-investigation.md` — three options ranked by cost.

**General lesson:** when adding a "fast path" that depends on stateful renderer behavior, make sure the fast path either replays the state or starts only at strict state boundaries. The original `show_scrollable` did neither: it iterated events from an arbitrary index assuming the renderer was "fresh," but the renderer's state (heading accumulators, list-depth, code-block accumulation) requires Start events to make End events meaningful. The slicing assumption was wrong from the start; the bandaids stacked up across multiple LESSONS entries before this one didn't address it.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable` early return to bootstrap path), `docs/devlog/030-skip-paint-investigation.md`

### record_header_content_y_if_absent caused outline-click overshoot on disable-virtualization builds
**Context:** Right after the disable-virtualization fix above, outline-click landed each header progressively further below the viewport top — the deeper the header in the doc, the larger the overshoot. Scrolling itself was now perfect; only the click target was wrong.

**Root cause:** Headings record their content-y position via `cache.record_header_content_y_if_absent(&key, content_y)`. The `_if_absent` semantic pins the first paint's value. The FIRST paint happens before async font fallbacks (Noto family for non-ASCII glyphs) finish loading. Slightly different font metrics on first paint → slightly different text widths → slightly different line wrapping → cumulative content_y values diverge from the post-settle layout. Each heading's stored y is *less* than the actual y by an amount proportional to how many wrap-affected lines preceded it. Outline click reads the stored y and scrolls to `y - 50`; the actual heading is at the LATER, larger y, so the scroll target is too small and the heading appears below the viewport top.

**Fix:** change to `cache.record_header_content_y` (no `_if_absent`). Every paint refreshes the recorded y with the current layout. Once fonts settle, subsequent paints write the correct values. Click reads the current correct value.

**Why `_if_absent` existed:** the prior author intended "pin the first sighting so click targets are stable." Stable but stale. The right trade-off here is "always fresh," especially since the disable-virtualization fix means every paint records every heading anyway — cost is negligible.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`TagEnd::Heading` handler — line ~1587)

### `record_active_search_y_viewport` keeps firing for off-screen matches once virtualization is disabled
**Context:** Issue #19 — with the find bar open, wheel-scrolling away from the active match snapped back to it every frame. Esc to close the find bar restored scrolling. The corrective scroll block in `render_tab_content` (the one that uses `cache.active_search_y()` to snap precisely to the active match) was re-firing every frame.

**Root cause:** Two facts compounded.
1. `record_active_search_y_viewport` is called by the renderer for every Active highlight segment it walks past (`crates/egui_commonmark/.../pulldown.rs:1372`). egui's clip rect culls *painting*, not widget layout — the renderer's event loop runs `record_*` for off-screen matches just like on-screen ones. So `cache.active_search_y()` returns a fresh, accurate value every frame for as long as the active match exists.
2. With virtualization disabled (commit `21d43c5`), the renderer walks the entire event stream every paint. The pre-virtualization version only walked the viewport slice, so off-screen matches didn't re-record — `active_search_y` went stale once you scrolled past, and the corrective block effectively self-disabled.
3. The corrective block in `render_tab_content` had no guard for "user just scrolled" — it only checked `if let Some(actual_y) = tab.cache.active_search_y()`. Permanent snap-back loop as soon as the user's wheel moved the match out of viewport.

**Fix:** one-shot `correct_active_search_pending: bool` on `Tab`. Set by `scroll_to_active_match` (called from `jump_match` / `maybe_rebuild_search` / search-open). Gates the corrective block, which clears the flag after running once. Two-stage scroll still converges in 1–2 frames after a jump; subsequent frames have flag=false so the block no-ops on user wheel.

**Pre-existing pattern this mirrors:** the outline-click corrective uses `tab.pending_header_click_key.take()` — the `Option<String>` is consumed on first read for the same one-shot semantics. The search-corrective could have used `Option<()>` but a named `bool` reads better.

**Empirical evidence** (Xvfb + `xdotool` 500 wheel-down events on `/tmp/search-repro.md`):

| Build | Net scroll (500 wheel-downs) | FIRING events |
|---|---|---|
| Pre-fix (`active_search_y` always fresh) | 16 px | 213 |
| Fix (one-shot guard) | ~2 800 px | 0 (after initial paint) |

**General lesson:** when a "side path" caches values mid-render for downstream consumers (here, `active_search_y` for the corrective scroll), audit ALL the code paths that *populate* the cache when you change rendering behavior. The disable-virtualization fix in `21d43c5` was correctness-first for paint, but it silently changed the semantics of `active_search_y` from "valid while visible" to "valid forever," and the corrective block was implicitly assuming the old semantics.

**Files:** `src/main.rs` (`Tab.correct_active_search_pending`, `scroll_to_active_match`, `render_tab_content` corrective block), `docs/devlog/031-search-scroll-lock.md`

### `add_space` in a wrapping row is horizontal, and widens everything after it
**Context:** #236. With Full Width off, every paragraph after a display formula wrapped 8 px past the reading column, for the rest of the document.
**Root cause:** the display-math arm wrapped its `vertical_centered` image in `ui.add_space(8.0)`. The renderer's ui is a horizontal wrapping layout, so both gaps were horizontal: the trailing one pushed `max_rect().right()` from 800 to 808 and later rows wrapped against it; the leading one moved the formula 4 px off-center. Neither ever added vertical space.
**Fix:** remove them; the `newline` calls around `DisplayMath` already separate the formula vertically.
**Diagnostic:** print `ui.max_rect()` before and after the suspect block. The first guess (box sized from ambient width) was wrong, and a red test plus that one probe showed it in a single run.
**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/misc.rs` (`render_math_with_layout`), `crates/egui_commonmark/egui_commonmark/tests/centered_column.rs`, `docs/devlog/088-display-math-column.md`

### List-item block widgets need explicit wrapped-row boundaries
**Context:** Issue #44 — fenced code blocks inside unordered, ordered, and nested list items overlapped text immediately before or after the block.

**Root cause:** List-item content renders in an egui horizontal wrapped row. A fenced code block is a block widget, but entering and leaving `Tag::CodeBlock` did not end that active row. Adjacent text and the block could therefore occupy the same layout row.

**Fix:** Call `ui.end_row()` immediately before starting and after finishing a code block, gated by `self.list.is_inside_a_list()`. The gate leaves top-level code-block layout unchanged.

**Fixture gotcha:** Markdown indentation does not guarantee a sibling block. This ending:
```markdown
    NESTED_AFTER
  OUTER_AFTER
```
parses as one nested paragraph with a `SoftBreak`, so same-row placement is valid. To test return to outer list depth, use an actual outer sibling item:
```markdown
    NESTED_AFTER
- OUTER_AFTER
```
Do not change renderer soft-break behavior to satisfy a fixture whose syntax expresses one paragraph.

**Paragraphs too (devlog 133):** the same row swallowed a list item's second paragraph, and a paragraph after a nested list. `Tag::List` turns the paragraph newlines off, and `paragraph_end_spacing` is horizontal space in that row. `Tag::Paragraph` now ends the row with two `newline(ui)` calls (the top-level closing and opening pair) when the cursor is not at the flow's left edge. That cursor test needs no per-item state: an item's first paragraph and one after a code block already start at the edge. Keep the list gate: a footnote definition's text is meant to sit on its number's row, which also leaves the cursor off the edge.

**Testing technique:** Inspect final-pass painted `Shape::Text` rectangles and assert strict top-to-bottom ordering. Response height alone can miss overlap. Keep one `CommonMarkCache` across render passes so tests match production cache lifetime and egui layout can settle.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `crates/egui_commonmark/egui_commonmark/tests/wrapping.rs`, `docs/devlog/043-list-code-block-layout.md`

### Viewport slices must reproduce the bootstrap's layout exactly
**Context:** Issue reported after #96 landed on main: on a document with a long table, scrolling stopped at the end of the table, everything below it (math, CJK, code blocks) rendered blank, and the table itself sat shifted to the right.

**Root cause:** three independent divergences between the bootstrap pass (which measures `page_size` and records `split_points`) and the slice pass (which paints every later frame). All three are the same mistake in different clothes — the slice deriving something for itself instead of reproducing what the measuring pass did.

1. **Recomputed column.** The slice called `options.max_width(ui)` against its own `Ui`. The bootstrap and viewport passes reserve scrollbar space differently, so the slice wrapped content at a different column than the pass that measured the document.
2. **Squeezed rect.** The slice was bounded to a fixed-height rect (`slice_top..=slice_bottom`). Content needing more room overflowed the `Ui`, which inflated the reported extent and let the scroll offset run past the real document — the "stuck with a blank page below" symptom.
3. **Line state never reset.** The paint loop cleared `should_not_start_newline_forced` on `index == 0` only. A slice starting at event 868 never sees index 0, so the flag stayed set, the slice's first block did not open its own row, and it was placed after the leading inline space. That was the 44px horizontal shift — a two-line cause with a purely visual symptom.

**Fix:** record the content column (`ContentGeometry { width, left_offset }`) in the bootstrap pass that produces `page_size`, and have slices reuse it verbatim; make the slice rect zero-height so it grows with its content exactly like the bootstrap's `allocate_ui_with_layout(vec2(max_width, 0.0), ..)`; and key the line-state reset off the slice's first event instead of event 0.

**Do not "fix" this by disabling slicing.** That was tried first and does work — main shipped that way before #96 — but it costs a full paint every frame (measured 2.3 ms sliced vs 22.7 ms full on a 59 574 px document, ~10x).

**This bug is not reachable from the crate's headless tests.** Five formulations were tried — a forced-bootstrap reference frame (`pending_scroll_offset` clamps the offset, so the frames compare at different scroll positions), storing `ScrollArea` state directly (does not move the offset at all in a headless pass — a test doing this silently compares two frames at the top and passes on anything), leftmost-text-on-screen (table cells are legitimately inset from the table frame, so the metric mixes content kinds), a wheel-driven table-cell column comparison, and finally the same with the `math` feature plus md-viewer's own `table_max_width`/`default_width` options. Every one passed on the visibly broken build. The slice path *is* exercised there (1 bootstrap + 14 slice frames), so the harness is not bypassing the code; the shift appears to need md-viewer's real font stack, which the crate's test build does not load. `scripts/visual-regression.sh` covers it instead — verified to exit 1 on the broken build (38 px shift detected) and 0 on the fix.

**#96's own test enshrined the bug.** `deep_scroll_keeps_content_extent_and_paints_visible_text` asserted the extent stays within 1 px, which was true only because the broken code *pinned* the extent to one bootstrap measurement — the very mechanism that made the document unreachable. Both its assertions (stable extent, some text painted) remain true of content painted in the wrong column. The bound is now 32 px, loose enough for a live-laid-out slice settling a few pixels past the measurement, tight enough to catch a slice at the wrong column (which moved it by thousands).

**Xvfb harness pitfalls** hit while proving this out, all of which silently produce wrong evidence:
- `pkill -f md-viewer` does not match a binary copied to another name (`mdv-fix`, `mdv-stock`). Eleven instances accumulated across runs; **screenshots of an obscured X11 window return the overlapping window's pixels**, so captures were mixing builds. Match process *names*, and assert exactly one window exists.
- A `pkill -f` pattern that appears in the script's own command line kills the script itself.
- md-viewer persists scroll position, so a second run starts where the last one ended. Isolate `XDG_DATA_HOME`/`XDG_CONFIG_HOME` per run.
- A backgrounded `Xvfb &` inherits stdout and holds the pipe open, so `script.sh | tail` hangs forever waiting for EOF. Redirect it.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`ContentGeometry`), `crates/egui_commonmark/egui_commonmark/tests/wrapping.rs`, `crates/egui_commonmark/egui_commonmark/tests/slice_perf.rs`, `scripts/visual-regression.sh`, `docs/devlog/055-viewport-slice-layout.md`

### Making a block's height depend on ambient width breaks viewport-slice selection
**Context:** #166 fixed a frontmatter value being clipped mid-word by changing one line — `ui.label(value)` to `ui.add(egui::Label::new(value).wrap())`. It shipped. It caused #167: at a 1040 px window the *entire document below the frontmatter table stopped painting*.

**What the fix traded away.** Clipping is cosmetic and local — one value is cut, everything else renders. The regression is total: the outline still lists later headings and the scroll thumb still reports a long document, but the pane below the first paragraph is blank. A worse bug in every respect, shipped to fix a smaller one.

**Mechanism, measured.** `split_points` record each block's start/end y during the bootstrap pass; the slice path then selects an event range with `partition_point(|(_, start, _)| start.y <= viewport.max.y)` and takes `split_points[below + 1]`. With `.wrap()`, the frontmatter block's height became a function of whatever width the *ambient* `Ui` happened to have, and the bootstrap pass's width differs from the paint pass's. At 1040 px the block was recorded 1103 px taller than it painted, which pushed every later split point past the viewport bottom:

| build | window | `sp[0] end.y` | `below` | `last_ev` | content |
|---|---|---|---|---|---|
| with #166 | 1040 | **1336** | 1 | **11** | missing |
| with #166 | 1080 | 236 | 6 | 63 | complete |
| #166 reverted | 1040 | **214** | 6 | 63 | complete |

Deterministic: at 1040 the last of 203 frames was byte-identical to the first, so the recorded values never converge.

**The precise irony.** #166 also *deleted* a computation that bounded the value column against the widest key, on the grounds that `.wrap()` alone sufficed. It did suffice visually, at the one width tested. That bound was what made the block's height a function of the passed `max_width` — which `ContentGeometry` (#96) guarantees is identical in both passes — rather than of ambient width. Removing it is what coupled height to the pass.

**General lesson:** in a renderer with a measure pass and a paint pass, *any* widget whose height depends on ambient available width is a latent slice bug, because the two passes do not have the same ambient width by construction. Wrapping is the common way to introduce that dependency. Bind the wrap to a width the two passes provably share, or reserve the height explicitly. Same family as #116 (`parse_row` leaking a structural event into the paint pass only) and #129/#131 — measurement and paint disagreeing, with the cause in neither of them.

**And the diagnostic that settled it in minutes:** `MDV_DIAG_SPLIT=1` dumping the split-point table plus both `partition_point` results. `MDV_DIAG_SLICE=1` reported *zero* off-screen placements in both the working and broken runs — a true negative that correctly excluded the placement hypothesis and pointed at range selection instead. Both probes report every frame, which is why their silence carried information.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`render_frontmatter_table`), `docs/devlog/064-frontmatter-wrap-revert.md`, issues #166 / #167

**Resolved** by bounding the value column against the measured key width and
`max_width` (devlog 065). The bound also fixed a second symptom the original
#128 report never mentioned: because the oversized block widens the *content
column for the whole document*, the prose of every later block was clipped too
— visible at 1200 px as "md-viewer rende…". A frontmatter document now lays out
identically to the same document with the `---` block removed.

**The test lesson from the fix is worth as much as the fix.** Two of the three
assertions first landed in a regime where they could not fail: at a 700 px
content column the fixture value *nearly* fits on one line, so `rows > 1` broke
on the fixed build and the content-column assertion **passed on the broken
one**. Narrowing to 400 made both detect the defect, the second one reporting
`657.06 > 400`. That is #166's mistake committed a second time, three days
later, by the same author — caught only because the control run is now
mandatory rather than optional.

### An option-gated render path makes a test measure something else entirely
*Part of the family indexed under "Before trusting a check, ask which way it cannot fail".*
**Context:** Regression test for the #166 frontmatter clipping fix (since reverted — see the entry above — but this lesson is independent of that outcome).
**Problem:** The test passed identically before and after the fix, so it was worthless as a guard. `CommonMarkOptions::render_frontmatter` defaults to `false` and gates **both** parsing and rendering: `latex_delimiters::parse_events` only enables pulldown-cmark's metadata-block option when it is set. The shared `render_geometry` test helper never enabled it, so a `---` block parsed as an ordinary paragraph. Ordinary paragraphs wrap on their own, so the assertions were satisfied by content that never reached `render_frontmatter_table`.
**Fix:** a helper variant that turns the option on, plus an assertion *inside* the test that the table was actually rendered:
```rust
assert!(
    painted.iter().any(|t| t.text.contains("abstract")),
    "frontmatter table was not rendered; the test would prove nothing: {painted:#?}"
);
```
**General lesson:** when a feature sits behind a default-off option, a test that does not enable it does not fail — it silently exercises the fallback path and reports success. Shared render helpers are where this hides, because the option is set by the *application*, not the helper. Two defenses: assert a marker only the intended path can produce, and never trust a test that has not been observed red. Same family as the #157 fixtures that all landed in the excluded dense regime, and the #115 control run against a stale `main`.
**A caveat this episode adds:** the corrected test *was* observed red, and the fix it guarded was still wrong. A test proven to detect the bug it targets says nothing about what else the change breaks. Being red-then-green is a floor, not a ceiling.
**Files:** `crates/egui_commonmark/egui_commonmark/tests/wrapping.rs`

### The Xvfb guards outlive no wrapper that reaps its process group
**Context:** running `scripts/scroll-regression.sh` as the pre-tag check for 0.2.0.
**Problem:** the walk takes 10–40 minutes. Four attempts died partway — at 24, 56, 76 and 98 of 151 frames — each leaving an empty log and no verdict. Backgrounding, `setsid`, and a foreground call with a long timeout all failed the same way: the agent harness reaps the process group when the invoking call ends, and `setsid` did not save it.
**Two false readings this produced,** both of which had to be caught before they became claims:
- An exit code of 1 with **no output at all** looks like a FAIL. It was a truncated run. A guard that reports nothing has not reported a failure.
- One attempt left an orphan still running, so the next attempt started a **second** guard on the same display. Two instances fighting over one X server produce results that are not evidence of anything.
**Fix:** detach from the caller entirely with a transient unit, which survives the harness:
```bash
systemd-run --user --unit=mdv-scrollguard --collect \
  --working-directory="$PWD" --setenv=MDV_DISPLAY=96 \
  --property=StandardOutput="file:/tmp/guard.log" \
  --property=StandardError="append:/tmp/guard.log" \
  /bin/bash ./scripts/scroll-regression.sh
```
Poll `systemctl --user is-active <unit>`; read the verdict from the log and `ExecMainStatus` when it goes inactive. Both guards then completed on the first try — scroll PASS (bottom at frame 68 of 150, the documented value for that fixture, which is itself evidence the walk traversed the document), visual PASS (`left_edge` 230–236, a 6 px spread against the 12 px bound from #165).
**A second harness trap in the same session:** do **not** pre-start an Xvfb on `MDV_DISPLAY`. The scripts start their own and kill it by PID on exit; a server already sitting on that number collides, and the run dies with `Killed` and no verdict. That cost one of the four attempts and briefly looked like a defect in the guard.
**Third trap, 2026-11-14:** never run two copies of the *same* guard at once, even on different `MDV_DISPLAY`s. Each script uses a fixed `TAG` (`visreg`, `scrollreg`) for its profile, frame and screenshot paths under `/tmp`, so a branch run and a control run started together read each other's captures. Both reported PASS with identical numbers, which is what gave it away. Run them one after another in a single unit.
**Fourth trap, 2026-12-06:** the document's folder is the window's Explorer root. Until devlog 220 the generated fixture sat straight in `/tmp`, so every run scanned all of `/tmp` (1,338 folders on this machine) and walked its notes for the outline's backlinks while the frames were captured, and each run left its fixture there for the next one to scan. A folder that appears in `/tmp` mid-run changes the window; one such run reported a false STUCK. The fixture now lives in a folder of its own that the EXIT trap removes. A document passed to a guard as an argument brings its folder along: keep it in a small one.
**General lesson:** a long-running verification must be detached from whatever invoked it, or its result is a function of the caller's lifetime rather than of the code under test. And when a guard produces no output, the correct reading is "did not run", never "passed" and never "failed".
**Files:** `scripts/scroll-regression.sh`, `scripts/visual-regression.sh` (both now carry this in their usage header)

### Startup timings on a shared machine: compare phases, interleave builds
**Context:** Measuring devlog 100 (lazy fallback fonts) against main on a desktop with a load average of 16–40 from unrelated jobs.
**Problem:** the total from launch to first content frame moved by ±300 ms between runs of the *same* binary. Almost all of that was window and GL context creation before `MarkdownApp::new` (71–509 ms on llvmpipe under load), which the change does not touch. Read as totals, the branch looked 325 ms slower on the README, and the comparison was noise.
**Fix:** stamp phases from a process-start `Instant` (`main`, `MarkdownApp::new` start and end, first frame, first content frame) and compare only the phases the change can affect. Run the two builds alternately, run by run, in one detached unit, so load drifts hit both equally. Report the fastest run beside the median. The fastest is the closest to an idle machine.
**Cold cache without root:** `posix_fadvise(fd, 0, 0, POSIX_FADV_DONTNEED)` on the binary, the document and `/usr/share/fonts/**` evicts them; check it worked by timing one read before and after.
**Files:** `docs/devlog/100-lazy-fallback-fonts.md`

### A scroll-regression fixture only proves anything if the sampling is fine enough to land in the failure window
**Context:** Issue #121 — scrolling the wrench `asset_reference.md` intermittently painted an empty document pane. Writing `scripts/scroll-regression.sh` to guard the fix.
**What the guard has to catch:** a viewport slice that anchors outside the viewport and paints nothing, so scrolling appears to skip whole sections. `scripts/visual-regression.sh` does not catch it — on the broken build (main @ 7b8f53b) it reports PASS while four of sixty-one captured frames are blank.

**Two false-confidence traps hit while building it, both of which produce a green test that checks nothing:**

1. **The fixture was too short and too uniform.** A first fixture of five identical 40-row tables reached the document bottom at frame 13 and never went blank on the broken build. Matching the real document's shape — twenty tables from 4 to 51 rows, cell text of varying length so row heights differ, a nested index list at the top — pushed the bottom out to frame 31, comparable to the real document's 35.
2. **Even the right fixture passed at the wrong granularity.** At 60 steps of 10 wheel clicks the fixture still reported PASS on the broken build. The blank states occupy narrow scroll windows, and coarse steps jump over them. At 150 steps of 3 clicks the same fixture and the same binary produce `FAIL: 1 frame(s) painted an empty document pane`. The real document was more forgiving (4 blanks at 60x10) purely because it has more and taller tables, so it offers more windows to land in.

**Validation matrix — a scroll guard is not trustworthy until all four cells are confirmed:**

| build | fixture 60x10 | fixture 150x3 | real doc 60x10 |
|---|---|---|---|
| broken (7b8f53b) | PASS (useless) | **FAIL** | **FAIL** (4 blanks) |
| fixed (#113) | PASS | PASS | PASS |

**The metric matters too.** `visual-regression.sh` keys off the leftmost painted pixel, which works on its own flush-left fixture but false-positives on any document with indented content — a nested list item legitimately starts further right, which reported a bogus 26px "shift" on `asset_reference.md`. It also false-positives on its **own** fixture once any legitimate indentation changes: #164 gave Markdown table cells 4 px of inset per side, and the guard failed on a 5-6 px "shift" because its baseline is frame 0's leftmost pixel while later frames show a table where frame 0 shows prose. The bound was 2 px against a defect that moved content 38 px; it is now 12 px, keeping a factor of three over the real failure while ignoring layout. The structural flaw stands: the metric compares the leftmost pixel of *whatever a frame happens to show*, not the same content across frames, so any bound near the noise floor turns it into a false-alarm generator. The scroll guard keys off painted-content volume in the document pane plus frame-to-frame difference, which does not depend on document shape. Measure the document pane only (crop out explorer and outline): both side panels keep painting when the document pane goes blank, so a whole-window measurement hides exactly the failure being hunted.

**Distinguishing "stuck" from "at the bottom":** a run of identical frames at the tail is the document bottom and is correct; the same run in the middle means scrolling stopped advancing. Find the tail run first, then only flag non-advancing frames before it.

**What the finished guard immediately found:** with the fixture and granularity that survive the traps above, the build of the day still painted a blank pane at one scroll position — deterministic across three runs, and identical before and after #113, so a second independent path. Cutting the fixture to the four sections around it did *not* reproduce, which said the trigger was scroll depth rather than the local table boundary. That became #125, and #114 fixed it; the guard is green on main as of 7a6346c.

**Never accept a PASS without a control run.** #114 changes table layout, so a clean run on the new build could equally mean the blank moved somewhere the walk no longer visits. The check that settles it is re-running the identical guard against the *previous* build in the same session: it still reported the blank, so the PASS was a real PASS and not a broken probe. Confirming in both width modes (Full Width on and off, two different table geometries) closed the remaining gap. A green test whose detector has quietly stopped detecting is indistinguishable from a fix.

**Files:** `scripts/scroll-regression.sh`, `docs/devlog/058-scroll-regression-guard.md`

### The screenshot guards are blind to one-frame artifacts, and burst capture does not fix it
**Context:** Issue #140 reports an intermittent *one-frame* blank document pane, distinct from the table-boundary blank #131 fixed. Tried to make `scripts/scroll-regression.sh` reproduce it.

**The fixture worked.** Unloaded images in table cells reserve `column_width.min(line_height * 8.0)`; a 12×12 px icon in a ~200 px column reserves ~192 px and paints ~12 px. Viewport slicing means images below the fold are never painted and so never loaded — they load as you scroll onto them, which is exactly a "content shrinks while the offset is deep" trigger. A 60-row icon table after twelve ordinary sections collapsed the document mid-walk: bottom reached at frame 51 instead of 103, painted pixels dropping 2770 → 1313 at the shrink.

**Follow-up, 2026-09-07: that recipe did not reproduce the shrink a second time,
and the reason matters.** Two fresh fixtures built from this description — a
60-row icon table after twelve ordinary sections, once with the icon alone in a
narrow column and once sharing a wide column with a long caption — produced no
height change at all across ~2000 instrumented frames each:

| attempt | icon column | distinct `extent` values observed |
|---|---|---|
| 1 | narrow (icon only) | 2 (10142, 10145) |
| 2 | wide (icon + caption) | **1** (11581) |

The first was my own misreading: the reservation is a `min`, so a *narrow*
column reserves little and there is nothing to over-reserve. The second fixed
that and still did not move.

A screenshot of the table explains it. The icons render and the rows are
compact — **a 296-byte local PNG on a warm filesystem is loaded by the time its
row is painted**, so the placeholder phase this trigger depends on never
persists. The paragraph above reads as though any unloaded image works; it does
not. Reproducing it needs images that are genuinely slow — remote URLs, or files
large enough that decode takes real time.

Recorded rather than fixed, because the useful fix is a fixture that actually
reproduces and I do not have one. The measurements above are so that the next
attempt starts after these two rather than repeating them.

**No blank appeared, and that result is worthless.** The guard does three wheel clicks, sleeps 0.45 s, then takes **one** screenshot — about one sample out of ~27 frames at 60 fps. A single-frame artifact has roughly a 1-in-27 chance of being seen per step.

**Burst capture does not rescue it.** Six `import -window` captures back-to-back inside the settle window, 366 frames instead of 61, still zero blanks — and then the control that mattered:

```
steps where all 6 burst frames were identical: 61
steps where the burst captured >1 distinct state:  0
```

Every burst photographed the same settled state six times. `import -window` takes long enough that the app finishes settling before the first capture completes, and md-viewer only repaints on demand (`request_repaint_after`, plus the 16 ms virtual-display sleep), so afterwards there are no new frames to catch at all.

**The general rule:** X11 screenshot capture samples *settled states*, not frames. `scripts/scroll-regression.sh` and `scripts/visual-regression.sh` can only detect an artifact that persists until the app stops repainting. They are strong evidence about steady-state rendering — they found #125, the #114 residue, and a #115 false alarm — and **no evidence at all** about transient one-frame behavior. A PASS from either script must never be quoted against a transient-artifact report.

**What would work instead:** in-app instrumentation that observes every frame regardless of when a screenshot lands — a debug counter of painted shapes per frame, or a renderer-side assertion that the selected slice intersects the viewport. Both fire on the bad frame itself.

**Files:** `scripts/scroll-regression.sh`, `scripts/visual-regression.sh`, issue #140

### Before trusting a check, ask which way it cannot fail

The single most-violated rule in this repository, by a wide margin. Five separate
instances in one session (2026-09-07), each in a different disguise, each of
which nearly became a confident wrong statement. Six entries below describe
specific shapes of it; this one exists so that grepping any one term finds the
rest.

| shape | the question that catches it | entry |
|---|---|---|
| a test never observed red | does it fail on a build known to be broken? | *An option-gated render path makes a test measure something else entirely* |
| a guard never observed green on input known to be good | does it pass when it should? | *A probe that can never pass is worse than no probe* |
| a **null** result | was the instrument reporting at all, in this same run? | *A null result is evidence only if the instrument is proven live in the same run* |
| a comparison against the **wrong baseline** | is the control current `main`, not the branch's base? | *A FAIL blames the branch only if the control is current main* |
| a fixture in the **wrong regime** | did the condition under test actually occur? | this entry, below |
| a mutation run that reports **only the first target** | did the run reach the binary holding the test you care about? | *A test runner that stops at the first failing target reports nothing about the targets it never ran* |
| a step that **destroys or waits** | was its precondition checked, and can that check fail? | *A destructive or blocking step needs its precondition checked, not assumed* |

**The fifth shape has no entry of its own, so it is recorded here.** A fixture can
sit outside the region it is meant to probe and still produce a clean-looking
number. It happened three times in that session: the `#157` optimizer fixtures
all landed in the dense case the change explicitly excludes; two `#140` shrink
fixtures never changed the document height, so their zero counts measured
nothing; and a `#139` cursor sweep counted how many regions it crossed rather
than whether any was unstable — a metric that stayed at "3" whether the
suspected cause was present or not, which is what finally exposed it.

The tell is the same in all five: **the result looks like an answer.** A green
test, a silent probe, a zero, a clean diff. What distinguishes evidence from
decoration is whether you can say what the *other* outcome would have looked
like, and have seen it at least once.

### A layout pass that resumes mid-document must restore egui's cursor state, not just the y
**Context:** Devlog 103. Progressive measurement lays a document out in chunks; each chunk resumes at the previous one's last safe block boundary, in a fresh child `Ui` placed at the recorded y.
**Problem:** the equivalence test (progressive split points against a one-frame bootstrap) found points up to 15 px off, and the error grew with every chunk. A wrapping egui `Ui` at a block boundary carries more than a y:
- **the cursor row**: a block ends with a newline label (`ui.label("\n")`), which leaves the cursor on an empty row, and the next block's own leading newline lands on that row. A fresh child has no such row;
- **`min_rect`**: egui starts a wrapped row at `min_rect.bottom() + spacing` (`layout.rs`, "tighter packing"), and a fresh child's `min_rect` is empty;
- **renderer flags**: `should_not_start_newline_forced` is cleared after event 0 in the bootstrap, and a fresh renderer has it set, so a heading at the boundary was laid out as if it opened the document.
**Fix:** record the cursor row's top and `min_rect().bottom()` with the frontier; start the child on that row, `expand_to_include_y` to that bottom, and clear the flag before the first event. Recorded y values are row *bottoms* (`next_widget_position` is the centre of a zero-size bottom-aligned frame), so the content origin of the resumed run is the row top, not the recorded y.
**Related:** the viewport slice pass starts from a fresh renderer too, which is why a slice beginning at a heading sits a few pixels off the bootstrap (the 32 px tolerance in "Viewport slices must reproduce the bootstrap's layout exactly").
**Test lesson:** a check on *painted* shapes cannot show how far a pass laid out: labels outside the clip are laid out but not painted (`is_rect_visible`). The frontier-cap test passed with the cap removed until it observed recorded heading positions instead, which are set on layout.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`run_events`, `measure_from_frontier`), `crates/egui_commonmark/egui_commonmark/tests/progressive_measure.rs`, `docs/devlog/103-progressive-measure.md`

### A pass resuming between list items starts at the row's top, not at `next_widget_position`
**Context:** Devlog 132 added split points between the items of a top-level list, so the viewport slice and progressive measurement can start inside a long list.
**Problem:** every slice that started at an item painted 15 px lower than one pass from the top, although the same boundary convention works for every other block.
**Root cause:** the recorded boundary is `next_widget_position()`, the bottom of the empty row a block's closing `"\n"` label leaves. A paragraph or heading opens its own row with a leading newline: in one pass that newline lands on the empty row, and in a slice the first block's leading newline is skipped, so both start below it. A list item has no leading newline (`start_item` opens the row itself) and is laid out *on* that row, at its top.
**Fix:** at an item boundary the measuring loop opens the next item's row (`List::open_next_item_row`) and records `ui.cursor().top()`; the resume state (`ItemResume`) is restored by the slice and the measurer. Clear it wherever split points are cleared: after an edit an old item boundary can be a paragraph boundary, and a slice there would continue a list that is gone (a paragraph 30 px high).
**Test lesson:** compare *painted* positions of a slice against one pass laid out in a viewport tall enough to hold the whole document; split-point geometry alone matched for the measurer while every slice was off.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`run_events`, `restore_item_resume`), `crates/egui_commonmark/egui_commonmark/src/lib.rs` (`List`), `crates/egui_commonmark/egui_commonmark/tests/list_split_points.rs`, `docs/devlog/132-list-item-splits.md`

### An offset past egui's scroll bounds leaves a velocity that outlives the clamp
**Context:** Devlog 122. After a jump to the last heading of a 5 MB document the view slid about 580 pt back up and the heading stayed below the pane. Devlog 115 had put this down to f32 rounding.
**Root cause:** the jump asked `ScrollArea::vertical_scroll_offset` for an offset past the deepest position. egui 0.37 treats that as overscroll and gives the area a spring-back velocity (−868 pt/s here). The renderer clamped the offset on the next frame, but the builder does not touch the velocity, so friction carried the view upward from the bottom.
**Fix:** clamp a requested offset to the deepest position before egui sees it; on a frame where the extent is not known yet, apply the request on the next frame. Do not clamp offsets the scroll area itself produced (stored state, the overshoot clamp) the same way: pinning them to the measured bottom made the extent floor learn the trailing padding.
**How it was found:** `ScrollAreaOutput::state.velocity()` printed per frame. Two other plausible causes, label text selection scrolling to its cursor and the pointer resting near the pane edge, were each ruled out by a run that removed them and still drifted.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable`, `deepest_offset`), `crates/egui_commonmark/egui_commonmark/tests/pending_offset.rs`, `docs/devlog/122-far-heading-jump.md`

### A measuring `Ui` must sit near the origin, off screen, and leave the painted ui's ids alone
**Context:** Devlog 122 moved all measurement into invisible children so no layout runs at million-point screen coordinates (f32 holds egui's 1/32 pt grid exactly only near 0; a heading 2.5 M pt down was 176 pt off at 125 % scaling).
**Traps, each caught by a test:**
- *egui hit-tests invisible widgets.* `hit_test` ignores `WidgetRect::visible`, so a measuring copy of a link under the pointer took the press meant for the painted one. Put measuring children below the window, where the interact rect is clipped to nothing.
- *`Ui::new_child` advances the parent's automatic id counter,* even with an explicit id. A child created before the painted slice on some frames but not others changed the slice's widget ids between frames, and a press on a link was lost (`egui_commonmark/tests/rtl_links.rs`). Give the painted ui an explicit `scope_id`.
- *Keep the pixel phase.* A child shifted by half a pixel lays the same block out differently (3 pt here), so a resumed chunk sits at its content y modulo the chunk size.
- *Small and positive.* An origin at −2^18 put headings 150 pt off again; +2^15 with 32 K chunks passes.
- *Anchor in f64.* Each chunk adds its extent to the frontier's y; as f32 that drifted 1.5 pt over 77 chunks.
- *Leave no state for the painted ui.* Tables persist their last widths and bound in egui memory. A measuring pass that stored them in the same frame made the painted table cap its columns on its first paint, and the visual guard's note column wrapped. `scripts/visual-regression.sh` still said PASS: only comparing its content pixels against main's showed it.
**Test lesson:** the first fixture used whole-pixel heights at 100 % scaling, which f32 holds exactly at any depth, and passed on the broken build. Fractional scaling made it fail by 176 pt.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`measure_document`, `measure_from_frontier`, `MEASURE_ORIGIN_Y`, `measure_origin_for`), `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (`MeasureFrontier`), `crates/egui_commonmark/egui_commonmark/tests/far_positions.rs`

### A deterministic test hook that replaces a time budget must scale like the budget
**Context:** Devlog 115 gave progressive measurement a larger per-frame budget (32 ms instead of 4 ms) while a navigation target lies past the frontier. The tests run with `progressive_measure_blocks`, a fixed block count per frame that replaces the time budget.
**Trap:** with the hook returning the same block count either way, the feature cannot change anything a test observes. Every test passes with the target ignored outright.
**Fix:** the hook scales by the same ratio as the time budget (`continue_budget`: 2 blocks become 16 while a target lies ahead). The test then compares the frontier after the same frames with and without a target, and the "target ignored" mutant goes red.
**General rule:** when a test hook stands in for a quantity the change modifies, the hook must carry the modification, or the test measures the hook.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`continue_budget`), `crates/egui_commonmark/egui_commonmark/tests/progressive_measure.rs`, `docs/devlog/115-jump-measure.md`

### A test runner that stops at the first failing target reports nothing about the targets it never ran

**Context:** Reviewing PR #182 (Phase 2 dense-table overflow). The contributor had
been asked to confirm the new guards fail with the cap set to 25 % or with early
exit enabled, so the review mutated the production code three ways and recorded
which tests noticed.

**The matrix looked complete and was missing its most important cell.** Each
mutation run printed exactly one `test result:` line, where the unmutated
baseline printed four. `cargo test` is fail-fast **at the target level**: once
the lib binary fails, the remaining test binaries are never built or run. So
three runs said a great deal about the unit tests in `src/` and *nothing at all*
about the two fixtures in `tests/wrapping.rs` — which were the ones whose regime
was actually in question, because a fixture outside the dense case would pass for
a reason unrelated to the change (the `#157` trap, one entry above).

Running the integration target explicitly is what answered it:

```bash
cargo test ... -p egui_commonmark_extended --features "$F" --test wrapping
```

| mutation | lib | `--test wrapping` |
|---|---|---|
| cap 0.30 → 0.25 | 3 red | 1 red |
| early exit at first non-improvement | 3 red | **green** |
| Phase 2 never engaged | 4 red | **2 red — both `dense_*` fixtures** |

The last row is the evidence that mattered, and no amount of reading the first
column would have produced it. The middle row is worth noting too: a mutation
can be caught by the unit tests and be invisible to the integration tests, so
"green" there is information rather than a gap.

**Rule:** a mutation matrix must name the *target* each cell was measured on. Run
each test binary separately (`--lib`, then each `--test <name>`), or pass
`--no-fail-fast`; a single aggregate run reports the first failing binary and
stops. The same applies to reading a CI log: one red job hides whatever ran
after it in the same step.

**Second trap, in the failure detector itself.** The first pass classified all
three mutation runs as `!! BUILD FEHLER — result worthless`, because the detector
matched `^error` and cargo announces a *test* failure as
`error: test failed, to rerun pass \`-p … --lib\``. Three correct red runs were
thrown away and repeated. Match `error[E` or `could not compile` for a real build
failure; a bare `^error:` cannot tell "the thing I wanted to observe" from "the
instrument broke", which is the one distinction the detector exists to make.

**Files:** N/A (verification discipline), PR #182

### A destructive or blocking step needs its precondition checked, not assumed

**Context:** One session (2026-09-09) produced four instances of the same shape,
two of them the *identical* mistake twenty minutes apart, and one of them made
me report progress on work that was not running.

| what ran | the unchecked precondition | what it cost |
|---|---|---|
| `git checkout -- src/main.rs` to remove a temporary probe | that the surrounding work was **committed** | deleted a complete implementation, twice — the second time after I had already written up the first |
| `until … && ! pgrep -f 'cargo build'; do sleep; done` | that the pattern cannot match the **loop's own** command line | the loop never exited, the `systemd-run` after it never fired, and two replies claimed a scan was running that had never started |
| `bash script.sh \| tail; echo "exit=$?"` | that `$?` after a pipeline is the **last stage's** status | a contract check that failed with `sed: can't read …` was reported as `exit=0` |
| `cargo clippy \| grep -c warning` twice in a row | that clippy **re-emits** on a cached build | it does not; "0 warnings on both trees" looked like a clean before/after and measured nothing |

**They are one rule, not four tips.** Each is a step whose *effect* is
irreversible or whose *result* is load-bearing, run after a condition that was
assumed rather than tested. The existing entries in this family ask whether a
check can fail; this one asks whether the step should run at all.

Concretely, before each:

- **Commit before probing.** A probe is added to be thrown away, and the
  cheapest way to throw it away is `git checkout` — which cannot distinguish
  the probe from everything else uncommitted. A one-line WIP commit makes the
  discard safe. `git status --porcelain` before the checkout is the check.
- **A `pgrep -f` / `pkill -f` pattern must describe a foreign command line.**
  Already recorded one entry below for `pkill`; the *waiting* form is worse,
  because it fails silently and forever rather than killing something. Bracket
  a character (`'[c]argo build'`) or query the thing directly
  (`systemctl --user is-active <unit>`).
- **Never read `$?` through a pipe.** Capture into a variable first
  (`out=$(cmd 2>&1); rc=$?`) or use `PIPESTATUS`. A pipeline into `tail`,
  `head` or `grep` reports success for a failed producer.
- **A cached build measures nothing.** `touch` the sources, or `cargo clean -p`,
  before any before/after lint or warning count.

**The tell, in all four:** the step produced *no visible complaint*. A silent
success and a silent no-op are indistinguishable without the precondition, and
the reflex to check it only fires if you have paid for it before. I had, in the
same session, and it fired too late twice.

**Files:** N/A (verification discipline)

### A null result is evidence only if the instrument is proven live in the same run
**Context:** This failure mode hit four times in one session, each time in a different disguise, and each time it nearly produced a confident wrong statement.

| what was measured | the null | why it meant nothing |
|---|---|---|
| Burst screenshots for #140 | 366 frames, zero blanks | all six captures per step were **byte-identical** — `import` is slower than the settle, so the burst photographed one state six times |
| `until ! pgrep -f 'scroll-regression'` wait loop | never exited | the pattern matched the **wrapper's own command line**; the guard had finished minutes earlier |
| `MDV_DIAG_OPT` probe in #157 | "0 OPT lines — the optimizer is never called" | the build had **failed**; `tail -1` on its output hid the error and the old binary ran |
| Three fixtures for #157 | zero differing pixels, "does not engage" | all three sat in the **dense case the PR deliberately excludes**, where every column is already at its word floor |

**The rule:** before reporting that something did not happen, prove the instrument could have seen it happen — in the same run, from its own output, not by reasoning about the setup.

Concretely:
- A probe should report on **every** occurrence, not only on failure. That is why the #140 slice probe prints each frame: its silence is only evidence because its output shows it was working (3 419 lines).
- After building an instrumented binary, check the instrument is *in* the binary (`strings target/debug/app | grep -c MARKER`), not merely that the build command exited.
- Never `tail -1` the output of a build you are about to trust.
- For a differential test, first confirm the two sides differ **at all** on some input. Three identical renders should prompt "am I in the right regime?" before "the change does nothing".
- `pgrep -f` / `pkill -f` patterns must describe a *foreign* command line. `pgrep -f 'scroll-regression'` inside a script that mentions `scroll-regression` matches itself; `pgrep -f "Xvfb :98 "` cannot.

**The same question in a destructive form:** a step that destroys something must not run unconditionally after a step that can fail. A `gh pr merge` answered with `HTTP 503` was followed by an unconditional branch delete in the same chain, which closed the pull request; the commit survived only because git had not garbage-collected it. Chain destructive cleanup behind a checked success, or run it separately.

**Files:** N/A (verification discipline)

### A FAIL blames the branch only if the control is *current main*, not the PR's base
**Context:** Issue #121's guard reported a blank document pane on PR #115 but not on `main`, so the merge was held and the finding was reported to the contributor as theirs.
**The hold was wrong.** The control ran against `main` @ 2cca28a — the commit the PR was *branched from*. #131, which fixes table height reservation, landed after that. So the comparison never contained the fix, and a defect belonging to `main` was attributed to the branch.

**What settles it** is rebasing the branch onto current `main` and running the identical guard, same session, same display, same fixture:

| build | f011 `content_px` | verdict |
|---|---|---|
| PR on its own base (no #131) | 197 | FAIL — blank |
| PR rebased onto `main` (with #131) | 1954 | PASS |

The neighbouring frames barely move (f010 1814 → 1811, f012 2176 → 2173, f013 1927 → 1924), which is what rules out the alternative reading — that the blank merely moved somewhere the walk no longer visits.

**The general rule, sharpening the "never accept a PASS without a control run" entry above:** a control run answers *"is the detector still working?"*. It does not answer *"whose bug is this?"*. For attribution the comparison must be `branch-rebased-onto-main` versus `main`, both current. Comparing a branch against its own base measures the branch plus everything main fixed since — and on a fast-moving repository that difference is usually larger than the branch.

**Cheap check before any deep diagnosis:** `git merge-base --is-ancestor <suspected-fix> <branch>`. If the fix is not in the branch, rebase and re-run before writing a single line of analysis.

**Files:** `scripts/scroll-regression.sh`, PR #115

### A textually clean rebase can still be a broken build
**Context:** Rebasing PR #116 (table cell wrapping) onto `main` after #113, #114, #129 and #131 had all touched the same renderer.
**Symptom:** git reported exactly one conflict, in a test file. After resolving it the build failed with two `E0061` errors.
**Cause:** both branches added a *parameter* to the same function, at different lines. git sees no textual overlap, so it merges silently:
- `table_cell_height` gained `options: &CommonMarkOptions` on `main` (#129, image heights); the branch still called it with five arguments.
- `collect_painted_text` gained a `clip_rect` parameter on the branch; `main`'s helper from #114 still called the two-argument form.

Neither is visible in `git status`, in the conflict markers, or in GitHub's `mergeable` field. A PR marked CLEAN can be un-buildable.

**Rule:** always `cargo build` (or at minimum `cargo check`) after a rebase, before reporting the rebase as done — and never treat GitHub's mergeable state as evidence that a branch compiles.

**Second trap, in the conflict resolution itself:** when both sides of a hunk end mid-block, the closing brace lives in the *shared tail below* the `>>>>>>>` marker. "Keep both sides" then leaves the first block unclosed — `error: this file contains an unclosed delimiter`. It bit twice in one session:
- two test functions in `wrapping.rs` (#116);
- two dialog functions and two menu-button `if` blocks in `src/main.rs` (#119), where the shared prologue (`if !flag { return; } let mut open = true;`) belongs to *each* function and must be duplicated, not shared.

Check `count('{') - count('}')` on the resolved file before compiling; a non-zero balance names the mistake immediately.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `crates/egui_commonmark/egui_commonmark/tests/wrapping.rs`, `src/main.rs`, PRs #116 and #119

### A rebase that drops tests looks exactly like a rebase that adds them
**Context:** Verifying rebases of #115, #116 and #119.
**Problem:** `cargo test` prints one `test result:` line per test binary. Reading "76 passed" from one run and "69 passed" from another compares different binaries and invents a regression — I did exactly that and briefly believed #116 had deleted seven tests.
**Fix:** compare inventories, not counts, with the identical command on both trees:
```bash
cargo test --locked -- --list | grep ': test' | sed 's/: test//' | sort > /tmp/a.txt
comm -23 /tmp/main.txt /tmp/a.txt   # present on main, missing on the branch
comm -13 /tmp/main.txt /tmp/a.txt   # added by the branch
```
An empty first list is the assertion worth making. It also explains rises in the *ignored* count without alarm — #119's two new `system_fonts` tests are skipped for want of installed fonts, exactly like the existing CJK one.

**Files:** N/A (verification discipline)

### On a wrapping row, nothing about a label's position is knowable before the label runs
**Context:** #196 — list markers sat ~1.7 px above the item text's lowercase optical centre. The marker code centred itself on its own allocated box (`bottom − raw/2`), which the comment described as bottom-alignment compensation. Measurement showed the marker box and the text galley shared neither top nor bottom edge — they were 6.00 px apart at *every* edge, so the compensation was compensating for a box offset, not aligning anything.

**Root cause, in egui's layout:** on `Layout::left_to_right(Align::BOTTOM).with_main_wrap(true)`, `ui.label` does not use the row's bottom alignment at all. `Label::layout_in_ui` has a special path for wrapping horizontal layouts: it lays the text as a full-width galley anchored at `pos2(max_rect.left, cursor.top)`, and sets `first_row_min_height = cursor.height()` **at label time**. Inside the galley, glyphs are then pushed to the bottom of the row box (`valign` factor × the row height minus the format's line height). Two consequences:

1. Every widget allocated earlier on the line — the marker's own box, a task checkbox, an inline image — inflates `cursor.height()` and pushes the text down. The marker's oversized box (line height resolved against `text_style_height` ≈1.2× size instead of the font size: 27.6 px vs 24 px) was itself what moved the text.
2. A marker position computed at slot-reservation time is wrong by construction. `Rect::bottom()` of an allocation says nothing about where a later label will paint.

**Fix:** reserve the slot in `start_item`, paint later. The renderer flushes deferred markers immediately before the item's first `ui.label`, and the position comes from a *reference galley*: a one-character `"x"` job laid out with the label's own `TextFormat` (taken from the job `append_to` builds, `valign` overridden to `ui.text_valign()`) and the same `first_row_min_height` the label will see. egui performs its own arithmetic on the reference; the code only reads back `glyph.pos.y` (baseline) and `glyph.uv_rect.size.y` (x-height) and centres the dot on `baseline − x_height/2`. Delegating the math beats re-deriving it: the formula (`font_impl_ascent + valign × (row_height − glyph.line_height) + ½(font_height − font_impl_height)`, plus pixel rounding) has inputs that are not all public.

**Corollaries:**
- Compensations can cancel to near-zero and read as "aligned": the ordered marker landed 0.18 px from the text baseline through *two* stacked errors (oversized box + `RIGHT_CENTER` re-centring). A coincidence at today's metrics is not a derivation; the acceptance test has to pin the mechanism's quantity (dot centre vs x-glyph optical centre), not today's residuals.
- Flush points for deferred paints need every path the renderer can take between slot and first text: nested `start_item`, non-text-first content (code block, math, buffered link/image text via `TagEnd::Item`), and the text path itself. The reference-galley fallback with `None` keeps those markers painted, if with a stale cursor.
- `misc.rs` already documented the `text_style_height` vs font-size distinction for inline math ("formulas ~1 px low"); the marker path is the second instance. When a renderer constant reads like a fudge factor, grep the lessons before tuning it again.

**Files:** `crates/egui_commonmark/egui_commonmark_backend/src/elements.rs` (`reserve_list_marker`, `paint_list_marker`, `first_line_baseline`), `crates/egui_commonmark/egui_commonmark/src/lib.rs` (`List::start_item`, `flush_pending_markers`), `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`emit_text` flush, `TagEnd::Item` fallback), `crates/egui_commonmark/egui_commonmark/tests/list_marker_alignment.rs`

### What a screenshot guard cannot see, an in-process frame drive can
**Context:** #140 — an intermittent one-frame blank document pane. Four fixtures failed to reproduce it, the runtime probes (`MDV_DIAG_SLICE`, `MDV_DIAG_SPLIT`) saw thousands of frames without the watched condition, and the screenshot burst experiment proved `import -window` capture is slower than the app's settle: six captures inside a settle window were byte-identical in all 61 steps. A one-frame artifact was unreachable by construction — the guard samples ~1 frame in 27, and md-viewer repaints on demand.

**What worked:** a renderer test that drives `ctx.run` one frame at a time and inspects every painted shape. The precondition the field could not produce was injected directly — `scroll_area::State` with an oversized offset stored under the ScrollArea's own `Id` (read from `ScrollAreaOutput.id` the frame before) — and the next frame was asserted to paint visible text inside the scroll clip. Red on `main`, green with the fix, deterministic, sub-second.

**Two egui 0.33 gotchas the test surfaced:**
1. `ScrollArea::show_viewport` computes its window as `ZERO + state.offset` in `begin`, **unclamped** — the content height is not even known yet. Any position decided before `begin` runs from a stale stored offset selects and paints against a viewport past the content. A clamp that runs after `show_viewport` returns is one frame late by construction.
2. `ScrollArea::id_salt(id_salt: impl Hash)` wraps its argument in `Id::new` — pass an already-hashed `Id` and it is hashed *again*. Computing the persistent id as `ui.make_persistent_id(scroll_id)` therefore does not match the state egui stores under `.id_salt(scroll_id)`; mirror the re-hash: `ui.make_persistent_id(Id::new(scroll_id))`.

**Files:** `crates/egui_commonmark/egui_commonmark/tests/scroll_offset_beyond_extent.rs`, `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`show_scrollable` pre-selection clamp)

---

### egui silently skips set_fonts when definitions compare equal
**Context:** Font presets GitHub and VS Code appeared to "not switch" between each other while both switched to/from Default fine.
**Problem:** `Context::set_fonts` diffs the new `FontDefinitions` against the installed ones (comparing TTF data) and returns early on equality (`egui-0.33.3 context.rs:1968`). Two presets whose CSS stacks resolve to the same installed faces — the normal case on stock Linux, where GitHub's and VS Code's stacks both end up at Adwaita Sans + Noto Sans Mono — produce byte-identical definitions, so nothing re-renders.
**Fix:** Give presets differences beyond family resolution: per-preset base body size (GitHub 16px vs VS Code preview 14px) applied to `TextStyle::Body`/`Heading`/`Monospace`, and preset-driven renderer line heights (GitHub 1.5/1.45, VS Code 1.6/1.36). The renderer derives all document sizes from `TextStyle::Body`, so one style entry cascades everywhere.
**Gotchas:** Don't scale `TextStyle::Small` — it sizes chrome controls. State/checkmark UI updating is not evidence fonts changed: assert against `fonts(|f| f.definitions().clone())` or rendered metrics in tests.
**Files:** `src/system_fonts.rs`, `src/main.rs`

### CentralPanel's clip is window-wide — but ScrollArea inner rects already bound wide blocks; clip from max_rect and you erase widgets
**Context:** "I can drag tables over the right sidebar, code blocks go above it, and resizing the sidebar resets table widths." Three reports, one egui asymmetry, one width policy — and two wrong fixes before the right one.

**The asymmetry:** egui 0.33 clips `SidePanel`s to their own rect but `CentralPanel` content to `ctx.content_rect()` — the whole window (`containers/panel.rs`: `set_clip_rect(panel_rect)` vs `set_clip_rect(ctx.content_rect())`). `Ui::new_child` clones the parent painter, so every descendant inherits that window-wide clip; an explicit child `max_rect` is *not* intersected with it (the #64 carve-out depends on this). The vertical document ScrollArea only tightens the *scrolled* (Y) dimension of its content clip, so the X extent stays window-wide all the way down to tables and code blocks.

**Why it still doesn't leak (much):** every wide block lives in a `ScrollArea::horizontal` whose inner rect is bounded by its parent's *available* rect — pane-bounded — and its content clip is `inner ± clip_rect_margin` (3px). Xvfb E2E (body drag, column-separator drag, wheel, sidebar resize, code selection drag) confirmed 0.2.2 paints wide blocks at most ~3px past the pane edge, hidden by the content gutter. The dramatic overlap reports trace to the *width policy*, not the clip.

**Wrong fix #1:** capping carve-outs at `ui.clip_rect().right()` is a **no-op** — that clip is window-wide. Bound layout at `ui.max_rect().right()`, which *is* the viewport column.

**Wrong fix #2 (data loss):** `ui.set_clip_rect(clip ∩ max_rect)` inside a carve-out **erased HTML tables entirely**. In the HTML/main-wrap path the scope's `max_rect` is *degenerate* (`max.y == min.y` — zero height); layout overflowing `max_rect` is legal — only the painter clip forbids painting, so pre-change content painted fine and post-change the clip was a zero-height rect. Never clip to `max_rect`; it is a layout hint and may be degenerate.

**The width policy that actually bit:** `TableBuilder` persists user-resized widths and never re-shrinks them; reset-on-any-bound-change fired on every sidebar nudge, and because fitted columns fill the pane, *any* shrink overflows → reset *every* time. Fix: `table_shrink_rescale_widths` — growth keeps, shrink-that-fits keeps, shrink-that-overflows **rescales the persisted widths proportionally** (floored at per-column minimums) with a `reset()` so they take effect. Bound history distinguishes a genuine shrink from a user-dragged column: egui_extras resize does **not** redistribute width (one column grows by the pointer delta), so drags overflow by choice and must never be punished by an overflow rule.

**Superseded by #211 (2026-11-11).** Tables now re-fit to the pane on every pane-width change (window resize, Full Width toggle, sidebar drag) and stretch to fill it; Full Width is the default. The sticky-width policy described here no longer applies. #211 shipped with one fix worth remembering: on a frame where the pane width changed, the separator-drag caps (`column_caps`) were still derived from the *previous* frame's widths and clipped the freshly re-fitted columns. A large one-frame shrink (the right sidebar snapping back to its minimum) therefore left the table short of the pane until the next resize. Caps now apply only on frames with a steady pane width. Regression test: `table_refits_fully_after_the_sidebar_snaps_back` in `tests/pane_clip.rs`. General rule: any value derived from last frame's layout (caps, cached widths) must be dropped on the frame that invalidates that layout, not just the value the reset targets.

**Testing technique (three traps this fix walked into):**
1. **Verify red-before-green.** Two "passing" regression tests were vacuous: budget-capped columns never overflow at rest, and rendering the fixture inside a blockquote shrinks the table bound so it never overflowed. A clip test whose fixture never approaches the clip passes forever.
2. **One `begin_pass` per frame.** Calling `ctx.begin_pass(RawInput{events})` and then a helper that calls `begin_pass` again zeroes `pointer.delta()` — simulated drags silently do nothing while `button_down` stays true.
3. **Drive `show_scrollable`, not `.show()`.** The renderer-owned ScrollArea creates the pane-bounded geometry; the plain entry cannot express any of it.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (bootstrap + slice width caps, both table carve-outs, `table_shrink_rescale_widths`, `store_table_column_widths`), `crates/egui_commonmark/egui_commonmark/tests/pane_clip.rs`, `docs/devlog/068-wide-block-pane-clip.md`

### Fontique `family_names()` is an alias dump, not a picker list
**Context:** The font picker offered ~742 names on a stock Arch system but "most fonts don't even change the font": ~481 names (script-specific families like "Noto Sans Devanagari", emoji/symbol faces) have no basic-Latin coverage, so the installer's `"Aa"` gate silently fell back to the auto-detected default; another ~425 names (localized names, weight-instance names like "Noto Sans Black") are aliases resolving to the base family's id, so they picked the very same regular face. Only 317 distinct families existed behind the 742 names.
**Fix:** `scan_pickable_font_families()` keeps a name only if it is the family's canonical name (`collection.family_name(family_id(name)) == name` collapses each alias group to one entry) AND `select_from_families` finds a normal-style face covering `"Aa"` — the identical gate `install_regular_fonts` applies, so anything listed is guaranteed to take effect. The probe costs ~0.5 s (one face load per rejected candidate), so it runs on a background thread and the dialog shows "System Default" + a scanning note until it lands.
**Gotchas:** `family_names()` order is HashMap-arbitrary — sort case-insensitively yourself. `family_name(id)` returns the first-seen name for the id, which is the canonical one. Listing a family whose selection would fail re-creates the silent-fallback bug; always mirror the installer's gate.
**Files:** `src/system_fonts.rs` (`scan_pickable_font_families`, `pickable_family_names`), `src/main.rs` (`pending_font_family_scan` poll), `docs/devlog/068-fonts-one-menu.md`

### Driver vsync on Wayland freezes a hidden window
**Superseded by the egui 0.37 upgrade (devlog 089, 2026-11-13):** eframe 0.37 never blocks the swap on Wayland itself (egui#5136, decided from the display handle), so `wayland_session` and the `vsync` override were removed.
**Context:** Hyprland showed "Application Not Responding" for md-viewer on a non-visible workspace whenever an open file changed.
**Root cause:** With swap interval 1, Mesa's `eglSwapBuffers` blocks until the compositor's frame callback. Hyprland sends none to hidden workspaces, so the reload's repaint parked the UI thread in `wl_display_dispatch_queue` and pings went unanswered.
**Fix:** `NativeOptions::vsync = false` on Wayland. The compositor already prevents tearing and winit paces `RedrawRequested` on frame callbacks without blocking. Keep vsync on X11.
**Testing gotcha:** confirm the test window is really on a hidden workspace (`hyprctl clients -j`); this Hyprland uses Lua dispatch syntax (`hl.dsp.window.move({ workspace = "special:x", follow = false })`) and rejects the legacy form silently enough to fake a pass.
**Files:** `src/main.rs` (`wayland_session`, `run_native_once`), `docs/devlog/073-wayland-hidden-vsync-hang.md`

### `eframe` with `default-features = false` loses winit's Adwaita title bar
**Context:** #266. On GNOME/Wayland, double-clicking md-viewer's title bar did nothing; only the maximize button worked.
**Root cause:** mutter offers no server-side decorations, so winit draws the title bar. Which frame it draws is a compile-time choice: `sctk_adwaita::AdwaitaFrame` with winit's `wayland-csd-adwaita` feature, otherwise sctk's `FallbackFrame`, whose `on_click` ignores the timestamp, so a header press is always a move. eframe enables the feature only through `winit/default` in its own default features. md-viewer has turned those off since its first commit, so `sctk-adwaita` was never in `Cargo.lock` and every release had the fallback frame there.
**Fix:** a Linux-only direct dependency `winit = { version = "0.30", default-features = false, features = ["wayland-csd-adwaita"] }`; feature unification turns it on for eframe's winit. The test `wayland_title_bar_uses_the_adwaita_frame` checks `Cargo.lock` for the package.
**General lesson:** `default-features = false` on a framework crate also drops features of *its* dependencies that the framework only enables by default. Diff `cargo tree -e features` against the crate's default set when trimming features.
**Reproducing without GNOME:** weston's X11 backend runs nested on Xvfb and, like mutter, leaves decorations to the client. Run md-viewer inside it with `WAYLAND_DISPLAY` set and `DISPLAY` unset, then drive the frame with `xdotool` on the Xvfb display. The runtime dir must be short: Wayland socket paths are limited to 108 bytes, so the scratchpad path fails.
**Files:** `Cargo.toml`, `Cargo.lock`, `src/main.rs` (test), `docs/devlog/108-wayland-titlebar.md`

### egui 0.33 → 0.37: the traps that compiled cleanly
**Context:** The egui 0.37 upgrade (devlog 089). The compile errors were mechanical. These were not: each one built, and most passed the tests.
- **Row heights snap to pixels.** epaint 0.37 rounds a row's height (`round_to_pixel(max_row_height)`). A table row reserved from an unsnapped line height (19.5 px) clips the last line of a cell that lays out at 20 px. Any height the renderer computes ahead of layout must be snapped the same way (`body_line_height`).
- **Button text follows `TextStyle::Body`.** 0.37's default button theme (`theme/default_style.rs`) ignores `TextStyle::Button`. An app that sets `Body` to a document size gets document-size chrome. `ChromeButtonStyle` in `src/main.rs` swaps the font back; the padding (8,2) and widget height (20) defaults grew too.
- **`State::offset` is private.** Writes go through `vertical_scroll_offset` on the next `ScrollArea`. A clamp computed after `show` therefore has to be carried to the next frame (`ScrollableCache::pending_clamp`). Tests that need a stored offset inject it through a serde round-trip (`tests/common/mod.rs::store_offset`).
- **Id salts hash twice.** A ScrollArea's state lives under `ui.make_persistent_id(IdSalt::new(salt))`, a panel's under `scope_id().with_salt(IdSalt::new(..))`. `Id::new(salt)` in place of `IdSalt::new(salt)` loads `None`, and the code that depends on the state silently does nothing.
- **`textures_delta` must be consumed.** Headless test frames debug-assert on an unconsumed delta. Clear it in the frame helper, not in each test.
- **A workaround can be what you are measuring.** The old scroll-while-selecting workaround re-applied every wheel delta, so 0.33 scrolled 2× egui's speed. Removing it, because its API is gone, halved scrolling; `line_scroll_speed = 80` restores it. And `forward_shift_wheel_to_horizontal_scroll` never acted at all: egui converts Shift+wheel to a horizontal delta before app code sees it.
- **Opt-in eframe features.** `clipboard` and `links` became opt-in. Without them, copy and link opening fail with no error.
- **`emoji-icon-font` is gone from the defaults.** It drew ⊞ ⊟ ↻ and other UI symbols; after the upgrade they came from system fonts only and showed as boxes on machines without DejaVu or Noto Symbols (#255). The bundled `DejaVuSans-UiSymbols.ttf` covers them now, and `ui_symbols_render_without_system_fonts` scans `main.rs` for any new symbol that lacks a glyph.
**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`, `crates/egui_commonmark/egui_commonmark/tests/common/mod.rs`, `src/main.rs`, `Cargo.toml`, `docs/devlog/089-egui-0.37.md`

### Bidi in md-viewer: what the vendored epaint fixes and what it cannot
**Context:** #108, mixed-direction lines. egui has no released bidi support; the epaint part of emilk/egui#8822 (cumulative, contains #8818) is applied to `crates/epaint` (devlog 090).
- **The renderer's tests do not exercise the vendored epaint by default.** The `crates/egui_commonmark` workspace has no `[patch]`, so its tests build against crates.io epaint (what crates.io users of the fork get). Since devlog 173 CI's `renderer` job runs `egui_commonmark_extended`'s tests once more with `--config "patch.crates-io.epaint.path='<abs>/crates/epaint'"` and `MDV_BIDI_EPAINT=1` (its last step: the patch rewrites the lockfile, so revert it after a local run). A test that needs the bidi layout starts with `if !common::require_bidi(&ctx) { return; }`: it skips on crates.io epaint and fails, never skips, when `MDV_BIDI_EPAINT=1` is set without the patch. One that checks the crates.io behaviour uses `common::stock_epaint`. The renderer's right-to-left tests sit there behind it (`rtl_links.rs`, `rtl_math.rs`, `reload_anchor.rs`; devlog 174). `mixed_direction_line_is_in_visual_order` stays in the app: it tests the app's system fonts with epaint, not the renderer.
- **Don't judge direction from a screenshot.** One seemed to show RTL paragraphs with an LTR base. The layout data (`row.rtl_paragraph`, glyph x) said the opposite. Probe the galley.
- **Alignment is a renderer problem, not an epaint one.** The whole document flows through one wrapping left-to-right `Ui`, so a galley always starts at the row's left edge, whatever its rows' internal alignment. Solved in devlog 091 by drawing each RTL paragraph/heading as one galley (`render_rtl_block`); egui only flows label after label for `LeftToRight` layouts (`label.rs:192`), so per-piece labels in a right-to-left layout would not work.
- **crates.io epaint 0.37 breaks one glyph per character in RTL text.** A Hebrew galley there has nearly twice as many glyphs as characters (`שלום, עולם!`: 21 for 11, a visual copy then the logical one). Anything that walks a galley's rows by glyph count (`ParagraphRows::add_rows`, devlog 172) is wrong on it. The renderer workspace's tests see this; the app does not. `add_rtl_rows` checks the count and records no rows when it is off, so a crates.io build keeps the paragraph one unit.
- **Hit-testing RTL text needs the patched epaint.** crates.io epaint 0.37's `Galley::cursor_from_pos` returns wrong character indices inside RTL runs. Anything that maps a pointer to a character in RTL text (the link clicks in `render_rtl_block`) must be tested on the vendored epaint: in the renderer behind `common::require_bidi` (`egui_commonmark/tests/rtl_links.rs`), not as a plain renderer test.
- **`RichText::append_to` merges a piece into the previous section when formats are equal.** Restyling `job.sections[first..]` after appending can therefore miss the text you just added. Style the `RichText` before appending.
- **Stock egui 0.37 works with the patched epaint.** Selection and copy across a mixed line come out right, because the direction-aware `Row` hit-testing is in epaint.
- **A nested list item's indent includes its parent's marker.** A left-to-right nested item lives inside the parent item's content area, so its step from the parent is marker slot + gap + indentation spaces (33 px at default settings), not the spaces alone. The first mirrored version took only the spaces and came out at 15 px; `nested_rtl_items_indent_from_the_right_as_far_as_ltr_items_do_from_the_left` now compares the two directions directly instead of asserting "some" indent (devlog 092).
- **Tables stretch to the pane (#211).** A header's text extent says nothing about where its column ends; measure a column's right edge from the next column's start.
**Files:** `crates/epaint/PATCH.md`, `src/system_fonts.rs`, `docs/devlog/090-bidi.md`, `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`render_rtl_block`, `render_rtl_item`), `crates/egui_commonmark/egui_commonmark/tests/rtl_links.rs`, `docs/devlog/091-rtl-paragraph-alignment.md`, `docs/devlog/092-rtl-lists-and-tables.md`

### Skipping events through std iterator adapters still clones them
**Context:** Devlog 134 — a table whose parse is cached skips its events with `nth` instead of parsing them.

**Root cause:** `Cloned`, `Map` (and `Enumerate` over them) don't override `nth`/`advance_by`; the default calls `next` for every skipped item, so `events.iter().cloned().enumerate().nth(n)` still clones all `n` events. `Peekable::nth` and `Enumerate::nth` do forward to the inner iterator's `nth`, so only the innermost iterator decides the cost.

**Fix:** `SharedEvents` (backend `pulldown.rs`) iterates the shared stream by index and overrides `nth` as an O(1) jump. Use it wherever a pass iterates `ParsedEvents`; a skip that must land on a particular event is cheap to check (`parsed_table` asserts it ends on `End(Table)` in debug builds).

**Also:** don't cache per-block data in egui temp data under a table id — the id contains the source offset, so every edit above the block makes a new key and the old entry (a full copy of a large table) stays. Keep it in `CommonMarkCache` and empty it when the cached stream changes.

**Mutation testing gotcha:** `cargo test --test a --test b` stops at the first failing binary; with a mutation, run with `--no-fail-fast` or the later binaries never report.

### A table row egui_extras skips has no position unless you compute it
**Context:** Devlog 135 — a find-bar jump to a match deep in a large table stopped at the table's top.

**Root cause:** positions such as `active_search_y` are recorded when the text is laid out. `heterogeneous_rows` skips every row outside the clip rect, and a table is one block, so a row far below the table's top is never laid out in any pass.

**Fix:** compute it as egui_extras places rows: the body's top (`body.ui_mut().available_rect_before_wrap().top()` before any row) plus `height + item_spacing.y` for each row above. Record it before the rows, so a row that is laid out overwrites it with its text's exact position. Don't use `TableBuilder::scroll_to_row`: it calls `ui.scroll_to_rect`, which scrolls the outer document itself.

**Testing gotcha:** after scrolling to the computed position, require the match's text to be painted before reading `active_search_y` again. Otherwise the test compares the computed value with itself; that let a version without the row spacing pass.

### Splitting a container means every flag it can leave set must be the same for a pass that starts inside it
**Context:** Devlog 136 — split points between the top-level blocks of a blockquote.

**What worked:** keep the quote's `egui::Frame` open across events with `Frame::begin` / `Prepared::end` (exactly what `Frame::show` does), route the quote's events to `content_ui`, and reopen the frame where a pass starts inside the quote. Paint the bar per pass, with no inset where a pass starts or stops inside the quote, or a 5 pt gap shows when the viewport starts just below a boundary.

**The trap:** state that one pass from the top carries across the boundary but a fresh pass does not. Here `is_list_item` / `is_def_list_def`, set by a list inside the quote and read only by flows the quote's events never reach, stayed set to the quote's end and made the rest of the document one item flow. A long fixture without that combination measured identically in steps and in one pass; the Xvfb document did not (607 split points against 583). Restoring the flag at the boundary was not enough (a split right after the quote resumed without it); clearing it inside the quote was the fix.

**How to catch it:** compare stepped measurement with one pass on a document that mixes every nested construct, and compare `main` with the branch in the app (`MDV_PROBE_BLOCK` logs `content=` per frame): the extents differed by 65 pt while every test passed.

### A test image loader added before the renderer's first frame is never asked
**Context:** Devlog 141 — tests for images painted inside right-to-left galleys.

**Root cause:** `prepare_show` installs egui_extras' loaders on the renderer's first frame, and egui asks the most recently added loader first. egui_extras' image loader answers a `test://` uri with `NoMatchingBytesLoader` rather than `NotSupported`, so a test loader added earlier is never reached and the image paints as ⚠ with no size.

**Fix:** run one frame of the viewer first, then `ctx.add_image_loader` (`image_context` in `tests/rtl_alignment.rs`).

### egui_extras hands stored column widths back a float ulp off
**Context:** Devlog 142 — a new 1 MB table measured every row three times while it settled.

**Root cause:** on a table's third and fourth frames, `body.widths()` returns the stored column widths a float ulp off (113.23887 → 113.23886). A cache keyed on the widths' exact bits misses, and every row is measured again: 470 ms for 8,536 rows.

**Fix:** compare cached widths with a tolerance (`row_keys_match`, 0.01 pt). To find such misses, log the cache's misses with old and new keys in a probe build; the counts per frame (`table_cells_measured_for_test`) show the pattern headless too.

### `ui.add_space` in the document's wrapping layout moves the cursor sideways
**Context:** Devlog 143 — a table after a right-to-left heading was wider than the column, in the app only.

**Root cause:** the document is laid out in a wrapping left-to-right layout. `typography_spacing` (heading spacing above and below, paragraph spacing) called `ui.add_space`, which there advances the cursor horizontally. After a block ending at the column's right edge, the cursor went past it, and egui grows a layout's `max_rect` to include anything placed beyond it; the table's width is capped at `ui.max_rect().right()`.

**Why headless tests missed it:** the default typography has no spacing, and the cap applies only with the scrollbar gutter and a `table_max_width` (md-viewer sets both). Reproduce with md-viewer's own options: `paragraph_spacing(2.0)`, `heading_spacing_above(2.0)`, `heading_spacing_below(0.75)`, `table_max_width` at the pane's width.

**Debugging:** a probe build logging `ui.max_rect()`, `ui.cursor()` and the table's bound before and after the suspect block showed offsets equal to the settings (2.0 × 21.8 = 43.6, 0.75 × 21.8 = 16.3).

### A probe build sharing another worktree's target directory can leave it stale
**Context:** Devlog 151 — after probe builds of another worktree were built into `worktrees/main/target` (`CARGO_TARGET_DIR`), `cargo build --release` in `main` failed: "method `observe_image_size` is private", though `main`'s source had it public and `cargo metadata` resolved the right paths.

**Fix:** `cargo clean --release -p egui_commonmark_backend_extended`, then build. Better: give probe builds their own target directory.

### A slice's first row height matters for anything that starts with `end_row`
**Context:** Devlog 153 — headings in a viewport slice that started at a heading sat one body row lower than one pass put them.

**Root cause:** the measuring child starts on a row of no height, the viewport slice on a body-height row. Bottom-aligned text does not notice; `ui.end_row()`, which a heading starts with, adds the row's height.

**Fix:** a slice whose first event is a heading (past event 0) starts on a row of no height. Moving the split point's recorded end to the row's top instead overshot by half a row: the measuring pass's row there is not the slice's first row.

### Nested scroll areas snap to pixels at fractional offsets
**Context:** Devlog 159 — code blocks in a viewport slice were painted up to 1.5 pt off one pass's position.

**Cause:** egui's `ScrollArea` rounds its content rect to whole pixels. A code block (or wide table) lays out inside its own horizontal scroll area, so when the document is scrolled by a fractional amount its content snaps by up to a pixel, while text outside a nested scroll area does not.

**Testing:** compare positions at whole-point scroll offsets, or allow a pixel for content inside nested scroll areas.

## egui's `__run_test_ui` has no fonts

**Context:** Devlog 160 — tests of a width bound built from `glyph_width`.

**Cause:** `egui::__run_test_ui` calls `ctx.set_fonts(FontDefinitions::empty())`, so no character has a glyph there: `has_glyph` is false and `glyph_width` is 0 for everything. Code that falls back when a glyph is missing passes every test there without its main path running. egui's default fonts in turn lack most non-Latin scripts, so a check that refuses Hebrew or Devanagari may pass only because the glyph is missing.

**Fix:** run such tests in a `Context::default()` (egui's default fonts) through `ctx.run_ui(..)` and `drop_without_applying_deltas()`, and test a character rule directly as well as through the fonts.

### On a wrapping row, only top-aligned text keeps its line next to a later, taller widget
**Context:** Devlog 150 — in `Embedded image: ![[pic.png]] and embedded note: ![[Beta]].` the link sat well above the words before it, and the words after the image sat below the words before it.

**Root cause:** egui places a wrapping row's widgets one at a time and only grows the row downward. A label is laid out with `first_row_min_height = cursor.height()` (the row's height so far) and its glyphs placed in that box by `valign`. Text before a tall image saw a one-line row (top); text after it saw the image's height and, with egui's default `override_text_valign = Center`, went to the middle; links used `Align::LEFT` as the valign, which is `TOP`. Any alignment but top depends on what came earlier in the row, and earlier labels never move.

**Fix:** top-align the text in a row an image made taller (`tall_image_row`, `inline_text_valign`), and let whatever mirrors a label's layout (the list marker's reference galley) take the label's own valign. Not every taller row: an inline formula's box is taller than a line too, and its baseline is placed for centred text after it; top-aligning all text moved that text 4 px above the formula (`egui_commonmark/tests/rtl_math.rs` caught it). Check with a headless test that reads each text shape's first visible glyph baseline; a leading space has no height, so take the first non-whitespace glyph for x-height.

**Files:** `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (`tall_image_row`, `inline_text_valign`, `emit_text`), `egui_commonmark_backend/src/elements.rs` (`first_line_baseline`), `egui_commonmark_backend/src/misc.rs` (`Link::end`), `egui_commonmark/tests/inline_alignment.rs`, `egui_commonmark/tests/rtl_math.rs`

### A cache that ignores the pane width on purpose must not keep a width from before the first paint
**Context:** Devlog 161 — a table below the first screen came up narrower than the column in most launches, and filled it only now and then.

**Root cause:** the height-aware column widths are keyed without the column budget, so a sidebar drag keeps what a reader arranged, and pane changes are noticed through a bound only visible passes store. Measuring passes lay a table out before its first paint, while the zoom and window size are still arriving, and the widths of such a passing width stayed: no visible bound existed to compare with.

**Fix:** record the budget with the cached widths and fit again when it moved, until the table has been painted. To find such a race, log each pass of the table (visible or not, bound, stored values) and pin the app to two cores (`taskset -c 0,1`), which shifts how time-budgeted passes split.

### A block that changes height on request invalidates its viewer, not `layout_revision`
**Context:** Devlog 152 — opening or closing a `<details>` block moves everything after it.

**Root cause:** `CommonMarkCache::mark_layout_changed` is how images, formulas and diagrams report a new size, but `layout_revision` also feeds both table cache keys (`table_style_key`, `table_layout_key`), so every table measures all its rows again, and every viewer sharing the cache re-measures.

**Fix:** keep a digest of the state on the viewer's `ScrollableCache` (`details_digest`) and compare it where the other invalidations are checked; on a change `forget_layout` and clear the heading positions and active match. `a_toggle_measures_no_table_again` checks it with `table_cells_measured_for_test`.

### State the measuring passes read changes only between frames
**Context:** Devlog 152 — a summary click opens or closes a region.

**Root cause:** one frame lays the document out several times (bootstrap or measuring chunks, the viewport slice, more measurement after it). A click lands in the slice; flipping the state there makes the later passes of the same frame measure the other state. Measuring passes are invisible but egui still hit-tests them.

**Fix:** queue the change in the cache and apply it before anything reads the state in the next frame (`apply_details_changes` at the start of `show_scrollable`); passes only read (`get_temp(..).unwrap_or(default)`, never insert); `interact` only when `ui.is_visible()`; `request_repaint` on the click so the next frame comes.

### A font family can hold several widths at one weight
**Context:** Issue #339, devlog 163 — body text came out condensed on Fedora 45.

**Root cause:** fontconfig groups faces by family name, and Fedora's Noto Sans (like Open Sans on Arch) lists Condensed, SemiCondensed and ExtraCondensed faces under the same name as the normal ones. Choosing a face by style and weight alone leaves them tied, and collection order picks one, which differs between distributions.

**Fix:** rank faces by distance from normal width before weight (`face_order`). Reproduce on a system without such a Noto Sans by picking a family that has condensed faces under its own name (`fc-list : family width | grep -v width=100`) and checking the `Loaded system font` line at `RUST_LOG=md_viewer=info`.

### A pixel comparison of zero needs text in its crop
**Context:** Devlog 165 — an Xvfb scenario compared the document column before and after a reload.

**Root cause:** the crop, sized for an earlier layout, lay inside a code block's background, left of nothing but fill. `main`, which moved the code by 20 lines, and the fix both scored 0 differing pixels.

**Fix:** look at the cropped image once, or assert it holds text (enough non-background pixels), before reading a zero as "nothing moved".

### pulldown-cmark takes a metadata block anywhere, not only at the top

With `ENABLE_YAML_STYLE_METADATA_BLOCKS` (part of `Options::all()`), pulldown-cmark 0.13 checks for a `---` metadata block at every unindented block start (`firstpass.rs`, `scan_metadata_block`), so a `---` rule directly followed by text and later closed by `---` becomes a `MetadataBlock` mid-document (#390). There is no option for "first block only". Parse through `parse_with_front_matter` (backend `pulldown.rs`), which parses only the leading block with the flags and the rest without them; never pass `Options::all()` to `Parser::new_ext` for a document directly.

### A window close request on Xvfb needs WM_DELETE_WINDOW sent by hand

Testing what happens when the user closes the window (devlog 214): Xvfb has no window manager, and `xdotool windowquit` sends `_NET_CLOSE_WINDOW`, which only a window manager turns into a close; nothing reaches the app. Send the client message the window manager would send instead, with python-xlib: a `ClientMessage` of type `WM_PROTOCOLS` with `WM_DELETE_WINDOW` as its first datum, to the app's window. winit reports it as `CloseRequested`, so `ctx.input(|i| i.viewport().close_requested())` is true for one frame and `ViewportCommand::CancelClose` can still keep the window. Without such a check eframe closes the app at once, which is how unsaved edits were lost on quit.

### The renderer's `content_version` decides when it parses, not the text
**Context:** Devlog 215 — Split mode's preview keeps an older text while the reader types in a large document.

**Root cause:** with `CommonMarkViewer::content_version(v)` set, `show_scrollable` keeps its parsed events while `v` is unchanged and never looks at the text. Showing the editor's newer `content` under the old version would index it with the old events' byte ranges: wrong text, or a panic at a character boundary.

**Fix:** a text the preview shows must travel with its own version. The lagging preview gets a copy (`Tab::split_preview`, read through `preview_text`), and the version moves only when the copy does. Anything that computes byte offsets for the preview (the find bar's matches) reads `preview_text`, not `content`.

### Time a preview pass only when its text changed
**Context:** Devlog 215 — the cost of the first preview pass on a new text decides whether Split follows each keystroke.

**Root cause:** `set_view_mode` bumps `content_version` too, but the renderer finds the same text's events by hash (`cached_events_shared`) and only lays it out again, a pass ten times cheaper than a parse. Timed, it called a 3 MB document fast.

**Fix:** a flag set where the text changes (`time_next_pass`: load, reload, an edit the preview takes), taken by the next pass.

### An app test must not wait on the measuring time budget
**Context:** Devlog 216 — `split_preview_keeps_its_text_while_the_divider_moves` passed locally and failed on both CI runners with "Paragraph 30 is measured".

**Root cause:** the app's `preview_pass` helper measures with progressive measurement's time budget (8 ms on the first pass, 4 ms after), not the renderer's `progressive_measure_blocks` hook. The test scrolled to 0 and expected seven passes to have measured half of a 60-paragraph document: true on a fast machine, not on a CI runner.

**Fix:** ask for what the test needs in a way that is not timed: a pending offset past the end (`tab_at(.., 1.0e6)`) measures the whole document at once. Reproduce a slow machine with a CPU quota on a short period, `systemd-run --user --scope -p CPUQuota=25% -p CPUQuotaPeriodSec=2ms <test binary> <name>`. The default 100 ms period lets a few-millisecond budget run unthrottled, so `CPUQuota=20%` alone passed.

### A shortcut that reads the editor's text runs after the editor
**Context:** Devlog 219 — Ctrl+S right after typing left the last keys out of the file.

**Root cause:** the shortcut block in `MarkdownApp::ui` reads the input and acts on it before any panel is drawn, and the editor's `TextEdit` applies the frame's typed text only while it is laid out, in the CentralPanel. When typing and Ctrl+S arrive in the same frame (a busy window: in a 3 MB document the editor had taken 16 of 30 keys typed 30 ms apart when the typing ended, devlog 215), the save writes the text as it was before that frame.

**Fix:** save where the shortcut is read and again after the document pass (`save_tab`, `save_tab_edits`, which writes only when the text differs from the saved one; Print only after the pass). Moving the save alone is not enough: Ctrl+W and Back, handled between the two places, drop a tab's unsaved text, so Ctrl+S then Ctrl+W in one frame would lose the edits. `ctrl_s_saves_the_keys_typed_in_the_same_frame` runs whole app frames: `eframe::CreationContext::_new_kittest` and `eframe::Frame::_new_kittest` build the app and its frame for a test, and `ctx.run_ui(input, |ui| app.ui(ui, &mut frame))` runs one.

### `TextEdit` lays its whole text out once per typed key, not once per frame
**Context:** Devlog 221 — in a 3 MB document the editor fell behind the keyboard (devlog 215: 16 of 30 keys taken when the typing ended).

**Root cause:** egui 0.37's `TextEdit` re-runs its layouter after every event that changes the text, inside the event loop (`builder.rs`, `*galley = layouter(..)`). winit sends each typed character as a key press, its `Text` and a release, so the texts are never adjacent and a slow frame that receives five keys lays the document out five times, which makes the next frame slower still. epaint's per-paragraph cache does not help enough: the rebuild still splits, hashes, looks up and concatenates every paragraph.

**Fix:** join the frame's typed texts before egui sees them (`coalesce_typed_text` in `raw_input_hook`), only across key releases, presses of an allowlist of character keys without Ctrl/Alt/Command, which a `TextEdit` ignores, and Shift going down or up (next lesson); never across Backspace, Enter, arrows, chords, paste or IME, and never with `"\n"` / `"\r"`, which `TextEdit` drops on purpose (newlines come from `Key::Enter`). Test it on whole app frames: the same burst with and without the hook must give the same text.

### `Galley::cursor_from_pos` reads every glyph above the point (vendored epaint)
**Context:** Devlog 221 — an idle Edit-mode frame cost 27 ms at the end of a 3 MB document and 6 ms at the top.

**Root cause:** `cursor_from_pos` calls `Row::char_at` for each row on the way down to the point, and the bidi patch's `char_at` starts with `glyphs.iter().any(Glyph::is_rtl)`: at the end of the text, a scan of all its glyphs (15.9 ms for 182,007 rows). `Tab::editor_frame` called it every frame to find the text at the pane's top.

**Fix:** never call `cursor_from_pos` per frame on a large galley. For a row's start, binary-search `galley.rows` by `max_y` and sum `char_count_including_newline` of the rows above (`galley_row_start_at`, 0.16 ms). `char_indices().nth(n)` over megabytes is 1.3 ms too; skip blocks with `chars().count()`, which is vectorised. When an end-of-document frame is slower than a top-of-document one, look for a walk from the start of the text.

### A test's arrow key in the frame after a click moves the focus out of a `TextEdit`
**Context:** Devlog 221 — a whole-app test typed a burst with ArrowLeft in it right after clicking into the editor, and the keys after it went nowhere.

**Root cause:** egui (0.37) reads arrow keys as focus moves in `Focus::begin_pass` unless the focused widget's filter claims them, and a `TextEdit` sets that filter (`set_focus_lock_filter`) only when it had the focus in the previous frame too. The frame after the click that gave the focus still has the default filter.

**Fix:** in tests, run one empty frame between the click and keys that include arrows (or Tab, Escape). Not an app bug: a window repaints between a click and the next key.

### A capital typed with Shift reaches egui as seven events, not three
**Context:** Devlog 221 — the typed-text joiner passed its unit tests and a whole-app test, made a 5-key frame cost what a 1-key frame does in the timing test, and changed nothing in the real window: a 3 MB document still saved 1.3 s after the last key, on main and on the branch.

**Root cause:** the tests modelled a typed key as winit's press, `Text` and release. On X11 egui-winit 0.37 sends a capital typed with Shift as `Key{ShiftLeft, pressed}`, `ModifiersChanged(SHIFT)`, `Key{W, pressed, SHIFT}`, `Text("W")`, `Key{ShiftLeft, released}`, `ModifiersChanged(NONE)`, `Key{W, released}`: Shift is a key of its own in egui 0.37, and every modifier change is an event. The joiner kept texts apart across both, so it joined only runs of lower-case keys, and the burst (capitals) was not joined at all.

**Fix:** let the joiner pass over Shift's own key presses (`ShiftLeft`, `ShiftRight` on the allowlist) and `ModifiersChanged` without Ctrl/Alt/Command, which egui reads only for the frame's last modifiers. Before trusting a model of the input, log what the real window receives: an env-gated `eprintln!` of the events in `raw_input_hook` on a release build, typed into with `xdotool type` on Xvfb, showed the sequence at once (texts per frame `18->18` before, `11->1` after).

### A skip-ahead list must be searched, not walked with `continue`
**Context:** Devlog 222 — the renderer's parse of a 3 MB text took 327 ms where pulldown-cmark takes 25.

**Root cause:** `latex_delimiters::unprotected_runs` split each block around the protected ranges (inline code, HTML, code blocks) by looping over the *whole* sorted list and `continue`-ing past the ones before and after the block: blocks × ranges, 550 million steps on that text. The list was even merged "for cheap skip-ahead", but nothing skipped. And the pass ran for every text, while it can only change one holding `\(` or `\[`; the same parse also built a whole `pulldown_cmark::Parser` (whose block pass reads the entire text in `new_ext`) to see whether the first block was front matter.

**Fix:** binary-search the first range that can touch the block (`partition_point(|p| p.end <= start)`: merged ranges are disjoint, so their ends are sorted) and `break` at the first that starts past it. Gate each pass on the bytes it needs: `find_rewrites` on `\(` / `\[`, `front_matter_end` on a `---` / `+++` prefix. Before gating, check the gate is exact in the scanner's own code (`scan_run`'s opener; pulldown's `scan_metadata_block` at indent 0) and keep the old code as a test reference to compare on a corpus. Time each step on a large generated document (`parse_cost_on_a_large_document`, `#[ignore]`): the end-to-end number alone did not say where the 300 ms went.

### A reader that keeps no events should visit the parse, not take the cached stream's form
**Context:** Devlog 224 — `wikilink_destinations`, which the app calls on load, on Split's re-parse and per note in the backlinks scan, took 58 ms at 3 MB, more than the renderer's own `parse_events` (54 ms) whose output it read.

**Root cause:** it called `parse_events` to read "the events the viewer draws". That picked the right parse (the viewer's options, LaTeX normalization, `settle_wikilinks`) and the wrong form: `into_static` for every event, adjacent text joined, 546,018 events of 96 bytes collected into a Vec, all of it for the renderer's cache, which keeps the stream. The reader kept a few strings.

**Fix:** `latex_delimiters::visit_events` runs the same parse and calls a closure with each borrowed event (`settle_wikilinks` made generic over the event lifetime): 26 ms. Pin "the same events" with a test that compares the visited events with `parse_events`' after joining adjacent text on both sides, over a corpus and in every flag combination. Measure before shaving the owned stream itself: reserving its Vec to the exact count saved 1–4 ms, and joining text pieces costs about nothing (each join also leaves an event out of the Vec). Most of what is left is the ~52 MB the stream writes.

### An uncapped catch-up runs before the cap meant to bound it
**Context:** Devlog 228 — after a live reload of a 3 MB file, the first preview pass took 0.65–1.4 s for a reader in the middle and 2.5 s for one following the end, although the anchor's measuring on a bootstrap pass is capped at 100 ms.

**Root cause:** `show_scrollable` forgot the whole layout on a new text, and the view stayed at the reader's offset. The viewport pass's catch-up (`measure_from_frontier` with `MeasureBudget::Nothing`, so the slice has positions to paint) runs before the anchor's capped measuring, and it measured from the top down to the reader in one go. The cap never got a turn.

**Fix:** keep what does not need measuring again: the layout of the events before the first change (`reusable_prefix`). When adding a time cap, look for any uncapped path to the same work earlier in the frame; time the first pass after the event at the reader's real offset, not at the top, where the catch-up has nothing to do.

### A `Start` event's range covers its whole block
**Context:** Devlog 228 — comparing two event streams for their first difference found it at the start of the list or quote that held an edit, not at the edit.

**Root cause:** pulldown-cmark gives `Start(tag)` the range of the whole block, so an edit inside a block moves the end of every enclosing `Start` while the events between them are the same.

**Fix:** compare a `Start` by its tag and start offset; the edited event or the `End` whose range moved is the difference.

### A timing loop's previous iteration can warm egui's galley cache
**Context:** Devlog 228 — the same first preview pass after a reload took 37 ms on main and 60 ms in the branch's emulation of main (the layout forgotten), at the same offset and with the same cache.

**Root cause:** egui keeps a laid-out text only while each pass uses it. The test reloaded the edit and the base text back to back. On main the base text's first pass measured the document from the top to the reader again, so the edit's pass found every paragraph above the reader still laid out. In the branch the base text's pass measured only from the cut, so the emulated "before" laid them out cold. Neither matches a reader, between whose reloads the app paints frames that evict what they do not draw.

**Fix:** let a few passes run between the timed events (`read_on` in `reload_cost_on_a_large_document`), so the timed pass meets the galley cache a reader's would. When an emulation of the old code disagrees with the old code itself, look at what the step before the timed one left in egui's caches before looking at the timed code.

### An event path that bypasses `process_event` skips the handlers that end a block's state
**Context:** Devlog 229 — a GFM table in a blockquote.

**Root cause:** `start_tag(Tag::Table)` sets `is_table`, and only `table()`, which `process_event` calls after each event, takes the table's events and resets it; `end_tag(TagEnd::Table)` did nothing, since no path was meant to reach it. Both quote paths (`quote_event` and the collected `quote_events`) called `event()` alone. The table's cells went through the text path as wrapping labels, and `is_table` stayed set. The next event `process_event` saw then ran `table()`, whose `parse_table` collects events up to an `End(Table)` that never came: it took the rest of the document. A stream that ends inside a table is not cached, so every pass did it again. A 1 MB document with a quoted table near the top measured 147 pt, showed nothing after the quote and cost 10 ms a frame.

**Fix:** every path that dispatches events hands a table to `table()` (`quote_event` also lowers its depth, since the table's `End` never reaches it), and `end_tag(TagEnd::Table)` resets the flag as a guard.

**How to catch it:** a new event path is a new place for every block handler `process_event` runs after `event()` (`table`, `blockquote`, `item_list_wrapping`, `def_list_def_wrapping`). Grep the call sites of `self.event(` and check what each one skips. A flag set by `start_tag` and reset only by a handler leaks silently: the split-point tests of devlog 136 had no table in a quote, and everything rendered "fine" up to the quote.

### A frame's passes share their input
**Context:** Devlog 231 — a test that left the reader's place by scrolling up landed the text 43 pt off.

**Root cause:** egui runs a discarded pass again on the same input, and the caller of `show_scrollable` passed the frame's `pending_scroll_offset` to every pass. The first pass applied a move of the place's coordinates (1589 pt down) at its start; the second read the same offset as if it were in the moved coordinates, and its exit from the place took the text elsewhere.

**Fix:** `ScrollableCache::place_shift` records the shift the frame's passes made (by `cumulative_frame_nr`), and an offset given again is translated by it first. Any state a pass changes that gives an offset its meaning must be keyed by the frame, not applied twice: md-viewer takes its offsets once a frame, so only the renderer's own tests hit this one.

### A test harness must give the screen in points at the current zoom
**Context:** Devlog 231 — an app test of a zoom step saw the preview's width change twice, the second time back to the zoom-1 geometry, while the real app changes it once.

**Root cause:** `RawInput::screen_rect` is in points. egui rescales it only on the frame the zoom factor changes; egui-winit gives the window's physical size over the new pixels per point on every frame. `app_frame` passed 1200 × 800 points at any zoom, so from the second zoomed frame on, the app laid itself out for a window 1.25 times larger.

**Fix:** divide the harness's window size by `ctx.zoom_factor()`, as `zoomed_preview_pass` does. Before chasing a bug only a zoomed test shows, check its geometry against the real app (a diag build on Xvfb).

### A layout kept aside keeps whatever the view's offset is in
**Context:** Devlog 231 — the second Preview→Split on a 3 MB document froze for 1.65 s, where the first took 0.7 s.

**Root cause:** each pane's ScrollArea keeps its own offset in egui memory. Split's offset was in the coordinates of the reader's place, a layout laid out ahead of the measurement. Parking the layout for the mode switch (devlog 230) dropped the place, so when the layout came back, the restored measured layout read that offset as its own, about 3.3 M points past its frontier, and the catch-up measured down to it before the app's anchor came back two frames later.

**Fix:** the parked layout keeps its place. When a layout's coordinate system can change (a place, a shift), whatever is kept with it, or outside it in egui memory, must come back in the same coordinates.

### Theme changes must keep the document's text size

**Context:** Devlog 232 — selecting the light style after setting Huge text changed the body from 24 px to 13 px.

**Fix:** apply text sizes with `Context::all_styles_mut`, as for the shared chrome settings. `global_style_mut` changes only the active light or dark style; the other retains its defaults.

---

### A kept `Galley` goes stale when egui rebuilds the font texture

**Problem:** galleys kept across frames outside egui's own cache show wrong letters after a font change, or once the texture passes 80 % full: their glyphs point into the old texture.
**Fix:** each frame lay out a short probe text through `fonts.layout_no_wrap` and keep its `Arc`. egui empties its galley cache together with the texture, so a probe that is not `Arc::ptr_eq` to the kept one means: lay out again. The kept `Arc` also makes sure the address is not used anew. (`src/edit_text.rs`, devlog 240)

### A text background is as high as the section's line height, hung from the ascent

**Problem:** `TextFormat::background` with a `line_height` larger than the font's own sits low: the text touches its top.
**Fix:** leave `line_height` at `None` for the section with the background and give it to a neighbour in the same row (here the backticks), which keeps the row's height. (devlog 240)

### `Galley::cursor_from_pos` is the nearest gap, not the character pointed at

**Problem:** hit-testing a link or label by the cursor's index misses on the right half of its last character, and a one-character label misses half of its clicks.
**Fix:** when `pos_from_cursor(cursor).left()` is right of the pointer, step one character back. (`src/side_notes.rs`, devlog 261)

### Something drawn before a block in the same event ends its being the first

**Problem:** a viewport slice skips the empty row above its first block (`Newline::should_not_start_newline_forced`), and the flag is cleared after that block's event. A line drawn above the block inside the same event leaves the block without its row, in slices only, so the page moves by 15 pt when it scrolls there.
**Fix:** clear the flag right after the line. (devlog 262)

### Two parses of one document drift apart

**Problem:** the page rewrote `\(…\)` before parsing and the outline, export and word count did not, so they disagreed about what is a formula.
**Fix:** parse documents only through `egui_commonmark_extended::ReadText`. (devlog 265)

### A tight list's text has no paragraph

**Problem:** code that looks for text inside `Paragraph`, `Heading` or `Table` finds nothing in `- one line` lists: the inline events stand directly in the `Item`. (devlog 265)

### The first `End` of a container may be an inner one's

**Problem:** collecting a quote's or item's events up to the first `End(BlockQuote)` cuts it off after a nested one; what follows is drawn outside.
**Fix:** count the depth (`whole_quote`). (devlog 265)

### A picture shrunk by the graphics card loses one-pixel lines

**Problem:** a texture drawn at about half its size, with mipmaps too, softens small letters, and a horizontal line of one pixel can vanish altogether.
**Fix:** draw the vector picture at the pixels it takes and put it on whole pixels (`Diagram::texture_at`, `on_pixels`). (devlog 266)

### A font that has a script's letters may not be able to write it

**Problem:** Noto Sans Math has Arabic letters for formulas but no joining rules. Placed before the script fallbacks it counted as covering Arabic, and words fell apart into single letters.
**Fix:** install the scripts' own faces first, the signs' face after them, the CJK faces last. (`src/system_fonts.rs`, devlog 270)

### A picture taken with the pointer outside the window shows the last hover

**Problem:** moving the pointer off the window does not tell the app; what it was over stays highlighted.
**Fix:** move it to an empty corner inside the window (`away` in `scripts/readme-screenshots.sh`). (devlog 270)

### A widget that misses one pass loses the keyboard and that frame's keys

**Context:** Devlog 272 — a block edited in place closed by itself in a long document, and what was typed next was lost.
**Gotcha:** egui drops the focus of a widget that was not drawn in a pass, and the pass `request_discard` asks for gets no input events: only the first one has them.
**Fix:** Tell "the reader scrolled it away" (`time_since_last_scroll`, a button down) from "the layout moved". In the second case ask for the focus again and keep the pass's typing for the next one (`InPlace::held`).

### What is painted over text takes its contrast

**Problem:** a translucent selection painted after the page made the letters grey; painted before the page, the ground of code blocks hid it.
**Fix:** put the marks into the paint list right before the text shape they belong to (`paint_under_text`, `PaintList::mutate_shape`), found by the rows of its galley. (devlog 274)

### A block opened after the page's pass has no gap in it yet

**Problem:** the open block was drawn in the pass that opened it, found no gap, took it for lost and scrolled the page to it.
**Fix:** skip drawing it in that pass; the discarded pass after it has the gap. (devlog 274)

### What a drag changes has to be known before the layout

**Problem:** a width read from a handle after the page was laid out changed between the two passes of one frame. The second pass, asked for to put the text back in its place, was a new layout again and showed the wrong place.
**Fix:** read the handle's response (`Context::read_response`) before the layout, and only in the first pass (`current_pass_index() == 0`), as egui's panels do. (devlog 277)

### Pictures ten times a second do not show a jump of one frame

**Problem:** a series of screenshots of a drag looked steady in a build that jumped 40 times.
**Fix:** record the virtual display (`ffmpeg -f x11grab -framerate 60`) and compare the rows of neighbouring frames; check a handle was really taken by looking for its line under the pointer. (devlog 277)

### A key pressed while the edited block has no keyboard is taken by the page

**Problem:** the block was out of view for one frame, which can last a second on a busy computer. Ctrl+Z in that time was the page's undo, which closes the block, and all later typing was lost.
**Fix:** ask "is a block open that will get the keyboard back" (`Tab::block_seeks`), not only "does a text field have it". (devlog 278)

### egui runs two passes a frame, and the third `request_discard` is ignored

**Problem:** a change that needs three passes to settle paints the unfinished second one.
**Fix:** `Options::max_passes`. A test shows it by checking the state after every single frame; setting it to 1 in a test gives the frames of a busy computer. (devlog 278)

### A double click that opens something lands on moved text

**Problem:** the first click opened the block, its signs moved the words, and egui's double click selected whatever was under the pointer by then.
**Fix:** keep what the first click was on and select that at the second press (`OpeningClick`). (devlog 279)

### `TableBuilder` cannot gain columns under the same id

**Problem:** widths kept from the last frame were used for a table that had more columns now: "Added more `Table` columns than were pre-allocated", an assertion in debug builds.
**Fix:** drop kept widths of another length (`last_column_widths`). (devlog 279)

### A scroll fade in the wrong colour

**Problem:** egui's fade at a scroll area's edge uses the ui stack's background. A ground painted by hand is not in the stack, and the edge shows a strip in the page's colour.
**Fix:** give the `Frame` around the scroll area the fill. (devlog 279)

### A panel leaves an unpainted bar beside it

**Problem:** egui clips a panel to its dragged width but moves the parent's cursor past what its contents need. Contents wider than the panel leave a strip nobody paints.
**Fix:** lay them out in a child ui that does not report its size (`SidebarSizing::inside`). (devlog 280)

### A click on a sidebar's divider reaches the page

**Problem:** the page's widgets lie over half of the divider. egui looks for the drag and the click target apart, so drags work and clicks go to the page.
**Fix:** a strip that only senses clicks, added after the page (`sidebar_dividers`). (devlog 280)

### Single frames of 20 to 160 ms at random places

**Problem:** on a busy computer the kernel puts a large memory page together while the app waits, because mimalloc asks for them with `madvise(MADV_HUGEPAGE)`. A profile of the app's own code shows nothing.
**Fix:** mimalloc's `no_thp` feature. To tell such a stall from waiting for a processor, compare the two numbers of `/proc/thread-self/schedstat` around the frame. (devlog 284)

### A list in a popup shrinks but never grows back

**Problem:** an `egui::Area` lays its contents out in the size they had last, and a `ScrollArea` in it takes no more than that. Once short, the `/` menu stayed one row high.
**Fix:** give the list's height with `ui.set_height`, and ask for a second pass when it changed. (devlog 284)

### Moving a column beside where it belongs lays it out again

**Problem:** a column that glides sideways through its margins has another layout signature in every frame.
**Fix:** shift it when drawing only (`CommonMarkViewer::column_shift`). (devlog 281)

### A new stable Rust can fail the renderer job without a code change

**Context:** 2026-12-25 — `renderer` failed on a pull request that touched no Rust. CI had moved from Rust 1.100.1 to 1.101.0, whose E0308 message adds "help: consider using `&mut` instead".

**Root cause:** CI uses the current stable, and the macro crate's trybuild test compares compiler messages with `egui_commonmark_macros/tests/fail/*.stderr` word for word.

**Fix:** copy "ACTUAL OUTPUT" from the CI log into the `.stderr` file (or run the test with `TRYBUILD=overwrite` on the same Rust version), after checking that only the wording changed. An older Rust then fails the test.

### Adding one syntax to a large syntect set stalls for half a second

**Problem:** `SyntaxSet::into_builder` unpacks every definition and `build` links them all anew. two-face has 220.
**Fix:** a `SyntaxSet` of its own for the addition, and highlight with the set the definition came from: a `SyntaxReference` works only with its own. (devlog 285)

### Showing an editor's text in another way than it is

**Context:** a line break shown as a space, signs that take no room.
**Fix:** give the layouter a text of the same bytes and characters (one-byte stand-ins, drawn next to nothing wide). Caret, clicks and selection then need no mapping. `galley.text()` is that text, and egui's double and triple clicks go by it. (devlog 285)

### The keyboard stays on a dialog's button when the next dialog has the same id

**Context:** quitting with several files that changed on disk asks about one after the other. After Enter on "Overwrite", the next question opened with the keyboard still on "Overwrite": a second Enter would have overwritten that file too.
**Fix:** give each question's `egui::Modal` an id of its own, so its buttons are new ones without the focus: per tab (`devlog 299`), and per question when the same one is asked again after the file changed under it (`Versions::id`, devlog 300).

### A full disk in a test without one

**Fix:** on Linux every write to `/dev/full` fails with "No space left on device". A symbolic link to it, placed where the code writes its temporary file, makes `File::create` open it: no small disk, no root. Never rename or read such a link: reading `/dev/full` does not end. (devlog 299)

### An id made from the path is not the tab's

**Context:** `Tab::id` was a hash of the path. With one file in two tabs, a search by id always found the first: Ctrl+S looked at the wrong one, Close Others dropped the twin's edits, and a "find the tab, ask about it" loop never ended.
**Fix:** hash a number of the tab with the path (`document_id`). It still changes with the document and comes back on Back, which egui's state per document relies on. (devlog 299)

### Replacing a file somebody is still writing to loses the rest

**Context:** a program writes a file in two parts through one open handle. A rename over the file between them leaves the second part in the old, nameless file.
**Fix:** before replacing a file that changed since it was read, wait until its modification time is half a second old, and compare its bytes with those read right before the rename. In tests, set the time with `File::set_modified` instead of sleeping. (devlog 300)

### A wait that starts a clock must also stop it

**Context:** "wait at most 3 s" kept the time of its first check. A check that led to nothing (Ctrl+S while a block was open) left the clock running, and the next real wait was over before it began. Clearing the time at the limit instead restarted the clock at the next look of the same save, which waited another 3 s.
**Fix:** start the clock where the wait is needed, clear it where the wait ends or is put off, and at the limit let the time stay until the file rests. (devlog 300)

### A block about to open is not in the text yet

**Context:** keys typed over a selection are held for the block that opens in the next pass (`InPlace::held`, `open_next`). A close, a quit or a Ctrl+S a frame later closed the block, or found none, and the keys were gone with it.
**Fix:** `Tab::keys_pending` says so, and `MarkdownApp::typing_in_frame` says that the frame's typed keys still wait for the document's pass, which comes after the keys are read: `request_unsaved_action` holds the action for either (at most a second), Ctrl+S and `finish_saves` wait for them too, and the window's close button counts them as unsaved edits. Keys held in a tab that is not shown cannot arrive: it is not rendered. (devlog 300)

### Ctrl+W in a block deletes the last word

**Context:** egui's `TextEdit` binds Ctrl+W to deleting the previous word, as in Emacs. In an open block the app's Ctrl+W closes the tab and egui deletes the word typed just before, in the same frame; keys typed in the frame of a Ctrl+Q, a Back or the window's close button stay.
**Fix:** none wanted; a test about keys typed in the frame of a close uses Ctrl+Q. (devlog 300)

### A question has the keyboard, but keys still arrive

**Context:** under the Save / Don't Save question F2 still opened a block, which the save the answer led to closed again.
**Fix:** where a key opens something, check `unsaved_prompt` and `disk_conflict` first. (devlog 300)

### A block closed and opened again loses the space just typed

**Context:** closing a block trims its end. Merging on Ctrl+S closes the block and opens it again, and "Ana comes. " plus "Then" became "Ana comes.Then".
**Fix:** `Tab::block_caret` returns what closing drops before the caret, and `go_on_typing` puts it back as a held `Paste` event (a `Text` event of a lone line break is ignored by egui). (devlog 300)
