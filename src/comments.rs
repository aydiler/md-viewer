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

use egui_commonmark_extended::{follow_link, NoteMark};
use serde::{Deserialize, Serialize};

use crate::{
    agent_link::{self, AgentLink, Message, Session},
    char_index_to_byte,
    egui::{self, text_selection::LabelSelectionState, Key},
    icons::{self, Icon},
    link_preview::plain_text,
    reload_diff::{kept_ends, TextChange},
    side_notes::{Click, SideNotes},
    theme, MarkdownApp, PageWidth, Tab, ViewMode,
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
/// What makes an agent fetch the comments.
const ASK_TO_READ: &str = "read my comments";
const BOX_WIDTH: f32 = 320.0;
/// How wide notes beside the text are, where there is room.
const NOTE_WIDTH: f32 = 300.0;
const NARROWEST_NOTE: f32 = 230.0;
/// Between the text and the notes: the page's margin and a little more.
const NOTE_GAP: f32 = crate::CONTENT_SIDE_MARGIN as f32 + 14.0;
/// The text gets no narrower than this for the notes.
const NARROWEST_TEXT: f32 = 500.0;
/// Right of the notes: the scrollbar's.
const NOTE_EDGE: f32 = 22.0;
/// Between two notes.
const BETWEEN_NOTES: f32 = 4.0;
/// The height of a note's buttons.
const BUTTONS_HEIGHT: f32 = 18.0;
/// The room a wide table or picture keeps from the notes above and below it.
const AROUND_BLOCKS: f32 = 9.0;
/// Rows of a note or an answer beside the text until it is opened.
const NOTE_ROWS: usize = 4;
/// About how tall the box is.
const BOX_HEIGHT: f32 = 130.0;

/// A place in a document: its bytes, and their text to find it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Place {
    range: Range<usize>,
    text: String,
    /// For a changed one: what stands there now, empty when it was removed.
    #[serde(default)]
    now: String,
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
    /// The id it was sent to an agent with; empty before that.
    #[serde(default)]
    sent: String,
    /// What the agent answered.
    #[serde(default)]
    answers: Vec<String>,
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
    /// Where the box goes without room beside the text.
    at: egui::Pos2,
    /// The document's size when `at` was set.
    pane: egui::Vec2,
    focused: bool,
    /// A frame was laid out with room for it.
    seen: bool,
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
    pub(crate) link: AgentLink,
    /// The comment an answer just came for: the list shows it.
    fresh: Option<String>,
    /// How wide the notes stand beside the text, if any do (devlog 256).
    pub(crate) beside: Option<f32>,
    /// Comments are among them.
    pub(crate) comments_beside: bool,
    /// Footnotes are among them (devlog 261).
    pub(crate) footnotes_beside: bool,
    footnotes: SideNotes,
    /// The note that stands right at its text; the others make room.
    front: Option<Note>,
    /// The note shown in full.
    opened: Option<usize>,
    /// Each note's height, and what it is the height of.
    heights: Vec<(u64, f32)>,
    /// What a button beside the text asked for.
    asked: Option<Action>,
    /// Where the box to write in stands beside the text, and its height.
    edit_spot: Option<egui::Rect>,
    /// The comment pointed at, if its buttons show below it, and where they
    /// are from its top left corner.
    buttons_below: Option<(usize, egui::Rect)>,
    /// See [`Self::kept_place`].
    kept: Option<usize>,
    box_height: f32,
}

/// What stands beside the text.
#[derive(Clone, Copy, PartialEq)]
enum Note {
    /// A comment, by its number.
    Comment(usize),
    /// A footnote, by its number among the side notes.
    Footnote(usize),
    /// The box to write in.
    Draft,
}

/// Where the notes beside the text stand.
pub(crate) struct Beside {
    /// The text's width.
    pub(crate) column: f32,
    /// What the text has to leave free at its right, 0 if it does anyway.
    pub(crate) room: f32,
    pub(crate) x: egui::Rangef,
}

impl Beside {
    /// What notes this wide take of the pane, with the gap to the text.
    pub(crate) fn taken(width: f32) -> f32 {
        NOTE_GAP + width
    }

    /// Where the text ends.
    pub(crate) fn text_right(&self) -> f32 {
        self.x.min - NOTE_GAP
    }

    /// The width of notes beside the text of a pane this wide, if there is
    /// room for them.
    fn width(pane: f32, page: PageWidth) -> Option<f32> {
        let free = pane - NOTE_EDGE - NOTE_GAP;
        let text = page.column().map_or(f32::INFINITY, |width| width as f32);
        // As wide as fits beside text in the middle, so it moves least.
        let beside = (pane - text) / 2.0 - NOTE_EDGE - NOTE_GAP;
        let width = beside.clamp(NARROWEST_NOTE, NOTE_WIDTH);
        (free - width >= NARROWEST_TEXT).then_some(width)
    }

    /// How far from the text the notes' column ends.
    pub(crate) fn past_text(&self) -> f32 {
        NOTE_GAP + self.x.span()
    }

    pub(crate) fn new(pane: egui::Rect, page: PageWidth, width: f32) -> Self {
        let taken = NOTE_GAP + width;
        let free = pane.width() - NOTE_EDGE - taken;
        let (side, column) = crate::editor_column(pane.width(), page);
        if side + column <= free {
            // The margin is wide enough as it is.
            let left = pane.left() + side + column + NOTE_GAP;
            return Self {
                column,
                room: 0.0,
                x: egui::Rangef::new(left, left + width),
            };
        }
        let left = pane.left() + free + NOTE_GAP;
        Self {
            column: column.min(free),
            room: taken,
            x: egui::Rangef::new(left, left + width),
        }
    }
}

/// Move notes at `ys`, with those heights, off the `blocks` (tops and
/// bottoms, in order) that reach into their column: above one where that is
/// nearer and free, else below it.
fn clear_of(ys: &mut [f32], heights: &[f32], blocks: &[(f32, f32)]) {
    let mut from = 0.0_f32;
    for (y, height) in ys.iter_mut().zip(heights) {
        *y = y.max(from);
        for (top, bottom) in blocks {
            if *y < bottom + AROUND_BLOCKS && *y + height > top - AROUND_BLOCKS {
                let above = top - AROUND_BLOCKS - height;
                let below = bottom + AROUND_BLOCKS;
                let nearer = above >= from && *y - above <= below - *y;
                *y = if nearer { above } else { below };
            }
        }
        from = *y + height + BETWEEN_NOTES;
    }
}

/// Where notes go that should stand at `notes`' tops, with those heights, in
/// a document `room` high: none over another, and the one in `front` where
/// it should be.
fn stack(notes: &[(f32, f32)], front: Option<usize>, room: f32) -> Vec<f32> {
    let mut ys: Vec<f32> = notes.iter().map(|note| note.0).collect();
    let front = front.filter(|&front| front < notes.len()).unwrap_or(0);
    for index in front + 1..notes.len() {
        ys[index] = ys[index].max(ys[index - 1] + notes[index - 1].1 + BETWEEN_NOTES);
    }
    for index in (0..front).rev() {
        ys[index] = ys[index].min(ys[index + 1] - notes[index].1 - BETWEEN_NOTES);
    }
    let mut limit = room;
    for (y, note) in ys.iter_mut().zip(notes).rev() {
        *y = y.min(limit - note.1);
        limit = *y - BETWEEN_NOTES;
    }
    let mut from = 0.0;
    for (y, note) in ys.iter_mut().zip(notes) {
        *y = y.max(from);
        from = *y + note.1 + BETWEEN_NOTES;
    }
    ys
}

/// Move the notes after `held` down as far as they must, so that it has
/// `height` to itself. It and those above stay, so none slips away from under
/// the pointer.
fn make_room_below(ys: &mut [f32], notes: &[(f32, f32)], held: usize, height: f32) {
    let mut from = ys[held] + height;
    for index in held + 1..ys.len() {
        ys[index] = ys[index].max(from);
        from = ys[index] + notes[index].1 + BETWEEN_NOTES;
    }
}

#[derive(Clone, Copy)]
enum Action {
    Go(usize),
    Edit(usize),
    /// Show a note beside the text in full, or no longer.
    Open,
    Delete(usize),
    Clear,
    ClearChanged,
    PutBack,
    Copy,
    /// Send them to the session with this place in `sessions_for`.
    Send(usize),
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
            now: String::new(),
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
            self.range = self.replacement(change, old, content);
            self.keep_now(content);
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
        self.keep_now(content);
    }

    fn keep_now(&mut self, content: &str) {
        let cut = floor_boundary(content, self.range.end.min(self.range.start + ANCHOR_BYTES));
        self.now = content[self.range.start..cut.max(self.range.start)].to_owned();
    }

    /// What stands in `content` for the text of this place, which `change`
    /// touched or changed beside: the text itself if it is still there, else
    /// the words that differ in the lines it was in. Empty when removed.
    fn replacement(&self, change: &TextChange, old: &str, content: &str) -> Range<usize> {
        let first = self.range.start;
        let last = self.range.end.saturating_sub(1).max(first);
        let replaced = change.replaced();
        let find = |at: usize| {
            became(change, old, content, at).or_else(|| {
                let (_, new) = replaced.iter().find(|(old, _)| old.contains(&at))?;
                Some(trimmed(content, new.clone())).filter(|new| !new.is_empty())
            })
        };
        let (first_line, last_line) = (find(first), find(last));
        let Some(start) = first_line.clone().or(last_line.clone()) else {
            let at = floor_boundary(content, change.map(first).offset);
            return at..at;
        };
        let end = last_line.or(first_line).unwrap_or(start.clone());
        let new = start.start.min(end.start)..end.end.max(start.end);
        let there = &content[new.clone()];
        if let Some(at) = there.find(&self.text).filter(|_| !self.text.is_empty()) {
            return new.start + at..new.start + at + self.text.len();
        }
        let lines = line_around(old, first).start..line_around(old, last).end;
        let (prefix, suffix) = kept_ends(&old[trimmed(old, lines)], there);
        let differs = trimmed(there, prefix..there.len() - suffix);
        if differs.is_empty() {
            // Words were taken out: what is left of the line.
            return new;
        }
        let words = whole_words(there, differs);
        new.start + words.start..new.start + words.end
    }

    /// [`relocate`](Self::relocate) for one whose text was changed: by what
    /// stood there instead.
    fn relocate_changed(&mut self, content: &str) {
        let text = std::mem::take(&mut self.now);
        let own = std::mem::replace(&mut self.text, text);
        if !self.relocate(content) {
            self.range.end = self.range.start;
        }
        self.now = std::mem::replace(&mut self.text, own);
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
pub(crate) fn one_line(text: &str, most: usize) -> String {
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
    /// About how high it is beside the text.
    fn height_beside(&self, width: f32) -> f32 {
        let quote = if self.was().is_some() { 21.0 } else { 0.0 };
        let head = if self.has_head() { 24.0 } else { 0.0 };
        let rows = |text: &str| {
            let rows = text
                .lines()
                .map(|line| 1 + (line.chars().count() as f32 * 7.5 / width) as usize);
            rows.sum::<usize>().min(NOTE_ROWS)
        };
        let answers = self.answers.iter().map(|text| rows(text)).sum::<usize>();
        10.0 + head + quote + 21.0 * (rows(&self.note) + answers) as f32
    }

    /// Bring what the list shows up to date.
    fn show(&mut self, content: &str) {
        if let Some(place) = &self.place {
            self.lines = lines_of(content, &place.range);
            self.shown = place.shown();
        }
    }

    /// Whether a line above it says what it is about, beside the text.
    fn has_head(&self) -> bool {
        self.changed || self.place.is_none()
    }

    fn about(&self) -> String {
        match &self.place {
            None => "Whole document".to_owned(),
            Some(_) => line_label(self.lines),
        }
    }

    /// For a changed one: the text it was about, which no longer stands there.
    fn was(&self) -> Option<String> {
        let place = self.place.as_ref().filter(|_| self.changed)?;
        Some(format!("Was: “{}”", place.shown()))
    }

    /// It waits to be sent.
    fn unsent(&self) -> bool {
        self.sent.is_empty() && !self.changed
    }

    /// The agent has it and has not answered.
    fn unanswered(&self) -> bool {
        !self.sent.is_empty() && self.answers.is_empty()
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
        text.push_str(&format!("\n{}. ", index + 1));
        if !comment.sent.is_empty() {
            text.push_str(&format!("[{}] ", comment.sent));
        }
        text.push_str(&comment.about());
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
        (self.front, self.opened) = (None, None);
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

    /// Put `text` at the comment sent as `id`. Whether it is here.
    fn answered(&mut self, id: &str, text: &str) -> bool {
        let mut comments = self
            .entries
            .iter_mut()
            .flat_map(|entry| &mut entry.comments);
        let Some(comment) = comments.find(|comment| comment.sent == id) else {
            return false;
        };
        comment.answers.push(text.to_owned());
        self.fresh = Some(id.to_owned());
        true
    }

    #[cfg(test)]
    pub(crate) fn answer_first(&mut self, text: &str) {
        let first = self.entries[0].comments[0].sent.clone();
        assert!(!first.is_empty() && self.answered(&first, text));
    }

    /// Look for agent sessions while the list is open, and for answers while
    /// some are due.
    fn poll_link(&mut self, ctx: &egui::Context) {
        let mut comments = self.entries.iter().flat_map(|entry| &entry.comments);
        let wanted = self.open || comments.any(Comment::unanswered);
        for (path, answer) in self.link.poll(ctx, wanted) {
            // Another window's comment, if it is not here.
            if self.answered(&answer.comment, &answer.text) {
                self.link.took(path);
            }
        }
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

    /// The place in `path`'s text that stays where it is on screen when room
    /// is made for the box, and when that is taken back.
    pub(crate) fn kept_place(&mut self, path: &Path) -> Option<usize> {
        let draft = self.draft.as_ref().filter(|draft| draft.path == path);
        let Some(draft) = draft else {
            return self.kept.take();
        };
        self.kept = draft.place.as_ref().map(|place| place.range.start);
        self.kept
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
                        None if comment.changed => place.relocate_changed(content),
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
            .filter_map(|comment| Some((comment.place.as_ref()?, comment.changed, false)))
            .chain(
                self.draft
                    .iter()
                    .filter(|draft| draft.path == tab.path)
                    .filter_map(|draft| Some((draft.place.as_ref()?, false, true))),
            )
            .filter(|(place, ..)| !place.range.is_empty())
            .map(|(place, changed, active)| NoteMark {
                range: place.range.clone(),
                changed,
                active,
            })
            .collect();
        tab.cache.set_note_marks(marks);
        // The notes stand where the bars would.
        tab.cache
            .set_note_bars(!self.comments_beside || tab.view_mode != ViewMode::Preview);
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
            seen: false,
        });
        self.box_height = BOX_HEIGHT;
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
            comment.sent.clear();
            comment.answers.clear();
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
                sent: String::new(),
                answers: Vec::new(),
            };
            comment.show(content);
            comments.push(comment);
        }
        self.set(&draft.path, comments);
        self.open = true;
        self.removed = None;
    }
}

impl Comments {
    /// The notes beside the text, over the preview's `pane` just drawn, in
    /// which the document is `height` high.
    pub(crate) fn show_beside(
        &mut self,
        ui: &egui::Ui,
        tab: &mut Tab,
        pane: egui::Rect,
        height: f32,
        beside: &Beside,
    ) {
        let followed = self.show_notes(ui, tab, pane, height, beside);
        match followed {
            Some(Click::Link(to)) => follow_link(ui, &mut tab.cache, &to),
            Some(Click::Definition) => {
                let note = self.footnotes.lit;
                let notes = &self.footnotes.notes;
                if let Some(note) = notes.iter().find(|n| Some(n.at) == note) {
                    tab.cache.follow_footnote_reference(note.label(), note.at);
                }
            }
            _ => {}
        }
    }

    /// Before a preview pass: which footnotes stand beside the text.
    pub(crate) fn mark_footnotes(&self, tab: &mut Tab) {
        let beside = self.footnotes_beside && tab.view_mode == ViewMode::Preview;
        let notes = self.footnotes.notes.iter().filter(|_| beside);
        tab.cache
            .set_footnotes_beside(notes.map(|note| note.at).collect(), self.footnotes.lit);
    }

    /// Whether the first pass on a text found footnotes to put beside it, or
    /// none, which the room beside it was not made for.
    pub(crate) fn footnotes_changed(&mut self, tab: &Tab) -> bool {
        if !self.footnotes.stale(&tab.cache) {
            return false;
        }
        let had = !self.footnotes.notes.is_empty();
        self.footnotes.update(&tab.cache);
        had == self.footnotes.notes.is_empty()
    }

    fn show_notes(
        &mut self,
        ui: &egui::Ui,
        tab: &mut Tab,
        pane: egui::Rect,
        height: f32,
        beside: &Beside,
    ) -> Option<Click> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let ctx = ui.ctx();
        let style = ctx.global_style();
        let comments = self
            .entries
            .iter()
            .find(|entry| entry.path == tab.path)
            .filter(|_| self.comments_beside)
            .map_or(&[][..], |entry| &entry.comments);
        // An answer is shown where it belongs; nothing moves for it.
        if self.comments_beside {
            self.fresh = None;
        }
        let page = egui::Rect::from_x_y_ranges(beside.x, pane.y_range());
        let area = page.expand2(egui::vec2(NOTE_GAP, 0.0)).intersect(pane);
        let child = |rect: egui::Rect, id: egui::Id, hidden: bool| {
            let mut builder = egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min))
                .style(style.clone());
            if hidden {
                builder = builder.invisible();
            }
            builder
        };
        let mut layer = egui::Ui::new(
            ctx.clone(),
            tab.id.with("notes"),
            egui::UiBuilder::new()
                .layer_id(ui.layer_id())
                .max_rect(area),
        );
        layer.set_clip_rect(area.intersect(ui.clip_rect()));

        // Where each should stand; a place not laid out yet has none.
        let view = tab.scroll_offset..tab.scroll_offset + pane.height();
        let ahead = tab
            .cache
            .shows_place_ahead(tab.id)
            .then(|| tab.cache.measured_units(tab.id, view.clone()));
        let top_at = |at: usize| match &ahead {
            Some(units) => units
                .iter()
                .find(|unit| unit.source.contains(&at))
                .map(|unit| unit.top),
            None => tab.cache.measured_unit_top(tab.id, at),
        };
        let top_of = |place: &Option<Place>| match place {
            Some(place) => top_at(place.range.start),
            None => Some(crate::DOCUMENT_TOP_PADDING),
        };
        let draft = self
            .draft
            .as_ref()
            .filter(|draft| draft.path == tab.path && self.comments_beside);
        let edited = draft.and_then(|draft| draft.edits);
        let font = egui::TextStyle::Button.resolve(&style).size;
        self.heights.resize(comments.len(), (0, 0.0));
        // Each note with its top and height.
        let mut shown = Vec::new();
        for (index, comment) in comments.iter().enumerate() {
            // The box stands in for the note it edits.
            if edited == Some(index) {
                continue;
            }
            let Some(top) = top_of(&comment.place) else {
                continue;
            };
            let open = self.opened == Some(index);
            let mut key = DefaultHasher::new();
            open.hash(&mut key);
            (&comment.note, &comment.answers, comment.changed).hash(&mut key);
            (comment.unanswered(), comment.lines).hash(&mut key);
            ((page.width() as i32), (font * 10.0) as i32).hash(&mut key);
            (ctx.pixels_per_point() * 100.0)
                .round()
                .to_bits()
                .hash(&mut key);
            let key = key.finish();
            let known = &mut self.heights[index];
            if known.0 != key {
                let id = egui::Id::unique(("note height", index));
                let mut hidden = layer.new_child(child(page, id, true));
                show_note(&mut hidden, index, comment, open, false);
                *known = (key, hidden.min_rect().height());
            }
            // Its first row in line with the text's.
            shown.push((Note::Comment(index), (top + 4.0, known.1)));
        }
        if self.footnotes_beside {
            for (index, note) in self.footnotes.notes.iter().enumerate() {
                // Not one in a folded section.
                if tab.cache.closed_range_at(tab.id, note.at).is_some() {
                    continue;
                }
                let Some(top) = top_at(note.at) else {
                    continue;
                };
                let id = egui::Id::unique("footnote height");
                let hidden = layer.new_child(child(page, id, true));
                let height = note.height_shown(&hidden);
                // Its first row in line with the text's.
                shown.push((Note::Footnote(index), (top + 4.0, height)));
            }
        }
        let mut written = None;
        if let Some(draft) = draft {
            written = draft.place.as_ref().and(top_of(&draft.place));
            // It stays in view, and the notes make room for it there.
            let top = top_of(&draft.place)
                .unwrap_or(tab.scroll_offset + draft.at.y - pane.top())
                .min(view.end - self.box_height - 8.0)
                .max(view.start + 8.0);
            shown.push((Note::Draft, (top, self.box_height)));
        }
        shown.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
        let front = draft.map(|_| Note::Draft).or(self.front);
        let front = shown.iter().position(|(note, _)| Some(*note) == front);
        let places: Vec<_> = shown.iter().map(|(_, place)| *place).collect();
        let mut ys = stack(&places, front, height.max(pane.height()));
        let mut blocks: Vec<(f32, f32)> = Vec::new();
        if draft.is_none() {
            blocks = tab
                .cache
                .wide_block_places(tab.id)
                .into_iter()
                .filter(|block| block.right > NOTE_GAP - 12.0)
                .map(|block| (block.top, block.bottom))
                .collect();
            blocks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let heights: Vec<_> = places.iter().map(|place| place.1).collect();
            clear_of(&mut ys, &heights, &blocks);
        }
        // Buttons below a note cover no part of the next one (devlog 265).
        if let Some((index, buttons)) = self.buttons_below {
            let held = Some(Note::Comment(index));
            if let Some(held) = shown.iter().position(|(note, _)| Some(*note) == held) {
                make_room_below(&mut ys, &places, held, buttons.bottom());
            }
        }

        let line = style.visuals.hyperlink_color;
        let from_text = tab.cache.take_hovered_footnote();
        let reference = tab.cache.take_lit_footnote_rect();
        let over_text = ui.painter().with_clip_rect(pane.intersect(ui.clip_rect()));
        let mut lit = None;
        let mut asked = None;
        let on_screen = |y: f32| pane.top() + y - tab.scroll_offset;
        let mut drawn: Vec<_> = shown
            .into_iter()
            .zip(ys)
            .map(|((note, (top, height)), y)| {
                let at = egui::pos2(page.left(), on_screen(y));
                let size = egui::vec2(page.width(), height);
                (note, top, egui::Rect::from_min_size(at, size))
            })
            .collect();
        // The comment pointed at stays it while the pointer is on its buttons
        // below.
        let below = std::mem::take(&mut self.buttons_below);
        let held = |note: Note| below.filter(|(held, _)| note == Note::Comment(*held));
        let pointed_at = drawn
            .iter()
            .filter(|(note, ..)| matches!(note, Note::Comment(_)))
            .filter_map(|(note, _, rect)| {
                // Only the buttons themselves, so the next note can be
                // pointed at beside them.
                let on_buttons = held(*note).is_some_and(|(_, buttons)| {
                    layer.rect_contains_pointer(buttons.translate(rect.min.to_vec2()))
                });
                (on_buttons || layer.rect_contains_pointer(*rect)).then_some((on_buttons, note))
            })
            .max_by_key(|(on_buttons, _)| *on_buttons)
            .map(|(_, note)| *note);
        drawn.sort_by_key(|(note, ..)| Some(*note) == pointed_at);
        for (note, top, rect) in drawn {
            let index = match note {
                Note::Comment(index) => index,
                Note::Footnote(index) => {
                    if !rect.intersects(pane) {
                        continue;
                    }
                    let id = tab.id.with(("footnote", index));
                    let mut ui = layer.new_child(child(rect, id, false));
                    let note = &self.footnotes.notes[index];
                    let was = self.footnotes.lit == Some(note.at);
                    let (response, click) = note.show(&mut ui, id, was);
                    let pointed = response.contains_pointer() && pointed_at.is_none();
                    if pointed || from_text == Some(note.at) {
                        lit = Some(note.at);
                        // From under the reference along its row, then to
                        // the note.
                        if let Some(reference) = reference {
                            let row = reference.bottom() + 1.0;
                            let first = rect.top() + 10.0;
                            let mut points = vec![
                                egui::pos2(reference.right(), row),
                                egui::pos2(page.left() - NOTE_GAP + 8.0, row),
                            ];
                            // Not across a table between the two.
                            let (from, to) = (row.min(first), row.max(first));
                            if !blocks.iter().any(|(top, bottom)| {
                                on_screen(*top) < to && on_screen(*bottom) > from
                            }) {
                                points.push(egui::pos2(rect.left() - 8.0, first));
                            }
                            over_text.line(points, egui::Stroke::new(1.0, line));
                        }
                    }
                    if click.is_some() {
                        self.front = Some(Note::Footnote(index));
                        ctx.request_repaint();
                        asked = click;
                    }
                    continue;
                }
                Note::Draft => {
                    // `render_comment_box` draws it.
                    self.edit_spot = Some(rect);
                    let row = written.map(|top| on_screen(top) + 12.0);
                    if let Some(row) = row.filter(|row| pane.y_range().contains(*row)) {
                        let from = egui::pos2(page.left() - NOTE_GAP + 8.0, row);
                        let to = row.clamp(rect.top() + 12.0, rect.bottom() - 12.0);
                        let to = egui::pos2(rect.left(), to);
                        let stroke = egui::Stroke::new(1.5, line);
                        layer.painter().line_segment([from, to], stroke);
                    }
                    continue;
                }
            };
            if !rect.intersects(pane) {
                continue;
            }
            let id = egui::Id::unique(("note", index));
            // Under its buttons and text: a click brings it to its text.
            let whole = layer.interact(rect, tab.id.with(id), egui::Sense::click());
            if whole.clicked() {
                self.front = Some(Note::Comment(index));
                ctx.request_repaint();
            }
            let pointed = Some(note) == pointed_at;
            let mut note = layer.new_child(child(rect, id, false));
            let open = self.opened == Some(index);
            let (action, buttons) = show_note(&mut note, index, &comments[index], open, pointed);
            if let Some(buttons) = buttons {
                let buttons = buttons.translate(-rect.min.to_vec2());
                self.buttons_below = Some((index, buttons));
            }
            match action {
                Some(Action::Open) => {
                    self.opened = (!open).then_some(index);
                    self.front = Some(Note::Comment(index));
                    ctx.request_repaint();
                }
                action => self.asked = action.or(self.asked),
            }
            let used = note.min_rect().height();
            if (used - rect.height()).abs() > 0.5 {
                self.heights[index].1 = used;
                ctx.request_repaint();
            }
            // A faint line tells one from the next.
            let faint = style.visuals.widgets.noninteractive.bg_stroke.color;
            let stroke = match (pointed, comments[index].changed) {
                (false, _) => egui::Stroke::new(1.0, faint),
                (true, true) => egui::Stroke::new(1.5, theme::CHANGED),
                (true, false) => egui::Stroke::new(1.5, line),
            };
            let x = rect.left() - 10.0;
            layer.painter().vline(x, rect.y_range(), stroke);
            // Where its text is, for one pointed at or that had to make room.
            let moved = (on_screen(top) - rect.top()).abs() > 8.0;
            if comments[index].place.is_some() && (pointed || moved) {
                let row = on_screen(top) + 8.0;
                let from = egui::pos2(page.left() - NOTE_GAP + 8.0, row);
                let to = egui::pos2(x, row.clamp(rect.top(), rect.bottom()));
                layer.painter().line_segment([from, to], stroke);
            }
        }
        // The notes after it make room, or close up again.
        if self.footnotes.lit != lit || self.buttons_below != below {
            self.footnotes.lit = lit;
            ctx.request_repaint();
        }
        asked
    }
}

/// A comment beside the text. Also where its buttons are if they show below it.
fn show_note(
    ui: &mut egui::Ui,
    index: usize,
    comment: &Comment,
    open: bool,
    pointed: bool,
) -> (Option<Action>, Option<egui::Rect>) {
    let mut action = None;
    let number = index + 1;
    small_text(ui);
    // One line of text says enough where it stands; more only if that is not
    // so.
    if comment.has_head() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.visuals_mut().override_text_color = Some(ui.visuals().weak_text_color());
            if comment.place.is_some() {
                // Without a frame its words start where the note's do.
                let line = egui::RichText::new(comment.about()).small();
                let go = ui
                    .add(egui::Button::new(line).frame(false))
                    .on_hover_text("Go to this text");
                if go.has_focus() || go.hovered() {
                    let color = ui.visuals().hyperlink_color;
                    let line = egui::Stroke::new(1.5, color);
                    ui.painter()
                        .hline(go.rect.x_range(), go.rect.bottom() - 2.0, line);
                }
                if go.clicked() {
                    action = Some(Action::Go(index));
                }
            } else {
                ui.label(egui::RichText::new(comment.about()).small());
            }
            if comment.changed {
                ui.add_space(6.0);
                theme::changed_badge(ui, "Changed")
                    .on_hover_text("This text was changed or removed since your comment");
            }
        });
    }
    if let Some(was) = comment.was() {
        let was = egui::RichText::new(was).small().weak();
        ui.add(egui::Label::new(was).truncate());
    }
    let mut cut = false;
    let mut long = false;
    // The last row, as far as it is used.
    let mut end;
    let mut text = |ui: &mut egui::Ui, text: &str| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
            ui.available_width(),
        );
        if !open {
            job.wrap.max_rows = NOTE_ROWS;
        }
        let galley = ui.painter().layout_job(job);
        cut |= galley.elided;
        long |= galley.rows.len() > NOTE_ROWS;
        let last = galley.rows.last().map(|row| row.rect());
        let at = ui.add(egui::Label::new(galley)).rect.min.to_vec2();
        last.map_or(egui::Rect::NOTHING, |row| row.translate(at))
    };
    end = text(ui, &comment.note);
    if comment.unanswered() {
        end = ui.weak("Sent, no answer yet").rect;
    }
    for answer in &comment.answers {
        ui.add_space(4.0);
        let color = ui.visuals().hyperlink_color;
        let block = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 10,
                ..Default::default()
            })
            .show(ui, |ui| {
                ui.label(egui::RichText::new("AI:").small().strong().color(color));
                end = text(ui, answer);
            });
        let rect = block.response.rect;
        ui.painter().vline(
            rect.left() + 1.0,
            rect.y_range(),
            egui::Stroke::new(2.0, color),
        );
    }
    if cut || long {
        let name = if cut { "Show All" } else { "Show Less" };
        let label = egui::RichText::new(name)
            .small()
            .color(ui.visuals().hyperlink_color);
        let more = ui.add(egui::Button::new(label).small());
        end = more.rect;
        more.clone()
            .accessible_name(format!("{name} of comment {number}"));
        if more.clicked() {
            action = Some(Action::Open);
        }
    }
    let (asked, below) = note_buttons(ui, index, end, pointed);
    (asked.or(action), below)
}

/// Edit and Delete of the note just laid out, beside its last row `end`, or
/// below it if that is full (then where: the notes after it make room). They
/// show while the note is `pointed` at or one of them has the keyboard.
fn note_buttons(
    ui: &mut egui::Ui,
    index: usize,
    end: egui::Rect,
    pointed: bool,
) -> (Option<Action>, Option<egui::Rect>) {
    let texts = ["Edit", "Delete"].map(|name| {
        let text = egui::RichText::new(name).small();
        let size = egui::WidgetText::from(text.clone())
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Button,
            )
            .size();
        (name, text, size.x)
    });
    let pad = ui.spacing().button_padding.x;
    let width = texts.iter().map(|text| text.2 + 2.0 * pad + 2.0).sum();
    let right = ui.max_rect().right();
    let full = end.right() + 6.0 + width > right;
    let below = full && pointed;
    let y = if below {
        ui.min_rect().bottom() + 1.0
    } else {
        end.center().y - BUTTONS_HEIGHT / 2.0
    };
    let place = egui::Rect::from_min_size(
        egui::pos2(right - width, y),
        egui::vec2(width, BUTTONS_HEIGHT),
    );
    let held = egui::Id::unique(("note buttons", index));
    let focused = ui.data(|data| data.get_temp::<bool>(held)).unwrap_or(false);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
    row.spacing_mut().item_spacing.x = 2.0;
    row.visuals_mut().override_text_color = Some(ui.visuals().weak_text_color());
    if !(pointed || focused) {
        row.set_opacity(0.0);
    } else if full {
        let (fill, line) = (
            ui.visuals().panel_fill,
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        let around = place.expand2(egui::vec2(3.0, 1.0));
        row.painter()
            .rect(around, 4.0, fill, line, egui::StrokeKind::Inside);
    }
    let mut action = None;
    let mut focus = false;
    for ((name, text, _), asks) in texts
        .into_iter()
        .zip([Action::Edit(index), Action::Delete(index)])
    {
        let button = egui::Button::new(text).frame_when_inactive(false).small();
        let button = row.add(button);
        focus |= button.has_focus();
        if button.clicked() {
            action = Some(asks);
        }
        button.accessible_name(format!("{name} comment {}", index + 1));
    }
    if focus != focused && ui.is_visible() {
        ui.data_mut(|data| data.insert_temp(held, focus));
        ui.ctx().request_repaint();
    }
    // From the note's last row on, without a gap between.
    let around = place.expand2(egui::vec2(3.0, 2.0));
    (action, below.then_some(around))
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
        if let Some(action) = self.comments.asked.take() {
            self.comment_action(action, ctx);
        }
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
        if !draft.seen {
            // The page was laid out before it began.
            ctx.request_repaint();
            return;
        }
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
        // Beside the text it is written where it will stand.
        let spot = self.comments.edit_spot;
        let (at, width) = match spot {
            Some(spot) => (spot.min, spot.width() - 26.0),
            None => (draft.at, BOX_WIDTH.min(pane.width() - 26.0)),
        };
        let area = egui::Area::new(egui::Id::unique("comment box"))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .constrain_to(pane)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(width);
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
        let height = area.response.rect.height();
        if spot.is_some() && (self.comments.box_height - height).abs() > 0.5 {
            self.comments.box_height = height;
            ctx.request_repaint();
        }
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
        self.comments.poll_link(ui.ctx());
        self.comments.beside = None;
        self.comments.comments_beside = false;
        self.comments.footnotes_beside = false;
        self.comments.edit_spot = None;
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let draft = self.comments.draft.as_mut();
        let draft = draft.filter(|draft| draft.path == tab.path);
        let writing = draft.map(|draft| draft.seen = true).is_some();
        self.comments.footnotes.update(&tab.cache);
        // Beside the text where there is room for all of them, else in a
        // list below it (devlog 256).
        let mut pane = ui.available_width()
            - f32::from(crate::CONTENT_SIDE_MARGIN + crate::CONTENT_SIDE_MARGIN / 2);
        if self.has_sheet() {
            pane -= 2.0 * f32::from(crate::SHEET_GAP);
        }
        let comments = self.comments.get(&tab.path);
        let commented = writing || self.comments.open && !comments.is_empty();
        let noted = self.side_notes && !self.comments.footnotes.notes.is_empty();
        let width = Beside::width(pane, self.page_width)
            .filter(|_| tab.view_mode == ViewMode::Preview && (commented || noted));
        // As many of them as there is room for in the document's height,
        // comments before footnotes.
        let (commented, noted) = width.map_or((false, false), |width| {
            let mut room = tab.last_content_height.max(tab.last_viewport_height);
            let mut fits = |wanted: bool, needed: f32| {
                let fits = wanted && needed <= room;
                room -= if fits { needed } else { 0.0 };
                fits
            };
            let height = |comment: &Comment| comment.height_beside(width) + BETWEEN_NOTES;
            let comments = comments.iter().map(height).sum();
            let notes = self.comments.footnotes.notes.iter();
            let notes = notes.map(|note| note.height(width) + BETWEEN_NOTES).sum();
            (fits(commented, comments), fits(noted, notes))
        });
        let beside = width.filter(|_| commented);
        self.comments.comments_beside = commented;
        self.comments.footnotes_beside = noted;
        self.comments.beside = width.filter(|_| commented || noted);
        if !self.comments.open {
            return;
        }
        let fresh = match beside {
            Some(_) => None,
            None => self.comments.fresh.take(),
        };
        let comments = self.comments.get(&tab.path);
        let fresh = fresh.filter(|id| comments.iter().any(|comment| comment.sent == *id));
        let height = ui.available_height();
        if fresh.is_some() {
            // Room to read it. A taller panel stays as it is.
            let id = ui.scope_id().with_salt(egui::IdSalt::new("comments"));
            let low = egui::PanelState::load(ui.ctx(), id)
                .is_some_and(|state| state.outer_rect.height() < height * 0.5);
            if low {
                ui.ctx()
                    .data_mut(|data| data.remove::<egui::PanelState>(id));
            }
        }
        let fill = theme::side_fill(ui.visuals());
        let panel = if comments.is_empty() {
            egui::Panel::bottom("no comments")
                .resizable(false)
                .exact_size(40.0)
        } else if beside.is_some() {
            egui::Panel::bottom("comments beside")
                .resizable(false)
                .exact_size(62.0)
        } else {
            let most = (height * 0.65).max(91.0);
            egui::Panel::bottom("comments")
                .resizable(true)
                .default_size(if fresh.is_some() {
                    (height * 0.5).min(most)
                } else {
                    (height * 0.34).clamp(150.0_f32.min(most), 260.0)
                })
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
        // An agent cannot read a text that is no file.
        let sessions = if tab.has_file() {
            self.comments.link.sessions_for(&tab.path)
        } else {
            Default::default()
        };
        let panel = panel
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(14, 2)),
            )
            .show(ui, |ui| {
                show_list(
                    ui,
                    comments,
                    removed,
                    copied,
                    unsaved,
                    &sessions,
                    (beside.is_none(), fresh.as_deref()),
                )
            });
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
            Action::Open => {}
            Action::Whole => {
                self.comments.picked = None;
                self.add_comment(ctx);
            }
            Action::Go(index) | Action::Edit(index) => {
                let Some(comment) = comments.get(index) else {
                    return;
                };
                self.comments.front = Some(Note::Comment(index));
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
                        seen: false,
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
            Action::Send(index) => {
                let (sessions, _) = self.comments.link.sessions_for(&path);
                let Some(session) = sessions.get(index) else {
                    return;
                };
                // All of them again once each was sent: a message can get
                // lost.
                let again = !comments.iter().any(Comment::unsent);
                let mut message = Vec::new();
                for comment in comments.iter_mut() {
                    if comment.unsent() || again && comment.unanswered() && !comment.changed {
                        comment.sent = agent_link::new_id();
                        comment.copied = true;
                        message.push(comment.clone());
                    }
                }
                let message = Message {
                    document: tab.location(),
                    text: request(&message, &format!("`{}`", tab.location())),
                    comments: message.into_iter().map(|comment| comment.sent).collect(),
                };
                match agent_link::send(session, &message) {
                    Ok(()) => self.comments.set(&path, comments),
                    Err(error) => {
                        self.error_message = Some(format!("The comments were not sent: {error}"));
                    }
                }
            }
            Action::PutBack => {
                if let Some(mut removed) = self.comments.removed.take() {
                    // The text may have changed since they were removed.
                    for comment in &mut removed.comments {
                        if let Some(place) = &mut comment.place {
                            if comment.changed {
                                place.relocate_changed(&tab.content);
                            } else {
                                comment.changed = !place.relocate(&tab.content);
                            }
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
    (sessions, clear): &(Vec<Session>, bool),
    // With the rows, and which of them to scroll to.
    (rows, fresh): (bool, Option<&str>),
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
                        _ if room < 430.0 && (changed > 0 || removed.is_some()) => {
                            count.to_string()
                        }
                        1 => "1 comment".to_owned(),
                        _ => format!("{count} comments"),
                    };
                    ui.strong(words);
                    let answered = comments
                        .iter()
                        .filter(|comment| !comment.answers.is_empty());
                    let answered = answered.count();
                    if answered > 0 && room >= 520.0 {
                        ui.label(format!("{answered} answered"));
                    }
                    if changed > 0 {
                        theme::changed_badge(ui, &format!("{changed} changed"));
                    }
                }
            }
            if !comments.is_empty() {
                // With every comment dealt with there is nothing to send.
                if changed < comments.len() {
                    let sends = send_button(ui, comments, sessions, *clear, unsaved);
                    action = action.or(sends);
                    let name = match (copied, sessions.is_empty()) {
                        (true, _) => "Copied ✓",
                        (false, true) => "Copy for AI",
                        (false, false) => "Copy",
                    };
                    let button = if sessions.is_empty() {
                        crate::main_button(ui, name)
                    } else {
                        egui::Button::new(name)
                    };
                    let button = button.min_size(egui::vec2(92.0, 0.0));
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
            let fits = room >= 520.0 || (room >= 430.0 || changed == 0) && sessions.is_empty();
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
    let waits = comments.iter().any(Comment::unanswered);
    if !unsaved && !sessions.is_empty() && waits && !comments.iter().any(Comment::unsent) {
        // A session does not say whether it lets a program start it.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let small = |text: &str| egui::RichText::new(text).small();
            ui.label(small("Sent. If Claude Code does not start, type").weak());
            ui.label(small(ASK_TO_READ).strong());
            ui.label(small("there.").weak());
            let copy = ui.small_button("Copy Words");
            if copy.on_hover_text("Copy “read my comments”").clicked() {
                ui.ctx().copy_text(ASK_TO_READ.to_owned());
            }
        });
    } else {
        let hint = if unsaved {
            "Save first (Ctrl+S): your AI reads the file, not this window."
        } else if sessions.is_empty() {
            "Paste them into your AI chat. A comment is marked Changed when its text changes."
        } else {
            "Claude Code is connected. Its answers appear at each comment."
        };
        ui.label(egui::RichText::new(hint).small().weak());
    }
    if !rows {
        return action;
    }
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
                    let row = ui.vertical(|ui| show_comment(ui, index, comment));
                    action = row.inner.or(action);
                    if fresh == Some(comment.sent.as_str()) {
                        row.response.scroll_to_me(Some(egui::Align::Min));
                    }
                });
            }
        });
    action
}

/// The button that sends the comments, or the menu to pick a session.
fn send_button(
    ui: &mut egui::Ui,
    comments: &[Comment],
    sessions: &[Session],
    clear: bool,
    unsaved: bool,
) -> Option<Action> {
    let new = comments.iter().any(Comment::unsent);
    let due = comments
        .iter()
        .any(|comment| comment.unanswered() && !comment.changed);
    if sessions.is_empty() || !(new || due) {
        return None;
    }
    let mut action = None;
    let name = match (new, clear) {
        (true, true) => "Send to AI",
        (true, false) => "Send to AI…",
        (false, true) => "Send Again",
        (false, false) => "Send Again…",
    };
    let button = if new {
        crate::main_button(ui, name)
    } else {
        egui::Button::new(name)
    };
    ui.add_enabled_ui(!unsaved, |ui| {
        if clear {
            let sent = ui.add(button).on_hover_text(format!(
                "Send to the Claude Code session in {}",
                sessions[0].folder.display()
            ));
            if sent.clicked() {
                action = Some(Action::Send(0));
            }
            return;
        }
        egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            crate::menu_rows(ui);
            ui.weak(egui::RichText::new("Which Claude Code session?").small());
            ui.separator();
            for (index, session) in sessions.iter().enumerate() {
                let name = session.name();
                let twice = sessions.iter().filter(|other| other.name() == name).count() > 1;
                let name = if twice {
                    session.folder.display().to_string()
                } else {
                    name
                };
                let row = ui.push_id(index, |ui| ui.button(name)).inner;
                if row
                    .on_hover_text(session.folder.display().to_string())
                    .clicked()
                {
                    action = Some(Action::Send(index));
                    ui.close();
                }
            }
        });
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
                    let quote = comment
                        .was()
                        .unwrap_or_else(|| format!("“{}”", comment.shown));
                    let quote = egui::RichText::new(quote).weak();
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
    if comment.unanswered() {
        ui.weak("Sent, no answer yet");
    }
    for answer in &comment.answers {
        let shown = ui.horizontal_top(|ui| {
            ui.add_space(10.0);
            ui.strong("AI:");
            ui.add(egui::Label::new(answer).wrap());
        });
        let rect = shown.response.rect;
        let color = ui.visuals().hyperlink_color;
        let line = egui::Stroke::new(2.0, color);
        ui.painter().vline(rect.left() + 2.0, rect.y_range(), line);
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
            sent: String::new(),
            answers: Vec::new(),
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
        // What replaced it is marked.
        let monday = monday.place.as_ref().unwrap();
        assert_eq!(&new[monday.range.clone()], "Friday");
        assert_eq!(monday.now, "Friday");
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
    fn what_replaced_a_commented_text_is_found() {
        let there = |old: &str, text: &str, new: &str| {
            let at = old.find(text).unwrap();
            let mut place = Place::new(old, at..at + text.len());
            let done = place.follow(&TextChange::new(old, new), old, new, true);
            assert!(done);
            let found = new[place.range.clone()].to_owned();
            // Found again after a restart, also when it moved.
            let mut later = place.clone();
            later.relocate_changed(&format!("Above.\n\n{new}"));
            assert_eq!(later.range.len(), place.range.len());
            assert_eq!(later.now, place.now);
            assert_eq!(later.text, text);
            found
        };
        let list = "Intro.\n\n1. First\n2. Second\n\nEnd.\n";
        assert_eq!(
            there(list, "Second", &list.replace("Second", "Third")),
            "Third"
        );
        // Written anew.
        let anew = "Intro.\n\nSomething else.\n\nEnd.\n";
        assert_eq!(
            there("Intro.\n\nWe ship now.\n\nEnd.\n", "ship", anew),
            "Something else"
        );
        // The answer stands beside it.
        assert_eq!(there("We ship.\n", "ship", "We ship on Friday.\n"), "ship");
        // Taken out: the word, and the whole paragraph.
        assert_eq!(there("We ship now.\n", "now", "We ship.\n"), "We ship.");
        assert_eq!(
            there("One.\n\nTwo.\n\nEnd.\n", "Two.", "One.\n\nEnd.\n"),
            ""
        );
    }

    #[test]
    fn notes_beside_the_text_make_room_for_each_other() {
        // Apart, each at its text.
        assert_eq!(
            stack(&[(0.0, 50.0), (200.0, 50.0)], None, 900.0),
            [0.0, 200.0]
        );
        let close = [(100.0, 50.0), (110.0, 50.0), (400.0, 50.0)];
        assert_eq!(stack(&close, None, 900.0), [100.0, 154.0, 400.0]);
        // The one in front at its text, the one before it further up.
        assert_eq!(stack(&close, Some(1), 900.0), [56.0, 110.0, 400.0]);
        // None below the end of the document or above its start.
        assert_eq!(stack(&close, None, 420.0), [100.0, 154.0, 370.0]);
        assert_eq!(
            stack(&[(0.0, 50.0), (0.0, 50.0)], Some(1), 900.0),
            [0.0, 54.0]
        );
        assert!(stack(&[], Some(3), 900.0).is_empty());
    }

    #[test]
    fn only_notes_after_the_one_pointed_at_make_room_for_its_buttons() {
        let notes = [(0.0, 40.0), (44.0, 40.0), (88.0, 40.0), (300.0, 40.0)];
        let mut ys = vec![0.0, 44.0, 88.0, 300.0];
        make_room_below(&mut ys, &notes, 1, 60.0);
        assert_eq!(ys, [0.0, 44.0, 104.0, 300.0]);
        // The last one has nothing below it.
        make_room_below(&mut ys, &notes, 3, 60.0);
        assert_eq!(ys, [0.0, 44.0, 104.0, 300.0]);
    }

    #[test]
    fn notes_make_way_for_a_wide_table() {
        let table = [(200.0, 500.0)];
        // One stays above it, one that would reach into it moves up, the one
        // beside its end goes below, and the next after that.
        let mut ys = [20.0, 170.0, 480.0, 505.0];
        clear_of(&mut ys, &[50.0; 4], &table);
        assert_eq!(ys, [20.0, 141.0, 509.0, 563.0]);
        // No room above: below, though that is farther.
        let mut ys = [100.0, 170.0];
        clear_of(&mut ys, &[50.0; 2], &table);
        assert_eq!(ys, [100.0, 509.0]);
    }

    #[test]
    fn notes_take_the_margin_and_only_then_the_texts_room() {
        let pane =
            |width| egui::Rect::from_min_size(egui::pos2(10.0, 0.0), egui::vec2(width, 500.0));
        assert_eq!(Beside::width(700.0, PageWidth::Normal), None);
        // Room enough beside a centred column: it stays.
        let wide = Beside::new(pane(1600.0), PageWidth::Normal, NOTE_WIDTH);
        assert_eq!((wide.room, wide.column), (0.0, 672.0));
        assert_eq!(wide.x.min, 10.0 + 464.0 + 672.0 + NOTE_GAP);
        // The column moves, then narrows.
        for (width, column) in [(1100.0, 672.0), (900.0, 602.0)] {
            let note = Beside::width(width, PageWidth::Normal).unwrap();
            let beside = Beside::new(pane(width), PageWidth::Normal, note);
            assert_eq!((beside.column, beside.room), (column, note + NOTE_GAP));
            assert!(beside.x.max <= 10.0 + width - NOTE_EDGE);
        }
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
