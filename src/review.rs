//! Reviewing what another program changed in a document (devlog 244).
//!
//! `Review::base` is the text as the reader last accepted it. It starts as
//! the text before a live reload and stays while the file changes again, so
//! several saves in a row are one review. Keep takes a change into `base`,
//! Undo puts the base's text back into the document. The reader's own edits
//! are no changes to review: `absorb` takes them into `base` too, unless
//! they lie in a change still open.

use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, text::LayoutJob, Color32, TextFormat};
use similar::{Algorithm, DiffTag};

use crate::{
    block_edit::Change,
    change_target, changed_headers,
    icons::{self, Icon},
    reload_diff::{merge_marks, TextChange},
    theme, Tab, ViewMode,
};

/// Bytes of one side of a change that are shown; the rest is counted.
const SHOWN_BYTES: usize = 12_000;
/// Reviews kept for the documents a tab left.
const LEFT_CAP: usize = 10;
/// Undone changes Ctrl+Z can bring back into the review.
const UNDONE_CAP: usize = 5;
/// How long the word diff of one change may take.
const WORD_DIFF_TIMEOUT: Duration = Duration::from_millis(20);
/// Below this share of words in common, marking single words only confuses.
const ALIKE: f32 = 0.35;
/// The share of the shorter side from which it counts as part of the other.
const CONTAINED: f32 = 0.8;
/// The panel is two columns from this width on.
const TWO_COLUMNS: f32 = 620.0;
/// From this width on every button fits one row.
const ONE_ROW: f32 = 520.0;

/// One side of a change as it is shown.
#[derive(Clone, Debug, Default, PartialEq)]
struct Side {
    text: String,
    /// The bytes of `text` the other side does not have, when the two are
    /// alike enough for that to help.
    marked: Vec<Range<usize>>,
    /// Lines left out at the end.
    more: usize,
}

/// One change to keep or undo.
#[derive(Clone, Debug)]
pub(crate) struct Hunk {
    /// Its bytes in the base and in the document.
    base: Range<usize>,
    now: Range<usize>,
    before: Side,
    after: Side,
    /// Both in one text, where they are alike and all of both is shown: a
    /// narrow panel has no room for two.
    joined: Vec<(Part, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Same,
    Gone,
    New,
}

/// The two sides of a change and, where they are alike, both in one text.
type Compared = (Side, Side, Vec<(Part, String)>);

struct Review {
    base: String,
    /// The document's text when `hunks` was made.
    known: String,
    hunks: Vec<Hunk>,
    at: usize,
    /// The text before each undone change, by hash, and its base.
    undone: Vec<(u64, String)>,
}

/// What a tab keeps for the review.
#[derive(Default)]
pub(crate) struct Reviews {
    current: Option<Review>,
    pub(crate) open: bool,
    /// The bases of documents this tab left with changes not reviewed.
    left: Vec<(PathBuf, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReviewAction {
    Keep,
    Undo,
    KeepAll,
    UndoAll,
    Next,
    Previous,
    Close,
}

/// `with`, fitted to stand on lines of its own in place of `range`: a last
/// line may have no line ending where the other text goes on.
fn fitted(text: &str, range: &Range<usize>, with: &str) -> String {
    if with.is_empty() {
        return String::new();
    }
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let ends = |text: &str| text.ends_with(['\n', '\r']);
    let mut fitted = String::with_capacity(with.len() + 4);
    if range.start > 0 && !ends(&text[..range.start]) {
        fitted.push_str(ending);
    }
    fitted.push_str(with);
    if range.end < text.len() && !ends(with) {
        fitted.push_str(ending);
    }
    fitted
}

fn splice(text: &mut String, range: Range<usize>, with: &str) {
    let with = fitted(text, &range, with);
    text.replace_range(range, &with);
}

/// `base` with the reader's own edits, which made `new` of `old`. An edit
/// inside a change still open stays part of that change.
fn absorb(base: &str, old: &str, new: &str) -> String {
    let open = TextChange::new(base, old);
    let own = TextChange::new(old, new);
    let mut result = base.to_owned();
    for (before, after) in own.replaced().into_iter().rev() {
        if let Some(at) = open.unchanged_source(before) {
            splice(&mut result, at, &new[after]);
        }
    }
    result
}

/// The words of `text`: runs of letters and digits, and each other
/// character on its own.
fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut start = 0;
    let mut in_word = false;
    for (at, c) in text.char_indices() {
        let word = c.is_alphanumeric();
        if at > start && !(word && in_word) {
            words.push(&text[start..at]);
            start = at;
        }
        in_word = word;
    }
    if start < text.len() {
        words.push(&text[start..]);
    }
    words
}

fn side(text: &str) -> Side {
    let text = text.trim_matches(['\n', '\r']);
    let mut end = text.len().min(SHOWN_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Side {
        text: text[..end].replace('\r', ""),
        marked: Vec::new(),
        more: text[end..].lines().count(),
    }
}

/// Both sides of a change, with the words that differ marked.
fn sides(before: &str, after: &str) -> Compared {
    let (mut before, mut after) = (side(before), side(after));
    if before.text.is_empty() || after.text.is_empty() {
        return (before, after, Vec::new());
    }
    let (old, new) = (words(&before.text), words(&after.text));
    let ops = similar::capture_diff_slices_deadline(
        Algorithm::Myers,
        &old,
        &new,
        Some(Instant::now() + WORD_DIFF_TIMEOUT),
    );
    let bytes = |words: &[&str]| words.iter().map(|word| word.len()).sum::<usize>();
    let mut alike = 0;
    let (mut old_at, mut new_at) = (0, 0);
    let (mut old_marked, mut new_marked) = (Vec::new(), Vec::new());
    let mut joined = Vec::new();
    for op in ops {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        let (old_len, new_len) = (bytes(&old[old_range]), bytes(&new[new_range]));
        if tag == DiffTag::Equal {
            alike += old_len;
            let same = &before.text[old_at..old_at + old_len];
            joined.push((Part::Same, same.to_owned()));
        } else {
            for (marked, side, part, at, len) in [
                (&mut old_marked, &before, Part::Gone, old_at, old_len),
                (&mut new_marked, &after, Part::New, new_at, new_len),
            ] {
                if len > 0 {
                    marked.push(at..at + len);
                    joined.push((part, side.text[at..at + len].to_owned()));
                }
            }
        }
        old_at += old_len;
        new_at += new_len;
    }
    // Or nearly all of the shorter side is in the other: text was added to it
    // or taken out.
    let (short, long) = (
        before.text.len().min(after.text.len()) as f32,
        before.text.len().max(after.text.len()) as f32,
    );
    if alike as f32 >= (ALIKE * long).min(CONTAINED * short) {
        before.marked = old_marked;
        after.marked = new_marked;
        if before.more + after.more > 0 {
            joined.clear();
        }
    } else {
        joined.clear();
    }
    (before, after, joined)
}

impl Review {
    fn new(base: String, content: &str) -> Self {
        let mut review = Self {
            base,
            known: String::new(),
            hunks: Vec::new(),
            at: 0,
            undone: Vec::new(),
        };
        review.refresh(content);
        review
    }

    /// Compare the base with `content` again, staying at the change shown,
    /// or at the next one when it is gone.
    fn refresh(&mut self, content: &str) {
        let at = self.hunks.get(self.at).map(|hunk| hunk.base.start);
        self.hunks = TextChange::new(&self.base, content)
            .hunks()
            .into_iter()
            .map(|(base, now)| {
                let (before, after, joined) =
                    sides(&self.base[base.clone()], &content[now.clone()]);
                Hunk {
                    base,
                    now,
                    before,
                    after,
                    joined,
                }
            })
            .collect();
        self.at = at
            .and_then(|at| self.hunks.iter().position(|hunk| hunk.base.start >= at))
            .unwrap_or(0);
        if self.known != content {
            content.clone_into(&mut self.known);
        }
    }
}

impl Tab {
    /// How many changes wait for a review.
    pub(crate) fn changes_to_review(&self) -> usize {
        self.reviews
            .current
            .as_ref()
            .map_or(0, |review| review.hunks.len())
    }

    /// The text before a live reload, for [`Self::review_reload`].
    pub(crate) fn review_base(&mut self) -> String {
        self.settle_review();
        match self.reviews.current.take() {
            Some(review) => review.base,
            None => self.content.clone(),
        }
    }

    /// The file was changed by another program and loaded.
    pub(crate) fn review_reload(&mut self, base: String) {
        let review = Review::new(base, &self.content);
        if review.hunks.is_empty() {
            self.reviews.current = None;
        } else {
            self.reviews.current = Some(review);
        }
        if self.reviews.open {
            self.show_reviewed_change(false);
        }
    }

    /// The tab leaves its document: what was not reviewed waits for its
    /// return.
    pub(crate) fn leave_review(&mut self) {
        self.settle_review();
        self.reviews.open = false;
        let Some(review) = self.reviews.current.take() else {
            return;
        };
        if review.hunks.is_empty() {
            return;
        }
        let path = self.path.clone();
        self.reviews.left.retain(|(left, _)| *left != path);
        self.reviews.left.push((path, review.base));
        if self.reviews.left.len() > LEFT_CAP {
            self.reviews.left.remove(0);
        }
    }

    /// The tab shows a document again, or a new one.
    pub(crate) fn return_to_review(&mut self) {
        let Some(at) = self
            .reviews
            .left
            .iter()
            .position(|(left, _)| *left == self.path)
        else {
            return;
        };
        let (_, base) = self.reviews.left.remove(at);
        self.review_reload(base);
    }

    /// Take the reader's own edits since the last look into the base.
    fn settle_review(&mut self) {
        // The draft of an open block is no edit yet.
        if self.edits_block() {
            return;
        }
        let Some(review) = self.reviews.current.as_mut() else {
            return;
        };
        if review.known == self.content {
            return;
        }
        let hash = egui::util::hash(&self.content);
        // Ctrl+Z took an Undo back: the change is open again.
        match review.undone.iter().position(|(text, _)| *text == hash) {
            Some(at) => review.base = review.undone.remove(at).1,
            None => review.base = absorb(&review.base, &review.known, &self.content),
        }
        review.refresh(&self.content);
        if self.reviews.open {
            self.mark_reviewed_changes();
        }
    }

    /// Open the review, or close it. Returns whether there is one to show.
    pub(crate) fn toggle_review(&mut self) -> bool {
        if self.reviews.open {
            self.close_review();
            return true;
        }
        self.close_block();
        self.settle_review();
        if self.changes_to_review() == 0 {
            return false;
        }
        self.set_view_mode(ViewMode::Preview);
        self.settle_review();
        self.reviews.open = true;
        // Start at the change the reader is on, or the first one.
        let cursor = self.change_cursor;
        if let Some(review) = self.reviews.current.as_mut() {
            review.at = cursor
                .and_then(|cursor| {
                    review
                        .hunks
                        .iter()
                        .position(|hunk| change_target(&self.content, &hunk.now) == cursor)
                })
                .unwrap_or(0);
        }
        self.show_reviewed_change(true);
        true
    }

    fn close_review(&mut self) {
        self.reviews.open = false;
        self.cache.set_active_change(None);
    }

    /// The bars show what is still to review while the review is open.
    fn mark_reviewed_changes(&mut self) {
        let marks = self.reviews.current.as_ref().map_or(Vec::new(), |review| {
            review.hunks.iter().map(|hunk| hunk.now.clone()).collect()
        });
        self.change_marks = merge_marks(marks);
        self.cache.set_change_marks(self.change_marks.clone());
        if self.reviews.open {
            self.cache.set_active_change(
                self.reviews
                    .current
                    .as_ref()
                    .and_then(|review| review.hunks.get(review.at))
                    .map(|hunk| hunk.now.clone()),
            );
        }
        self.changed_headers = if self.outline_stale {
            // Their offsets are an older text's.
            Vec::new()
        } else {
            changed_headers(
                &self.outline_headers,
                &self.change_marks,
                self.content.len(),
            )
        };
    }

    /// Mark the changes and, with `go`, bring the one shown into view.
    fn show_reviewed_change(&mut self, go: bool) {
        self.mark_reviewed_changes();
        self.change_cursor = None;
        let target = self
            .reviews
            .current
            .as_ref()
            .and_then(|review| review.hunks.get(review.at))
            .map(|hunk| change_target(&self.content, &hunk.now));
        if let Some(target) = target.filter(|_| go) {
            self.jump_to_source(target);
            self.change_cursor = Some(target);
        }
    }

    /// Whether another program changed the file since the tab read it.
    pub(crate) fn differs_on_disk(&self) -> bool {
        !self.has_unsaved_edits()
            && fs::read(&self.path).is_ok_and(|on_disk| on_disk != self.saved_content.as_bytes())
    }

    /// Do what the review's buttons ask. An Undo writes the file, as an edit
    /// made in the preview does, and Ctrl+Z takes it back.
    pub(crate) fn review(&mut self, action: ReviewAction) {
        self.close_block();
        self.settle_review();
        let Some(review) = self.reviews.current.as_mut() else {
            self.reviews.open &= action != ReviewAction::Close;
            return;
        };
        let count = review.hunks.len();
        let hunk = review.hunks.get(review.at).cloned();
        let mut undo = None;
        match (action, hunk) {
            (ReviewAction::Close, _) => {
                self.close_review();
                return;
            }
            (ReviewAction::Next, Some(_)) => review.at = (review.at + 1) % count,
            (ReviewAction::Previous, Some(_)) => review.at = (review.at + count - 1) % count,
            (ReviewAction::Keep, Some(hunk)) => {
                splice(&mut review.base, hunk.base, &self.content[hunk.now]);
                review.refresh(&self.content);
            }
            (ReviewAction::KeepAll, Some(_)) => {
                review.undone.clear();
                self.content.clone_into(&mut review.base);
                review.refresh(&self.content);
            }
            (ReviewAction::Undo, Some(hunk)) => {
                let with = fitted(&self.content, &hunk.now, &review.base[hunk.base]);
                undo = Some((hunk.now, with));
            }
            (ReviewAction::UndoAll, Some(_)) => {
                undo = Some((0..self.content.len(), review.base.clone()));
            }
            (_, None) => return,
        }
        if let Some((range, with)) = undo {
            review
                .undone
                .push((egui::util::hash(&self.content), review.base.clone()));
            if review.undone.len() > UNDONE_CAP {
                review.undone.remove(0);
            }
            self.replace_in_place(Change::between(&self.content, range, &with));
            if let Some(review) = self.reviews.current.as_mut() {
                review.refresh(&self.content);
            }
        }
        self.show_reviewed_change(true);
    }

    /// The review under the document. Returns what was asked for.
    pub(crate) fn render_review(&mut self, ui: &mut egui::Ui) -> Option<ReviewAction> {
        self.settle_review();
        let mut action = None;
        let (count, at) = self
            .reviews
            .current
            .as_ref()
            .map_or((0, 0), |review| (review.hunks.len(), review.at));
        // What an Undo does to this change, as its button says it.
        let undo_name = self
            .reviews
            .current
            .as_ref()
            .and_then(|review| review.hunks.get(review.at))
            .map(|hunk| {
                if hunk.before.text.is_empty() {
                    "Remove"
                } else if hunk.after.text.is_empty() {
                    "Bring Back"
                } else {
                    "Restore Old"
                }
            });
        let hint = if self.has_unsaved_edits() {
            "Taking a change back edits the text. Ctrl+Z reverses it.".to_owned()
        } else {
            format!(
                "Taking a change back writes {}. Ctrl+Z reverses it.",
                self.title()
            )
        };
        ui.add_space(6.0);
        // One width decides for both places the buttons for all can be at.
        let beside_close = icons::BUTTON_SIZE + ui.spacing().item_spacing.x;
        let room = ui.available_width() - beside_close;
        let one_row = room >= ONE_ROW;
        // The buttons wrap beside the close button, which stays at the right.
        ui.horizontal_top(|ui| {
            let row = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
            let size = egui::vec2(room, icons::BUTTON_SIZE);
            ui.allocate_ui_with_layout(size, row, |ui| {
                ui.set_min_width(room);
                ui.spacing_mut().item_spacing.x = 6.0;
                match undo_name {
                    None => {
                        ui.strong("All changes reviewed");
                    }
                    Some(name) => {
                        ui.strong(format!("Change {} of {count}", at + 1));
                        action = one_change_buttons(ui, count, name, &hint);
                        if count > 1 && one_row {
                            ui.add_space(8.0);
                            action = action.or(all_changes_buttons(ui));
                        }
                    }
                }
            });
            if icons::button(ui, Icon::Close, "Close review")
                .on_hover_text("Close (Esc)")
                .clicked()
            {
                action = Some(ReviewAction::Close);
            }
        });
        if count > 0 {
            if count > 1 && !one_row {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    action = action.or(all_changes_buttons(ui));
                });
            }
            ui.label(egui::RichText::new(&hint).small().weak());
        }
        let Some(hunk) = self
            .reviews
            .current
            .as_ref()
            .and_then(|review| review.hunks.get(review.at))
        else {
            return action;
        };
        ui.add_space(4.0);
        // A bar that stays: nobody should keep a text that goes on unseen.
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::vertical()
            .id_salt(("review", at, count))
            .auto_shrink([false, false])
            .show(ui, |ui| show_hunk(ui, hunk));
        action
    }
}

fn one_change_buttons(
    ui: &mut egui::Ui,
    count: usize,
    undo: &str,
    hint: &str,
) -> Option<ReviewAction> {
    let mut action = None;
    ui.add_enabled_ui(count > 1, |ui| {
        for (icon, name, asks) in [
            (Icon::Up, "Previous change", ReviewAction::Previous),
            (Icon::Down, "Next change", ReviewAction::Next),
        ] {
            if icons::button(ui, icon, name).on_hover_text(name).clicked() {
                action = Some(asks);
            }
        }
    });
    let keep = ui.add(crate::main_button(ui, "Keep"));
    if keep.on_hover_text("Accept this change (Alt+K)").clicked() {
        action = Some(ReviewAction::Keep);
    }
    let hint = format!("{hint} (Alt+U)");
    if ui.button(undo).on_hover_text(hint).clicked() {
        action = Some(ReviewAction::Undo);
    }
    action
}

fn all_changes_buttons(ui: &mut egui::Ui) -> Option<ReviewAction> {
    let keep = ui.button("Keep All").on_hover_text("Accept every change");
    // Opposites, so not side by side.
    ui.add_space(12.0);
    let undo = ui
        .button("Restore All")
        .on_hover_text("Put the old text back everywhere. Ctrl+Z reverses it.");
    if keep.clicked() {
        Some(ReviewAction::KeepAll)
    } else if undo.clicked() {
        Some(ReviewAction::UndoAll)
    } else {
        None
    }
}

/// Both sides in one text: what is gone struck through, what is new after it.
fn show_joined(ui: &mut egui::Ui, hunk: &Hunk, removed: Color32, added: Color32) {
    ui.label(
        egui::RichText::new("Old text struck through")
            .small()
            .weak(),
    );
    let color = ui.visuals().text_color();
    let plain = TextFormat::simple(text_font(ui, &hunk.after.text), color);
    let mut job = LayoutJob::default();
    let mut last = Part::Same;
    for (part, text) in &hunk.joined {
        // "Monday" and "Tuesday" are two words.
        let gap = if (last, *part) == (Part::Gone, Part::New) {
            4.0
        } else {
            0.0
        };
        last = *part;
        let mut format = plain.clone();
        match part {
            Part::Same => {}
            Part::New => format.background = added,
            Part::Gone => {
                format.background = removed;
                format.strikethrough = egui::Stroke::new(1.0, color);
            }
        }
        job.append(text, gap, format);
    }
    let fill = ui.visuals().panel_fill;
    text_box(ui, fill, job, 0);
}

fn show_hunk(ui: &mut egui::Ui, hunk: &Hunk) {
    let (removed, added) = (theme::removed(ui.visuals()), theme::added(ui.visuals()));
    if hunk.before.text.is_empty() {
        show_side(ui, "Added", &hunk.after, added);
    } else if hunk.after.text.is_empty() {
        show_side(ui, "Removed", &hunk.before, removed);
    } else if ui.available_width() >= TWO_COLUMNS {
        ui.columns(2, |columns| {
            let sides = [
                ("Before", &hunk.before, removed),
                ("Now", &hunk.after, added),
            ];
            for (ui, (name, side, colors)) in columns.iter_mut().zip(sides) {
                // A column justifies its text; this is prose to compare.
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    show_side(ui, name, side, colors);
                });
            }
        });
    } else if !hunk.joined.is_empty() {
        show_joined(ui, hunk, removed.1, added.1);
    } else {
        show_side(ui, "Before", &hunk.before, removed);
        ui.add_space(6.0);
        show_side(ui, "Now", &hunk.after, added);
    }
}

/// One side: its name and its Markdown on `fill`, the words the other side
/// lacks on `mark`.
fn show_side(ui: &mut egui::Ui, name: &str, side: &Side, (fill, mark): (Color32, Color32)) {
    let lines = side.text.lines().count() + side.more;
    let name = if lines > 3 {
        format!("{name} ({lines} lines)")
    } else {
        name.to_owned()
    };
    ui.label(egui::RichText::new(name).small().weak());
    let plain = TextFormat::simple(text_font(ui, &side.text), ui.visuals().text_color());
    let marked = TextFormat {
        background: mark,
        ..plain.clone()
    };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for range in &side.marked {
        job.append(&side.text[at..range.start], 0.0, plain.clone());
        job.append(&side.text[range.clone()], 0.0, marked.clone());
        at = range.end;
    }
    job.append(&side.text[at..], 0.0, plain);
    text_box(ui, fill, job, side.more);
}

/// Columns line up only in a table or code.
fn text_font(ui: &egui::Ui, text: &str) -> egui::FontId {
    let aligned = text
        .lines()
        .any(|line| line.starts_with(['|', '\t']) || line.starts_with("    "));
    if aligned {
        egui::TextStyle::Monospace
    } else {
        egui::TextStyle::Body
    }
    .resolve(ui.style())
}

fn text_box(ui: &mut egui::Ui, fill: Color32, job: LayoutJob, more: usize) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add(egui::Label::new(job).wrap().selectable(true));
            if more > 0 {
                ui.label(format!("… {more} more lines"));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readers_own_edits_are_no_changes_to_review() {
        let base = "one\n\ntwo\n\nthree\n";
        let agent = "one\n\nTWO\n\nthree\n";
        let own = "one, mine\n\nTWO\n\nthree\nfour\n";
        assert_eq!(
            absorb(base, agent, own),
            "one, mine\n\ntwo\n\nthree\nfour\n"
        );
        // Inside the open change it stays part of it.
        assert_eq!(absorb(base, agent, "one\n\nTWO, mine\n\nthree\n"), base);
    }

    #[test]
    fn a_line_without_an_ending_stays_a_line() {
        let mut text = "a".to_owned();
        splice(&mut text, 1..1, "b");
        assert_eq!(text, "a\nb");
        let mut text = "a\r\nc\r\n".to_owned();
        splice(&mut text, 3..3, "b");
        assert_eq!(text, "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn only_the_words_that_differ_are_marked() {
        let (before, after, joined) = sides(
            "The shop opens at nine.\n",
            "The shop opens at ten, daily.\n",
        );
        let marked = |side: &Side| -> Vec<String> {
            side.marked
                .iter()
                .map(|range| side.text[range.clone()].to_owned())
                .collect()
        };
        assert_eq!(marked(&before), ["nine"]);
        assert_eq!(marked(&after).concat(), "ten, daily");
        let of = |part| -> String {
            let texts = joined.iter().filter(|(is, _)| *is != part);
            texts.map(|(_, text)| text.as_str()).collect()
        };
        assert_eq!(of(Part::New), before.text);
        assert_eq!(of(Part::Gone), after.text);
        let (before, after, _) = sides("The end.", "The end, for now.\n\nAdded by the agent.");
        assert!(before.marked.is_empty());
        // The old full stop is the new text's last one.
        assert_eq!(after.marked, vec![7..37; 1]);
        let (before, after, _) = sides("alpha beta gamma", "one two three four");
        assert!(before.marked.is_empty() && after.marked.is_empty());
    }

    #[test]
    fn keeping_or_undoing_every_change_meets_the_other_text() {
        for (base, now) in [
            ("a\nb\nc\nd\n", "a\nB\nc\nnew\nd\n"),
            ("a\n\nb", "a\n\nb\n\nc"),
            ("a\n\nb\n\nc", "a\n\nc"),
            ("", "x\n"),
            ("ä\r\nö\r\n", "ä\r\nü\r\nö\r\n"),
        ] {
            let mut kept = Review::new(base.to_owned(), now);
            while let Some(hunk) = kept.hunks.first().cloned() {
                splice(&mut kept.base, hunk.base, &now[hunk.now]);
                kept.refresh(now);
            }
            assert_eq!(kept.base.trim_end(), now.trim_end());
            let mut text = now.to_owned();
            let mut undone = Review::new(base.to_owned(), &text);
            while let Some(hunk) = undone.hunks.first().cloned() {
                splice(&mut text, hunk.now, &base[hunk.base]);
                undone.refresh(&text);
            }
            assert_eq!(text.trim_end(), base.trim_end());
        }
    }
}
