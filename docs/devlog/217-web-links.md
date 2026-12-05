# Feature: Links inside web documents open in md-viewer

**Status:** ✅ Complete
**Branch:** `feature/web-links`
**Date:** 2026-12-06
**Lines Changed:** +530 / -90 in `src/main.rs`, +473 / -14 in `src/url_fetch.rs` (most of it tests); docs

## Summary

A web document (devlog 212) read like a dead end: a plain click on a link to
another Markdown file in it opened the raw text in the browser, only
Ctrl+Click read it into md-viewer (in a new tab), and a `[[wikilink]]` did
nothing at all. Following a set of notes published on a web server or in a
GitHub repository meant one tab per page and no Back.

Now a plain click on a link to a web `.md` / `.markdown` file in a web
document reads it into the same tab, as a step Back returns from; Ctrl+Click
still opens a new tab. A `[[wikilink]]` names `name.md` next to the web
document and is followed the same way. Links to anything else (web pages,
images, other files) still go to the browser.

## Features

- [x] Plain click on a relative or absolute link to a web `.md` / `.markdown`
      file in a web document: read into the same tab; Back returns to the
      previous web document at its place, Forward goes on again (both from
      memory, no new request).
- [x] Ctrl+Click: a new tab, as before.
- [x] A `#fragment` on the link lands on its heading; a pure `#fragment`, or
      a link to the document's own address (as given or as its raw GitHub
      address), stays an in-document jump.
- [x] `[[name]]`, `[[name|label]]` and `[[name#heading]]` in a web document
      resolve to `name.md` next to it (spaces as `%20`, a name that ends in
      `.md`, `.markdown` or `.txt` as it is), plain click → same tab,
      Ctrl → new tab, landing on the heading. `[[#heading]]` jumps within the
      document.
- [x] Links to anything else go to the browser with their absolute address.
- [x] While the document is read the top bar shows "Fetching <name>…"; an
      error goes to the error bar and the tab keeps its document.
- [x] A double click on a link reads the page once.
- [x] If the tab was closed, or went on to another document, before the
      page arrived, it opens in a new tab instead.
- [x] Pointing at a wikilink in a web document reads nothing (no local
      "Not found" preview).

## Key Discoveries

### A tab can hold several in-memory documents now

Devlog 212's `Tab::virtual_doc` held one document: the tab's own, at its
own pseudo path, which was enough while a web or stdin tab could only leave
for local files. Following web links in place means Back must return to a
web document that is no longer the one shown, so the field became
`virtual_docs: Vec<VirtualDocument>`, each with its pseudo path
(`<stdin>` or `<url-…>`). `virtual_doc_at(path)` replaces the single-slot
lookups in `is_stdin`, `source_url` and `load_file` (now via
`load_virtual_doc`). `prune_virtual_docs` drops the documents neither the tab
nor its Back / Forward history reaches any more after each in-place web
navigation, since each can be up to 10 MiB.

### `Tab::id` names the document, not the tab

`apply_loaded_content` sets `id = Id::unique(&path)`, so the id changes with
every document a tab loads and two tabs on one document share it. A fetch for
"this tab" (`FetchTarget::Tab(id)`) therefore means "the tab still showing
the document the link was clicked in": `landing_tab` takes the active tab if
it has that id, else the first one that does, else none, and the page opens
in a new tab. That is also the right thing when the reader pressed Back while
the page was being read: the result does not replace what they went back to.

### Wikilinks were already parsed, only filtered out

`parse_document_with_stats` registers a `[[target]]` hook for every
wikilink the renderer draws, web documents included; `document_link_hooks`
dropped them for a `<url-…>` path. Keeping them makes the renderer set the
hook on a click (an unhooked wikilink never reaches `OpenUrl`: `follow_link`
skips it). `Tab::resolve_wikilinks` must then skip web documents, or it would
resolve `[[note]]` against the pseudo path's folder (the current directory)
and the Explorer's folder, and could start a folder walk for a missing note.

### A wikilink name is not a URL

`[[Re: plans]]` joined as `Re:%20plans.md` parses as a URL with the scheme
`re:`, and `resolve_link` returns `None` for a destination with a scheme.
`wikilink_url` writes `./` before the encoded name. It percent-encodes what a
URL path cannot hold plus `#`, `?` (they would start a fragment or query),
`%` (a name, not an escape) and `\` (the URL parser takes it for `/`).

### Keyboard Back and Forward stepped twice

Seen in the Xvfb check, not caused by this change: one Alt+← from the third
document of a tab's history landed on the first. `MarkdownApp::update` acts
on `go_back` / `go_forward` after reading the keys and again after the menu
bar, where the ◀ / ▶ buttons set the same flags; the keyboard's `true` was
never cleared, so each key press navigated twice. The buttons stepped once
(they set the flag after the first check). It went unnoticed as long as
most tabs had a single Back step. Fixed in a separate commit: the first check
takes the flags (`std::mem::take`).

## Architecture

### New/Modified Structs

```rust
// src/url_fetch.rs
enum WebLinkAction {                       // a click in a web document
    Fetch { url: String, new_tab: bool, fragment: Option<String> },
    Browser(String),
    InDocument(Option<String>),
}
enum FetchTarget { NewTab, Tab(egui::Id) } // where a fetched page opens
struct FetchRequest { url, fragment, target } // UrlFetches::start's argument
// FetchDone gains `target`; Pending keeps its FetchRequest (dedupe, deadline)

// src/main.rs
struct VirtualDocument { path: PathBuf, markdown: String, url: Option<String> }
// Tab::virtual_doc: Option<VirtualDocument> → Tab::virtual_docs: Vec<VirtualDocument>
```

### New Functions

| Function | Purpose |
|----------|---------|
| `url_fetch::web_link_action` | Classify a destination clicked in a web document: fetch (same tab / Ctrl new tab, with fragment), browser (absolute address), or in-document jump |
| `url_fetch::wikilink_url` | `[[name]]` → address of `name.md` next to the web document |
| `url_fetch::wikilink_action` | A wikilink click: fetch, or a jump for `[[#h]]` and the document's own name |
| `url_fetch::FetchRequest::new` | A request from an address with its fragment |
| `web_document_click` | A hooked click in a web document → `WebLinkAction` (wikilink or other) |
| `landing_tab` | The tab a `FetchTarget::Tab` result lands in, if any |
| `Tab::open_web_document` | Replace the shown web document with a fetched one, pushing a Back step |
| `Tab::virtual_doc_at`, `keep_virtual_doc`, `prune_virtual_docs`, `load_virtual_doc` | The tab's in-memory documents |
| `MarkdownApp::follow_web_links` | Start fetches / do in-document jumps / open the browser for a frame's web-link actions |
| `MarkdownApp::open_url_in_tab` | Land a `FetchTarget::Tab` result |

### Data flow

```
click in web document
  ├─ unhooked link → renderer OpenUrl → redirect_link_opens
  │     → url_fetch::web_link_action → Browser (kept, absolute) | Fetch / InDocument (taken out)
  └─ hooked [[wikilink]] → check_link_hooks → web_document_click → wikilink_action
→ follow_web_links: Fetch → start_url_fetch(FetchRequest{target: NewTab | Tab(tab.id)})
                    InDocument → apply_fragment_navigation + Back step
→ url-fetch thread → poll_url_fetches → landing_tab
     → Some(i): open_url_in_tab → Tab::open_web_document (+ fragment)
     → None:    open_url_tab (new tab, or the tab already on that address)
```

`redirect_link_opens` keeps its devlog 212 behaviour in local documents: only
Ctrl+Click on a web Markdown address is taken out, for a new tab.

## Testing

- `url_fetch::tests`:
  `web_links_to_markdown_are_fetched_and_the_rest_go_to_the_browser` (plain
  and Ctrl × relative / absolute Markdown, HTML, image, `mailto:`, `#frag`,
  `#`, the document's own address in other spellings, GitHub raw
  resolution), `wikilinks_name_a_markdown_file_next_to_the_web_document`
  (spaces, folders, extensions, `:` `%` `?`, non-ASCII, GitHub,
  `[[#h]]`, own name, unparsable base),
  `fetches_two_pages_of_one_server_for_their_targets` (`serve_pages`: one
  local `TcpListener` serving several paths; a new-tab and a tab-target fetch,
  a double start read once, a 404 for its target).
- `main.rs`: `link_opens_in_web_documents_read_markdown_here_and_ctrl_in_a_new_tab`
  (replaces the devlog 212 test), `wikilinks_in_a_web_document_name_notes_next_to_it`
  (hooks for `[[name|label]]`, `[[name#h]]`, `[[#h]]`; click actions; no
  preview), `web_link_reads_into_the_same_tab_and_back_returns` (Back /
  Forward between web documents, pruning, the same address again),
  `fetched_web_documents_land_in_the_tab_clicked_in` (a local server, a
  link and a wikilink fetched for the tab, landing with its fragment, a new
  tab once the tab moved on); `url_tab_resolves_against_its_address_and_stays_in_memory`
  now expects the wikilink hook and that no local note resolves.
- Xvfb with `python3 -m http.server` serving `a.md`, `b.md`, `My Notes.md`:
  plain click → same tab at the heading, Back / Forward without a new request,
  wikilink with a heading → same tab, wikilink with a space → `My%20Notes.md`,
  Ctrl+Click → new tab.

## Future Improvements

- [ ] Show which tab a background landing went to (a tab switched away from
      while the page was read changes without notice).
- [ ] Hover preview of a web link from the fetched text.
- [ ] Map raw GitHub addresses back to `blob` pages for links handed to the
      browser (devlog 212's open point).
