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

use crate::md_edit::{self, Fence};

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
}

/// One [`Style`] per byte of a line.
struct Styles(Vec<Style>);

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

fn line_styles(line: &str, state: State) -> Vec<Style> {
    let mut styles = Styles(vec![Style::default(); line.len()]);
    let all = 0..line.len();
    if line.is_empty() || line.len() > MAX_STYLED_LINE {
        return styles.0;
    }
    match state {
        State::FrontMatterStart | State::FrontMatter | State::Code(_) => {
            let sign = state == State::FrontMatterStart || state.after(line) == State::Text;
            styles.set(all, |style| {
                style.mono = true;
                style.dim = sign;
                style.quiet = !matches!(state, State::Code(_));
            });
            return styles.0;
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
        return styles.0;
    }
    if is_rule(rest) || !rest.is_empty() && rest.trim_end().bytes().all(|b| b == b'=') {
        styles.dim(all);
        return styles.0;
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
        return styles.0;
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
        return styles.0;
    }
    inline_styles(line, body, &mut styles);
    styles.0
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
    width: f32,
    pixels_per_point: f32,
}

impl Look {
    fn of(ui: &egui::Ui, width: f32, preview_headings: bool) -> Self {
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

    fn lay_out(&self, ui: &egui::Ui, line: &str, state: State) -> Arc<Galley> {
        let styles = line_styles(line, state);
        let mut sections = Vec::new();
        let mut start = 0;
        for run in styles.chunk_by(|a, b| a == b) {
            sections.push(self.section(start..start + run.len(), run[0]));
            start += run.len();
        }
        if sections.is_empty() {
            sections.push(self.section(0..0, Style::default()));
        }
        let job = self.job(line.to_owned(), sections);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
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
}

/// How the preview draws code blocks, for one edited in place.
pub(crate) struct CodeStyle {
    pub(crate) theme: String,
    pub(crate) line_height: f32,
}

/// Room left and right of the code in its block, as in the preview.
const CODE_INDENT: f32 = 14.0;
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
        let look = Look::of(ui, width, self.preview_headings);
        let probe = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap("Markdown".to_owned(), look.font.clone(), look.text)
        });
        let laid = match &mut self.laid {
            Some(laid) if laid.look == look && Arc::ptr_eq(&laid.probe, &probe) => {
                if laid.unsettled.is_some() || laid.galley.text() != text {
                    laid.update(ui, text);
                }
                laid
            }
            laid => laid.insert(Laid::new(ui, look, probe, text)),
        };
        Arc::clone(&laid.galley)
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
            return self.layout(ui, text, width);
        };
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let width = (width - 2.0 * CODE_INDENT).round().max(1.0);
        let weak = ui.visuals().weak_text_color();
        let key = egui::util::hash((
            text,
            &style.theme,
            style.line_height.to_bits(),
            mono.size.to_bits(),
            width.to_bits(),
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
            job.wrap.max_width = width;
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
            galleys.push(look.lay_out(ui, line, state));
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
        }
    }

    fn update(&mut self, ui: &egui::Ui, text: &str) {
        let mut changed = self.replace_changed_lines(ui, text);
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
            galleys.push(self.look.lay_out(ui, line, state));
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
                self.galleys[index] = self.look.lay_out(ui, line, state);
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
        let styles = line_styles(line, state);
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
                let look = Look::of(ui, 90.0, false);
                let sections = vec![look.section(0..text.len(), Style::default())];
                let job = look.job(text.to_owned(), sections);
                let egui = ui.fonts_mut(|fonts| fonts.layout_job(job));
                assert_eq!(rows(&ours), rows(&egui), "{text:?}");
                assert_eq!(ours.end().index, egui.end().index);
            });
        }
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
