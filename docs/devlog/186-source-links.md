# Feature: links to source files open them

**Status:** ✅ Complete
**Branch:** `feature/source-links`
**Date:** 2026-12-02

## Summary

Gap 1 of the third gap review. Agents' reports cite files all the time (`[main.rs](src/main.rs#L42)`), and
md-viewer did nothing useful with such a link: only Markdown links were hooked, so the renderer handed the raw
relative destination to `ctx.open_url`, which resolved it against nothing. Now a link to a local file the viewer
does not show itself opens it:

- a text file in the text editor (the Open in Editor chain of devlog 180), at the line a `#L42`, `#L42-L50` or
  `#L42C5` fragment names when the editor takes one;
- an image, a PDF, an archive or another binary, and a folder, with the system's default program;
- a file that does not exist reports in the error bar.

Ctrl+Click does the same: such a file has no tab to open.

## Architecture

- `is_local_source_link` (`src/main.rs`): `classify_destination` says `Local` and the path has no Markdown extension
  (`has_markdown_extension`: `.md`, `.markdown`, `.txt`, which the viewer opens itself). `LinkCollector` hooks these
  destinations next to Markdown links.
- The link-hook click path asks `source_link_target`: `split_link_fragment`, `resolve_local_link_path` against the
  document's folder, an existence check, and `source_line_fragment` for the line. `MarkdownApp::open_source_file`
  then launches on the `desktop-launch` thread (`launch_in_background`, errors through `launch_errors`): a folder
  or a `has_binary_extension` name, or a file whose first 8 KiB hold a NUL (`looks_like_text`, read on that
  thread), goes to `default_app_launch` (`xdg-open`, `open`, Explorer); anything else to `editor_launches_at`.
- `src/desktop_launch.rs`: `editor_launches_at(path, line, env, platform)` (`editor_launches` is it with no line).
  `$VISUAL` gets the line in its editor's syntax (`line_arguments`: VS Code and forks `-g f:N`, Zed and Sublime
  `f:N`, Kate and KWrite `-l N f`, gedit, gVim and Emacs `+N f`, JetBrains IDEs `--line N f`); with a line on Linux
  the `text/plain` handler's own program (`desktop_entry_program`: `org.kde.kate.desktop` → `kate`) is tried before
  `gtk-launch`, which cannot pass a line. Any other editor opens the file without one.

## Key Discoveries

- **Hooked destinations are auto-linked in prose.** The renderer links text that spells a registered hook exactly
  (`registered_auto_link_ranges`), as it already does for Markdown links: a document that links `Cargo.toml` once
  now also links the bare word `Cargo.toml` elsewhere. Same rule as before for Markdown links; noted, not changed.

## Testing

- `links_to_files_the_viewer_does_not_show_are_source_links`, `a_line_fragment_names_its_first_line`,
  `a_source_link_resolves_against_the_document_folder` (main.rs); `a_line_goes_to_editors_that_take_one`,
  `a_known_text_handler_is_started_at_the_line_before_gtk_launch`, `a_binary_file_opens_with_its_default_program`
  (desktop_launch.rs). Nothing real is started.
- Mutants caught: the line fragment ignored; Markdown links counted as source links; VS Code without `-g`.
- Xvfb (:102, a bus that does not exist, stubs for `xdg-open`, `gtk-launch`, `gio`, `xdg-mime`, `code`, `kate`
  first on PATH, each logging its call): with `VISUAL=code`, `#L3` ran `code -g …/app.rs:3` and the plain link
  `code …/app.rs`; the picture and the folder ran `xdg-open`; a missing file showed in the error bar. Without
  `$VISUAL` and Kate as the text handler, `#L3` ran `kate -l 3 …/app.rs`, and a Ctrl+Click on the plain link ran
  `gtk-launch org.kde.kate.desktop …/app.rs` with no new tab. No real editor or launcher ran.
