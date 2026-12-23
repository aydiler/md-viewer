//! Comments on a document, to hand to an AI agent (devlog 245).
//!
//! The reader selects text and writes what should be different. The comments
//! never go into the file: they are kept beside it, and "Copy for AI" puts all
//! of them on the clipboard as one request. When the agent has changed the
//! file, a comment whose text it changed is marked, and the change itself is
//! in the review (devlog 244).

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    char_index_to_byte,
    egui::{self, text_selection::LabelSelectionState, Key},
    icons::{self, Icon},
    link_preview::plain_text,
    reload_diff::TextChange,
    theme, MarkdownApp, Tab, ViewMode,
};

/// Documents whose comments are kept.
const DOCUMENTS_CAP: usize = 200;
/// Bytes of a commented text kept to find it again.
const ANCHOR_BYTES: usize = 400;
/// Characters of a commented text in the request to the agent.
const QUOTE_CHARS: usize = 200;
/// Source words a selection may pass over between two of its own: a link's
/// address is not in what the reader sees.
const HIDDEN_WORDS: usize = 24;
/// How long typing has to pause before the comments follow the text.
const EDIT_PAUSE: f64 = 0.3;
/// How long the button says that the request was copied.
const COPIED_SECONDS: f64 = 2.5;
const BOX_WIDTH: f32 = 320.0;
/// About how tall the box is.
const BOX_HEIGHT: f32 = 130.0;

/// A place in a document: its bytes, and their text to find it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Place {
    range: Range<usize>,
    text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Comment {
    /// `None`: about the whole document.
    place: Option<Place>,
    note: String,
    /// It was in a request copied for the agent.
    copied: bool,
    /// Its text changed since.
    changed: bool,
    /// The first and last line of its place, for display.
    #[serde(skip)]
    lines: (usize, usize),
    /// Its text without Markdown's signs, for display.
    #[serde(skip)]
    shown: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct CommentEntry {
    path: PathBuf,
    comments: Vec<Comment>,
}

/// A comment being written.
struct Draft {
    path: PathBuf,
    place: Option<Place>,
    note: String,
    /// The comment it replaces.
    edits: Option<usize>,
    at: egui::Pos2,
    /// The document's size when `at` was set.
    pane: egui::Vec2,
    focused: bool,
}

/// Selected text a comment can be put on.
struct Picked {
    path: PathBuf,
    range: Range<usize>,
    at: egui::Pos2,
    scroll: f32,
    /// The size of the pane it was selected in: in another one the text is
    /// elsewhere.
    pane: egui::Vec2,
}

#[derive(Default)]
pub(crate) struct Comments {
    /// Most recently used first.
    entries: Vec<CommentEntry>,
    /// The list is shown.
    pub(crate) open: bool,
    draft: Option<Draft>,
    picked: Option<Picked>,
    /// Where in the preview's content the last press and release were.
    pressed: Option<f32>,
    released: Option<(f32, egui::Pos2)>,
    /// The text the active document's places are for.
    known: Option<(PathBuf, String)>,
    removed: Option<CommentEntry>,
    copied_at: Option<f64>,
}

#[derive(Clone, Copy)]
enum Action {
    Go(usize),
    Edit(usize),
    Delete(usize),
    Clear,
    ClearChanged,
    PutBack,
    Copy,
    /// Write one on the whole document.
    Whole,
    Close,
}

/// Keeps the text egui reports once a selection is finished.
#[derive(Default)]
pub(crate) struct SettledSelection {
    text: Option<String>,
}

impl egui::Plugin for SettledSelection {
    fn debug_name(&self) -> &'static str {
        "SettledSelection"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        for command in &output.platform_output.commands {
            if let egui::OutputCommand::TextSelectionSettled(text) = command {
                self.text = Some(text.clone());
            }
        }
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `range` without the blanks at its ends.
fn trimmed(content: &str, range: Range<usize>) -> Range<usize> {
    let text = &content[range.clone()];
    let start = range.start + (text.len() - text.trim_start().len());
    start..(start + text.trim().len())
}

impl Place {
    fn new(content: &str, range: Range<usize>) -> Self {
        let (start, end) = (
            floor_boundary(content, range.start),
            floor_boundary(content, range.end.max(range.start)),
        );
        let mut range = trimmed(content, start..end);
        if range.is_empty() {
            // Its own text is gone: the line there now.
            range = trimmed(content, line_around(content, start));
        }
        let cut = floor_boundary(content, range.end.min(range.start + ANCHOR_BYTES));
        Self {
            text: content[range.start..cut].to_owned(),
            range,
        }
    }

    /// Its text in one line, without Markdown's signs.
    fn shown(&self) -> String {
        let plain = plain_text(&self.text, None).replace("**", "");
        let plain = Some(plain).filter(|plain| !plain.trim().is_empty());
        one_line(plain.as_ref().unwrap_or(&self.text), 160)
    }

    /// Follow a change from `old` to `content`. `sent`: the agent has the
    /// comment, so a change here is its answer, and what was commented on
    /// stays readable. Before that, the comment goes on to the text its own
    /// became, if there is one. Returns whether the comment is dealt with.
    fn follow(&mut self, change: &TextChange, old: &str, content: &str, sent: bool) -> bool {
        let mut watched = self.range.clone();
        if sent {
            // Its answer may stand beside the words commented on.
            watched = line_around(old, watched.start).start
                ..line_around(old, watched.end.saturating_sub(1).max(watched.start)).end;
        }
        if !change.changed(watched) {
            *self = Self::new(content, change.map_range(self.range.clone()));
            return false;
        }
        let became = |at: usize| became(change, old, content, at);
        let Some(first) = became(self.range.start).filter(|_| !sent) else {
            self.follow_done(change, content);
            return true;
        };
        let last = became(self.range.end.saturating_sub(1)).unwrap_or(first.clone());
        let mut range = first.start..last.end.max(first.end);
        if let Some(at) = content[range.clone()].find(&self.text) {
            let start = range.start + at;
            range = start..start + self.text.len();
        }
        *self = Self::new(content, range);
        false
    }

    /// Follow a change with the old text kept: it was dealt with before.
    fn follow_done(&mut self, change: &TextChange, content: &str) {
        let range = change.map_range(self.range.clone());
        self.range = floor_boundary(content, range.start)..floor_boundary(content, range.end);
    }

    /// Find it in a text that may have changed unseen: where it was, else
    /// the nearest place with its text. Returns whether it is still there.
    fn relocate(&mut self, content: &str) -> bool {
        let length = self.range.len();
        let start = floor_boundary(content, self.range.start);
        let found = if !self.text.is_empty() && content[start..].starts_with(&self.text) {
            Some(start)
        } else if self.text.is_empty() {
            None
        } else {
            content
                .match_indices(&self.text)
                .map(|(at, _)| at)
                .min_by_key(|at| at.abs_diff(start))
        };
        let at = found.unwrap_or(start);
        self.range = at..floor_boundary(content, at + length);
        found.is_some()
    }
}

/// `range` with the words it starts and ends in whole.
fn whole_words(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].trim_end_matches(char::is_alphanumeric);
    let rest = &text[range.end..];
    let end = rest.trim_start_matches(char::is_alphanumeric);
    start.len()..text.len() - end.len()
}

/// The line around `at`, without its line break.
fn line_around(text: &str, at: usize) -> Range<usize> {
    let at = floor_boundary(text, at);
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let end = text[at..].find('\n').map_or(text.len(), |found| at + found);
    start..end
}

/// The line of `content` that the line of `old` around `at` became: the same
/// line, or the one in what replaced it that shares most of its words, and
/// at least half.
fn became(change: &TextChange, old: &str, content: &str, at: usize) -> Option<Range<usize>> {
    let replaced = change.replaced();
    let Some((_, new)) = replaced.iter().find(|(old, _)| old.contains(&at)) else {
        return Some(line_around(content, change.map(at).offset));
    };
    let line = &old[line_around(old, at)];
    let own: Vec<&str> = words(line).into_iter().map(|word| &line[word]).collect();
    let mut start = new.start;
    let mut best: Option<(usize, Range<usize>)> = None;
    for text in content[new.clone()].split_inclusive('\n') {
        let there: HashSet<&str> = words(text).into_iter().map(|word| &text[word]).collect();
        let shared = own.iter().filter(|word| there.contains(*word)).count();
        let enough = shared > 0 && 2 * shared >= own.len().max(there.len());
        if enough && best.as_ref().is_none_or(|(most, _)| shared > *most) {
            best = Some((shared, trimmed(content, start..start + text.len())));
        }
        start += text.len();
    }
    best.map(|(_, line)| line)
}

/// The runs of letters and digits in `text`.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
        let end = at + c.len_utf8();
        match words.last_mut() {
            Some(word) if word.end == at => word.end = end,
            _ => words.push(at..end),
        }
    }
    words
}

/// Where the shown text `quote` stands in the Markdown `source`, which has
/// signs and addresses between its words. A selection may start and end
/// inside a word.
fn find_quote(source: &str, quote: &str) -> Option<Range<usize>> {
    let wanted: Vec<&str> = words(quote).into_iter().map(|word| &quote[word]).collect();
    let (first, rest) = wanted.split_first()?;
    let there = words(source);
    if rest.is_empty() {
        return there.iter().find_map(|word| {
            let at = word.start + source[word.clone()].find(first)?;
            Some(at..at + first.len())
        });
    }
    (0..there.len())
        .filter(|&at| source[there[at].clone()].ends_with(first))
        .find_map(|from| {
            let mut at = from;
            for (index, word) in rest.iter().enumerate() {
                let last = index + 1 == rest.len();
                let until = there.len().min(at + 2 + HIDDEN_WORDS);
                at = (at + 1..until).find(|&next| {
                    let text = &source[there[next].clone()];
                    text == *word || last && text.starts_with(word)
                })?;
            }
            let start = there[from].end - first.len();
            Some(start..there[at].start + rest.last()?.len())
        })
}

/// `text` in one line of at most `most` characters.
fn one_line(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}

fn line_label((first, last): (usize, usize)) -> String {
    if first == last {
        format!("Line {first}")
    } else {
        format!("Lines {first}–{last}")
    }
}

/// The first and last line of `range`, counted from 1.
fn lines_of(content: &str, range: &Range<usize>) -> (usize, usize) {
    let breaks = |text: &str| text.bytes().filter(|&byte| byte == b'\n').count();
    let first = 1 + breaks(&content[..range.start]);
    (first, first + breaks(content[range.clone()].trim_end()))
}

impl Comment {
    /// Bring what the list shows up to date.
    fn show(&mut self, content: &str) {
        if let Some(place) = &self.place {
            self.lines = lines_of(content, &place.range);
            self.shown = place.shown();
        }
    }

    fn about(&self) -> String {
        match &self.place {
            None => "Whole document".to_owned(),
            Some(_) => line_label(self.lines),
        }
    }

    fn quote(&self, most: usize) -> Option<String> {
        self.place.as_ref().map(|place| one_line(&place.text, most))
    }
}

/// The request for the agent: every comment whose text is still as it was.
fn request(comments: &[Comment], document: &str) -> String {
    let mut text =
        format!("Here are my comments on {document}. Please change the text accordingly.\n");
    let open = comments.iter().filter(|comment| !comment.changed);
    for (index, comment) in open.enumerate() {
        text.push_str(&format!("\n{}. {}", index + 1, comment.about()));
        if let Some(quote) = comment.quote(QUOTE_CHARS) {
            text.push_str(&format!(": \"{quote}\""));
        }
        text.push('\n');
        for line in comment.note.lines() {
            text.push_str(&format!("   {line}\n"));
        }
    }
    text
}

impl Comments {
    pub(crate) fn from_saved(
        mut entries: Vec<CommentEntry>,
        exists: impl Fn(&Path) -> bool,
    ) -> Self {
        entries.retain(|entry| !entry.comments.is_empty() && exists(&entry.path));
        entries.truncate(DOCUMENTS_CAP);
        Self {
            entries,
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self) -> Vec<CommentEntry> {
        self.entries.clone()
    }

    fn get(&self, path: &Path) -> &[Comment] {
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .map_or(&[], |entry| &entry.comments)
    }

    fn get_mut(&mut self, path: &Path) -> Option<&mut Vec<Comment>> {
        let entry = self.entries.iter_mut().find(|entry| entry.path == path)?;
        Some(&mut entry.comments)
    }

    /// Put `comments` in place of `path`'s, in the order of their places.
    fn set(&mut self, path: &Path, mut comments: Vec<Comment>) {
        self.entries.retain(|entry| entry.path != path);
        if comments.is_empty() {
            return;
        }
        comments.sort_by_key(|comment| comment.place.as_ref().map(|place| place.range.start));
        self.entries.insert(
            0,
            CommentEntry {
                path: path.to_owned(),
                comments,
            },
        );
        self.entries.truncate(DOCUMENTS_CAP);
    }

    /// How many of `path`'s comments wait to be dealt with.
    pub(crate) fn waiting(&self, path: &Path) -> usize {
        let comments = self.get(path).iter();
        comments.filter(|comment| !comment.changed).count()
    }

    pub(crate) fn writing(&self, path: &Path) -> bool {
        self.draft.as_ref().is_some_and(|draft| draft.path == path)
    }

    /// The Comment button or the box to write in is over `path`'s text.
    pub(crate) fn busy(&self, path: &Path) -> bool {
        self.writing(path)
            || self
                .picked
                .as_ref()
                .is_some_and(|picked| picked.path == path)
    }

    pub(crate) fn stop_writing(&mut self) {
        self.draft = None;
    }

    /// Bring the places of `path`'s comments to its text now.
    fn settle(&mut self, path: &Path, content: &str) {
        if self.get(path).is_empty() && !self.writing(path) {
            self.known = None;
            return;
        }
        let known = self.known.take().filter(|(known, _)| known == path);
        if known.as_ref().is_some_and(|(_, text)| text == content) {
            self.known = known;
            return;
        }
        let change = known.map(|(_, text)| (TextChange::new(&text, content), text));
        let follow = |place: &mut Place, sent: bool| match &change {
            Some((change, old)) => place.follow(change, old, content, sent),
            None => !place.relocate(content),
        };
        if let Some(place) = self
            .draft
            .as_mut()
            .filter(|draft| draft.path == path)
            .and_then(|draft| draft.place.as_mut())
        {
            follow(place, false);
        }
        for comment in self.get_mut(path).into_iter().flatten() {
            match &mut comment.place {
                Some(place) => {
                    match &change {
                        Some((change, _)) if comment.changed => place.follow_done(change, content),
                        _ => comment.changed |= follow(place, comment.copied),
                    }
                    comment.show(content);
                }
                None => comment.changed |= comment.copied && change.is_some(),
            }
        }
        self.known = Some((path.to_owned(), content.to_owned()));
    }

    /// Before a preview pass: follow the text, and mark the comments in it.
    pub(crate) fn mark(&mut self, tab: &mut Tab, now: f64) {
        // The draft of an open block is no edit yet, and the preview shows
        // the text from before.
        if tab.edits_block() || now - tab.words_edited_at < EDIT_PAUSE {
            return;
        }
        self.settle(&tab.path, &tab.content);
        let marks: Vec<_> = self
            .get(&tab.path)
            .iter()
            .filter(|comment| !comment.changed)
            .filter_map(|comment| comment.place.as_ref())
            .chain(
                self.draft
                    .iter()
                    .filter(|draft| draft.path == tab.path)
                    .filter_map(|draft| draft.place.as_ref()),
            )
            .map(|place| place.range.clone())
            .collect();
        tab.cache.set_note_marks(marks);
    }

    /// After a preview pass in `pane`: see which text the reader selects.
    pub(crate) fn watch_selection(&mut self, ui: &egui::Ui, tab: &Tab, pane: egui::Rect) {
        let ctx = ui.ctx();
        let (pressed, released, pointer) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        let content_y =
            |at: egui::Pos2| at.y.clamp(pane.top(), pane.bottom()) - pane.top() + tab.scroll_offset;
        let settled = ctx
            .with_plugin(|settled: &mut SettledSelection| settled.text.take())
            .flatten();
        if pressed {
            self.released = None;
            self.pressed = pointer
                .filter(|at| pane.contains(*at) && ctx.layer_id_at(*at) == Some(ui.layer_id()))
                .map(content_y);
        }
        if let (true, Some(at)) = (released, pointer) {
            self.released = Some((content_y(at), at));
            // egui reports the selection at the end of this frame.
            ctx.request_repaint();
        }
        let (Some(quote), Some(pressed), Some((released, at))) =
            (settled, self.pressed, self.released)
        else {
            return;
        };
        if tab.edits_block() || tab.split_preview.is_some() || quote.trim().is_empty() {
            return;
        }
        let ys = pressed.min(released)..pressed.max(released) + 1.0;
        let content = &tab.content;
        let span = |blocks: &[egui_commonmark_extended::MeasuredBlock]| {
            let (first, last) = (blocks.first()?, blocks.last()?);
            Some(first.source.start..floor_boundary(content, last.source.end))
        };
        let blocks = span(&tab.cache.measured_blocks(tab.id, ys.clone()));
        let rows = span(&tab.cache.measured_units(tab.id, ys));
        let range = [rows, blocks.clone()]
            .into_iter()
            .flatten()
            .find_map(|span| {
                let found = find_quote(&content[span.clone()], &quote)?;
                Some(span.start + found.start..span.start + found.end)
            })
            .or(blocks);
        self.picked = range.map(|range| Picked {
            path: tab.path.clone(),
            range: whole_words(content, range),
            at,
            scroll: tab.scroll_offset,
            pane: ui.ctx().content_rect().size(),
        });
        ctx.request_repaint();
    }

    fn start(&mut self, tab: &Tab, range: Option<Range<usize>>, at: egui::Pos2) {
        self.settle(&tab.path, &tab.content);
        self.picked = None;
        self.draft = Some(Draft {
            path: tab.path.clone(),
            place: range.map(|range| Place::new(&tab.content, range)),
            note: String::new(),
            edits: None,
            at,
            pane: egui::Vec2::ZERO,
            focused: false,
        });
        self.known = Some((tab.path.clone(), tab.content.clone()));
    }

    /// Put the comment being written on the list.
    fn finish(&mut self, content: &str) {
        let Some(draft) = self.draft.take() else {
            return;
        };
        let note = draft.note.trim().to_owned();
        if note.is_empty() {
            return;
        }
        let mut comments = self.get(&draft.path).to_vec();
        if let Some(comment) = draft.edits.and_then(|index| comments.get_mut(index)) {
            comment.note = note;
            (comment.copied, comment.changed) = (false, false);
            if let Some(place) = &mut comment.place {
                *place = Place::new(content, place.range.clone());
            }
            comment.show(content);
        } else {
            let mut comment = Comment {
                lines: (0, 0),
                shown: String::new(),
                place: draft.place,
                note,
                copied: false,
                changed: false,
            };
            comment.show(content);
            comments.push(comment);
        }
        self.set(&draft.path, comments);
        self.open = true;
        self.removed = None;
    }
}

/// The interface's letters, not the document's.
fn small_text(ui: &mut egui::Ui) {
    let size = egui::TextStyle::Button.resolve(ui.style()).size + 1.0;
    if let Some(font) = ui.style_mut().text_styles.get_mut(&egui::TextStyle::Body) {
        font.size = size;
    }
}

impl MarkdownApp {
    /// Ctrl+M: comment on the selected text, else on the document.
    pub(crate) fn add_comment(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let center = self.document_rect.center_top() + egui::vec2(-BOX_WIDTH / 2.0, 60.0);
        let picked = self
            .comments
            .picked
            .take()
            .filter(|picked| picked.path == tab.path)
            .map(|picked| (picked.range, picked.at));
        let picked = picked.or_else(|| {
            // Text selected in the editor, or in the block being edited.
            let (id, base) = tab.editor_with_keyboard(ctx)?;
            let range = egui::TextEdit::load_state(ctx, id)?.cursor.char_range()?;
            let range = range.as_sorted_char_range();
            let text = &tab.content[base..];
            let (start, end) = (
                base + char_index_to_byte(text, range.start.into()),
                base + char_index_to_byte(text, range.end.into()),
            );
            (start < end).then_some((start..end, center))
        });
        tab.close_block();
        let (range, at) = picked.map_or((None, center), |(range, at)| (Some(range), at));
        self.comments.start(tab, range, at + egui::vec2(0.0, 14.0));
        ctx.request_repaint();
    }

    pub(crate) fn toggle_comments(&mut self, ctx: &egui::Context) {
        self.comments.open = !self.comments.open;
        self.comments.removed = None;
        if self.comments.open {
            // One panel under the document at a time.
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                if tab.reviews.open {
                    tab.toggle_review();
                }
            }
        }
        ctx.request_repaint();
    }

    /// The Comment button at a selection, and the box a comment is written
    /// in: over the document, after it was drawn.
    pub(crate) fn render_comment_box(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let pane = self.document_rect.shrink(8.0);
        let writing = self.comments.writing(&tab.path);
        if let Some(picked) = &self.comments.picked {
            // Above the pointer: a link's tooltip opens below it.
            let at = picked.at + egui::vec2(8.0, picked.scroll - tab.scroll_offset - 14.0);
            let mut clicked = false;
            let mut wanted = picked.path == tab.path && tab.shows_preview() && !writing;
            let same_pane = picked.pane == ctx.content_rect().size();
            if wanted && same_pane && pane.contains(at) {
                egui::Area::new(egui::Id::unique("comment button"))
                    .order(egui::Order::Middle)
                    .fixed_pos(at)
                    .pivot(egui::Align2::LEFT_BOTTOM)
                    .constrain_to(pane)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .inner_margin(3.0)
                            .show(ui, |ui| {
                                clicked = ui
                                    .button("Comment")
                                    .on_hover_text("Write a comment for your AI (Ctrl+M)")
                                    .clicked();
                            });
                    });
            }
            // A press on the button ends the selection before its click.
            wanted &= ctx.input(|i| i.pointer.any_down())
                || ctx
                    .with_plugin(|state: &mut LabelSelectionState| state.has_selection())
                    .unwrap_or(false);
            if clicked {
                self.add_comment(ctx);
            } else if !wanted {
                self.comments.picked = None;
            }
            return;
        }
        if !writing {
            return;
        }
        let content = &tab.content;
        let Some(draft) = self.comments.draft.as_mut() else {
            return;
        };
        let size = ctx.content_rect().size();
        if draft.pane != size {
            // The text moved with the window: go to it again.
            let row = draft
                .place
                .as_ref()
                .filter(|_| draft.pane != egui::Vec2::ZERO);
            let last = row.map(|place| place.range.end.saturating_sub(1));
            if let Some(top) = last.and_then(|at| tab.cache.measured_unit_top(tab.id, at)) {
                let y = self.document_rect.top() + top - tab.scroll_offset;
                // Over the text where there is no room below it.
                let below = y + 34.0;
                let y = if below + BOX_HEIGHT > pane.bottom() {
                    y - BOX_HEIGHT - 6.0
                } else {
                    below
                };
                draft.at = egui::pos2(pane.left() + 24.0, y);
            }
            draft.pane = size;
        }
        let (mut add, mut cancel) = (false, false);
        egui::Area::new(egui::Id::unique("comment box"))
            .order(egui::Order::Middle)
            .fixed_pos(draft.at)
            .constrain_to(pane)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(BOX_WIDTH.min(pane.width() - 26.0));
                        small_text(ui);
                        let about = match &draft.place {
                            Some(place) => format!("“{}”", place.shown()),
                            None => "About the whole document".to_owned(),
                        };
                        ui.add(egui::Label::new(egui::RichText::new(about).weak()).truncate());
                        ui.add_space(4.0);
                        let newline =
                            egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter);
                        let field = egui::TextEdit::multiline(&mut draft.note)
                            .id(egui::Id::unique("comment text"))
                            .hint_text("What should be different?")
                            .return_key(newline)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY);
                        let field = crate::outlined_field(ui, field);
                        field.clone().accessible_name("Comment");
                        if !draft.focused {
                            field.request_focus();
                            draft.focused = true;
                        }
                        let entered = |i: &egui::InputState| {
                            crate::key_presses(&i.events)
                                .iter()
                                .any(|(key, m)| *key == Key::Enter && !m.shift)
                        };
                        add = field.has_focus() && ui.input(entered);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let name = if draft.edits.is_some() {
                                "Save Comment"
                            } else {
                                "Add Comment"
                            };
                            let ready = !draft.note.trim().is_empty();
                            let button = ui.add_enabled(ready, crate::main_button(ui, name));
                            add |= button
                                .on_hover_text("Enter; Shift+Enter starts a new line")
                                .clicked();
                            cancel = ui.button("Cancel").on_hover_text("Esc").clicked();
                        });
                    });
            });
        add &= !draft.note.trim().is_empty();
        if cancel {
            self.comments.stop_writing();
        } else if add {
            self.comments.finish(content);
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                if tab.reviews.open {
                    tab.toggle_review();
                }
            }
        }
        if add || cancel {
            ctx.with_plugin(|state: &mut LabelSelectionState| state.clear_selection());
            ctx.request_repaint();
        }
    }

    /// The list of comments under the document.
    pub(crate) fn render_comments(&mut self, ui: &mut egui::Ui) {
        if !self.comments.open {
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let comments = self.comments.get(&tab.path);
        let height = ui.available_height();
        let fill = theme::side_fill(ui.visuals());
        let panel = if comments.is_empty() {
            egui::Panel::bottom("no comments")
                .resizable(false)
                .exact_size(40.0)
        } else {
            let most = (height * 0.65).max(91.0);
            egui::Panel::bottom("comments")
                .resizable(true)
                .default_size((height * 0.34).clamp(150.0_f32.min(most), 260.0))
                .size_range(90.0..=most)
        };
        let removed = self
            .comments
            .removed
            .as_ref()
            .filter(|removed| removed.path == tab.path)
            .map(|removed| removed.comments.len().saturating_sub(comments.len()));
        let now = ui.input(|i| i.time);
        let copied = self
            .comments
            .copied_at
            .is_some_and(|at| (0.0..COPIED_SECONDS).contains(&(now - at)));
        let unsaved = tab.has_unsaved_edits();
        let panel = panel
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(14, 2)),
            )
            .show(ui, |ui| show_list(ui, comments, removed, copied, unsaved));
        crate::paint_panel_edge(ui, "comments", panel.response.rect);
        if let Some(action) = panel.inner {
            self.comment_action(action, ui.ctx());
        }
    }

    fn comment_action(&mut self, action: Action, ctx: &egui::Context) {
        ctx.request_repaint();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        tab.close_block();
        let path = tab.path.clone();
        self.comments.settle(&path, &tab.content);
        let mut comments = self.comments.get(&path).to_vec();
        let before = CommentEntry {
            path: path.clone(),
            comments: comments.clone(),
        };
        match action {
            Action::Close => self.comments.open = false,
            Action::Whole => {
                self.comments.picked = None;
                self.add_comment(ctx);
            }
            Action::Go(index) | Action::Edit(index) => {
                let Some(comment) = comments.get(index) else {
                    return;
                };
                if let Some(place) = &comment.place {
                    if !tab.shows_preview() {
                        tab.set_view_mode(ViewMode::Preview);
                    }
                    tab.jump_to_source(place.range.start);
                }
                if matches!(action, Action::Edit(_)) {
                    let at = self.document_rect.center_top() - egui::vec2(BOX_WIDTH / 2.0, 0.0);
                    self.comments.draft = Some(Draft {
                        path,
                        place: comment.place.clone(),
                        note: comment.note.clone(),
                        edits: Some(index),
                        at: at + egui::vec2(0.0, 90.0),
                        pane: egui::Vec2::ZERO,
                        focused: false,
                    });
                }
            }
            Action::Copy => {
                let document = if tab.is_stdin() {
                    "the text".to_owned()
                } else {
                    format!("`{}`", tab.location())
                };
                ctx.copy_text(request(&comments, &document));
                for comment in comments.iter_mut().filter(|comment| !comment.changed) {
                    comment.copied = true;
                }
                self.comments.set(&path, comments);
                self.comments.copied_at = Some(ctx.input(|i| i.time));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(COPIED_SECONDS));
            }
            Action::PutBack => {
                if let Some(mut removed) = self.comments.removed.take() {
                    // The text may have changed since they were removed.
                    for comment in &mut removed.comments {
                        if let Some(place) = &mut comment.place {
                            comment.changed |= !place.relocate(&tab.content);
                            comment.show(&tab.content);
                        }
                    }
                    self.comments.set(&path, removed.comments);
                }
            }
            Action::Delete(_) | Action::Clear | Action::ClearChanged => {
                match action {
                    Action::Delete(index) if index < comments.len() => {
                        comments.remove(index);
                    }
                    Action::ClearChanged => comments.retain(|comment| !comment.changed),
                    _ => comments.clear(),
                }
                // Its number may be another comment's now.
                self.comments.stop_writing();
                self.comments.set(&path, comments);
                self.comments.removed = Some(before);
            }
        }
    }
}

fn show_list(
    ui: &mut egui::Ui,
    comments: &[Comment],
    removed: Option<usize>,
    copied: bool,
    unsaved: bool,
) -> Option<Action> {
    let mut action = None;
    let changed = comments.iter().filter(|comment| comment.changed).count();
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        let room = ui.available_width() - icons::BUTTON_SIZE - ui.spacing().item_spacing.x;
        let row = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        ui.allocate_ui_with_layout(egui::vec2(room, icons::BUTTON_SIZE), row, |ui| {
            ui.set_min_width(room);
            ui.spacing_mut().item_spacing.x = 6.0;
            match comments.len() {
                0 if removed.is_some() => {}
                0 => {
                    ui.label(if room < 430.0 {
                        "Select text, or"
                    } else {
                        "Select text, then click Comment (Ctrl+M)."
                    });
                }
                count => {
                    // Room for every button in one row.
                    let words = match count {
                        _ if room < 430.0 => count.to_string(),
                        1 => "1 comment".to_owned(),
                        _ => format!("{count} comments"),
                    };
                    ui.strong(words);
                    if changed > 0 {
                        theme::changed_badge(ui, &format!("{changed} changed"));
                    }
                }
            }
            if !comments.is_empty() {
                // With every comment dealt with there is nothing to send.
                if changed < comments.len() {
                    let name = if copied { "Copied ✓" } else { "Copy for AI" };
                    let button = crate::main_button(ui, name).min_size(egui::vec2(92.0, 0.0));
                    let copy = ui.add(button);
                    if copy
                        .on_hover_text("Copy all comments as one message for your AI chat")
                        .clicked()
                    {
                        action = Some(Action::Copy);
                    }
                }
                if changed > 0 && changed < comments.len() {
                    let clear = ui.button("Clear Changed");
                    if clear
                        .on_hover_text("Remove the comments whose text was changed or removed")
                        .clicked()
                    {
                        action = Some(Action::ClearChanged);
                    }
                }
                if ui.button("Clear All").clicked() {
                    action = Some(Action::Clear);
                }
            }
            if let Some(count) = removed {
                ui.weak(format!("{count} removed"));
                if ui.button("Undo").clicked() {
                    action = Some(Action::PutBack);
                }
            }
            // A narrow row has no room for it beside Clear Changed.
            let fits = room >= 430.0 || changed == 0;
            if fits
                && ui
                    .button("Add on Document")
                    .on_hover_text("Comment on the whole document (Ctrl+M with nothing selected)")
                    .clicked()
            {
                action = Some(Action::Whole);
            }
        });
        if icons::button(ui, Icon::Close, "Close comments")
            .on_hover_text("Close (Esc)")
            .clicked()
        {
            action = Some(Action::Close);
        }
    });
    if comments.is_empty() {
        return action;
    }
    let hint = if unsaved {
        "Save first (Ctrl+S): your AI reads the file, not this window."
    } else {
        "Paste them into your AI chat. Comments whose text changes are marked here."
    };
    ui.label(egui::RichText::new(hint).small().weak());
    ui.add_space(4.0);
    small_text(ui);
    // A bar that stays shows that the list goes on.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, comment) in comments.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.push_id(index, |ui| {
                    if let Some(asked) = show_comment(ui, index, comment) {
                        action = Some(asked);
                    }
                });
            }
        });
    action
}

fn show_comment(ui: &mut egui::Ui, index: usize, comment: &Comment) -> Option<Action> {
    let mut action = None;
    let number = index + 1;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if comment.place.is_some() {
            let go = ui.button(comment.about()).on_hover_text("Go to this text");
            if go.clicked() {
                action = Some(Action::Go(index));
            }
        } else {
            ui.label(comment.about());
        }
        if comment.changed {
            theme::changed_badge(ui, "Changed")
                .on_hover_text("This text was changed or removed since your comment");
        }
        let room = (ui.available_width() - 112.0).max(20.0);
        ui.allocate_ui_with_layout(
            egui::vec2(room, ui.available_height()),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(room);
                if comment.place.is_some() {
                    let quote = egui::RichText::new(format!("“{}”", comment.shown)).weak();
                    ui.add(egui::Label::new(quote).truncate());
                }
            },
        );
        for (name, asks) in [
            ("Edit", Action::Edit(index)),
            ("Delete", Action::Delete(index)),
        ] {
            let button = ui.button(name);
            button
                .clone()
                .accessible_name(format!("{name} comment {number}"));
            if button.clicked() {
                action = Some(asks);
            }
        }
    });
    let mut note = egui::text::LayoutJob::simple(
        comment.note.clone(),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
        ui.available_width(),
    );
    // One long note must not push the others out of sight.
    note.wrap.max_rows = 3;
    let galley = ui.painter().layout_job(note);
    let cut = galley.elided;
    let shown = ui.add(egui::Label::new(galley));
    if cut {
        shown.on_hover_text(&comment.note);
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(content: &str, text: &str, note: &str) -> Comment {
        let at = content.find(text).unwrap();
        let place = Place::new(content, at..at + text.len());
        Comment {
            lines: lines_of(content, &place.range),
            shown: String::new(),
            place: Some(place),
            note: note.to_owned(),
            copied: false,
            changed: false,
        }
    }

    #[test]
    fn a_selection_is_found_among_the_signs_of_its_source() {
        let source = "We open the **new shop** on [Monday](https://a.example/b?c=d). Öl, bitte.\n";
        for (quote, found) in [
            ("open the new shop", "open the **new shop"),
            (
                "shop on Monday. Öl",
                "shop** on [Monday](https://a.example/b?c=d). Öl",
            ),
            ("pen the new sh", "pen the **new sh"),
            ("onda", "onda"),
        ] {
            assert_eq!(&source[find_quote(source, quote).unwrap()], found);
        }
        let half = find_quote(source, "pen the new sh").unwrap();
        assert_eq!(&source[whole_words(source, half)], "open the **new shop");
        assert_eq!(find_quote(source, "we close"), None);
        assert_eq!(find_quote(source, "…"), None);
    }

    #[test]
    fn comments_follow_their_text_and_tell_when_it_changed() {
        let path = Path::new("/plan.md");
        let old = "# Plan\n\nWe ship on Monday.\n\nSam writes.\n";
        let mut comments = Comments::default();
        comments.set(
            path,
            vec![on(old, "Sam writes.", "who?"), on(old, "Monday", "late")],
        );
        comments.settle(path, old);
        for comment in comments.get_mut(path).unwrap() {
            comment.copied = true;
        }
        let new = "# Plan\n\nNew line.\n\nWe ship on Friday.\n\nSam writes.\n";
        comments.settle(path, new);
        let [monday, sam] = comments.get(path) else {
            panic!("two comments, in the order of the text");
        };
        assert!(monday.changed && !sam.changed);
        assert_eq!(monday.quote(99).unwrap(), "Monday");
        assert_eq!(sam.lines, (7, 7));
        assert_eq!(
            &new[sam.place.as_ref().unwrap().range.clone()],
            "Sam writes."
        );
        assert_eq!(comments.waiting(path), 1);
        // One more change elsewhere: the old text is still what it shows.
        comments.settle(path, &format!("{new}\nMore.\n"));
        assert_eq!(comments.get(path)[0].quote(99).unwrap(), "Monday");

        // Restored in a text that changed while md-viewer was closed.
        let mut storage = crate::tests::MemoryStorage(Default::default());
        eframe::set_value(&mut storage, "comments", &comments.saved());
        let saved = eframe::get_value(&storage, "comments").unwrap();
        let mut restored = Comments::from_saved(saved, |_| true);
        restored.settle(path, "Sam writes.\n");
        let [monday, sam] = restored.get(path) else {
            panic!("both are kept");
        };
        assert!(monday.changed && !sam.changed);
        assert_eq!(sam.lines, (1, 1));
        assert!(Comments::from_saved(restored.saved(), |_| false)
            .saved()
            .is_empty());
    }

    #[test]
    fn a_comment_not_sent_yet_goes_on_to_the_edited_text() {
        let path = Path::new("/plan.md");
        let old = "# Plan\n\nWe shipp on Monday.\n\nSam writes.\n";
        let mut comments = Comments::default();
        comments.set(
            path,
            vec![
                on(old, "We shipp on Monday.", "late"),
                on(old, "Sam writes.", "who?"),
            ],
        );
        comments.settle(path, old);
        comments.settle(path, "# Plan\n\nWe ship on Monday.\n");
        let [monday, sam] = comments.get(path) else {
            panic!("both are kept");
        };
        assert!(!monday.changed && sam.changed);
        assert_eq!(monday.quote(99).unwrap(), "We ship on Monday.");
    }

    #[test]
    fn the_request_names_the_file_the_line_and_the_text() {
        let content = "# Plan\n\nWe ship\non Monday.\n";
        let mut done = on(content, "# Plan", "done");
        done.changed = true;
        let whole = Comment {
            place: None,
            ..on(content, "Plan", "Shorter.\nAnd friendlier.")
        };
        let comments = [
            whole,
            done,
            on(content, "We ship\non Monday.", "Wrong day."),
        ];
        assert_eq!(
            request(&comments, "`/plan.md`"),
            "Here are my comments on `/plan.md`. Please change the text accordingly.\n\n\
             1. Whole document\n   Shorter.\n   And friendlier.\n\n\
             2. Lines 3–4: \"We ship on Monday.\"\n   Wrong day.\n"
        );
    }
}
