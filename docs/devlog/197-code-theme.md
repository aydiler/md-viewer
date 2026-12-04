# Feature: Code block colour themes

**Status:** ✅ Complete
**Branch:** `feature/code-theme`
**Date:** 2026-12-04

## Summary

Code blocks were always drawn in base16-ocean. View → Code Theme now has a Dark Mode and a Light Mode submenu listing syntect's bundled themes (InspiredGitHub, Solarized, base16 eighties/mocha/ocean) and every `.tmTheme` file in md-viewer's themes folder (`~/.local/share/md-viewer/themes` on Linux, the folder the session state is stored in plus `themes`). "Open Themes Folder" creates the folder and opens it. The choice is remembered.

While checking it on screen, a fenced block tagged with a language's name (```` ```rust ````, ```` ```python ````) turned out never to be highlighted by syntect: the renderer looked the tag up as a file extension only, so only ```` ```rs ```` or ```` ```py ```` got syntect's colours and the rest got egui's plain highlighter. It now looks the tag up by extension or name (`find_syntax_by_token`), as the HTML export already did.

## Features

- [x] View → Code Theme → Dark Mode / Light Mode, bundled themes then custom ones
- [x] Custom `.tmTheme` files read from the themes folder on a `code-theme-scan` thread, at startup and whenever the menu opens
- [x] Files that do not parse, or that are named like a bundled theme, are skipped and counted in the menu (hover for the reasons)
- [x] Open Themes Folder
- [x] Persisted as `code_theme_dark` / `code_theme_light`
- [x] ```` ```rust ```` and other full language names are highlighted by syntect

## Key Discoveries

### The highlighted-code cache was not keyed on the theme

`CodeBlock::end` caches each block's highlighted `LayoutJob` in `syntax_layouts` under a key of its text, language, dark mode, font size and line height. The theme name was missing, so switching themes kept the old colours (the frame background, which `pre_syntax_highlighting` sets each pass, did change). The key now hashes `options.curr_theme(ui)`.

### A name the cache lacks must not reach the renderer

`CommonMarkCache::curr_theme` falls back to the default theme silently for a name it does not have. A custom theme is read in the background, so for the first frames it is unknown; had md-viewer passed its name anyway, the fallback colours would be cached under that name and stay after the theme arrived. `CodeThemes::prepare` copies the chosen custom theme into the tab's cache when the cache lacks it and passes the default name while the theme is still unknown.

### Language tags by name

`SyntaxSet::find_syntax_by_extension("rust")` is `None`. `find_syntax_by_token` tries the extension and then the syntax name, case-insensitively. Highlighting only sets colours, so the layout of these blocks is unchanged (`plain_job_has_the_highlighted_geometry`).

## Architecture

- Renderer backend (`misc.rs`): `SyntaxTheme` (syntect's `Theme`), `bundled_syntax_themes()`, `parse_syntax_theme(bytes)`, `CommonMarkCache::add_syntax_theme(name, theme)` and `has_syntax_theme(name)`; the theme name joins the code layout cache key; `syntax_highlighting` uses `find_syntax_by_token`.
- `src/code_theme.rs`: `themes_dir()` (`eframe::storage_dir("md-viewer")/themes`), `scan_themes` (stems of `*.tmTheme`, sorted, parsed once; bundled names win), `CodeThemes` (chosen names, the lists, the pending scan; `menu_shown` / `end_frame` rescan on the frame after the menu opens; `prepare` per tab before each preview pass; `persisted`).
- `MarkdownApp::code_themes`, `render_code_theme_menu`, `PersistedState::code_theme_dark` / `code_theme_light`.

## Testing

- Renderer `tests/code_theme.rs`: a theme change highlights the block again (fails without the theme in the key), bundled names are listed and a parsed theme can be added, ```` ```rust ```` gets the same colours as ```` ```rs ```` (fails with the extension-only lookup).
- App `code_theme::tests`: folder scan (valid, broken, bundled-named, non-theme files, a folder named `*.tmTheme`), missing folder, `prepare` falls back until the theme is read (fails if the name is passed through unchecked), persistence of a changed choice only, one rescan per menu opening; `code_themes_survive_a_persistence_roundtrip`.
- Xvfb: the menu lists the bundled themes, the custom one after a separator and "1 theme file(s) not loaded" for a broken file; choosing the custom theme recolours the block.

## Future Improvements

- ~~The HTML export still uses base16-ocean's light and dark colours (`highlight_css`); it could follow the chosen themes.~~ Done in devlog 201.
- A theme's own background could also tint inline code.
