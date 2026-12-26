// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing Markdown (devlog 239): the text changes behind the editor's
//! shortcuts, its `/` menu and the preview's checkboxes.
//!
//! The first half works on text alone: each command gives an [`Edit`], one
//! replaced stretch and the selection after it, so the rest of the file keeps
//! its bytes. [`EditorAssist`] is the egui side: it takes the keys out of the
//! frame's input around the `TextEdit` and draws the menu.

use std::ops::Range;

use eframe::egui;

/// Replace the bytes `replace` with `text`, then select `select` (bytes of
/// the new text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) replace: Range<usize>,
    pub(crate) text: String,
    pub(crate) select: Range<usize>,
}

impl Edit {
    fn apply(&self, text: &mut String) {
        text.replace_range(self.replace.clone(), &self.text);
    }
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |newline| newline + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |len| at + len)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '’' | '-')
}

/// The word around a bare caret, or the selection without the white space at
/// its ends: `** bold**` is no bold text.
fn target(text: &str, selection: Range<usize>) -> Range<usize> {
    if selection.is_empty() {
        let at = selection.start;
        let before: usize = text[..at]
            .chars()
            .rev()
            .take_while(|&c| is_word(c))
            .map(char::len_utf8)
            .sum();
        let after: usize = text[at..]
            .chars()
            .take_while(|&c| is_word(c))
            .map(char::len_utf8)
            .sum();
        return at - before..at + after;
    }
    let inner = &text[selection.clone()];
    if inner.trim().is_empty() {
        return selection;
    }
    let start = selection.start + (inner.len() - inner.trim_start().len());
    start..start + inner.trim().len()
}

/// How many `mark` characters end `text`.
fn run_before(text: &str, mark: char) -> usize {
    text.chars().rev().take_while(|&c| c == mark).count()
}

fn run_after(text: &str, mark: char) -> usize {
    text.chars().take_while(|&c| c == mark).count()
}

/// Whether a run of `run` marks holds the marker of `len` marks: `***` is
/// bold (2) and italic (1), `**` is not italic.
fn run_holds(run: usize, len: usize) -> bool {
    if len == 1 {
        run % 2 == 1
    } else {
        run >= len
    }
}

/// Put `marker` (`**`, `*` or a backtick) around the selection or the word at
/// the caret, or take it away when it is there.
pub(crate) fn toggle_marker(text: &str, selection: Range<usize>, marker: &str) -> Edit {
    let mark = marker.chars().next().unwrap_or('*');
    let len = marker.len();
    let inner = target(text, selection.clone());
    let marked = |before: usize, after: usize| run_holds(before, len) && run_holds(after, len);

    // The marks around it.
    if marked(
        run_before(&text[..inner.start], mark),
        run_after(&text[inner.end..], mark),
    ) {
        let kept = &text[inner.clone()];
        let shift = |at: usize| at.clamp(inner.start, inner.end) - len;
        return Edit {
            replace: inner.start - len..inner.end + len,
            text: kept.to_owned(),
            select: shift(selection.start)..shift(selection.end),
        };
    }
    // The marks selected with it.
    let chosen = &text[inner.clone()];
    if chosen.len() > 2 * len && marked(run_after(chosen, mark), run_before(chosen, mark)) {
        let kept = &chosen[len..chosen.len() - len];
        return Edit {
            replace: inner.clone(),
            text: kept.to_owned(),
            select: inner.start..inner.start + kept.len(),
        };
    }
    let select = if selection.is_empty() {
        selection.start + len..selection.start + len
    } else {
        inner.start + len..inner.end + len
    };
    Edit {
        text: format!("{marker}{chosen}{marker}"),
        replace: inner,
        select,
    }
}

fn is_address(text: &str) -> bool {
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(char::is_whitespace)
}

/// Make the selection, or the word at the caret, a link, and select the part
/// still to write: the address, or the text for a selected address.
pub(crate) fn link(text: &str, selection: Range<usize>) -> Edit {
    let inner = target(text, selection);
    let chosen = &text[inner.clone()];
    let at = inner.start;
    let (written, select) = if is_address(chosen) {
        (format!("[]({chosen})"), at + 1..at + 1)
    } else {
        let written = format!("[{chosen}](url)");
        let url = at + chosen.len() + 3;
        let select = if chosen.is_empty() {
            at + 1..at + 1
        } else {
            url..url + 3
        };
        (written, select)
    };
    Edit {
        replace: inner,
        text: written,
        select,
    }
}

/// A line's list marker or quote sign.
#[derive(Debug, PartialEq, Eq)]
struct Lead {
    /// White space and quote signs before the marker.
    indent: usize,
    /// Where the item's text starts.
    len: usize,
    /// What the next item starts with, without the indent.
    next: String,
    /// How far an item inside this one is indented.
    step: usize,
}

/// The white space and `>` signs a line starts with.
fn indent_len(line: &str) -> usize {
    let mut end = 0;
    for (at, c) in line.char_indices() {
        match c {
            ' ' | '\t' | '>' => end = at + 1,
            _ => break,
        }
    }
    end
}

fn lead(line: &str) -> Option<Lead> {
    let indent = indent_len(line);
    let rest = &line[indent..];
    // `* * *` and `- - -` are rules, not lists.
    let marks: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
    if marks.len() >= 3 && ["-", "*"].iter().any(|m| marks.replace(m, "").is_empty()) {
        return None;
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (marker, next) = if digits > 0 && digits < 10 {
        let delimiter = rest[digits..].chars().next()?;
        if !matches!(delimiter, '.' | ')') {
            return None;
        }
        let number: u64 = rest[..digits].parse().ok()?;
        (digits + 1, format!("{}{delimiter}", number + 1))
    } else if rest.starts_with(['-', '*', '+']) {
        (1, rest[..1].to_owned())
    } else {
        return None;
    };
    let spaces = rest[marker..].bytes().take_while(|&b| b == b' ').count();
    if spaces == 0 {
        return None;
    }
    let step = marker + spaces;
    let mut len = indent + step;
    let mut next = format!("{next}{}", " ".repeat(spaces));
    let text = &line[len..];
    if ["[ ] ", "[x] ", "[X] "].iter().any(|t| text.starts_with(t)) {
        len += 4;
        next.push_str("[ ] ");
    }
    Some(Lead {
        indent,
        len,
        next,
        step,
    })
}

/// The bytes of white space and quote signs `line` starts with, and where its
/// text starts after a list marker and a task's box.
pub(crate) fn line_parts(line: &str) -> (usize, usize) {
    let indent = indent_len(line);
    (indent, lead(line).map_or(indent, |lead| lead.len))
}

/// The fence that opened a code block: its character and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fence {
    mark: char,
    len: usize,
}

impl Fence {
    /// The code block open after `line`, when `open` was open before it.
    pub(crate) fn after(open: Option<Self>, line: &str) -> Option<Self> {
        let line = line.trim_start_matches([' ', '\t', '>']);
        let Some(mark) = line.chars().next().filter(|c| matches!(c, '`' | '~')) else {
            return open;
        };
        let len = run_after(line, mark);
        let info = &line[len..];
        match open {
            // ```` ```code``` ```` on one line is inline code.
            None if len >= 3 && !(mark == '`' && info.contains('`')) => Some(Self { mark, len }),
            Some(fence) if fence.mark == mark && len >= fence.len && info.trim().is_empty() => None,
            _ => open,
        }
    }
}

/// Whether `at` lies in a fenced code block: its text is no Markdown.
fn in_fence(text: &str, at: usize) -> bool {
    text[..line_start(text, at)]
        .lines()
        .fold(None, Fence::after)
        .is_some()
}

/// What Enter does at the end of `before`, the line's text up to the caret.
#[derive(Debug, PartialEq, Eq)]
enum Newline {
    /// A line break and nothing else.
    Plain,
    /// The next item starts with this.
    Continue(String),
    /// The item is empty: the list ends, and its marker goes. The line keeps
    /// this many bytes, the signs of a quote around the list.
    End(usize),
}

fn newline(before: &str, after: &str) -> Newline {
    if let Some(lead) = lead(before) {
        if before[lead.len..].trim().is_empty() && after.trim().is_empty() {
            let quoted = before[..lead.indent].contains('>');
            return Newline::End(if quoted { lead.indent } else { 0 });
        }
        return Newline::Continue(format!("{}{}", &before[..lead.indent], lead.next));
    }
    let indent = indent_len(before);
    if !before[..indent].contains('>') {
        return Newline::Plain;
    }
    if before[indent..].is_empty() && after.trim().is_empty() {
        return Newline::End(0);
    }
    Newline::Continue(before[..indent].to_owned())
}

/// Indent the list items the selection touches by one level, or take one
/// back. `None` when it touches no item.
pub(crate) fn indent(text: &str, selection: Range<usize>, back: bool) -> Option<Edit> {
    let start = line_start(text, selection.start);
    let end = line_end(text, selection.end);
    let lines = &text[start..end];
    let step = lines.lines().find_map(lead)?.step;
    let mut written = String::with_capacity(lines.len() + step);
    let mut select = selection.clone();
    let mut at = start;
    for line in lines.split_inclusive('\n') {
        let line_at = at;
        at += line.len();
        // The quote signs stay in front.
        let quote = line[..indent_len(line)].rfind('>').map_or(0, |sign| {
            sign + 1 + usize::from(line[sign + 1..].starts_with(' '))
        });
        let (quoted, rest) = line.split_at(quote);
        written.push_str(quoted);
        if rest.trim().is_empty() {
            written.push_str(rest);
            continue;
        }
        let place = line_at + quote;
        if back {
            let gone = if rest.starts_with('\t') {
                1
            } else {
                rest.bytes().take(step).take_while(|&b| b == b' ').count()
            };
            written.push_str(&rest[gone..]);
            let shift = |edge: usize| gone.min(edge.saturating_sub(place));
            select.start -= shift(selection.start);
            select.end -= shift(selection.end);
        } else {
            written.push_str(&" ".repeat(step));
            written.push_str(rest);
            select.start += if selection.start >= place { step } else { 0 };
            select.end += if selection.end >= place { step } else { 0 };
        }
    }
    (written != lines).then_some(Edit {
        replace: start..end,
        text: written,
        select,
    })
}

/// The other state of the task marker that starts at `source`, or `None` when
/// there is no marker.
pub(crate) fn toggled_task(text: &str, source: usize) -> Option<(Range<usize>, &'static str)> {
    let marker = source..source.checked_add(3)?;
    match text.get(marker.clone())? {
        "[ ]" => Some((marker, "[x]")),
        "[x]" | "[X]" => Some((marker, "[ ]")),
        _ => None,
    }
}

/// An entry of the `/` menu.
struct Block {
    name: &'static str,
    /// Other words that find it.
    words: &'static str,
    /// Its Markdown, shown beside the name.
    hint: &'static str,
    text: &'static str,
    /// The bytes of `text` to select.
    select: Range<usize>,
    /// It needs a blank line between it and a paragraph above.
    apart: bool,
}

const BLOCKS: [Block; 10] = [
    Block {
        name: "Heading 1",
        words: "h1 title",
        hint: "#",
        text: "# ",
        select: 2..2,
        apart: false,
    },
    Block {
        name: "Heading 2",
        words: "h2",
        hint: "##",
        text: "## ",
        select: 3..3,
        apart: false,
    },
    Block {
        name: "Heading 3",
        words: "h3",
        hint: "###",
        text: "### ",
        select: 4..4,
        apart: false,
    },
    Block {
        name: "Bulleted list",
        words: "ul bullet",
        hint: "-",
        text: "- ",
        select: 2..2,
        apart: false,
    },
    Block {
        name: "Numbered list",
        words: "ol number",
        hint: "1.",
        text: "1. ",
        select: 3..3,
        apart: false,
    },
    Block {
        name: "Checkbox",
        words: "task todo",
        hint: "- [ ]",
        text: "- [ ] ",
        select: 6..6,
        apart: false,
    },
    Block {
        name: "Quote",
        words: "blockquote",
        hint: ">",
        text: "> ",
        select: 2..2,
        apart: false,
    },
    Block {
        name: "Code block",
        words: "fence",
        hint: "```",
        text: "```\n\n```",
        select: 4..4,
        apart: false,
    },
    Block {
        name: "Table",
        words: "grid",
        hint: "| |",
        text: "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |",
        select: 2..10,
        apart: true,
    },
    Block {
        name: "Divider",
        words: "hr rule line",
        hint: "---",
        text: "---\n",
        select: 4..4,
        apart: true,
    },
];

/// The menu's entries for what was typed after the `/`: those whose name it
/// starts first, then those it finds by another word (`h2`, `todo`). Under
/// three letters that word must be whole: `ta` would list Checkbox, for
/// "task", which looks like a mistake.
fn blocks_for(query: &str) -> Vec<&'static Block> {
    let query = query.to_lowercase();
    let named = |block: &Block| {
        let name = block.name.to_lowercase();
        // `code block` and `codeblock` alike.
        name.replace(' ', "").starts_with(&query)
            || name.split(' ').any(|word| word.starts_with(&query))
    };
    let (mut found, others): (Vec<_>, Vec<_>) = BLOCKS.iter().partition(|block| named(block));
    let long = query.chars().count() >= 3;
    let other_word = |word: &str| word == query || long && word.starts_with(&query);
    found.extend(
        others
            .into_iter()
            .filter(|block| block.words.split(' ').any(other_word)),
    );
    found
}

/// The place of a `/` that starts its line's text and the word after it up to
/// the caret.
fn slash_query(text: &str, caret: usize) -> Option<(usize, &str)> {
    let start = line_start(text, caret);
    let before = &text[start..caret];
    let lead = lead(before).map_or_else(|| indent_len(before), |lead| lead.len);
    let query = before[lead..].strip_prefix('/')?;
    query
        .chars()
        .all(char::is_alphanumeric)
        .then_some((start + lead, query))
}

/// Put `block` in place of the `/` at `slash` and what follows it up to the
/// caret, and of the list marker before it.
fn insert_block(text: &str, slash: usize, caret: usize, block: &Block) -> Edit {
    let start = line_start(text, slash);
    let before = &text[start..slash];
    let indent = lead(before).map_or(before.len(), |lead| lead.indent);
    let prefix = &before[..indent];
    let mut written = String::new();
    if block.apart && start > 0 {
        let above = &text[line_start(text, start - 1)..start - 1];
        if !above[indent_len(above)..].trim().is_empty() {
            written.push('\n');
            written.push_str(prefix);
        }
    }
    let mut select = 0..0;
    let mut place = |edge: usize, at: usize, len: usize| {
        if block.select.start == edge {
            select.start = at + len;
        }
        if block.select.end == edge {
            select.end = at + len;
        }
    };
    for (edge, c) in block.text.char_indices() {
        place(edge, start + indent, written.len());
        written.push(c);
        if c == '\n' {
            written.push_str(prefix);
        }
    }
    place(block.text.len(), start + indent, written.len());
    Edit {
        replace: start + indent..caret,
        text: written,
        select,
    }
}

/// What a key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Marker(&'static str),
    Link,
    Indent {
        back: bool,
    },
    /// Insert the `/` menu's chosen entry.
    Pick,
}

fn action_of(key: egui::Key, m: egui::Modifiers) -> Option<Action> {
    let ctrl = m.command && !m.alt && !m.shift;
    match key {
        egui::Key::B if ctrl => Some(Action::Marker("**")),
        egui::Key::I if ctrl => Some(Action::Marker("*")),
        egui::Key::Backtick if ctrl => Some(Action::Marker("`")),
        egui::Key::K if ctrl => Some(Action::Link),
        _ => None,
    }
}

/// Whether a chord formats the text selected in the editor.
pub(crate) fn is_command(key: egui::Key, modifiers: egui::Modifiers) -> bool {
    action_of(key, modifiers).is_some()
}

/// The open `/` menu.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SlashMenu {
    /// Where the `/` is.
    slash: usize,
    query: String,
    selected: usize,
    /// The keys moved the selection: bring it into view.
    moved: bool,
}

/// A frame of the editor as [`EditorAssist::after`] needs it.
pub(crate) struct EditorPass<'a> {
    pub(crate) id: egui::Id,
    pub(crate) galley: &'a egui::Galley,
    pub(crate) galley_pos: egui::Pos2,
}

/// The editor's Markdown keys and `/` menu, kept per tab.
#[derive(Default)]
pub(crate) struct EditorAssist {
    menu: Option<SlashMenu>,
    /// Actions whose keys came after other keys of the same frame: they
    /// follow the `TextEdit`'s pass, which takes those.
    late: Vec<Action>,
    /// The frame's typing holds a `/`.
    typed_slash: bool,
    /// The caret is in a list item, so Tab indents it.
    in_list: bool,
    /// The `/` menu's rows as last drawn, for the test bridge.
    #[cfg(feature = "mcp")]
    pub(crate) menu_rows: Vec<(&'static str, egui::Response)>,
}

impl EditorAssist {
    /// Whether the `/` menu shows blocks to pick.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|menu| !blocks_for(&menu.query).is_empty())
    }

    /// Before the `TextEdit` `id` is shown: take the keys meant for the menu,
    /// the shortcuts and lists. Returns whether `text` changed.
    pub(crate) fn before(&mut self, ui: &egui::Ui, id: egui::Id, text: &mut String) -> bool {
        self.late.clear();
        self.typed_slash = false;
        if !ui.memory(|m| m.has_focus(id)) {
            return false;
        }
        let entries = self
            .menu
            .as_ref()
            .map_or(0, |menu| blocks_for(&menu.query).len());
        let mut early = Vec::new();
        let mut close = false;
        let mut step = 0isize;
        let events = ui.input_mut(|i| std::mem::take(&mut i.events));
        let mut kept = Vec::with_capacity(events.len());
        // Text typed in this frame before the key at hand, and whether
        // anything else came before it.
        let mut typed = String::new();
        let mut edited = false;
        let mut plain_enter = false;
        let mut changed = false;
        for event in events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                match &event {
                    egui::Event::Text(text) => {
                        typed.push_str(text);
                        self.typed_slash |= text.contains('/');
                    }
                    egui::Event::Paste(_)
                    | egui::Event::Cut
                    | egui::Event::Ime(_)
                    | egui::Event::PointerButton { .. } => edited = true,
                    _ => {}
                }
                kept.push(event);
                continue;
            };
            let bare = modifiers.is_none();
            let mut action = action_of(key, modifiers);
            if entries > 0 && bare {
                match key {
                    egui::Key::ArrowUp => {
                        step -= 1;
                        continue;
                    }
                    egui::Key::ArrowDown => {
                        step += 1;
                        continue;
                    }
                    egui::Key::Escape => {
                        close = true;
                        continue;
                    }
                    egui::Key::Enter | egui::Key::Tab => action = Some(Action::Pick),
                    _ => {}
                }
            }
            if key == egui::Key::Tab
                && action.is_none()
                && self.in_list
                && !modifiers.command
                && !modifiers.ctrl
                && !modifiers.alt
            {
                action = Some(Action::Indent {
                    back: modifiers.shift,
                });
            }
            if let Some(action) = action {
                if typed.is_empty() && !edited {
                    early.push(action);
                } else {
                    self.late.push(action);
                }
                continue;
            }
            if key == egui::Key::Enter && bare && !edited && !plain_enter && early.is_empty() {
                plain_enter = true;
                // `/todo` and Enter taken by one slow frame.
                if self.typed_slash && opens_menu(ui.ctx(), id, text, &typed) {
                    self.late.push(Action::Pick);
                    continue;
                }
                match enter(ui.ctx(), id, text, &typed) {
                    Newline::Plain => {}
                    // As typed text, so the `TextEdit` puts it after what was
                    // typed before it, with its own undo.
                    Newline::Continue(next) => {
                        let next = format!("\n{next}");
                        typed.push_str(&next);
                        kept.push(egui::Event::Text(next));
                        continue;
                    }
                    Newline::End(keep) => {
                        changed |= change(ui.ctx(), id, text, |text, at| {
                            let start = line_start(text, at.start) + keep;
                            Some(Edit {
                                replace: start..line_end(text, at.start),
                                text: String::new(),
                                select: start..start,
                            })
                        });
                        continue;
                    }
                }
            }
            // A character's key comes before its text and edits nothing.
            edited |= matches!(
                key,
                egui::Key::Enter
                    | egui::Key::Tab
                    | egui::Key::Backspace
                    | egui::Key::Delete
                    | egui::Key::ArrowUp
                    | egui::Key::ArrowDown
                    | egui::Key::ArrowLeft
                    | egui::Key::ArrowRight
                    | egui::Key::Home
                    | egui::Key::End
                    | egui::Key::PageUp
                    | egui::Key::PageDown
            ) || modifiers.command;
            kept.push(event);
        }
        ui.input_mut(|i| i.events = kept);
        if let Some(menu) = &mut self.menu {
            if entries > 0 {
                menu.moved |= step != 0;
                menu.selected =
                    (menu.selected as isize + step).rem_euclid(entries as isize) as usize;
            }
        }
        if close {
            self.menu = None;
        }
        for action in early {
            changed |= self.act(ui.ctx(), id, text, action);
        }
        changed
    }

    fn act(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        text: &mut String,
        action: Action,
    ) -> bool {
        match action {
            Action::Marker(marker) => change(ctx, id, text, |text, at| {
                Some(toggle_marker(text, at, marker))
            }),
            Action::Link => change(ctx, id, text, |text, at| Some(link(text, at))),
            Action::Indent { back } => change(ctx, id, text, |text, at| indent(text, at, back)),
            Action::Pick => {
                let Some(menu) = self.menu.take() else {
                    return false;
                };
                change(ctx, id, text, |text, at| {
                    let (slash, query) = slash_query(text, at.end)?;
                    let blocks = blocks_for(query);
                    let block = blocks.get(menu.selected).or_else(|| blocks.first())?;
                    Some(insert_block(text, slash, at.end, block))
                })
            }
        }
    }

    /// After the `TextEdit` was shown: run what had to wait for its keys,
    /// follow the `/` menu and draw it. Returns whether `text` changed.
    pub(crate) fn after(
        &mut self,
        ui: &egui::Ui,
        pass: &EditorPass<'_>,
        text: &mut String,
    ) -> bool {
        let mut changed = false;
        for action in std::mem::take(&mut self.late) {
            if action == Action::Pick {
                self.follow_menu(ui.ctx(), pass.id, text);
            }
            changed |= self.act(ui.ctx(), pass.id, text, action);
        }
        if changed {
            // The galley is the older text's.
            ui.ctx().request_repaint();
        }
        self.follow_menu(ui.ctx(), pass.id, text);
        let focused = ui.memory(|m| m.has_focus(pass.id));
        let mut shown = false;
        if self.menu.is_some() && !changed {
            let picked = self.show_menu(ui, pass, text);
            shown = picked.shown;
            #[cfg(feature = "mcp")]
            {
                self.menu_rows = picked.rows;
            }
            if let Some(index) = picked.clicked {
                if let Some(menu) = &mut self.menu {
                    menu.selected = index;
                }
                changed |= self.act(ui.ctx(), pass.id, text, Action::Pick);
                shown = false;
                ui.memory_mut(|m| m.request_focus(pass.id));
                ui.ctx().request_repaint();
            } else if !focused && !picked.pointed {
                self.menu = None;
                shown = false;
            }
        }
        self.in_list = caret(ui.ctx(), pass.id, text).is_some_and(|at| {
            let line = &text[line_start(text, at.start)..line_end(text, at.start)];
            lead(line).is_some()
        });
        if focused {
            // Elsewhere Tab moves on to the next control, as it did.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    pass.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: self.in_list || shown,
                        escape: shown,
                    },
                );
            });
        }
        changed
    }

    /// Open the menu for a `/` typed at the start of a line, and close it
    /// when the caret left it.
    fn follow_menu(&mut self, ctx: &egui::Context, id: egui::Id, text: &str) {
        let found = caret(ctx, id, text)
            .filter(is_caret)
            .and_then(|at| slash_query(text, at.end));
        let Some((slash, query)) = found else {
            self.menu = None;
            return;
        };
        match &mut self.menu {
            Some(menu) if menu.slash == slash => {
                if menu.query != query {
                    query.clone_into(&mut menu.query);
                    menu.selected = 0;
                    menu.moved = true;
                }
            }
            _ => {
                self.menu =
                    (std::mem::take(&mut self.typed_slash) && !in_fence(text, slash)).then(|| {
                        SlashMenu {
                            slash,
                            query: query.to_owned(),
                            selected: 0,
                            moved: true,
                        }
                    });
            }
        }
    }

    fn show_menu(&mut self, ui: &egui::Ui, pass: &EditorPass<'_>, text: &str) -> MenuPass {
        const WIDTH: f32 = 220.0;
        const ROW: f32 = 26.0;
        let mut out = MenuPass::default();
        let Some(menu) = &mut self.menu else {
            return out;
        };
        let blocks = blocks_for(&menu.query);
        if blocks.is_empty() {
            return out;
        }
        out.shown = true;
        let index = crate::byte_to_char_index(text, menu.slash);
        let at = pass
            .galley
            .pos_from_cursor(egui::text::CCursor::new(index))
            .translate(pass.galley_pos.to_vec2());
        // Below the line, or above it where the window ends. Where neither has
        // room for all, on the roomier side and as high as that: it never
        // covers what is typed (devlog 274).
        // Above it stays on the page: the tabs keep their place.
        let window = ui.ctx().content_rect();
        let top = window.top().max(ui.clip_rect().top());
        let list = ROW * blocks.len() as f32;
        let around = 14.0;
        let room_below = window.bottom() - at.bottom() - 6.0 - around;
        let room_above = at.top() - 6.0 - around - top;
        let below = list <= room_below || room_above <= room_below;
        let room = if below { room_below } else { room_above };
        // Whole rows only.
        let list = list.min((room / ROW).floor().max(1.0) * ROW);
        let (corner, pivot) = if below {
            (
                at.left_bottom() + egui::vec2(-6.0, 6.0),
                egui::Align2::LEFT_TOP,
            )
        } else {
            (
                at.left_top() - egui::vec2(6.0, 6.0),
                egui::Align2::LEFT_BOTTOM,
            )
        };
        let id = pass.id.with("slash-menu");
        let last = ui.ctx().memory(|m| m.area_rect(id));
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(corner)
            .pivot(pivot)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_width(WIDTH);
                    // With entries out of view the bar says so.
                    let scroll = &mut ui.spacing_mut().scroll;
                    scroll.dormant_handle_opacity = 0.6;
                    scroll.dormant_background_opacity = 0.2;
                    let moved = std::mem::take(&mut menu.moved);
                    // The popup is laid out in the size it had last: without
                    // this the list, once short, never grew again.
                    ui.set_height(list);
                    egui::ScrollArea::vertical()
                        .max_height(list)
                        .min_scrolled_height(ROW)
                        .show(ui, |ui| {
                            for (index, block) in blocks.iter().enumerate() {
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(WIDTH, ROW),
                                    egui::Sense::click(),
                                );
                                let selected = index == menu.selected;
                                if selected && moved {
                                    response.scroll_to_me(None);
                                }
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::Role::Button,
                                        true,
                                        selected,
                                        block.name,
                                    )
                                });
                                // The pointer moves the selection, but one that only
                                // rests there leaves it to the arrow keys.
                                if response.hovered()
                                    && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                                {
                                    menu.selected = index;
                                }
                                let visuals = ui.visuals();
                                if selected {
                                    ui.painter().rect_filled(
                                        rect,
                                        6.0,
                                        crate::theme::selected_fill(visuals),
                                    );
                                }
                                let font = egui::TextStyle::Button.resolve(ui.style());
                                ui.painter().text(
                                    rect.left_center() + egui::vec2(8.0, 0.0),
                                    egui::Align2::LEFT_CENTER,
                                    block.name,
                                    font,
                                    if selected {
                                        visuals.strong_text_color()
                                    } else {
                                        visuals.text_color()
                                    },
                                );
                                ui.painter().text(
                                    rect.right_center() - egui::vec2(8.0, 0.0),
                                    egui::Align2::RIGHT_CENTER,
                                    block.hint,
                                    egui::TextStyle::Monospace.resolve(ui.style()),
                                    if selected {
                                        visuals.strong_text_color()
                                    } else {
                                        visuals.weak_text_color()
                                    },
                                );
                                if response.clicked() {
                                    out.clicked = Some(index);
                                }
                                #[cfg(feature = "mcp")]
                                out.rows.push((block.name, response));
                            }
                        });
                });
            });
        // It was placed by the height it had last.
        if last.is_some_and(|last| last.height() != area.response.rect.height()) {
            ui.ctx().request_discard("the menu's height changed");
        }
        out.pointed = ui
            .ctx()
            .pointer_latest_pos()
            .is_some_and(|pos| area.response.rect.contains(pos));
        out
    }
}

#[derive(Default)]
struct MenuPass {
    shown: bool,
    clicked: Option<usize>,
    /// The pointer is on the menu.
    pointed: bool,
    #[cfg(feature = "mcp")]
    rows: Vec<(&'static str, egui::Response)>,
}

fn is_caret(range: &Range<usize>) -> bool {
    range.is_empty()
}

/// The editor's selection as bytes of `text`.
fn caret(ctx: &egui::Context, id: egui::Id, text: &str) -> Option<Range<usize>> {
    let range = egui::TextEdit::load_state(ctx, id)?.cursor.char_range()?;
    let [first, last] = range.sorted_cursors();
    let start = crate::char_index_to_byte(text, first.index.into());
    let end = if first == last {
        start
    } else {
        crate::char_index_to_byte(text, last.index.into())
    };
    Some(start..end)
}

/// Whether `typed` at the caret opens the `/` menu with something to pick.
fn opens_menu(ctx: &egui::Context, id: egui::Id, text: &str, typed: &str) -> bool {
    caret(ctx, id, text).filter(is_caret).is_some_and(|at| {
        let before = format!("{}{typed}", &text[line_start(text, at.start)..at.start]);
        slash_query(&before, before.len()).is_some_and(|(_, query)| !blocks_for(query).is_empty())
            && !in_fence(text, at.start)
    })
}

/// What Enter does with the caret where it is and `typed` typed before it in
/// the same frame.
fn enter(ctx: &egui::Context, id: egui::Id, text: &str, typed: &str) -> Newline {
    let Some(at) = caret(ctx, id, text).filter(is_caret) else {
        return Newline::Plain;
    };
    let before = format!("{}{typed}", &text[line_start(text, at.start)..at.start]);
    let after = &text[at.start..line_end(text, at.start)];
    match newline(&before, after) {
        Newline::Plain => Newline::Plain,
        _ if in_fence(text, at.start) => Newline::Plain,
        // The marker is not in the text yet.
        Newline::End(_) if !typed.is_empty() => Newline::Plain,
        found => found,
    }
}

/// Apply the edit `make` gives for the editor's selection, as one undo step.
fn change(
    ctx: &egui::Context,
    id: egui::Id,
    text: &mut String,
    make: impl FnOnce(&str, Range<usize>) -> Option<Edit>,
) -> bool {
    let Some(mut state) = egui::TextEdit::load_state(ctx, id) else {
        return false;
    };
    let (Some(range), Some(at)) = (state.cursor.char_range(), caret(ctx, id, text)) else {
        return false;
    };
    let Some(edit) = make(text, at) else {
        return false;
    };
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, text.clone()));
    edit.apply(text);
    let cursor = |byte| egui::text::CCursor::new(crate::byte_to_char_index(text, byte));
    let range = egui::text::CCursorRange::two(cursor(edit.select.start), cursor(edit.select.end));
    undoer.add_undo(&(range, text.clone()));
    state.set_undoer(undoer);
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with the selection's ends marked by `|` (one for a caret).
    fn marked(text: &str) -> (String, Range<usize>) {
        let start = text.find('|').expect("a caret");
        let rest = text[start + 1..].find('|').map(|len| start + len);
        (text.replace('|', ""), start..rest.unwrap_or(start))
    }

    fn shown(text: &str, edit: &Edit) -> String {
        let mut text = text.to_owned();
        edit.apply(&mut text);
        if edit.select.is_empty() {
            text.insert(edit.select.start, '|');
        } else {
            text.insert(edit.select.end, '|');
            text.insert(edit.select.start, '|');
        }
        text
    }

    fn run(text: &str, command: impl Fn(&str, Range<usize>) -> Edit) -> String {
        let (text, at) = marked(text);
        shown(&text, &command(&text, at))
    }

    #[test]
    fn markers_go_on_and_come_off() {
        let bold = |text: &str| run(text, |t, at| toggle_marker(t, at, "**"));
        let italic = |text: &str| run(text, |t, at| toggle_marker(t, at, "*"));
        assert_eq!(bold("a |word| b"), "a **|word|** b");
        assert_eq!(bold("a **|word|** b"), "a |word| b");
        assert_eq!(bold("a |**word**| b"), "a |word| b");
        // The white space at the ends stays outside.
        assert_eq!(bold("a| word |b"), "a **|word|** b");
        // A bare caret takes the word around it and stays in place.
        assert_eq!(bold("a wo|rd b"), "a **wo|rd** b");
        assert_eq!(bold("a **wo|rd** b"), "a wo|rd b");
        assert_eq!(bold("don|'t snake_case"), "**don|'t** snake_case");
        assert_eq!(bold("snake|_case"), "**snake|_case**");
        assert_eq!(bold("über|all"), "**über|all**");
        assert_eq!(bold("a | b"), "a **|** b");
        assert_eq!(bold("a **|** b"), "a | b");
        // Italic in bold is neither lost nor taken for bold.
        assert_eq!(italic("**|word|**"), "***|word|***");
        assert_eq!(italic("***|word|***"), "**|word|**");
        assert_eq!(bold("***|word|***"), "*|word|*");
        assert_eq!(bold("*|word|*"), "***|word|***");
        assert_eq!(
            run("run |cargo test|", |t, at| toggle_marker(t, at, "`")),
            "run `|cargo test|`"
        );
    }

    #[test]
    fn a_link_selects_what_is_still_to_write() {
        assert_eq!(run("see |the docs| now", link), "see [the docs](|url|) now");
        assert_eq!(run("see do|cs", link), "see [docs](|url|)");
        assert_eq!(run("see |https://a.b/c|", link), "see [|](https://a.b/c)");
        assert_eq!(run("see | now", link), "see [|](url) now");
    }

    #[test]
    fn enter_continues_a_list_and_ends_it() {
        let next = |line: &str| match newline(line, "") {
            Newline::Continue(next) => next,
            other => format!("{other:?}"),
        };
        assert_eq!(next("- one"), "- ");
        assert_eq!(next("  * one"), "  * ");
        assert_eq!(next("9. nine"), "10. ");
        assert_eq!(next("2) two"), "3) ");
        // A new task is open, whatever the last one was.
        assert_eq!(next("- [x] done"), "- [ ] ");
        assert_eq!(next("> quoted"), "> ");
        assert_eq!(next("> - item"), "> - ");
        assert_eq!(newline("- ", ""), Newline::End(0));
        assert_eq!(newline("  - [ ] ", ""), Newline::End(0));
        assert_eq!(newline("> - ", ""), Newline::End(2));
        assert_eq!(newline("> ", ""), Newline::End(0));
        // Text after the caret moves to the new item.
        assert_eq!(newline("- ", "rest"), Newline::Continue("- ".to_owned()));
        for plain in [
            "text",
            "    code",
            "- - -",
            "***",
            "-5 degrees",
            "1.5 m",
            "2024",
            "",
        ] {
            assert_eq!(newline(plain, ""), Newline::Plain, "{plain:?}");
        }
    }

    #[test]
    fn fences_hold_no_lists() {
        let text = "```yaml\n- a\n```\n- b\n~~~~\n```\n- c\n~~~~\n- d";
        let at = |item: &str| text.find(item).unwrap();
        assert!(in_fence(text, at("- a")));
        assert!(!in_fence(text, at("- b")));
        assert!(in_fence(text, at("- c")));
        assert!(!in_fence(text, at("- d")));
    }

    #[test]
    fn tab_moves_list_items_a_level() {
        let tab = |text: &str| run(text, |t, at| indent(t, at, false).expect("an item"));
        let back = |text: &str| run(text, |t, at| indent(t, at, true).expect("an item"));
        assert_eq!(tab("- a\n- b|"), "- a\n  - b|");
        assert_eq!(tab("1. a\n2. |b"), "1. a\n   2. |b");
        assert_eq!(back("- a\n  - b|"), "- a\n- b|");
        assert_eq!(back("- a\n\t- b|"), "- a\n- b|");
        assert_eq!(tab("|- a\n\n- b|"), "  |- a\n\n  - b|");
        assert_eq!(tab("> - a|"), ">   - a|");
        assert_eq!(back(">   - a|"), "> - a|");
        assert_eq!(indent("- a", 3..3, true), None, "nothing to take back");
        assert_eq!(indent("plain", 2..2, false), None);
    }

    #[test]
    fn a_task_marker_toggles_only_where_one_is() {
        assert_eq!(toggled_task("- [ ] a", 2), Some((2..5, "[x]")));
        assert_eq!(toggled_task("- [X] a", 2), Some((2..5, "[ ]")));
        assert_eq!(toggled_task("- [ ] a", 3), None);
        assert_eq!(toggled_task("- ü", 3), None);
        assert_eq!(toggled_task("", 9), None);
    }

    #[test]
    fn the_slash_menu_inserts_blocks() {
        let pick = |text: &str| {
            let (text, at) = marked(text);
            let (slash, query) = slash_query(&text, at.end).expect("a slash");
            let block = blocks_for(query)[0];
            shown(&text, &insert_block(&text, slash, at.end, block))
        };
        assert_eq!(pick("/|"), "# |");
        assert_eq!(pick("/h2|"), "## |");
        assert_eq!(blocks_for("ta").len(), 1, "only Table, not a task");
        assert_eq!(blocks_for("tas")[0].name, "Checkbox");
        assert_eq!(pick("- a\n- /todo|"), "- a\n- [ ] |");
        assert_eq!(pick("/code|\nnext"), "```\n|\n```\nnext");
        assert_eq!(pick("> /code|"), "> ```\n> |\n> ```");
        assert_eq!(
            pick("/table|"),
            "| |Column 1| | Column 2 |\n| --- | --- |\n|  |  |"
        );
        // Right under a paragraph `---` would make it a heading.
        assert_eq!(pick("para\n/div|"), "para\n\n---\n|");
        assert_eq!(pick("para\n\n/div|"), "para\n\n---\n|");
        assert_eq!(pick("> para\n> /div|"), "> para\n> \n> ---\n> |");

        let none = |text: &str| {
            let (text, at) = marked(text);
            slash_query(&text, at.end).is_none()
        };
        assert!(none("and /us|"));
        assert!(none("/usr/bin|"));
        assert!(none("a|"));
        assert!(blocks_for("usr").is_empty());
        for block in &BLOCKS {
            assert!(
                block.text.get(block.select.clone()).is_some(),
                "{}",
                block.name
            );
        }
    }
}
