// SPDX-License-Identifier: GPL-3.0-or-later
//! Search in Folder (Ctrl+Shift+F, devlog 190): the find bar's matching run
//! over every note of the open folder on a `folder-search` thread, the
//! results grouped by file with a line number and an excerpt each.
//!
//! A hit keeps its place among its file's matches (`occurrence`): opening it
//! opens the file and the find bar with the same query and options, whose
//! matches are the same list, so the find bar lands on that occurrence.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{find_matches_with, SearchOptions, HEADING_SCAN_MAX_BYTES};

/// At most this many hits are listed, over all files.
pub(crate) const FOLDER_SEARCH_MAX_HITS: usize = 1000;
/// At most this many hits are listed for one file; the file's count says how
/// many more it has.
pub(crate) const FOLDER_SEARCH_MAX_FILE_HITS: usize = 100;
/// Typing waits this long before a search starts.
pub(crate) const FOLDER_SEARCH_DEBOUNCE: Duration = Duration::from_millis(200);
/// Characters of context kept on each side of a match in its excerpt.
const EXCERPT_CONTEXT: usize = 60;

/// One match in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderHit {
    /// Its index among the file's matches, as the find bar lists them.
    pub(crate) occurrence: usize,
    pub(crate) line_number: usize,
    /// The match's line, cut to some context around the match.
    pub(crate) excerpt: String,
    /// The match's bytes in `excerpt`.
    pub(crate) mark: Range<usize>,
}

/// The matches of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileHits {
    pub(crate) path: PathBuf,
    /// The path shown: relative to the folder's root when inside it.
    pub(crate) shown: String,
    /// How many matches the file has, listed or not.
    pub(crate) total: usize,
    pub(crate) hits: Vec<FolderHit>,
}

/// What one search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FolderSearchResults {
    pub(crate) files: Vec<FileHits>,
    /// Matches over all files, listed or not.
    pub(crate) total: usize,
    /// The hit cap was reached: later files were not searched.
    pub(crate) truncated: bool,
    /// Files left out for being larger than `HEADING_SCAN_MAX_BYTES`.
    pub(crate) skipped_large: usize,
    /// Why the query is no regular expression, with the regex option on.
    pub(crate) pattern_error: Option<String>,
}

impl FolderSearchResults {
    /// The listed hits in order, as (file index, hit index).
    pub(crate) fn rows(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.files
            .iter()
            .enumerate()
            .flat_map(|(f, file)| (0..file.hits.len()).map(move |h| (f, h)))
    }

    pub(crate) fn row_count(&self) -> usize {
        self.files.iter().map(|file| file.hits.len()).sum()
    }
}

/// The byte spans a `<details>` region hides, as the tab computes them for
/// its own matches (`parse_document`), so occurrences line up.
fn hidden_spans(content: &str) -> Vec<Range<usize>> {
    if !content
        .as_bytes()
        .windows(8)
        .any(|w| w.eq_ignore_ascii_case(b"<details"))
    {
        return Vec::new();
    }
    let mut details = egui_commonmark_extended::details::DetailsCollector::new(content);
    for (event, range) in
        egui_commonmark_extended::parse_with_front_matter(content, pulldown_cmark::Options::all())
    {
        details.event(&event, &range);
    }
    details.finish().hidden
}

/// The line holding `start..end`, cut to `EXCERPT_CONTEXT` characters each
/// side, with "…" where it was cut; and the match's bytes in it.
fn excerpt(content: &str, start: usize, end: usize) -> (String, Range<usize>) {
    excerpt_with(content, start, end, EXCERPT_CONTEXT)
}

/// [`excerpt`] with `context` characters each side; the backlinks list
/// (devlog 193) keeps fewer.
pub(crate) fn excerpt_with(
    content: &str,
    start: usize,
    end: usize,
    context: usize,
) -> (String, Range<usize>) {
    let line_start = content[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = content[end..].find('\n').map_or(content.len(), |i| end + i);
    let before = &content[line_start..start];
    let after = &content[end..line_end];
    let before_cut = before
        .char_indices()
        .rev()
        .nth(context)
        .map(|(i, c)| i + c.len_utf8());
    let after_cut = after.char_indices().nth(context).map(|(i, _)| i);
    let mut text = String::new();
    match before_cut {
        Some(cut) => {
            text.push('…');
            text.push_str(&before[cut..]);
        }
        None => text.push_str(before.trim_start()),
    }
    let mark_start = text.len();
    text.push_str(&content[start..end]);
    let mark = mark_start..text.len();
    match after_cut {
        Some(cut) => {
            text.push_str(&after[..cut]);
            text.push('…');
        }
        None => text.push_str(after.trim_end()),
    }
    (text, mark)
}

/// The path shown for `path`: relative to `root` when inside it, with the
/// platform's own separator (a path built with `/` on Windows would
/// otherwise show it).
pub(crate) fn shown_path(path: &Path, root: Option<&Path>) -> String {
    root.and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path)
        .components()
        .collect::<std::path::PathBuf>()
        .to_string_lossy()
        .into_owned()
}

/// Search `paths` (read from disk) for `query`. Stops early, returning
/// `None`, once `cancel` is set.
pub(crate) fn search_files(
    paths: &[PathBuf],
    root: Option<&Path>,
    query: &str,
    options: SearchOptions,
    cancel: &AtomicBool,
) -> Option<FolderSearchResults> {
    let mut results = FolderSearchResults::default();
    if query.is_empty() {
        return Some(results);
    }
    if let Some(Err(error)) = crate::search_regex(query, options) {
        results.pattern_error = Some(error);
        return Some(results);
    }
    let mut listed = 0usize;
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if listed >= FOLDER_SEARCH_MAX_HITS {
            results.truncated = true;
            break;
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
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let matches = find_matches_with(&content, query, options, &hidden_spans(&content));
        if matches.is_empty() {
            continue;
        }
        let room = (FOLDER_SEARCH_MAX_HITS - listed).min(FOLDER_SEARCH_MAX_FILE_HITS);
        let hits: Vec<FolderHit> = matches
            .iter()
            .enumerate()
            .take(room)
            .map(|(occurrence, found)| {
                let (excerpt, mark) = excerpt(&content, found.byte_start, found.byte_end);
                FolderHit {
                    occurrence,
                    line_number: found.line_number,
                    excerpt,
                    mark,
                }
            })
            .collect();
        listed += hits.len();
        results.total += matches.len();
        results.files.push(FileHits {
            path: path.clone(),
            shown: shown_path(path, root),
            total: matches.len(),
            hits,
        });
    }
    Some(results)
}

/// What the panel asks for.
pub(crate) enum FolderSearchAction {
    Close,
    Open {
        path: PathBuf,
        occurrence: usize,
        new_tab: bool,
    },
}

/// What a search was run for: a new one is needed when this changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderSearchKey {
    pub(crate) query: String,
    pub(crate) options: SearchOptions,
    pub(crate) root: Option<PathBuf>,
    pub(crate) tree_version: u64,
}

/// A `folder-search` thread in flight.
struct PendingFolderSearch {
    key: FolderSearchKey,
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Option<FolderSearchResults>>,
}

/// The Search in Folder panel's state, on `MarkdownApp`.
#[derive(Default)]
pub(crate) struct FolderSearchState {
    pub(crate) is_open: bool,
    pub(crate) query: String,
    pub(crate) focus_requested: bool,
    /// The row selected, counting hits only.
    pub(crate) selected: usize,
    pub(crate) scroll_to_selected: bool,
    /// The last results and what they were searched for.
    pub(crate) results: FolderSearchResults,
    pub(crate) results_key: Option<FolderSearchKey>,
    /// When the query or options last changed: the search waits for typing
    /// to pause.
    pub(crate) edited_at: Option<Instant>,
    pending: Option<PendingFolderSearch>,
}

impl FolderSearchState {
    /// Whether a search is running.
    pub(crate) fn searching(&self) -> bool {
        self.pending.is_some()
    }

    /// Take a finished search's results, and start a new search when `key`
    /// differs from what the results and the running search are for, once
    /// typing has paused. A running search for another key is cancelled.
    /// Returns how long to wait before calling again, if anything is left
    /// to do.
    pub(crate) fn update(
        &mut self,
        key: FolderSearchKey,
        paths: impl FnOnce() -> Vec<PathBuf>,
        now: Instant,
    ) -> Option<Duration> {
        if let Some(pending) = &self.pending {
            match pending.receiver.try_recv() {
                Ok(Some(results)) => {
                    self.results_key = Some(pending.key.clone());
                    self.results = results;
                    self.selected = self
                        .selected
                        .min(self.results.row_count().saturating_sub(1));
                    self.pending = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.results_key.as_ref() == Some(&key) {
            if let Some(pending) = self.pending.take() {
                pending.cancel.store(true, Ordering::Relaxed);
            }
            return None;
        }
        if let Some(pending) = &self.pending {
            if pending.key == key {
                return Some(Duration::from_millis(50));
            }
            pending.cancel.store(true, Ordering::Relaxed);
            self.pending = None;
        }
        if let Some(edited) = self.edited_at {
            let waited = now.saturating_duration_since(edited);
            if waited < FOLDER_SEARCH_DEBOUNCE {
                return Some(FOLDER_SEARCH_DEBOUNCE - waited);
            }
        }
        if key.query.is_empty() {
            self.results = FolderSearchResults::default();
            self.results_key = Some(key);
            self.selected = 0;
            return None;
        }
        let paths = paths();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let thread_key = key.clone();
        let thread_cancel = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("folder-search".to_owned())
            .spawn(move || {
                let results = search_files(
                    &paths,
                    thread_key.root.as_deref(),
                    &thread_key.query,
                    thread_key.options,
                    &thread_cancel,
                );
                let _ = tx.send(results);
            });
        match spawned {
            Ok(_) => {
                self.selected = 0;
                self.pending = Some(PendingFolderSearch {
                    key,
                    cancel,
                    receiver: rx,
                });
                Some(Duration::from_millis(50))
            }
            Err(error) => {
                log::error!("Unable to start the folder search: {error}");
                self.results = FolderSearchResults::default();
                self.results_key = Some(key);
                None
            }
        }
    }

    /// The selected hit: its file and occurrence.
    pub(crate) fn selected_hit(&self) -> Option<(PathBuf, usize)> {
        let (file, hit) = self.results.rows().nth(self.selected)?;
        let file = &self.results.files[file];
        Some((file.path.clone(), file.hits[hit].occurrence))
    }

    /// Move the selection by `delta` rows, within the listed hits.
    pub(crate) fn move_selection(&mut self, delta: i32) {
        let rows = self.results.row_count();
        if rows == 0 {
            return;
        }
        let selected = self.selected as i64 + i64::from(delta);
        self.selected = selected.clamp(0, rows as i64 - 1) as usize;
        self.scroll_to_selected = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> (PathBuf, Vec<PathBuf>) {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-folder-search-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let mut paths = Vec::new();
        for (rel, text) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            paths.push(path);
        }
        (root, paths)
    }

    fn run(
        paths: &[PathBuf],
        root: &Path,
        query: &str,
        options: SearchOptions,
    ) -> FolderSearchResults {
        search_files(paths, Some(root), query, options, &AtomicBool::new(false)).unwrap()
    }

    #[test]
    fn hits_are_grouped_by_file_with_lines_and_excerpts() {
        let (root, paths) = folder(
            "group",
            &[
                (
                    "a.md",
                    "# A\n\nThe needle is here.\nNo match.\nAnother needle.\n",
                ),
                ("notes/b.md", "Nothing to see.\n"),
                ("notes/c.md", "needle at the start\n"),
            ],
        );
        let results = run(&paths, &root, "needle", SearchOptions::default());
        assert_eq!(results.total, 3);
        assert_eq!(results.files.len(), 2, "b.md has no match");
        let a = &results.files[0];
        assert_eq!(a.shown, "a.md");
        assert_eq!(a.hits.len(), 2);
        assert_eq!(a.hits[0].line_number, 3);
        assert_eq!(a.hits[0].excerpt, "The needle is here.");
        assert_eq!(&a.hits[0].excerpt[a.hits[0].mark.clone()], "needle");
        assert_eq!(a.hits[1].line_number, 5);
        assert_eq!(
            results.files[1].shown,
            Path::new("notes").join("c.md").to_string_lossy()
        );
        assert_eq!(results.row_count(), 3);
    }

    #[test]
    fn a_hit_keeps_its_occurrence_among_the_finds_bars_matches() {
        // The find bar skips link URLs and hidden <details> tags; the folder
        // search counts the same way, so occurrence 1 is the second visible
        // "cat", whatever comes between.
        let text =
            "cat [x](cat.md) <details>\n<summary>cat</summary>\n\nbody cat\n\n</details>\n\ncat\n";
        let (root, paths) = folder("occurrence", &[("a.md", text)]);
        let results = run(&paths, &root, "cat", SearchOptions::default());
        let hidden = hidden_spans(text);
        let expected = find_matches_with(text, "cat", SearchOptions::default(), &hidden);
        let hits = &results.files[0].hits;
        assert_eq!(hits.len(), expected.len());
        for (i, hit) in hits.iter().enumerate() {
            assert_eq!(hit.occurrence, i);
            assert_eq!(hit.line_number, expected[i].line_number);
        }
        let url = text.find("(cat.md)").unwrap() + 1;
        assert!(
            !expected.iter().any(|m| m.byte_start == url),
            "the link URL is not a match"
        );
        assert!(!hits.is_empty());
    }

    #[test]
    fn text_a_details_tag_hides_is_no_hit() {
        // The find bar skips the tags of a <details> region; so must the
        // folder search, or its occurrence 0 would be a match the find bar
        // never lists.
        let text = "<details>\n<summary>Open</summary>\n\nA summary of the body.\n\n</details>\n";
        let (root, paths) = folder("details", &[("a.md", text)]);
        let results = run(&paths, &root, "summary", SearchOptions::default());
        assert_eq!(results.total, 1, "only the body's word, not the tags");
        assert_eq!(results.files[0].hits[0].excerpt, "A summary of the body.");
    }

    #[test]
    fn the_find_bars_options_apply() {
        let (root, paths) = folder("options", &[("a.md", "Rust rust RUST rusty\nE42 e7\n")]);
        let plain = run(&paths, &root, "rust", SearchOptions::default());
        assert_eq!(plain.total, 4);
        let case = SearchOptions {
            case_sensitive: true,
            ..SearchOptions::default()
        };
        assert_eq!(run(&paths, &root, "rust", case).total, 2, "rust and rusty");
        let word = SearchOptions {
            whole_word: true,
            ..SearchOptions::default()
        };
        assert_eq!(run(&paths, &root, "rust", word).total, 3);
        let regex = SearchOptions {
            regex: true,
            ..SearchOptions::default()
        };
        assert_eq!(run(&paths, &root, r"e\d+", regex).total, 2);
        let broken = run(&paths, &root, "(e", regex);
        assert!(broken.pattern_error.is_some());
        assert_eq!(broken.total, 0);
    }

    #[test]
    fn hits_are_capped_per_file_and_overall() {
        let many = "x\n".repeat(FOLDER_SEARCH_MAX_FILE_HITS + 20);
        let files: Vec<(String, String)> = (0..12)
            .map(|i| (format!("f{i:02}.md"), many.clone()))
            .collect();
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (root, paths) = folder("caps", &borrowed);
        let results = run(&paths, &root, "x", SearchOptions::default());
        let first = &results.files[0];
        assert_eq!(first.total, FOLDER_SEARCH_MAX_FILE_HITS + 20);
        assert_eq!(first.hits.len(), FOLDER_SEARCH_MAX_FILE_HITS);
        assert_eq!(results.row_count(), FOLDER_SEARCH_MAX_HITS);
        assert!(results.truncated);
        assert_eq!(
            results.files.len(),
            FOLDER_SEARCH_MAX_HITS / FOLDER_SEARCH_MAX_FILE_HITS
        );
    }

    #[test]
    fn a_file_over_the_size_cap_is_skipped() {
        let big = "needle ".repeat((HEADING_SCAN_MAX_BYTES as usize) / 7 + 10);
        let (root, paths) = folder(
            "size",
            &[("big.md", big.as_str()), ("small.md", "needle\n")],
        );
        let results = run(&paths, &root, "needle", SearchOptions::default());
        assert_eq!(results.skipped_large, 1);
        assert_eq!(results.files.len(), 1);
        assert_eq!(results.files[0].shown, "small.md");
    }

    #[test]
    fn a_cancelled_search_returns_nothing() {
        let (root, paths) = folder("cancel", &[("a.md", "needle\n")]);
        let cancel = AtomicBool::new(true);
        assert_eq!(
            search_files(
                &paths,
                Some(&root),
                "needle",
                SearchOptions::default(),
                &cancel
            ),
            None
        );
    }

    #[test]
    fn an_excerpt_is_cut_around_the_match_on_character_boundaries() {
        let line = format!("{}needle{}", "é".repeat(100), "ü".repeat(100));
        let start = line.find("needle").unwrap();
        let (text, mark) = excerpt(&line, start, start + 6);
        assert_eq!(&text[mark.clone()], "needle");
        assert!(text.starts_with('…') && text.ends_with('…'));
        assert_eq!(text.chars().filter(|&c| c == 'é').count(), EXCERPT_CONTEXT);
        assert_eq!(text.chars().filter(|&c| c == 'ü').count(), EXCERPT_CONTEXT);
    }

    #[test]
    fn a_new_query_cancels_the_running_search_and_typing_is_debounced() {
        let (root, paths) = folder("state", &[("a.md", "needle haystack\n")]);
        let mut state = FolderSearchState::default();
        let key = |query: &str| FolderSearchKey {
            query: query.to_owned(),
            options: SearchOptions::default(),
            root: Some(root.clone()),
            tree_version: 1,
        };
        let t0 = Instant::now();
        state.edited_at = Some(t0);
        // Typing just now: nothing starts yet.
        let wait = state.update(key("needle"), || paths.clone(), t0);
        assert!(wait.is_some() && !state.searching());
        // Typing paused: the search starts.
        let later = t0 + FOLDER_SEARCH_DEBOUNCE;
        state.update(key("needle"), || paths.clone(), later);
        assert!(state.searching());
        let first_cancel = state.pending.as_ref().unwrap().cancel.clone();
        // The query changes: the running search is cancelled.
        state.edited_at = Some(later);
        state.update(key("hay"), || paths.clone(), later);
        assert!(first_cancel.load(Ordering::Relaxed));
        // Its results land for the new query once it runs.
        let mut tries = 0;
        while state.results_key.as_ref().map(|k| k.query.as_str()) != Some("hay") && tries < 200 {
            state.update(key("hay"), || paths.clone(), later + FOLDER_SEARCH_DEBOUNCE);
            std::thread::sleep(Duration::from_millis(5));
            tries += 1;
        }
        assert_eq!(state.results.total, 1);
        assert_eq!(state.selected_hit(), Some((paths[0].clone(), 0)));
    }
}
