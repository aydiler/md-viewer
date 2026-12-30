// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing one block in place (devlog 241), in Edit mode (devlog 272).
//!
//! A click on a paragraph, list or other top-level block opens it as its
//! Markdown, where it stands: the renderer leaves a gap as tall as the text
//! (`BlockGap`) and the editor is drawn there. `Tab::content` holds the draft
//! at every moment, so unsaved-edit prompts, saving and exporting see it; the
//! preview goes on showing the text from before (`Tab::shown_text`) until
//! the block closes. Closing writes the file at once when nothing else in it
//! was unsaved, as ticking a checkbox does.

use std::fs;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use eframe::egui::{self, text_selection::LabelSelectionState};
use egui_commonmark_extended::{BlockGap, BlockPick, ScrollAnchor};

use crate::{
    edit_text::{block_indent, is_table, CodeStyle, EditorText},
    md_edit,
    page_select::{Clicks, PageSelection, Press},
    reload_diff::TextChange,
    OnDisk, ReloadAnchor, SaveFlash, Tab,
};

/// Undo steps kept per document.
const UNDO_CAP: usize = 100;
/// A click that brings the window to the front is not one on the text.
const FOCUS_GRACE: f64 = 0.3;
/// Room kept between the caret and the pane's top or bottom edge.
const CARET_MARGIN: f32 = 12.0;
/// Room for the caret after a table's longest row.
const CARET_ROOM: f32 = 8.0;
/// A table that scrolls sideways has at least this much around its text, the
/// lower half for the scroll bar.
const TABLE_SLACK: f32 = 24.0;
/// How many frames a block opened out of view is waited for.
const SEEK_FRAMES: u8 = 20;

/// A block that goes out of view this soon (seconds) after a turn of the
/// wheel was scrolled away.
const SCROLL_REST: f32 = 0.5;

/// Where the caret goes when a block opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Caret {
    /// At a byte of the document.
    At(usize),
    /// With the text between two bytes of the document selected.
    Range(usize, usize),
    Start,
    End,
}

/// The block open in place.
pub(crate) struct BlockEdit {
    /// The block's source start in the text the preview shows.
    gap: usize,
    /// The hash of the text it was opened in.
    opened_on: u64,
    /// Where its text ended there.
    end: usize,
    /// The draft's bytes in `Tab::content`.
    range: Range<usize>,
    draft: String,
    /// The block as it was opened.
    original: String,
    /// The file held the document's text when the block opened.
    clean: bool,
    id: egui::Id,
    /// The caret's byte in the draft, or the bytes selected, until placed.
    caret: Option<Range<usize>>,
    clicked: Option<OpeningClick>,
    had_focus: bool,
    /// The caret was on the text's first or last row last frame, so Up or
    /// Down there leads to the block above or below.
    first_row: bool,
    last_row: bool,
    /// The gap's size.
    width: f32,
    height: f32,
    /// What the text is short of the block's height as it was drawn: a
    /// quote's or a table's padding. The text around stays put.
    slack: f32,
    /// How far below this block the next one started, and that one's source
    /// start, until `slack` is known.
    was: Option<(usize, f32)>,
    /// Frames since it opened, or was lost, without the gap in view; `None`
    /// once seen.
    seeking: Option<u8>,
    /// How far below the pane's top it was last drawn.
    seen_at: Option<f32>,
    /// Its frame on screen, past the text for a wide table.
    frame: egui::Rect,
}

/// The click that opened a block. The text may have moved since, away from
/// under the pointer: a double click still takes the word it was on.
struct OpeningClick {
    /// Where in the draft it was.
    at: usize,
    pos: egui::Pos2,
    /// When the last press there was.
    time: f64,
    /// Presses since.
    more: u8,
}

impl OpeningClick {
    /// How far apart the clicks of a double click may be.
    const REACH: f32 = 6.0;

    /// Note a press. `false` when it is not one more click at the same place.
    fn goes_on(&mut self, ui: &egui::Ui) -> bool {
        let delay = ui
            .ctx()
            .options(|options| options.input_options.max_double_click_delay);
        ui.input(|i| {
            if !i.pointer.primary_pressed() {
                return !i.pointer.is_decidedly_dragging() && !i.events.iter().any(is_key_press);
            }
            let near = i
                .pointer
                .interact_pos()
                .is_some_and(|pos| pos.distance(self.pos) < Self::REACH);
            // A pass the frame runs again sees the same press.
            if i.time > self.time {
                self.more += 1;
            }
            // From release to press; `time` is when it was pressed.
            let soon = i.time - self.time < 1.5 * delay;
            self.time = i.time;
            near && soon && i.modifiers.is_none()
        })
    }

    /// What a double or triple click there selects in `draft`.
    fn selected(&self, draft: &str) -> Option<Range<usize>> {
        let line = draft[..self.at].rfind('\n').map_or(0, |at| at + 1)
            ..draft[self.at..]
                .find('\n')
                .map_or(draft.len(), |len| self.at + len);
        match self.more {
            0 => None,
            1 => Some(word_around(
                &draft[line.clone()],
                self.at - line.start,
                line.start,
            )),
            _ => Some(line),
        }
    }
}

/// The word of `line` at byte `at`, as egui finds it, with `start` added.
fn word_around(line: &str, at: usize, start: usize) -> Range<usize> {
    use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
    let cursor = egui::text::CCursor::new(crate::byte_to_char_index(line, at));
    let byte =
        |cursor: egui::text::CCursor| start + crate::char_index_to_byte(line, cursor.index.into());
    byte(ccursor_previous_word(line, cursor))..byte(ccursor_next_word(line, cursor))
}

/// The open block as the keys and drags that leave it need it.
pub(crate) struct BlockState {
    pub(crate) id: egui::Id,
    /// Where the selection in it began, or the caret, in the document.
    pub(crate) anchor: usize,
    /// All of its text is selected.
    pub(crate) all: bool,
    /// Nothing is typed yet.
    pub(crate) untouched: bool,
    pub(crate) first_row: bool,
    pub(crate) last_row: bool,
}

impl BlockEdit {
    pub(crate) fn id(&self) -> egui::Id {
        self.id
    }

    /// The characters `part` of the draft.
    #[cfg(test)]
    pub(crate) fn draft_part(&self, part: Range<usize>) -> String {
        let chars = self.draft.chars();
        chars.skip(part.start).take(part.len()).collect()
    }

    #[cfg(test)]
    pub(crate) fn text_height(&self) -> f32 {
        self.height - self.slack
    }

    /// The byte of the draft the caret is at, or will be.
    fn caret_byte(&self, ctx: &egui::Context) -> Option<usize> {
        if let Some(caret) = &self.caret {
            return Some(caret.end);
        }
        let range = egui::TextEdit::load_state(ctx, self.id)?
            .cursor
            .char_range()?;
        Some(crate::char_index_to_byte(
            &self.draft,
            range.primary.index.into(),
        ))
    }

    /// Its frame on screen.
    pub(crate) fn frame(&self) -> egui::Rect {
        self.frame
    }
}

/// One change made in place: `before` was replaced by `after` at `start`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Change {
    pub(crate) start: usize,
    pub(crate) before: String,
    pub(crate) after: String,
}

impl Change {
    pub(crate) fn apply(&self, text: &mut String) -> bool {
        let range = self.start..self.start + self.before.len();
        let fits = text.get(range.clone()) == Some(self.before.as_str());
        if fits {
            text.replace_range(range, &self.after);
        }
        fits
    }

    pub(crate) fn reversed(&self) -> Self {
        Self {
            start: self.start,
            before: self.after.clone(),
            after: self.before.clone(),
        }
    }

    /// Where byte `at` of the text before is after the change.
    pub(crate) fn map(&self, at: usize) -> usize {
        if at >= self.start + self.before.len() {
            at - self.before.len() + self.after.len()
        } else {
            at.min(self.start + self.after.len())
        }
    }
}

/// What to do when an edit waiting to be saved and the file's new text
/// changed the same place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveWanted {
    /// Say so in the error bar: the block was only left.
    Quietly,
    /// Ask which one to keep: Ctrl+S.
    Asking,
}

/// Undo and redo steps on their way to another text.
#[derive(Default)]
pub(crate) struct Steps {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

/// At most this much text is looked through to carry steps over: each takes
/// a pass over the whole document.
const CARRY_BYTES: usize = 20_000_000;

/// `steps`, the last one first to be taken `back` (or made again), moved
/// from the text `old` to `new`.
fn carried(steps: &[Change], back: bool, old: &str, new: &str) -> Vec<Change> {
    let mut texts = (old.to_owned(), new.to_owned());
    let mut kept = Vec::new();
    let most = (CARRY_BYTES / old.len().max(1)).max(1);
    for step in steps.iter().rev().take(most) {
        let step = if back { step.reversed() } else { step.clone() };
        let place = TextChange::new(&texts.0, &texts.1).map(step.start);
        let moved = Change {
            start: place.offset,
            ..step.clone()
        };
        if !place.exact || !step.apply(&mut texts.0) || !moved.apply(&mut texts.1) {
            break;
        }
        kept.push(if back { moved.reversed() } else { moved });
    }
    kept.reverse();
    kept
}

/// What a tab keeps for editing in place.
#[derive(Default)]
pub(crate) struct InPlace {
    pub(crate) block: Option<BlockEdit>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// The hash of the text the steps fit: `content` after the last one.
    /// Any other edit since, and they are dropped.
    steps_fit: u64,
    /// The file changed on disk while the tab held unsaved edits, so it was
    /// not reloaded. Once nothing is unsaved it is (`take_missed_reload`).
    pub(crate) missed_reload: bool,
    /// The outline, links and word count wait for a parse of the new text.
    parse_wanted: bool,
    /// Keys pressed after an ↑ or ↓ that left a block, in the same frame:
    /// they belong to the block it leads to, once that has the keyboard.
    pub(crate) held: Vec<egui::Event>,
    /// The text selected over the page's blocks (devlog 274).
    pub(crate) selection: Option<PageSelection>,
    /// The press the pointer still holds down.
    pub(crate) press: Option<Press>,
    /// A block to open at the next pass, on the text a removal left.
    pub(crate) open_next: Option<usize>,
    /// The selection goes on into the next block (or the one before).
    pub(crate) extend_next: Option<bool>,
    /// Blocks opened so far: each gets its own `TextEdit` state.
    opened: u64,
    /// What went wrong saving, for the error bar.
    error: Option<String>,
    /// The edits wait to be merged with what another program wrote to the
    /// file (devlog 300): until no block is open and it is done writing.
    pub(crate) save_wanted: Option<SaveWanted>,
    /// Since when that is waited for.
    pub(crate) writing_since: Option<Instant>,
    /// Last frame showed an open menu.
    pub(crate) busy: bool,
    /// The press now down only dismissed something.
    pub(crate) ignore_click: bool,
    window_focused: bool,
    window_focused_at: f64,
    pub(crate) clicks: Clicks,
}

/// The bytes of the block at `span` that the editor shows: whole lines
/// (an indented code block's span starts after its indentation) without the
/// line breaks that end it.
fn text_range(text: &str, span: Range<usize>) -> Range<usize> {
    let line = text[..span.start].rfind('\n').map_or(0, |at| at + 1);
    let start = if text[line..span.start].trim().is_empty() {
        line
    } else {
        span.start
    };
    let len = text[start..span.end].trim_end().len();
    start..start + len
}

/// Whether the line `next`, right below `block`, starts a block of its own
/// there, as after a heading, and does not go on with `block`'s text.
fn stands_apart(block: &str, next: &str) -> bool {
    use pulldown_cmark::{Event, Options, Parser};
    let text = format!("{block}\n{next}\n");
    let mut depth = 0_usize;
    Parser::new_ext(&text, Options::all())
        .into_offset_iter()
        .any(|(event, span)| {
            let top = depth == 0;
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => {
                    depth -= 1;
                    return false;
                }
                _ => {}
            }
            top && span.start > block.len()
        })
}

/// What closing a block makes of its draft: the change to `text`, in which
/// the draft is at `range`. Blank lines at its end go. An emptied block goes
/// with the blank lines after it. A next line that stood apart from the block
/// and would now go on with its text (a heading made a paragraph) is kept
/// apart by a blank line.
pub(crate) fn closing_change(text: &str, range: Range<usize>, original: &str) -> Change {
    let draft = &text[range.clone()];
    let rest = &text[range.end..];
    let kept = draft.trim_end();
    if kept.is_empty() {
        // Blank lines, not the indentation of the text after them.
        let blank = rest.len() - rest.trim_start().len();
        let next = if blank == rest.len() {
            blank
        } else {
            rest[..blank].rfind('\n').map_or(0, |at| at + 1)
        };
        let (start, end) = if next == rest.len() && range.start > 0 {
            // The last block: the text before it ends the file.
            let before = text[..range.start].trim_end_matches(['\n', '\r']).len();
            let line_break = if text[before..].starts_with("\r\n") {
                2
            } else {
                1
            };
            ((before + line_break).min(range.start), text.len())
        } else {
            (range.start, range.end + next)
        };
        return Change {
            start,
            before: text[start..end].to_owned(),
            after: String::new(),
        };
    }
    let mut after = kept.to_owned();
    let below = rest.trim_start_matches([' ', '\t']);
    let line_break = if below.starts_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let next = below
        .strip_prefix(line_break)
        .and_then(|below| below.lines().next())
        .filter(|next| !next.trim().is_empty());
    if next.is_some_and(|next| stands_apart(original, next) && !stands_apart(kept, next)) {
        after.push_str(line_break);
    }
    Change {
        start: range.start,
        before: draft.to_owned(),
        after,
    }
}

fn plain_key(ui: &egui::Ui, key: egui::Key) -> bool {
    ui.input(|i| i.events.iter().any(|event| is_plain(event, key)))
}

fn is_plain(event: &egui::Event, key: egui::Key) -> bool {
    matches!(event, egui::Event::Key { key: k, pressed: true, modifiers, .. }
        if *k == key && modifiers.is_none())
}

/// Take what types or moves the caret out of `events` from `from` on. Chords
/// stay: the app's shortcuts have seen them already.
pub(crate) fn take_typing(events: &mut Vec<egui::Event>, from: usize) -> Vec<egui::Event> {
    let (typing, others): (Vec<_>, Vec<_>) = events
        .split_off(from.min(events.len()))
        .into_iter()
        .partition(types);
    events.extend(others);
    typing
}

/// Whether `event` types text: a key pressed without Ctrl, Alt or Command
/// (Shift alone may be held), pasted text, or text from an input method.
pub(crate) fn types(event: &egui::Event) -> bool {
    match event {
        egui::Event::Key {
            modifiers,
            pressed: true,
            ..
        } => !modifiers.any() || modifiers.shift_only(),
        egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_) => true,
        _ => false,
    }
}

/// The error bar's text when an edit was not written because another program
/// changed the same place in the file. It goes away once the reader said
/// which version stays.
pub(crate) fn changed_on_disk_message(path: &Path) -> String {
    format!(
        "{} changed on disk in the same place; your edit is not saved (Ctrl+S asks which version to keep)",
        path.display()
    )
}

/// Take every key from the frame's events, shortcuts too: for a block that is
/// out of view for a moment. The app's own shortcuts have had them by then.
fn take_keys(events: &mut Vec<egui::Event>) -> Vec<egui::Event> {
    let (keys, others) = std::mem::take(events).into_iter().partition(|event| {
        matches!(
            event,
            egui::Event::Key { .. }
                | egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Copy
                | egui::Event::Cut
                | egui::Event::Ime(_)
        )
    });
    *events = others;
    keys
}

impl Tab {
    /// The gap the preview leaves for the block being edited, as tall as
    /// its text. Called before the preview's pass.
    pub(crate) fn block_gap(
        &mut self,
        ui: &egui::Ui,
        editor_text: &mut EditorText,
        column: f32,
        code: &CodeStyle,
    ) -> Option<BlockGap> {
        let block = self.in_place.block.as_mut()?;
        if block.width <= 0.0 {
            block.width = column;
        }
        editor_text.breaks.open(block.id);
        // Not under a pressed pointer, where the text would move away.
        if ui.input(|i| !i.pointer.any_down()) || block.caret.is_some() {
            editor_text.set_caret(block.caret_byte(ui.ctx()));
        }
        let text = editor_text.layout_block(ui, &block.draft, block.width, code, &self.cache);
        let scrolls = text.size().x > block.width;
        let text = text.size().y;
        if scrolls && is_table(&block.draft) {
            block.slack = block.slack.max(TABLE_SLACK);
        }
        block.height = text + block.slack;
        Some(BlockGap {
            source: block.gap,
            height: block.height,
            empty: match is_table(&block.draft) {
                true => (block.slack - TABLE_SLACK / 2.0).max(0.0),
                false => 0.0,
            },
        })
    }

    /// Open the top-level block `pick` finds from byte `source` of the
    /// document. Returns whether one did.
    pub(crate) fn open_block(&mut self, source: usize, pick: BlockPick, caret: Caret) -> bool {
        if !self.is_editing() {
            return false;
        }
        self.close_block();
        if self.content.trim().is_empty() {
            return self.open_blank();
        }
        let Some(span) = self.cache.top_level_block(self.id, source, pick) else {
            return false;
        };
        let next = self.next_block_below(&span);
        self.open_span(span, caret, next)
    }

    /// Open a block in a document without text. The page needs one to leave
    /// the gap for, so it shows a space that is none in Markdown.
    fn open_blank(&mut self) -> bool {
        let opened = self.open_span(0..0, Caret::Start, None);
        if opened {
            self.shown_text = Some("\u{a0}\n".to_owned());
            self.preview_takes_content();
        }
        opened
    }

    /// The block after `block` and how far below it it starts,
    /// as last laid out.
    fn next_block_below(&mut self, block: &Range<usize>) -> Option<(usize, f32)> {
        let next = self.cache.top_level_block(
            self.id,
            block.end.max(block.start + 1),
            BlockPick::After,
        )?;
        let top = |at| self.cache.measured_block_top(self.id, at);
        Some((next.start, top(next.start)? - top(block.start)?))
    }

    /// Open the block at `span` of `content`, which the preview shows, or
    /// will at its next pass.
    fn open_span(&mut self, span: Range<usize>, caret: Caret, was: Option<(usize, f32)>) -> bool {
        if self.content.get(span.clone()).is_none() {
            return false;
        }
        if self.refuses_edits() {
            return false;
        }
        self.clear_page_selection();
        let gap = span.start;
        let range = text_range(&self.content, span);
        let draft = self.content[range.clone()].to_owned();
        let inside = |at: usize| {
            let at = at.clamp(range.start, range.end) - range.start;
            (0..=at)
                .rev()
                .find(|&at| draft.is_char_boundary(at))
                .unwrap_or(0)
        };
        let at = match caret {
            Caret::At(at) => inside(at)..inside(at),
            Caret::Range(from, to) => inside(from)..inside(to),
            Caret::Start => 0..0,
            Caret::End => draft.len()..draft.len(),
        };
        self.in_place.opened += 1;
        self.in_place.block = Some(BlockEdit {
            gap,
            original: draft.clone(),
            opened_on: egui::util::hash(&self.content),
            end: range.end,
            range,
            clean: !self.has_unsaved_edits(),
            id: self.id.with(("block-edit", self.in_place.opened)),
            caret: Some(at),
            clicked: None,
            draft,
            had_focus: false,
            first_row: false,
            last_row: false,
            width: 0.0,
            height: 0.0,
            slack: 0.0,
            was,
            seeking: Some(0),
            seen_at: None,
            frame: egui::Rect::NOTHING,
        });
        self.edit_assist = md_edit::EditorAssist::default();
        self.shown_text = Some(self.content.clone());
        true
    }

    /// Whether the file cannot be edited here: it is shown with a stand-in
    /// for the bytes that are not UTF-8 text, and saving would write those
    /// over them.
    pub(crate) fn refuses_edits(&mut self) -> bool {
        let refuses = self.saved_content.contains('\u{fffd}')
            && fs::read(&self.path).is_ok_and(|bytes| std::str::from_utf8(&bytes).is_err());
        if refuses {
            self.in_place.error = Some(format!(
                "{} is not UTF-8 text, so it cannot be edited here",
                self.path.display()
            ));
        }
        refuses
    }

    /// The open block's keyboard state, for keys and drags that leave it.
    pub(crate) fn block_state(&self, ctx: &egui::Context) -> Option<BlockState> {
        let block = self.in_place.block.as_ref()?;
        let range = egui::TextEdit::load_state(ctx, block.id)?
            .cursor
            .char_range()?;
        let byte = |cursor: egui::text::CCursor| {
            crate::char_index_to_byte(&block.draft, cursor.index.into())
        };
        let (from, to) = (byte(range.primary), byte(range.secondary));
        Some(BlockState {
            id: block.id,
            anchor: block.range.start + to,
            all: from.min(to) == 0 && from.max(to) == block.draft.len(),
            untouched: block.draft == block.original,
            first_row: block.first_row,
            last_row: block.last_row,
        })
    }

    /// Where among the frame's events the Esc is that leaves the open block,
    /// if `then` is pressed after it and nothing was typed before it.
    pub(crate) fn esc_before(
        &self,
        ctx: &egui::Context,
        then: impl Fn(&egui::Event) -> bool,
    ) -> Option<usize> {
        let block = self.in_place.block.as_ref()?;
        if !block.had_focus || self.edit_assist.menu_open() {
            return None;
        }
        ctx.input(|i| {
            let esc = i
                .events
                .iter()
                .position(|event| is_plain(event, egui::Key::Escape))?;
            let typed =
                |event: &egui::Event| matches!(event, egui::Event::Text(_) | egui::Event::Paste(_));
            let (before, after) = i.events.split_at(esc);
            (!before.iter().any(typed) && after.iter().any(then)).then_some(esc)
        })
    }

    pub(crate) fn block_has_focus(&self, ctx: &egui::Context) -> bool {
        self.in_place
            .block
            .as_ref()
            .is_some_and(|block| ctx.memory(|m| m.has_focus(block.id)))
    }

    /// Keys typed are on their way into a block: one is about to open, or the
    /// open one has no keyboard yet.
    pub(crate) fn keys_pending(&self) -> bool {
        self.in_place.open_next.is_some() || !self.in_place.held.is_empty()
    }

    /// Whether the open block is out of view for a moment and has no keyboard:
    /// the keys are still meant for it, not for the page (devlog 278).
    /// So is one about to open.
    pub(crate) fn block_seeks(&self) -> bool {
        self.keys_pending()
            || self
                .in_place
                .block
                .as_ref()
                .is_some_and(|block| !block.had_focus && block.seen_at.is_some())
    }

    pub(crate) fn can_undo_in_place(&self) -> bool {
        !self.in_place.undo.is_empty() && self.in_place.steps_fit == egui::util::hash(&self.content)
    }

    /// `change` was made to the text: the page shows it and the file is
    /// written.
    pub(crate) fn took_change(&mut self, change: &Change, clean: bool) {
        self.map_marks(change);
        self.preview_takes_content();
        self.outline_stale = true;
        self.in_place.parse_wanted = true;
        self.write_in_place(clean);
    }

    /// End editing in place and keep what was typed: the preview shows it,
    /// and the file is written unless something else in it was unsaved.
    pub(crate) fn close_block(&mut self) {
        self.close_block_with();
    }

    pub(crate) fn edits_block(&self) -> bool {
        self.in_place.block.is_some()
    }

    /// [`Self::close_block`], giving the change from the text the preview
    /// showed.
    pub(crate) fn close_block_with(&mut self) -> Option<Change> {
        let block = self.in_place.block.take()?;
        self.shown_text = None;
        if block.draft == block.original {
            if block.original.is_empty() {
                // Opened by `open_blank`.
                self.preview_takes_content();
            }
            let none = Change {
                start: block.gap,
                before: String::new(),
                after: String::new(),
            };
            self.anchor_below(block.gap, &none);
            // Saved with a change that was taken back since.
            self.write_in_place(block.clean);
            return None;
        }
        // The draft is in `content` already: what is left is its end.
        let closing = closing_change(&self.content, block.range.clone(), &block.original);
        closing.apply(&mut self.content);
        // The whole change, from the text before the block was opened.
        let lead = block.range.start - closing.start;
        let draft_end = closing.start + closing.before.len();
        let trail = &closing.before[closing.before.len() - (draft_end - block.range.end)..];
        let whole = Change {
            start: closing.start,
            before: format!("{}{}{trail}", &closing.before[..lead], block.original),
            after: closing.after.clone(),
        };
        // The reader's text stays put when what is above it changed height.
        self.anchor_below(block.gap, &whole);
        self.preview_takes_content();
        self.outline_stale = true;
        self.in_place.parse_wanted = true;
        if whole.before != whole.after {
            self.record_step(block.opened_on, whole.clone());
        }
        self.map_marks(&whole);
        self.write_in_place(block.clean);
        Some(whole)
    }

    /// Keep `change`, made to the text with the hash `before`, for Ctrl+Z.
    pub(crate) fn record_step(&mut self, before: u64, change: Change) {
        if self.in_place.steps_fit != before {
            self.in_place.undo.clear();
        }
        self.in_place.redo.clear();
        self.in_place.undo.push(change);
        if self.in_place.undo.len() > UNDO_CAP {
            self.in_place.undo.remove(0);
        }
        self.in_place.steps_fit = egui::util::hash(&self.content);
    }

    /// The bars of the last live reload stay at their text.
    fn map_marks(&mut self, change: &Change) {
        for mark in &mut self.change_marks {
            *mark = change.map(mark.start)..change.map(mark.end).max(change.map(mark.start));
        }
        self.change_cursor = self.change_cursor.map(|at| change.map(at));
        self.cache.set_change_marks(self.change_marks.clone());
    }

    /// Ctrl+S wrote the file: what is typed from here on is all there is to
    /// write when the block closes.
    pub(crate) fn saved_in_place(&mut self) {
        if let Some(block) = self.in_place.block.as_mut() {
            block.clean = true;
        }
    }

    /// Whether to reload the file now: it changed while edits were unsaved,
    /// and none are any more.
    pub(crate) fn take_missed_reload(&mut self) -> bool {
        !self.edits_block()
            && !self.has_unsaved_edits()
            && std::mem::take(&mut self.in_place.missed_reload)
    }

    /// Keep the preview's top text in place when it is below the block at
    /// `changed`, whose height changes.
    fn anchor_below(&mut self, changed: usize, change: &Change) {
        if self.reload_anchor.is_some() || self.scroll_offset <= 0.0 {
            return;
        }
        if let Some((source, delta)) = self.preview_top().filter(|(at, _)| *at > changed) {
            self.reload_anchor = Some(ReloadAnchor {
                anchor: ScrollAnchor::Source {
                    source: change.map(source),
                    delta,
                },
                base: None,
            });
        }
    }

    /// Write the file after a change made in place, when `clean`: it held
    /// the text from before. If it does not any more, the two are merged once
    /// the app is not in the middle of this pass (`MarkdownApp::finish_saves`).
    fn write_in_place(&mut self, clean: bool) {
        let waits = self.in_place.save_wanted.is_some();
        if !(clean || waits) || !self.has_unsaved_edits() {
            return;
        }
        let path = self.path.display().to_string();
        let failed = match self.on_disk() {
            Ok(OnDisk::Other(_)) => {
                self.in_place.save_wanted.get_or_insert(SaveWanted::Quietly);
                return;
            }
            Ok(OnDisk::Gone) => Some(format!("Unable to read {path}: it is gone")),
            Ok(OnDisk::Same(seen)) => match self.save_over(&seen) {
                Ok(true) => None,
                // Written to by another program this very moment.
                Ok(false) => {
                    self.in_place.save_wanted.get_or_insert(SaveWanted::Quietly);
                    return;
                }
                Err(error) => Some(format!("Unable to save {path}: {error}")),
            },
            Err(error) => Some(error),
        };
        self.in_place.save_wanted = None;
        self.in_place.writing_since = None;
        let flash = if failed.is_none() {
            SaveFlash::Saved
        } else {
            SaveFlash::Failed
        };
        self.save_flash = Some((flash, Instant::now()));
        if failed.is_some() {
            self.in_place.error = failed;
        }
    }

    /// Undo (or, with `redo`, redo) the last change made in place. Returns
    /// whether there was one.
    pub(crate) fn undo_in_place(&mut self, redo: bool) -> bool {
        if !self.is_editing() {
            return false;
        }
        self.close_block();
        if self.in_place.steps_fit != egui::util::hash(&self.content) {
            self.forget_in_place();
            return false;
        }
        let from = if redo {
            &mut self.in_place.redo
        } else {
            &mut self.in_place.undo
        };
        let Some(change) = from.pop() else {
            return false;
        };
        let clean = !self.has_unsaved_edits();
        let step = if redo {
            change.clone()
        } else {
            change.reversed()
        };
        if !step.apply(&mut self.content) {
            self.forget_in_place();
            return false;
        }
        if redo {
            self.in_place.undo.push(change);
        } else {
            self.in_place.redo.push(change);
        }
        self.in_place.steps_fit = egui::util::hash(&self.content);
        self.map_marks(&step);
        self.preview_takes_content();
        self.outline_stale = true;
        self.in_place.parse_wanted = true;
        self.clear_page_selection();
        let view = self.scroll_offset..self.scroll_offset + self.last_viewport_height;
        let on_screen = self.cache.measured_units(self.id, view);
        if !on_screen
            .iter()
            .any(|unit| unit.source.contains(&step.start))
        {
            self.jump_to_source(step.start.min(self.content.len()));
        }
        self.write_in_place(clean);
        true
    }

    /// Another text was loaded: drop the open block and the undo steps.
    pub(crate) fn forget_in_place(&mut self) {
        self.in_place.block = None;
        self.in_place.open_next = None;
        self.clear_page_selection();
        self.in_place.undo.clear();
        self.in_place.redo.clear();
        self.in_place.save_wanted = None;
        self.in_place.writing_since = None;
    }

    /// The undo and redo steps for `new`, into which another program's
    /// changes to the text shown were merged. Those whose place it changed,
    /// and the ones before them, are dropped.
    pub(crate) fn steps_after(&self, new: &str) -> Steps {
        if self.in_place.steps_fit != egui::util::hash(&self.content) {
            return Steps::default();
        }
        Steps {
            undo: carried(&self.in_place.undo, true, &self.content, new),
            redo: carried(&self.in_place.redo, false, &self.content, new),
        }
    }

    /// Take the steps `steps_after` gave for the text shown now.
    pub(crate) fn take_steps(&mut self, steps: Steps) {
        self.in_place.undo = steps.undo;
        self.in_place.redo = steps.redo;
        self.in_place.steps_fit = egui::util::hash(&self.content);
    }

    /// Where the caret of the open block will be in the document once the
    /// block is closed, and the spaces and blank lines before it which
    /// closing drops. `None` for an empty block, of which nothing is left.
    pub(crate) fn block_caret(&self, ctx: &egui::Context) -> Option<(usize, String)> {
        let block = self.in_place.block.as_ref()?;
        let caret = block.caret_byte(ctx)?;
        let end = block.draft.trim_end().len();
        let dropped = block.draft.get(end..caret).unwrap_or_default();
        (end > 0).then(|| (block.range.start + caret.min(end), dropped.to_owned()))
    }

    /// Open the block at `at` in the next pass, with `typed` in it first.
    pub(crate) fn go_on_typing(&mut self, at: usize, typed: String) {
        self.in_place.open_next = Some(at);
        self.in_place.held.clear();
        if !typed.is_empty() {
            self.in_place.held.push(egui::Event::Paste(typed));
        }
    }

    /// Start the parse a change made in place waits for, and take a save's
    /// error for the error bar.
    pub(crate) fn settle_in_place(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.in_place.parse_wanted && self.pending_edit_parse.is_none() {
            self.in_place.parse_wanted = false;
            self.start_edit_parse(ctx);
        }
        if self.in_place.save_wanted.is_some() && !self.edits_block() {
            // `MarkdownApp::finish_saves` comes before the page.
            ctx.request_repaint_after(crate::WRITING_POLL);
        }
        self.in_place.error.take()
    }

    /// After the preview's pass over `pane`: draw the open block's editor in
    /// its gap, and open or close one for a click.
    pub(crate) fn block_edit_pass(
        &mut self,
        ui: &mut egui::Ui,
        editor_text: &mut EditorText,
        pane: egui::Rect,
        code: &CodeStyle,
        column: egui::Rangef,
    ) {
        let mut opened = false;
        if let Some(at) = self.in_place.open_next.take() {
            // The page shows what the removal left now.
            let mut held = std::mem::take(&mut self.in_place.held);
            // Typed before the block is there again.
            held.extend(ui.input_mut(|i| take_typing(&mut i.events, 0)));
            if self.open_block(at, BlockPick::At, Caret::At(at)) {
                self.in_place.held = held;
                opened = true;
                ui.ctx().request_discard("a block opened");
            }
        }
        self.follow_merged_block();
        self.hand_over_keys(ui);
        self.page_select_pass(ui, pane, column);
        // One just opened has its gap from the next pass on: looking for it
        // now would move the page.
        let leave = if opened {
            None
        } else {
            self.draw_block(ui, editor_text, pane, code)
        };
        let click = self
            .cache
            .take_text_click()
            .filter(|_| self.click_counts(ui.ctx()) && self.page_selection().is_none());
        if self.in_place.block.is_none() && self.content.trim().is_empty() {
            // No text the click could be on.
            let at = ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .filter(|_| i.pointer.primary_clicked())
            });
            let here = at.filter(|at| {
                pane.contains(*at) && ui.ctx().layer_id_at(*at) == Some(ui.layer_id())
            });
            if here.is_some() && self.click_counts(ui.ctx()) && self.open_blank() {
                ui.ctx().request_discard("a block opened");
            }
            return;
        }
        let task = self.cache.take_clicked_task();
        let released = !ui.input(|i| i.pointer.any_down());
        let open = self.in_place.block.is_some();
        // The block to open, found in the text the preview showed.
        let mut target = None;
        if let Some(at) = click {
            if let Some(block) = self
                .in_place
                .block
                .as_ref()
                .filter(|block| (block.gap..=block.end).contains(&at))
            {
                // Beside its text: the block keeps the keyboard.
                ui.memory_mut(|m| m.request_focus(block.id));
                self.in_place.block.as_mut().expect("open").had_focus = true;
            } else {
                target = self
                    .cache
                    .top_level_block(self.id, at, BlockPick::At)
                    .map(|span| (span, Caret::At(at)));
            }
        } else if let Some(Leave::To(pick, caret)) = leave {
            let from = self.in_place.block.as_ref().map(|block| match pick {
                BlockPick::After => block.end.max(block.gap + 1),
                _ => block.gap,
            });
            target = from
                .and_then(|from| self.cache.top_level_block(self.id, from, pick))
                .map(|span| (span, caret));
        }
        let lost_focus = self.in_place.block.as_ref().is_some_and(|block| {
            block.had_focus && released && !ui.memory(|m| m.has_focus(block.id))
        });
        let close = lost_focus || target.is_some() || matches!(leave, Some(Leave::Close));
        if !close {
            if let Some(source) = task {
                self.cache.click_task(source);
            }
            self.outline_hovered(ui, pane, column);
            return;
        }
        let next = target
            .as_ref()
            .and_then(|(span, _)| self.next_block_below(span));
        if let Some(block) = &self.in_place.block {
            ui.memory_mut(|m| m.surrender_focus(block.id));
        }
        let change = if open { self.close_block_with() } else { None };
        let map = |at: usize| change.as_ref().map_or(at, |change| change.map(at));
        if let Some(source) = task {
            self.cache.click_task(map(source));
        }
        if let Some((span, caret)) = target {
            let caret = match caret {
                Caret::At(at) => Caret::At(map(at)),
                caret => caret,
            };
            let next = next.map(|(at, below)| (map(at), below));
            self.open_span(map(span.start)..map(span.end), caret, next);
            if let Some(block) = self.in_place.block.as_mut().filter(|_| click.is_some()) {
                let (pos, time) = ui.input(|i| (i.pointer.interact_pos(), i.time));
                block.clicked = block
                    .caret
                    .as_ref()
                    .zip(pos)
                    .map(|(caret, pos)| OpeningClick {
                        at: caret.start,
                        pos,
                        time,
                        more: 0,
                    });
            }
            // The label under the pointer is gone, and its selection.
            ui.ctx()
                .with_plugin(|state: &mut LabelSelectionState| state.clear_selection());
        }
        // This pass showed the block as it was: lay it out again.
        ui.ctx().request_discard("a block opened or closed");
        ui.ctx().request_repaint();
    }

    /// A thin frame around the block a click would open, which tells Edit
    /// from Preview: the page itself looks the same (devlog 272). None while a
    /// block is open, where it would only distract from the typing.
    fn outline_hovered(&mut self, ui: &egui::Ui, pane: egui::Rect, column: egui::Rangef) {
        if self.in_place.block.is_some() || self.page_selection().is_some() {
            return;
        }
        let pointer = ui.input(|i| i.pointer.hover_pos().filter(|_| !i.pointer.any_down()));
        let Some(at) = pointer
            .filter(|at| pane.contains(*at) && ui.ctx().layer_id_at(*at) == Some(ui.layer_id()))
        else {
            return;
        };
        let to_screen = pane.top() - self.scroll_offset;
        let y = at.y - to_screen;
        let units = self.cache.measured_units(self.id, y..y + 1.0);
        let Some(source) = units.first().map(|unit| unit.source.start) else {
            return;
        };
        let Some(span) = self.cache.top_level_block(self.id, source, BlockPick::At) else {
            return;
        };
        let Some(top) = self.cache.measured_block_top(self.id, span.start) else {
            return;
        };
        let below = self
            .cache
            .top_level_block(self.id, span.end.max(span.start + 1), BlockPick::After)
            .and_then(|next| self.cache.measured_block_top(self.id, next.start));
        // The room between two blocks belongs to neither, nor does the
        // page's own at its ends.
        let top = top.max(crate::DOCUMENT_TOP_PADDING);
        let end = self.last_content_height - 2.0 * self.last_body_line_height;
        let bottom = below.map_or(end, |next| next - 18.0).max(top + 10.0);
        // A table or picture may reach past the text.
        let past = self
            .cache
            .wide_block_places(self.id)
            .into_iter()
            .filter(|wide| wide.top < bottom && top < wide.bottom)
            .map(|wide| wide.right)
            .fold(0.0, f32::max);
        let [left, right] = self.wide;
        let left = if right > 0.0 {
            past * left / right
        } else {
            0.0
        };
        let rect = egui::Rect::from_x_y_ranges(
            column.min - left..=column.max + past,
            to_screen + top..=to_screen + bottom,
        );
        // It reaches past text that fills the pane, as an open block's does.
        let clip = pane.expand2(egui::vec2(9.0, 0.0));
        ui.painter().with_clip_rect(clip).rect_stroke(
            rect.expand2(egui::vec2(9.0, 5.0)),
            6.0,
            egui::Stroke::new(1.0, crate::theme::pointed_edge(ui.visuals())),
            egui::StrokeKind::Inside,
        );
    }

    /// The block going to be opened may have become part of another when the
    /// one before it closed (`- p` typed above `- x`): open that one.
    fn follow_merged_block(&mut self) {
        let Some(block) = self.in_place.block.as_ref() else {
            return;
        };
        if block.seeking.is_none_or(|frames| frames == 0) {
            return;
        }
        let (gap, at) = (block.gap, block.range.start);
        let caret = block.caret.as_ref().map_or(at, |caret| at + caret.start);
        match self.cache.top_level_block(self.id, gap, BlockPick::At) {
            Some(span) if span.start != gap => {
                self.in_place.block = None;
                self.open_span(span, Caret::At(caret), None);
            }
            _ => {}
        }
    }

    /// Whether a click reported now is meant for the text: one that closed a
    /// menu or brought the window to the front is not, nor one with a key held.
    fn click_counts(&self, ctx: &egui::Context) -> bool {
        !self.in_place.ignore_click && ctx.input(|i| i.modifiers.is_none())
    }

    /// Before the preview's pass: note what a press lands on.
    pub(crate) fn watch_presses(&mut self, ctx: &egui::Context) {
        let (pressed, focused, now) = ctx.input(|i| (i.pointer.any_pressed(), i.focused, i.time));
        if focused && !self.in_place.window_focused {
            self.in_place.window_focused_at = now;
        }
        self.in_place.window_focused = focused;
        // The page has its own selection. In Preview egui's is left to the
        // text whose source it does not know, as in tables written in HTML:
        // there is one of the two at a time.
        ctx.with_plugin(|state: &mut LabelSelectionState| {
            if self.is_editing() || self.in_place.press.is_some() {
                state.clear_selection();
            } else if state.has_selection() {
                self.clear_page_selection();
            }
        });
        if pressed {
            let fresh = now > FOCUS_GRACE && now - self.in_place.window_focused_at < FOCUS_GRACE;
            self.in_place.ignore_click = self.in_place.busy || fresh;
        }
        self.in_place.busy = egui::Popup::is_any_open(ctx);
    }

    /// Give the open block the keys held for it, before any newer ones; while
    /// it has no keyboard yet, hold those too.
    fn hand_over_keys(&mut self, ui: &egui::Ui) {
        if self.in_place.held.is_empty() {
            return;
        }
        let Some(block) = &self.in_place.block else {
            self.in_place.held.clear();
            return;
        };
        let held = &mut self.in_place.held;
        if block.had_focus {
            ui.input_mut(|i| {
                held.append(&mut i.events);
                std::mem::swap(held, &mut i.events);
            });
        } else {
            let seen = block.seen_at.is_some();
            ui.input_mut(|i| match seen {
                true => held.extend(take_keys(&mut i.events)),
                false => held.extend(take_typing(&mut i.events, 0)),
            });
        }
        ui.ctx().request_repaint();
    }

    fn draw_block(
        &mut self,
        ui: &mut egui::Ui,
        editor_text: &mut EditorText,
        pane: egui::Rect,
        code: &CodeStyle,
    ) -> Option<Leave> {
        let gap = self.cache.block_gap_rect();
        let block = self.in_place.block.as_mut()?;
        let Some(gap) = gap.filter(|gap| gap.intersects(pane)) else {
            // Out of view: just opened there, or scrolled away.
            if block.seeking.is_none() {
                // Nobody scrolled: the place a long document shows ahead of
                // its measurement moved to where the measurement put it.
                let scrolled =
                    ui.input(|i| i.pointer.any_down() || i.time_since_last_scroll() < SCROLL_REST);
                let elsewhere =
                    ui.memory(|m| m.focused().is_some_and(|focused| focused != block.id));
                if scrolled || elsewhere {
                    return Some(Leave::Close);
                }
                block.seeking = Some(0);
                // Not drawn, it loses the keyboard: it gets it back, and what
                // is typed meanwhile, where its caret was.
                block.had_focus = false;
                let caret = egui::TextEdit::load_state(ui.ctx(), block.id)
                    .and_then(|state| state.cursor.char_range())
                    .map_or(0, |range| range.primary.index.into());
                let caret = crate::char_index_to_byte(&block.draft, caret);
                block.caret = Some(caret..caret);
                ui.ctx()
                    .request_discard("the edited block went out of view");
            }
            // Whichever frame of the search it comes in.
            let seen = block.seen_at.is_some();
            let keys = ui.input_mut(|i| match seen {
                true => take_keys(&mut i.events),
                false => take_typing(&mut i.events, 0),
            });
            self.in_place.held.extend(keys);
            let frames = block.seeking.get_or_insert(0);
            *frames += 1;
            if *frames > SEEK_FRAMES {
                return Some(Leave::Close);
            }
            if *frames == 1 {
                self.pending_scroll_offset = None;
                self.reload_anchor = Some(ReloadAnchor {
                    anchor: ScrollAnchor::Source {
                        source: block.gap,
                        delta: -block.seen_at.unwrap_or(pane.height() / 3.0),
                    },
                    base: None,
                });
            }
            ui.ctx().request_repaint();
            return None;
        };
        block.seeking = None;
        block.seen_at = Some(gap.top() - pane.top());
        if let Some((next, below)) = block.was {
            let top = |at| self.cache.measured_block_top(self.id, at);
            if let (Some(this), Some(next)) = (top(block.gap), top(next)) {
                block.was = None;
                block.slack = (below - (next - this) + block.slack).max(0.0);
                if block.slack > 0.5 {
                    ui.ctx().request_discard("the edited block's height");
                }
            }
        }
        if (block.width - gap.width()).abs() > 0.5 {
            // The first pass took a guess at the column.
            block.width = gap.width();
            ui.ctx().request_discard("the edited block's width");
        }

        let mut leave = None;
        // A quote's padding goes above and below its text. A table that was
        // drawn much taller keeps its first row near where it was.
        let table = is_table(&block.draft);
        let above = (block.slack / 2.0).round();
        let above = if table { above.min(12.0) } else { above };
        let inner = gap
            .with_min_y(gap.top() + above)
            .shrink2(egui::vec2(block_indent(&block.draft), 0.0));
        let cache = &self.cache;
        // A table's rows stay whole: they reach past the text as the table
        // on the page does, and scroll beyond that. Not over notes beside it.
        let past = if table && self.wide[0] > 0.0 {
            let text = editor_text.layout_block(ui, &block.draft, gap.width(), code, cache);
            let more = text.size().x + CARET_ROOM - gap.width();
            let [left, right] = self.wide;
            let share = (more / (left + right)).clamp(0.0, 1.0);
            [(left * share).round(), (right * share).round()]
        } else {
            [0.0; 2]
        };
        let reach = |rect: egui::Rect| {
            egui::Rect::from_min_max(
                rect.min - egui::vec2(past[0], 0.0),
                rect.max + egui::vec2(past[1], 0.0),
            )
        };
        let (mut gap, mut inner) = (reach(gap), reach(inner));
        if table {
            // What a tall table leaves free stays outside the frame.
            let foot = inner.top() + block.height - block.slack + TABLE_SLACK / 2.0;
            gap.max.y = gap.max.y.min(foot);
            inner.max.y = inner.max.y.min(foot);
        }
        if block_indent(&block.draft) > 0.0 {
            // Its scroll bar lies below the closing fence.
            inner.max.y += 3.0;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(block.id).max_rect(inner));
        child.set_clip_rect(pane.intersect(ui.clip_rect()));
        let ui = &mut child;
        let accent = ui.visuals().hyperlink_color.gamma_multiply(0.8);
        // In a narrow window the text starts at the pane's edge: the frame
        // reaches into the margin.
        // (`with_clip_rect` would only ever narrow the clip.)
        let mut painter = ui.painter().clone();
        painter.set_clip_rect(ui.clip_rect().expand2(egui::vec2(10.0, 0.0)));
        block.frame = gap.expand2(egui::vec2(9.0, 5.0));
        painter.rect_stroke(
            block.frame,
            6.0,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        if let Some(caret) = block.caret.take() {
            let cursor =
                |byte| egui::text::CCursor::new(crate::byte_to_char_index(&block.draft, byte));
            let range = egui::text::CCursorRange::two(cursor(caret.start), cursor(caret.end));
            let mut state = egui::TextEdit::load_state(ui.ctx(), block.id).unwrap_or_default();
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), block.id);
            ui.memory_mut(|m| m.request_focus(block.id));
        }
        // Esc took the keyboard away before this frame's typing arrived.
        if block.had_focus
            && !ui.memory(|m| m.has_focus(block.id))
            && plain_key(ui, egui::Key::Escape)
        {
            ui.memory_mut(|m| m.request_focus(block.id));
            leave = Some(Leave::Close);
        }
        // Up on the first row and Down on the last lead out of the block.
        if block.had_focus && !self.edit_assist.menu_open() {
            for (key, at_edge, pick, caret) in [
                (
                    egui::Key::ArrowUp,
                    block.first_row,
                    BlockPick::Before,
                    Caret::End,
                ),
                (
                    egui::Key::ArrowDown,
                    block.last_row,
                    BlockPick::After,
                    Caret::Start,
                ),
            ] {
                if leave.is_none() && at_edge && plain_key(ui, key) {
                    leave = Some(Leave::To(pick, caret));
                    // What follows the key is typed there, not here.
                    self.in_place.held = ui.input_mut(|i| {
                        let after = i.events.iter().position(|event| is_plain(event, key));
                        take_typing(&mut i.events, after.map_or(0, |at| at + 1))
                    });
                    if !self.in_place.held.is_empty() {
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
        let code_block = block_indent(&block.draft) > 0.0;
        let before = block.draft.len();
        let assisted = self.edit_assist.before(ui, block.id, &mut block.draft);
        if block.had_focus && !code_block && !table {
            keep_out_of_signs(ui, block.id, &block.draft, editor_text);
        }
        let code_shape = ui.painter().add(egui::Shape::Noop);
        let code_fill = cache
            .code_background(&code.theme)
            .unwrap_or(ui.visuals().extreme_bg_color);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
            editor_text.layout_block(ui, text.as_str(), gap.width(), code, cache)
        };
        let edit = egui::TextEdit::multiline(&mut block.draft)
            .id(block.id)
            .layouter(&mut layouter)
            .desired_width(inner.width())
            .desired_rows(1)
            .frame(egui::Frame::NONE);
        let editor = if table || code_block {
            if table {
                let scroll = &mut ui.spacing_mut().scroll;
                scroll.dormant_handle_opacity = 0.6;
                scroll.dormant_background_opacity = 0.2;
            }
            let rows = egui::ScrollArea::horizontal()
                .id_salt("rows")
                // The bar lies at the block's foot, not on the last row.
                .auto_shrink([false, false])
                .scroll_source(egui::scroll_area::ScrollSource {
                    scroll_bar: true,
                    drag: egui::scroll_area::DragScroll::Never,
                    mouse_wheel: true,
                });
            // What the rows fade into at the edge: the code's ground, painted
            // below once its shape is known, or the page.
            let mut builder = egui::UiBuilder::new();
            if code_block {
                builder = builder.ui_stack_info(
                    egui::UiStackInfo::new(egui::UiKind::Frame)
                        .with_frame(egui::Frame::NONE.fill(code_fill)),
                );
            }
            ui.scope_builder(builder, |ui| rows.show(ui, |ui| edit.show(ui)).inner)
                .inner
        } else {
            edit.show(ui)
        };
        editor
            .response
            .response
            .clone()
            .accessible_name("Markdown of this block");
        let text = egui::Rect::from_min_size(
            editor.galley_pos,
            egui::vec2(gap.width(), editor.galley.size().y),
        );
        let ground = if editor_text.block_is_code() {
            egui::Shape::rect_filled(gap.expand2(egui::vec2(8.0, 4.0)), 5.0, code_fill)
        } else {
            editor_text.code_backgrounds(ui, text)
        };
        // As the frame, it reaches into the margin.
        painter.set(code_shape, ground);
        if block
            .clicked
            .as_mut()
            .is_some_and(|click| !click.goes_on(ui))
        {
            block.clicked = None;
        }
        let selected = block
            .clicked
            .as_ref()
            .filter(|_| ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released()))
            // As laid out: a line there is a line on the page.
            .filter(|_| editor.galley.text().len() == block.draft.len())
            .and_then(|click| click.selected(editor.galley.text()));
        if let Some(bytes) = selected {
            let cursor =
                |byte| egui::text::CCursor::new(crate::byte_to_char_index(&block.draft, byte));
            let range = egui::text::CCursorRange::two(cursor(bytes.start), cursor(bytes.end));
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), block.id) {
                if state.cursor.char_range() != Some(range) {
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), block.id);
                    // Never painted with another word marked.
                    ui.ctx()
                        .request_discard("a word selected by a double click");
                }
            }
        }
        let changed = self.edit_assist.after(
            ui,
            &md_edit::EditorPass {
                id: block.id,
                galley: &editor.galley,
                galley_pos: editor.galley_pos,
            },
            &mut block.draft,
        ) | assisted
            | editor.response.response.changed();
        let edited = changed || before != block.draft.len();
        if edited {
            self.content
                .replace_range(block.range.clone(), &block.draft);
            block.range.end = block.range.start + block.draft.len();
            self.outline_stale = true;
        }
        // The link the caret came to shows its address, the one it left does not.
        let caret_moved = ui.input(|i| !i.pointer.any_down())
            && editor_text.set_caret(block.caret_byte(ui.ctx()));
        if edited || caret_moved {
            let text = editor_text.layout_block(ui, &block.draft, gap.width(), code, cache);
            let height = text.size().y + block.slack;
            if (height - block.height).abs() > 0.5 {
                // The rest of the document moves in the same frame.
                ui.ctx().request_discard("the edited block's height");
            } else if !edited && text.size() != editor.galley.size() {
                ui.ctx()
                    .request_discard("a link's address in the edited block");
            }
            ui.ctx().request_repaint();
        }
        let focused = ui.memory(|m| m.has_focus(block.id));
        block.had_focus |= focused;
        if let Some(cursor) = editor.cursor_range.filter(|_| focused) {
            let rect = editor.galley.pos_from_cursor(cursor.primary);
            block.first_row = rect.center().y <= first_row_bottom(&editor.galley);
            block.last_row = rect.center().y >= last_row_top(&editor.galley);
            // Follow the caret, but not against the wheel.
            let moved = changed || ui.input(|i| i.events.iter().any(is_key_press));
            if moved && leave.is_none() {
                let rect = rect.translate(editor.galley_pos.to_vec2());
                let by = if rect.top() < pane.top() + CARET_MARGIN {
                    rect.top() - pane.top() - CARET_MARGIN
                } else {
                    (rect.bottom() - pane.bottom() + CARET_MARGIN).max(0.0)
                };
                if by != 0.0 {
                    self.pending_scroll_offset = Some((self.scroll_offset + by).max(0.0));
                    ui.ctx().request_repaint();
                }
            }
        }
        leave
    }
}

/// Move the caret of the block `id` for the keys of this frame so that a wrapped line's
/// break and the signs after it, one space on the page, are one step for them.
fn keep_out_of_signs(ui: &egui::Ui, id: egui::Id, draft: &str, editor_text: &mut EditorText) {
    use egui::{text::CCursor, Key};
    let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) else {
        return;
    };
    let Some(range) = state.cursor.char_range() else {
        return;
    };
    // The text as it is now: a key taken before may have changed it.
    editor_text.breaks.shown(draft);
    let breaks = &editor_text.breaks;
    let was = range.primary.index.into();
    let byte = breaks.settled(crate::char_index_to_byte(draft, was));
    let single = range.is_empty();
    let cursor = |byte| CCursor::new(crate::byte_to_char_index(draft, byte));
    let mut next = range;
    if !ui.input(|i| i.pointer.any_down()) && cursor(byte).index != range.primary.index {
        next.primary = cursor(byte);
        if single {
            next.secondary = next.primary;
        }
    }
    // Only the first thing done in the frame: later ones start elsewhere.
    let key = ui.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some(Some((*key, *modifiers))),
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_) => Some(None),
            _ => None,
        })
    });
    if let Some((key, modifiers)) = key.flatten() {
        let back = matches!(key, Key::ArrowLeft | Key::Backspace);
        let space = breaks.space(byte, back);
        match (key, space) {
            // One step short of the other side, which the key takes.
            (Key::ArrowLeft | Key::ArrowRight, Some(space))
                if modifiers.is_none() && single || modifiers.shift_only() =>
            {
                next.primary = cursor(if back { space.start + 1 } else { space.end - 1 });
                if single && !modifiers.shift {
                    next.secondary = next.primary;
                }
            }
            (Key::Backspace | Key::Delete, Some(space)) if modifiers.is_none() && single => {
                next = egui::text::CCursorRange::two(cursor(space.start), cursor(space.end));
            }
            _ => {}
        }
    }
    if next != range {
        state.cursor.set_char_range(Some(next));
        state.store(ui.ctx(), id);
    }
}

fn is_key_press(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Key { pressed: true, .. })
}

fn first_row_bottom(galley: &egui::Galley) -> f32 {
    galley.rows.first().map_or(0.0, |row| row.rect().bottom())
}

fn last_row_top(galley: &egui::Galley) -> f32 {
    galley.rows.last().map_or(0.0, |row| row.rect().top())
}

/// How the open block is left.
#[derive(Clone, Copy, Debug)]
enum Leave {
    Close,
    /// To the block before or after.
    To(BlockPick, Caret),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with `original` edited into `draft`, closed.
    fn closed(text: &str, original: &str, draft: &str) -> String {
        let start = text.find(original).unwrap();
        let mut now = text.replacen(original, draft, 1);
        closing_change(&now.clone(), start..start + draft.len(), original).apply(&mut now);
        now
    }

    #[test]
    fn closing_keeps_the_text_around_the_block() {
        let text = "# T\n\nOne.\n\n\nTwo.\n";
        assert_eq!(closed(text, "One.", "Uno."), "# T\n\nUno.\n\n\nTwo.\n");
        assert_eq!(closed(text, "One.", "Uno.\n\n"), "# T\n\nUno.\n\n\nTwo.\n");
        // Emptied: gone with the blank lines after it.
        assert_eq!(closed(text, "One.", ""), "# T\n\nTwo.\n");
        assert_eq!(closed(text, "Two.", " \n"), "# T\n\nOne.\n");
        assert_eq!(closed("Only.\n", "Only.", ""), "");
    }

    #[test]
    fn text_after_a_heading_does_not_run_into_the_next_line() {
        let text = "# T\nBody.\n";
        assert_eq!(closed(text, "# T", "# U"), "# U\nBody.\n");
        assert_eq!(closed(text, "# T", "# T\n\nNew."), "# T\n\nNew.\n\nBody.\n");
        assert_eq!(
            closed("Title\n===\nBody\n", "Title\n===", "Title"),
            "Title\n\nBody\n"
        );
        assert_eq!(closed("* * *\nBody\n", "* * *", "x"), "x\n\nBody\n");
        assert_eq!(closed("# T  \nBody\n", "# T", "T"), "T\n  \nBody\n");
        assert_eq!(closed("# T\nBody\n", "# T", "#tag"), "#tag\n\nBody\n");
        assert_eq!(closed("# T\r\nBody\r\n", "# T", "T"), "T\r\n\r\nBody\r\n");
        // A paragraph's next line was its own business before.
        assert_eq!(closed("a:\n- b\n", "a:", "c:"), "c:\n- b\n");
    }

    #[test]
    fn the_text_range_is_whole_lines() {
        let text = "a\n\n    code\n    more\n\nb\n";
        assert_eq!(text_range(text, 7..21), 3..20);
        assert_eq!(text_range("a\n\n", 0..2), 0..1);
    }

    #[test]
    fn a_change_maps_and_reverses() {
        let change = Change {
            start: 4,
            before: "abc".into(),
            after: "x".into(),
        };
        let mut text = String::from("0123abc789");
        assert!(change.apply(&mut text));
        assert_eq!(text, "0123x789");
        assert_eq!((change.map(2), change.map(5), change.map(8)), (2, 5, 6));
        assert!(change.reversed().apply(&mut text));
        assert_eq!(text, "0123abc789");
        assert!(!change.reversed().apply(&mut text));
    }
}
