// SPDX-License-Identifier: GPL-3.0-or-later
//! The editor's Markdown colouring (devlog 240): larger headings, real bold
//! and italic, dimmed signs, while the text stays the file's own.
//!
//! [`EditorText`] is the `TextEdit`'s layouter. It keeps one laid-out galley
//! per line and lays out only the lines an edit changed, then joins them with
//! `Galley::concat`; egui's own layouter hashes the whole text every frame.
//! [`line_styles`] styles one line knowing only what it starts in ([`State`]).

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self,
    text::{ByteIndex, LayoutJob, LayoutSection, TextFormat},
    Color32, FontFamily, FontId, Galley, Stroke,
};
use egui_commonmark_extended::{
    CommonMarkCache, EMPHASIS_FONT_FAMILY, HEADING_FONT_FAMILY, STRONG_EMPHASIS_FONT_FAMILY,
    STRONG_FONT_FAMILY,
};
use pulldown_cmark::{Event, Options, Tag, TagEnd};

use crate::{
    md_edit::{self, Fence},
    soft_breaks::{SoftBreaks, NO_ROOM},
};

/// A longer line is laid out plain: parsing it on every key would add up.
const MAX_STYLED_LINE: usize = 20_000;

/// Front matter that is not closed within so many lines is none.
const MAX_FRONT_MATTER_LINES: usize = 200;

/// How long one frame restyles lines whose text did not change, when a code
/// fence above them was opened or closed. The next frame goes on.
const RESTYLE_BUDGET: Duration = Duration::from_millis(8);

/// What a line starts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Text,
    /// The line `---` that opens front matter.
    FrontMatterStart,
    FrontMatter,
    Code(Fence),
}

impl State {
    fn at_start_of(text: &str) -> Self {
        let mut lines = text.lines();
        let opens = lines.next().is_some_and(|line| line.trim_end() == "---");
        if opens && lines.take(MAX_FRONT_MATTER_LINES).any(closes_front_matter) {
            Self::FrontMatterStart
        } else {
            Self::Text
        }
    }

    fn after(self, line: &str) -> Self {
        match self {
            Self::FrontMatterStart => Self::FrontMatter,
            Self::FrontMatter if closes_front_matter(line) => Self::Text,
            Self::FrontMatter => Self::FrontMatter,
            Self::Text => Fence::after(None, line).map_or(Self::Text, Self::Code),
            Self::Code(fence) => Fence::after(Some(fence), line).map_or(Self::Text, Self::Code),
        }
    }
}

fn closes_front_matter(line: &str) -> bool {
    matches!(line.trim_end(), "---" | "...")
}

/// How one character is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Style {
    /// 1 to 6 in a heading, else 0.
    heading: u8,
    strong: bool,
    italic: bool,
    strike: bool,
    /// The code font.
    mono: bool,
    /// On inline code's background.
    chip: bool,
    /// In a quote, or front matter: behind the text, as in the preview.
    quiet: bool,
    link: bool,
    /// A Markdown sign, or an address: there, but behind the text.
    dim: bool,
    /// Takes no room: an address whose link the caret is not in.
    hidden: bool,
}

/// A link or picture in a line, and the address after its text, `(…)`.
#[derive(Clone, Debug, PartialEq)]
struct Address {
    whole: Range<usize>,
    address: Range<usize>,
}

/// One [`Style`] per byte of a line, and the addresses in it.
struct Styles(Vec<Style>, Vec<Address>);

impl Styles {
    fn set(&mut self, range: Range<usize>, change: impl Fn(&mut Style)) {
        if let Some(styles) = self.0.get_mut(range) {
            styles.iter_mut().for_each(change);
        }
    }

    fn dim(&mut self, range: Range<usize>) {
        self.set(range, |style| style.dim = true);
    }

    /// Dim `len` bytes at each end of `range`.
    fn dim_ends(&mut self, range: &Range<usize>, len: usize) {
        if range.len() >= 2 * len {
            self.dim(range.start..range.start + len);
            self.dim(range.end - len..range.end);
        }
    }

    /// Dim every `<…>` in `range` of `line`.
    fn dim_tags(&mut self, line: &str, range: Range<usize>) {
        let mut at = range.start;
        while let Some(open) = line[at..range.end].find('<') {
            let open = at + open;
            let close = line[open..range.end]
                .find('>')
                .map_or(range.end, |len| open + len + 1);
            self.dim(open..close);
            at = close;
        }
    }
}

fn is_rule(text: &str) -> bool {
    ['-', '*', '_'].iter().any(|&mark| {
        text.chars().filter(|&c| c == mark).count() >= 3
            && text.chars().all(|c| c == mark || c == ' ' || c == '\t')
    })
}

fn line_styles(line: &str, state: State) -> Styles {
    let mut styles = Styles(vec![Style::default(); line.len()], Vec::new());
    let all = 0..line.len();
    if line.is_empty() || line.len() > MAX_STYLED_LINE {
        return styles;
    }
    match state {
        State::FrontMatterStart | State::FrontMatter | State::Code(_) => {
            let sign = state == State::FrontMatterStart || state.after(line) == State::Text;
            styles.set(all, |style| {
                style.mono = true;
                style.dim = sign;
                style.quiet = !matches!(state, State::Code(_));
            });
            return styles;
        }
        State::Text => {}
    }

    let (indent, body) = md_edit::line_parts(line);
    let rest = &line[indent..];
    if matches!(state.after(line), State::Code(_)) {
        styles.dim(0..indent);
        styles.set(indent..line.len(), |style| {
            style.mono = true;
            style.dim = true;
        });
        return styles;
    }
    if is_rule(rest) || !rest.is_empty() && rest.trim_end().bytes().all(|b| b == b'=') {
        styles.dim(all);
        return styles;
    }
    // Quote signs, a list marker and a task's box.
    styles.dim(0..body);
    if line[..indent].contains('>') {
        styles.set(body..line.len(), |style| style.quiet = true);
    }
    let text = &line[body..];

    let marks = text.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&marks) && matches!(text.as_bytes().get(marks), None | Some(b' ' | b'\t')) {
        styles.set(body..line.len(), |style| style.heading = marks as u8);
        styles.dim(body..body + marks);
        inline_styles(line, body + marks, &mut styles);
        return styles;
    }
    if text.starts_with('|') {
        // One width per character keeps the columns below each other.
        styles.set(body..line.len(), |style| style.mono = true);
        let is_delimiter = text
            .bytes()
            .all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t'));
        for (at, c) in text.char_indices() {
            if c == '|' || is_delimiter {
                styles.dim(body + at..body + at + 1);
            }
        }
    }
    // `[label]: address`, which the parser takes without an event.
    if let Some(end) = text.starts_with('[').then(|| text.find("]:")).flatten() {
        styles.set(body + 1..body + end, |style| style.link = true);
        styles.dim(body..body + 1);
        if text.starts_with("[^") {
            styles.dim(body + end..body + end + 2);
            inline_styles(line, body + end + 2, &mut styles);
        } else {
            styles.dim(body + end..line.len());
        }
        return styles;
    }
    inline_styles(line, body, &mut styles);
    styles
}

/// Bold, italic, code, links and so on in `line` from `from` on, read by the
/// parser the preview uses.
fn inline_styles(line: &str, from: usize, styles: &mut Styles) {
    let from = from + (line[from..].len() - line[from..].trim_start().len());
    let text = &line[from..];
    if !text
        .bytes()
        .any(|b| matches!(b, b'*' | b'_' | b'`' | b'~' | b'[' | b'<' | b'$' | b'\\'))
    {
        return;
    }
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH | Options::ENABLE_WIKILINKS;
    // The links and images around the event, each with the reach of the
    // events inside: what lies outside that is the link's own signs.
    let mut links: Vec<Option<Range<usize>>> = Vec::new();
    let run = |range: &Range<usize>, mark: u8| {
        line.as_bytes()[range.clone()]
            .iter()
            .take_while(|&&b| b == mark)
            .count()
    };
    let read = egui_commonmark_extended::ReadText::new(text, options);
    for (event, range) in read.events() {
        let range = from + range.start..from + range.end;
        if let Event::End(TagEnd::Link | TagEnd::Image) = event {
            if let Some(inner) = links.pop() {
                let inner = inner.unwrap_or(range.start..range.start);
                styles.set(inner.clone(), |style| style.link = true);
                styles.dim(range.start..inner.start);
                styles.dim(inner.end..range.end);
                if line[inner.end..range.end].starts_with("](") {
                    styles.1.push(Address {
                        address: inner.end + 1..range.end,
                        whole: range.clone(),
                    });
                }
            }
        }
        if let Some(inner) = links.last_mut() {
            let reach = inner.get_or_insert(range.clone());
            *reach = reach.start.min(range.start)..reach.end.max(range.end);
        }
        match event {
            Event::Start(Tag::Strong) => {
                styles.set(range.clone(), |style| style.strong = true);
                styles.dim_ends(&range, 2);
            }
            Event::Start(Tag::Emphasis) => {
                styles.set(range.clone(), |style| style.italic = true);
                styles.dim_ends(&range, 1);
            }
            Event::Start(Tag::Strikethrough) => {
                styles.set(range.clone(), |style| style.strike = true);
                styles.dim_ends(&range, run(&range, b'~'));
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => links.push(None),
            Event::Code(_) => {
                let ticks = run(&range, b'`');
                styles.set(range.clone(), |style| style.mono = true);
                styles.set(range.start + ticks..range.end - ticks, |style| {
                    style.chip = true;
                });
                styles.dim_ends(&range, ticks);
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => {
                styles.set(range.clone(), |style| style.mono = true);
                // `$…$` or `\(…\)`.
                let signs = run(&range, b'$');
                styles.dim_ends(&range, if signs == 0 { 2 } else { signs });
            }
            Event::Html(_) | Event::InlineHtml(_) => styles.dim_tags(line, range),
            _ => {}
        }
    }
}

/// The colours and sizes the styles are drawn in, and the wrap width: a
/// change of any lays out every line again.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    font: FontId,
    mono: FontId,
    line_height: f32,
    text: Color32,
    strong: Color32,
    weak: Color32,
    link: Color32,
    chip: Color32,
    /// Headings as large as the preview's: a block edited in place.
    preview_headings: bool,
    /// Emphasis has its own faces instead of being slanted.
    italics: bool,
    /// How the lists of a block edited in place are set in.
    lists: Lists,
    width: f32,
    pixels_per_point: f32,
}

/// Where the preview starts a list's text, so that it does not move when its
/// block is opened: two spaces of a text face are hardly to be seen.
#[derive(Clone, Debug, Default, PartialEq)]
struct Lists {
    /// The room of an item's marker, and how much further in the marker of
    /// the next level is.
    marker: f32,
    step: f32,
    /// How many spaces the items of each level are in, smallest first.
    levels: Vec<usize>,
}

/// Deeper lists are not set in any further.
const MAX_LIST_LEVELS: usize = 8;

/// The spaces before a list item in `line`, and the bytes of its marker with
/// the space after it. A task's box belongs to its text here.
fn list_item(line: &str) -> Option<(usize, Range<usize>)> {
    let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[spaces..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let sign = match rest.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => 1,
        b'.' | b')' if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    let after = rest.as_bytes().get(sign)?;
    matches!(after, b' ' | b'\t').then(|| (spaces, spaces..spaces + sign + 1))
}

impl Lists {
    fn of(ui: &egui::Ui, text: &str) -> Self {
        let mut levels: Vec<usize> = Vec::new();
        for (spaces, _) in text.lines().filter_map(list_item) {
            if let Err(at) = levels.binary_search(&spaces) {
                levels.insert(at, spaces);
            }
        }
        if levels.is_empty() {
            return Self::default();
        }
        levels.truncate(MAX_LIST_LEVELS);
        let [marker, step] = egui_commonmark_extended::list_insets(ui, LIST_SPACES);
        Self {
            marker,
            step,
            levels,
        }
    }

    /// The room to add before the spaces that start `line` and before the one
    /// after its marker, and where its text then starts, its later rows too.
    /// `natural` measures a piece of text.
    fn insets(&self, line: &str, natural: impl Fn(&str) -> f32) -> (Vec<(usize, f32)>, f32) {
        let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
        let first = self.levels.first();
        if first.is_none_or(|&first| spaces < first) || spaces == line.len() {
            return (Vec::new(), 0.0);
        }
        let item = list_item(line);
        let above = self.levels.partition_point(|&level| match item {
            Some(_) => level < spaces,
            None => level < spaces.max(1),
        });
        // Text under an item is as far in as the item's own.
        let start = match item {
            Some(_) => above as f32 * self.step,
            None if spaces == 0 => 0.0,
            None => above.saturating_sub(1) as f32 * self.step + self.marker,
        };
        let mut insets = Vec::new();
        let mut text = 0.0;
        let mut set_in = |at: usize, width: f32, natural: f32| {
            let room = (width - natural).max(0.0);
            insets.push((at, room));
            text += natural + room;
        };
        if spaces > 0 {
            set_in(0, start, natural(&line[..spaces]));
        }
        if let Some((_, marker)) = item {
            set_in(marker.end - 1, self.marker, natural(&line[marker]));
        }
        (insets, text)
    }
}

impl Look {
    fn of(ui: &egui::Ui, width: f32, preview_headings: bool, lists: Lists) -> Self {
        let visuals = ui.visuals();
        let font = egui::TextStyle::Body.resolve(ui.style());
        Self {
            // The preview's.
            line_height: (font.size * 1.5)
                .round()
                .max(ui.fonts_mut(|fonts| fonts.row_height(&font))),
            mono: FontId::monospace(egui::TextStyle::Monospace.resolve(ui.style()).size),
            font,
            text: visuals.text_color(),
            strong: visuals.widgets.active.fg_stroke.color,
            weak: visuals.weak_text_color(),
            link: visuals.hyperlink_color,
            chip: visuals.code_bg_color,
            preview_headings,
            italics: crate::system_fonts::has_italics(ui.ctx()),
            lists,
            // As egui's layout cache rounds it.
            width: width.round(),
            pixels_per_point: ui.ctx().pixels_per_point(),
        }
    }

    /// How much larger than the text a heading is. Less than in the preview:
    /// the outline of the text should show, the lines not jump. A block
    /// edited in place stands among the preview's own.
    fn heading_scale(&self, level: u8) -> f32 {
        if self.preview_headings {
            // The renderer's `heading_font_size`.
            return match level {
                0 => 1.0,
                1 => 2.0,
                2 => 1.65,
                3 => 1.4,
                4 => 1.2,
                5 => 1.0,
                _ => 0.875,
            };
        }
        match level {
            1 => 1.5,
            2 => 1.3,
            3 => 1.15,
            _ => 1.0,
        }
    }

    fn format(&self, style: Style) -> TextFormat {
        if style.hidden {
            return TextFormat {
                line_height: Some(1.0),
                valign: egui::Align::Center,
                ..TextFormat::simple(
                    FontId::new(HIDDEN_FONT, self.font.family.clone()),
                    Color32::TRANSPARENT,
                )
            };
        }
        let scale = self.heading_scale(style.heading);
        let font_id = if style.mono {
            FontId::new(self.mono.size * scale, self.mono.family.clone())
        } else {
            // Signs keep the plain face: bold ones would stand out again.
            let family = if style.dim {
                self.font.family.clone()
            } else if style.heading > 0 {
                FontFamily::Name(HEADING_FONT_FAMILY.into())
            } else if style.italic && self.italics {
                let strong = style.strong;
                let name = if strong {
                    STRONG_EMPHASIS_FONT_FAMILY
                } else {
                    EMPHASIS_FONT_FAMILY
                };
                FontFamily::Name(name.into())
            } else if style.strong {
                FontFamily::Name(STRONG_FONT_FAMILY.into())
            } else {
                self.font.family.clone()
            };
            FontId::new(self.font.size * scale, family)
        };
        let color = if style.dim {
            self.weak
        } else if style.link {
            self.link
        } else if self.preview_headings && style.heading == 6 {
            self.weak
        } else if style.strong || style.heading > 0 {
            self.strong
        } else if style.quiet {
            self.weak
        } else {
            self.text
        };
        TextFormat {
            font_id,
            color,
            // A background is as high as its text's line: the code font's own
            // height fits around the code. The ticks beside it keep the row's.
            line_height: (!style.chip).then(|| {
                // The preview sets its headings' lines tighter, at 1.3.
                let tighter = if self.preview_headings && style.heading > 0 {
                    1.3 / 1.5
                } else {
                    1.0
                };
                (self.line_height * scale * tighter).round()
            }),
            expand_bg: 2.0,
            italics: style.italic
                && !style.dim
                && (style.mono || style.heading > 0 || !self.italics),
            background: if style.chip {
                self.chip
            } else {
                Color32::TRANSPARENT
            },
            // The line would hide the `~~` themselves.
            strikethrough: if style.strike && !style.dim {
                Stroke::new(1.0, color)
            } else {
                Stroke::NONE
            },
            // Faces of different height share the line's middle.
            valign: egui::Align::Center,
            ..Default::default()
        }
    }

    fn job(&self, text: String, sections: Vec<LayoutSection>) -> LayoutJob {
        let mut job = LayoutJob {
            text,
            sections,
            // As `TextEdit`'s own: hiding a typed space feels weird.
            keep_trailing_whitespace: true,
            ..Default::default()
        };
        job.wrap.max_width = self.width;
        job
    }

    /// `caret` is where in the line the caret is: the link it is in, or at an
    /// end of, shows its address. The others' would push the text around when
    /// a block is opened (devlog 279).
    fn lay_out(
        &self,
        ui: &egui::Ui,
        line: &str,
        state: State,
        caret: Option<usize>,
    ) -> Arc<Galley> {
        // The signs without room are read as spaces, and drawn as nothing.
        let signs: Vec<usize> = line.match_indices(NO_ROOM).map(|(at, _)| at).collect();
        let read = line.replace(NO_ROOM, " ");
        let line = read.as_str();
        let mut styles = line_styles(line, state);
        for at in signs {
            styles.set(at..at + 1, |style| style.hidden = true);
        }
        // A table's rows are not wrapped, and its cells line up as written.
        if self.preview_headings && self.width.is_finite() {
            for link in std::mem::take(&mut styles.1) {
                let edited =
                    caret.is_some_and(|at| (link.whole.start..=link.whole.end).contains(&at));
                if !edited {
                    styles.set(link.address, |style| style.hidden = true);
                }
            }
        }
        let (insets, hang) = match state {
            State::Text if !self.lists.levels.is_empty() => {
                self.lists.insets(line, |text| self.natural_width(ui, text))
            }
            _ => (Vec::new(), 0.0),
        };
        // Later rows start below the item's text: the line is laid out in
        // the room right of there, its marker reaching out of it to the left.
        let hang = {
            let pixels = self.pixels_per_point;
            (hang.min(self.width / 2.0) * pixels).round() / pixels
        };
        let mut sections = Vec::new();
        let mut start = 0;
        for run in styles.0.chunk_by(|a, b| a == b) {
            let end = start + run.len();
            let mut room = 0.0;
            for &(at, inset) in &insets {
                if (start..end).contains(&at) {
                    if at > start {
                        let mut section = self.section(start..at, run[0]);
                        section.leading_space = room;
                        sections.push(section);
                        start = at;
                    }
                    room = inset;
                }
            }
            let mut section = self.section(start..end, run[0]);
            section.leading_space = room;
            sections.push(section);
            start = end;
        }
        if sections.is_empty() {
            sections.push(self.section(0..0, Style::default()));
        }
        sections[0].leading_space -= hang;
        let mut job = self.job(line.to_owned(), sections);
        job.wrap.max_width -= hang;
        let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        if hang > 0.0 {
            let galley = Arc::make_mut(&mut galley);
            for row in &mut galley.rows {
                row.pos.x += hang;
            }
        }
        galley
    }

    fn natural_width(&self, ui: &egui::Ui, text: &str) -> f32 {
        ui.fonts_mut(|fonts| {
            let glyphs = text.chars().map(|c| fonts.glyph_width(&self.font, c));
            glyphs.sum()
        })
    }

    fn section(&self, range: Range<usize>, style: Style) -> LayoutSection {
        LayoutSection {
            leading_space: 0.0,
            byte_range: ByteIndex(range.start)..ByteIndex(range.end),
            format: self.format(style),
        }
    }
}

struct Line {
    /// Without its line break.
    len: usize,
    /// What it was laid out in.
    state: State,
}

struct Laid {
    look: Look,
    /// A galley egui's own cache holds. That cache is emptied when the font
    /// texture is built anew, and every galley kept here is then stale: the
    /// probe comes back as another one.
    probe: Arc<Galley>,
    /// Of the whole text; its job holds the text.
    galley: Arc<Galley>,
    lines: Vec<Line>,
    /// One per line, beside `lines` so that they join without a copy.
    galleys: Vec<Arc<Galley>>,
    /// The top and bottom of each code block, top to bottom.
    code_blocks: Vec<(f32, f32)>,
    /// The first line whose state is not checked yet (`RESTYLE_BUDGET`).
    unsettled: Option<usize>,
    /// The caret's byte this was laid out for, and the line laid out with it.
    caret: Option<usize>,
    caret_line: Option<usize>,
}

/// The editor's laid-out text, kept from frame to frame. Dropped while no
/// editor shows, since it is many times the text's size.
#[derive(Default)]
pub(crate) struct EditorText {
    laid: Option<Laid>,
    /// For a block edited in place (devlog 241).
    pub(crate) preview_headings: bool,
    /// The code block edited in place: what it was made of, and its job.
    code: Option<(u64, LayoutJob)>,
    /// The caret's byte in the block edited in place.
    caret: Option<usize>,
    /// The line breaks of that block that are none on the page.
    pub(crate) breaks: SoftBreaks,
}

/// How the preview draws code blocks, for one edited in place.
pub(crate) struct CodeStyle {
    pub(crate) theme: String,
    pub(crate) line_height: f32,
}

/// Room left and right of the code in its block, as in the preview.
const CODE_INDENT: f32 = 14.0;
/// The renderer's `indentation_spaces`.
pub(crate) const LIST_SPACES: usize = 2;
/// A size no text takes any room in.
const HIDDEN_FONT: f32 = 0.02;
/// The lines with the fences take the place of the block's padding above and
/// below its code, so the code stays where it was.
const FENCE_ROW: f32 = 10.0;
const FENCE_FONT: f32 = 11.0;
/// Longer code is not coloured again at each key.
const MAX_COLOURED_CODE: usize = 100_000;

/// The language, the end of the first line and the start of the closing
/// fence, for a text that is one fenced code block and nothing else.
fn code_block_parts(text: &str) -> Option<(&str, usize, usize)> {
    let first = text.find('\n').map_or(text.len(), |at| at + 1);
    let opening = &text[..first];
    if !opening.starts_with(['`', '~']) {
        return None;
    }
    let fence = Fence::after(None, opening.trim_end())?;
    let info = opening.trim_start_matches(['`', '~']).trim();
    let lang = info.split([' ', ',', '{']).next().unwrap_or_default();
    let mut at = first;
    for line in text[first..].split_inclusive('\n') {
        if Fence::after(Some(fence), line.trim_end()).is_none() {
            let rest = &text[at + line.len()..];
            return rest.trim().is_empty().then_some((lang, first, at));
        }
        at += line.len();
    }
    Some((lang, first, text.len()))
}

/// Whether a block is a table: its rows are not wrapped, or nobody could tell
/// which cell belongs to which column (devlog 274).
pub(crate) fn is_table(text: &str) -> bool {
    let mut lines = text.lines();
    let has_cells = lines.next().is_some_and(|line| line.contains('|'));
    has_cells
        && lines.next().is_some_and(|line| {
            line.contains('|')
                && line.contains('-')
                && line
                    .bytes()
                    .all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t'))
        })
}

/// How far a block's text is in from the sides of the block.
pub(crate) fn block_indent(text: &str) -> f32 {
    code_block_parts(text).map_or(0.0, |_| CODE_INDENT)
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 4096;
    let len = a.len().min(b.len());
    let mut at = 0;
    while at + BLOCK <= len && a[at..at + BLOCK] == b[at..at + BLOCK] {
        at += BLOCK;
    }
    at + a[at..len]
        .iter()
        .zip(&b[at..len])
        .take_while(|(a, b)| a == b)
        .count()
}

fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 4096;
    let len = a.len().min(b.len());
    let mut at = 0;
    while at + BLOCK <= len
        && a[a.len() - at - BLOCK..a.len() - at] == b[b.len() - at - BLOCK..b.len() - at]
    {
        at += BLOCK;
    }
    at + a[a.len() - len..a.len() - at]
        .iter()
        .rev()
        .zip(b[b.len() - len..b.len() - at].iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
}

impl EditorText {
    /// The galley of `text` wrapped at `width`, for `TextEdit::layouter`.
    pub(crate) fn layout(&mut self, ui: &egui::Ui, text: &str, width: f32) -> Arc<Galley> {
        let lists = if self.preview_headings && width.is_finite() {
            Lists::of(ui, text)
        } else {
            Lists::default()
        };
        let look = Look::of(ui, width, self.preview_headings, lists);
        let caret = self.caret.filter(|_| self.preview_headings);
        let probe = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap("Markdown".to_owned(), look.font.clone(), look.text)
        });
        let laid = match &mut self.laid {
            Some(laid) if laid.look == look && Arc::ptr_eq(&laid.probe, &probe) => {
                if laid.unsettled.is_some() || laid.caret != caret || laid.galley.text() != text {
                    laid.update(ui, text, caret);
                }
                laid
            }
            laid => {
                let laid = laid.insert(Laid::new(ui, look, probe, text));
                if caret.is_some() {
                    laid.update(ui, text, caret);
                }
                laid
            }
        };
        Arc::clone(&laid.galley)
    }

    /// Lay the block out for the caret at byte `at` from now on. Returns
    /// whether that can change how it looks.
    pub(crate) fn set_caret(&mut self, at: Option<usize>) -> bool {
        std::mem::replace(&mut self.caret, at) != at
    }

    /// The galley of a block edited in place, `width` wide with its indent:
    /// a code block in the colours and rows of the preview.
    pub(crate) fn layout_block(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        width: f32,
        style: &CodeStyle,
        cache: &CommonMarkCache,
    ) -> Arc<Galley> {
        self.preview_headings = true;
        let Some((lang, code, end)) = code_block_parts(text) else {
            self.code = None;
            let width = if is_table(text) { f32::INFINITY } else { width };
            let mut breaks = std::mem::take(&mut self.breaks);
            let galley = self.layout(ui, breaks.shown(text), width);
            self.breaks = breaks;
            return galley;
        };
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let weak = ui.visuals().weak_text_color();
        let key = egui::util::hash((
            text,
            &style.theme,
            style.line_height.to_bits(),
            mono.size.to_bits(),
            weak,
        ));
        if self.code.as_ref().is_none_or(|(of, _)| *of != key) {
            let fence = TextFormat {
                line_height: Some(FENCE_ROW),
                valign: egui::Align::Center,
                ..TextFormat::simple(FontId::monospace(FENCE_FONT), weak)
            };
            let mut job = LayoutJob {
                keep_trailing_whitespace: true,
                ..Default::default()
            };
            // Its lines stay whole, as in the preview.
            job.wrap.max_width = f32::INFINITY;
            job.append(&text[..code], 0.0, fence.clone());
            if code < end {
                let lang = if end - code > MAX_COLOURED_CODE {
                    ""
                } else {
                    lang
                };
                let coloured =
                    cache.code_job(ui, &style.theme, lang, &text[code..end], style.line_height);
                for section in coloured.sections {
                    let bytes = section.byte_range.start.0..section.byte_range.end.0;
                    job.append(&coloured.text[bytes], 0.0, section.format);
                }
            }
            if end < text.len() {
                job.append(&text[end..], 0.0, fence);
            }
            debug_assert_eq!(job.text, text);
            self.code = Some((key, job));
        }
        let job = self.code.as_ref().expect("made above").1.clone();
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    /// Whether the block laid out last was a code block.
    pub(crate) fn block_is_code(&self) -> bool {
        self.code.is_some()
    }

    /// The background of the code blocks in view, for a shape reserved under
    /// the text. `text` is where the text lies: its top left and its width.
    pub(crate) fn code_backgrounds(&self, ui: &egui::Ui, text: egui::Rect) -> egui::Shape {
        let Some(laid) = &self.laid else {
            return egui::Shape::Noop;
        };
        let clip = ui.clip_rect();
        let fill = ui.visuals().extreme_bg_color;
        let first = laid
            .code_blocks
            .partition_point(|block| text.top() + block.1 < clip.top());
        laid.code_blocks[first..]
            .iter()
            .take_while(|block| text.top() + block.0 <= clip.bottom())
            .map(|&(top, bottom)| {
                let rect = egui::Rect::from_x_y_ranges(
                    text.x_range(),
                    text.top() + top..=text.top() + bottom,
                )
                .expand2(egui::vec2(8.0, 2.0));
                egui::Shape::rect_filled(rect, 6.0, fill)
            })
            .collect::<Vec<_>>()
            .into()
    }
}

impl Laid {
    fn new(ui: &egui::Ui, look: Look, probe: Arc<Galley>, text: &str) -> Self {
        let mut state = State::at_start_of(text);
        let mut lines = Vec::new();
        let mut galleys = Vec::new();
        for line in text.split('\n') {
            lines.push(Line {
                len: line.len(),
                state,
            });
            galleys.push(look.lay_out(ui, line, state, None));
            state = state.after(line);
        }
        let galley = join(&look, text, &galleys);
        Self {
            look,
            probe,
            code_blocks: code_blocks(&galley, &lines, &galleys),
            galley,
            lines,
            galleys,
            unsettled: None,
            caret: None,
            caret_line: None,
        }
    }

    /// The line byte `at` of the text is in, and where in it.
    fn line_at(&self, at: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for (index, line) in self.lines.iter().enumerate() {
            if at <= start + line.len {
                return Some((index, at - start));
            }
            start += line.len + 1;
        }
        None
    }

    /// Lay out line `index` of the text laid out last again, for the caret at
    /// `caret` in it.
    fn lay_out_line(&mut self, ui: &egui::Ui, index: usize, caret: Option<usize>) {
        let start: usize = self.lines[..index].iter().map(|line| line.len + 1).sum();
        let line = &self.lines[index];
        let galley = Arc::clone(&self.galley);
        let text = &galley.text()[start..start + line.len];
        self.galleys[index] = self.look.lay_out(ui, text, line.state, caret);
    }

    fn update(&mut self, ui: &egui::Ui, text: &str, caret: Option<usize>) {
        // The caret's line loses what it showed for it while its number is
        // still the one it had then.
        let mut changed = false;
        if let Some(index) = self.caret_line.take() {
            self.lay_out_line(ui, index, None);
            changed = true;
        }
        changed |= self.replace_changed_lines(ui, text);
        // An edit can make or unmake front matter far above or below itself.
        let first = State::at_start_of(text);
        if self.lines[0].state != first {
            self.unsettled = Some(0);
        }
        if let Some(from) = self.unsettled.take() {
            changed |= self.settle(ui, text, from, first);
        }
        if changed {
            self.galley = join(&self.look, text, &self.galleys);
        }
        self.caret = caret;
        if let Some((index, at)) = caret.and_then(|at| self.line_at(at)) {
            let without = Arc::clone(&self.galleys[index]);
            self.lay_out_line(ui, index, Some(at));
            if !Arc::ptr_eq(&without, &self.galleys[index]) {
                self.caret_line = Some(index);
                self.galley = join(&self.look, text, &self.galleys);
                changed = true;
            }
        }
        if changed {
            self.code_blocks = code_blocks(&self.galley, &self.lines, &self.galleys);
        }
        if self.unsettled.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// Lay out the lines that differ from the text laid out last. Returns
    /// whether there were any.
    fn replace_changed_lines(&mut self, ui: &egui::Ui, text: &str) -> bool {
        let galley = Arc::clone(&self.galley);
        let old = galley.text();
        if old == text {
            return false;
        }
        let prefix = common_prefix(old.as_bytes(), text.as_bytes());
        let suffix =
            common_suffix(old.as_bytes(), text.as_bytes()).min(old.len().min(text.len()) - prefix);
        // The lines before the change, their line breaks included.
        let mut head = 0;
        let mut head_len = 0;
        while head < self.lines.len() && head_len + self.lines[head].len < prefix {
            head_len += self.lines[head].len + 1;
            head += 1;
        }
        // The lines after it, whose line break before them is unchanged too.
        let mut tail = self.lines.len();
        let mut tail_len = 0;
        while tail > head + 1 && tail_len + self.lines[tail - 1].len < suffix {
            tail_len += self.lines[tail - 1].len + 1;
            tail -= 1;
        }
        // `tail_len` counts the line break before the first tail line, which
        // ends the last changed line.
        let changed = &text[head_len..text.len() - tail_len];
        let mut state = match head.checked_sub(1) {
            Some(last) => {
                let line = &text[head_len - 1 - self.lines[last].len..head_len - 1];
                self.lines[last].state.after(line)
            }
            None => State::at_start_of(text),
        };
        let mut lines = Vec::new();
        let mut galleys = Vec::new();
        for line in changed.split('\n') {
            lines.push(Line {
                len: line.len(),
                state,
            });
            galleys.push(self.look.lay_out(ui, line, state, None));
            state = state.after(line);
        }
        let end = head + lines.len();
        // Lines not settled yet keep their place in the text after the edit.
        let unsettled = self.unsettled.map(|at| {
            if at >= tail {
                at - tail + end
            } else {
                at.min(head)
            }
        });
        self.lines.splice(head..tail, lines);
        self.galleys.splice(head..tail, galleys);
        // The line after the change may now start in another state.
        if self.lines.get(end).is_some_and(|line| line.state != state) {
            self.unsettled = Some(unsettled.map_or(end, |at| at.min(end)));
        } else {
            self.unsettled = unsettled.filter(|&at| at < self.lines.len());
        }
        true
    }

    /// Lay out the lines from `from` on again that start in another state
    /// than they were laid out in. Returns whether any did.
    fn settle(&mut self, ui: &egui::Ui, text: &str, from: usize, first: State) -> bool {
        let start = Instant::now();
        let mut changed = false;
        let mut at: usize = self.lines[..from].iter().map(|line| line.len + 1).sum();
        let mut state = match from.checked_sub(1) {
            Some(last) => {
                let line = &text[at - 1 - self.lines[last].len..at - 1];
                self.lines[last].state.after(line)
            }
            None => first,
        };
        for index in from..self.lines.len() {
            if start.elapsed() > RESTYLE_BUDGET {
                self.unsettled = Some(index);
                break;
            }
            let line = &text[at..at + self.lines[index].len];
            if self.lines[index].state != state {
                self.lines[index].state = state;
                self.galleys[index] = self.look.lay_out(ui, line, state, None);
                changed = true;
            }
            state = state.after(line);
            at += line.len() + 1;
        }
        changed
    }
}

/// Where the lines of fenced code lie in the joined `galley`, fences included.
fn code_blocks(galley: &Galley, lines: &[Line], galleys: &[Arc<Galley>]) -> Vec<(f32, f32)> {
    let is_code = |line: &Line| matches!(line.state, State::Code(_));
    let mut blocks: Vec<(f32, f32)> = Vec::new();
    let mut row = 0;
    let mut in_block = false;
    for (index, line) in lines.iter().enumerate() {
        let end = row + galleys[index].rows.len();
        // The opening fence is the line before the first one in the code.
        let code = is_code(line) || lines.get(index + 1).is_some_and(is_code);
        if code && row < end {
            let bottom = galley.rows[end - 1].rect().bottom();
            match blocks.last_mut().filter(|_| in_block) {
                Some(block) => block.1 = bottom,
                None => blocks.push((galley.rows[row].pos.y, bottom)),
            }
        }
        in_block = code;
        row = end;
    }
    blocks
}

fn join(look: &Look, text: &str, galleys: &[Arc<Galley>]) -> Arc<Galley> {
    let sections = vec![look.section(0..text.len(), Style::default())];
    let job = Arc::new(look.job(text.to_owned(), sections));
    Arc::new(Galley::concat(job, galleys, look.pixels_per_point))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One letter per character: how it is drawn.
    fn drawn(line: &str) -> String {
        drawn_in(line, State::Text)
    }

    fn drawn_in(line: &str, state: State) -> String {
        let styles = line_styles(line, state).0;
        line.char_indices()
            .map(|(at, _)| {
                let style = styles[at];
                match style {
                    _ if style.dim => '.',
                    _ if style.link => 'l',
                    _ if style.chip => 'c',
                    _ if style.mono => 'm',
                    _ if style.strong && style.italic => 'x',
                    _ if style.strong => 'b',
                    _ if style.italic => 'i',
                    _ if style.strike => 's',
                    _ if style.heading > 0 => char::from(b'0' + style.heading),
                    _ => '-',
                }
            })
            .collect()
    }

    #[test]
    fn a_line_shows_its_markdown() {
        for (line, expected) in [
            ("plain text", "----------"),
            ("a **b** c", "--..b..--"),
            ("a *b* _c_", "--.i.-.i."),
            ("***ab***", "...xx..."),
            ("snake_case_name", "---------------"),
            ("2 * 3 * 4", "---------"),
            ("~~ab~~ `cd`", "..ss..-.cc."),
            ("## Two *x*", "..22222.i."),
            ("####### no", "----------"),
            ("#tag", "----"),
            ("- one", "..---"),
            ("  12. [x] ab", "..........--"),
            ("> - **b**", "......b.."),
            ("[ab](u.md)", ".ll......."),
            ("[**b**](u)", "...l......"),
            ("![ab](u.png)", "..ll........"),
            ("[[ab]]", "..ll.."),
            ("<br>ab", "....--"),
            ("| a | **b** |", ".mmm.m..m..m."),
            ("|---|:-:|", "........."),
            ("* * *", "....."),
            ("===", "..."),
            ("[ab]: http://x", ".ll..........."),
            ("$a_b$ c_d", ".mmm.----"),
            ("```rust", "......."),
            ("```a``` b", "...c...--"),
            ("über **ß** ü", "-----..b..--"),
            ("", ""),
        ] {
            let got = drawn(line);
            assert_eq!(got.len(), line.chars().count());
            // A sign inside bold text is dim first.
            assert_eq!(got.replace(' ', "-"), expected, "{line}");
        }
    }

    #[test]
    fn code_and_front_matter_hold_no_markdown() {
        let states = |text: &str| {
            let mut state = State::at_start_of(text);
            text.split('\n')
                .map(|line| {
                    let drawn = drawn_in(line, state);
                    state = state.after(line);
                    drawn
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            states("```sh\n# **a**\n```\n**a**"),
            [".....", "mmmmmmm", "...", "..b.."]
        );
        assert_eq!(
            states("---\na: *b*\n---\n*b*"),
            ["...", "mmmmmm", "...", ".i."]
        );
        assert_eq!(states("---\n*b*"), ["...", ".i."], "a rule");
    }

    fn in_ui<R>(ctx: &egui::Context, run: impl FnMut(&mut egui::Ui) -> R) -> R {
        let mut run = run;
        let mut result = None;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| result = Some(run(ui)));
        out.textures_delta.clear();
        result.unwrap()
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        for name in [STRONG_FONT_FAMILY, HEADING_FONT_FAMILY] {
            let chain = fonts.families[&FontFamily::Proportional].clone();
            fonts.families.insert(FontFamily::Name(name.into()), chain);
        }
        ctx.set_fonts(fonts);
        ctx
    }

    fn rows(galley: &Galley) -> Vec<(egui::Pos2, egui::Vec2, String, bool)> {
        galley
            .rows
            .iter()
            .map(|row| (row.pos, row.size, row.text(), row.ends_with_newline))
            .collect()
    }

    #[test]
    fn plain_text_lies_where_egui_puts_it() {
        let ctx = context();
        for text in [
            "",
            "\n",
            "a",
            "a\n",
            "a\n\nb\n\n",
            "one two three four five\nsix",
        ] {
            in_ui(&ctx, |ui| {
                let ours = EditorText::default().layout(ui, text, 90.0);
                let look = Look::of(ui, 90.0, false, Lists::default());
                let sections = vec![look.section(0..text.len(), Style::default())];
                let job = look.job(text.to_owned(), sections);
                let egui = ui.fonts_mut(|fonts| fonts.layout_job(job));
                assert_eq!(rows(&ours), rows(&egui), "{text:?}");
                assert_eq!(ours.end().index, egui.end().index);
            });
        }
    }

    /// Where the letter `what` is drawn, and in which row.
    fn place(galley: &Galley, what: char) -> (f32, usize) {
        let found = galley.rows.iter().enumerate().find_map(|(index, row)| {
            let glyph = row.glyphs.iter().find(|glyph| glyph.chr == what)?;
            Some((row.pos.x + glyph.pos.x, index))
        });
        found.expect("drawn")
    }

    fn block(text: &mut EditorText, ui: &egui::Ui, draft: &str, caret: usize) -> Arc<Galley> {
        let style = CodeStyle {
            theme: String::new(),
            line_height: 20.0,
        };
        text.set_caret(Some(caret));
        text.layout_block(ui, draft, 300.0, &style, &CommonMarkCache::default())
    }

    #[test]
    fn a_link_shows_its_address_while_the_caret_is_in_it() {
        let ctx = context();
        let address = "https://example.com/".repeat(8);
        let draft = format!("W [a]({address}) X [b]({address}) Y  \nZ");
        let first = draft.find('[').unwrap();
        let second = draft.rfind('[').unwrap();
        in_ui(&ctx, |ui| {
            let mut text = EditorText::default();
            let mut rows = |caret| block(&mut text, ui, &draft, caret).rows.len();
            assert_eq!(rows(0), 2, "one row and the next line");
            let open = rows(first);
            assert!(open > 2, "{open}");
            assert_eq!(rows(first + address.len() / 2), open);
            assert_eq!(rows(second), open, "one at a time");
            assert_eq!(rows(draft.len()), 2);
            // Text typed before the link while it is open.
            block(&mut text, ui, &draft, first);
            let typed = format!("V\n{draft}");
            assert_eq!(block(&mut text, ui, &typed, 1).rows.len(), 3);
            assert_eq!(block(&mut text, ui, &typed, 1).text(), typed);
        });
    }

    #[test]
    fn a_list_is_set_in_as_on_the_page() {
        let ctx = context();
        in_ui(&ctx, |ui| {
            let [marker, step] = egui_commonmark_extended::list_insets(ui, LIST_SPACES);
            let mut text = EditorText::default();
            for draft in [
                "- A\n  - B\n    more C\n- D word word word word word word word word word word word word word E",
                "1. A\n    * B\n      C\n2. D word word word word word word word word word word word word word E",
            ] {
                let galley = block(&mut text, ui, draft, 0);
                let at = |what| place(&galley, what);
                let near = |x: f32, wanted: f32| assert!((x - wanted).abs() < 1.1, "{x} {wanted}");
                near(at('A').0, marker);
                near(at('B').0, step + marker);
                near(at('D').0, marker);
                assert!(at('E').1 > at('D').1, "it wraps");
                let last = galley.rows.last().unwrap();
                near(last.pos.x + last.glyphs[0].pos.x, marker);
                // A caret after the marker of a new item is where its text
                // will be.
                let new = format!("{draft}\n- ");
                let galley = block(&mut text, ui, &new, new.len());
                near(galley.pos_from_cursor(galley.end()).left(), marker);
            }
        });
    }

    #[test]
    fn code_edited_in_place_keeps_its_lines() {
        let ctx = context();
        let draft = format!("```\n{}\nb\n```", "long line ".repeat(40));
        in_ui(&ctx, |ui| {
            let galley = block(&mut EditorText::default(), ui, &draft, 0);
            assert_eq!(galley.rows.len(), 4);
        });
    }

    #[test]
    fn edits_give_what_a_fresh_layout_gives() {
        let ctx = context();
        let mut text = String::from("---\na: 1\n---\n# T\n\nsome **bold** text\n");
        let pieces = [
            "```\n", "\n", "# ", "**", "a word ", "- item\n", "---\n", "`", "ü", "~~~\n", "\n\n",
        ];
        let mut editor = EditorText::default();
        // A small fixed generator: the same edits on every run.
        let mut seed = 7_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % below
        };
        for step in 0..600 {
            let boundary = |at: usize, text: &str| {
                (0..=at)
                    .rev()
                    .find(|&at| text.is_char_boundary(at))
                    .unwrap()
            };
            let start = boundary(random(text.len() + 1), &text);
            let end = boundary((start + random(12)).min(text.len()), &text).max(start);
            let piece = if random(4) == 0 {
                ""
            } else {
                pieces[random(pieces.len())]
            };
            text.replace_range(start..end, piece);
            in_ui(&ctx, |ui| {
                let mut ours = editor.layout(ui, &text, 120.0);
                while editor.laid.as_ref().unwrap().unsettled.is_some() {
                    ours = editor.layout(ui, &text, 120.0);
                }
                let fresh = EditorText::default().layout(ui, &text, 120.0);
                assert_eq!(rows(&ours), rows(&fresh), "step {step}: {text:?}");
                assert_eq!(ours.text(), text);
                let states = |editor: &EditorText| {
                    let laid = editor.laid.as_ref().unwrap();
                    laid.lines
                        .iter()
                        .map(|l| (l.len, l.state))
                        .collect::<Vec<_>>()
                };
                let mut again = EditorText::default();
                again.layout(ui, &text, 120.0);
                assert_eq!(states(&editor), states(&again), "step {step}: {text:?}");
            });
        }
    }

    #[test]
    fn code_blocks_have_their_background() {
        let ctx = context();
        let mut editor = EditorText::default();
        in_ui(&ctx, |ui| {
            let galley = editor.layout(ui, "a\n```\nb\n```\nc\n~~~\nd", 200.0);
            let top = |row: usize| galley.rows[row].pos.y;
            let bottom = |row: usize| galley.rows[row].rect().bottom();
            let blocks = &editor.laid.as_ref().unwrap().code_blocks;
            assert_eq!(blocks, &[(top(1), bottom(3)), (top(5), bottom(6))]);
        });
    }

    #[test]
    fn an_unchanged_text_is_not_laid_out_again_until_the_fonts_change() {
        let ctx = context();
        let mut editor = EditorText::default();
        let first = in_ui(&ctx, |ui| editor.layout(ui, "# a\nb", 100.0));
        let second = in_ui(&ctx, |ui| editor.layout(ui, "# a\nb", 100.0));
        assert!(Arc::ptr_eq(&first, &second));
        let narrower = in_ui(&ctx, |ui| editor.layout(ui, "# a\nb", 80.0));
        assert!(!Arc::ptr_eq(&second, &narrower));
        let mut fonts = egui::FontDefinitions::default();
        for name in [STRONG_FONT_FAMILY, HEADING_FONT_FAMILY] {
            let chain = fonts.families[&FontFamily::Monospace].clone();
            fonts.families.insert(FontFamily::Name(name.into()), chain);
        }
        ctx.set_fonts(fonts);
        let renewed = in_ui(&ctx, |ui| editor.layout(ui, "# a\nb", 80.0));
        assert!(!Arc::ptr_eq(&narrower, &renewed), "a new font texture");
    }
}
