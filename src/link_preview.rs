// SPDX-License-Identifier: GPL-3.0-or-later
//! Hover preview of a linked note (devlog 194).
//!
//! Pointing at a link to a local Markdown note, or at a `[[wikilink]]`,
//! shows the note's title and the start of its text; with a `#heading`
//! fragment, that heading's section. The renderer records the hooked link
//! the pointer is on (`CommonMarkCache::take_hovered_link`) and shows the
//! preview the app supplies for it (`set_link_preview`) after egui's tooltip
//! delay. The app resolves the destination as a click would (on the UI
//! thread: what a click does there too) and reads and summarises the note on
//! a `link-preview` thread, at most `HEADING_SCAN_MAX_BYTES` of it. Previews
//! are kept per note and fragment, with the file's length and modification
//! time: a cached preview shows at once, and the thread reads the note again
//! only when either changed.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, SystemTime};

use egui_commonmark_extended::{footnote_preview, LinkPreview, FOOTNOTE_PREVIEW_CHARS};
use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{find_fragment_target, parse_headers, FragmentTarget, HEADING_SCAN_MAX_BYTES};

/// At most this many previews are kept.
const PREVIEW_CACHE_CAP: usize = 32;

/// What a hovered link leads to, resolved as a click would.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkTarget {
    /// A note, with the `#fragment` the link names.
    Note {
        path: PathBuf,
        fragment: Option<String>,
    },
    /// A link that resolves to nothing: the file it names.
    Missing { name: String },
    /// A link that shows no preview (a source file, which opens elsewhere).
    Unpreviewed,
}

/// Where a preview's text came from, to tell whether it is still current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stamp {
    /// A file on disk: its length and modification time.
    File {
        len: u64,
        modified: Option<SystemTime>,
    },
    /// The text of an open tab: its id and content version.
    Tab { tab: egui::Id, version: u64 },
    /// The file could not be read.
    Unreadable,
}

/// A summarised note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CachedPreview {
    pub(crate) stamp: Stamp,
    pub(crate) preview: LinkPreview,
}

/// The text of a note that is open in a tab, handed to the thread instead
/// of reading the file (the current document may be standard input).
pub(crate) struct OpenText {
    pub(crate) tab: egui::Id,
    pub(crate) version: u64,
    pub(crate) text: String,
}

/// The preview shown for a link that resolves to nothing.
pub(crate) fn not_found(name: &str) -> LinkPreview {
    LinkPreview {
        title: "Not found".to_owned(),
        text: name.to_owned(),
    }
}

/// `content`'s preview: its title (the first h1, else `file_name`) and the
/// plain text from its start, or, when `fragment` names a heading, that
/// heading's title and its section's text. A fragment that names no heading
/// gives the whole note's preview, as a click lands at its top. The text is
/// cut as a footnote's preview is (`FOOTNOTE_PREVIEW_CHARS`).
pub(crate) fn summarize(content: &str, file_name: &str, fragment: Option<&str>) -> LinkPreview {
    let parsed = parse_headers(content);
    if let Some(fragment) = fragment {
        if let FragmentTarget::Header(header) = find_fragment_target(
            parsed.document_title.as_deref(),
            &parsed.outline_headers,
            fragment,
        ) {
            let section = &content[header.section.clone()];
            let heading = header.source_start.saturating_sub(header.section.start);
            return LinkPreview {
                title: header.title.clone(),
                text: plain_text(section, Some(heading)),
            };
        }
    }
    // The first h1 is the title: its text is not repeated below it.
    let title_heading = parsed
        .document_title
        .as_ref()
        .and_then(|_| {
            parsed
                .outline_headers
                .iter()
                .find(|header| header.level == 1)
        })
        .map(|header| header.source_start);
    LinkPreview {
        title: parsed
            .document_title
            .clone()
            .unwrap_or_else(|| file_name.to_owned()),
        text: plain_text(content, title_heading),
    }
}

/// The text of `markdown` without markup, blocks joined by a space, cut to
/// a preview: prose, inline code and formulas, as a footnote's preview
/// reads them. Code blocks, HTML, front matter, image text and the heading
/// that starts at byte `skip_heading` are left out.
fn plain_text(markdown: &str, skip_heading: Option<usize>) -> String {
    let mut text = String::new();
    // Inside a code block, front matter, an image or the skipped heading.
    let mut hidden = 0usize;
    let read = egui_commonmark_extended::ReadText::new(markdown, pulldown_cmark::Options::all());
    for (event, range) in read.events() {
        // Well past the cap: the rest would be cut anyway.
        if text.len() >= FOOTNOTE_PREVIEW_CHARS * 4 {
            break;
        }
        match event {
            Event::Start(Tag::Heading { .. }) if Some(range.start) == skip_heading => hidden += 1,
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::Image { .. }) => {
                hidden += 1
            }
            Event::End(TagEnd::Heading(_)) if hidden > 0 && Some(range.start) == skip_heading => {
                hidden -= 1;
                separate(&mut text);
            }
            Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_) | TagEnd::Image) => {
                hidden = hidden.saturating_sub(1);
                separate(&mut text);
            }
            Event::Text(piece)
            | Event::Code(piece)
            | Event::InlineMath(piece)
            | Event::DisplayMath(piece)
                if hidden == 0 =>
            {
                text.push_str(&piece);
            }
            Event::SoftBreak | Event::HardBreak | Event::End(_) => separate(&mut text),
            _ => {}
        }
    }
    footnote_preview(&text)
}

/// End a block of preview text with a space.
fn separate(text: &mut String) {
    if !text.is_empty() && !text.ends_with(' ') {
        text.push(' ');
    }
}

/// The length and modification time of `path`, or `Unreadable`.
fn file_stamp(path: &Path) -> Stamp {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => Stamp::File {
            len: meta.len(),
            modified: meta.modified().ok(),
        },
        _ => Stamp::Unreadable,
    }
}

/// The preview of `path` (with `fragment`): `cached` when the note has not
/// changed since it was made, else the note read again, at most
/// `HEADING_SCAN_MAX_BYTES` of it, or `open`'s text for a note open in a
/// tab. A note that cannot be read is "Not found".
pub(crate) fn load_preview(
    path: &Path,
    fragment: Option<&str>,
    open: Option<OpenText>,
    cached: Option<CachedPreview>,
) -> CachedPreview {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let (stamp, text) = match open {
        Some(open) => (
            Stamp::Tab {
                tab: open.tab,
                version: open.version,
            },
            Some(open.text),
        ),
        None => (file_stamp(path), None),
    };
    if stamp == Stamp::Unreadable {
        return CachedPreview {
            stamp,
            preview: not_found(&file_name),
        };
    }
    if let Some(cached) = cached.filter(|cached| cached.stamp == stamp) {
        return cached;
    }
    let text = match text {
        Some(text) => text,
        None => match read_capped(path) {
            Ok(text) => text,
            Err(_) => {
                return CachedPreview {
                    stamp: Stamp::Unreadable,
                    preview: not_found(&file_name),
                }
            }
        },
    };
    CachedPreview {
        stamp,
        preview: summarize(&text, &file_name, fragment),
    }
}

/// At most `HEADING_SCAN_MAX_BYTES` of `path`, as text.
fn read_capped(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(HEADING_SCAN_MAX_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A note and fragment, the key a preview is kept under.
type PreviewKey = (PathBuf, Option<String>);

/// A preview being read.
struct PendingPreview {
    key: PreviewKey,
    receiver: Receiver<CachedPreview>,
}

/// The link under the pointer.
struct Hovered {
    destination: String,
    document: PathBuf,
    /// The note it leads to, `None` when it shows no preview from a note.
    key: Option<PreviewKey>,
}

/// The hover preview's state on `MarkdownApp`.
#[derive(Default)]
pub(crate) struct LinkPreviewState {
    hovered: Option<Hovered>,
    /// The preview for the renderer: the hovered destination and its text.
    shown: Option<(String, LinkPreview)>,
    /// Previews by note and fragment, the last used last.
    cache: Vec<(PreviewKey, CachedPreview)>,
    pending: Option<PendingPreview>,
}

impl LinkPreviewState {
    /// What to give the renderer before the document pass.
    pub(crate) fn shown(&self) -> Option<(String, LinkPreview)> {
        self.shown.clone()
    }

    /// After a document pass: `hovered` is the hooked link the pointer was
    /// on in `document`. A new link is resolved (`resolve`) and its note
    /// read on a `link-preview` thread, from `open_text` when the note is
    /// open; meanwhile a preview kept from before shows. Returns when to
    /// look again while a read is pending.
    pub(crate) fn update(
        &mut self,
        hovered: Option<String>,
        document: &Path,
        resolve: impl FnOnce(&str) -> LinkTarget,
        open_text: impl FnOnce(&Path) -> Option<OpenText>,
    ) -> Option<Duration> {
        let Some(destination) = hovered else {
            self.hovered = None;
            self.shown = None;
            self.pending = None;
            return None;
        };
        let same = self
            .hovered
            .as_ref()
            .is_some_and(|h| h.destination == destination && h.document == document);
        if !same {
            self.pending = None;
            self.shown = None;
            let key = match resolve(&destination) {
                LinkTarget::Note { path, fragment } => {
                    if let Some((_, cached)) = self
                        .cache
                        .iter()
                        .find(|(k, _)| k.0 == path && k.1 == fragment)
                    {
                        self.shown = Some((destination.clone(), cached.preview.clone()));
                    }
                    self.start(&path, fragment.clone(), open_text(&path));
                    Some((path, fragment))
                }
                LinkTarget::Missing { name } => {
                    self.shown = Some((destination.clone(), not_found(&name)));
                    None
                }
                LinkTarget::Unpreviewed => None,
            };
            self.hovered = Some(Hovered {
                destination,
                document: document.to_path_buf(),
                key,
            });
        }
        self.poll()
    }

    /// Start reading the note `path` for its preview.
    fn start(&mut self, path: &Path, fragment: Option<String>, open: Option<OpenText>) {
        let cached = self
            .cache
            .iter()
            .find(|(key, _)| key.0 == path && key.1 == fragment)
            .map(|(_, cached)| cached.clone());
        let (tx, rx) = mpsc::channel();
        let thread_path = path.to_path_buf();
        let thread_fragment = fragment.clone();
        let spawned = std::thread::Builder::new()
            .name("link-preview".to_owned())
            .spawn(move || {
                let preview = load_preview(&thread_path, thread_fragment.as_deref(), open, cached);
                let _ = tx.send(preview);
            });
        match spawned {
            Ok(_) => {
                self.pending = Some(PendingPreview {
                    key: (path.to_path_buf(), fragment),
                    receiver: rx,
                })
            }
            Err(error) => log::error!("Unable to start the link preview: {error}"),
        }
    }

    /// Take a finished read: keep it, and show it if its link is still
    /// hovered.
    fn poll(&mut self) -> Option<Duration> {
        let pending = self.pending.as_ref()?;
        match pending.receiver.try_recv() {
            Ok(preview) => {
                let key = self.pending.take().map(|pending| pending.key)?;
                if let Some(hovered) = self
                    .hovered
                    .as_ref()
                    .filter(|hovered| hovered.key.as_ref() == Some(&key))
                {
                    self.shown = Some((hovered.destination.clone(), preview.preview.clone()));
                }
                self.keep(key, preview);
                None
            }
            Err(TryRecvError::Empty) => Some(Duration::from_millis(16)),
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }

    /// Keep `preview`, the last used last, at most `PREVIEW_CACHE_CAP`.
    fn keep(&mut self, key: PreviewKey, preview: CachedPreview) {
        self.cache.retain(|(kept, _)| *kept != key);
        self.cache.push((key, preview));
        if self.cache.len() > PREVIEW_CACHE_CAP {
            self.cache.remove(0);
        }
    }

    /// Whether a read is in flight (tests).
    #[cfg(test)]
    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-viewer-link-preview-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_title_is_the_first_h1_and_the_text_follows_it() {
        let preview = summarize(
            "# Release plan\n\nShip the **viewer** with `cargo`.\n\n## Steps\n\nOne.\n",
            "plan.md",
            None,
        );
        assert_eq!(preview.title, "Release plan");
        assert_eq!(preview.text, "Ship the viewer with cargo. Steps One.");
    }

    #[test]
    fn without_an_h1_the_title_is_the_file_name() {
        let preview = summarize(
            "---\ntitle: x\n---\nSome text.\n\n```\ncode\n```\n![alt](a.png)",
            "notes.md",
            None,
        );
        assert_eq!(preview.title, "notes.md");
        assert_eq!(preview.text, "Some text.");
    }

    #[test]
    fn a_fragment_shows_its_headings_section() {
        let content = "# Guide\n\nIntro.\n\n## Setup\n\nInstall it.\n\n### Detail\n\nMore.\n\n## Usage\n\nRun it.\n";
        let preview = summarize(content, "guide.md", Some("setup"));
        assert_eq!(preview.title, "Setup");
        assert_eq!(preview.text, "Install it. Detail More.");
        // As a link writes it, and a heading the text does not have.
        assert_eq!(
            summarize(content, "guide.md", Some("Usage")).text,
            "Run it."
        );
        let missing = summarize(content, "guide.md", Some("nowhere"));
        assert_eq!(missing.title, "Guide");
        assert!(missing.text.starts_with("Intro."), "{missing:?}");
    }

    #[test]
    fn a_long_text_is_cut_like_a_footnote() {
        let content = format!("# T\n\n{}", "word ".repeat(2000));
        let text = summarize(&content, "t.md", None).text;
        assert_eq!(text.chars().count(), FOOTNOTE_PREVIEW_CHARS);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let dir = scratch("missing");
        let preview = load_preview(&dir.join("gone.md"), None, None, None);
        assert_eq!(preview.preview, not_found("gone.md"));
        assert_eq!(preview.stamp, Stamp::Unreadable);
    }

    #[test]
    fn an_open_tabs_text_is_used_instead_of_the_file() {
        let dir = scratch("open");
        let open = OpenText {
            tab: egui::Id::unique("tab"),
            version: 3,
            text: "# In memory\n\nUnsaved.".to_owned(),
        };
        // No such file: standard input's pseudo path, for one.
        let preview = load_preview(&dir.join("<stdin>"), None, Some(open), None);
        assert_eq!(preview.preview.title, "In memory");
        assert_eq!(preview.preview.text, "Unsaved.");
    }

    #[test]
    fn a_cached_preview_is_read_again_when_length_or_mtime_changed() {
        let dir = scratch("stamp");
        let path = dir.join("note.md");
        std::fs::write(&path, "# One\n\nFirst.\n").unwrap();
        let first = load_preview(&path, None, None, None);
        assert_eq!(first.preview.title, "One");

        // Same length and modification time: the kept preview, not read.
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, "# Two\n\nFirst.\n").unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        let kept = load_preview(&path, None, None, Some(first.clone()));
        assert_eq!(kept.preview.title, "One");

        // Another modification time, same length: read again.
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified + Duration::from_secs(5))
            .unwrap();
        drop(file);
        let again = load_preview(&path, None, None, Some(first.clone()));
        assert_eq!(again.preview.title, "Two");

        // Another length, the old modification time: read again.
        std::fs::write(&path, "# Three\n\nLonger text.\n").unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        let longer = load_preview(&path, None, None, Some(first));
        assert_eq!(longer.preview.title, "Three");
    }

    #[test]
    fn the_state_reads_a_hovered_note_once_and_shows_it() {
        let dir = scratch("state");
        let path = dir.join("target.md");
        std::fs::write(&path, "# Target\n\nBody.\n").unwrap();
        let document = dir.join("doc.md");
        let mut state = LinkPreviewState::default();
        let target = path.clone();
        let resolve = move |_: &str| LinkTarget::Note {
            path: target.clone(),
            fragment: None,
        };
        state.update(Some("target.md".into()), &document, resolve.clone(), |_| {
            None
        });
        assert!(state.is_pending());
        let mut tries = 0;
        while state.is_pending() && tries < 400 {
            state.update(
                Some("target.md".into()),
                &document,
                |_| panic!("resolved once"),
                |_| None,
            );
            std::thread::sleep(Duration::from_millis(5));
            tries += 1;
        }
        let (destination, preview) = state.shown().expect("a preview");
        assert_eq!(destination, "target.md");
        assert_eq!(preview.title, "Target");
        // The pointer left: nothing shows. Back on it: the kept preview at
        // once, while the note is checked again.
        state.update(None, &document, |_| panic!(), |_| None);
        assert_eq!(state.shown(), None);
        state.update(Some("target.md".into()), &document, resolve, |_| None);
        assert_eq!(
            state.shown().map(|(_, p)| p.title),
            Some("Target".to_owned())
        );

        // A link to nothing: "Not found" without a read.
        state.update(
            Some("gone.md".into()),
            &document,
            |_| LinkTarget::Missing {
                name: "gone.md".into(),
            },
            |_| None,
        );
        assert!(!state.is_pending());
        assert_eq!(
            state.shown(),
            Some(("gone.md".to_owned(), not_found("gone.md")))
        );
    }
}
