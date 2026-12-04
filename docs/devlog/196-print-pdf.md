# Feature: Print and Export as PDF

**Status:** ✅ Complete
**Branch:** `feature/print-pdf`
**Date:** 2026-12-04
**Lines Changed:** see the PR, in `src/print_pdf.rs` (new), `src/export_html.rs`, `src/main.rs`

## Summary

md-viewer could export a document as one HTML file (devlog 181) but not print it or save it as a PDF. Both are now
built on that export:

- **File → Export as PDF…** asks for a `.pdf` path, writes the HTML export to the system's temp folder and has a
  headless Chromium-family browser print it to PDF there; the PDF is then copied to the chosen path.
- **File → Print…** (Ctrl+Shift+P) writes the HTML export with a script that opens the print dialog once the page has
  loaded, to the temp folder, and opens it in the default browser.
- The page's stylesheet has an `@media print` block, so both print light, full width, without splitting code blocks,
  tables, images, formulas or alerts, and without a heading at the foot of a page.

## Features

- [x] Export as PDF through a headless browser found per OS
- [x] Print through the default browser
- [x] Print stylesheet
- [x] Top bar notices and error-bar messages as for the HTML export

## Key Discoveries

### Chromium's switches

- Since Chrome 132 `--headless` is the new headless mode and the old one is a separate `chrome-headless-shell`;
  `--headless=new` selects the new mode from Chrome 112 on, and earlier versions read any `--headless` value as
  headless. md-viewer passes `--headless=new`.
- The header and footer (date, title, file URL, page numbers) are switched off with `--no-pdf-header-footer`; before
  Chrome 111 the switch was `--print-to-pdf-no-header`. Chromium ignores switches it does not know, so both are passed.
- The browser runs with a profile of its own in the temp folder (`--user-data-dir`), so a browser the user has open
  with the default profile is not touched, and with `--password-store=basic`, so no keyring prompt appears.
- Headless printing leaves out backgrounds unless the page asks for them: the print block sets
  `print-color-adjust: exact`, or code blocks and striped rows would lose their background in the PDF.
- Chromium's exit status is 0 in some failures; the export also checks that the PDF exists and is not empty. It prints
  to a temp PDF and copies it, so a failed or timed-out run leaves an earlier file at the output path as it was.

### Dark mode in print

The page's dark colours, and the dark code theme `highlight_css` adds under `@media (prefers-color-scheme: dark)`,
would also apply to print on a system in dark mode. Both queries are now `@media screen and (prefers-color-scheme:
dark)` (the code theme's is rewritten in `export_page`, so the renderer is unchanged), and the print block sets
`color-scheme: light`. Not seen in a browser in dark mode: headless Chromium 157 kept `prefers-color-scheme: light`
for a printed probe page with `--force-dark-mode` and with `--blink-settings=preferredColorScheme=0`, so the PDF path
cannot be made dark from the command line to try it. A unit test checks that no unrestricted dark query is left.

### Links from a page in the temp folder

The HTML export leaves Markdown links as written and makes wikilinks relative to the output folder. A page in the temp
folder would send relative links to the temp folder, so `PageTarget::Pdf` and `PageTarget::Print` turn every local
link (no scheme, not `#fragment`, not `//host`) and every wikilink into a `file://` URL of the document's folder
(`absolute_file_link`, `desktop_launch::file_uri`), keeping `?query` and `#fragment`. In-page links (`#heading`,
footnotes) stay as they are. In the sample PDF, `[link](other.md#setup)` is a URI annotation to
`file:///…/other.md#setup` next to the document. Images, formulas and diagrams are already `data:` URIs or inline SVG.

## Architecture

### `src/export_html.rs`

- `PageTarget { File(out_dir), Pdf, Print }` and `export_page(input, target)`; `export_html(input, out_dir)` is
  `export_page(input, PageTarget::File(out_dir))`.
- `PRINT_SCRIPT`, added before `</body>` for `Print` only.
- `Links { RelativeTo(out_dir), Absolute }` passed to `rewrite_events`; `is_local_path_link`, `absolute_file_link`.
- `PAGE_CSS`: screen-only dark colours and the `@media print` block.

### `src/print_pdf.rs`

| Function | Purpose |
|----------|---------|
| `browser_candidates(platform, env)` | Where to look, per OS: names on `PATH` on Linux (chromium, chromium-browser, google-chrome, google-chrome-stable, microsoft-edge, microsoft-edge-stable, brave, brave-browser); `.app` bundles in `/Applications` and `~/Applications` on macOS; Chrome, Edge, Brave and Chromium below `ProgramFiles`, `ProgramFiles(x86)` and `LOCALAPPDATA` on Windows |
| `find_browser(candidates, path_var)` | The first that exists and is executable |
| `system_browser()` | Both, with this system's environment |
| `pdf_arguments(page_url, pdf, profile)` | The browser's command line |
| `export_pdf(input, out, browser, timeout)` | The PDF job: `NO_BROWSER_MESSAGE` without a browser, else page, browser (stopped after `PDF_TIMEOUT`, 90 s), copy; temp files removed by `TempPath`'s `Drop` |
| `write_print_page(input)` | The Print page in the temp folder; print pages older than an hour are removed first |
| `default_pdf_name(path)` | `notes.md` → `notes.pdf` |

### `src/main.rs`

- `SaveKind { Html, Pdf }` gives `pick_save_file` and the Tkinter fallback their title, filter and extension.
- `ExportKind { Html, Pdf, Print }`: `export_rx` and `export_done` carry it, and it gives the top bar's text
  ("Exporting…" / "Exported to <name>", "Preparing to print…" / "Opened in the browser to print"), the thread name and
  the message for a thread that ended without an answer.
- `can_export`, `active_export_input`, `ask_export_path` and `start_export` are shared by `export_active_tab_html`,
  `export_active_tab_pdf` and `print_active_tab`.
- Ctrl+Shift+P sets `print_request` (Ctrl+P stays Quick Open).

## Testing Notes

- Unit tests: candidate lists per OS, PATH lookup order (a non-executable file is passed over), the arguments, the
  no-browser path with an empty PATH (error text, no output, no temp files), a fake browser script (output written,
  arguments seen, link to the document's folder, no print script, temp folder empty), a failing, a silent and a hanging
  browser (the output keeps its earlier content; the hang is stopped at the timeout), the print script only in the
  Print page, the print CSS and the screen-only dark rules, and the absolute links.
- `real_browser_prints_a_pdf` (ignored) prints `MDV_PDF_SAMPLE` to `MDV_PDF_OUT` with the system's browser. Run with
  Chromium 157 and Google Chrome 157 on a sample with code, a table, an image, math and a mermaid diagram: two letter
  pages, no header or footer, all five drawn.
- File → Print… was not run end to end here: it opens the default browser on the desktop.

## Future Improvements

- [ ] A page size setting (the PDF takes the browser's default, Letter or A4 by locale).
- [ ] A setting for the browser's path, for a browser installed elsewhere.
- [ ] Under the snap or Flatpak the browser may not see the sandbox's temp folder; not tried.
