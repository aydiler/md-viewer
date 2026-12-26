// SPDX-License-Identifier: GPL-3.0-or-later
//! Bookmarks per document, kept across restarts (devlog 211).
//!
//! A bookmark is a line of a document: where the line started when it was
//! made, and the line's text. The text finds it again after the file
//! changed, open or not: `locate` takes the line with that text nearest the
//! old place. The list of documents is most recently used first and keeps
//! `BOOKMARK_MEMORY_CAP` of them, as the folds are kept (devlog 200).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Documents whose bookmarks are kept.
pub const BOOKMARK_MEMORY_CAP: usize = 200;

/// Characters of a line kept to find it again and to show it.
pub const BOOKMARK_TEXT_CHARS: usize = 80;

/// A bookmarked line: its start when it was made, and its text, trimmed
/// and cut to `BOOKMARK_TEXT_CHARS`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub source: usize,
    pub text: String,
}

impl Bookmark {
    /// The bookmark for the line holding byte `source` of `content`.
    pub fn at(content: &str, source: usize) -> Self {
        let start = line_start(content, source);
        Self {
            source: start,
            text: line_key(line_at(content, start)),
        }
    }

    /// The text a menu or list shows: the line without its heading or list
    /// marker.
    pub fn label(&self) -> String {
        let text = self
            .text
            .trim_start_matches('#')
            .trim_start_matches(['-', '*', '+', '>'])
            .trim();
        if text.is_empty() {
            "(empty line)".to_owned()
        } else {
            text.to_owned()
        }
    }
}

/// One document's bookmarks, as saved in the session state.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BookmarkEntry {
    pub path: PathBuf,
    pub bookmarks: Vec<Bookmark>,
}

/// Bookmarks of recently read documents, most recently used first.
#[derive(Default, Debug, PartialEq)]
pub struct BookmarkMemory {
    entries: Vec<BookmarkEntry>,
}

impl BookmarkMemory {
    /// The memory saved in the session state, capped again in case the file
    /// was written by hand.
    pub fn from_saved(mut entries: Vec<BookmarkEntry>) -> Self {
        entries.retain(|entry| !entry.bookmarks.is_empty());
        entries.truncate(BOOKMARK_MEMORY_CAP);
        Self { entries }
    }

    /// Forget the documents `exists` says are gone.
    pub fn forget_missing(&mut self, exists: impl Fn(&Path) -> bool) {
        self.entries.retain(|entry| exists(&entry.path));
    }

    /// The entries to save, most recently used first.
    pub fn saved(&self) -> Vec<BookmarkEntry> {
        self.entries.clone()
    }

    /// `path`'s bookmarks, in the order of their lines when made.
    pub fn get(&self, path: &Path) -> &[Bookmark] {
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .map_or(&[], |entry| entry.bookmarks.as_slice())
    }

    /// Bookmark the line holding byte `source` of `content`, `path`'s text.
    /// Returns false when that line is bookmarked already.
    pub fn add(&mut self, path: &Path, content: &str, source: usize) -> bool {
        let bookmark = Bookmark::at(content, source);
        let entry = self.take_entry(path);
        let mut bookmarks = entry.map(|entry| entry.bookmarks).unwrap_or_default();
        let known = bookmarks
            .iter()
            .any(|kept| locate(content, kept) == Some(bookmark.source));
        if !known {
            bookmarks.push(bookmark);
            bookmarks.sort_by_key(|kept| kept.source);
        }
        self.entries.insert(
            0,
            BookmarkEntry {
                path: path.to_path_buf(),
                bookmarks,
            },
        );
        self.entries.truncate(BOOKMARK_MEMORY_CAP);
        !known
    }

    /// Remove `path`'s bookmark at `index`; the document is forgotten when
    /// it has none left.
    pub fn remove(&mut self, path: &Path, index: usize) {
        if let Some(at) = self.entries.iter().position(|entry| entry.path == path) {
            let bookmarks = &mut self.entries[at].bookmarks;
            if index < bookmarks.len() {
                bookmarks.remove(index);
            }
            if bookmarks.is_empty() {
                self.entries.remove(at);
            }
        }
    }

    fn take_entry(&mut self, path: &Path) -> Option<BookmarkEntry> {
        let at = self.entries.iter().position(|entry| entry.path == path)?;
        Some(self.entries.remove(at))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Where `bookmark`'s line starts in `content` now: the line with its text
/// nearest the place it was made, or `None` when no line has that text.
/// A bookmark of an empty line keeps its place while the text reaches it.
pub fn locate(content: &str, bookmark: &Bookmark) -> Option<usize> {
    if bookmark.text.is_empty() {
        return (bookmark.source <= content.len()).then(|| line_start(content, bookmark.source));
    }
    let mut best: Option<usize> = None;
    let mut start = 0;
    while start <= content.len() {
        let line = line_at(content, start);
        if line_key(line) == bookmark.text
            && best
                .is_none_or(|kept| start.abs_diff(bookmark.source) < kept.abs_diff(bookmark.source))
        {
            best = Some(start);
        }
        match content[start..].find('\n') {
            Some(end) => start += end + 1,
            None => break,
        }
    }
    best
}

/// The start of the line holding byte `source` (clamped to the text).
fn line_start(content: &str, source: usize) -> usize {
    let mut source = source.min(content.len());
    while !content.is_char_boundary(source) {
        source -= 1;
    }
    content[..source]
        .rfind('\n')
        .map_or(0, |newline| newline + 1)
}

/// The line starting at `start`, without its line ending.
fn line_at(content: &str, start: usize) -> &str {
    let rest = &content[start..];
    rest[..rest.find('\n').unwrap_or(rest.len())].trim_end_matches('\r')
}

/// A line's text as a bookmark keeps it: trimmed, at most
/// `BOOKMARK_TEXT_CHARS` characters.
fn line_key(line: &str) -> String {
    line.trim().chars().take(BOOKMARK_TEXT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Title\n\nIntro.\n\n## Setup\n\nRun it.\n\n## Usage\n\nUse it.\n";

    #[test]
    fn a_bookmark_is_its_line_and_shows_without_markers() {
        let at = DOC.find("etup").unwrap();
        let bookmark = Bookmark::at(DOC, at);
        assert_eq!(bookmark.source, DOC.find("## Setup").unwrap());
        assert_eq!(bookmark.text, "## Setup");
        assert_eq!(bookmark.label(), "Setup");
        assert_eq!(Bookmark::at("- item one\n", 3).label(), "item one");
        assert_eq!(Bookmark::at("a\n\nb", 2).label(), "(empty line)");
    }

    #[test]
    fn a_bookmark_follows_its_line_through_edits() {
        let bookmark = Bookmark::at(DOC, DOC.find("## Usage").unwrap());
        // Text added above moves the line; the bookmark finds it.
        let edited = format!("New first paragraph.\n\n{DOC}");
        assert_eq!(locate(&edited, &bookmark), edited.find("## Usage"));
        // The line itself gone: nothing.
        let removed = DOC.replace("## Usage\n", "");
        assert_eq!(locate(&removed, &bookmark), None);
        // Two lines with its text: the nearer one to where it was.
        let twice = format!("## Usage\n\n{DOC}");
        assert_eq!(locate(&twice, &bookmark), twice.rfind("## Usage"));
        // Windows line endings.
        let crlf = DOC.replace('\n', "\r\n");
        assert_eq!(locate(&crlf, &bookmark), crlf.find("## Usage"));
    }

    #[test]
    fn adding_a_line_twice_keeps_one_bookmark_in_line_order() {
        let mut memory = BookmarkMemory::default();
        let path = Path::new("/doc.md");
        assert!(memory.add(path, DOC, DOC.find("## Usage").unwrap()));
        assert!(memory.add(path, DOC, DOC.find("Intro").unwrap()));
        assert!(!memory.add(path, DOC, DOC.find("Usage").unwrap() + 2));
        let labels: Vec<String> = memory.get(path).iter().map(Bookmark::label).collect();
        assert_eq!(labels, ["Intro.", "Usage"]);
        memory.remove(path, 0);
        assert_eq!(memory.get(path).len(), 1);
        memory.remove(path, 0);
        assert!(memory.get(path).is_empty());
        assert_eq!(memory.len(), 0, "a document without bookmarks is forgotten");
    }

    #[test]
    fn the_memory_keeps_recent_documents_and_forgets_missing_ones() {
        let mut memory = BookmarkMemory::default();
        for i in 0..BOOKMARK_MEMORY_CAP + 3 {
            memory.add(&PathBuf::from(format!("/f{i}.md")), DOC, 0);
        }
        assert_eq!(memory.len(), BOOKMARK_MEMORY_CAP);
        assert!(memory.get(Path::new("/f2.md")).is_empty());
        assert!(!memory.get(Path::new("/f3.md")).is_empty());
        memory.forget_missing(|path| !path.to_string_lossy().contains("f4"));
        assert!(memory.get(Path::new("/f4.md")).is_empty());
        let restored = BookmarkMemory::from_saved(memory.saved());
        assert_eq!(restored, memory);
    }
}
