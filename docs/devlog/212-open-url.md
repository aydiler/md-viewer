# Feature: Open a web address as a document

**Status:** ✅ Complete
**Branch:** `feature/open-url`
**Date:** 2026-12-05
**Lines Changed:** new `src/url_fetch.rs`; `src/main.rs`, `Cargo.toml`, docs

## Summary

A README on GitHub, a gist or any Markdown file on a web server could only be
read in md-viewer after downloading it. md-viewer now opens a web address as a
document: File → Open URL…, `md-viewer https://…`, or Ctrl+Click on an
`http(s)` link to a `.md` / `.markdown` file. The text is read on a background
thread and shown in a read-only tab backed like the standard-input tab (devlog
140/147).

## Features

- [x] File → Open URL…: a small window with an address field, Open and Cancel;
      Enter opens, Esc cancels, an address without `http://` / `https://` is
      refused with a red hint and a disabled Open button.
- [x] Command line: `md-viewer https://…` / `http://…` → `StartupTarget::Url`;
      no session restore, the Explorer keeps its saved folder (as for `-`).
- [x] Ctrl+Click on a web Markdown link (in any document) opens it in a new
      md-viewer tab; a plain click still goes to the browser.
- [x] GitHub `blob` pages and gists are read from their raw text (`raw_url`).
- [x] Relative images and links of a web document resolve against its folder;
      a relative link clicked in it opens the web address it names.
- [x] A `#fragment` on the address lands on its heading.
- [x] Errors in the error bar: HTTP status, timeout, not UTF-8, larger than
      10 MB, network errors.
- [x] Opening an address that is already open reads it again into that tab.
- [x] Top bar shows "Fetching <name>…" while a fetch runs, and the address
      instead of a path for a web tab.

## Key Discoveries

### ehttp's timeout only covers the body

`ehttp::Request::fetch_raw_native` configures ureq with
`timeout_recv_body(request.timeout)` only (and for body-carrying methods its
`with_timeout` flag is even inverted). A server that accepts the connection and
never answers would leave the fetch pending for good. The thread cannot be
cancelled, so `UrlFetches::poll` gives up on a fetch after `FETCH_DEADLINE`
(45 s), reports a timeout and drops its late result.

### `fetch_blocking` reads without a limit

`ehttp::fetch_blocking` reads the whole body (`as_reader()` is unlimited in
ureq 3). `fetch_markdown` therefore uses `fetch_raw_native` and reads the body
itself through `read_capped` (`Read::take(cap + 1)`), so a huge download stops
one byte past 10 MiB. Only inherent methods of the returned
`http::Response<ureq::Body>` are used, so ureq need not be a direct dependency.

### The renderer opens every unhooked link as written

`follow_link` hands an unhooked destination to `ctx.open_url(OpenUrl::new_tab(..))`
unresolved, and always with `new_tab: true`, so Ctrl cannot be read from the
command. `redirect_link_opens` rewrites the frame's `OutputCommand::OpenUrl`
commands after the document pass instead: it makes a web document's relative
destinations absolute (`url_fetch::resolve_link`, against the raw address) and,
with Ctrl held (the frame's `ctrl_held`), takes out a web Markdown address and
fetches it. No renderer change was needed.

### Web documents hook only their fragments

`parse_document_with_stats` resolves local links against the document's folder.
For a web document that is the pseudo path's folder (the current directory),
so `guide.md` would be hooked as a file there, or reported missing.
`document_link_hooks` keeps only `#fragment` hooks for a `<url-…>` path; the
rest are left to the renderer and `redirect_link_opens`. Wikilinks get no hook
either (a web document has no notes folder), so they do nothing on a click.

### One pseudo path per address

Tabs, egui ids, history steps and `open_tab_paths` all go by `Tab::path`. The
stdin tab can use one fixed name because there is only ever one; web tabs get
`<url-{fnv1a64:016x}>` (`url_document_name`), so two addresses never share an
id.

## Architecture

### New/Modified Structs

```rust
struct VirtualDocument {          // replaces Tab::stdin_markdown
    markdown: String,
    url: Option<String>,          // None = standard input
}
// Tab::virtual_doc: Option<VirtualDocument>
// MarkdownApp::url_fetches: url_fetch::UrlFetches, open_url_dialog: OpenUrlDialog
// StartupTarget::Url(String)
```

### Gating

`Tab::is_virtual()` (= `is_stdin() || source_url().is_some()`) replaces the
`is_stdin()` checks that mean "no file on disk": Edit mode (`set_edit_mode`,
the toolbar toggle, View → Edit Mode), `reload`, `save_to_disk`, `has_file`
(watching, session tabs, recent places, folds), the watcher retry, tab labels
and the tab context menu's file actions, "Copy Link with File", backlinks, and
fold bookkeeping in `apply_loaded_content`. `load_file` restores either kind
of virtual document when Back returns to its pseudo path
(`is_virtual_document`). `is_stdin()` remains for the "stdin" title and the
save error's wording.

### New Functions

| Function | Purpose |
|----------|---------|
| `url_fetch::raw_url` | GitHub blob page → raw.githubusercontent.com; gist → `/raw` |
| `url_fetch::url_file_name` | Tab title: last path segment, decoded, else host |
| `url_fetch::url_base` | The address's folder, the tab's `base_uri` |
| `url_fetch::resolve_link` | A relative destination in a web document, made absolute |
| `url_fetch::is_web_url` / `is_markdown_url` | CLI / dialog check; Ctrl+Click check |
| `url_fetch::read_capped`, `decode_body`, `fetch_markdown` | Body cap, UTF-8 (BOM dropped), the blocking fetch |
| `url_fetch::UrlFetches` | `url-fetch` threads, mpsc results, deadline |
| `Tab::from_url`, `source_url`, `is_virtual`, `location`, `document_base_uri` | Web tab |
| `MarkdownApp::start_url_fetch`, `poll_url_fetches`, `open_url_tab` | Fetch → tab |
| `MarkdownApp::render_open_url_dialog` | File → Open URL… |
| `redirect_link_opens`, `document_link_hooks` | Link handling in web documents |

## Testing

- `url_fetch::tests`: `raw_url_rewrites_github_blob_pages_and_gists`,
  `url_file_name_is_the_last_path_segment_or_the_host`,
  `url_base_is_the_documents_folder`, `web_and_markdown_urls_are_recognised`,
  `relative_links_resolve_against_the_raw_document`,
  `fragments_split_off_the_address`, `body_is_capped_and_must_be_utf8`,
  `fetch_reads_markdown_from_a_local_server` (a `TcpListener` on 127.0.0.1
  serving one response each: 200, 404 and a non-UTF-8 body; no internet).
- `main.rs`: `startup_target_classifies_the_command_line_path` (http/https
  addresses, `ftp://` and `https:notes.md` stay files),
  `url_tab_resolves_against_its_address_and_stays_in_memory`,
  `link_opens_resolve_in_web_documents_and_ctrl_opens_markdown_here`, and the
  existing stdin tab test.

## Future Improvements

- [ ] A relative link in a GitHub page resolves to its raw address, so a plain
      click shows raw text in the browser; mapping raw addresses back to `blob`
      pages for the browser would be nicer.
- [ ] Reload a web tab on demand (today: open the same address again).
- [ ] Remember web documents in the recent files.
