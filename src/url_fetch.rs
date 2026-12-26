// SPDX-License-Identifier: GPL-3.0-or-later
//! Open a web address as a document (devlog 212).
//!
//! File → Open URL…, `md-viewer https://…` and a Ctrl+Click on an
//! `http(s)` link to a `.md` / `.markdown` file read the Markdown over the
//! network on a `url-fetch` thread ([`UrlFetches::start`]); the app polls the
//! results in `ui()` and opens each in a tab backed like the standard-input
//! tab: in memory, read-only, never watched or saved in the session. GitHub
//! `blob` pages and gists are read from their raw form ([`raw_url`]), and the
//! document's relative links and images resolve against its folder
//! ([`url_base`]). Inside a web document (devlog 217) a plain click on a link
//! to another web Markdown file, or on a `[[wikilink]]`, reads it into the
//! same tab as a step Back returns from ([`web_link_action`],
//! [`wikilink_action`], [`FetchTarget::Tab`]).

use std::fmt;
use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// The most a document read from the web may be: 10 MiB.
pub(crate) const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// How long receiving the body may stall before the request fails.
pub(crate) const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a fetch may take in all before the app stops waiting for it:
/// `ehttp` bounds only the body, so a connection that never answers would
/// otherwise keep "Fetching…" up for good.
const FETCH_DEADLINE: Duration = Duration::from_secs(45);

/// Why a web address could not be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FetchError {
    /// The server answered with a status other than 2xx.
    Status { code: u16, reason: String },
    /// The connection or the body stalled for too long.
    Timeout,
    /// The body is not UTF-8 text.
    NotUtf8,
    /// The body is larger than [`MAX_BODY_BYTES`].
    TooLarge,
    /// Anything else: no connection, DNS, TLS, an invalid address.
    Network(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status { code, reason } if reason.is_empty() => write!(f, "HTTP {code}"),
            Self::Status { code, reason } => write!(f, "HTTP {code} {reason}"),
            Self::Timeout => write!(f, "the server did not answer in time"),
            Self::NotUtf8 => write!(f, "the document is not UTF-8 text"),
            Self::TooLarge => write!(
                f,
                "the document is larger than {} MB",
                MAX_BODY_BYTES / (1024 * 1024)
            ),
            Self::Network(message) => write!(f, "{message}"),
        }
    }
}

/// Whether `text` is an `http://` or `https://` address with a host: what
/// the command line and the Open URL dialog take as a web document.
pub(crate) fn is_web_url(text: &str) -> bool {
    let text = text.trim();
    // Spelled out: the URL parser also takes `https:notes.md` (a file name
    // with a colon) as `https://notes.md/`.
    let head = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    if !head.starts_with("http://") && !head.starts_with("https://") {
        return false;
    }
    url::Url::parse(text).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty())
    })
}

/// Whether a link destination is an `http(s)` address of a Markdown file
/// (its path ends in `.md` or `.markdown`), which Ctrl+Click opens in a tab.
pub(crate) fn is_markdown_url(text: &str) -> bool {
    let Ok(url) = url::Url::parse(text) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    path.ends_with(".md") || path.ends_with(".markdown")
}

/// Split `url` into the address to fetch and its `#fragment`, if any.
pub(crate) fn split_fragment(url: &str) -> (&str, Option<&str>) {
    match url.split_once('#') {
        Some((address, fragment)) if !fragment.is_empty() => (address, Some(fragment)),
        Some((address, _)) => (address, None),
        None => (url, None),
    }
}

/// The address the Markdown text itself is served at. A GitHub file page,
/// `github.com/<owner>/<repo>/blob/<ref>/<path>`, becomes
/// `raw.githubusercontent.com/<owner>/<repo>/<ref>/<path>`, and a gist,
/// `gist.github.com/<user>/<id>`, becomes `gist.github.com/<user>/<id>/raw`
/// (GitHub redirects that to the gist's first file). The page's query and
/// fragment are dropped there. Any other address is returned as given.
pub(crate) fn raw_url(text: &str) -> String {
    let Ok(url) = url::Url::parse(text) else {
        return text.to_owned();
    };
    if !matches!(url.scheme(), "http" | "https") {
        return text.to_owned();
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let segments: Vec<&str> = url
        .path_segments()
        .map(|segments| segments.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    match (host.as_str(), segments.as_slice()) {
        ("github.com" | "www.github.com", [owner, repo, "blob", reference, path @ ..])
            if !path.is_empty() =>
        {
            format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{reference}/{}",
                path.join("/")
            )
        }
        ("gist.github.com", [user, id]) => format!("https://gist.github.com/{user}/{id}/raw"),
        _ => text.to_owned(),
    }
}

/// The name a web document's tab shows: the last segment of its path,
/// percent-decoded, else the host, else the address itself.
pub(crate) fn url_file_name(text: &str) -> String {
    let Ok(url) = url::Url::parse(text) else {
        return text.to_owned();
    };
    let last = url
        .path_segments()
        .and_then(|mut segments| segments.rfind(|s| !s.is_empty()))
        .map(|segment| {
            percent_encoding::percent_decode_str(segment)
                .decode_utf8_lossy()
                .into_owned()
        });
    last.or_else(|| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| text.to_owned())
}

/// The folder of a web document, ending in `/`: what its relative links and
/// images resolve against (the renderer's `base_uri`). Query and fragment
/// are dropped. An address that does not parse is returned as given.
pub(crate) fn url_base(text: &str) -> String {
    let Ok(mut url) = url::Url::parse(text) else {
        return text.to_owned();
    };
    url.set_query(None);
    url.set_fragment(None);
    let path = url.path();
    let folder = path[..path.rfind('/').map_or(0, |slash| slash + 1)].to_owned();
    url.set_path(if folder.is_empty() { "/" } else { &folder });
    url.to_string()
}

/// A link destination clicked in a web document, as an absolute address:
/// a relative one resolved against the document's raw address. `None` for a
/// destination that already has a scheme or is only a `#fragment`, which
/// stay as they are.
pub(crate) fn resolve_link(document_url: &str, destination: &str) -> Option<String> {
    if destination.is_empty()
        || destination.starts_with('#')
        || url::Url::parse(destination).is_ok()
    {
        return None;
    }
    url::Url::parse(&raw_url(document_url))
        .ok()?
        .join(destination)
        .ok()
        .map(String::from)
}

/// What a click on a link in a web document does (devlog 217).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WebLinkAction {
    /// Read the web Markdown file at `url` (no fragment) into md-viewer:
    /// into the tab clicked in, or with Ctrl a tab of its own; then land on
    /// the heading `fragment` names.
    Fetch {
        url: String,
        new_tab: bool,
        fragment: Option<String>,
    },
    /// Anything but a web Markdown file: the browser opens this address.
    Browser(String),
    /// The document itself: jump to the heading its `#fragment` names, or
    /// stay where the reader is without one.
    InDocument(Option<String>),
}

/// What a click on the link `destination` in the web document at
/// `document_url` does (devlog 217): a `#fragment`, or a link to the
/// document's own address, jumps within it; a relative or absolute link to
/// an `http(s)` `.md` / `.markdown` file is fetched, into the same tab or,
/// with `ctrl`, a new one; anything else goes to the browser, a relative
/// destination resolved against the document ([`resolve_link`]).
pub(crate) fn web_link_action(destination: &str, document_url: &str, ctrl: bool) -> WebLinkAction {
    let destination = destination.trim();
    if let Some(fragment) = destination.strip_prefix('#') {
        return WebLinkAction::InDocument(Some(fragment.to_owned()).filter(|f| !f.is_empty()));
    }
    let address = resolve_link(document_url, destination).unwrap_or_else(|| destination.to_owned());
    if !is_markdown_url(&address) {
        return WebLinkAction::Browser(address);
    }
    let (address, fragment) = split_fragment(&address);
    markdown_link_action(document_url, address, fragment, ctrl)
}

/// A click on a link to the web Markdown file at `address`, from the web
/// document at `document_url`.
fn markdown_link_action(
    document_url: &str,
    address: &str,
    fragment: Option<&str>,
    ctrl: bool,
) -> WebLinkAction {
    let fragment = fragment.map(str::to_owned);
    if is_same_document(document_url, address) {
        return WebLinkAction::InDocument(fragment);
    }
    WebLinkAction::Fetch {
        url: address.to_owned(),
        new_tab: ctrl,
        fragment,
    }
}

/// Whether `address` names the web document at `document_url`, as given or
/// as its raw text (a GitHub page's links resolve against the raw address).
fn is_same_document(document_url: &str, address: &str) -> bool {
    let parse = |text: &str| {
        url::Url::parse(text).ok().map(|mut url| {
            url.set_fragment(None);
            url
        })
    };
    let Some(address) = parse(address) else {
        return false;
    };
    [document_url.to_owned(), raw_url(document_url)]
        .iter()
        .any(|document| parse(document).as_ref() == Some(&address))
}

/// What a note name in a wikilink's address must not hold as it is: the
/// characters a URL path cannot (space, quotes, angle and curly brackets),
/// those that would start a query or a fragment, `%`, which would read as an
/// escape, and `\`, which the URL parser takes for `/`.
const WIKILINK_NAME: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'\\')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// The address of the note a `[[note]]` wikilink in the web document at
/// `document_url` names (devlog 217): `note.md` next to the document (a
/// name that ends in `.md`, `.markdown` or `.txt` as it is), with spaces
/// and the other characters a URL path cannot hold percent-encoded
/// (`My Note` → `My%20Note.md`). `/` keeps separating folders. `None` for an
/// empty name or an address that does not parse.
pub(crate) fn wikilink_url(document_url: &str, note: &str) -> Option<String> {
    let note = note.trim();
    if note.is_empty() {
        return None;
    }
    let lower = note.to_ascii_lowercase();
    let file = if [".md", ".markdown", ".txt"]
        .iter()
        .any(|extension| lower.ends_with(extension))
    {
        note.to_owned()
    } else {
        format!("{note}.md")
    };
    let encoded = percent_encoding::utf8_percent_encode(&file, WIKILINK_NAME).to_string();
    // `./` keeps a name with a colon (`Re: plans`) from reading as a scheme.
    let relative = if encoded.starts_with('/') {
        encoded
    } else {
        format!("./{encoded}")
    };
    resolve_link(document_url, &relative)
}

/// What a click on a `[[note#heading]]` wikilink in the web document at
/// `document_url` does (devlog 217): the note's address ([`wikilink_url`])
/// is fetched as [`web_link_action`] fetches a link, landing on `heading`;
/// an empty note (`[[#heading]]`) or the document's own name jumps within
/// it. `None` when the note has no address.
pub(crate) fn wikilink_action(
    document_url: &str,
    note: &str,
    heading: Option<&str>,
    ctrl: bool,
) -> Option<WebLinkAction> {
    if note.trim().is_empty() {
        return Some(WebLinkAction::InDocument(heading.map(str::to_owned)));
    }
    let address = wikilink_url(document_url, note)?;
    Some(markdown_link_action(document_url, &address, heading, ctrl))
}

/// Read `reader` to its end, unless it holds more than `cap` bytes.
pub(crate) fn read_capped(
    reader: impl Read,
    cap: usize,
) -> io::Result<Result<Vec<u8>, FetchError>> {
    let mut bytes = Vec::new();
    reader.take(cap as u64 + 1).read_to_end(&mut bytes)?;
    Ok(if bytes.len() > cap {
        Err(FetchError::TooLarge)
    } else {
        Ok(bytes)
    })
}

/// The Markdown in a fetched body: UTF-8, without a byte-order mark.
pub(crate) fn decode_body(bytes: Vec<u8>) -> Result<String, FetchError> {
    let mut text = String::from_utf8(bytes).map_err(|_| FetchError::NotUtf8)?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Ok(text)
}

/// A transport error, as the error bar words it.
fn network_error(message: &str) -> FetchError {
    let lower = message.to_ascii_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        FetchError::Timeout
    } else {
        FetchError::Network(message.to_owned())
    }
}

/// Fetch the Markdown at `url` (the address to request, see [`raw_url`]),
/// blocking: on a worker thread only.
pub(crate) fn fetch_markdown(url: &str) -> Result<String, FetchError> {
    let mut request = ehttp::Request::get(url);
    request.timeout = Some(FETCH_TIMEOUT);
    request.headers.insert(
        "Accept",
        "text/markdown, text/x-markdown, text/plain;q=0.9, */*;q=0.8",
    );
    let mut response = request
        .fetch_raw_native(true)
        .map_err(|error| network_error(&error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(FetchError::Status {
            code: status.as_u16(),
            reason: status.canonical_reason().unwrap_or_default().to_owned(),
        });
    }
    let bytes = read_capped(response.body_mut().as_reader(), MAX_BODY_BYTES)
        .map_err(|error| network_error(&error.to_string()))??;
    decode_body(bytes)
}

/// Where a fetched document opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FetchTarget {
    /// A tab of its own, or the tab already showing the address.
    NewTab,
    /// The tab that showed the document with this id (`Tab::id`) when the
    /// link was clicked (devlog 217): the new document replaces it there,
    /// as a step Back returns from. If no tab shows it any more (closed, or
    /// gone on to another document), a new tab.
    Tab(egui::Id),
}

/// A web document to read, and where it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FetchRequest {
    /// The address as the reader gave it, without its fragment.
    pub(crate) url: String,
    /// The `#fragment` to land on once the document is open.
    pub(crate) fragment: Option<String>,
    pub(crate) target: FetchTarget,
}

impl FetchRequest {
    /// A request for `url` as the reader gave it, fragment and all.
    pub(crate) fn new(url: &str, target: FetchTarget) -> Self {
        let (address, fragment) = split_fragment(url.trim());
        Self {
            url: address.to_owned(),
            fragment: fragment.map(str::to_owned),
            target,
        }
    }
}

/// A finished fetch.
pub(crate) struct FetchDone {
    /// The address as the reader gave it, without its fragment.
    pub(crate) url: String,
    /// The `#fragment` to land on once the document is open.
    pub(crate) fragment: Option<String>,
    /// Where the document opens.
    pub(crate) target: FetchTarget,
    pub(crate) result: Result<String, FetchError>,
}

/// A fetch in flight.
struct Pending {
    id: u64,
    request: FetchRequest,
    started: Instant,
}

/// The app's fetches: started on `url-fetch` threads, polled in `ui()`.
pub(crate) struct UrlFetches {
    tx: Sender<(u64, FetchDone)>,
    rx: Receiver<(u64, FetchDone)>,
    pending: Vec<Pending>,
    next_id: u64,
}

impl Default for UrlFetches {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            pending: Vec::new(),
            next_id: 0,
        }
    }
}

impl UrlFetches {
    /// Fetch the document `request` names in the background; `ctx` is
    /// asked to repaint when it is done. The same request while one is in
    /// flight (a double click on a link) starts nothing.
    pub(crate) fn start(&mut self, request: FetchRequest, ctx: &egui::Context) -> io::Result<()> {
        if self
            .pending
            .iter()
            .any(|pending| pending.request == request)
        {
            return Ok(());
        }
        let id = self.next_id;
        self.next_id += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let FetchRequest {
            url,
            fragment,
            target,
        } = request.clone();
        std::thread::Builder::new()
            .name("url-fetch".into())
            .spawn(move || {
                let result = fetch_markdown(&raw_url(&url));
                let done = FetchDone {
                    url,
                    fragment,
                    target,
                    result,
                };
                let _ = tx.send((id, done));
                ctx.request_repaint();
            })?;
        self.pending.push(Pending {
            id,
            request,
            started: Instant::now(),
        });
        Ok(())
    }

    /// Whether a fetch is in flight.
    pub(crate) fn is_busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The name of the document the oldest fetch in flight reads, for the
    /// top bar.
    pub(crate) fn busy_name(&self) -> Option<String> {
        self.pending
            .first()
            .map(|pending| url_file_name(&pending.request.url))
    }

    /// The fetches finished since the last call, and those given up on
    /// after [`FETCH_DEADLINE`] (a timeout; their late result is dropped).
    pub(crate) fn poll(&mut self) -> Vec<FetchDone> {
        let mut done = Vec::new();
        // The sender lives in `self`, so the channel never disconnects.
        while let Ok((id, finished)) = self.rx.try_recv() {
            if let Some(at) = self.pending.iter().position(|p| p.id == id) {
                self.pending.remove(at);
                done.push(finished);
            }
        }
        let now = Instant::now();
        self.pending.retain(|pending| {
            let expired = now.duration_since(pending.started) > FETCH_DEADLINE;
            if expired {
                done.push(FetchDone {
                    url: pending.request.url.clone(),
                    fragment: None,
                    target: pending.request.target,
                    result: Err(FetchError::Timeout),
                });
            }
            !expired
        });
        done
    }
}

/// Serve `pages` (path, Markdown) over HTTP on a local port until the test
/// process ends, one connection per request; any other path is a 404.
/// Returns the base address, `http://127.0.0.1:<port>`.
#[cfg(test)]
pub(crate) fn serve_pages(pages: &[(&str, &str)]) -> String {
    use std::io::Write;
    let pages: Vec<(String, String)> = pages
        .iter()
        .map(|(path, body)| ((*path).to_owned(), (*body).to_owned()))
        .collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            // The request head, up to its blank line.
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                match stream.read(&mut byte) {
                    Ok(1) => head.push(byte[0]),
                    _ => break,
                }
            }
            let head = String::from_utf8_lossy(&head);
            let path = head.split_whitespace().nth(1).unwrap_or_default();
            let (status, body) = pages
                .iter()
                .find(|(page, _)| page == path)
                .map_or(("404 Not Found", "nope"), |(_, body)| ("200 OK", body));
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/markdown; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{address}")
}

/// Poll `fetches` until `count` fetches are done, for at most ten seconds.
#[cfg(test)]
pub(crate) fn wait_for_fetches(fetches: &mut UrlFetches, count: usize) -> Vec<FetchDone> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut done = Vec::new();
    while done.len() < count && Instant::now() < deadline {
        done.extend(fetches.poll());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(done.len(), count, "fetches still pending");
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn raw_url_rewrites_github_blob_pages_and_gists() {
        assert_eq!(
            raw_url("https://github.com/aydiler/md-viewer/blob/main/README.md"),
            "https://raw.githubusercontent.com/aydiler/md-viewer/main/README.md"
        );
        assert_eq!(
            raw_url("https://github.com/o/r/blob/v1.2/docs/guide/intro.md?plain=1"),
            "https://raw.githubusercontent.com/o/r/v1.2/docs/guide/intro.md"
        );
        assert_eq!(
            raw_url("http://www.github.com/o/r/blob/abc123/a.md"),
            "https://raw.githubusercontent.com/o/r/abc123/a.md"
        );
        assert_eq!(
            raw_url("https://gist.github.com/someone/0123abcd"),
            "https://gist.github.com/someone/0123abcd/raw"
        );
        // Left as given: other hosts, other GitHub pages, raw addresses.
        for unchanged in [
            "https://example.com/docs/README.md",
            "https://github.com/o/r",
            "https://github.com/o/r/tree/main/docs",
            "https://github.com/o/r/blob/main",
            "https://raw.githubusercontent.com/o/r/main/README.md",
            "https://gist.github.com/someone/0123abcd/raw",
            "not a url",
        ] {
            assert_eq!(raw_url(unchanged), unchanged);
        }
    }

    #[test]
    fn url_file_name_is_the_last_path_segment_or_the_host() {
        assert_eq!(
            url_file_name("https://example.com/docs/README.md"),
            "README.md"
        );
        assert_eq!(url_file_name("https://example.com/docs/"), "docs");
        assert_eq!(
            url_file_name("https://example.com/a/My%20Notes.md?x=1"),
            "My Notes.md"
        );
        assert_eq!(url_file_name("https://example.com"), "example.com");
        assert_eq!(url_file_name("https://example.com/"), "example.com");
        assert_eq!(url_file_name("garbage"), "garbage");
    }

    #[test]
    fn url_base_is_the_documents_folder() {
        assert_eq!(
            url_base("https://example.com/docs/README.md"),
            "https://example.com/docs/"
        );
        assert_eq!(
            url_base("https://example.com/docs/README.md?raw=1#intro"),
            "https://example.com/docs/"
        );
        assert_eq!(
            url_base("https://example.com/docs/"),
            "https://example.com/docs/"
        );
        assert_eq!(url_base("https://example.com"), "https://example.com/");
        assert_eq!(url_base("http://h:8080/a.md"), "http://h:8080/");
    }

    #[test]
    fn web_and_markdown_urls_are_recognised() {
        assert!(is_web_url("https://example.com/a.md"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(is_web_url("  https://example.com/x  "));
        assert!(!is_web_url("ftp://example.com/a.md"));
        assert!(!is_web_url("file:///tmp/a.md"));
        assert!(!is_web_url("example.com/a.md"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https:notes.md"));

        assert!(is_markdown_url("https://example.com/a.md"));
        assert!(is_markdown_url("https://example.com/A.MARKDOWN?x=1#top"));
        assert!(!is_markdown_url("https://example.com/a.html"));
        assert!(!is_markdown_url("https://example.com/"));
        assert!(!is_markdown_url("guide.md"));
        assert!(!is_markdown_url("file:///tmp/a.md"));
    }

    #[test]
    fn relative_links_resolve_against_the_raw_document() {
        assert_eq!(
            resolve_link("https://example.com/docs/README.md", "guide.md").as_deref(),
            Some("https://example.com/docs/guide.md")
        );
        assert_eq!(
            resolve_link("https://example.com/docs/README.md", "../img/a.png").as_deref(),
            Some("https://example.com/img/a.png")
        );
        assert_eq!(
            resolve_link(
                "https://github.com/o/r/blob/main/docs/README.md",
                "intro.md"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/o/r/main/docs/intro.md")
        );
        assert_eq!(resolve_link("https://example.com/a.md", "#setup"), None);
        assert_eq!(
            resolve_link("https://example.com/a.md", "https://other.org/b.md"),
            None
        );
        assert_eq!(
            resolve_link("https://example.com/a.md", "mailto:x@y.z"),
            None
        );
    }

    #[test]
    fn web_links_to_markdown_are_fetched_and_the_rest_go_to_the_browser() {
        use WebLinkAction::{Browser, Fetch, InDocument};
        let document = "https://example.com/docs/README.md";
        let fetch = |url: &str, new_tab: bool, fragment: Option<&str>| Fetch {
            url: url.to_owned(),
            new_tab,
            fragment: fragment.map(str::to_owned),
        };

        for ctrl in [false, true] {
            // Relative and absolute Markdown files: fetched, into this tab
            // on a plain click and a new one with Ctrl.
            assert_eq!(
                web_link_action("guide.md", document, ctrl),
                fetch("https://example.com/docs/guide.md", ctrl, None)
            );
            assert_eq!(
                web_link_action("../api/Setup.MARKDOWN#install", document, ctrl),
                fetch(
                    "https://example.com/api/Setup.MARKDOWN",
                    ctrl,
                    Some("install")
                )
            );
            assert_eq!(
                web_link_action("https://other.org/b.md?x=1#top", document, ctrl),
                fetch("https://other.org/b.md?x=1", ctrl, Some("top"))
            );
            // Anything else goes to the browser, relative ones resolved.
            assert_eq!(
                web_link_action("page.html", document, ctrl),
                Browser("https://example.com/docs/page.html".into())
            );
            assert_eq!(
                web_link_action("img/logo.png", document, ctrl),
                Browser("https://example.com/docs/img/logo.png".into())
            );
            assert_eq!(
                web_link_action("https://other.org/x.html", document, ctrl),
                Browser("https://other.org/x.html".into())
            );
            assert_eq!(
                web_link_action("mailto:a@b.c", document, ctrl),
                Browser("mailto:a@b.c".into())
            );
            // A fragment, or the document's own address, stays here.
            assert_eq!(
                web_link_action("#setup", document, ctrl),
                InDocument(Some("setup".into()))
            );
            assert_eq!(web_link_action("#", document, ctrl), InDocument(None));
            assert_eq!(
                web_link_action("README.md#usage", document, ctrl),
                InDocument(Some("usage".into()))
            );
            assert_eq!(
                web_link_action("https://EXAMPLE.com/docs/README.md", document, ctrl),
                InDocument(None)
            );
        }

        // A GitHub page's links resolve against its raw text, and a link to
        // the page itself, written either way, stays in it.
        let github = "https://github.com/o/r/blob/main/README.md";
        assert_eq!(
            web_link_action("docs/intro.md", github, false),
            fetch(
                "https://raw.githubusercontent.com/o/r/main/docs/intro.md",
                false,
                None
            )
        );
        assert_eq!(
            web_link_action("README.md#build", github, false),
            InDocument(Some("build".into()))
        );
        assert_eq!(
            web_link_action("https://github.com/o/r/blob/main/README.md#x", github, true),
            InDocument(Some("x".into()))
        );
    }

    #[test]
    fn wikilinks_name_a_markdown_file_next_to_the_web_document() {
        let document = "https://example.com/docs/README.md";
        assert_eq!(
            wikilink_url(document, "guide").as_deref(),
            Some("https://example.com/docs/guide.md")
        );
        assert_eq!(
            wikilink_url(document, "My Notes").as_deref(),
            Some("https://example.com/docs/My%20Notes.md")
        );
        assert_eq!(
            wikilink_url(document, " sub/Deep Dive ").as_deref(),
            Some("https://example.com/docs/sub/Deep%20Dive.md")
        );
        // A name with its extension keeps it; others get `.md`.
        assert_eq!(
            wikilink_url(document, "notes.markdown").as_deref(),
            Some("https://example.com/docs/notes.markdown")
        );
        assert_eq!(
            wikilink_url(document, "v1.2").as_deref(),
            Some("https://example.com/docs/v1.2.md")
        );
        // Characters that would end the path, or start a scheme, are
        // encoded or kept from it.
        assert_eq!(
            wikilink_url(document, "Re: 100% done?").as_deref(),
            Some("https://example.com/docs/Re:%20100%25%20done%3F.md")
        );
        assert_eq!(
            wikilink_url(document, "Über").as_deref(),
            Some("https://example.com/docs/%C3%9Cber.md")
        );
        assert_eq!(wikilink_url(document, "  "), None);
        assert_eq!(
            wikilink_url(
                "https://github.com/o/r/blob/main/docs/README.md",
                "Setup Guide"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/o/r/main/docs/Setup%20Guide.md")
        );

        use WebLinkAction::{Fetch, InDocument};
        assert_eq!(
            wikilink_action(document, "My Notes", Some("Install steps"), false),
            Some(Fetch {
                url: "https://example.com/docs/My%20Notes.md".into(),
                new_tab: false,
                fragment: Some("Install steps".into()),
            })
        );
        assert_eq!(
            wikilink_action(document, "guide", None, true),
            Some(Fetch {
                url: "https://example.com/docs/guide.md".into(),
                new_tab: true,
                fragment: None,
            })
        );
        // `[[#Heading]]` and the document's own name stay in it.
        assert_eq!(
            wikilink_action(document, "", Some("Setup"), false),
            Some(InDocument(Some("Setup".into())))
        );
        assert_eq!(
            wikilink_action(document, "README", Some("Usage"), true),
            Some(InDocument(Some("Usage".into())))
        );
        assert_eq!(wikilink_action("not a url", "guide", None, false), None);
    }

    #[test]
    fn fragments_split_off_the_address() {
        assert_eq!(
            split_fragment("https://h/a.md#setup"),
            ("https://h/a.md", Some("setup"))
        );
        assert_eq!(split_fragment("https://h/a.md#"), ("https://h/a.md", None));
        assert_eq!(split_fragment("https://h/a.md"), ("https://h/a.md", None));
    }

    #[test]
    fn body_is_capped_and_must_be_utf8() {
        let at_cap = vec![b'a'; 16];
        assert_eq!(read_capped(&at_cap[..], 16).unwrap(), Ok(at_cap.clone()));
        let over = [b'a'; 17];
        assert_eq!(
            read_capped(&over[..], 16).unwrap(),
            Err(FetchError::TooLarge)
        );
        assert_eq!(read_capped(&[][..], 16).unwrap(), Ok(Vec::new()));

        assert_eq!(decode_body(b"# Hi".to_vec()), Ok("# Hi".to_owned()));
        assert_eq!(
            decode_body("\u{feff}# Hi".as_bytes().to_vec()),
            Ok("# Hi".to_owned())
        );
        assert_eq!(
            decode_body(vec![0xff, 0xfe, 0x00]),
            Err(FetchError::NotUtf8)
        );
        assert_eq!(
            FetchError::TooLarge.to_string(),
            "the document is larger than 10 MB"
        );
        assert_eq!(
            FetchError::Status {
                code: 404,
                reason: "Not Found".into()
            }
            .to_string(),
            "HTTP 404 Not Found"
        );
    }

    /// Serve one HTTP response on a local port; returns the base address.
    fn serve_once(response: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // Read the request head before answering.
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                match stream.read(&mut byte) {
                    Ok(1) => head.push(byte[0]),
                    _ => break,
                }
            }
            stream.write_all(&response).unwrap();
            stream.flush().unwrap();
        });
        format!("http://{address}")
    }

    fn http_response(status: &str, body: &[u8]) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/markdown; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(body);
        response
    }

    #[test]
    fn fetch_reads_markdown_from_a_local_server() {
        let base = serve_once(http_response("200 OK", "# Remote\n\nHello.\n".as_bytes()));
        assert_eq!(
            fetch_markdown(&format!("{base}/docs/README.md")),
            Ok("# Remote\n\nHello.\n".to_owned())
        );

        let base = serve_once(http_response("404 Not Found", b"nope"));
        assert_eq!(
            fetch_markdown(&format!("{base}/missing.md")),
            Err(FetchError::Status {
                code: 404,
                reason: "Not Found".into()
            })
        );

        let base = serve_once(http_response("200 OK", &[0xc3, 0x28]));
        assert_eq!(
            fetch_markdown(&format!("{base}/latin1.md")),
            Err(FetchError::NotUtf8)
        );
    }

    #[test]
    fn fetches_two_pages_of_one_server_for_their_targets() {
        let base = serve_pages(&[
            ("/docs/a.md", "# A\n\nSee [B](b.md).\n"),
            ("/docs/My%20Notes.md", "# B\n\n## Setup\n"),
        ]);
        let ctx = egui::Context::default();
        let mut fetches = UrlFetches::default();
        let a = format!("{base}/docs/a.md");
        fetches
            .start(FetchRequest::new(&a, FetchTarget::NewTab), &ctx)
            .unwrap();
        let done = wait_for_fetches(&mut fetches, 1);
        assert_eq!(done[0].url, a);
        assert_eq!(done[0].target, FetchTarget::NewTab);
        let Ok(markdown) = &done[0].result else {
            panic!("a.md was not read: {:?}", done[0].result.as_ref().err());
        };
        assert_eq!(markdown, "# A\n\nSee [B](b.md).\n");

        // The second page, from a wikilink in the first, for the tab the
        // click came from; started twice (a double click), read once.
        let Some(WebLinkAction::Fetch { url, fragment, .. }) =
            wikilink_action(&a, "My Notes", Some("Setup"), false)
        else {
            panic!("the wikilink is not fetched");
        };
        let tab = egui::Id::unique("tab showing a.md");
        let request = FetchRequest {
            url,
            fragment,
            target: FetchTarget::Tab(tab),
        };
        fetches.start(request.clone(), &ctx).unwrap();
        fetches.start(request, &ctx).unwrap();
        assert_eq!(fetches.busy_name().as_deref(), Some("My Notes.md"));
        let done = wait_for_fetches(&mut fetches, 1);
        assert_eq!(done[0].url, format!("{base}/docs/My%20Notes.md"));
        assert_eq!(done[0].fragment.as_deref(), Some("Setup"));
        assert_eq!(done[0].target, FetchTarget::Tab(tab));
        assert_eq!(done[0].result, Ok("# B\n\n## Setup\n".to_owned()));
        std::thread::sleep(Duration::from_millis(50));
        assert!(fetches.poll().is_empty(), "the double click read it twice");
        assert!(!fetches.is_busy());

        // A missing page is an error for its target.
        fetches
            .start(
                FetchRequest::new(&format!("{base}/docs/c.md"), FetchTarget::Tab(tab)),
                &ctx,
            )
            .unwrap();
        let done = wait_for_fetches(&mut fetches, 1);
        assert_eq!(done[0].target, FetchTarget::Tab(tab));
        assert!(matches!(
            done[0].result,
            Err(FetchError::Status { code: 404, .. })
        ));
    }
}
