// SPDX-License-Identifier: GPL-3.0-or-later
//! "Linked from" (devlog 193): the notes of the open folder that link to the
//! current document, listed at the bottom of the outline sidebar.
//!
//! A `backlinks` thread reads every note of the folder
//! (`FileExplorer::note_paths`) and resolves its links the way a click
//! would: a Markdown link as `Tab::resolve_link` does
//! (`resolve_local_link_path`, then canonical), a `[[wikilink]]` as
//! `Tab::resolve_wikilinks` does (`resolve_wikilink` over a `NoteIndex` of
//! the same notes). A link whose file is the document is a backlink; a
//! note's links to itself are not.
//!
//! The same scan lists unlinked mentions (devlog 197): notes that do not
//! link to the document but name it in their prose, by its title or its
//! file name (`mention_pattern`), the first place in each.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use pulldown_cmark::{Event, LinkType, Tag};
use regex::Regex;

use crate::folder_search::{excerpt_with, shown_path};
use crate::{
    resolve_local_link_path, resolve_wikilink, save_file, split_wikilink, FolderNotes, NoteIndex,
    HEADING_SCAN_MAX_BYTES,
};

/// At most this many backlinks are listed.
pub(crate) const BACKLINKS_MAX: usize = 500;
/// Characters of context kept on each side of a link in its excerpt.
const BACKLINK_EXCERPT_CONTEXT: usize = 30;

/// One link to the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Backlink {
    /// The linking note, canonical.
    pub(crate) path: PathBuf,
    /// Its path relative to the folder's root, shown on hover.
    pub(crate) shown: String,
    /// Its file name.
    pub(crate) name: String,
    pub(crate) line_number: usize,
    /// The link's first byte in the note, where a click lands.
    pub(crate) offset: usize,
    /// The link's line, cut to some context around it.
    pub(crate) excerpt: String,
    /// The link's bytes in `excerpt`.
    pub(crate) mark: Range<usize>,
    /// For a mention the "Link" button can turn into a wikilink (devlog
    /// 199): the name as written and the target that leads back to the
    /// document from this note.
    pub(crate) link: Option<MentionLink>,
    /// The note's later mentions, which "Link all" turns into wikilinks
    /// with `link` (devlog 203); at most `MENTION_LINKS_MAX` in all.
    pub(crate) others: Vec<MentionLink>,
}

/// What turns a mention into a `[[wikilink]]`: the name's bytes in the
/// note, the name as the scan read it (the write checks the note still
/// has it there) and the wikilink target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MentionLink {
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    pub(crate) target: String,
}

/// What one scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BacklinkResults {
    pub(crate) links: Vec<Backlink>,
    /// Notes that name the document without linking to it: the first
    /// mention in each, `mark` on the name.
    pub(crate) mentions: Vec<Backlink>,
    /// `BACKLINKS_MAX` was reached: later notes were not read.
    pub(crate) truncated: bool,
    /// Notes left out for being larger than `HEADING_SCAN_MAX_BYTES`.
    pub(crate) skipped_large: usize,
}

/// The explicit links of `content`: each destination (a wikilink's as the
/// renderer gives it, `[[target]]`) with its source range. Bare mentions of
/// a file name, which the viewer also makes clickable, are not links here.
fn links_in(content: &str) -> Vec<(String, Range<usize>)> {
    // The wikilinks the viewer draws come from its own parse (LESSONS:
    // bracketed prose and `\(…\)` math are no wikilinks there); this parse
    // only gives their places.
    let drawn: HashSet<String> = if content.contains("[[") {
        egui_commonmark_extended::wikilink_destinations(content, true, true)
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    let mut links = Vec::new();
    let read = egui_commonmark_extended::ReadText::new(content, pulldown_cmark::Options::all());
    for (event, range) in read.events() {
        match event {
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            })
            | Event::Start(Tag::Image {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            }) => {
                let destination = egui_commonmark_extended::wikilink_destination(&dest_url);
                if drawn.contains(&destination) {
                    links.push((destination, range));
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                links.push((dest_url.into_string(), range));
            }
            _ => {}
        }
    }
    links
}

/// The file a link of a note in `note_dir` leads to, canonical.
fn link_target(destination: &str, note_dir: &Path, index: &NoteIndex<'_>) -> Option<PathBuf> {
    if let Some((note, _heading)) = split_wikilink(destination) {
        // `[[#Heading]]` is the note itself.
        if note.is_empty() {
            return None;
        }
        return resolve_wikilink(note, note_dir, Some(index));
    }
    resolve_local_link_path(destination, note_dir)
        .ok()
        .flatten()?
        .canonicalize()
        .ok()
}

/// Whether `content` can link to a file named `stem`: a link names it, unless
/// it is percent-encoded. Spares parsing the notes that cannot.
fn may_link_to(content: &str, stem: &str) -> bool {
    content.contains('%') || content.to_lowercase().contains(stem)
}

/// Names shorter than this are not looked for as mentions: "a.md" or a
/// title "Go" would match half the folder.
const MENTION_MIN_CHARS: usize = 3;

/// The names a note can mention the document by, as one case-insensitive
/// whole-word pattern: its title, its file name without the extension, and
/// that name with `-` and `_` read as spaces (`link-preview` as "link
/// preview"). `None` when every name is too short.
fn mention_pattern(stem: &str, title: Option<&str>) -> Option<regex::Regex> {
    let mut names: Vec<String> = Vec::new();
    let spaced = stem.replace(['-', '_'], " ");
    for name in [title.unwrap_or(""), stem, spaced.as_str()] {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.chars().count() >= MENTION_MIN_CHARS
            && !names.iter().any(|known| known.eq_ignore_ascii_case(&name))
        {
            names.push(name);
        }
    }
    if names.is_empty() {
        return None;
    }
    // Longest first, so the mark covers "Link preview design" before "Link
    // preview". Spaces match any run of whitespace, a line break included.
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let alternatives: Vec<String> = names
        .iter()
        .map(|name| {
            name.split(' ')
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(r"\s+")
        })
        .collect();
    regex::RegexBuilder::new(&format!(r"\b(?:{})\b", alternatives.join("|")))
        .case_insensitive(true)
        .build()
        .ok()
}

/// The most mentions of one note that "Link all" turns into wikilinks.
const MENTION_LINKS_MAX: usize = 100;

/// The first `limit` mentions of `pattern` in the prose of `content`, in
/// order: in its text, not in code, HTML, front matter, a link's or an
/// image's text, or a heading's anchor. Each text event is searched on its
/// own, so a name the parser splits (around `[`, an emphasis) is not found.
fn mentions_in(content: &str, pattern: &regex::Regex, limit: usize) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut hidden = 0usize;
    let read = egui_commonmark_extended::ReadText::new(content, pulldown_cmark::Options::all());
    for (event, range) in read.events() {
        match event {
            Event::Start(
                Tag::Link { .. }
                | Tag::Image { .. }
                | Tag::CodeBlock(_)
                | Tag::HtmlBlock
                | Tag::MetadataBlock(_),
            ) => hidden += 1,
            Event::End(
                pulldown_cmark::TagEnd::Link
                | pulldown_cmark::TagEnd::Image
                | pulldown_cmark::TagEnd::CodeBlock
                | pulldown_cmark::TagEnd::HtmlBlock
                | pulldown_cmark::TagEnd::MetadataBlock(_),
            ) => hidden = hidden.saturating_sub(1),
            Event::Text(text) if hidden == 0 => {
                // A text event's range is its source, which equals the text
                // unless escapes or entities were resolved; skip those.
                if content.get(range.clone()) != Some(text.as_ref()) {
                    continue;
                }
                for hit in pattern.find_iter(&text) {
                    if found.len() == limit {
                        return found;
                    }
                    found.push(range.start + hit.start()..range.start + hit.end());
                }
            }
            _ => {}
        }
    }
    found
}

/// The links in `paths` (notes under `root`, read from disk) to `document`,
/// and the notes that mention it by `title` or file name without a link.
/// Stops early, returning `None`, once `cancel` is set.
pub(crate) fn find_backlinks(
    document: &Path,
    title: Option<&str>,
    paths: &[PathBuf],
    root: &Path,
    cancel: &AtomicBool,
) -> Option<BacklinkResults> {
    let mut results = BacklinkResults::default();
    let Ok(document) = document.canonicalize() else {
        return Some(results);
    };
    let stem = document
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let mentions = mention_pattern(
        &document.file_stem().unwrap_or_default().to_string_lossy(),
        title,
    );
    let notes = FolderNotes::from_paths(root, paths.to_vec());
    let index = NoteIndex::new(root, &[], Some(&notes));
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if meta.len() > HEADING_SCAN_MAX_BYTES {
            results.skipped_large += 1;
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if canonical == document {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let note_dir = path.parent().unwrap_or(root);
        let links: Vec<Range<usize>> = if may_link_to(&content, &stem) {
            links_in(&content)
                .into_iter()
                .filter(|(destination, _)| {
                    link_target(destination, note_dir, &index).as_deref()
                        == Some(document.as_path())
                })
                .map(|(_, range)| range)
                .collect()
        } else {
            Vec::new()
        };
        if links.is_empty() && results.mentions.len() < BACKLINKS_MAX {
            let found = mentions
                .as_ref()
                .filter(|pattern| pattern.is_match(&content))
                .map(|pattern| mentions_in(&content, pattern, MENTION_LINKS_MAX))
                .unwrap_or_default();
            if let Some(first) = found.first() {
                let mut row = row_at(&content, first.clone(), path, &canonical, root);
                if let Some(target) = mention_target(&document, root, note_dir, &index) {
                    let mut linkable = found.into_iter().filter_map(|range| {
                        let text = content[range.clone()].to_owned();
                        // A name holding brackets or a pipe cannot be a
                        // wikilink's text.
                        (!text.contains(['[', ']', '|'])).then(|| MentionLink {
                            range,
                            text,
                            target: target.clone(),
                        })
                    });
                    // The row's own mention first: without it, no button.
                    row.link = linkable
                        .next()
                        .filter(|link| link.range.start == row.offset);
                    if row.link.is_some() {
                        row.others = linkable.collect();
                    }
                }
                results.mentions.push(row);
            }
        }
        for range in links {
            if results.links.len() == BACKLINKS_MAX {
                results.truncated = true;
                return Some(results);
            }
            results
                .links
                .push(row_at(&content, range, path, &canonical, root));
        }
    }
    Some(results)
}

/// The wikilink target that leads from a note in `note_dir` back to
/// `document`: its file name without the extension, or its path from `root`
/// when the name leads elsewhere (another note of that name is nearer).
/// `None` when neither does.
fn mention_target(
    document: &Path,
    root: &Path,
    note_dir: &Path,
    index: &NoteIndex<'_>,
) -> Option<String> {
    let stem = document.file_stem()?.to_string_lossy().into_owned();
    let relative = document
        .strip_prefix(root)
        .ok()?
        .with_extension("")
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    [stem, relative].into_iter().find(|target| {
        !target.contains(['[', ']', '|', '#'])
            && resolve_wikilink(target, note_dir, Some(index)).as_deref() == Some(document)
    })
}

/// `content` with the mention `link` describes turned into a wikilink:
/// `[[target]]` when the name is the target as written, else
/// `[[target|name]]`, so the text reads as before. `None` when `content`
/// no longer has the name at that place.
#[cfg(test)]
pub(crate) fn link_mention(content: &str, link: &MentionLink) -> Option<String> {
    link_mentions(content, std::slice::from_ref(link))
}

/// `content` with every mention of `links` turned into a wikilink, as
/// `link_mention` does one. `None`, changing nothing, when `content` no
/// longer has one of the names at its place, or two of them overlap.
pub(crate) fn link_mentions(content: &str, links: &[MentionLink]) -> Option<String> {
    let mut order: Vec<&MentionLink> = links.iter().collect();
    order.sort_by_key(|link| link.range.start);
    if order
        .windows(2)
        .any(|pair| pair[0].range.end > pair[1].range.start)
    {
        return None;
    }
    let mut linked = String::with_capacity(content.len() + links.len() * 8);
    let mut copied = 0;
    for link in order {
        if content.get(link.range.clone()) != Some(link.text.as_str()) {
            return None;
        }
        linked.push_str(&content[copied..link.range.start]);
        if link.text == link.target {
            linked.push_str(&format!("[[{}]]", link.target));
        } else {
            linked.push_str(&format!("[[{}|{}]]", link.target, link.text));
        }
        copied = link.range.end;
    }
    linked.push_str(&content[copied..]);
    Some(linked)
}

/// Turn the mentions into wikilinks in the note at `path`, on disk: read,
/// check and replace it (`save_file::replace_file`).
pub(crate) fn write_mention_link(path: &Path, links: &[MentionLink]) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let content =
        std::fs::read_to_string(path).map_err(|error| format!("Unable to read {name}: {error}"))?;
    let linked = link_mentions(&content, links).ok_or_else(|| {
        format!("{name} changed since it was searched; its mentions are searched again")
    })?;
    save_file::replace_file(path, &linked)
        .map_err(|error| format!("Unable to write {name}: {error}"))
}

/// The row for the link or mention at `range` of `content`, a note at
/// `path` (canonical: `canonical`) under `root`.
fn row_at(
    content: &str,
    range: Range<usize>,
    path: &Path,
    canonical: &Path,
    root: &Path,
) -> Backlink {
    // A link's text, or a name, can run onto the next line: the excerpt is
    // the line it starts on.
    let end = content[range.start..range.end]
        .find('\n')
        .map_or(range.end, |i| range.start + i);
    let (excerpt, mark) = excerpt_with(content, range.start, end, BACKLINK_EXCERPT_CONTEXT);
    Backlink {
        path: canonical.to_path_buf(),
        shown: shown_path(path, Some(root)),
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        line_number: content[..range.start].matches('\n').count() + 1,
        offset: range.start,
        excerpt,
        mark,
        link: None,
        others: Vec::new(),
    }
}

/// What the backlinks were found for: a new scan is needed when this changes.
/// A note the watcher saw change refreshes its folder in the Explorer, which
/// bumps `tree_version`, so an edit that adds or removes a link is seen too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BacklinksKey {
    pub(crate) root: PathBuf,
    pub(crate) tree_version: u64,
    pub(crate) document: PathBuf,
    /// The document's title, which mentions are looked for by.
    pub(crate) title: Option<String>,
}

impl BacklinksKey {
    /// Whether both are for the same document in the same folder, whatever
    /// the folder's notes.
    fn same_document(&self, other: &Self) -> bool {
        self.root == other.root && self.document == other.document
    }
}

/// A `backlinks` thread in flight.
struct PendingScan {
    key: BacklinksKey,
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Option<BacklinkResults>>,
}

/// The "Linked from" section's state, on `MarkdownApp`.
#[derive(Default)]
pub(crate) struct BacklinksState {
    /// What the section is for this frame: `None` with no folder open or a
    /// document read from standard input, and then the section is not shown.
    current: Option<BacklinksKey>,
    results: BacklinkResults,
    results_key: Option<BacklinksKey>,
    pending: Option<PendingScan>,
    /// The section's height when it was last drawn: its panel is given that
    /// height (`panel_height`), since a bottom panel neither grows to its
    /// content (a scroll area in it takes the room it is given) nor shrinks.
    height: f32,
    /// A note was changed here (a mention linked): the next `update` scans
    /// again for the same key, keeping the results shown meanwhile.
    stale: bool,
    /// The `mention-link` write in flight (devlog 199).
    linking: Option<Receiver<Result<(), String>>>,
}

/// What a click in the section asks for.
pub(crate) enum BacklinkAction {
    Open(BacklinkOpen),
    /// The "Link" button of a mention in the note at `path`, or "All" for
    /// every one of the note's mentions.
    Link(PathBuf, Vec<MentionLink>),
}

/// A backlink clicked: open `path` and land on `offset`.
pub(crate) struct BacklinkOpen {
    pub(crate) path: PathBuf,
    pub(crate) offset: usize,
    pub(crate) new_tab: bool,
}

impl BacklinksState {
    /// Whether the results, or the scan running, are for `key`.
    pub(crate) fn has(&self, key: &BacklinksKey) -> bool {
        (!self.stale && self.results_key.as_ref() == Some(key))
            || self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.key == *key)
    }

    /// Take a finished scan's results, and start a scan for `key` unless the
    /// results or the running scan are for it. A running scan for another key
    /// is cancelled. While `walking` (the folder's notes are being walked)
    /// nothing starts: the walk's end changes the key. Returns how long to
    /// wait before calling again, if anything is left to do.
    pub(crate) fn update(
        &mut self,
        key: Option<BacklinksKey>,
        walking: bool,
        paths: impl FnOnce() -> Vec<PathBuf>,
    ) -> Option<Duration> {
        if let Some(pending) = &self.pending {
            match pending.receiver.try_recv() {
                Ok(Some(results)) => {
                    self.results_key = Some(pending.key.clone());
                    self.results = results;
                    self.pending = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        self.current = key.clone();
        let Some(key) = key else {
            if let Some(pending) = self.pending.take() {
                pending.cancel.store(true, Ordering::Relaxed);
            }
            return None;
        };
        if self.results_key.as_ref() == Some(&key) && !self.stale {
            return None;
        }
        if let Some(pending) = &self.pending {
            if pending.key == key {
                return Some(Duration::from_millis(50));
            }
            pending.cancel.store(true, Ordering::Relaxed);
            self.pending = None;
        }
        if walking {
            return Some(Duration::from_millis(100));
        }
        self.stale = false;
        let paths = paths();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let thread_key = key.clone();
        let thread_cancel = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("backlinks".to_owned())
            .spawn(move || {
                let results = find_backlinks(
                    &thread_key.document,
                    thread_key.title.as_deref(),
                    &paths,
                    &thread_key.root,
                    &thread_cancel,
                );
                let _ = tx.send(results);
            });
        match spawned {
            Ok(_) => {
                self.pending = Some(PendingScan {
                    key,
                    cancel,
                    receiver: rx,
                });
                Some(Duration::from_millis(50))
            }
            Err(error) => {
                log::error!("Unable to start the backlinks scan: {error}");
                self.results = BacklinkResults::default();
                self.results_key = Some(key);
                None
            }
        }
    }

    /// Write the wikilink for a mention's "Link" button on a `mention-link`
    /// thread; `take_link_result` reports how it went.
    pub(crate) fn link_mention(&mut self, path: PathBuf, links: Vec<MentionLink>) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("mention-link".to_owned())
            .spawn(move || {
                let _ = tx.send(write_mention_link(&path, &links));
            });
        match spawned {
            Ok(_) => self.linking = Some(rx),
            Err(error) => log::error!("Unable to start the mention link: {error}"),
        }
    }

    /// Whether a mention is being linked: its write has not finished.
    pub(crate) fn linking(&self) -> bool {
        self.linking.is_some()
    }

    /// The finished write of a mention's link: the note changed (or did not
    /// hold the name any more), so the next `update` scans again either
    /// way. `Some(Err)` carries the message for the error bar.
    pub(crate) fn take_link_result(&mut self) -> Option<Result<(), String>> {
        let result = match self.linking.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("Unable to link the mention".to_owned()),
        };
        self.linking = None;
        self.stale = true;
        Some(result)
    }

    /// The results to show: the last ones for the current document, even
    /// while a change to the folder's notes is scanned again.
    fn shown(&self) -> Option<&BacklinkResults> {
        let current = self.current.as_ref()?;
        self.results_key
            .as_ref()
            .filter(|key| key.same_document(current))
            .map(|_| &self.results)
    }

    /// Whether the current document's results list any note, linking or
    /// mentioning: a document without headings shows the outline panel for
    /// them alone (devlog 207).
    pub(crate) fn has_rows(&self) -> bool {
        self.shown()
            .is_some_and(|results| !results.links.is_empty() || !results.mentions.is_empty())
    }

    /// Whether the section is shown: with nothing to list it would only take
    /// room from the headings (devlog 252).
    pub(crate) fn visible(&self) -> bool {
        self.has_rows()
    }

    /// The height to give the section's panel: what it took last frame.
    pub(crate) fn panel_height(&self) -> f32 {
        self.height
    }

    /// The section, recording its height; a change asks for another frame,
    /// which gives the panel that height.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<BacklinkAction> {
        let shown = ui.vertical(|ui| self.show_section(ui));
        let height = shown.response.rect.height();
        if (height - self.height).abs() > 0.5 {
            self.height = height;
            ui.ctx().request_repaint();
        }
        shown.inner
    }

    /// The "Linked from" section, collapsible: one row per link, the note's
    /// name and the link's line, its excerpt below. Returns the link clicked.
    fn show_section(&self, ui: &mut egui::Ui) -> Option<BacklinkAction> {
        let results = self.shown();
        let title = match results {
            Some(results) if results.truncated => format!("Linked from ({}+)", results.links.len()),
            Some(results) => format!("Linked from ({})", results.links.len()),
            None => "Linked from".to_owned(),
        };
        let mut clicked = None;
        if let Some(results) = results.filter(|results| !results.links.is_empty()) {
            egui::CollapsingHeader::new(header_text(ui, title))
                .id_salt("backlinks")
                .icon(crate::icons::disclosure)
                .default_open(true)
                .show(ui, |ui| {
                    clicked = rows_list(ui, "backlinks_list", &results.links, false);
                });
        }
        // Notes that name the document without a link (devlog 197), closed
        // at first: they are leads, not links.
        if let Some(results) = results.filter(|results| !results.mentions.is_empty()) {
            egui::CollapsingHeader::new(header_text(
                ui,
                format!("Unlinked mentions ({})", results.mentions.len()),
            ))
            .icon(crate::icons::disclosure)
            .id_salt("unlinked_mentions")
            .default_open(false)
            .show(ui, |ui| {
                let linking = self.linking.is_some();
                if let Some(open) = rows_list(ui, "mentions_list", &results.mentions, !linking) {
                    clicked = Some(open);
                }
            });
        }
        clicked
    }
}

/// A section header's text, cut with "…" to the width the header has.
/// `CollapsingHeader` lays its text out on one line however long it is
/// (`TextWrapMode::Extend`), and in a narrow outline that widened the whole
/// section past the panel (devlog 205); a laid-out galley is drawn as is.
fn header_text(ui: &egui::Ui, text: String) -> egui::WidgetText {
    let width = ui.available_width() - ui.spacing().indent - ui.spacing().button_padding.x;
    let mut job = egui::text::LayoutJob::simple_singleline(
        text,
        egui::TextStyle::Button.resolve(ui.style()),
        egui::Color32::PLACEHOLDER,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    egui::WidgetText::Galley(ui.fonts_mut(|fonts| fonts.layout_job(job)))
}

/// A scrolled list of rows, one per link or mention, a mention's with a
/// "Link" button at its top right (enabled with `can_link`). Returns the row
/// or button clicked.
fn rows_list(
    ui: &mut egui::Ui,
    id: &str,
    rows: &[Backlink],
    can_link: bool,
) -> Option<BacklinkAction> {
    let mut clicked = None;
    let max_height = (ui.ctx().content_rect().height() * 0.35).max(120.0);
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(max_height)
        // Not the height the panel has so far: the content's.
        .min_scrolled_height(max_height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for link in rows {
                // "All N" beside "Link" when the note has more mentions.
                let all_label = (link.link.is_some() && !link.others.is_empty())
                    .then(|| format!("All {}", link.others.len() + 1));
                let button_width = |label: &str| {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let color = egui::Color32::PLACEHOLDER;
                    let text = ui.fonts_mut(|fonts| {
                        let galley = fonts.layout_no_wrap(label.to_owned(), font, color);
                        galley.size().x
                    });
                    // Rounded up: a hair too little breaks the label.
                    (text + 2.0 * ui.spacing().button_padding.x).ceil() + 1.0
                };
                let all_width = all_label.as_deref().map_or(0.0, button_width);
                let link_width = button_width("Link").max(ui.spacing().interact_size.x);
                // Only the buttons the row has room for, "All N" given up
                // first (devlog 205); a row without them still opens the note.
                // The row's first line also holds the button's padding and
                // the line number, which the name's room leaves out.
                let line_width = ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(
                            format!("  {}", link.line_number),
                            egui::TextStyle::Button.resolve(ui.style()),
                            egui::Color32::PLACEHOLDER,
                        )
                        .size()
                        .x
                });
                let (show_link, show_all) = row_buttons(
                    ui.available_width() - 2.0 * ui.spacing().button_padding.x - line_width,
                    link_width,
                    all_label.as_ref().map(|_| all_width),
                );
                let show_link = show_link && link.link.is_some();
                let all_label = all_label.filter(|_| show_all);
                // The room the buttons take at the end of the row's first
                // line, which the note's name stops short of (devlog 204).
                let reserved = if show_link {
                    link_width
                        + LINK_BUTTON_INSET
                        + BUTTON_GAP
                        + all_label.as_ref().map_or(0.0, |_| all_width + BUTTON_GAP)
                } else {
                    0.0
                };
                let response = ui
                    .add(
                        egui::Button::selectable(false, row_job(ui, link, reserved))
                            .wrap_mode(egui::TextWrapMode::Wrap)
                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                    )
                    .on_hover_text(format!("{}:{}", link.shown, link.line_number));
                if response.clicked() {
                    clicked = Some(BacklinkAction::Open(BacklinkOpen {
                        path: link.path.clone(),
                        offset: link.offset,
                        new_tab: ui.input(|i| i.modifiers.command),
                    }));
                }
                if let Some(mention) = link.link.as_ref().filter(|_| show_link) {
                    // At the row's right end on its first line, put after
                    // the row so it takes the click there.
                    let button = egui::Button::new("Link").small();
                    let size = egui::vec2(link_width, BUTTON_HEIGHT);
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(
                            response.rect.right() - size.x - LINK_BUTTON_INSET,
                            response.rect.top() + ui.spacing().button_padding.y,
                        ),
                        size,
                    );
                    let linked = ui
                        .add_enabled_ui(can_link, |ui| ui.put(rect, button))
                        .inner
                        .on_hover_text(format!("Link to the note here: [[{}]]", mention.target));
                    if linked.clicked() {
                        clicked = Some(BacklinkAction::Link(
                            link.path.clone(),
                            vec![mention.clone()],
                        ));
                    }
                    // Every mention of the note at once (devlog 203), left
                    // of "Link".
                    if let Some(label) = all_label {
                        let count = link.others.len() + 1;
                        let all_rect = egui::Rect::from_min_size(
                            egui::pos2(rect.left() - all_width - BUTTON_GAP, rect.top()),
                            egui::vec2(all_width, size.y),
                        );
                        let all = ui
                            .add_enabled_ui(can_link, |ui| {
                                ui.put(all_rect, egui::Button::new(label).small())
                            })
                            .inner
                            .on_hover_text(format!(
                                "Link all {count} mentions in this note: [[{}]]",
                                mention.target
                            ));
                        if all.clicked() {
                            let mut links = vec![mention.clone()];
                            links.extend(link.others.iter().cloned());
                            clicked = Some(BacklinkAction::Link(link.path.clone(), links));
                        }
                    }
                }
            }
        });
    clicked
}

/// How far "Link" sits from the row's right edge.
const LINK_BUTTON_INSET: f32 = 6.0;
/// The height of the row's buttons, and of its first line beside them.
const BUTTON_HEIGHT: f32 = 24.0;
/// The space between the row's buttons, and before the first of them.
const BUTTON_GAP: f32 = 4.0;

/// Names keep at least this much of a row beside its buttons.
const MIN_NAME_ROOM: f32 = 32.0;

/// Which of a mention row's buttons fit beside a name with `row_width` for
/// it and them (the row less its padding and line number): "Link"
/// (`link_width`) and, when the note has more mentions, "All N"
/// (`all_width`), each with room for some of the name. "All N" goes first.
fn row_buttons(row_width: f32, link_width: f32, all_width: Option<f32>) -> (bool, bool) {
    let link_room = link_width + LINK_BUTTON_INSET + BUTTON_GAP + MIN_NAME_ROOM;
    let show_link = row_width >= link_room;
    let show_all =
        show_link && all_width.is_some_and(|all| row_width >= link_room + all + BUTTON_GAP);
    (show_link, show_all)
}

/// `name` cut to at most `max_width` as `width_of` measures it, ending in
/// "…" when cut; whole when it fits. Cuts between characters.
fn fit_name<'a>(name: &'a str, max_width: f32, width_of: impl Fn(&str) -> f32) -> Cow<'a, str> {
    if width_of(name) <= max_width {
        return Cow::Borrowed(name);
    }
    let ends: Vec<usize> = name.char_indices().map(|(i, _)| i).skip(1).collect();
    // The longest prefix whose "prefix…" fits: widths grow with the prefix.
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width_of(&format!("{}…", &name[..ends[mid - 1]])) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let kept = if lo == 0 { "" } else { &name[..ends[lo - 1]] };
    Cow::Owned(format!("{kept}…"))
}

/// A piece of a line as it reads in the document: links as their words, and
/// no signs for bold, italic, code or a heading (devlog 248).
fn without_markup(text: &str) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"!?\[\[(?:[^\]|]*\|)?([^\]]*)\]\]|!?\[([^\]]*)\]\([^)]*\)").unwrap()
    });
    static START: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:#{1,6}|>|[-*+](?: \[[ xX]\])?) ").unwrap());
    let text = START.replace(text, "");
    let text = LINK.replace_all(&text, "$1$2");
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    let mut before = ' ';
    while let Some(c) = rest.next() {
        let after = rest.peek().copied().unwrap_or(' ');
        // Not the star of `3 * 4`.
        let sign = c == '`' || c == '*' && !(before == ' ' && after == ' ');
        if !sign {
            plain.push(c);
        }
        before = c;
    }
    plain
}

/// A row's text: the note's name and the line, then the excerpt, smaller and
/// weak, the link in the normal text colour. With `reserved` room for
/// buttons at the end of the first line, the name is cut to stop before it.
fn row_job(ui: &egui::Ui, link: &Backlink, reserved: f32) -> egui::text::LayoutJob {
    let style = ui.style();
    let visuals = ui.visuals();
    let body = egui::TextStyle::Button.resolve(style);
    let small = egui::TextStyle::Small.resolve(style);
    let format = |font_id: &egui::FontId, color| egui::TextFormat {
        font_id: font_id.clone(),
        color,
        ..Default::default()
    };
    let line = format!("  {}", link.line_number);
    let name = if reserved > 0.0 {
        let width_of = |text: &str| {
            ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(text.to_owned(), body.clone(), egui::Color32::PLACEHOLDER)
                    .size()
                    .x
            })
        };
        let room =
            ui.available_width() - 2.0 * ui.spacing().button_padding.x - reserved - width_of(&line);
        fit_name(&link.name, room, width_of)
    } else {
        Cow::Borrowed(link.name.as_str())
    };
    let mut job = egui::text::LayoutJob::default();
    // As high as the buttons beside it.
    let first = |color| egui::TextFormat {
        line_height: (reserved > 0.0).then_some(BUTTON_HEIGHT),
        valign: egui::Align::Center,
        ..format(&body, color)
    };
    job.append(&name, 0.0, first(visuals.text_color()));
    job.append(&format!("{line}\n"), 0.0, first(visuals.weak_text_color()));
    let mark = link.mark.clone();
    job.append(
        &without_markup(&link.excerpt[..mark.start]),
        0.0,
        format(&small, visuals.weak_text_color()),
    );
    job.append(
        &without_markup(&link.excerpt[mark.clone()]),
        0.0,
        format(&small, visuals.text_color()),
    );
    job.append(
        &without_markup(&link.excerpt[mark.end..]),
        0.0,
        format(&small, visuals.weak_text_color()),
    );
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_reads_like_the_document() {
        let plain = without_markup("- [x] The **new** [list](a.md), `x` and [[Note|it]] 3 * 4");
        assert_eq!(plain, "The new list, x and it 3 * 4");
        assert_eq!(without_markup("## [[Note]]"), "Note");
        // Cut in the middle.
        assert_eq!(without_markup("*still…"), "still…");
    }

    fn folder(name: &str, files: &[(&str, &str)]) -> (PathBuf, Vec<PathBuf>) {
        let root =
            std::env::temp_dir().join(format!("md-viewer-backlinks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut paths = Vec::new();
        for (rel, text) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            paths.push(path);
        }
        let root = root.canonicalize().unwrap();
        // Sorted, as `FileExplorer::note_paths` gives them.
        let mut paths: Vec<PathBuf> = paths.iter().map(|p| p.canonicalize().unwrap()).collect();
        paths.sort();
        (root, paths)
    }

    fn scan(root: &Path, paths: &[PathBuf], document: &str) -> BacklinkResults {
        find_backlinks(
            &root.join(document),
            None,
            paths,
            root,
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    /// (shown path, line) of each backlink.
    fn rows(results: &BacklinkResults) -> Vec<(String, usize)> {
        results
            .links
            .iter()
            .map(|link| (link.shown.replace('\\', "/"), link.line_number))
            .collect()
    }

    /// (shown path, line, the marked text) of each mention.
    fn mentions(results: &BacklinkResults) -> Vec<(String, usize, String)> {
        results
            .mentions
            .iter()
            .map(|m| {
                (
                    m.shown.replace('\\', "/"),
                    m.line_number,
                    m.excerpt[m.mark.clone()].to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn notes_naming_the_document_without_a_link_are_mentions() {
        let (root, paths) = folder(
            "unlinked",
            &[
                ("link-preview.md", "# Hover Cards\n"),
                (
                    "a.md",
                    "# A\n\nThe link preview shows a note.\nAnd hover cards too.\n",
                ),
                (
                    "b.md",
                    "Read about Hover Cards in [the note](link-preview.md).\n",
                ),
                ("c.md", "`link-preview` and\n\n```\nlink-preview\n```\n"),
                ("d.md", "A [link preview](https://example.com) elsewhere.\n"),
                ("e.md", "No linkpreview here, nor hover-cardsx.\n"),
                ("f.md", "Two words: Hover\ncards, across a line.\n"),
            ],
        );
        let notes = &paths;
        let results = find_backlinks(
            &root.join("link-preview.md"),
            Some("Hover Cards"),
            notes,
            &root,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(rows(&results), vec![("b.md".to_owned(), 1)]);
        assert_eq!(
            mentions(&results),
            vec![("a.md".to_owned(), 3, "link preview".to_owned())],
            "b.md links (not a mention too); c.md names it in code only; \
             d.md only in a link's text; e.md not as a whole word; f.md \
             splits it across a line break, which ends a text event"
        );
        let a = &results.mentions[0];
        assert_eq!(a.offset, "# A\n\nThe ".len());
    }

    #[test]
    fn a_mention_becomes_a_wikilink_that_reads_the_same() {
        let link = |range: Range<usize>, text: &str, target: &str| MentionLink {
            range,
            text: text.to_owned(),
            target: target.to_owned(),
        };
        let content = "See the roadmap and link preview.";
        assert_eq!(
            link_mention(content, &link(8..15, "roadmap", "roadmap")).as_deref(),
            Some("See the [[roadmap]] and link preview.")
        );
        assert_eq!(
            link_mention(content, &link(20..32, "link preview", "link-preview")).as_deref(),
            Some("See the roadmap and [[link-preview|link preview]].")
        );
        assert_eq!(
            link_mention(content, &link(8..15, "Roadmap", "roadmap")).as_deref(),
            None,
            "the name is no longer there as the scan read it"
        );
        assert_eq!(
            link_mention(content, &link(30..40, "roadmap", "roadmap")),
            None
        );
    }

    #[test]
    fn linking_a_mention_moves_the_note_to_linked_from() {
        let (root, paths) = folder(
            "link-mention",
            &[
                ("notes/plan.md", "# Plan\n"),
                ("other/plan.md", "# Elsewhere\n"),
                ("other/log.md", "Day one: the PLAN is set.\n"),
                ("journal.md", "Following the plan today.\n"),
            ],
        );
        let results = scan(&root, &paths, "notes/plan.md");
        assert!(results.links.is_empty());
        let targets: Vec<(String, String)> = results
            .mentions
            .iter()
            .map(|m| {
                let link = m.link.as_ref().unwrap();
                (m.shown.replace('\\', "/"), link.target.clone())
            })
            .collect();
        assert_eq!(
            targets,
            vec![
                ("journal.md".to_owned(), "plan".to_owned()),
                ("other/log.md".to_owned(), "notes/plan".to_owned()),
            ],
            "from other/, [[plan]] would lead to other/plan.md"
        );
        for mention in &results.mentions {
            write_mention_link(
                &mention.path,
                std::slice::from_ref(mention.link.as_ref().unwrap()),
            )
            .unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(root.join("other/log.md")).unwrap(),
            "Day one: the [[notes/plan|PLAN]] is set.\n"
        );
        let after = scan(&root, &paths, "notes/plan.md");
        assert_eq!(
            rows(&after),
            vec![("journal.md".to_owned(), 1), ("other/log.md".to_owned(), 1)]
        );
        assert!(after.mentions.is_empty());
        let stale = &results.mentions[0];
        assert!(
            write_mention_link(
                &stale.path,
                std::slice::from_ref(stale.link.as_ref().unwrap())
            )
            .is_err(),
            "the note changed: nothing is written twice"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("journal.md")).unwrap(),
            "Following the [[plan]] today.\n"
        );
    }

    #[test]
    fn every_mention_becomes_a_wikilink_at_once() {
        let link = |range: Range<usize>, text: &str| MentionLink {
            range,
            text: text.to_owned(),
            target: "roadmap".to_owned(),
        };
        let content = "The roadmap, the Roadmap and the roadmap.";
        let all = [
            link(4..11, "roadmap"),
            link(17..24, "Roadmap"),
            link(33..40, "roadmap"),
        ];
        let linked = "The [[roadmap]], the [[roadmap|Roadmap]] and the [[roadmap]].";
        assert_eq!(link_mentions(content, &all).as_deref(), Some(linked));
        // In any order: they are written from the start.
        let reversed = [all[2].clone(), all[0].clone(), all[1].clone()];
        assert_eq!(link_mentions(content, &reversed).as_deref(), Some(linked));
        // One name no longer there refuses them all.
        let stale = [all[0].clone(), link(17..24, "roadmap")];
        assert_eq!(link_mentions(content, &stale), None);
        // Overlapping places are refused, not written twice.
        let overlapping = [all[0].clone(), link(8..15, "map, th")];
        assert_eq!(link_mentions(content, &overlapping), None);
    }

    #[test]
    fn link_all_links_every_mention_in_a_note() {
        let (root, paths) = folder(
            "link-all",
            &[
                ("plan.md", "# Plan\n"),
                (
                    "log.md",
                    "The plan starts.\n\n`plan` in code stays.\n\nLater the Plan changed, and the plan held.\n",
                ),
            ],
        );
        let results = scan(&root, &paths, "plan.md");
        let row = &results.mentions[0];
        let first = row.link.clone().unwrap();
        assert_eq!(first.range.start, row.offset, "the row's own mention");
        let others: Vec<&str> = row.others.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(others, vec!["Plan", "plan"], "code is no mention");
        let mut all = vec![first];
        all.extend(row.others.iter().cloned());
        write_mention_link(&row.path, &all).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("log.md")).unwrap(),
            "The [[plan]] starts.\n\n`plan` in code stays.\n\nLater the [[plan|Plan]] changed, and the [[plan]] held.\n"
        );
        let after = scan(&root, &paths, "plan.md");
        assert_eq!(rows(&after).len(), 3, "three links from log.md");
        assert!(after.mentions.is_empty());
    }

    /// A note only its owner may read stays so, and a note that cannot be
    /// written stays as it is, alone in its folder.
    #[cfg(target_os = "linux")]
    #[test]
    fn linking_a_mention_keeps_the_permissions_and_survives_a_full_disk() {
        use std::os::unix::fs::PermissionsExt as _;
        let text = "The plan starts.\n";
        let (root, paths) = folder("link-private", &[("log.md", text), ("plan.md", "# Plan\n")]);
        let note = &paths[0];
        std::fs::set_permissions(note, std::fs::Permissions::from_mode(0o600)).unwrap();
        let mention = scan(&root, &paths, "plan.md").mentions[0].link.clone();
        let mention = [mention.unwrap()];

        // Every write to `/dev/full` fails as on a full disk.
        let temp = save_file::temp_path(note);
        std::os::unix::fs::symlink("/dev/full", &temp).unwrap();
        assert!(write_mention_link(note, &mention).is_err());
        assert_eq!(std::fs::read_to_string(note).unwrap(), text);
        assert!(temp.symlink_metadata().is_err(), "left behind");

        write_mention_link(note, &mention).unwrap();
        assert_eq!(
            std::fs::read_to_string(note).unwrap(),
            "The [[plan]] starts.\n"
        );
        let mode = std::fs::metadata(note).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mentions_are_capped() {
        let pattern = mention_pattern("plan", None).unwrap();
        let content = "plan ".repeat(MENTION_LINKS_MAX + 5);
        assert_eq!(
            mentions_in(&content, &pattern, MENTION_LINKS_MAX).len(),
            MENTION_LINKS_MAX
        );
        assert_eq!(mentions_in("plan and plan", &pattern, 1), vec![0..4]);
    }

    /// A mention row with a long name, a long word and more mentions.
    fn wide_row(name: &str) -> Backlink {
        let excerpt =
            "See the roadmap, then /srv/data/archive_of_all_the_planning_notes here".to_owned();
        let link = MentionLink {
            range: 8..15,
            text: "roadmap".to_owned(),
            target: "roadmap".to_owned(),
        };
        Backlink {
            path: PathBuf::from(format!("/notes/{name}")),
            shown: name.to_owned(),
            name: name.to_owned(),
            line_number: 12,
            offset: 8,
            mark: 8..15,
            excerpt,
            link: Some(link.clone()),
            others: vec![MentionLink {
                range: 40..47,
                ..link
            }],
        }
    }

    /// As in the app: a right panel `width` wide holding a bottom panel
    /// with the list under an open collapsing header, then an outline row.
    /// Returns the right edge of everything drawn (clipped or not), the
    /// panel's, and the texts drawn.
    fn drawn_in_outline(rows: &[Backlink], width: f32) -> (f32, f32, Vec<String>) {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut shapes = Vec::new();
        let mut panel_right = 0.0;
        for _ in 0..3 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                let response = egui::Panel::right("outline")
                    .resizable(true)
                    .default_size(width)
                    .size_range(70.0..=width)
                    // The outline's frame (`render_outline`).
                    .frame(
                        egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(
                            egui::Margin {
                                left: 8,
                                right: 0,
                                top: 8,
                                bottom: 0,
                            },
                        ),
                    )
                    .show(ui, |ui| {
                        egui::Panel::bottom("backlinks")
                            .resizable(false)
                            .exact_size(300.0)
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 4)))
                            .show(ui, |ui| {
                                egui::CollapsingHeader::new(header_text(
                                    ui,
                                    "Unlinked mentions (12)".to_owned(),
                                ))
                                .default_open(true)
                                .show(ui, |ui| rows_list(ui, "probe", rows, true));
                            });
                        let _ = ui.selectable_label(false, "Roadmap and goals");
                    });
                panel_right = response.response.rect.right();
            });
            shapes = std::mem::take(&mut output.shapes);
            output.drop_without_applying_deltas();
        }
        let right = shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(|rect| rect.is_finite())
            .map(|rect| rect.right())
            .fold(f32::MIN, f32::max);
        let texts = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        (right, panel_right, texts)
    }

    #[test]
    fn a_narrow_outline_keeps_the_list_inside() {
        let rows = vec![wide_row(
            "a-very-long-meeting-notes-name-from-the-planning-week.md",
        )];
        for width in [70.0, 120.0, 200.0, 300.0] {
            let (right, edge, texts) = drawn_in_outline(&rows, width);
            assert!(
                right <= edge + 0.5,
                "at {width} pt the list is drawn to {right}, past the panel's {edge}"
            );
            if width >= 300.0 {
                assert!(texts.iter().any(|t| t == "Link"), "{texts:?}");
                assert!(texts.iter().any(|t| t == "All 2"), "{texts:?}");
            }
        }
    }

    #[test]
    fn the_buttons_that_fit_a_row() {
        // Link 40 + inset 6 + gap 4 + name 32 = 82; All 30 + gap 4 more.
        assert_eq!(row_buttons(300.0, 40.0, Some(30.0)), (true, true));
        assert_eq!(row_buttons(116.0, 40.0, Some(30.0)), (true, true));
        assert_eq!(row_buttons(115.0, 40.0, Some(30.0)), (true, false));
        assert_eq!(row_buttons(82.0, 40.0, Some(30.0)), (true, false));
        assert_eq!(row_buttons(81.0, 40.0, Some(30.0)), (false, false));
        assert_eq!(row_buttons(300.0, 40.0, None), (true, false));
    }

    #[test]
    fn a_long_name_is_cut_to_fit() {
        // One unit per character, "…" included.
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(fit_name("plan.md", 7.0, width), "plan.md");
        assert!(matches!(fit_name("plan.md", 20.0, width), Cow::Borrowed(_)));
        assert_eq!(fit_name("meeting-notes.md", 8.0, width), "meeting…");
        assert!(width(&fit_name("meeting-notes.md", 8.0, width)) <= 8.0);
        // Cut between characters, never inside one.
        assert_eq!(fit_name("überblick-plan.md", 4.0, width), "übe…");
        assert_eq!(fit_name("日本語のメモ.md", 3.0, width), "日本…");
        // No room for any of it: only the ellipsis.
        assert_eq!(fit_name("plan.md", 1.0, width), "…");
        assert_eq!(fit_name("plan.md", 0.0, width), "…");
    }

    #[test]
    fn short_names_are_not_looked_for() {
        assert!(mention_pattern("ab", None).is_none());
        assert!(mention_pattern("ab", Some("Go")).is_none());
        let pattern = mention_pattern("ab", Some("Roadmap")).unwrap();
        assert!(pattern.is_match("the ROADMAP says"));
        assert!(!pattern.is_match("an ab test"));
    }

    #[test]
    fn markdown_links_resolve_relative_to_the_linking_note() {
        let (root, paths) = folder(
            "markdown",
            &[
                ("target.md", "# Target\n"),
                ("a.md", "# A\n\nSee [the target](target.md).\n"),
                ("sub/b.md", "Up: [target](../target.md)\n"),
                ("sub/c.md", "Wrong folder: [target](target.md)\n"),
                ("d.md", "Line 1\n\nA [section](target.md#setup) link.\n"),
            ],
        );
        let results = scan(&root, &paths, "target.md");
        assert_eq!(
            rows(&results),
            vec![
                ("a.md".to_owned(), 3),
                ("d.md".to_owned(), 3),
                ("sub/b.md".to_owned(), 1),
            ],
            "sub/c.md links to sub/target.md, which does not exist"
        );
        let a = &results.links[0];
        assert_eq!(a.excerpt, "See [the target](target.md).");
        assert_eq!(&a.excerpt[a.mark.clone()], "[the target](target.md)");
        assert_eq!(a.offset, "# A\n\nSee ".len());
    }

    #[test]
    fn wikilinks_resolve_by_name_and_by_path() {
        let (root, paths) = folder(
            "wiki",
            &[
                ("notes/target.md", "# Target\n"),
                ("a.md", "By name: [[target]]\n"),
                (
                    "deep/b.md",
                    "With a path: [[notes/target]] and a heading [[Target#Setup]]\n",
                ),
                ("c.md", "Labelled: [[target|the target]]\n"),
                ("other/target2.md", "[[target2]] is not it\n"),
            ],
        );
        let results = scan(&root, &paths, "notes/target.md");
        assert_eq!(
            rows(&results),
            vec![
                ("a.md".to_owned(), 1),
                ("c.md".to_owned(), 1),
                ("deep/b.md".to_owned(), 1),
                ("deep/b.md".to_owned(), 1),
            ]
        );
        assert_eq!(
            &results.links[2].excerpt[results.links[2].mark.clone()],
            "[[notes/target]]"
        );
    }

    #[test]
    fn mentions_that_are_no_links_do_not_count() {
        let (root, paths) = folder(
            "mentions",
            &[
                ("target.md", "# Target\n"),
                (
                    "a.md",
                    "The target, target.md and `target.md` are mentions.\n\n```\n[x](target.md)\n[[target]]\n```\n",
                ),
                ("b.md", "Math \\([[target]]\\) and an image ![t](target.md)\n"),
            ],
        );
        let results = scan(&root, &paths, "target.md");
        assert_eq!(rows(&results), vec![]);
        // They are listed as unlinked mentions instead (devlog 197).
        assert_eq!(
            mentions(&results).first(),
            Some(&("a.md".to_owned(), 1, "target".to_owned()))
        );
    }

    #[test]
    fn a_notes_links_to_itself_are_left_out() {
        let (root, paths) = folder(
            "self",
            &[
                (
                    "target.md",
                    "# Target\n\n[top](#target) [me](target.md) [[target]]\n",
                ),
                ("a.md", "[[target]]\n"),
            ],
        );
        assert_eq!(
            rows(&scan(&root, &paths, "target.md")),
            vec![("a.md".to_owned(), 1)]
        );
    }

    #[test]
    fn a_note_over_the_size_cap_is_skipped() {
        let big = format!(
            "[[target]]\n{}",
            "x ".repeat((HEADING_SCAN_MAX_BYTES as usize) / 2 + 10)
        );
        let (root, paths) = folder(
            "size",
            &[
                ("target.md", "# T\n"),
                ("big.md", big.as_str()),
                ("small.md", "[[target]]\n"),
            ],
        );
        let results = scan(&root, &paths, "target.md");
        assert_eq!(results.skipped_large, 1);
        assert_eq!(rows(&results), vec![("small.md".to_owned(), 1)]);
    }

    #[test]
    fn a_percent_encoded_link_is_found() {
        let (root, paths) = folder(
            "encoded",
            &[("my note.md", "# N\n"), ("a.md", "[n](my%20note.md)\n")],
        );
        assert_eq!(
            rows(&scan(&root, &paths, "my note.md")),
            vec![("a.md".to_owned(), 1)]
        );
    }

    #[test]
    fn a_cancelled_scan_returns_nothing() {
        let (root, paths) = folder(
            "cancel",
            &[("target.md", "# T\n"), ("a.md", "[[target]]\n")],
        );
        let cancel = AtomicBool::new(true);
        assert_eq!(
            find_backlinks(&root.join("target.md"), None, &paths, &root, &cancel),
            None
        );
    }

    #[test]
    fn rows_are_the_current_documents_links_or_mentions() {
        let (root, paths) = folder(
            "has-rows",
            &[
                ("linked.md", "No heading here.\n"),
                ("mentioned.md", "No heading either.\n"),
                ("lonely.md", "Nobody names this one.\n"),
                ("a.md", "See [[linked]].\n"),
                ("b.md", "The mentioned note is old.\n"),
            ],
        );
        let key = |name: &str| BacklinksKey {
            root: root.clone(),
            tree_version: 1,
            document: root.join(name),
            title: None,
        };
        let scanned = |state: &mut BacklinksState, name: &str| {
            for _ in 0..400 {
                state.update(Some(key(name)), false, || paths.clone());
                if state.shown().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no results for {name}");
        };
        let mut state = BacklinksState::default();
        assert!(!state.has_rows(), "nothing scanned");
        scanned(&mut state, "linked.md");
        assert!(state.has_rows(), "a link");
        // Another document: the old results are not its rows.
        state.update(Some(key("lonely.md")), false, || paths.clone());
        assert!(!state.has_rows());
        scanned(&mut state, "lonely.md");
        assert!(!state.has_rows(), "no link and no mention");
        scanned(&mut state, "mentioned.md");
        assert!(state.has_rows(), "a mention alone");
    }

    #[test]
    fn the_state_scans_once_per_key_and_keeps_results_for_the_same_document() {
        let (root, paths) = folder("state", &[("target.md", "# T\n"), ("a.md", "[[target]]\n")]);
        let key = |tree_version| BacklinksKey {
            root: root.clone(),
            tree_version,
            document: root.join("target.md"),
            title: None,
        };
        let mut state = BacklinksState::default();
        // While the folder is walked nothing starts.
        assert!(state.update(Some(key(1)), true, || paths.clone()).is_some());
        assert!(!state.has(&key(1)));
        state.update(Some(key(1)), false, || paths.clone());
        assert!(state.has(&key(1)));
        let mut tries = 0;
        while state.results_key.is_none() && tries < 200 {
            state.update(Some(key(1)), false, || panic!("no second scan"));
            std::thread::sleep(Duration::from_millis(5));
            tries += 1;
        }
        assert_eq!(state.shown().map(|r| r.links.len()), Some(1));
        // A mention linked here (or a stale one refused) scans the same key
        // again, the old results shown meanwhile.
        let missing = MentionLink {
            range: 0..1,
            text: "x".to_owned(),
            target: "target".to_owned(),
        };
        state.link_mention(root.join("gone.md"), vec![missing]);
        assert!(state.linking());
        let mut result = None;
        for _ in 0..200 {
            result = state.take_link_result();
            if result.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(result, Some(Err(_))), "the note is not there");
        assert!(!state.has(&key(1)));
        let mut rescanned = false;
        state.update(Some(key(1)), false, || {
            rescanned = true;
            paths.clone()
        });
        assert!(rescanned);
        assert_eq!(state.shown().map(|r| r.links.len()), Some(1));
        // The folder's notes changed: the old results stay shown meanwhile.
        state.update(Some(key(2)), false, || paths.clone());
        assert_eq!(state.shown().map(|r| r.links.len()), Some(1));
        // No folder: nothing is shown.
        state.update(None, false, Vec::new);
        assert!(state.shown().is_none());
    }
}
