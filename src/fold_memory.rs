// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader's folds per document, kept across restarts (devlog 200).
//!
//! Each entry holds a document's heading sections and `<details>` blocks
//! whose open state the reader changed from the default, as the renderer
//! reports them (`CommonMarkCache::fold_states`: region key, open). The list
//! is most recently used first and keeps `FOLD_MEMORY_CAP` documents.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Documents whose folds are kept.
pub const FOLD_MEMORY_CAP: usize = 200;

/// One document's fold choices, as saved in the session state.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FoldEntry {
    pub path: PathBuf,
    /// Region key and open state, for the regions not in their default.
    pub states: Vec<(u64, bool)>,
}

/// Fold choices of recently read documents, most recently used first. A
/// `Vec`, not a map, so the order that decides which documents the cap
/// drops survives the session state.
#[derive(Default, Debug, PartialEq)]
pub struct FoldMemory {
    entries: Vec<FoldEntry>,
}

impl FoldMemory {
    /// The memory saved in the session state, capped again in case the
    /// file was written by hand.
    pub fn from_saved(mut entries: Vec<FoldEntry>) -> Self {
        entries.retain(|entry| !entry.states.is_empty());
        entries.truncate(FOLD_MEMORY_CAP);
        Self { entries }
    }

    /// Forget the documents `exists` says are gone (devlog 206): a deleted
    /// file's folds would otherwise stay until the cap dropped them. The
    /// order of the rest is kept.
    pub fn forget_missing(&mut self, exists: impl Fn(&Path) -> bool) {
        self.entries.retain(|entry| exists(&entry.path));
    }

    /// The entries to save, most recently used first.
    pub fn saved(&self) -> Vec<FoldEntry> {
        self.entries.clone()
    }

    /// The choices kept for `path`, if any.
    pub fn get(&self, path: &Path) -> Option<&[(u64, bool)]> {
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.states.as_slice())
    }

    /// Record `path`'s choices as its most recent use. A document with none
    /// (every region back at its default) is forgotten.
    pub fn record(&mut self, path: &Path, states: &[(u64, bool)]) {
        let at = self.entries.iter().position(|entry| entry.path == path);
        if states.is_empty() {
            if let Some(at) = at {
                self.entries.remove(at);
            }
            return;
        }
        if at == Some(0) && self.entries[0].states == states {
            return;
        }
        if let Some(at) = at {
            self.entries.remove(at);
        }
        self.entries.insert(
            0,
            FoldEntry {
                path: path.to_path_buf(),
                states: states.to_vec(),
            },
        );
        self.entries.truncate(FOLD_MEMORY_CAP);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_keeps_the_most_recent_first_and_forgets_empty_choices() {
        let mut memory = FoldMemory::default();
        memory.record(Path::new("/a.md"), &[(1, false)]);
        memory.record(Path::new("/b.md"), &[(2, true)]);
        memory.record(Path::new("/a.md"), &[(1, false), (3, false)]);
        let saved = memory.saved();
        assert_eq!(saved[0].path, Path::new("/a.md"));
        assert_eq!(saved[0].states, vec![(1, false), (3, false)]);
        assert_eq!(saved[1].path, Path::new("/b.md"));
        assert_eq!(memory.get(Path::new("/b.md")), Some(&[(2, true)][..]));

        memory.record(Path::new("/a.md"), &[]);
        assert_eq!(memory.get(Path::new("/a.md")), None);
        assert_eq!(memory.len(), 1);
    }

    #[test]
    fn missing_documents_are_forgotten_in_order() {
        let mut memory = FoldMemory::default();
        for name in ["/a.md", "/gone.md", "/b.md", "/also-gone.md"] {
            memory.record(Path::new(name), &[(1, false)]);
        }
        memory.forget_missing(|path| !path.to_string_lossy().contains("gone"));
        let kept: Vec<PathBuf> = memory.saved().into_iter().map(|e| e.path).collect();
        assert_eq!(kept, vec![PathBuf::from("/b.md"), PathBuf::from("/a.md")]);
    }

    #[test]
    fn the_memory_keeps_the_200_most_recently_used_documents() {
        let mut memory = FoldMemory::default();
        for i in 0..FOLD_MEMORY_CAP + 5 {
            memory.record(&PathBuf::from(format!("/f{i}.md")), &[(i as u64, false)]);
        }
        assert_eq!(memory.len(), FOLD_MEMORY_CAP);
        let newest = PathBuf::from(format!("/f{}.md", FOLD_MEMORY_CAP + 4));
        assert_eq!(memory.saved()[0].path, newest);
        // The five read first are gone; the sixth is the oldest kept.
        assert_eq!(memory.get(Path::new("/f4.md")), None);
        assert!(memory.get(Path::new("/f5.md")).is_some());
        // Reading an old one again keeps it over the next oldest.
        memory.record(Path::new("/f5.md"), &[(5, true)]);
        memory.record(Path::new("/new.md"), &[(9, false)]);
        assert!(memory.get(Path::new("/f5.md")).is_some());
        assert_eq!(memory.get(Path::new("/f6.md")), None);

        // A state file with more entries than the cap is cut on load.
        let many: Vec<FoldEntry> = (0..FOLD_MEMORY_CAP + 3)
            .map(|i| FoldEntry {
                path: PathBuf::from(format!("/g{i}.md")),
                states: vec![(1, false)],
            })
            .collect();
        assert_eq!(FoldMemory::from_saved(many).len(), FOLD_MEMORY_CAP);
    }
}
