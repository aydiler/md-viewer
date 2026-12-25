use crate::alerts::AlertBundle;
use crate::typography::TypographyConfig;
use egui::{text::LayoutJob, RichText, TextStyle, Ui};
use std::collections::{HashMap, HashSet};
#[cfg(any(
    feature = "better_syntax_highlighting",
    feature = "mermaid",
    feature = "math"
))]
use std::sync::Arc;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
#[cfg(any(feature = "mermaid", feature = "math"))]
use std::sync::mpsc;
#[cfg(feature = "math")]
use std::sync::Mutex as StdMutex;

use crate::pulldown::ScrollableCache;

#[cfg(feature = "better_syntax_highlighting")]
use syntect::{
    highlighting::{Theme, ThemeSet},
    parsing::{SyntaxDefinition, SyntaxSet},
};

#[cfg(any(
    feature = "better_syntax_highlighting",
    feature = "mermaid",
    feature = "math"
))]
use std::sync::LazyLock;

#[cfg(feature = "better_syntax_highlighting")]
static GLOBAL_SYNTAX_SET: LazyLock<Arc<SyntaxSet>> =
    LazyLock::new(|| Arc::new(SyntaxSet::load_defaults_newlines()));

#[cfg(feature = "better_syntax_highlighting")]
const DEFAULT_THEME_LIGHT: &str = "InspiredGitHub";
#[cfg(feature = "better_syntax_highlighting")]
const DEFAULT_THEME_DARK: &str = "base16-ocean.dark";

pub struct CommonMarkOptions<'f> {
    pub indentation_spaces: usize,
    pub max_image_width: Option<usize>,
    pub show_alt_text_on_hover: bool,
    pub default_width: Option<usize>,
    /// Width bound for tables, independent of `default_width`. Tables may
    /// exceed the reading column: when set, markdown and HTML tables scroll
    /// horizontally within this width instead of the `default_width` cap, so
    /// wide tables use the full content pane while prose stays at the reading
    /// width (#64). `None` falls back to `max_width`.
    pub table_max_width: Option<usize>,
    #[cfg(feature = "better_syntax_highlighting")]
    pub theme_light: String,
    #[cfg(feature = "better_syntax_highlighting")]
    pub theme_dark: String,
    pub use_explicit_uri_scheme: bool,
    pub default_implicit_uri_scheme: String,
    pub alerts: AlertBundle,
    /// Whether to present a mutable ui for things like checkboxes
    pub mutable: bool,
    pub math_fn: Option<&'f crate::RenderMathFn>,
    pub html_fn: Option<&'f crate::RenderHtmlFn>,
    /// Typography configuration for line height and spacing
    pub typography: TypographyConfig,
    /// Opt into using the named strong font family. Callers must register
    /// `STRONG_FONT_FAMILY` in egui before enabling this to avoid lookup panics.
    pub use_strong_font_family: bool,
    /// Draw headings in [`HEADING_FONT_FAMILY`]. Off by default; the app must
    /// register that family in egui first, as for `use_strong_font_family`.
    pub use_heading_font_family: bool,
    /// Draw emphasis in [`EMPHASIS_FONT_FAMILY`] and
    /// [`STRONG_EMPHASIS_FONT_FAMILY`], real italics, instead of slanting the
    /// text's own face. Off by default; the app must register both first.
    pub use_emphasis_font_family: bool,
    /// Draw tables with a line under each row and nothing else: no frame, no
    /// fill, no lines between columns. Off by default.
    pub table_lines_only: bool,
    /// Measure a large document over several frames in `show_scrollable`
    /// instead of all in the first one (devlog 103). Off by default.
    pub progressive_measure: bool,
    /// Test hook: measure this many block boundaries per chunk instead of
    /// using the time budget, so progressive measurement is deterministic.
    #[doc(hidden)]
    pub progressive_measure_blocks: Option<usize>,
    /// Opt into parsing a leading `---` block as YAML frontmatter and rendering
    /// it as a key/value table. Off by default: enabling it changes how a
    /// document that starts with `---` is *parsed*, not just painted, so it
    /// must not silently alter existing consumers' output.
    pub render_frontmatter: bool,
    /// Opt into Obsidian-style `[[target]]`, `[[target|label]]` and
    /// `![[target]]` links. Off by default for the same reason as
    /// `render_frontmatter`: it changes how `[[…]]` is parsed. Such a link's
    /// destination is [`wikilink_destination`]`(target)`.
    pub wikilinks: bool,
    /// Lay out GitHub-style `<details>` blocks as a summary row that opens
    /// and closes the Markdown between `<details>` and `</details>`
    /// (devlog 152). Off by default: other consumers keep seeing the HTML
    /// blocks as before.
    pub details: bool,
    /// Give each top-level heading a fold toggle that hides its section, up
    /// to the next heading of the same or a higher level (devlog 195). Off by
    /// default.
    pub heading_folding: bool,
    /// Keeps the open state of `<details>` regions and heading sections per
    /// document when one viewer id shows several documents in turn (devlog
    /// 195). `None` keys them by the viewer id alone.
    pub fold_scope: Option<u64>,
    /// Size of rendered formulas, as a multiple of the resolved Body font size.
    ///
    /// `1.0` renders math at the same point size as body text. Math glyphs and
    /// dense fractions read as perceptually smaller than prose at equal point
    /// size, so a value slightly above 1.0 is often more legible. Application
    /// zoom is not a substitute: it scales the whole UI, leaving the formula
    /// and its surrounding text in the same ratio.
    pub math_scale: f32,
    /// Fetch images with an `http://` or `https://` URI. On by default. When
    /// off, such an image draws a placeholder instead and nothing is
    /// requested, so opening a document does not tell an image host who read
    /// it or when (#289). Local and `data:` images are unaffected.
    pub load_remote_images: bool,
    /// Number the lines of code blocks in a gutter on their left (devlog
    /// 189). Off by default. The numbers are painted, not text: selecting the
    /// code or its copy button never includes them.
    pub code_line_numbers: bool,
    /// Colour code blocks on a thread of their own, ahead of the reader
    /// (devlog 284). Off by default: a block's colours may then come a few
    /// frames after its text.
    pub colour_code_ahead: bool,
    /// Task items' checkboxes take clicks (devlog 239): the app reads the
    /// clicked one from `CommonMarkCache::take_clicked_task` and changes the
    /// text. Off by default.
    pub clickable_tasks: bool,
    /// Clicks on the document's text are reported (md-viewer devlog 241):
    /// the app reads the source byte clicked from
    /// `CommonMarkCache::take_text_click`. Off by default.
    pub text_clicks: bool,
    /// Tell where the text on screen lies and which source bytes it shows
    /// (md-viewer devlog 274): `CommonMarkCache::text_rows`. Off by default.
    pub text_places: bool,
    /// Leave a gap where one top-level block would be drawn (md-viewer
    /// devlog 241), for the app to draw an editor there.
    pub block_gap: Option<crate::pulldown::BlockGap>,
    /// Empty space above the document's first block.
    pub top_padding: f32,
    /// Points a scrollable viewer keeps free right of the column, beside the
    /// scrollbar's (md-viewer devlog 256).
    pub side_room: f32,
    /// How far a picture, a diagram or a table of the page may reach past the
    /// text at its left and right where it needs to (md-viewer devlog 261).
    pub wide: [f32; 2],
    /// The first level's headings, against their usual size.
    pub title_scale: f32,
    /// Whether a scrollable viewer has a bar of its own.
    pub scroll_bar: bool,
    /// Where a scrollable viewer draws the column, from where its width puts
    /// it. No part of the layout (md-viewer devlog 281).
    pub column_shift: f32,
    /// Where across the screen a scrollable viewer fades out at its top and
    /// bottom, `None` for its whole width (md-viewer devlog 259).
    pub fade_x: Option<egui::Rangef>,
    /// The text colour of inline code (#389). `None` keeps the text's own
    /// colour. Its background is egui's `Visuals::code_bg_color`.
    pub inline_code_color: Option<egui::Color32>,
    /// Inline code's font size as a share of the text's around it.
    pub inline_code_scale: f32,
}

impl std::fmt::Debug for CommonMarkOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("CommonMarkOptions");

        s.field("indentation_spaces", &self.indentation_spaces)
            .field("max_image_width", &self.max_image_width)
            .field("show_alt_text_on_hover", &self.show_alt_text_on_hover)
            .field("default_width", &self.default_width)
            .field("table_max_width", &self.table_max_width);

        #[cfg(feature = "better_syntax_highlighting")]
        s.field("theme_light", &self.theme_light)
            .field("theme_dark", &self.theme_dark);

        s.field("use_explicit_uri_scheme", &self.use_explicit_uri_scheme)
            .field(
                "default_implicit_uri_scheme",
                &self.default_implicit_uri_scheme,
            )
            .field("alerts", &self.alerts)
            .field("mutable", &self.mutable)
            .field("typography", &self.typography)
            .field("use_strong_font_family", &self.use_strong_font_family)
            .field("use_heading_font_family", &self.use_heading_font_family)
            .field("use_emphasis_font_family", &self.use_emphasis_font_family)
            .field("table_lines_only", &self.table_lines_only)
            .field("progressive_measure", &self.progressive_measure)
            .field(
                "progressive_measure_blocks",
                &self.progressive_measure_blocks,
            )
            .field("render_frontmatter", &self.render_frontmatter)
            .field("wikilinks", &self.wikilinks)
            .field("details", &self.details)
            .field("heading_folding", &self.heading_folding)
            .field("fold_scope", &self.fold_scope)
            .field("math_scale", &self.math_scale)
            .field("load_remote_images", &self.load_remote_images)
            .field("code_line_numbers", &self.code_line_numbers)
            .field("colour_code_ahead", &self.colour_code_ahead)
            .field("clickable_tasks", &self.clickable_tasks)
            .field("text_clicks", &self.text_clicks)
            .field("text_places", &self.text_places)
            .field("block_gap", &self.block_gap)
            .field("top_padding", &self.top_padding)
            .field("side_room", &self.side_room)
            .field("wide", &self.wide)
            .field("title_scale", &self.title_scale)
            .field("scroll_bar", &self.scroll_bar)
            .field("column_shift", &self.column_shift)
            .field("fade_x", &self.fade_x)
            .field("inline_code_color", &self.inline_code_color)
            .finish()
    }
}

impl Default for CommonMarkOptions<'_> {
    fn default() -> Self {
        Self {
            indentation_spaces: 4,
            max_image_width: None,
            show_alt_text_on_hover: true,
            default_width: None,
            table_max_width: None,
            #[cfg(feature = "better_syntax_highlighting")]
            theme_light: DEFAULT_THEME_LIGHT.to_owned(),
            #[cfg(feature = "better_syntax_highlighting")]
            theme_dark: DEFAULT_THEME_DARK.to_owned(),
            use_explicit_uri_scheme: false,
            default_implicit_uri_scheme: "file://".to_owned(),
            alerts: AlertBundle::gfm(),
            mutable: false,
            math_fn: None,
            html_fn: None,
            typography: TypographyConfig::default(),
            use_strong_font_family: false,
            use_heading_font_family: false,
            use_emphasis_font_family: false,
            table_lines_only: false,
            progressive_measure: false,
            progressive_measure_blocks: None,
            render_frontmatter: false,
            wikilinks: false,
            details: false,
            heading_folding: false,
            fold_scope: None,
            math_scale: 1.0,
            load_remote_images: true,
            code_line_numbers: false,
            colour_code_ahead: false,
            clickable_tasks: false,
            text_clicks: false,
            text_places: false,
            block_gap: None,
            top_padding: 0.0,
            side_room: 0.0,
            wide: [0.0; 2],
            title_scale: 1.0,
            scroll_bar: true,
            column_shift: 0.0,
            fade_x: None,
            inline_code_color: None,
            inline_code_scale: 1.0,
        }
    }
}

impl CommonMarkOptions<'_> {
    #[cfg(feature = "better_syntax_highlighting")]
    pub fn curr_theme(&self, ui: &Ui) -> &str {
        if ui.style().visuals.dark_mode {
            &self.theme_dark
        } else {
            &self.theme_light
        }
    }

    /// `<details>` regions or heading sections open and close (devlogs 152,
    /// 195).
    pub fn folding(&self) -> bool {
        self.details || self.heading_folding
    }

    pub fn max_width(&self, ui: &Ui) -> f32 {
        let available_width = ui.available_width();

        // Use default_width as the preferred width, but never exceed available_width
        // This ensures text wraps properly when the window is narrower than default_width
        if let Some(default_width) = self.default_width {
            (default_width as f32).min(available_width)
        } else {
            available_width
        }
    }
}

/// egui's fades at the top and bottom of a scroll area just shown in `ui`, only
/// `x` wide: for one that reaches past the page its text is on. The scroll
/// area's own are turned off with `scroll.fade.strength`.
pub fn paint_page_fades<R>(
    ui: &Ui,
    area: &egui::scroll_area::ScrollAreaOutput<R>,
    fade: &egui::style::ScrollFadeStyle,
    x: egui::Rangef,
) {
    if fade.strength <= 0.0 {
        return;
    }
    let color = ui.stack().bg_color();
    let above = area.state.unclamped_offset().y;
    let below = area.content_size.y - area.inner_rect.height() - above;
    let y = area.inner_rect.y_range();
    for (hidden, from, to, direction) in [
        (above, y.min, y.min + fade.size, egui::Direction::TopDown),
        (below, y.max - fade.size, y.max, egui::Direction::BottomUp),
    ] {
        if hidden > 0.0 {
            let strength = (hidden / fade.size).min(1.0) * fade.strength;
            ui.painter().add(egui::Shape::gradient_rect(
                egui::Rect::from_x_y_ranges(x, from..=to),
                direction,
                [color.gamma_multiply(strength), egui::Color32::TRANSPARENT],
            ));
        }
    }
}

/// Font family name used for Markdown strong text when the app registers a bold face.
pub const STRONG_FONT_FAMILY: &str = "MarkdownStrong";

/// Font family name used for headings when the app registers one.
pub const HEADING_FONT_FAMILY: &str = "MarkdownHeading";

/// Font family names used for emphasis, and for strong emphasis, when the app
/// registers italic faces.
pub const EMPHASIS_FONT_FAMILY: &str = "MarkdownEmphasis";
pub const STRONG_EMPHASIS_FONT_FAMILY: &str = "MarkdownStrongEmphasis";

/// The named family of prose set like this, `None` for the body font's own.
pub fn prose_font_family(
    strong: bool,
    emphasis: bool,
    options: &CommonMarkOptions,
) -> Option<&'static str> {
    match (
        strong && options.use_strong_font_family,
        emphasis && options.use_emphasis_font_family,
    ) {
        (true, true) => Some(STRONG_EMPHASIS_FONT_FAMILY),
        (false, true) => Some(EMPHASIS_FONT_FAMILY),
        (true, false) => Some(STRONG_FONT_FAMILY),
        (false, false) => None,
    }
}

/// Prefix of [`header_position_key`].
const HEADER_POSITION_PREFIX: &str = "heading-source:";

/// Stable cache key for a heading position, derived from its source byte offset.
/// This does not depend on formatting, emoji expansion, or duplicate titles.
pub fn header_position_key(source_start: usize) -> String {
    format!("{HEADER_POSITION_PREFIX}{source_start}")
}

/// The destination of a `[[target]]` or `[[target|label]]` link: the target
/// as written, in its brackets. A hook registered for it is never matched
/// against prose or inline code (see [`wikilink_target`]), so a target such
/// as `notes` does not turn every word "notes" into a link the way a
/// registered `guide.md` links every mention of the file.
pub fn wikilink_destination(target: &str) -> String {
    format!("[[{target}]]")
}

/// The target of a destination made by [`wikilink_destination`], or `None`
/// for any other destination.
pub fn wikilink_target(destination: &str) -> Option<&str> {
    destination.strip_prefix("[[")?.strip_suffix("]]")
}

/// Drop the newline that ends the job's text, if any.
fn trim_final_newline(job: &mut egui::text::LayoutJob) {
    if !job.text.ends_with('\n') || job.text.len() == 1 {
        return;
    }
    job.text.pop();
    let end = egui::text::ByteIndex(job.text.len());
    for section in &mut job.sections {
        section.byte_range.start = section.byte_range.start.min(end);
        section.byte_range.end = section.byte_range.end.min(end);
    }
    job.sections
        .retain(|s| s.byte_range.start < s.byte_range.end);
}

/// The font size of a heading, `level` counted from 0 for H1, against the Body
/// size. Every step down is at least a seventh, so two levels that follow each
/// other can be told apart (md-viewer devlog 266).
fn heading_font_size(ui: &Ui, level: u8) -> f32 {
    let base = TextStyle::Body.resolve(ui.style()).size;
    base * match level {
        0 => 2.0,
        1 => 1.65,
        2 => 1.4,
        3 => 1.2,
        4 => 1.0,
        _ => 0.875,
    }
}

fn title_scale(level: u8, title: f32) -> f32 {
    if level == 0 {
        title
    } else {
        1.0
    }
}

#[derive(Default, Clone)]
pub struct Style {
    pub heading: Option<u8>,
    pub strong: bool,
    pub emphasis: bool,
    pub strikethrough: bool,
    pub quote: bool,
    pub code: bool,
    pub script: Option<Script>,
    pub marked: bool,
    pub underlined: bool,
}

/// Text above or below the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Super,
    Sub,
}

impl Style {
    pub fn to_richtext(&self, ui: &Ui, text: &str) -> RichText {
        self.to_richtext_with_typography(ui, text, None)
    }

    pub fn to_richtext_with_options(
        &self,
        ui: &Ui,
        text: &str,
        options: &CommonMarkOptions,
    ) -> RichText {
        // Keep renderer formatting decisions in one path so caller-level
        // opt-in options apply consistently to markdown text fragments.
        let rich_text = self.to_richtext_internal(
            ui,
            text,
            Some(&options.typography),
            options.use_strong_font_family,
            options.use_emphasis_font_family,
            options.title_scale,
        );
        let heading_font_size = |ui: &Ui, level: u8| {
            heading_font_size(ui, level) * title_scale(level, options.title_scale)
        };
        // A heading in the app's heading face, `**strong**` words included;
        // code in it stays monospace.
        let rich_text = match self.heading {
            Some(level) if options.use_heading_font_family && !self.code => {
                rich_text.font(egui::FontId::new(
                    heading_font_size(ui, level),
                    egui::FontFamily::Name(HEADING_FONT_FAMILY.into()),
                ))
            }
            _ => rich_text,
        };
        let rich_text = if self.code && options.inline_code_scale != 1.0 {
            let around = match self.heading {
                Some(level) => heading_font_size(ui, level),
                None => TextStyle::Body.resolve(ui.style()).size,
            };
            rich_text.size(around * options.inline_code_scale)
        } else {
            rich_text
        };
        self.with_code_color(rich_text, options)
    }

    /// Inline code in the chosen text colour, if one is set (#389).
    pub fn with_code_color(&self, rich_text: RichText, options: &CommonMarkOptions) -> RichText {
        match options.inline_code_color {
            Some(color) if self.code => rich_text.color(color),
            _ => rich_text,
        }
    }

    pub fn to_richtext_with_typography(
        &self,
        ui: &Ui,
        text: &str,
        typography: Option<&TypographyConfig>,
    ) -> RichText {
        // Public low-level helper remains safe by default for library users
        // who did not register md-viewer's named strong font family.
        self.to_richtext_internal(ui, text, typography, false, false, 1.0)
    }

    fn to_richtext_internal(
        &self,
        ui: &Ui,
        text: &str,
        typography: Option<&TypographyConfig>,
        use_strong_font_family: bool,
        use_emphasis_font_family: bool,
        title: f32,
    ) -> RichText {
        let mut rich_text = RichText::new(text);

        // Get the base font size for resolving typography measurements
        let base_font_size = ui
            .style()
            .text_styles
            .get(&TextStyle::Body)
            .map_or(14.0, |d| d.size);
        let mut selected_font_size = base_font_size;

        if let Some(level) = self.heading {
            // Evidence-based heading scale using Major Third ratio (1.25×)
            // Research: Nielsen Norman Group "layer-cake" scanning pattern requires distinct hierarchy
            // H1: 32px, H2: 26px, H3: 22px, H4: 19px, H5: 16px, H6: 14px at a
            // 16px body.
            let size = heading_font_size(ui, level) * title_scale(level, title);

            let is_bold = level <= 3;

            rich_text = rich_text.size(size);
            selected_font_size = size;
            if is_bold {
                rich_text = rich_text.strong();
            }
            if level == 0 {
                rich_text = rich_text.heading();
            }
            if level == 5 {
                // Little smaller than the fifth, it is told apart by standing
                // back, as on GitHub.
                rich_text = rich_text.weak();
            }

            // Apply heading-specific line height (tighter than body per research)
            // Headings use 1.2-1.3× line height vs 1.5× for body text
            if let Some(typo) = typography {
                if let Some(line_height) = typo.line_height {
                    let heading_line_height = match line_height {
                        crate::typography::Measurement::Multiplier(m) => {
                            // Scale down: 1.5× body → 1.3× heading
                            let heading_multiplier = 1.0 + (m - 1.0) * 0.6;
                            crate::typography::Measurement::Multiplier(heading_multiplier)
                        }
                        crate::typography::Measurement::Pixels(p) => {
                            crate::typography::Measurement::Pixels(p * 0.8)
                        }
                    };
                    rich_text = rich_text.line_height(Some(heading_line_height.resolve(size)));
                }
            }
        } else {
            // Apply line height for body text
            if let Some(typo) = typography {
                if let Some(resolved) = typo.resolve_line_height(base_font_size) {
                    rich_text = rich_text.line_height(Some(resolved));
                }
            }
        }

        if self.quote {
            rich_text = rich_text.weak();
        }

        if self.strong {
            // Always keep egui's strong styling hint. Only md-viewer opts into
            // the named bold font after registering it; inline code keeps the
            // monospace family applied later by `RichText::code()`.
            rich_text = rich_text.strong();
            if use_strong_font_family && !self.code {
                rich_text = rich_text.font(egui::FontId::new(
                    selected_font_size,
                    egui::FontFamily::Name(STRONG_FONT_FAMILY.into()),
                ));
            }
        }

        if self.emphasis {
            if use_emphasis_font_family && !self.code && self.heading.is_none() {
                let family = if self.strong && use_strong_font_family {
                    STRONG_EMPHASIS_FONT_FAMILY
                } else {
                    EMPHASIS_FONT_FAMILY
                };
                rich_text = rich_text.font(egui::FontId::new(
                    selected_font_size,
                    egui::FontFamily::Name(family.into()),
                ));
            } else {
                rich_text = rich_text.italics();
            }
        }

        if self.strikethrough {
            rich_text = rich_text.strikethrough();
        }

        if self.code {
            // `RichText::code()` sets the Monospace text style, which carries its
            // own (smaller, 14px) size — so inline code rendered smaller than the
            // surrounding 16px body text and sat raised off the shared baseline
            // (issue #46). Pin the size to the current context (body, or the
            // heading size when code is inside a heading) so code keeps the
            // monospace family + code background but aligns with adjacent text.
            rich_text = rich_text.code().size(selected_font_size);
        }

        if self.underlined {
            rich_text = rich_text.underline();
        }

        if self.marked {
            rich_text = rich_text.background_color(if ui.visuals().dark_mode {
                egui::Color32::from_rgb(96, 76, 16)
            } else {
                egui::Color32::from_rgb(255, 236, 153)
            });
        }

        if let Some(script) = self.script {
            // Its own, lower line, at the top or the bottom of the row; the
            // caller aligns a subscript.
            rich_text = rich_text.size(selected_font_size * 0.75).line_height(None);
            if script == Script::Super {
                rich_text = rich_text.raised();
            }
        }

        rich_text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_heading_level_is_clearly_smaller_than_the_one_above() {
        egui::__run_test_ui(|ui| {
            let sizes: Vec<f32> = (0..6).map(|level| heading_font_size(ui, level)).collect();
            for pair in sizes.windows(2) {
                assert!(pair[0] / pair[1] >= 1.14, "{sizes:?}");
            }
        });
    }

    #[test]
    fn the_footnote_index_keeps_definitions_and_references() {
        let doc = "One[^a] two[^b] three[^a].\n\n[^a]: First *note* with `code`.\n\n    \
                   Its second paragraph.\n\n[^b]: - an item\n    - another\n\n[^a]: Dup.\n";
        let events: Vec<_> =
            pulldown_cmark::Parser::new_ext(doc, pulldown_cmark::Options::ENABLE_FOOTNOTES)
                .into_offset_iter()
                .collect();
        let index = footnote_index(&events);
        let a = &index.definitions["a"];
        assert_eq!(a.start, doc.find("[^a]:").unwrap(), "the first definition");
        assert_eq!(a.preview, "First note with code. Its second paragraph.");
        assert_eq!(index.definitions["b"].preview, "an item another");
        let refs: Vec<usize> = doc
            .match_indices("[^a]")
            .map(|(at, _)| at)
            .take(2)
            .collect();
        assert_eq!(index.references["a"], refs);
        assert_eq!(index.references["b"], [doc.find("[^b]").unwrap()]);
    }

    #[test]
    fn only_footnotes_a_text_ends_with_stand_apart() {
        let apart = |doc: &str| {
            let options = pulldown_cmark::Options::ENABLE_FOOTNOTES;
            let events: Vec<_> = pulldown_cmark::Parser::new_ext(doc, options)
                .into_offset_iter()
                .collect();
            footnotes_apart(&events).map(|at| doc[at..].chars().take(5).collect::<String>())
        };
        let found = |text: &str| Some(text.to_owned());
        assert_eq!(apart("A[^a]\n\n[^a]: One.\n\n[^b]: Two.\n"), found("[^a]:"));
        assert_eq!(
            apart("A\n\n[^a]: One.\n\nMore.\n\n[^b]: Two.\n"),
            found("[^b]:")
        );
        assert_eq!(apart("A\n\n[^a]: One.\n\nMore.\n"), None);
        assert_eq!(apart("A\n\n---\n\n[^a]: One.\n"), None);
        assert_eq!(apart("[^a]: One.\n"), None);
        assert_eq!(
            apart("A\n\n[^a]: One.\n\n    ---\n\n    Two.\n"),
            found("[^a]:")
        );
    }

    #[test]
    fn a_footnote_preview_is_cut_at_the_cap() {
        let long = "word ".repeat(200);
        let preview = footnote_preview(&long);
        assert_eq!(preview.chars().count(), FOOTNOTE_PREVIEW_CHARS);
        assert!(preview.ends_with("word…"), "{preview}");
        assert_eq!(footnote_preview("  short \n text "), "short text");
    }

    #[test]
    fn a_link_preview_is_for_its_destination_and_a_hover_is_taken_once() {
        let mut cache = CommonMarkCache::default();
        let preview = LinkPreview {
            title: "Note".to_owned(),
            text: "Its text.".to_owned(),
        };
        cache.set_link_preview(Some(("note.md".to_owned(), preview.clone())));
        assert_eq!(cache.link_preview("note.md"), Some(&preview));
        assert_eq!(cache.link_preview("other.md"), None);
        cache.set_link_preview(None);
        assert_eq!(cache.link_preview("note.md"), None);

        cache.record_hovered_link("note.md");
        assert_eq!(cache.take_hovered_link().as_deref(), Some("note.md"));
        assert_eq!(cache.take_hovered_link(), None);
    }

    #[test]
    fn a_gallery_lists_the_documents_images_around_the_clicked_one() {
        let options_loading = |load_remote_images| CommonMarkOptions {
            default_implicit_uri_scheme: "file:///docs/".to_owned(),
            load_remote_images,
            ..CommonMarkOptions::default()
        };
        let options = options_loading(false);
        let destinations = [
            "a.png",
            "/abs/b.png",
            "https://example.org/c.png",
            "a.png",
            "data:image/png;base64,AAAA",
        ];
        let gallery = image_gallery(destinations.into_iter(), "file:///abs/b.png", &options)
            .expect("the clicked image is in the gallery");
        assert_eq!(
            gallery.uris,
            [
                "file:///docs/a.png",
                "file:///abs/b.png",
                "data:image/png;base64,AAAA"
            ],
            "resolved as Image::new does, each once, remote images left out"
        );
        assert_eq!(gallery.index, 1);
        for (destination, uri) in destinations
            .iter()
            .zip(["file:///docs/a.png", "file:///abs/b.png"])
        {
            assert_eq!(Image::new(destination, &options).uri, uri);
        }

        let remote = options_loading(true);
        let gallery = image_gallery(
            destinations.into_iter(),
            "https://example.org/c.png",
            &remote,
        )
        .unwrap();
        assert_eq!(gallery.uris.len(), 4);
        assert_eq!(gallery.index, 2, "remote images count once they load");

        assert_eq!(
            image_gallery(
                destinations.into_iter(),
                "file:///docs/missing.png",
                &options
            ),
            None
        );
    }

    fn first_text_format(ui: &Ui, rich_text: RichText) -> egui::TextFormat {
        // Convert RichText into the same LayoutJob format path widgets use so
        // tests can inspect formatting decisions without depending on pixels.
        let mut layout_job = LayoutJob::default();
        rich_text.append_to(
            &mut layout_job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::LEFT,
        );
        layout_job
            .sections
            .into_iter()
            .next()
            .expect("RichText should append one text section")
            .format
    }

    #[test]
    fn default_strong_style_does_not_select_markdown_strong_family() {
        // Generic egui_commonmark consumers have not registered the md-viewer
        // named family, so the backend default must stay on egui's built-in
        // strong styling instead of emitting an unregistered font family.
        egui::__run_test_ui(|ui| {
            let plain_format = first_text_format(ui, Style::default().to_richtext(ui, "text"));
            let strong_format = first_text_format(
                ui,
                Style {
                    strong: true,
                    ..Default::default()
                }
                .to_richtext(ui, "text"),
            );

            assert_eq!(
                strong_format.font_id, plain_format.font_id,
                "default strong markdown should not require a named font family; plain={plain_format:?}, strong={strong_format:?}"
            );
            assert_ne!(
                strong_format.font_id.family,
                egui::FontFamily::Name(STRONG_FONT_FAMILY.into()),
                "default strong markdown must not emit the md-viewer-only font family"
            );
        });
    }

    #[test]
    fn plain_job_has_the_highlighted_geometry() {
        // Off-screen code blocks are laid out with `plain_highlighting` and
        // highlighted only once visible (devlog 101). That is invisible to the
        // reader only if both jobs lay out to the same size, so the document
        // extent and every later block position stay where they were measured.
        let code = "fn main() {\n    // a comment that is quite long, long enough to matter\n    let s = \"string\";\n    println!(\"{s} {}\", 42_u64 as f32 * 1.5);\n}\n\n#[derive(Debug)]\nstruct S<'a> { x: &'a str }\n";
        egui::__run_test_ui(|ui| {
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            for line_height in [None, Some(21.0)] {
                for lang in ["rs", "py", "toml", "not-a-language"] {
                    let block = CodeBlock {
                        lang: Some(lang.to_owned()),
                        content: code.to_owned(),
                    };
                    let mut highlighted = block.syntax_highlighting(
                        &mut cache,
                        &options,
                        lang,
                        ui,
                        code,
                        line_height,
                    );
                    let mut plain = plain_highlighting(ui, code, line_height);
                    // `CodeBlock::end` disables wrapping for both.
                    highlighted.wrap.max_width = f32::INFINITY;
                    plain.wrap.max_width = f32::INFINITY;
                    assert!(
                        highlighted.sections.len() > 1 || lang != "rs",
                        "{lang}: highlighting produced one section, so this compares nothing"
                    );
                    let highlighted = ui.fonts_mut(|f| f.layout_job(highlighted));
                    let plain = ui.fonts_mut(|f| f.layout_job(plain));
                    assert_eq!(
                        highlighted.size(),
                        plain.size(),
                        "{lang}, line height {line_height:?}: plain and highlighted code differ in size"
                    );
                }
            }
        });
    }

    #[test]
    fn inline_code_takes_the_chosen_text_colour() {
        // #389: inline code, and only inline code, takes the colour.
        egui::__run_test_ui(|ui| {
            let red = egui::Color32::from_rgb(200, 30, 30);
            let mut options = CommonMarkOptions::default();
            let code = Style {
                code: true,
                ..Default::default()
            };
            let unset = first_text_format(ui, code.to_richtext_with_options(ui, "x", &options));
            assert_ne!(unset.color, red);
            options.inline_code_color = Some(red);
            let set = first_text_format(ui, code.to_richtext_with_options(ui, "x", &options));
            assert_eq!(set.color, red);
            let prose = first_text_format(
                ui,
                Style::default().to_richtext_with_options(ui, "x", &options),
            );
            assert_ne!(prose.color, red);
        });
    }

    #[test]
    fn opt_in_strong_style_selects_distinct_markdown_strong_font() {
        // Issue #39: md-viewer opts into a registered bold face so markdown
        // strong/bold produces an inspectable font formatting change.
        egui::__run_test_ui(|ui| {
            let mut options = CommonMarkOptions::default();
            options.use_strong_font_family = true;

            let plain_format = first_text_format(ui, Style::default().to_richtext(ui, "text"));
            let strong_format = first_text_format(
                ui,
                Style {
                    strong: true,
                    ..Default::default()
                }
                .to_richtext_with_options(ui, "text", &options),
            );

            assert_ne!(
                strong_format.font_id, plain_format.font_id,
                "opt-in strong markdown should select a bold/strong font; plain={plain_format:?}, strong={strong_format:?}"
            );
            assert_eq!(
                strong_format.font_id.family,
                egui::FontFamily::Name(STRONG_FONT_FAMILY.into()),
                "opt-in strong markdown should use the registered md-viewer strong family"
            );
        });
    }

    #[cfg(feature = "math")]
    #[test]
    fn renders_amsmath_named_operators() {
        let formulas = [
            r#"r_{\text{dir}}=r_{61.2s}\operatorname{sign}(\text{event value})."#,
            r#"\operatorname*{arg\,max}_{x} f(x)"#,
        ];

        for latex in formulas {
            let rendered = render_math_formula(
                latex,
                false,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                16.0,
            )
            .unwrap_or_else(|error| panic!("failed to render {latex:?}: {error}"));

            assert!(rendered.size.x > 0.0);
            assert!(rendered.size.y > 0.0);
        }
    }

    #[cfg(feature = "math")]
    #[test]
    fn renders_fixed_size_delimiter_aliases() {
        for size in ["big", "Big", "bigg", "Bigg"] {
            let latex = format!(r"\{size}l[ x \{size}m| y \{size}r]");
            let rendered = render_math_formula(
                &latex,
                false,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                16.0,
            )
            .unwrap_or_else(|error| panic!("failed to render {latex:?}: {error}"));

            assert!(rendered.size.x > 0.0);
            assert!(rendered.size.y > 0.0);
        }
    }

    /// One LaTeX invocation for a command or environment of MiTeX's spec,
    /// with placeholder arguments of the shape the spec asks for.
    #[cfg(feature = "math")]
    fn mitex_spec_invocation(name: &str, item: &mitex::CommandSpecItem) -> String {
        fn args(pattern: &mitex::ArgPattern, term: &str) -> String {
            match pattern {
                mitex::ArgPattern::None | mitex::ArgPattern::Greedy => String::new(),
                mitex::ArgPattern::FixedLenTerm { len } => term.repeat(*len as usize),
                mitex::ArgPattern::RangeLenTerm { min, .. } => term.repeat(*min as usize),
                mitex::ArgPattern::Glob { pattern } => {
                    // `{,b}` groups are optional; the letters outside them are
                    // required: t a term, b a bracket group, p a paren group.
                    let mut required = String::new();
                    let mut depth = 0;
                    for c in pattern.0.chars() {
                        match c {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            't' if depth == 0 => required.push_str(term),
                            'b' if depth == 0 => required.push_str("[x]"),
                            'p' if depth == 0 => required.push_str("(x)"),
                            _ => {}
                        }
                    }
                    required
                }
            }
        }
        match item {
            mitex::CommandSpecItem::Cmd(shape) => match &shape.args {
                mitex::ArgShape::Right { pattern } => match pattern {
                    mitex::ArgPattern::Greedy => format!(r"\{name} x"),
                    pattern => format!(r"\{name}{}", args(pattern, "{x}")),
                },
                mitex::ArgShape::Left1 => format!(r"x \{name}"),
                mitex::ArgShape::InfixGreedy => format!(r"x \{name} y"),
            },
            mitex::CommandSpecItem::Env(shape) => {
                format!(
                    r"\begin{{{name}}}{} x \end{{{name}}}",
                    args(&shape.args, "{c}")
                )
            }
        }
    }

    /// The diagnostic messages in a `render_math_formula` error.
    #[cfg(feature = "math")]
    fn diagnostic_messages(error: &str) -> String {
        let messages: Vec<&str> = error
            .match_indices("message: \"")
            .filter_map(|(at, prefix)| {
                let rest = &error[at + prefix.len()..];
                rest.find('"').map(|end| &rest[..end])
            })
            .collect();
        if messages.is_empty() {
            error.lines().next().unwrap_or_default().to_owned()
        } else {
            messages.join("; ")
        }
    }

    /// Commands of MiTeX's spec that cannot render inside one formula, each
    /// with the reason. The test also requires each of them to still fail, so
    /// the list cannot go stale.
    #[cfg(feature = "math")]
    const MITEX_COMMANDS_THAT_CANNOT_RENDER: &[(&str, &str)] = &[
        ("hspace", "takes a length; the placeholder `x` is none (renders_ported_mitex_commands uses real ones)"),
        ("vspace", "takes a length; the placeholder `x` is none (renders_ported_mitex_commands uses real ones)"),
        ("raisebox", "takes a length; the placeholder `x` is none (renders_ported_mitex_commands uses real ones)"),
        ("includegraphics", "loads an image file; formulas render without a file system"),
        ("item", "belongs in itemize/enumerate, text-mode environments"),
        ("tabular", "a text-mode table environment"),
        ("toprule", "a booktabs table rule; LaTeX rejects it in math mode too"),
        ("midrule", "a booktabs table rule; LaTeX rejects it in math mode too"),
        ("bottomrule", "a booktabs table rule; LaTeX rejects it in math mode too"),
        ("textwidth", "a length register with no meaning inside one formula"),
    ];

    /// Every command and environment in MiTeX's spec must render. MiTeX emits a
    /// call such as `pmod(b)` for `\pmod{b}`; in the MiTeX Typst package the
    /// function lives in its `standard.typ` scope, which we do not load, so
    /// each one the preamble leaves out fails the whole formula with
    /// `unknown variable: pmod`. The arguments are placeholders (`{x}`), which
    /// every command takes except those in `MITEX_COMMANDS_THAT_CANNOT_RENDER`.
    #[cfg(feature = "math")]
    #[test]
    fn every_mitex_command_resolves() {
        let mut cases: Vec<(String, String)> = mitex_spec_gen::DEFAULT_SPEC
            .items()
            .map(|(name, item)| (name.to_owned(), mitex_spec_invocation(name, item)))
            .collect();
        cases.sort();
        assert!(
            cases.len() > 500,
            "the spec looks empty: {} items",
            cases.len()
        );

        let render = |latex: &str| {
            render_math_formula(
                latex,
                false,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                16.0,
            )
        };

        // Compiling one formula per item is slow in a debug build, so render
        // batches and split a batch that fails until each failure is alone.
        let mut failures = std::collections::BTreeMap::new();
        let mut pending: Vec<&[(String, String)]> = cases.chunks(64).collect();
        while let Some(batch) = pending.pop() {
            let latex = batch
                .iter()
                .map(|(_, invocation)| format!("{{{invocation}}}"))
                .collect::<Vec<_>>()
                .join(" ");
            let Err(error) = render(&latex) else {
                continue;
            };
            if batch.len() > 1 {
                let (left, right) = batch.split_at(batch.len() / 2);
                pending.push(left);
                pending.push(right);
                continue;
            }
            let (name, invocation) = &batch[0];
            failures.insert(
                name.clone(),
                format!("{invocation}  ->  {}", diagnostic_messages(&error)),
            );
        }

        for (name, reason) in MITEX_COMMANDS_THAT_CANNOT_RENDER {
            assert!(
                failures.remove(*name).is_some(),
                "\\{name} renders now; remove it from MITEX_COMMANDS_THAT_CANNOT_RENDER ({reason})"
            );
        }
        assert!(
            failures.is_empty(),
            "{} MiTeX commands fail to render:\n{}",
            failures.len(),
            failures.into_values().collect::<Vec<_>>().join("\n")
        );
    }

    /// Each name fix still targets what MiTeX emits for its command; once a
    /// mitex upgrade emits a name Typst takes, the fix can go.
    #[cfg(feature = "math")]
    #[test]
    fn mitex_name_fixes_match_what_mitex_emits() {
        for (command, from, to) in MITEX_NAME_FIXES {
            let shape = mitex_spec_gen::DEFAULT_SPEC
                .get_cmd(command)
                .unwrap_or_else(|| panic!("\\{command} left MiTeX's spec"));
            let latex = mitex_spec_invocation(command, &mitex::CommandSpecItem::Cmd(shape.clone()));
            let emitted = mitex::convert_math(&latex, None).unwrap();
            assert!(
                emitted.contains(from),
                "{latex:?} emits {emitted:?}, not {from:?}"
            );
            assert!(fix_mitex_names(&emitted).contains(to), "{emitted:?}");
        }
    }

    #[cfg(feature = "math")]
    #[test]
    fn fix_mitex_names_leaves_text_and_longer_names_alone() {
        let emitted = r"#textmath[arrow.r.dash ohm.inv set\(x\) \[y\]] a arrow.r.dash  lr(\[  set(x ) \] ) subset(x ) arrow.r.dashed ohm.inv ";
        assert_eq!(
            fix_mitex_names(emitted),
            r"#textmath[arrow.r.dash ohm.inv set\(x\) \[y\]] a arrow.r.dashed  lr(\[  mitexset(x ) \] ) subset(x ) arrow.r.dashed Omega.inv "
        );
        assert!(matches!(
            fix_mitex_names("x + y"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[cfg(feature = "math")]
    fn render_display(latex: &str) -> MathRendered {
        render_math_formula(
            latex,
            false,
            egui::Color32::BLACK,
            egui::Color32::WHITE,
            16.0,
        )
        .unwrap_or_else(|error| panic!("failed to render {latex:?}: {error}"))
    }

    /// The horizontal ink extent `(first, last)` of each band of consecutive
    /// rows that hold ink (any alpha), top to bottom.
    #[cfg(feature = "math")]
    fn ink_bands(image: &egui::ColorImage) -> Vec<(usize, usize)> {
        ink_bands_from(image, 0)
    }

    /// [`ink_bands`] over the columns from `from` on, with extents measured
    /// from the image's left edge.
    #[cfg(feature = "math")]
    fn ink_bands_from(image: &egui::ColorImage, from: usize) -> Vec<(usize, usize)> {
        let [width, _] = image.size;
        let mut bands: Vec<(usize, usize)> = Vec::new();
        let mut in_band = false;
        for row in image.pixels.chunks(width) {
            let row = &row[from..];
            let first = row.iter().position(|p| p.a() > 0).map(|x| x + from);
            let last = row.iter().rposition(|p| p.a() > 0).map(|x| x + from);
            match (first, last, in_band) {
                (Some(first), Some(last), true) => {
                    let band = bands.last_mut().unwrap();
                    *band = (band.0.min(first), band.1.max(last));
                }
                (Some(first), Some(last), false) => bands.push((first, last)),
                _ => {}
            }
            in_band = first.is_some();
        }
        bands
    }

    /// The vertical ink extent `(first, last)` of each run of consecutive
    /// columns that hold ink (any alpha), left to right.
    #[cfg(feature = "math")]
    fn ink_columns(image: &egui::ColorImage) -> Vec<(usize, usize)> {
        let [width, height] = image.size;
        let inked = |x: usize| (0..height).any(|y| image.pixels[y * width + x].a() > 0);
        let mut runs = Vec::new();
        let mut start = None;
        for x in 0..width {
            match (inked(x), start) {
                (true, None) => start = Some(x),
                (false, Some(first)) => {
                    runs.push((first, x - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(first) = start {
            runs.push((first, width - 1));
        }
        runs
    }

    /// The commands ported from MiTeX's `standard.typ`, with real arguments
    /// (the spec test renders every command, but with placeholders).
    #[cfg(feature = "math")]
    #[test]
    fn renders_ported_mitex_commands() {
        let formulas = [
            // Math classes
            r"a \mathbin{\star} b",
            r"\mathopen{(} x \mathclose{)}",
            r"\mathinner{x}",
            r"\mathop{T}_{i} x",
            r"\mathord{+} x",
            r"a \mathpunct{;} b",
            r"a \mathrel{\#} b",
            // Phantoms
            r"\phantom{xy} z",
            r"\hphantom{xy} z",
            r"\vphantom{\frac{a}{b}} z",
            r"\sum_{\mathclap{1 \le i \le n}} x_i",
            // Fractions and binomials
            r"\cfrac{1}{1 + \cfrac{1}{x}}",
            r"\dbinom{n}{k}",
            r"\tbinom{n}{k}",
            // Cancel
            r"\xcancel{x}",
            r"\bcancel{x}",
            r"\sout{x}",
            // Accents
            r"\mathring{A}",
            r"\overgroup{AB}",
            r"\undergroup{AB}",
            r"\overleftharpoon{v}",
            r"\overrightharpoon{v}",
            r"\overleftrightarrow{AB}",
            r"\overlinesegment{AB}",
            r"\underbar{x}",
            // Limits
            r"\underset{x \to 0}{\lim} f(x)",
            r"\sum_{\substack{0 < i < m \\ 0 < j < n}} P(i, j)",
            // Modulo and spacing
            r"a \equiv b \pmod{n}",
            r"a \equiv b \pod{n}",
            r"a \hspace{1em} b",
            r"a \hspace{0.5cm} b",
            r"a \vspace{1em} b",
            r"\raisebox{2pt}{x} y",
            // Braket notation
            r"\bra{\psi}",
            r"\Bra{\frac{a}{b}}",
            r"\ket{\psi}",
            r"\Ket{\frac{a}{b}}",
            r"\braket{\phi|\psi}",
            r"\Braket{\frac{a}{b}}",
            r"\set{x}",
            r"\Set{x \mid x > 0}",
            // Boxes
            r"\fbox{x}",
            r"\hbox{x}",
            r"\colorbox{red}{x}",
            r"\colorbox{nosuchcolor}{x}",
            r"\color{red} x + y",
            r"\textcolor{blue}{x} + y",
            // Delimiters
            r"\left( \frac{a}{b} \middle| c \right)",
            // Infix forms
            r"{n \atop k}",
            r"{n \brace k}",
            r"{n \brack k}",
            // Fonts and text
            r"\cal{F} + \frak{g} + \tt{x}",
            r"\textsf{sans} \texttt{mono} \textup{up} \textmd{md} \textnormal{normal}",
            // Operators and symbols
            r"\argmax_{x \in X} f(x) + \argmin_{y} g(y)",
            r"\injlim_{i} A_i \projlim_{j} B_j \plim_{n} X_n",
            r"\sh x + \ch x + \th x + \cth x + \arctg x + \arcctg x + \cosec x + \cotg x",
            r"\varGamma \varDelta \varTheta \varLambda \varXi \varPi \varSigma \varUpsilon \varPhi \varPsi \varOmega",
            r"\thickapprox \thicksim \smallint \mho",
            r"a \enspace b \negthinmedspace c \negmedspace d \negthickspace e",
            r"\TeX \LaTeX \KaTeX",
            r"\overbracket{a + b}^{n} \underbracket{c + d}_{m}",
            r"a \dashrightarrow b \dashleftarrow c",
            // Extensible arrows
            r"A \xRightarrow{f} B \xLeftarrow{g} C \xleftrightarrow{h} D \xLeftrightarrow{i} E",
            r"A \xhookleftarrow{f} B \xhookrightarrow{g} C \xtwoheadleftarrow{h} D \xtwoheadrightarrow{i} E",
            r"A \xleftharpoonup{f} B \xrightharpoonup{g} C \xleftharpoondown{h} D \xrightharpoondown{i} E",
            r"A \xleftrightharpoons{f} B \xrightleftharpoons{g} C \xtofrom{h} D \xmapsto{i} E \xlongequal{j} F",
            // References
            r"x = y \quad \eqref{eq:1}, \ref{fig:2}, \cite{knuth}",
            // Environments
            r"\begin{matrix} a & b \\ c & d \end{matrix}",
            r"\begin{Vmatrix} a & b \\ c & d \end{Vmatrix}",
            r"\begin{smallmatrix} a & b \\ c & d \end{smallmatrix}",
            r"\begin{array}{cc} a & b \\ c & d \end{array}",
            r"\begin{array}{c} a \end{array}",
            r"\sum_{\begin{subarray}{l} i < m \\ j < n \end{subarray}} x",
            r"\begin{rcases} a & x > 0 \\ b & x \le 0 \end{rcases}",
            r"\begin{cases} a \\ b \end{cases}",
            r"\begin{cases} a & b & c \\ d & e & f \end{cases}",
            r"\begin{cases} 1 & \text{if } x > 0 \\ 0 & \text{otherwise} \end{cases}",
            r"\begin{alignedat}{2} a &= b \\ c &= d \end{alignedat}",
        ];
        for latex in formulas {
            let rendered = render_display(latex);
            assert!(rendered.size.x > 0.0 && rendered.size.y > 0.0, "{latex:?}");
        }
    }

    /// The ported commands do what their LaTeX counterparts do, measured.
    #[cfg(feature = "math")]
    #[test]
    fn ported_mitex_commands_have_their_latex_sizes() {
        let width = |latex: &str| render_display(latex).size.x;
        let height = |latex: &str| render_display(latex).size.y;

        // \hspace takes its argument: one more em is about one more 16 pt.
        let gap = width(r"a \hspace{2em} b") - width(r"a \hspace{1em} b");
        assert!(
            (12.0..20.0).contains(&gap),
            "\\hspace{{2em}} vs {{1em}}: {gap}"
        );

        // A phantom takes the space of its content and paints none of it.
        assert!(width(r"\phantom{xxxx}") > width(r"\phantom{x}") + 10.0);
        let phantom = render_display(r"\phantom{xxxx}");
        assert!(
            phantom.image.pixels.iter().all(|p| p.a() == 0),
            "\\phantom painted ink"
        );

        // \vphantom takes its content's height on one line, however wide it is.
        let tall = height(r"a = b = c = d = e = f = g");
        let phantom = height(r"\vphantom{a = b = c = d = e = f = g} z");
        assert!(phantom <= tall + 1.0, "\\vphantom: {phantom} vs {tall}");
        let raised = height(r"\vphantom{\frac{a}{b}} z");
        assert!(
            raised > height("z") + 2.0,
            "\\vphantom adds no height: {raised}"
        );

        // \dbinom is set in display style, \tbinom in text style.
        assert!(height(r"\dbinom{n}{k}") > height(r"\tbinom{n}{k}") + 4.0);

        // The infix forms stack their operands, like \choose.
        for infix in ["atop", "brace", "brack", "choose"] {
            let stacked = height(&format!(r"{{n \{infix} k}}"));
            let inline = height(r"{n , k}");
            assert!(stacked > inline + 8.0, "\\{infix}: {stacked} vs {inline}");
        }

        // Extensible arrows stretch to their label: the arrow (the lowest band
        // of ink rows) spans as wide as the label above it.
        for arrow in [
            "xrightarrow",
            "xleftarrow",
            "xRightarrow",
            "xLeftarrow",
            "xleftrightarrow",
            "xLeftrightarrow",
            "xhookleftarrow",
            "xhookrightarrow",
            "xtwoheadleftarrow",
            "xtwoheadrightarrow",
            "xleftharpoonup",
            "xrightharpoonup",
            "xleftharpoondown",
            "xrightharpoondown",
            "xleftrightharpoons",
            "xrightleftharpoons",
            "xtofrom",
            "xmapsto",
            "xlongequal",
        ] {
            let rendered = render_display(&format!(r"\{arrow}{{\text{{a much longer label}}}}"));
            let bands = ink_bands(&rendered.image);
            let (label, shaft) = (bands[0], bands[bands.len() - 1]);
            let (label_width, arrow_width) = (label.1 - label.0, shaft.1 - shaft.0);
            assert!(
                bands.len() >= 2 && arrow_width * 10 >= label_width * 9,
                "\\{arrow}: arrow {arrow_width} px under a {label_width} px label ({bands:?})"
            );
        }

        // \texttt sets its text in a monospace face, where `i` is as wide as `m`.
        let mono = width(r"\texttt{iiii}") / width(r"\texttt{mmmm}");
        let roman = width(r"\text{iiii}") / width(r"\text{mmmm}");
        assert!(mono > 0.9 && roman < 0.6, "texttt {mono}, text {roman}");
    }

    /// amsmath's `cases` is an array of two left-aligned columns a quad apart
    /// (`@{}l@{\quad}l@{}`). Typst's `cases` takes `&` as an alignment point
    /// only, which puts the columns side by side.
    #[cfg(feature = "math")]
    #[test]
    fn cases_separate_their_columns_by_a_quad() {
        // Rendered at 3 px per pt and 16 pt, so 1em is 48 px; without the quad
        // the ink gap is the side bearings alone (3 px).
        for (latex, brace_first) in [
            (r"\begin{cases} a & b \\ c & d \end{cases}", true),
            (r"\begin{rcases} a & b \\ c & d \end{rcases}", false),
        ] {
            let runs = ink_columns(&render_display(latex).image);
            assert_eq!(
                runs.len(),
                3,
                "brace and two columns in {latex:?}: {runs:?}"
            );
            let (first, second) = if brace_first {
                (runs[1], runs[2])
            } else {
                (runs[0], runs[1])
            };
            let gap = second.0 - first.1 - 1;
            assert!(
                (40..=60).contains(&gap),
                "{latex:?}: {gap} px between the columns ({runs:?})"
            );
        }
    }

    #[cfg(feature = "math")]
    #[test]
    fn cases_align_their_first_column_left() {
        let latex = r"\begin{cases} 1 & x \\ 1000 & y \end{cases}";
        let image = render_display(latex).image;
        let brace = ink_columns(&image)[0];
        let rows = ink_bands_from(&image, brace.1 + 1);
        assert_eq!(rows.len(), 2, "two rows right of the brace: {rows:?}");
        assert!(
            rows[0].0.abs_diff(rows[1].0) <= 1,
            "left edges of `1` and `1000`: {rows:?}"
        );
    }

    #[cfg(feature = "math")]
    #[test]
    fn math_cache_key_includes_exact_colors() {
        let base = math_cache_hash(
            "x + y",
            false,
            egui::Color32::BLACK,
            egui::Color32::WHITE,
            16.0,
        );
        assert_ne!(
            base,
            math_cache_hash(
                "x + y",
                false,
                egui::Color32::DARK_GRAY,
                egui::Color32::WHITE,
                16.0,
            )
        );
        assert_ne!(
            base,
            math_cache_hash(
                "x + y",
                false,
                egui::Color32::BLACK,
                egui::Color32::LIGHT_GRAY,
                16.0,
            )
        );
    }

    #[cfg(feature = "math")]
    #[test]
    fn math_cache_key_includes_the_point_size() {
        // Without this, the first rendered size is served for every later
        // scale and changing the setting appears to do nothing.
        let at = |pt| {
            math_cache_hash(
                "x + y",
                true,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                pt,
            )
        };
        assert_ne!(at(16.0), at(20.0));
        assert_ne!(at(16.0), at(16.5));
    }

    #[cfg(feature = "math")]
    #[test]
    fn math_cache_key_absorbs_sub_hundredth_size_jitter() {
        // The size derives from a resolved font height, which fluctuates in the
        // last float digits between frames. Re-keying on that would recompile
        // every formula through typst on every paint.
        let at = |pt| {
            math_cache_hash(
                "x + y",
                true,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                pt,
            )
        };
        assert_eq!(at(16.0), at(16.0001));
    }

    #[cfg(feature = "math")]
    #[test]
    fn math_worker_returns_rendered_formula() {
        let math_job_tx = start_math_workers(1, 1);
        let (result_tx, result_rx) = mpsc::channel();
        assert_eq!(
            enqueue_math_job(
                &math_job_tx,
                MathJob {
                    hash: 42,
                    latex: "x + y".to_owned(),
                    is_inline: true,
                    fg: egui::Color32::BLACK,
                    bg: egui::Color32::WHITE,
                    size_pt: 16.0,
                    result_tx,
                },
            ),
            MathEnqueueStatus::Queued
        );

        let result = result_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("math worker should return a result");
        assert_eq!(result.hash, 42);
        assert!(result.result.is_ok());
    }

    #[cfg(feature = "math")]
    #[test]
    fn full_math_queue_is_reported_for_retry() {
        let (math_job_tx, _math_job_rx) = mpsc::sync_channel(1);
        let new_job = |hash| {
            let (result_tx, _result_rx) = mpsc::channel();
            MathJob {
                hash,
                latex: "x + y".to_owned(),
                is_inline: true,
                fg: egui::Color32::BLACK,
                bg: egui::Color32::WHITE,
                size_pt: 16.0,
                result_tx,
            }
        };

        assert_eq!(
            enqueue_math_job(&math_job_tx, new_job(1)),
            MathEnqueueStatus::Queued
        );
        assert_eq!(
            enqueue_math_job(&math_job_tx, new_job(2)),
            MathEnqueueStatus::Full
        );
    }

    #[cfg(feature = "math")]
    #[test]
    fn cjk_text_in_math_uses_real_glyphs_when_system_fallback_exists() {
        if !MATH_FONTS
            .iter()
            .any(|font| font.ttf().glyph_index('在').is_some())
        {
            return;
        }

        let render = |latex| {
            render_math_formula(
                latex,
                true,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
                16.0,
            )
            .unwrap()
            .image
        };
        let first = render(r"\text{在}");
        let second = render(r"\text{中}");

        assert_ne!(
            first.pixels, second.pixels,
            "different CJK characters must not render as the same missing-glyph box"
        );
    }
    /// A formula's image is transparent where it has no ink, so it shows
    /// whatever lies under it, a striped table row too, and its ink is the
    /// foreground colour (devlog 140). It used to be composited onto the
    /// page colour: an opaque box on a striped row.
    #[cfg(feature = "math")]
    #[test]
    fn a_formula_image_is_transparent_where_it_has_no_ink() {
        let fg = egui::Color32::from_rgb(200, 180, 40);
        let rendered = render_math_formula("x + y", true, fg, egui::Color32::BLACK, 16.0).unwrap();
        let pixels = &rendered.image.pixels;
        assert_eq!(
            pixels[0],
            egui::Color32::TRANSPARENT,
            "the corner is not transparent"
        );
        let empty = pixels.iter().filter(|p| p.a() == 0).count();
        assert!(
            empty > pixels.len() / 2,
            "only {empty} of {} pixels are transparent",
            pixels.len()
        );
        let densest = pixels.iter().max_by_key(|p| p.a()).unwrap();
        assert!(
            densest.a() > 200,
            "the densest ink has alpha {}",
            densest.a()
        );
        let [r, g, b, _] = densest.to_srgba_unmultiplied();
        for (got, want) in [(r, fg.r()), (g, fg.g()), (b, fg.b())] {
            assert!(
                got.abs_diff(want) <= 2,
                "ink {densest:?} is not the foreground colour {fg:?}"
            );
        }
    }

    /// The sizes of a formula's text runs, largest first (devlog 255).
    #[cfg(feature = "math")]
    #[test]
    fn inline_fractions_are_set_larger_than_tex_does() {
        fn collect(frame: &typst::layout::Frame, sizes: &mut Vec<i64>) {
            for (_, item) in frame.items() {
                match item {
                    typst::layout::FrameItem::Text(text) => {
                        sizes.push((text.size.to_pt() * 10.0).round() as i64);
                    }
                    typst::layout::FrameItem::Group(group) => collect(&group.frame, sizes),
                    _ => {}
                }
            }
        }
        let sizes = |latex: &str, is_inline: bool| {
            let mut sizes = Vec::new();
            collect(
                &math_page(latex, is_inline, 10.0).unwrap().frame,
                &mut sizes,
            );
            sizes.sort_unstable_by(|a, b| b.cmp(a));
            sizes.dedup();
            sizes
        };
        assert_eq!(sizes(r"\frac{a}{b}", true), [84]);
        assert_eq!(sizes(r"x^{\frac{a}{b}}", true), [100, 60]);
        // One inside another is never larger than the one around it.
        assert_eq!(sizes(r"\frac{a}{\frac{b}{\frac{c}{d}}}", true), [84, 60]);
        // Full-size ones, and those in a formula of its own, stay as they are.
        assert_eq!(sizes(r"\dfrac{a}{b}", true), [100]);
        assert_eq!(sizes(r"\frac{a}{b}", false), [100]);
    }

    #[cfg(feature = "math")]
    #[test]
    fn inline_fraction_raster_keeps_vertical_ink_margin() {
        let bg = egui::Color32::BLACK;
        let rendered = render_math_formula(
            r"-\frac15\sum_{l=1}^5 P_{a,l}",
            true,
            egui::Color32::WHITE,
            bg,
            16.0,
        )
        .unwrap();
        let [width, height] = rendered.image.size;
        let ink_rows: Vec<usize> = (0..height)
            .filter(|y| {
                rendered.image.pixels[y * width..(y + 1) * width]
                    .iter()
                    .any(|pixel| pixel.a() > 0)
            })
            .collect();
        let top = *ink_rows.first().expect("formula has ink");
        let bottom = *ink_rows.last().expect("formula has ink");

        assert!(top >= 3, "top ink margin too small: {top}px");
        assert!(
            height - 1 - bottom >= 3,
            "bottom ink margin too small: {}px",
            height - 1 - bottom
        );
    }

    #[test]
    fn strong_code_keeps_monospace_font_family() {
        // Even with md-viewer's strong-font opt-in, strong inline code should
        // keep the same monospace/code font family as normal inline code.
        egui::__run_test_ui(|ui| {
            let mut options = CommonMarkOptions::default();
            options.use_strong_font_family = true;

            let code_format = first_text_format(
                ui,
                Style {
                    code: true,
                    ..Default::default()
                }
                .to_richtext_with_options(ui, "code", &options),
            );
            let strong_code_format = first_text_format(
                ui,
                Style {
                    strong: true,
                    code: true,
                    ..Default::default()
                }
                .to_richtext_with_options(ui, "code", &options),
            );

            assert_eq!(
                strong_code_format.font_id.family, code_format.font_id.family,
                "strong inline code should preserve code font family; code={code_format:?}, strong_code={strong_code_format:?}"
            );
        });
    }
}

#[derive(Default)]
pub struct Link {
    pub destination: String,
    pub text: Vec<RichText>,
}

impl Link {
    pub fn end(self, ui: &mut Ui, cache: &mut CommonMarkCache) {
        self.end_before(ui, cache, Some(""), None);
    }

    /// [`Self::end`], keeping its last word on a row with `glue`, the text
    /// that follows without a space (md-viewer devlog 243). `None` in a table
    /// cell, see [`crate::glue::layout_label`].
    #[doc(hidden)]
    pub fn end_before(
        self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        glue: Option<&str>,
        body: Option<crate::glue::BodyRow>,
    ) {
        let Self { destination, text } = self;

        // Top-aligned, then lowered onto the line of the text around it
        // (`body`): a link has no extra line height (removed below).
        let mut layout_job = LayoutJob::default();
        for t in text {
            t.append_to(
                &mut layout_job,
                ui.style(),
                egui::FontSelection::Default,
                egui::Align::TOP,
            );
        }

        // Apply underline and hyperlink color to all sections for better visibility
        let link_color = ui.visuals().hyperlink_color;
        for section in &mut layout_job.sections {
            section.format.underline = egui::Stroke::new(1.0_f32, link_color);
            section.format.color = link_color;
            // Remove extra line height to bring underline closer to text
            section.format.line_height = None;
        }

        let own_line = body
            .as_ref()
            .and_then(|body| body.limit_rows(ui, &mut layout_job));

        // Use clickable label to preserve our custom underline styling
        let selectable = ui.style().interaction.selectable_labels;
        let (pos, galley, response) = crate::glue::layout_label(
            ui,
            layout_job,
            Some(egui::Sense::click()),
            selectable,
            glue,
            body,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text())
        });
        let shown = std::sync::Arc::clone(&galley);
        if ui.is_rect_visible(response.rect) {
            let color = ui.style().interact(&response).text_color();
            let underline = if response.has_focus() || response.highlighted() {
                egui::Stroke::new(1.0_f32, color)
            } else {
                egui::Stroke::NONE
            };
            if let Some(below) = own_line {
                let line = if underline.is_empty() {
                    egui::Stroke::new(1.0_f32, link_color)
                } else {
                    underline
                };
                crate::glue::underline_rows(ui, pos, &galley, below, line);
            }
            let underline = if own_line.is_some() {
                egui::Stroke::NONE
            } else {
                underline
            };
            if selectable {
                // Marked and copied with the text around it (devlog 275).
                egui::text_selection::LabelSelectionState::label_text_selection(
                    ui, &response, pos, galley, color, underline,
                );
            } else {
                ui.painter().add(
                    egui::epaint::TextShape::new(pos, galley, color).with_underline(underline),
                );
            }
        }

        crate::elements::paint_focus_ring(ui, &response);
        crate::text_places::note_label(ui, &response, pos, &shown, None);

        let is_hook = cache.link_hooks().contains_key(&destination);

        // Right-click copies the destination (issue #169). Clicking a link
        // hands it to the desktop's URL handler, which may open a browser
        // instance without the reader's session — so the address has to be
        // obtainable without following it.
        //
        // Both link kinds get the item, and both copy `destination` exactly as
        // the document spells it. For an external link that is the URL. For a
        // link this viewer resolves itself, the source spelling is the honest
        // answer: the resolved path depends on which document is open, so
        // copying it would hand out something the author never wrote and that
        // means nothing pasted elsewhere.
        //
        // The label is deliberately the browser wording, since that is where
        // the gesture is learned.
        {
            let destination = destination.clone();
            response.context_menu(|ui| {
                if ui.button("Copy Link Address").clicked() {
                    ui.ctx().copy_text(destination.clone());
                    ui.close();
                }
            });
        }

        if response.clicked() || response.middle_clicked() {
            follow_link(ui, cache, &destination);
        }

        // Show pointer cursor and URL on hover. A hook is the app's to
        // describe: it is recorded, and shows the preview the app supplied
        // for it, if any.
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if is_hook {
                cache.record_hovered_link(&destination);
                if let Some(preview) = cache.link_preview(&destination).cloned() {
                    response.on_hover_ui(|ui| show_link_preview(ui, &preview));
                }
            } else {
                response.on_hover_text(&destination);
            }
        }
    }
}

/// The widest a hover preview (a footnote's or a link's) gets, in points.
pub const HOVER_PREVIEW_WIDTH: f32 = 360.0;

/// What a hooked link shows on hover, supplied by the app with
/// [`CommonMarkCache::set_link_preview`]: a title and a plain-text excerpt,
/// as a footnote reference shows its note (md-viewer devlog 194).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkPreview {
    pub title: String,
    pub text: String,
}

/// A link preview's tooltip: the title in strong text above the excerpt,
/// as wide as a footnote's.
pub fn show_link_preview(ui: &mut Ui, preview: &LinkPreview) {
    ui.set_max_width(HOVER_PREVIEW_WIDTH);
    if !preview.title.is_empty() {
        ui.strong(&preview.title);
    }
    if !preview.text.is_empty() {
        ui.label(&preview.text);
    }
}

/// What a click on a link does: set its hook when the viewer resolves the
/// destination itself, otherwise hand it to the desktop's URL handler. A
/// wikilink names a note, not a URL, so one without a hook does nothing.
pub fn follow_link(ui: &Ui, cache: &mut CommonMarkCache, destination: &str) {
    if cache.link_hooks().contains_key(destination) {
        cache.link_hooks_mut().insert(destination.to_owned(), true);
    } else if wikilink_target(destination).is_none() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(destination));
    }
}

/// Whether loading `uri` would go over the network: egui's HTTP loader
/// handles `http://` and `https://`. Matched case-insensitively, so a
/// blocked image cannot slip through as `HTTPS://`.
pub fn is_remote_image_uri(uri: &str) -> bool {
    let lower = uri.get(..8).unwrap_or(uri).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Text for a remote image that was not loaded: its alt text, or else the
/// host it would have been fetched from.
fn blocked_image_label(alt_text: &[RichText], uri: &str) -> String {
    let alt: String = alt_text.iter().map(|text| text.text()).collect();
    let alt = alt.trim();
    if !alt.is_empty() {
        return alt.to_owned();
    }
    let rest = uri.split_once("://").map_or(uri, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .to_owned()
}

/// Names a picture that could not be loaded, by its alt text and its file.
fn missing_image_label(alt_text: &[RichText], uri: &str) -> String {
    let alt: String = alt_text.iter().map(|text| text.text()).collect();
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let file = match path.rsplit(['/', '\\']).next() {
        Some(file) if !uri.starts_with("data:") => file.replace("%20", " "),
        _ => String::new(),
    };
    let name = match (alt.trim(), file.as_str()) {
        ("", "") => return "⚠ Could not load an image".to_owned(),
        (alt, "") => alt.to_owned(),
        ("", file) => file.to_owned(),
        (alt, file) if alt == file => file.to_owned(),
        (alt, file) => format!("{alt} ({file})"),
    };
    format!("⚠ Could not load image: {name}")
}

/// The URI an image destination is loaded from: as written when it has a
/// scheme (or explicit schemes are on), `file://` before an absolute path,
/// else the configured base before a relative one.
pub fn resolve_image_uri(destination: &str, options: &CommonMarkOptions) -> String {
    let has_scheme = destination.contains("://") || destination.starts_with("data:");
    if options.use_explicit_uri_scheme || has_scheme {
        destination.to_string()
    } else if destination.starts_with('/') {
        format!("file://{destination}")
    } else {
        format!("{}{destination}", options.default_implicit_uri_scheme)
    }
}

/// The images of a document an image viewer can step through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageGallery {
    /// Resolved URIs, each once, in source order.
    pub uris: Vec<String>,
    /// The clicked image's position in `uris`.
    pub index: usize,
}

/// The gallery of `destinations` (as written in the document) around the
/// image loaded from `clicked`; see `CommonMarkCache::record_image_gallery`.
pub fn image_gallery<'a>(
    destinations: impl Iterator<Item = &'a str>,
    clicked: &str,
    options: &CommonMarkOptions,
) -> Option<ImageGallery> {
    let mut uris: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for destination in destinations {
        let uri = resolve_image_uri(destination, options);
        if !options.load_remote_images && is_remote_image_uri(&uri) {
            continue;
        }
        if seen.insert(uri.clone()) {
            uris.push(uri);
        }
    }
    let index = uris.iter().position(|uri| uri == clicked)?;
    Some(ImageGallery { uris, index })
}

/// The longest preview a footnote reference shows on hover, in characters.
pub const FOOTNOTE_PREVIEW_CHARS: usize = 300;

/// A footnote definition of the cached document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FootnoteDefinition {
    /// Source start of the definition (`[^label]: …`).
    pub start: usize,
    /// Its text without markup, blocks joined by a space, at most
    /// [`FOOTNOTE_PREVIEW_CHARS`] characters (then cut with "…").
    pub preview: String,
    /// The links in `preview`: their bytes there and where they lead.
    /// Web addresses that are no Markdown links are among them.
    pub links: Vec<(std::ops::Range<usize>, String)>,
}

/// The footnotes of a document: each label's definition and the source
/// starts of its references, in order (devlog 177).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FootnoteIndex {
    pub definitions: HashMap<String, FootnoteDefinition>,
    pub references: HashMap<String, Vec<usize>>,
    /// See [`footnotes_apart`].
    pub apart: Option<usize>,
}

/// The source start of the first of the footnotes a document ends with, if
/// text stands before them: they need a line above them to be told from it,
/// unless the text has a line of its own there (md-viewer devlog 262).
pub fn footnotes_apart(
    events: &[(pulldown_cmark::Event<'_>, std::ops::Range<usize>)],
) -> Option<usize> {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let (mut first, mut inside) = (None, false);
    for (event, range) in events.iter().rev() {
        match event {
            Event::End(TagEnd::FootnoteDefinition) => inside = true,
            Event::Start(Tag::FootnoteDefinition(_)) => {
                (first, inside) = (Some(range.start), false);
            }
            Event::Rule if !inside => return None,
            _ if !inside => return first,
            _ => {}
        }
    }
    None
}

/// Collect the footnotes of `events`: the first definition of each label
/// and every reference.
pub fn footnote_index(
    events: &[(pulldown_cmark::Event<'_>, std::ops::Range<usize>)],
) -> FootnoteIndex {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut index = FootnoteIndex {
        apart: footnotes_apart(events),
        ..Default::default()
    };
    // The definition being read: its label, start and text so far.
    let mut open: Option<(String, usize, NoteText)> = None;
    for (event, range) in events {
        match event {
            Event::Start(Tag::FootnoteDefinition(label)) => {
                open = Some((label.to_string(), range.start, NoteText::default()));
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some((label, start, text)) = open.take() {
                    index
                        .definitions
                        .entry(label)
                        .or_insert_with(|| text.finish(start));
                }
            }
            Event::FootnoteReference(label) => {
                index
                    .references
                    .entry(label.to_string())
                    .or_default()
                    .push(range.start);
            }
            Event::Text(text)
            | Event::Code(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text) => {
                if let Some((_, _, note)) = open.as_mut() {
                    note.push(text);
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if let Some((_, _, note)) = open.as_mut() {
                    note.link = Some((note.text.len(), dest_url.to_string()));
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((_, _, note)) = open.as_mut() {
                    note.end_link();
                }
            }
            Event::SoftBreak | Event::HardBreak | Event::End(_) => {
                if let Some((_, _, note)) = open.as_mut() {
                    note.push(" ");
                }
            }
            _ => {}
        }
    }
    index
}

/// The text of a footnote as it is read, with single spaces.
#[derive(Default)]
struct NoteText {
    text: String,
    links: Vec<(std::ops::Range<usize>, String)>,
    /// The link being read: where its text starts and where it leads.
    link: Option<(usize, String)>,
}

impl NoteText {
    fn push(&mut self, text: &str) {
        // Stop collecting well past the cap: a long definition costs nothing
        // more.
        if self.text.len() >= FOOTNOTE_PREVIEW_CHARS * 4 {
            return;
        }
        let from = self.text.len();
        for c in text.chars() {
            if !c.is_whitespace() {
                self.text.push(c);
            } else if !self.text.is_empty() && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
        }
        if self.link.is_some() {
            return;
        }
        let mut at = from;
        for word in self.text[from..].split_inclusive(' ') {
            let start = word.find("https://").or_else(|| word.find("http://"));
            if let Some(start) = start {
                let address = word[start..]
                    .trim_end()
                    .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']);
                if address.len() > "https://".len() {
                    let range = at + start..at + start + address.len();
                    self.links.push((range, address.to_owned()));
                }
            }
            at += word.len();
        }
    }

    fn end_link(&mut self) {
        if let Some((start, to)) = self.link.take() {
            let end = self.text.trim_end().len();
            if start < end {
                self.links.push((start..end, to));
            }
        }
    }

    fn finish(self, start: usize) -> FootnoteDefinition {
        let preview = footnote_preview(&self.text);
        let shown = preview.trim_end_matches('…').len();
        let links = self
            .links
            .into_iter()
            .map(|(range, to)| (range.start..range.end.min(shown), to))
            .filter(|(range, _)| range.start < range.end)
            .collect();
        FootnoteDefinition {
            start,
            preview,
            links,
        }
    }
}

/// `text` with runs of whitespace as one space, trimmed, cut to
/// [`FOOTNOTE_PREVIEW_CHARS`] characters (then "…").
pub fn footnote_preview(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let joined = words.join(" ");
    if joined.chars().count() <= FOOTNOTE_PREVIEW_CHARS {
        return joined;
    }
    let mut cut: String = joined.chars().take(FOOTNOTE_PREVIEW_CHARS).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

pub struct Image {
    pub uri: String,
    pub alt_text: Vec<RichText>,
    /// An HTML `<img>`'s `width` and `height`.
    pub width: Option<crate::html::HtmlLength>,
    pub height: Option<crate::html::HtmlLength>,
    /// Where a click goes for an image inside an HTML `<a>`; without one a
    /// click opens the image viewer.
    pub link: Option<String>,
}

impl Image {
    // FIXME: string conversion
    pub fn new(uri: &str, options: &CommonMarkOptions) -> Self {
        Self {
            uri: resolve_image_uri(uri, options),
            alt_text: Vec::new(),
            width: None,
            height: None,
            link: None,
        }
    }

    /// The key its painted size is kept under (`observe_image_size`): the
    /// URI, with the `width` and `height` an HTML `<img>` asks for, so one
    /// picture drawn at two sizes keeps both. Under the URI alone a table row
    /// was reserved at the size last painted and clipped a larger one.
    pub fn size_key(&self) -> String {
        if self.width.is_none() && self.height.is_none() {
            return self.uri.clone();
        }
        format!("{}\u{0}{:?}\u{0}{:?}", self.uri, self.width, self.height)
    }

    pub fn end(self, ui: &mut Ui, cache: &mut CommonMarkCache, options: &CommonMarkOptions) {
        self.end_wide(ui, cache, options, 0.0);
    }

    /// [`Self::end`], for a picture that starts a row of the page: one wider
    /// than the text reaches up to `wide` past it.
    pub fn end_wide(
        self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        wide: f32,
    ) {
        let size_key = self.size_key();
        if !options.load_remote_images && is_remote_image_uri(&self.uri) {
            // No `egui::Image`: creating one is what starts the fetch.
            let label = blocked_image_label(&self.alt_text, &self.uri);
            let response = ui
                .add(
                    egui::Button::new(RichText::new(format!("Remote image: {label}")).weak())
                        .small(),
                )
                .on_hover_text(format!("Remote image not loaded: {}", self.uri));
            // Tables reserve the size an image last painted at; give them
            // the placeholder's, and let a later real image re-measure.
            cache.observe_image_size(&size_key, response.rect.size());
            cache.note_blocked_remote_image(&self.uri);
            if response.clicked() {
                cache.request_remote_images();
            }
            return;
        }
        let image = egui::Image::from_uri(&self.uri).sense(egui::Sense::click());
        let response = if let Some(size) = self.wider(ui, options, wide) {
            let place = allocate_wide(ui, options, size);
            cache.note_wide_block(ui, place);
            let response = ui
                .new_child(egui::UiBuilder::new().max_rect(place))
                .add(image.fit_to_exact_size(size));
            // A table that holds the same picture draws it smaller.
            cache.observe_image_size(&format!("{size_key}\u{0}wide"), size);
            response
        } else {
            let image = match self.sized(ui, options) {
                Some(size) => image.fit_to_exact_size(size),
                None => image
                    .fit_to_original_size(1.0)
                    .max_width(options.max_width(ui)),
            };
            // As the widget will load it. For a picture that is not there it
            // shows a sign and no more (md-viewer devlog 265).
            if let Err(error) = image.load_for_size(ui.ctx(), ui.available_size()) {
                self.name_missing(ui, cache, &size_key, &error.to_string());
                return;
            }
            let response = ui.add(image);
            cache.observe_image_size(&size_key, response.rect.size());
            response
        };
        crate::elements::paint_focus_ring(ui, &response);
        // egui names a picture only once it is loaded, by its address.
        let name = if self.alt_text.is_empty() {
            "Image".to_owned()
        } else {
            self.alt_text.iter().map(|text| text.text()).collect()
        };
        let response = response.accessible_name(name);

        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if let Some(link) = &self.link {
            if response.clicked() || response.middle_clicked() {
                follow_link(ui, cache, link);
            }
        } else if response.clicked() {
            let load = ui.ctx().try_load_texture(
                &self.uri,
                egui::TextureOptions::default(),
                egui::load::SizeHint::default(),
            );
            if let Ok(egui::load::TexturePoll::Ready { texture }) = load {
                cache.clicked_image = Some((texture.id, texture.size));
                cache.record_image_gallery(&self.uri, options);
            }
        }

        if !self.alt_text.is_empty() && options.show_alt_text_on_hover {
            response.on_hover_ui_at_pointer(|ui| {
                for alt in self.alt_text {
                    ui.label(alt);
                }
            });
        }
    }

    /// In place of a picture that could not be loaded: which one it is.
    fn name_missing(&self, ui: &mut Ui, cache: &mut CommonMarkCache, size_key: &str, error: &str) {
        let text = RichText::new(missing_image_label(&self.alt_text, &self.uri)).weak();
        let sense = match self.link {
            Some(_) => egui::Sense::click(),
            None => egui::Sense::hover(),
        };
        let response = ui
            .add(egui::Label::new(text).sense(sense))
            .on_hover_text(format!("{}\n{error}", self.uri));
        cache.observe_image_size(size_key, response.rect.size());
        if let Some(link) = &self.link {
            if response.clicked() || response.middle_clicked() {
                follow_link(ui, cache, link);
            }
        }
    }

    /// The size of a picture without a size of its own that is wider than the
    /// text, once it is loaded.
    fn wider(&self, ui: &Ui, options: &CommonMarkOptions, wide: f32) -> Option<egui::Vec2> {
        if wide <= 0.0 || self.width.is_some() || self.height.is_some() {
            return None;
        }
        let hint = egui::load::SizeHint::default();
        let poll = ui
            .ctx()
            .try_load_texture(&self.uri, egui::TextureOptions::default(), hint);
        let size = poll.ok()?.size()?;
        let column = options.max_width(ui);
        (size.x > column + 1.0).then(|| size * ((column + wide) / size.x).min(1.0))
    }

    /// The size the `width` and `height` attributes ask for, within the
    /// column. `None` without them, and while a picture with only one of them
    /// is still loading.
    fn sized(&self, ui: &Ui, options: &CommonMarkOptions) -> Option<egui::Vec2> {
        if self.width.is_none() && self.height.is_none() {
            return None;
        }
        let column = options.max_width(ui);
        let limit = column.min(ui.available_width()).max(1.0);
        let width = self.width.map(|w| w.points(column));
        // A percentage of an unknown height means nothing here.
        let height = match self.height {
            Some(crate::html::HtmlLength::Points(h)) => Some(h),
            _ => None,
        };
        let size = match (width, height) {
            (Some(w), Some(h)) => egui::vec2(w, h),
            _ => {
                let natural = ui
                    .ctx()
                    .try_load_texture(
                        &self.uri,
                        egui::TextureOptions::default(),
                        egui::load::SizeHint::default(),
                    )
                    .ok()
                    .and_then(|poll| poll.size())
                    .filter(|size| size.x > 0.0 && size.y > 0.0)?;
                match (width, height) {
                    (Some(w), _) => egui::vec2(w, w * natural.y / natural.x),
                    (_, Some(h)) => egui::vec2(h * natural.x / natural.y, h),
                    _ => return None,
                }
            }
        };
        Some(size * (limit / size.x).min(1.0))
    }
}

/// Take a row of the text's width for something `size` large that is wider
/// than the text; returns where it goes, past both sides of the text in the
/// proportion of the room there.
fn allocate_wide(ui: &mut Ui, options: &CommonMarkOptions, size: egui::Vec2) -> egui::Rect {
    let column = options.max_width(ui);
    let (row, _) = ui.allocate_exact_size(egui::vec2(column, size.y), egui::Sense::hover());
    let [left, right] = options.wide;
    let past = (size.x - column) * left / (left + right).max(1.0);
    egui::Rect::from_min_size(row.left_top() - egui::vec2(past, 0.0), size)
}

pub struct CodeBlock {
    pub lang: Option<String>,
    pub content: String,
}

impl CodeBlock {
    /// Lays the block out; returns the rect of its text for a code block
    /// (one row per line), `None` for a diagram.
    pub fn end(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
        id: egui::Id,
    ) -> Option<egui::Response> {
        #[cfg(feature = "mermaid")]
        if self.lang.as_deref() == Some("mermaid") {
            self.render_mermaid(ui, cache, options, max_width);
            return None;
        }

        ui.scope(|ui| {
            Self::pre_syntax_highlighting(cache, options, ui);

            // Calculate code line height from typography config
            let mono_font_size = ui.text_style_height(&TextStyle::Monospace);
            let code_line_height = options.typography.resolve_code_line_height(mono_font_size);

            // Cache key for the LayoutJob, hashing every input that affects
            // the rendered output: content text, language tag, theme, font
            // size, and the resolved line height (which depends on
            // typography config + mono_font_size).
            let style_key = {
                let mut h = DefaultHasher::new();
                ui.style().visuals.dark_mode.hash(&mut h);
                ui.visuals().extreme_bg_color.hash(&mut h);
                #[cfg(feature = "better_syntax_highlighting")]
                options.curr_theme(ui).hash(&mut h);
                mono_font_size.to_bits().hash(&mut h);
                code_line_height.map(f32::to_bits).hash(&mut h);
                h.finish()
            };
            let cache_key = {
                let mut h = DefaultHasher::new();
                self.content.hash(&mut h);
                self.lang.hash(&mut h);
                style_key.hash(&mut h);
                h.finish()
            };
            // Colours another thread worked out: there now, or asked for.
            let by_thread = self.colours_by_thread(
                cache,
                options,
                ui,
                cache_key,
                style_key,
                code_line_height,
            );

            // A block that cannot be on screen gets a plain job and is
            // highlighted the first time it is painted where it shows. The
            // full-document layout pass (the scrollable bootstrap) lays out
            // every block, and syntect dominated that pass on code-heavy
            // documents (devlog 101). Highlighting only sets colors, so the
            // plain job has the same font, line height and therefore the same
            // size; `plain_job_has_the_highlighted_geometry` pins that.
            let offscreen = code_block_is_offscreen(ui, &self.content, code_line_height);

            // Build (or retrieve) the LayoutJob for syntax highlighting.
            // Cache hit: clone the stored LayoutJob (cheap — egui's LayoutJob
            // is just text + Vec<LayoutSection>). Cache miss: run syntect,
            // store, and return. With viewport virtualization (C8), only the
            // visible code blocks ever pay the syntect cost.
            let mut job = if let Some(cached) = cache.syntax_layouts.get(&cache_key).cloned() {
                cached
            } else if offscreen || by_thread {
                // Not cached: the highlighted job is built once it is visible.
                plain_highlighting(ui, &self.content, code_line_height)
            } else {
                let job = if let Some(lang) = &self.lang {
                    self.syntax_highlighting(
                        cache,
                        options,
                        lang,
                        ui,
                        &self.content,
                        code_line_height,
                    )
                } else {
                    plain_highlighting(ui, &self.content, code_line_height)
                };
                cache.syntax_layouts.insert(cache_key, job.clone());
                job
            };

            // The last line's ending is not a line of its own: without this
            // every block ended in a blank one.
            trim_final_newline(&mut job);

            // Don't wrap code block text - use horizontal scroll instead
            job.wrap.max_width = f32::INFINITY;

            crate::elements::code_block_with_line_numbers(
                ui,
                &self.content,
                job,
                max_width,
                id,
                options.code_line_numbers,
            )
        })
        .inner
        .into()
    }
}

#[cfg(feature = "mermaid")]
enum MermaidState {
    /// Background thread is rendering this diagram
    Rendering,
    /// Rendered and ready to display
    Ready(crate::diagram::Diagram),
    /// Rendering failed
    Error(String),
}

#[cfg(feature = "mermaid")]
struct MermaidRenderResult {
    hash: u64,
    result: Result<MermaidRendered, String>,
}

#[cfg(feature = "mermaid")]
struct MermaidRendered {
    tree: resvg::usvg::Tree,
    colours: crate::diagram::Colours,
    image: egui::ColorImage,
}

#[cfg(feature = "mermaid")]
static MERMAID_FONTDB: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    Arc::new(db)
});

/// The class prefix of highlighted code in the HTML export.
#[cfg(feature = "better_syntax_highlighting")]
const EXPORT_CLASS_STYLE: syntect::html::ClassStyle =
    syntect::html::ClassStyle::SpacedPrefixed { prefix: "hl-" };

/// A parsed code color theme (a syntect `.tmTheme`).
#[cfg(feature = "better_syntax_highlighting")]
pub type SyntaxTheme = Theme;

/// The names of the code color themes every [`CommonMarkCache`] has,
/// sorted.
#[cfg(feature = "better_syntax_highlighting")]
pub fn bundled_syntax_themes() -> Vec<String> {
    let mut names: Vec<String> = ThemeSet::load_defaults().themes.into_keys().collect();
    names.sort();
    names
}

/// Parse a `.tmTheme` file's bytes, for [`CommonMarkCache::add_syntax_theme`].
#[cfg(feature = "better_syntax_highlighting")]
pub fn parse_syntax_theme(bytes: &[u8]) -> Result<SyntaxTheme, String> {
    ThemeSet::load_from_reader(&mut std::io::Cursor::new(bytes)).map_err(|e| e.to_string())
}

/// A fenced code block as classed HTML spans for the HTML export, highlighted
/// with the syntaxes the viewer uses. `None` for a language syntect does not
/// know, or when highlighting fails.
#[cfg(feature = "better_syntax_highlighting")]
pub fn highlight_code_html(code: &str, lang: &str) -> Option<String> {
    let syntax = GLOBAL_SYNTAX_SET.find_syntax_by_token(lang)?;
    let mut html = syntect::html::ClassedHTMLGenerator::new_with_class_style(
        syntax,
        &GLOBAL_SYNTAX_SET,
        EXPORT_CLASS_STYLE,
    );
    for line in syntect::util::LinesWithEndings::from(code) {
        html.parse_html_for_line_which_includes_newline(line).ok()?;
    }
    Some(html.finalize())
}

/// The stylesheet for [`highlight_code_html`]'s classes: the viewer's default
/// light theme, and its default dark theme under `prefers-color-scheme: dark`.
#[cfg(feature = "better_syntax_highlighting")]
pub fn highlight_css() -> String {
    let themes = ThemeSet::load_defaults();
    match (
        themes.themes.get(DEFAULT_THEME_LIGHT),
        themes.themes.get(DEFAULT_THEME_DARK),
    ) {
        (Some(light), Some(dark)) => highlight_css_for(light, dark),
        _ => String::new(),
    }
}

/// The stylesheet for [`highlight_code_html`]'s classes in the given themes:
/// `light`, and `dark` under `prefers-color-scheme: dark`.
#[cfg(feature = "better_syntax_highlighting")]
pub fn highlight_css_for(light: &SyntaxTheme, dark: &SyntaxTheme) -> String {
    // Each theme alone: a rule only the light one has would show in dark mode
    // too, light mode's dark words on a dark ground.
    let css = |theme: &SyntaxTheme| {
        syntect::html::css_for_theme_with_class_style(theme, EXPORT_CLASS_STYLE).unwrap_or_default()
    };
    format!(
        "@media print, (prefers-color-scheme: light) {{\n{}\n}}\n\
         @media (prefers-color-scheme: dark) {{\n{}\n}}\n",
        css(light),
        css(dark)
    )
}

/// A bundled code theme by name (one of [`bundled_syntax_themes`]).
#[cfg(feature = "better_syntax_highlighting")]
pub fn bundled_syntax_theme(name: &str) -> Option<SyntaxTheme> {
    ThemeSet::load_defaults().themes.remove(name)
}

/// The mermaid renderer every diagram uses, in the viewer and the HTML export.
#[cfg(feature = "mermaid")]
fn mermaid_renderer() -> merman::render::HeadlessRenderer {
    merman::render::HeadlessRenderer::new().with_text_measurer(Arc::new(
        merman::render::DeterministicTextMeasurer {
            // Wider than default (0.55) to accommodate Noto Sans/DejaVu Sans
            // which are wider than the vendored Trebuchet MS metrics.
            // 0.65 prevents text overlap in complex flowcharts with long labels.
            char_width_factor: 0.65,
            line_height_factor: 0.0, // use internal default
        },
    ))
}

/// A mermaid diagram as SVG text for the HTML export. A browser draws the
/// labels' HTML (`<foreignObject>`) itself, so this is merman's plain output,
/// not the readable one the viewer rasterizes: that one overlays a `<text>`
/// copy of every label, which a browser would draw on top of the HTML.
/// `None` when merman cannot render it.
#[cfg(feature = "mermaid")]
pub fn mermaid_svg(source: &str) -> Option<String> {
    let svg = mermaid_renderer().render_svg_sync(source).ok()??;
    let svg = fix_double_escaped_xml_entities(&svg);
    let theme = crate::mermaid_theme::DiagramTheme {
        accent: egui::Color32::from_rgb(0x1F, 0x62, 0xC7),
        background: [255; 3],
        dark: false,
    };
    Some(theme.apply(&svg, source))
}

#[cfg(feature = "mermaid")]
pub(crate) fn fix_double_escaped_xml_entities(svg: &str) -> String {
    // merman's escape_xml_text double-escapes text that mermaid has already
    // entity-escaped for HTML foreignObject content.
    // e.g. "a > b" → mermaid "a &gt; b" → escape_xml_text "a &amp;gt; b"
    // Fix: revert the second escaping so resvg renders the intended character.
    svg.replace("&amp;lt;", "&lt;")
        .replace("&amp;gt;", "&gt;")
        .replace("&amp;amp;", "&amp;")
        .replace("&amp;quot;", "&quot;")
        .replace("&amp;apos;", "&apos;")
}

/// One pixel of a diagram rendered for a dark page (#257).
///
/// merman draws diagrams with mermaid's light palette, and its dark theme sets
/// only a handful of variables, so most diagram types would come out half
/// dark. Instead the light rendering is recoloured: HSL lightness is inverted
/// with hue and saturation kept (white cards turn black, dark text turns
/// light, a pale purple node turns dark purple), then black is lifted to
/// `background` so the diagram sits on the page like a code block.
#[cfg(feature = "mermaid")]
pub fn mermaid_dark_pixel(rgb: [u8; 3], background: [u8; 3]) -> [u8; 3] {
    let c = rgb.map(|v| v as f32 / 255.0);
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    // Inverting HSL lightness keeps chroma (max - min) and hue: every channel
    // moves by the same amount, 1 - (max + min).
    let shift = 1.0 - (max + min);
    let mut out = [0u8; 3];
    for i in 0..3 {
        let inverted = (c[i] + shift).clamp(0.0, 1.0);
        let bg = background[i] as f32 / 255.0;
        out[i] = ((bg + (1.0 - bg) * inverted) * 255.0).round() as u8;
    }
    out
}

/// The vector picture of a diagram and its first drawing, for a page with
/// these colours.
#[cfg(feature = "mermaid")]
fn draw_mermaid_svg(
    svg_bytes: &[u8],
    colours: crate::diagram::Colours,
    max_side: usize,
) -> Option<MermaidRendered> {
    let opts = resvg::usvg::Options {
        fontdb: Arc::clone(&MERMAID_FONTDB),
        ..Default::default()
    };
    let tree = crate::diagram::parse(svg_bytes, &opts)?;
    let width = crate::diagram::base_width(&tree, max_side);
    let image = crate::diagram::draw(&tree, width, colours)?;
    Some(MermaidRendered {
        tree,
        colours,
        image,
    })
}

#[cfg(feature = "mermaid")]
impl CodeBlock {
    fn render_mermaid(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        // In dark mode the rendering is recoloured onto the code-block
        // background (`mermaid_dark_pixel`), so the theme and that colour are
        // part of the diagram's identity: toggling the theme renders it again.
        let frame = {
            let c = ui.visuals().extreme_bg_color;
            ([c.r(), c.g(), c.b()], ui.visuals().dark_mode)
        };
        let mut hasher = DefaultHasher::new();
        self.content.hash(&mut hasher);
        frame.hash(&mut hasher);
        let accent = ui.visuals().hyperlink_color;
        accent.hash(&mut hasher);
        let hash = hasher.finish();

        // Poll for completed background renders
        let mut received_any = false;
        while let Ok(result) = cache.mermaid_rx.try_recv() {
            received_any = true;
            // Clear the rendering slot if this result is from the active thread
            if cache.mermaid_rendering == Some(result.hash) {
                cache.mermaid_rendering = None;
            }
            match result.result {
                Ok(rendered) => {
                    let diagram = crate::diagram::Diagram::new(
                        ui.ctx(),
                        format!("mermaid_{}", result.hash),
                        rendered.tree,
                        rendered.colours,
                        rendered.image,
                    );
                    cache
                        .mermaid_states
                        .insert(result.hash, MermaidState::Ready(diagram));
                }
                Err(err) => {
                    cache
                        .mermaid_states
                        .insert(result.hash, MermaidState::Error(err));
                }
            }
        }
        if received_any {
            cache.mark_layout_changed();
            ui.ctx().request_repaint();
        }

        let max_side = ui.input(|i| i.max_texture_side);
        // First encounter: insert as Rendering placeholder, spawn only if slot is free
        if !cache.mermaid_states.contains_key(&hash) {
            cache.mermaid_states.insert(hash, MermaidState::Rendering);

            if cache.mermaid_rendering.is_none() {
                Self::spawn_mermaid_render(hash, &self.content, frame, accent, max_side, cache);
            }
        }

        // Promote: if this diagram is waiting and no thread is active, spawn now.
        // Since egui processes blocks in document order, the first Rendering block
        // encountered after the slot clears is always the topmost waiting one.
        if matches!(
            cache.mermaid_states.get(&hash),
            Some(MermaidState::Rendering)
        ) && cache.mermaid_rendering.is_none()
        {
            Self::spawn_mermaid_render(hash, &self.content, frame, accent, max_side, cache);
        }

        // Display based on current state
        let mut clicked: Option<crate::diagram::Diagram> = None;

        let mut reached = None;
        match cache.mermaid_states.get(&hash) {
            Some(MermaidState::Rendering) => {
                // Placeholder with loading text
                let w = max_width.min(options.max_width(ui));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 200.0), egui::Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter()
                        .rect_filled(rect, 4.0, ui.visuals().faint_bg_color);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Rendering diagram\u{2026}",
                        egui::FontId::proportional(14.0),
                        ui.visuals().weak_text_color(),
                    );
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            Some(MermaidState::Ready(diagram)) => {
                let size = diagram.size();
                // In a frame like a code block's, as wide as the column.
                let margin = egui::Margin::symmetric(14, 10);
                let text = options
                    .max_width(ui)
                    .min(max_width)
                    .min(ui.available_width());
                // More than the text's width is given where it may reach past
                // the text (md-viewer devlog 261).
                let outer = (size.x + margin.sum().x).min(max_width).max(text);
                let column = outer - margin.sum().x;
                let mut wide = (outer > text + 1.0).then(|| {
                    let height = size.y * (column / size.x).min(1.0) + margin.sum().y;
                    let rect = allocate_wide(ui, options, egui::vec2(outer, height));
                    reached = Some(rect);
                    ui.new_child(egui::UiBuilder::new().max_rect(rect))
                });
                let ui = wide.as_mut().unwrap_or(ui);
                let response = egui::Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .corner_radius(ui.style().noninteractive().corner_radius)
                    .inner_margin(margin)
                    .show(ui, |ui| {
                        let column = column.max(1.0);
                        let shown = size * (column / size.x).min(1.0);
                        let height = shown.y;
                        ui.allocate_ui_with_layout(
                            egui::vec2(column, height),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(column);
                                let (rect, response) =
                                    ui.allocate_exact_size(shown, egui::Sense::click());
                                if ui.is_rect_visible(rect) {
                                    let texture = diagram.texture_at(ui.ctx(), shown.x);
                                    ui.painter().image(
                                        texture,
                                        crate::diagram::on_pixels(ui.ctx(), rect),
                                        egui::Rect::from_min_max(
                                            egui::Pos2::ZERO,
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        egui::Color32::WHITE,
                                    );
                                }
                                response.widget_info(|| egui::WidgetInfo::new(egui::Role::Image));
                                response
                            },
                        )
                        .inner
                    })
                    .inner
                    .accessible_name("Diagram");
                crate::elements::paint_focus_ring(ui, &response);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    clicked = Some(diagram.clone());
                }
            }
            Some(MermaidState::Error(err_msg)) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Mermaid render error: {err_msg}"),
                );
            }
            None => unreachable!(),
        }

        if let Some(rect) = reached {
            cache.note_wide_block(ui, rect);
        }
        if let Some(data) = clicked {
            cache.clicked_mermaid = Some(data);
        }
    }

    /// Spawn a background thread to render a mermaid diagram and mark it as active.
    fn spawn_mermaid_render(
        hash: u64,
        content: &str,
        (background, dark): ([u8; 3], bool),
        accent: egui::Color32,
        max_side: usize,
        cache: &mut CommonMarkCache,
    ) {
        cache.mermaid_rendering = Some(hash);
        let content = content.to_owned();
        let tx = cache.mermaid_tx.clone();
        let renderer = cache.mermaid_renderer.clone();

        std::thread::spawn(move || {
            let result = match renderer.render_svg_readable_sync(&content) {
                Ok(Some(svg_string)) => {
                    let svg_string = fix_double_escaped_xml_entities(&svg_string);
                    let svg_string = CodeBlock::sanitize_svg_font_family(&svg_string);
                    let svg_string = CodeBlock::strip_stroke_text(&svg_string);
                    let svg_string = CodeBlock::wrap_fallback_text(&svg_string);
                    let svg_string = crate::mermaid_theme::DiagramTheme {
                        accent,
                        background,
                        dark,
                    }
                    .apply(&svg_string, &content);
                    let svg_bytes = svg_string.into_bytes();

                    let colours = crate::diagram::Colours { background, dark };
                    draw_mermaid_svg(&svg_bytes, colours, max_side)
                        .ok_or_else(|| "Failed to rasterize SVG".to_string())
                }
                Ok(None) => Err("Unknown diagram type".to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(MermaidRenderResult { hash, result });
        });
    }

    /// Sanitize SVG font-family values for resvg compatibility.
    /// Handles both XML attributes (`font-family="..."`) and CSS properties
    /// (`font-family: ...;`) since merman outputs fonts in CSS format.
    /// Replaces web fonts (Arial, Trebuchet MS, etc.) that may not be installed
    /// with concrete system font names common on Linux. Also sets a default
    /// font-family on the root `<svg>` element for text that lacks one
    /// (e.g. sequence diagram labels).
    fn sanitize_svg_font_family(svg: &str) -> String {
        // DejaVu Sans first — it has the widest Unicode coverage (including →, ←, etc.)
        // which prevents resvg from falling back to a monospace/bold font for missing glyphs.
        let safe_attr = "DejaVu Sans, Noto Sans, Liberation Sans";
        // Use single quotes — double quotes would break style="..." XML attributes
        let safe_css = "'DejaVu Sans', 'Noto Sans', 'Liberation Sans', sans-serif";

        let mut result = String::with_capacity(svg.len());
        let mut remaining = svg;

        while let Some(pos) = remaining.find("font-family") {
            result.push_str(&remaining[..pos]);
            let after = &remaining[pos + "font-family".len()..];

            if let Some(after_eq) = after.strip_prefix("=\"") {
                // XML attribute: font-family="..."
                result.push_str("font-family=\"");
                result.push_str(safe_attr);
                result.push('"');
                // Skip old value — find closing `"` (followed by `>`, ` `, `/`, or EOF)
                let bytes = after_eq.as_bytes();
                let mut end = after_eq.len();
                for i in 0..bytes.len() {
                    if bytes[i] == b'"' {
                        match bytes.get(i + 1) {
                            Some(b'>') | Some(b' ') | Some(b'/') | None => {
                                end = i + 1;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                remaining = &after_eq[end..];
            } else if after.starts_with(':') {
                // CSS property: font-family: ...; or font-family:...;
                result.push_str("font-family: ");
                result.push_str(safe_css);
                // Skip colon, optional whitespace, and value until ; or }
                let after_colon = &after[1..];
                let trimmed = after_colon.trim_start();
                if let Some(end) = trimmed.find(|c: char| c == ';' || c == '}') {
                    remaining = &trimmed[end..];
                } else {
                    remaining = "";
                }
            } else {
                // Not a font-family declaration we recognize
                result.push_str("font-family");
                remaining = after;
            }
        }
        result.push_str(remaining);

        // Set default font-family on root <svg> so text without explicit
        // font-family (e.g. sequence diagram labels) inherits a consistent font.
        if let Some(svg_pos) = result.find("<svg ") {
            if !result[svg_pos..].starts_with(&format!("<svg font-family")) {
                let insert_pos = svg_pos + 5; // after "<svg "
                result.insert_str(insert_pos, &format!("font-family=\"{}\" ", safe_attr));
            }
        }

        result
    }

    /// Remove stroke-outline `<text>` elements from fallback groups.
    /// merman duplicates each label with `stroke="#fff" stroke-width="3"` for
    /// readability on colored backgrounds, but this makes text look bold/fat
    /// when rendered by resvg on white node backgrounds.
    fn strip_stroke_text(svg: &str) -> String {
        if !svg.contains("stroke=\"#fff\"") {
            return svg.to_owned();
        }
        let mut result = String::with_capacity(svg.len());
        let mut remaining = svg;

        while let Some(pos) = remaining.find("<text ") {
            let tag_end = remaining[pos..].find('>').map(|p| pos + p + 1);
            let Some(tag_end) = tag_end else {
                break;
            };
            let tag = &remaining[pos..tag_end];

            if tag.contains("stroke=\"#fff\"") {
                // Copy everything before this <text>, skip the element entirely
                result.push_str(&remaining[..pos]);
                if let Some(close) = remaining[pos..].find("</text>") {
                    remaining = &remaining[pos + close + 7..];
                } else {
                    remaining = &remaining[tag_end..];
                }
            } else {
                // Keep this text element — copy up to and including the tag
                result.push_str(&remaining[..tag_end]);
                remaining = &remaining[tag_end..];
            }
        }
        result.push_str(remaining);
        result
    }

    /// Word-wrap long fallback text in merman's readable SVG output.
    /// merman places all node label text on a single line in the fallback `<text>` elements,
    /// but the node rects are sized for wrapped text. This causes overflow when text is long.
    /// We split long labels into multiple `<tspan>` lines to fit within nodes.
    fn wrap_fallback_text(svg: &str) -> String {
        const FALLBACK_MARKER: &str = "data-merman-foreignobject=\"fallback\"";
        if !svg.contains(FALLBACK_MARKER) {
            return svg.to_owned();
        }

        // Average char width at 16px for Noto Sans ≈ 8.5px; node rects cap at ~260px
        // Use ~28 chars as the wrap threshold
        const MAX_CHARS: usize = 28;

        let mut result = String::with_capacity(svg.len() + 512);
        let mut remaining = svg;

        while let Some(marker_pos) = remaining.find(FALLBACK_MARKER) {
            // Find the <g that starts this fallback group
            let g_start = remaining[..marker_pos].rfind('<').unwrap_or(marker_pos);
            // Copy everything before this group
            result.push_str(&remaining[..g_start]);

            // Find </g> end
            let after_marker = &remaining[marker_pos..];
            if let Some(g_end_rel) = after_marker.find("</g>") {
                let g_end = marker_pos + g_end_rel + 4;
                let group = &remaining[g_start..g_end];

                // Process: find <tspan ...>TEXT</tspan> patterns and wrap long ones
                let processed = Self::wrap_tspans_in_group(group, MAX_CHARS);
                result.push_str(&processed);

                remaining = &remaining[g_end..];
            } else {
                result.push_str(&remaining[g_start..]);
                remaining = "";
            }
        }
        result.push_str(remaining);
        result
    }

    /// Process a single fallback `<g>` group: wrap long tspan text, then
    /// recalculate all dy values so visual lines are evenly spaced and centered.
    ///
    /// Each visual line is emitted as its own `<text>` element with a single
    /// `<tspan dy="...">` so that dy is always relative to the text element's
    /// base y (not to a previous tspan).
    fn wrap_tspans_in_group(group: &str, max_chars: usize) -> String {
        const LINE_SPACING: f32 = 16.0; // matches font-size 16px

        // --- Pass 1: collect <text> elements and wrap their tspan content ---

        // We need: the open tag template (for style/attrs), x value, and visual lines.
        let mut open_tag_template = String::new();
        let mut x_val = String::new();
        let mut all_visual_lines: Vec<String> = Vec::new();

        let mut remaining = group;

        // Prefix: everything before the first <text
        let prefix = if let Some(pos) = remaining.find("<text") {
            let p = remaining[..pos].to_string();
            remaining = &remaining[pos..];
            p
        } else {
            return group.to_owned();
        };

        while let Some(text_start) = remaining.find("<text") {
            let text_rest = &remaining[text_start..];
            let Some(open_end) = text_rest.find('>') else {
                break;
            };

            // Capture the first <text ...> tag as template (all share same attrs)
            if open_tag_template.is_empty() {
                open_tag_template = text_rest[..=open_end].to_string();
            }

            let inner = &text_rest[open_end + 1..];
            let Some(close_pos) = inner.find("</text>") else {
                break;
            };
            let inner_content = &inner[..close_pos];

            // Extract tspan content
            let mut tspan_remaining = inner_content;
            while let Some(ts) = tspan_remaining.find("<tspan") {
                let ts_rest = &tspan_remaining[ts..];
                let Some(ts_close) = ts_rest.find("</tspan>") else {
                    break;
                };
                let full_tspan = &ts_rest[..ts_close + 8];

                if x_val.is_empty() {
                    x_val = Self::extract_attr(full_tspan, "x").to_string();
                }

                let content_start = full_tspan.find('>').map(|p| p + 1).unwrap_or(0);
                let content = &full_tspan[content_start..ts_close];

                if content.trim().len() > max_chars {
                    all_visual_lines.extend(Self::word_wrap(content.trim(), max_chars));
                } else {
                    all_visual_lines.push(content.to_string());
                }

                tspan_remaining = &ts_rest[ts_close + 8..];
            }

            // Advance past </text>
            remaining = &remaining[text_start + open_end + 1 + close_pos + 7..];
        }

        let suffix = remaining;

        if all_visual_lines.is_empty() {
            return group.to_owned();
        }

        // --- Pass 2: emit one <text> per visual line with centered dy ---
        let total = all_visual_lines.len();
        let mut result = String::with_capacity(group.len() + 512);
        result.push_str(&prefix);

        for (i, line) in all_visual_lines.iter().enumerate() {
            let dy = if total <= 1 {
                0.0
            } else {
                -(total as f32 - 1.0) * LINE_SPACING * 0.5 + i as f32 * LINE_SPACING
            };
            result.push_str(&open_tag_template);
            result.push_str(&format!(
                "<tspan x=\"{}\" dy=\"{}\">{}</tspan></text>",
                x_val, dy, line
            ));
        }

        result.push_str(suffix);
        result
    }

    /// Extract an XML attribute value by name.
    fn extract_attr<'a>(tag: &'a str, name: &str) -> &'a str {
        let needle = format!("{}=\"", name);
        if let Some(start) = tag.find(&needle) {
            let val = &tag[start + needle.len()..];
            if let Some(end) = val.find('"') {
                return &val[..end];
            }
        }
        ""
    }

    /// Word-wrap text at word boundaries, keeping lines under max_chars.
    fn word_wrap(text: &str, max_chars: usize) -> Vec<String> {
        let mut lines = Vec::new();
        let mut current_line = String::new();

        for word in text.split_whitespace() {
            if current_line.is_empty() {
                current_line = word.to_string();
            } else if current_line.len() + 1 + word.len() <= max_chars {
                current_line.push(' ');
                current_line.push_str(word);
            } else {
                lines.push(std::mem::take(&mut current_line));
                current_line = word.to_string();
            }
        }
        if !current_line.is_empty() {
            lines.push(current_line);
        }
        lines
    }
}

// ── Math rendering (LaTeX → typst+mitex → SVG → rasterize) ─────────────────

#[cfg(feature = "math")]
enum MathState {
    /// Background thread is rendering this formula
    Rendering,
    /// Rendered and ready to display
    Ready {
        texture: egui::TextureHandle,
        size: egui::Vec2,
        /// Baseline position as a fraction of image height from the top
        /// (0 = top, 1 = bottom). Used to align inline math to the text baseline.
        baseline_ratio: f32,
    },
    /// Rendering failed - show styled fallback
    Error(String),
}

#[cfg(feature = "math")]
struct MathRenderResult {
    hash: u64,
    result: Result<MathRendered, String>,
}

#[cfg(feature = "math")]
struct MathRendered {
    image: egui::ColorImage,
    size: egui::Vec2,
    /// Baseline position as a fraction of image height from the top.
    baseline_ratio: f32,
}

#[cfg(feature = "math")]
struct MathJob {
    hash: u64,
    latex: String,
    is_inline: bool,
    fg: egui::Color32,
    bg: egui::Color32,
    /// Resolved point size. Travels with the job because the worker thread has
    /// no `Ui` to ask, and must match the size that produced `hash`.
    size_pt: f32,
    result_tx: mpsc::Sender<MathRenderResult>,
}

#[cfg(feature = "math")]
#[derive(Debug, Eq, PartialEq)]
enum MathEnqueueStatus {
    Queued,
    Full,
    Disconnected,
}

#[cfg(feature = "math")]
fn start_math_workers(worker_count: usize, queue_capacity: usize) -> mpsc::SyncSender<MathJob> {
    let (tx, rx) = mpsc::sync_channel::<MathJob>(queue_capacity);
    let rx = Arc::new(StdMutex::new(rx));
    for worker in 0..worker_count {
        let rx = Arc::clone(&rx);
        if std::thread::Builder::new()
            .name(format!("markdown-math-{worker}"))
            .spawn(move || loop {
                let job = match rx.lock() {
                    Ok(receiver) => match receiver.recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                let result =
                    render_math_formula(&job.latex, job.is_inline, job.fg, job.bg, job.size_pt);
                let _ = job.result_tx.send(MathRenderResult {
                    hash: job.hash,
                    result,
                });
            })
            .is_err()
        {
            break;
        }
    }
    tx
}

#[cfg(feature = "math")]
fn enqueue_math_job(sender: &mpsc::SyncSender<MathJob>, job: MathJob) -> MathEnqueueStatus {
    match sender.try_send(job) {
        Ok(()) => MathEnqueueStatus::Queued,
        Err(mpsc::TrySendError::Full(_)) => MathEnqueueStatus::Full,
        Err(mpsc::TrySendError::Disconnected(_)) => MathEnqueueStatus::Disconnected,
    }
}

/// Shared bounded worker pool. Formula compilation is CPU-heavy, so creating
/// a fresh OS thread for every formula adds avoidable latency and memory use.
#[cfg(feature = "math")]
static MATH_JOB_TX: LazyLock<mpsc::SyncSender<MathJob>> =
    LazyLock::new(|| start_math_workers(math_concurrency(), 64));

/// Typst preamble defining mitex helper functions needed to compile mitex output.
/// These map mitex's custom function names to standard Typst math functions.
#[cfg(feature = "math")]
const MITEX_PREAMBLE: &str = r#"
#let mitexmathbf(it) = math.bold(math.upright(it))
#let mitexsqrt(..args) = {
  if args.pos().len() == 1 { $sqrt(#args.pos().at(0))$ }
  else if args.pos().len() == 2 { $root(#args.pos().at(0), #args.pos().at(1))$ }
}
#let mitexdisplay(it) = math.display(it)
#let mitexinline(it) = math.inline(it)
#let mitexscript(it) = math.script(it)
#let mitexsscript(it) = math.sscript(it)
#let mitexbold(it) = math.bold(math.upright(it))
#let mitexupright(it) = math.upright(it)
#let mitexitalic(it) = math.italic(it)
#let mitexsans(it) = math.sans(it)
#let mitexnot(it) = math.cancel(angle: 20deg, it)
#let mitexlabel(it) = none
#let mitexcaption(it) = none
#let pmatrix = math.mat.with(delim: "(")
#let bmatrix = math.mat.with(delim: "[")
#let Bmatrix = math.mat.with(delim: "{")
#let vmatrix = math.mat.with(delim: "|")
#let Vmatrix = math.mat.with(delim: "‖")
#let aligned(..args) = args.pos().first()
#let gathered(..args) = args.pos().first()
#let mitexunderbrace(it) = math.underbrace(it)
#let mitexoverbrace(it) = math.overbrace(it)
#let stackrel(top, base) = math.attach(base, t: top)
#let overset(top, base) = math.attach(base, t: top)
#let textmath(it) = text(it)
#let textbf(it) = text(weight: "bold", it)
#let textit(it) = text(style: "italic", it)
#let textrm(it) = text(it)
// amsmath named operators emitted by mitex's standard command specification.
#let operatorname(it) = math.op(math.upright(it))
#let operatornamewithlimits(it) = math.op(limits: true, math.upright(it))
// Fixed delimiter sizes from MiTeX's standard LaTeX spec, including l/m/r aliases.
#let big = math.lr.with(size: 1.2em)
#let Big = math.lr.with(size: 1.8em)
#let bigg = math.lr.with(size: 2.4em)
#let Bigg = math.lr.with(size: 3em)
// amsmath fraction/box/spacing commands mitex emits but does not map to typst:
//   \tfrac/\dfrac -> tfrac(..)/dfrac(..), \boxed -> boxed(..), \! -> negthinspace
#let tfrac(num, denom) = math.inline(math.frac(num, denom))
#let dfrac(num, denom) = math.display(math.frac(num, denom))
#let boxed(it) = box(stroke: 0.6pt, inset: (x: 4pt, y: 3pt), $it$)
#let negthinspace = h(-0.16667em)
// The rest of what MiTeX's standard.typ (mitex 0.2.4) defines in its own scope,
// ported from its handlers; `every_mitex_command_resolves` renders every command
// in the spec. Deviations from MiTeX are noted where they are made.
#let mitex-tex-str(tex) = if tex.has("children") {
  tex.children
    .filter(it => it != [ ] and it != [#math.zws])
    .map(it => it.at("text", default: ""))
    .sum(default: "")
} else { tex.at("text", default: "") }
// Math classes. MiTeX gives \mathop the unary class; LaTeX's \mathop is a large
// operator, which takes limits in display style.
#let mathbin(it) = math.class("binary", it)
#let mathclose(it) = math.class("closing", it)
#let mathinner(it) = math.class("fence", it)
#let mathop(it) = math.class("large", it)
#let mathopen(it) = math.class("opening", it)
#let mathord(it) = math.class("normal", it)
#let mathpunct(it) = math.class("punctuation", it)
#let mathrel(it) = math.class("relation", it)
// Phantoms and zero-width boxes.
#let phantom(it) = hide(it)
#let hphantom(it) = box(height: 0pt, hide(it))
// A zero-width box gives its content no room, so MiTeX's \vphantom and \mathclap
// wrapped wide content onto several lines (a \vphantom 279pt tall for one line
// of 27pt). The hidden content gets a wide box of its own instead; a box lays
// math out in text style, so in display style \vphantom{\frac{a}{b}} is the
// height of an inline fraction. Typst cannot centre math over a zero width
// without such a box, so \mathclap keeps its content at full width. A zero
// width would also be wrong here: a clapped subscript at a formula's edge would
// put ink outside the frame, and the rasterized image (no horizontal padding
// for inline formulas) would cut it off.
#let vphantom(it) = box(width: 0pt, hide(box(width: 10000pt, it)))
#let mathclap(it) = it
#let hbox(it) = it
// LaTeX's \fbox pads its content by \fboxsep (3pt); MiTeX's box has none.
#let fbox(it) = box(stroke: 0.5pt, inset: 3pt, $it$)
// Fractions and binomials.
#let cfrac(num, denom) = math.display(math.frac(num, denom))
#let dbinom(n, k) = math.display(math.binom(n, k))
#let tbinom(n, k) = math.inline(math.binom(n, k))
#let atop(a, b) = math.mat(delim: none, (a,), (b,))
#let mitexbrace(n, k) = math.mat(delim: "{", (n,), (k,)) // see MITEX_NAME_FIXES
#let brack(n, k) = math.mat(delim: "[", (n,), (k,))
// Cancel. LaTeX's \xcancel is a cross; MiTeX draws a single stroke.
#let xcancel(it) = math.cancel(cross: true, it)
#let bcancel(it) = math.cancel(inverted: true, it)
#let sout(it) = math.cancel(angle: 90deg, it)
// Accents.
#let mathring(it) = math.circle(it)
#let overgroup(it) = math.accent(it, "\u{0311}")
#let undergroup(it) = math.accent(it, "\u{032e}")
#let overleftharpoon(it) = math.accent(it, "\u{20d0}")
#let overrightharpoon(it) = math.accent(it, "\u{20d1}")
#let overleftrightarrow(it) = math.accent(it, "\u{20e1}")
#let overlinesegment(it) = math.accent(it, "\u{20e9}")
#let underbar(it) = math.underline(it)
#let mitexoverbracket(it) = math.limits(math.overbracket(it))
#let mitexunderbracket(it) = math.limits(math.underbracket(it))
// Limits and stacking.
#let underset(sub, base) = math.attach(math.limits(base), b: sub)
#let substack(it) = it
#let smallint = math.inline(sym.integral)
// Modulo, spacing and raising. Lengths arrive as math content (`1 e m`).
#let pmod(it) = $quad (mod thick it)$
#let pod(it) = $quad (it)$
#let hspace(it) = h(eval(mitex-tex-str(it)))
#let vspace(it) = v(eval(mitex-tex-str(it)))
#let raisebox(dist, it) = text(baseline: -eval(mitex-tex-str(dist)), it)
#let enspace = h(0.5em)
#let negthinmedspace = h(-3/18 * 1em)
#let negmedspace = h(-4/18 * 1em)
#let negthickspace = h(-5/18 * 1em)
// Braket notation and sets (`mitexset`: `set` is a Typst keyword, see MITEX_NAME_FIXES).
#let bra(it) = $angle.l it|$
#let Bra(it) = $lr(angle.l it|)$
#let ket(it) = $|it angle.r$
#let Ket(it) = $lr(|it angle.r)$
#let braket(it) = $angle.l it angle.r$
#let Braket(it) = $lr(angle.l it angle.r)$
#let mitexset(it) = $\{it\}$
#let Set(it) = $lr(\{it\})$
#let middle(it) = math.mid(it)
// Colour. A formula is drawn as one-colour ink in the theme's text colour
// (render_math_formula composites by alpha), so a colour cannot show, and a
// filled \colorbox would cover its own content: keep the content, drop the colour.
#let mitexcolor(color, ..body) = body.pos().sum(default: none)
#let colortext(color, body) = body
#let colorbox(color, body) = body
// Font styles.
#let mitexcal(..args) = math.cal(args.pos().sum(default: none))
#let mitexfrak(..args) = math.frak(args.pos().sum(default: none))
#let mitexmono(..args) = math.mono(args.pos().sum(default: none))
#let textsf(it) = math.sans(it)
#let texttt(it) = math.mono(it)
#let textup(it) = math.upright(it)
#let textmd(it) = it
#let textnormal(it) = it
// Named operators and symbols.
#let arctg = math.op("arctg")
#let arcctg = math.op("arcctg")
#let ch = math.op("ch")
#let cosec = math.op("cosec")
#let cotg = math.op("cotg")
#let cth = math.op("cth")
#let sh = math.op("sh")
#let th = math.op("th")
#let argmax = math.op("arg\u{2009}max", limits: true)
#let argmin = math.op("arg\u{2009}min", limits: true)
#let injlim = math.op("inj\u{2009}lim", limits: true)
#let projlim = math.op("proj\u{2009}lim", limits: true)
#let plim = math.op("plim", limits: true)
#let thickapprox = math.bold(sym.approx)
#let thicksim = math.bold(sym.tilde.op)
#let varGamma = math.italic(sym.Gamma)
#let varDelta = math.italic(sym.Delta)
#let varTheta = math.italic(sym.Theta)
#let varLambda = math.italic(sym.Lambda)
#let varXi = math.italic(sym.Xi)
#let varPi = math.italic(sym.Pi)
#let varSigma = math.italic(sym.Sigma)
#let varUpsilon = math.italic(sym.Upsilon)
#let varPhi = math.italic(sym.Phi)
#let varPsi = math.italic(sym.Psi)
#let varOmega = math.italic(sym.Omega)
#let TeX = math.upright("TeX")
#let LaTeX = math.upright("LaTeX")
#let KaTeX = math.upright("KaTeX")
// References and citations cannot resolve inside one formula; LaTeX prints the
// same marks for an undefined label or citation.
#let mitexref(..args) = "??"
#let mitexcite(..args) = "[?]"
// Extensible arrows. MiTeX draws them with the xarrow package, which this
// engine cannot download; stretch the arrow to its label instead, 1em longer
// as in LaTeX. Only the short arrows stretch: New Computer Modern Math has no
// extensible form of the long ones (arrow.r.long stays 22pt under any label).
#let mitex-xarrow(arrow, label) = math.attach(math.stretch(arrow, size: 100% + 1em), t: label)
#let xrightarrow(label) = mitex-xarrow(sym.arrow.r, label)
#let xleftarrow(label) = mitex-xarrow(sym.arrow.l, label)
#let xLeftarrow(label) = mitex-xarrow(sym.arrow.l.double, label)
#let xRightarrow(label) = mitex-xarrow(sym.arrow.r.double, label)
#let xleftrightarrow(label) = mitex-xarrow(sym.arrow.l.r, label)
#let xLeftrightarrow(label) = mitex-xarrow(sym.arrow.l.r.double, label)
#let xhookleftarrow(label) = mitex-xarrow(sym.arrow.l.hook, label)
#let xhookrightarrow(label) = mitex-xarrow(sym.arrow.r.hook, label)
#let xtwoheadleftarrow(label) = mitex-xarrow(sym.arrow.l.twohead, label)
#let xtwoheadrightarrow(label) = mitex-xarrow(sym.arrow.r.twohead, label)
#let xleftharpoonup(label) = mitex-xarrow(sym.harpoon.lt, label)
#let xrightharpoonup(label) = mitex-xarrow(sym.harpoon.rt, label)
#let xleftharpoondown(label) = mitex-xarrow(sym.harpoon.lb, label)
#let xrightharpoondown(label) = mitex-xarrow(sym.harpoon.rb, label)
#let xleftrightharpoons(label) = mitex-xarrow(sym.harpoons.ltrb, label)
#let xrightleftharpoons(label) = mitex-xarrow(sym.harpoons.rtlb, label)
#let xtofrom(label) = mitex-xarrow(sym.arrows.rl, label)
#let xmapsto(label) = mitex-xarrow(sym.arrow.r.bar, label)
#let xlongequal(label) = mitex-xarrow(sym.eq, label)
// Environments. Arguments arrive named (`arg0:`), rows as arrays.
#let matrix = math.mat.with(delim: none)
#let smallmatrix(..args) = math.inline(math.mat(delim: none, ..args))
// amsmath's cases puts a quad between its columns (`@{}l@{\quad}l@{}`); Typst's
// cases takes `&` as an alignment point only, so the columns touched.
#let mitex-cases-row(row) = if repr(row.func()) == "sequence" {
  row.children.map(c => if repr(c.func()) == "align-point" { c + h(1em) } else { c }).join()
} else { row }
#let cases(..args) = math.cases(..args.named(), ..args.pos().map(mitex-cases-row))
#let rcases(..args) = math.cases(reverse: true, ..args.named(), ..args.pos().map(mitex-cases-row))
#let alignedat(arg0: none, ..args) = args.pos().first()
#let mitexarray(arg0: none, ..args) = {
  let cols = if arg0 == none { "l" } else { mitex-tex-str(arg0) }
  let first = cols.clusters().find(c => c in ("l", "c", "r"))
  let align = (l: left, c: center, r: right).at(if first == none { "l" } else { first })
  math.mat(delim: none, align: align, ..args)
}
"#;

/// Names MiTeX 0.2.4 emits that Typst 0.14 cannot take, as
/// `(command, emitted, replacement)`. `set` is a Typst keyword, so no `#let`
/// can define it; `brace` is a Typst symbol, so `\brace` compiled to a stray
/// `{` before its arguments; the others are symbols Typst renamed. Passing a
/// spec with fixed aliases does not help: `convert_math` parses with the spec
/// it is given but names commands from its built-in one (mitex 0.2.4,
/// `convert_inner`), so the names are rewritten in its output.
#[cfg(feature = "math")]
const MITEX_NAME_FIXES: &[(&str, &str, &str)] = &[
    ("set", "set(", "mitexset("),
    ("brace", "brace(", "mitexbrace("),
    ("dashleftarrow", "arrow.l.dash", "arrow.l.dashed"),
    ("dashrightarrow", "arrow.r.dash", "arrow.r.dashed"),
    ("mho", "ohm.inv", "Omega.inv"),
];

/// Applies [`MITEX_NAME_FIXES`] to MiTeX's output. A name is replaced only
/// where it starts an identifier and is not followed by more of one, and never
/// inside a text block (`#textmath[...]`), where the words are the user's.
/// MiTeX escapes `(`, `[` and `]` in text and spaces out letters in math, so
/// `set(` and `brace(` cannot come from anything but the command itself.
#[cfg(feature = "math")]
fn fix_mitex_names(typst: &str) -> std::borrow::Cow<'_, str> {
    if !MITEX_NAME_FIXES
        .iter()
        .any(|(_, from, _)| typst.contains(from))
    {
        return std::borrow::Cow::Borrowed(typst);
    }
    let is_ident = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let mut out = String::with_capacity(typst.len() + 16);
    let mut text_depth = 0usize;
    let mut rest = typst;
    while let Some(c) = rest.chars().next() {
        let mut take = c.len_utf8();
        if c == '\\' {
            // An escaped character, copied with its backslash.
            take += rest[take..].chars().next().map_or(0, char::len_utf8);
        } else if text_depth > 0 {
            match c {
                '[' => text_depth += 1,
                ']' => text_depth -= 1,
                _ => {}
            }
        } else if c == '#' {
            // A code call; `#name[` opens a text block.
            let name_len = rest[1..]
                .find(|c: char| !is_ident(c))
                .unwrap_or(rest.len() - 1);
            if rest[1 + name_len..].starts_with('[') {
                take = 1 + name_len + 1;
                text_depth = 1;
            }
        } else if !out.ends_with(is_ident) {
            if let Some((_, from, to)) = MITEX_NAME_FIXES.iter().find(|(_, from, _)| {
                rest.starts_with(from)
                    && !(from.ends_with(is_ident) && rest[from.len()..].starts_with(is_ident))
            }) {
                out.push_str(to);
                rest = &rest[from.len()..];
                continue;
            }
        }
        out.push_str(&rest[..take]);
        rest = &rest[take..];
    }
    std::borrow::Cow::Owned(out)
}

/// System fonts, searched and loaded once, then reused for every formula.
///
/// The original code called `search_fonts_with(Default::default())` while
/// building a fresh engine *per formula*. That system-font disk scan dominated
/// math rendering — ~3.1 s/formula on a dev box with many fonts, so a doc with
/// hundreds of formulas took minutes. Searching once and reusing the loaded
/// `Vec<Font>` drops per-formula cost to tens of ms (~71× on a 30-formula
/// sample). `Font` is `Arc`-backed, so cloning the slice into each engine is
/// cheap and thread-safe (each render thread builds its own engine).
#[cfg(feature = "math")]
static MATH_FONTS: LazyLock<Vec<typst::text::Font>> = LazyLock::new(|| {
    // Load ONLY typst's embedded default fonts (New Computer Modern + NCM Math +
    // Libertinus Serif + DejaVu Sans Mono), which are compiled into the binary.
    // Math formulas only ever use these, so there's no need to scan or load the
    // system font set — doing so cost ~13 s of first-formula latency for fonts
    // no formula renders with. Embedded fonts load from memory in milliseconds.
    let mut searcher = typst_kit::fonts::Fonts::searcher();
    searcher
        .include_system_fonts(false)
        .include_embedded_fonts(true);
    let mut fonts: Vec<_> = searcher
        .search()
        .fonts
        .iter()
        .filter_map(|slot| slot.get())
        .collect();

    // `\text{...}` inside formulas can contain CJK prose. Typst's embedded
    // math fonts cover Latin and mathematical glyphs but not CJK, which would
    // otherwise render as identical tofu boxes. Ask fontconfig for one generic
    // Chinese sans-serif fallback and load only that file. This keeps startup
    // fast and portable across Linux distributions without hard-coding a Noto,
    // Source Han, WenQuanYi, or distro-specific font path/name.
    let fallback_path = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\n", "sans-serif:lang=zh-cn"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
        });
    if let Some(path) = fallback_path {
        if let Ok(data) = std::fs::read(path) {
            fonts.extend(typst::text::Font::iter(typst::foundations::Bytes::new(
                data,
            )));
        }
    }

    fonts
});

/// Number of formulas to render (and fonts to load) concurrently. typst
/// compilation is CPU-bound, so we cap at the core count (bounded to keep
/// transient memory reasonable on low-RAM machines).
#[cfg(feature = "math")]
fn math_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 6)
}

/// Force the one-time system-font search now (e.g. from a background thread at
/// startup) so the first rendered formula doesn't pay the full search latency.
#[cfg(feature = "math")]
pub fn warm_math_fonts() {
    LazyLock::force(&MATH_FONTS);
}

/// Find the math baseline within a rendered page, as a fraction of the page
/// height from the top. typst doesn't set a baseline on the *page* frame, but
/// the frame *contains* positioned glyph runs and a run's y-position is its
/// baseline. The base-size symbols of an equation sit on the equation baseline
/// (super/subscripts are smaller and offset), so we take the y of the
/// largest-font-size text run. Recurses into transformed groups.
#[cfg(feature = "math")]
fn math_baseline_ratio(page: &typst::layout::Page) -> f32 {
    let h = page.frame.height().to_pt();
    if h <= 0.0 {
        return 0.8;
    }

    // Preferred: typst sets a real baseline on the inline equation's own frame.
    // The page frame doesn't carry it, but a nested group's frame does — find the
    // first frame with an explicit baseline and use it (plus its y offset).
    fn find_baseline(frame: &typst::layout::Frame, y_off: f64) -> Option<f64> {
        if frame.has_baseline() {
            return Some(y_off + frame.baseline().to_pt());
        }
        for (pos, item) in frame.items() {
            if let typst::layout::FrameItem::Group(g) = item {
                let gy = y_off + pos.y.to_pt() + g.transform.ty.to_pt();
                if let Some(b) = find_baseline(&g.frame, gy) {
                    return Some(b);
                }
            }
        }
        None
    }
    if let Some(b) = find_baseline(&page.frame, 0.0) {
        return (b / h).clamp(0.0, 1.0) as f32;
    }

    // Fallback (block equations / no baseline set): average the baselines of the
    // largest-font text runs. A single symbol gives its own baseline; a fraction
    // (numerator + denominator, same size, above and below the bar) averages to
    // the axis so it straddles the text line.
    fn collect(frame: &typst::layout::Frame, y_off: f64, runs: &mut Vec<(f64, f64)>) {
        for (pos, item) in frame.items() {
            let y = y_off + pos.y.to_pt();
            match item {
                // A root's sign or a sum's is set by its middle, not on the
                // line (md-viewer devlog 265).
                typst::layout::FrameItem::Text(t)
                    if t.text.chars().all(|c| {
                        matches!(c, '\u{220F}'..='\u{2211}' | '\u{221A}'..='\u{221C}' | '\u{222B}'..='\u{2233}')
                    }) => {}
                typst::layout::FrameItem::Text(t) => runs.push((t.size.to_pt(), y)),
                typst::layout::FrameItem::Group(g) => {
                    collect(&g.frame, y + g.transform.ty.to_pt(), runs);
                }
                _ => {}
            }
        }
    }
    let mut runs = Vec::new();
    collect(&page.frame, 0.0, &mut runs);
    let max_sz = runs.iter().fold(0.0f64, |m, &(s, _)| m.max(s));
    let base: Vec<f64> = runs
        .iter()
        .filter(|&&(s, _)| s > max_sz - 0.01)
        .map(|&(_, y)| y)
        .collect();
    if base.is_empty() {
        return 0.8;
    }
    (base.iter().sum::<f64>() / base.len() as f64 / h).clamp(0.0, 1.0) as f32
}

/// How much larger than TeX sets them the parts of an inline fraction are.
#[cfg(feature = "math")]
const INLINE_FRACTION_SCALE: f32 = 1.2;

/// Compile a LaTeX formula to a typst page: MiTeX converts it, typst lays it
/// out with the embedded fonts, and the page is padded so ink outside the
/// layout bounds (accents, limits, descenders) is kept.
#[cfg(feature = "math")]
fn math_page(latex: &str, is_inline: bool, size_pt: f32) -> Result<typst::layout::Page, String> {
    // 0. Decode common HTML entities that OCR/conversion tools may leave in math
    let latex = latex
        .replace("&#124;", "|")
        .replace("&#x26;", "&")
        .replace("&#38;", "&")
        .replace("&#x3C;", "<")
        .replace("&#60;", "<")
        .replace("&#x3E;", ">")
        .replace("&#62;", ">")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">");

    // 1. Convert LaTeX → Typst math via mitex
    let typst_math = mitex::convert_math(&latex, None).map_err(|e| format!("mitex: {e}"))?;
    let typst_math = fix_mitex_names(&typst_math);

    // 2. Build Typst source — render with transparent background so we get a clean
    // alpha mask, then composite with egui colors in the pixel loop below.
    // Inline: no horizontal margin — the surrounding text already provides word
    // spacing, so a baked-in x-margin would double the gap around short symbols
    // (`$w$`, `$z$`) and read as "weird spacing". Keep a little vertical margin
    // so glyph extents (e.g. accents, descenders) aren't clipped.
    // Inline vs display style. Whitespace inside `$ … $` makes typst render a
    // *block* equation (displaystyle: bigger operators, centered, no inline
    // baseline). `$…$` with no surrounding whitespace is *inline* (textstyle:
    // correctly-sized for running text, and the equation carries a baseline we
    // can read back). Use inline for `$…$` formulas, block for `$$…$$`.
    let equation = if is_inline {
        format!("${typst_math}$")
    } else {
        format!("$ {typst_math} $")
    };

    // A fraction in running text sets its parts at 70 % and the parts of one
    // inside it, or in an exponent, at 50 %. MiTeX calls `frac` by name, so this
    // takes its place; the bar stays on the formula's axis. The size is absolute,
    // or fractions inside each other would grow with every level (devlog 255).
    let inline_frac = if is_inline {
        format!(
            "#let frac(num, denom) = math.frac(text(size: {0}pt, num), text(size: {0}pt, denom))",
            size_pt * INLINE_FRACTION_SCALE
        )
    } else {
        String::new()
    };

    let source = format!(
        r#"{preamble}
{inline_frac}
#set page(width: auto, height: auto, margin: 0pt, fill: none)
#set text(size: {size_pt}pt, fill: black)
{equation}"#,
        preamble = MITEX_PREAMBLE,
        equation = equation,
        size_pt = size_pt,
    );

    // 3. Compile with typst. Reuse the embedded fonts (see MATH_FONTS) instead
    // of re-scanning the font directories per formula.
    let engine = typst_as_lib::TypstEngine::builder()
        .main_file(source)
        .fonts(MATH_FONTS.iter().cloned())
        .build();

    let result = engine.compile::<typst::layout::PagedDocument>();
    let doc = result.output.map_err(|e| format!("typst: {e}"))?;

    let mut page = doc.pages.first().ok_or("typst: no pages")?.clone();

    // Auto-sized Typst pages collapse to layout bounds, but math glyph ink can
    // extend beyond those bounds. Expand and translate the vector frame before
    // rasterization so fractions, limits, accents, and descenders are retained.
    let (pad_left, pad_top, pad_right, pad_bottom) = if is_inline {
        (
            typst::layout::Abs::zero(),
            typst::layout::Abs::pt(6.0),
            typst::layout::Abs::zero(),
            typst::layout::Abs::pt(f64::from(INLINE_MATH_ROOM_BELOW)),
        )
    } else {
        (
            typst::layout::Abs::pt(8.0),
            typst::layout::Abs::pt(6.0),
            typst::layout::Abs::pt(8.0),
            typst::layout::Abs::pt(6.0),
        )
    };
    let original_size = page.frame.size();
    page.frame
        .translate(typst::layout::Point::new(pad_left, pad_top));
    page.frame.set_size(typst::layout::Size::new(
        original_size.x + pad_left + pad_right,
        original_size.y + pad_top + pad_bottom,
    ));
    Ok(page)
}

/// A formula as SVG for the HTML export: black ink becomes `currentColor`, so
/// it takes the page's text colour. Also returns the SVG's height and its
/// baseline as a fraction of that height from the top, for aligning an inline
/// formula with the text around it.
#[cfg(feature = "math")]
pub fn math_svg(latex: &str, is_inline: bool, size_pt: f32) -> Result<(String, f32, f32), String> {
    let page = math_page(latex, is_inline, size_pt)?;
    let height = page.frame.height().to_pt() as f32;
    let baseline = math_baseline_ratio(&page);
    let svg = typst_svg::svg(&page)
        .replace("fill=\"#000000\"", "fill=\"currentColor\"")
        .replace("stroke=\"#000000\"", "stroke=\"currentColor\"");
    Ok((svg, height, baseline))
}

/// Render a LaTeX math formula: convert via mitex, compile via typst, rasterize directly.
#[cfg(feature = "math")]
fn render_math_formula(
    latex: &str,
    is_inline: bool,
    fg: egui::Color32,
    bg: egui::Color32,
    size_pt: f32,
) -> Result<MathRendered, String> {
    let page = math_page(latex, is_inline, size_pt)?;

    let baseline_ratio = math_baseline_ratio(&page);

    // 4. Render directly to pixels via typst-render (no SVG intermediary)
    let pixel_per_pt = 3.0_f32;
    let pixmap = typst_render::render(&page, pixel_per_pt);

    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    if w == 0 || h == 0 {
        return Err("Empty render".into());
    }

    // Transparent background: typst-render outputs premultiplied RGBA.
    // The alpha channel cleanly separates "ink" from "no ink".
    // We boost alpha via pow(0.6) so thin strokes (like numerals) appear
    // more solid, and give the ink the foreground colour at that alpha.
    //
    // The image stays transparent where there is no ink: egui blends it over
    // whatever lies under the formula. It used to be composited onto `bg`
    // (the page colour), which made every formula an opaque page-coloured box
    // on a striped table row (devlog 140). Over the page itself egui's
    // blending gives the same pixels the composite did.
    //
    // Alpha is a u8, so there are only 256 possible boosted values. Precompute
    // the colour for every alpha once (a 256-entry LUT) instead of running a
    // powf per pixel — the per-pixel loop was the single largest render cost
    // (~90 ms/formula, more on big display equations).
    let _ = bg;
    let mut lut = [egui::Color32::TRANSPARENT; 256];
    for (a, slot) in lut.iter_mut().enumerate() {
        if a >= 3 {
            let boosted = (a as f32 / 255.0).powf(0.6).min(1.0);
            *slot = egui::Color32::from_rgba_unmultiplied(
                fg.r(),
                fg.g(),
                fg.b(),
                (boosted * 255.0).round() as u8,
            );
        }
    }
    let pixels = pixmap.data();
    let colors: Vec<egui::Color32> = pixels.chunks_exact(4).map(|c| lut[c[3] as usize]).collect();

    let image = egui::ColorImage {
        size: [w, h],
        pixels: colors,
        source_size: egui::Vec2::new(w as f32, h as f32),
    };
    // Size in logical points (divide pixel size by scale)
    let size = egui::vec2(w as f32 / pixel_per_pt, h as f32 / pixel_per_pt);
    Ok(MathRendered {
        image,
        size,
        baseline_ratio,
    })
}

/// Return the rendered height of an inline formula once its asynchronous
/// raster is cached. Fixed-height containers can grow on the next repaint.
#[cfg(feature = "math")]
pub fn cached_inline_math_height(
    ui: &egui::Ui,
    cache: &CommonMarkCache,
    latex: &str,
    options: &CommonMarkOptions,
) -> Option<f32> {
    cached_inline_math_size(ui, cache, latex, options).map(|size| size.y)
}

/// Like [`cached_inline_math_height`], but returns the full painted size, so a
/// fixed-height container can tell whether a formula shares a row with its
/// neighbours.
#[cfg(feature = "math")]
pub fn cached_inline_math_size(
    ui: &egui::Ui,
    cache: &CommonMarkCache,
    latex: &str,
    options: &CommonMarkOptions,
) -> Option<egui::Vec2> {
    let hash = inline_math_hash(ui, latex, options);
    match cache.math_states.get(&hash) {
        Some(MathState::Ready { size, .. }) => Some(*size),
        _ => None,
    }
}

/// Key must match what the render pipeline stores (exact colors, like #92,
/// and the same point size — see `math_size_pt`).
#[cfg(feature = "math")]
fn inline_math_hash(ui: &egui::Ui, latex: &str, options: &CommonMarkOptions) -> u64 {
    math_cache_hash(
        latex,
        true,
        ui.visuals().text_color(),
        ui.visuals().panel_fill,
        math_size_pt(ui, options),
    )
}

/// Mark an inline formula as rendered at `size` without running the
/// renderer. Test-only: production code fills the cache from the render
/// workers.
#[cfg(feature = "math")]
#[doc(hidden)]
pub fn seed_inline_math_size_for_test(
    ui: &egui::Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    options: &CommonMarkOptions,
    size: egui::Vec2,
) {
    let hash = inline_math_hash(ui, latex, options);
    let texture = ui.ctx().load_texture(
        format!("math_test_{hash}"),
        egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT),
        egui::TextureOptions::LINEAR,
    );
    cache.math_states.insert(
        hash,
        MathState::Ready {
            texture,
            size,
            baseline_ratio: 0.8,
        },
    );
}

/// Public function to render math from the callback. Called from the `render_math_fn` closure.
/// Handles caching and background rendering following the mermaid pattern.
#[cfg(feature = "math")]
pub fn render_math(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    is_inline: bool,
    options: &CommonMarkOptions,
) {
    render_math_with_layout(ui, cache, latex, is_inline, options);
}

/// What a right-to-left paragraph needs to place an inline formula inside its
/// galley (#108): the texture and the box the left-to-right path would
/// allocate for it, or why there is none yet.
#[cfg(feature = "math")]
pub enum InlineMathPiece {
    /// Paint `texture` at `draw_size` at the top of a box `draw_size.y + lift`
    /// tall whose bottom sits on the line's bottom, as the left-to-right path
    /// does.
    Ready {
        texture: egui::TextureId,
        draw_size: egui::Vec2,
        lift: f32,
    },
    /// Still rendering; a repaint is scheduled.
    Pending,
    /// The formula failed to render, with the error.
    Error(String),
}

/// Poll and schedule an inline formula like [`render_math`] does, without
/// allocating anything, and report how to place it. `max_width` is the width
/// the formula is fitted to: the galley's wrap width, which the measuring and
/// painting passes share.
#[cfg(feature = "math")]
pub fn inline_math_piece(
    ui: &egui::Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    options: &CommonMarkOptions,
    max_width: f32,
) -> InlineMathPiece {
    let hash = prepare_math(ui, cache, latex, true, options);
    match cache.math_states.get(&hash) {
        Some(MathState::Ready {
            texture,
            size,
            baseline_ratio,
        }) => {
            let line_height = text_line_height(ui, options);
            let (draw_size, lift) =
                inline_math_geometry(ui, *size, *baseline_ratio, line_height, max_width.max(1.0));
            InlineMathPiece::Ready {
                texture: texture.id(),
                draw_size,
                lift,
            }
        }
        Some(MathState::Error(err)) => InlineMathPiece::Error(err.clone()),
        _ => {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            InlineMathPiece::Pending
        }
    }
}

/// The room for ink kept below an inline formula's own box in its picture.
#[cfg(feature = "math")]
const INLINE_MATH_ROOM_BELOW: f32 = 9.0;

/// The height of a line of prose, on the pixel grid as epaint puts it.
#[cfg(feature = "math")]
fn text_line_height(ui: &egui::Ui, options: &CommonMarkOptions) -> f32 {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let natural = ui.text_style_height(&egui::TextStyle::Body);
    let line = options.typography.resolve_line_height(size);
    let pixels = ui.ctx().pixels_per_point();
    (line.map_or(natural, |line| line.max(natural)) * pixels).round() / pixels
}

/// The size an inline formula is painted at and how far its box reaches below
/// it so that its baseline meets the text's (see the comment in
/// `render_math_with_layout`).
#[cfg(feature = "math")]
fn inline_math_geometry(
    ui: &egui::Ui,
    size: egui::Vec2,
    baseline_ratio: f32,
    line_height: f32,
    avail_w: f32,
) -> (egui::Vec2, f32) {
    // Where a line of the text around it has its baseline: laid out like that
    // text, whose letters stand in the middle of its line, not at its top
    // (md-viewer devlog 265).
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let format = egui::TextFormat {
        line_height: Some(line_height),
        valign: ui.text_valign(),
        ..egui::TextFormat::simple(font_id, egui::Color32::WHITE)
    };
    let line = ui
        .painter()
        .layout_job(egui::text::LayoutJob::single_section(
            "x".to_owned(),
            format,
        ));
    let baseline = line
        .rows
        .first()
        .and_then(|row| row.row.glyphs.first())
        .map_or(line_height * 0.7, |glyph| glyph.pos.y);
    let image_descent = (1.0 - baseline_ratio) * size.y;
    let mut lift = line_height - baseline - image_descent;
    // The text after a taller formula stands in the middle of the taller row.
    if size.y + lift > line_height {
        lift = size.y + line_height - 2.0 * (baseline + image_descent);
    }
    // Below zero, the empty room under the formula hangs below the line.
    let lift = lift.max(-INLINE_MATH_ROOM_BELOW);
    let fit_scale = (avail_w / size.x).min(1.0);
    (egui::vec2(size.x * fit_scale, size.y * fit_scale), lift)
}

/// Collect finished renders and start this formula's render if it is new.
/// Returns its cache key.
#[cfg(feature = "math")]
fn prepare_math(
    ui: &egui::Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    is_inline: bool,
    options: &CommonMarkOptions,
) -> u64 {
    let bg = ui.visuals().panel_fill;
    let fg = ui.visuals().text_color();
    let size_pt = math_size_pt(ui, options);

    let hash = math_cache_hash(latex, is_inline, fg, bg, size_pt);

    // Poll for completed background renders
    let mut received_any = false;
    while let Ok(result) = cache.math_rx.try_recv() {
        received_any = true;
        cache.math_rendering.remove(&result.hash);
        match result.result {
            Ok(rendered) => {
                let texture = ui.ctx().load_texture(
                    format!("math_{}", result.hash),
                    rendered.image,
                    egui::TextureOptions::LINEAR,
                );
                cache.math_states.insert(
                    result.hash,
                    MathState::Ready {
                        texture,
                        size: rendered.size,
                        baseline_ratio: rendered.baseline_ratio,
                    },
                );
            }
            Err(err) => {
                cache.math_states.insert(result.hash, MathState::Error(err));
            }
        }
    }
    // A render just finished, freeing a concurrency slot. Repaint immediately so
    // the next formula spawns now instead of waiting for the 100ms placeholder
    // tick — otherwise throughput is capped at slots-per-100ms, not render speed.
    if received_any {
        cache.mark_layout_changed();
        ui.ctx().request_repaint();
    }

    // First encounter: insert placeholder
    if !cache.math_states.contains_key(&hash) {
        cache.math_states.insert(hash, MathState::Rendering);
    }

    // Spawn if this formula is still waiting, isn't already being rendered, and
    // a concurrency slot is free. Multiple formulas render in parallel.
    if matches!(cache.math_states.get(&hash), Some(MathState::Rendering))
        && !cache.math_rendering.contains(&hash)
        && cache.math_rendering.len() < math_concurrency()
    {
        if spawn_math_render(hash, latex, is_inline, fg, bg, size_pt, cache)
            == MathEnqueueStatus::Full
        {
            // The shared queue is bounded. Retry promptly after workers have
            // had a chance to drain it instead of silently waiting for an
            // unrelated UI event to revisit this formula.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    hash
}

#[cfg(feature = "math")]
fn render_math_with_layout(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    is_inline: bool,
    options: &CommonMarkOptions,
) {
    let hash = prepare_math(ui, cache, latex, is_inline, options);

    // Display based on current state
    match cache.math_states.get(&hash) {
        Some(MathState::Rendering) => {
            if is_inline {
                // Inline: small placeholder
                ui.spinner();
            } else {
                // Display: placeholder box
                let w = ui.available_width().min(400.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 40.0), egui::Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter()
                        .rect_filled(rect, 4.0, ui.visuals().faint_bg_color);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Rendering formula\u{2026}",
                        egui::FontId::proportional(12.0),
                        ui.visuals().text_color().gamma_multiply(0.5),
                    );
                }
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        Some(MathState::Ready {
            texture,
            size,
            baseline_ratio,
        }) => {
            let sized_texture = egui::load::SizedTexture::new(texture.id(), *size);
            if is_inline {
                // Align the formula's own baseline to the text baseline. Inline
                // content lays out bottom-aligned, so by default the image bottom
                // sits at the line bottom and the formula's baseline (at a
                // shape-dependent height inside the image — `baseline_ratio` from
                // `math_baseline_ratio`) lands wherever.
                //
                // To raise the baseline by `lift` we DON'T paint the image shifted
                // outside its allocated box (that gets clipped in dense paragraphs
                // — the "cut off" bug). Instead we allocate a box that is `lift`
                // taller and paint the image at its TOP, leaving transparent
                // padding below. Bottom-alignment then drops the padding to the
                // line bottom and lifts the formula's baseline by exactly `lift`,
                // while the image stays fully inside its box.
                //
                // `inline_math_geometry` computes this.
                //
                // Wide formulas must not lay out past the reading column: an
                // unwrapped inline image wider than the remaining space expands
                // the enclosing ui's max_rect to the pane, which lets later
                // main-wrap flow rows drift past the column, and the image
                // itself clips at the pane edge. Fit the formula to the
                // recorded column width — NOT the ambient width: the bootstrap
                // and slice passes see different ambient widths (scrollbar
                // allowance, flow indents), and a fit derived from the ambient
                // makes the same formula taller in one pass than the other, so
                // the slice's tail drifts from the measured extent and the
                // scroll bottom flickers.
                let avail_w = options.max_width(ui).max(1.0);
                let line_height = text_line_height(ui, options);
                let (draw_size, lift) =
                    inline_math_geometry(ui, *size, *baseline_ratio, line_height, avail_w);
                let sized_texture = egui::load::SizedTexture::new(texture.id(), draw_size);
                let img = egui::Image::new(egui::ImageSource::Texture(sized_texture));
                // At least a line high, so that a table cell, which centres
                // what is lower than its row, puts it on the line too.
                let height = (draw_size.y + lift).max(line_height);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(draw_size.x, height), egui::Sense::hover());
                let top = egui::pos2(rect.left(), rect.bottom() - lift - draw_size.y);
                img.paint_at(ui, egui::Rect::from_min_size(top, draw_size));
            } else {
                // No `add_space` around this (#236). The enclosing ui is a
                // horizontal wrapping layout, so the 8 px gaps that used to
                // sit here were horizontal, never vertical: the leading one
                // shifted the formula 4 px off-center, and the trailing one
                // pushed the ui's right edge 8 px past the column, so every
                // later paragraph wrapped against that wider edge. Vertical
                // separation comes from the `newline` calls around the
                // `DisplayMath` event.
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::new(egui::ImageSource::Texture(sized_texture))
                            .fit_to_original_size(1.0)
                            .max_width(ui.available_width()),
                    );
                });
            }
        }
        Some(MathState::Error(err_msg)) => {
            // Styled fallback: show LaTeX source in a colored box
            let frame = egui::Frame::new()
                .inner_margin(4.0)
                .corner_radius(2.0)
                .fill(ui.visuals().faint_bg_color);
            frame.show(ui, |ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("LaTeX error: {err_msg}"),
                );
                ui.monospace(latex);
            });
        }
        None => unreachable!(),
    }
}

#[cfg(feature = "math")]
fn math_cache_hash(
    latex: &str,
    is_inline: bool,
    fg: egui::Color32,
    bg: egui::Color32,
    size_pt: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    latex.hash(&mut hasher);
    is_inline.hash(&mut hasher);
    fg.hash(&mut hasher);
    bg.hash(&mut hasher);
    // Quantized to 0.01 pt: the rendered bitmap differs at any size the eye can
    // tell apart, but per-frame float resolution of the body height must not
    // spawn a fresh typst compile every paint.
    ((size_pt * 100.0).round() as i64).hash(&mut hasher);
    hasher.finish()
}

/// Point size to render formulas at, given the ui's Body style and the
/// configured scale.
///
/// Kept in one place because the render path and the height-lookup path
/// compute the cache key independently — if they disagree by so much as a
/// rounding step, the lookup misses a key that was just stored.
pub fn math_size_pt(ui: &egui::Ui, options: &CommonMarkOptions) -> f32 {
    let body = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map(|f| f.size)
        .unwrap_or(16.0);
    (body * options.math_scale).max(1.0)
}

#[cfg(feature = "math")]
fn spawn_math_render(
    hash: u64,
    latex: &str,
    is_inline: bool,
    fg: egui::Color32,
    bg: egui::Color32,
    size_pt: f32,
    cache: &mut CommonMarkCache,
) -> MathEnqueueStatus {
    let job = MathJob {
        hash,
        latex: latex.to_owned(),
        is_inline,
        fg,
        size_pt,
        bg,
        result_tx: cache.math_tx.clone(),
    };
    let status = enqueue_math_job(&MATH_JOB_TX, job);
    match status {
        MathEnqueueStatus::Queued => {
            cache.math_rendering.insert(hash);
        }
        MathEnqueueStatus::Full => {}
        MathEnqueueStatus::Disconnected => {
            cache.math_states.insert(
                hash,
                MathState::Error("math renderer workers are unavailable".to_owned()),
            );
        }
    }
    status
}

#[cfg(not(feature = "better_syntax_highlighting"))]
impl CodeBlock {
    fn pre_syntax_highlighting(
        _cache: &mut CommonMarkCache,
        _options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        ui.style_mut().visuals.extreme_bg_color = ui.visuals().extreme_bg_color;
    }

    fn colours_by_thread(
        &self,
        _cache: &mut CommonMarkCache,
        _options: &CommonMarkOptions,
        _ui: &Ui,
        _key: u64,
        _style: u64,
        _code_line_height: Option<f32>,
    ) -> bool {
        false
    }

    fn syntax_highlighting(
        &self,
        _cache: &mut CommonMarkCache,
        _options: &CommonMarkOptions,
        extension: &str,
        ui: &Ui,
        text: &str,
        code_line_height: Option<f32>,
    ) -> egui::text::LayoutJob {
        simple_highlighting(ui, text, extension, code_line_height)
    }
}

#[cfg(feature = "better_syntax_highlighting")]
impl CodeBlock {
    fn pre_syntax_highlighting(
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        // The default themes sit on the app's own colour; a theme the reader
        // chose brings its background.
        let own_background =
            [DEFAULT_THEME_LIGHT, DEFAULT_THEME_DARK].contains(&options.curr_theme(ui));
        let curr_theme = cache.curr_theme(ui, options);
        let style = ui.style_mut();

        if let Some(background) = curr_theme.settings.background.filter(|_| !own_background) {
            style.visuals.extreme_bg_color = syntect_color_to_egui(background);
        }

        if let Some(color) = curr_theme.settings.selection_foreground {
            style.visuals.selection.bg_fill = syntect_color_to_egui(color);
        }
    }

    /// With `colour_code_ahead`: put the colours that are ready into the
    /// cache and ask for this block's, if it has none yet. Returns whether
    /// its colours are a thread's to work out.
    fn colours_by_thread(
        &self,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &Ui,
        key: u64,
        style: u64,
        code_line_height: Option<f32>,
    ) -> bool {
        if !options.colour_code_ahead || cfg!(target_arch = "wasm32") {
            return false;
        }
        while let Some((key, job)) = cache.code_colours.take() {
            cache.syntax_layouts.insert(key, job);
        }
        let Some(lang) = &self.lang else { return false };
        if cache.syntax_layouts.contains_key(&key) || cache.ps.find_syntax_by_token(lang).is_none()
        {
            return false;
        }
        let paint = cache.code_colours.paint(style, || {
            code_paint(&cache.ps, &cache.ts, options, ui, code_line_height)
        });
        let offscreen = code_block_is_offscreen(ui, &self.content, code_line_height);
        if offscreen {
            cache
                .code_colours
                .ahead(ui.ctx(), key, &self.content, lang, &paint);
            return true;
        }
        let offset = cache.current_scroll_offset;
        let Some(came) =
            (cache.code_colours).shown(ui.ctx(), key, &self.content, lang, &paint, offset)
        else {
            return false;
        };
        cache.syntax_layouts.extend(came);
        true
    }

    fn syntax_highlighting(
        &self,
        cache: &CommonMarkCache,
        options: &CommonMarkOptions,
        extension: &str,
        ui: &Ui,
        text: &str,
        code_line_height: Option<f32>,
    ) -> egui::text::LayoutJob {
        highlighted_job(cache, options, extension, ui, text, code_line_height)
    }
}

#[cfg(not(feature = "better_syntax_highlighting"))]
fn highlighted_job(
    _cache: &CommonMarkCache,
    _options: &CommonMarkOptions,
    extension: &str,
    ui: &Ui,
    text: &str,
    code_line_height: Option<f32>,
) -> egui::text::LayoutJob {
    simple_highlighting(ui, text, extension, code_line_height)
}

#[cfg(feature = "better_syntax_highlighting")]
fn highlighted_job(
    cache: &CommonMarkCache,
    options: &CommonMarkOptions,
    extension: &str,
    ui: &Ui,
    text: &str,
    code_line_height: Option<f32>,
) -> egui::text::LayoutJob {
    // By extension (`rs`) or by name (`rust`, `Python`), as the HTML
    // export's `highlight_code_html` does: an extension-only lookup left
    // ```rust and ```python to egui's plain highlighter (devlog 197).
    let paint = code_paint(&cache.ps, &cache.ts, options, ui, code_line_height);
    crate::code_colours::coloured(text, extension, &paint)
        .unwrap_or_else(|| simple_highlighting(ui, text, extension, code_line_height))
}

/// What the colours of a code block drawn in `ui` depend on.
#[cfg(feature = "better_syntax_highlighting")]
fn code_paint(
    syntaxes: &Arc<SyntaxSet>,
    themes: &ThemeSet,
    options: &CommonMarkOptions,
    ui: &Ui,
    line_height: Option<f32>,
) -> crate::code_colours::Paint {
    // The default themes' comments are too pale to read. A theme the reader
    // chose stays as its author made it.
    let own = [DEFAULT_THEME_LIGHT, DEFAULT_THEME_DARK].contains(&options.curr_theme(ui));
    crate::code_colours::Paint {
        syntaxes: Arc::clone(syntaxes),
        theme: Arc::new(theme_in_use(themes, ui, options).clone()),
        font: TextStyle::Monospace.resolve(ui.style()),
        line_height,
        readable_on: own.then(|| ui.visuals().extreme_bg_color),
    }
}

#[cfg(feature = "better_syntax_highlighting")]
fn theme_in_use<'a>(themes: &'a ThemeSet, ui: &Ui, options: &CommonMarkOptions) -> &'a Theme {
    themes
        .themes
        .get(options.curr_theme(ui))
        // Since we have called load_defaults, the default theme *should* always be available..
        .unwrap_or_else(|| &themes.themes[default_theme(ui)])
}

fn simple_highlighting(
    ui: &Ui,
    text: &str,
    extension: &str,
    code_line_height: Option<f32>,
) -> egui::text::LayoutJob {
    let mut job = egui_extras::syntax_highlighting::highlight(
        ui.ctx(),
        ui.style(),
        &egui_extras::syntax_highlighting::CodeTheme::from_style(ui.style()),
        text,
        extension,
    );
    // Apply code line height to all sections if configured
    if let Some(line_height) = code_line_height {
        for section in &mut job.sections {
            section.format.line_height = Some(line_height);
        }
    }
    job
}

/// Whether a code block starting at the cursor lies wholly outside the clip
/// rect, so its colors cannot be seen this frame.
///
/// Below the clip the answer is exact. Above it, the block's height is not
/// known before layout, so it is overestimated: twice the line count times the
/// line height, plus room for the frame. Underestimating would paint a block
/// that reaches into view without colors for one frame.
fn code_block_is_offscreen(ui: &Ui, text: &str, code_line_height: Option<f32>) -> bool {
    let clip = ui.clip_rect();
    let top = ui.cursor().top();
    if top > clip.bottom() {
        return true;
    }
    let line_height =
        code_line_height.unwrap_or_else(|| ui.text_style_height(&TextStyle::Monospace));
    let lines = text.lines().count().max(1) as f32;
    let generous_height = 2.0 * lines * line_height + 64.0;
    top + generous_height < clip.top()
}

fn plain_highlighting(ui: &Ui, text: &str, code_line_height: Option<f32>) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut format = egui::TextFormat::simple(
        TextStyle::Monospace.resolve(ui.style()),
        ui.style().visuals.text_color(),
    );
    // Apply code line height if configured
    if let Some(line_height) = code_line_height {
        format.line_height = Some(line_height);
    }
    job.append(text, 0.0, format);
    job
}

#[cfg(feature = "better_syntax_highlighting")]
fn syntect_color_to_egui(color: syntect::highlighting::Color) -> egui::Color32 {
    egui::Color32::from_rgb(color.r, color.g, color.b)
}

#[cfg(feature = "better_syntax_highlighting")]
fn default_theme(ui: &Ui) -> &str {
    if ui.style().visuals.dark_mode {
        DEFAULT_THEME_DARK
    } else {
        DEFAULT_THEME_LIGHT
    }
}

/// A cache used for storing content such as images.
pub struct CommonMarkCache {
    // Everything stored in `CommonMarkCache` must take into account that
    // the cache is for multiple `CommonMarkviewer`s with different source_ids.
    #[cfg(feature = "better_syntax_highlighting")]
    ps: Arc<SyntaxSet>,

    #[cfg(feature = "better_syntax_highlighting")]
    ts: ThemeSet,

    link_hooks: HashMap<String, bool>,

    scroll: HashMap<egui::Id, ScrollableCache>,

    /// Cached parsed markdown events to avoid re-parsing every frame.
    /// Keyed by a hash of the source text. Cleared when cache is reset.
    cached_events: Option<(u64, crate::pulldown::ParsedEvents)>,
    /// Source offsets of the blocks the renderer lays out right to left
    /// (#108). Set together with `cached_events`, so it always describes the
    /// event stream currently cached.
    rtl_block_starts: std::collections::HashSet<usize>,
    /// Source starts of the blockquotes whose first text starts with `[!`,
    /// which may be alerts. Set together with `cached_events`. They are laid
    /// out in one piece, the others a block at a time (devlog 136).
    alert_quote_starts: std::collections::HashSet<usize>,
    /// The `<details>` regions of the cached events (devlog 152). Set
    /// together with `cached_events`.
    details: std::sync::Arc<crate::details::DetailsMap>,
    /// The footnotes of the cached events (devlog 177). Set together with
    /// `cached_events`.
    footnotes: std::sync::Arc<FootnoteIndex>,
    /// What follows each piece of inline text without a space (devlog 243).
    /// Set together with `cached_events`.
    glue: HashMap<usize, Box<str>>,
    /// The reference last used to reach each footnote's definition, by
    /// label, so the definition's number leads back to it.
    footnote_refs_used: HashMap<String, usize>,
    /// See [`Self::set_footnotes_beside`].
    footnotes_beside: Vec<usize>,
    lit_footnote: Option<usize>,
    /// Where the blocks wider than the text are on screen.
    wide_blocks: Vec<egui::Rect>,
    last_wide_block: Option<egui::Rect>,
    lit_footnote_rect: Option<egui::Rect>,
    hovered_footnote: Option<usize>,
    /// Set when a footnote reference or a definition's number is clicked:
    /// the source byte to bring into view. Taken by the caller.
    footnote_jump: Option<usize>,
    /// The source start of the task marker (`[ ]`) clicked, until the app
    /// takes it.
    clicked_task: Option<usize>,
    /// The source byte of the text clicked in the last pass (devlog 241).
    text_click: Option<usize>,
    /// The rows of text of the last pass, with `text_places`.
    text_rows: Vec<crate::text_places::TextRow>,
    /// A button was down on the text in the last pass.
    text_pressed: bool,
    /// Where the last pass left the gap of `block_gap`, on screen.
    block_gap_rect: Option<egui::Rect>,
    /// The hooked link the pointer was on, recorded while it is drawn and
    /// taken by the caller ([`CommonMarkCache::take_hovered_link`]).
    hovered_link: Option<String>,
    /// The preview to show for a hooked link: its destination and text.
    link_preview: Option<(String, LinkPreview)>,
    /// Summary clicks of this frame, applied when the next frame starts so
    /// every pass of a frame sees one open or closed state: the egui temp
    /// data id that holds a region's state, and its new state.
    details_toggles: Vec<(egui::Id, bool)>,
    /// Fold All / Unfold All asked for this frame: every heading section
    /// closed (`false`) or opened (`true`) when the next pass starts.
    fold_all: Option<bool>,
    /// Fold choices to apply when the next pass starts (devlog 200): region
    /// keys and their open state, from [`CommonMarkCache::restore_fold_states`].
    fold_seed: Option<Vec<(u64, bool)>>,
    /// The reader's fold choices as of the last pass, only those that differ
    /// from the region's default, and the state digest they were taken at.
    fold_states: Vec<(u64, bool)>,
    fold_states_digest: Option<u64>,
    /// Tables parsed from the cached events, by table id, with the content
    /// hash they were parsed from. Emptied whenever the cached events change
    /// to another text, so it holds the current document's tables only.
    parsed_tables: HashMap<egui::Id, (u64, std::sync::Arc<crate::pulldown::ParsedTable>)>,

    /// Cached syntect LayoutJobs for code blocks, keyed by
    /// (content_hash, lang, theme_is_dark, mono_font_size).
    /// Avoids re-running syntect on every paint of an already-rendered block.
    /// Theme/zoom changes naturally key in new entries; old ones become dead
    /// weight until the cache is reset on file load.
    syntax_layouts: HashMap<u64, LayoutJob>,
    /// The colours other threads work out (`colour_code_ahead`).
    #[cfg(feature = "better_syntax_highlighting")]
    code_colours: crate::code_colours::CodeColours,
    pub(self) has_installed_loaders: bool,

    /// Stores the y-position of each header (by normalized title) for scroll navigation.
    /// Populated during rendering, cleared on content change.
    header_positions: HashMap<String, f32>,
    /// Current scroll offset, set before rendering to calculate content-relative positions.
    current_scroll_offset: f32,

    /// Byte ranges of search matches in the source content. Renderer paints a background
    /// color on overlapping text events. Sorted ascending by start.
    search_ranges: Vec<std::ops::Range<usize>>,
    /// Source ranges a reload changed (md-viewer devlog 157); a viewer
    /// paints a bar beside the blocks they touch, and an empty range marks
    /// where text was removed.
    change_marks: Vec<std::ops::Range<usize>>,
    /// Active match — gets a stronger highlight color.
    active_search_range: Option<std::ops::Range<usize>>,
    /// Content-relative y position recorded by the renderer when the active match
    /// is painted. Used by the app for precise scroll-into-view, since line-ratio
    /// estimates are unreliable in image-heavy documents.
    active_search_y: Option<f32>,

    /// Incremented whenever asynchronous content changes the document layout.
    layout_revision: u64,

    /// Mermaid diagram render states: content hash → rendering/ready/error
    #[cfg(feature = "mermaid")]
    mermaid_states: HashMap<u64, MermaidState>,

    /// Channel sender for background mermaid render results
    #[cfg(feature = "mermaid")]
    mermaid_tx: mpsc::Sender<MermaidRenderResult>,

    /// Channel receiver for background mermaid render results
    #[cfg(feature = "mermaid")]
    mermaid_rx: mpsc::Receiver<MermaidRenderResult>,

    /// Mermaid renderer instance (reused across renders)
    #[cfg(feature = "mermaid")]
    mermaid_renderer: merman::render::HeadlessRenderer,

    /// Set when a mermaid diagram is clicked, for the enlarged view
    #[cfg(feature = "mermaid")]
    clicked_mermaid: Option<crate::diagram::Diagram>,

    /// Set when a regular image is clicked (texture id + intrinsic size for lightbox).
    /// Texture lifetime is owned by egui's loader, so we only carry the id.
    clicked_image: Option<(egui::TextureId, egui::Vec2)>,

    /// The document's images, in order, and which of them was clicked: set
    /// with `clicked_image`, so the image viewer can step through them.
    clicked_image_gallery: Option<ImageGallery>,

    /// Last allocated size per ordinary image URI. Loader completion can
    /// replace a placeholder with a differently sized image.
    image_sizes: HashMap<String, egui::Vec2>,

    /// Remote images drawn as placeholders because remote loading is off.
    blocked_remote_images: HashSet<String>,
    /// Set when a remote-image placeholder is clicked; taken by the caller.
    remote_images_requested: bool,

    /// Hash of the diagram that currently has an active background thread.
    /// Only one diagram renders at a time so they appear top-to-bottom.
    #[cfg(feature = "mermaid")]
    mermaid_rendering: Option<u64>,

    /// Math formula render states: content hash → rendering/ready/error
    #[cfg(feature = "math")]
    math_states: HashMap<u64, MathState>,

    /// Channel sender for background math render results
    #[cfg(feature = "math")]
    math_tx: mpsc::Sender<MathRenderResult>,

    /// Channel receiver for background math render results
    #[cfg(feature = "math")]
    math_rx: mpsc::Receiver<MathRenderResult>,

    /// Hashes of formulas that currently have an active background render
    /// thread (bounded by `math_concurrency()`).
    #[cfg(feature = "math")]
    math_rendering: HashSet<u64>,
}

impl std::fmt::Debug for CommonMarkCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("CommonMarkCache");
        s.field("link_hooks", &self.link_hooks)
            .field("scroll", &self.scroll)
            .field("has_installed_loaders", &self.has_installed_loaders)
            .field("header_positions", &self.header_positions)
            .field("current_scroll_offset", &self.current_scroll_offset)
            .field("search_ranges_count", &self.search_ranges.len())
            .field("active_search_range", &self.active_search_range);
        #[cfg(feature = "mermaid")]
        s.field("mermaid_states_count", &self.mermaid_states.len());
        #[cfg(feature = "mermaid")]
        s.field("clicked_mermaid", &self.clicked_mermaid.is_some());
        s.field("clicked_image", &self.clicked_image.is_some());
        s.field("clicked_image_gallery", &self.clicked_image_gallery);
        #[cfg(feature = "math")]
        s.field("math_states_count", &self.math_states.len());
        s.finish()
    }
}

#[allow(clippy::derivable_impls)]
impl Default for CommonMarkCache {
    fn default() -> Self {
        #[cfg(feature = "mermaid")]
        let (mermaid_tx, mermaid_rx) = mpsc::channel();
        #[cfg(feature = "math")]
        let (math_tx, math_rx) = mpsc::channel();

        Self {
            #[cfg(feature = "better_syntax_highlighting")]
            ps: Arc::clone(&GLOBAL_SYNTAX_SET),
            #[cfg(feature = "better_syntax_highlighting")]
            ts: ThemeSet::load_defaults(),
            link_hooks: HashMap::new(),
            scroll: Default::default(),
            has_installed_loaders: false,
            header_positions: HashMap::new(),
            current_scroll_offset: 0.0,
            search_ranges: Vec::new(),
            change_marks: Vec::new(),
            active_search_range: None,
            active_search_y: None,
            layout_revision: 0,
            #[cfg(feature = "mermaid")]
            mermaid_states: HashMap::new(),
            #[cfg(feature = "mermaid")]
            mermaid_tx,
            #[cfg(feature = "mermaid")]
            mermaid_rx,
            #[cfg(feature = "mermaid")]
            mermaid_renderer: mermaid_renderer(),
            #[cfg(feature = "mermaid")]
            clicked_mermaid: None,
            clicked_image: None,
            clicked_image_gallery: None,
            image_sizes: HashMap::new(),
            blocked_remote_images: HashSet::new(),
            remote_images_requested: false,
            #[cfg(feature = "mermaid")]
            mermaid_rendering: None,
            #[cfg(feature = "math")]
            math_states: HashMap::new(),
            #[cfg(feature = "math")]
            math_tx,
            #[cfg(feature = "math")]
            math_rx,
            #[cfg(feature = "math")]
            math_rendering: HashSet::new(),
            cached_events: None,
            rtl_block_starts: Default::default(),
            alert_quote_starts: Default::default(),
            details: Default::default(),
            footnotes: Default::default(),
            glue: Default::default(),
            footnote_refs_used: HashMap::new(),
            footnotes_beside: Vec::new(),
            lit_footnote: None,
            wide_blocks: Vec::new(),
            last_wide_block: None,
            lit_footnote_rect: None,
            hovered_footnote: None,
            footnote_jump: None,
            clicked_task: None,
            text_click: None,
            text_rows: Vec::new(),
            text_pressed: false,
            block_gap_rect: None,
            hovered_link: None,
            link_preview: None,
            details_toggles: Vec::new(),
            fold_all: None,
            fold_seed: None,
            fold_states: Vec::new(),
            fold_states_digest: None,
            parsed_tables: HashMap::new(),
            syntax_layouts: HashMap::new(),
            #[cfg(feature = "better_syntax_highlighting")]
            code_colours: Default::default(),
        }
    }
}

impl CommonMarkCache {
    #[cfg(feature = "better_syntax_highlighting")]
    pub fn add_syntax_from_folder(&mut self, path: &str) {
        let mut builder = (*self.ps).clone().into_builder();
        let _ = builder.add_from_folder(path, true);
        self.ps = Arc::new(builder.build());
    }

    #[cfg(feature = "better_syntax_highlighting")]
    pub fn add_syntax_from_str(&mut self, s: &str, fallback_name: Option<&str>) {
        let mut builder = (*self.ps).clone().into_builder();
        let _ = SyntaxDefinition::load_from_str(s, true, fallback_name).map(|d| builder.add(d));
        self.ps = Arc::new(builder.build());
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Add more color themes for code blocks(.tmTheme files). Set the color theme with
    /// [`syntax_theme_dark`](CommonMarkViewer::syntax_theme_dark) and
    /// [`syntax_theme_light`](CommonMarkViewer::syntax_theme_light)
    pub fn add_syntax_themes_from_folder(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), syntect::LoadingError> {
        self.ts.add_from_folder(path)
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Add color theme for code blocks(.tmTheme files). Set the color theme with
    /// [`syntax_theme_dark`](CommonMarkViewer::syntax_theme_dark) and
    /// [`syntax_theme_light`](CommonMarkViewer::syntax_theme_light)
    pub fn add_syntax_theme_from_bytes(
        &mut self,
        name: impl Into<String>,
        bytes: &[u8],
    ) -> Result<(), syntect::LoadingError> {
        let mut cursor = std::io::Cursor::new(bytes);
        self.ts
            .themes
            .insert(name.into(), ThemeSet::load_from_reader(&mut cursor)?);
        Ok(())
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Add a color theme for code blocks that was already parsed, for
    /// example by [`parse_syntax_theme`] on another thread, so a theme file is
    /// read once however many caches use it.
    pub fn add_syntax_theme(&mut self, name: impl Into<String>, theme: SyntaxTheme) {
        self.ts.themes.insert(name.into(), theme);
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Whether this cache has a code color theme with this name. A name it
    /// lacks draws with the default theme.
    pub fn has_syntax_theme(&self, name: &str) -> bool {
        self.ts.themes.contains_key(name)
    }

    /// Take the clicked mermaid diagram (if any). Returns `Some` once per click.
    #[cfg(feature = "mermaid")]
    pub fn take_clicked_mermaid(&mut self) -> Option<crate::diagram::Diagram> {
        self.clicked_mermaid.take()
    }

    /// Take the clicked image texture id and size (if any). Returns `Some` once per click.
    /// The texture is owned by egui's loader; the id is valid for as long as it stays loaded.
    /// Open the image viewer on an image the renderer painted itself.
    #[doc(hidden)]
    pub fn set_clicked_image(&mut self, texture: egui::TextureId, size: egui::Vec2) {
        self.clicked_image = Some((texture, size));
    }

    pub fn take_clicked_image(&mut self) -> Option<(egui::TextureId, egui::Vec2)> {
        self.clicked_image.take()
    }

    /// Record the images of the cached document around the clicked one
    /// (`uri`, resolved): every image destination of the cached event
    /// stream, resolved as `Image::new` does, each once, in source order,
    /// without remote ones the options do not load. Nothing when the
    /// clicked image is not among them.
    #[doc(hidden)]
    pub fn record_image_gallery(&mut self, uri: &str, options: &CommonMarkOptions) {
        self.clicked_image_gallery = self.cached_events.as_ref().and_then(|(_, events)| {
            image_gallery(
                events.events().iter().filter_map(|(event, _)| match event {
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image {
                        dest_url, ..
                    }) => Some(dest_url.as_ref()),
                    _ => None,
                }),
                uri,
                options,
            )
        });
    }

    /// The gallery recorded with the last image click (see
    /// [`take_clicked_image`](Self::take_clicked_image)). Returns `Some`
    /// once per click.
    pub fn take_clicked_image_gallery(&mut self) -> Option<ImageGallery> {
        self.clicked_image_gallery.take()
    }

    /// Clear the cache for all scrollable elements
    pub fn clear_scrollable(&mut self) {
        self.scroll.clear();
    }

    /// Clear the cache for a specific scrollable viewer. Returns false if the
    /// id was not in the cache.
    pub fn clear_scrollable_with_id(
        &mut self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
    ) -> bool {
        self.scroll.remove(&egui::Id::unique(source_id)).is_some()
    }

    /// Keep a scrollable viewer's measured layout aside if its next pass has
    /// another layout signature (width, zoom, theme), instead of forgetting
    /// it (md-viewer devlog 230). A view-mode switch that changes the
    /// column calls it: the layout of the mode left comes back whole when
    /// the viewer is shown at its signature again, and a text changed
    /// meanwhile keeps the layout before its first change, as a new text
    /// does (devlog 228). One layout is kept per viewer, the latest. Applies
    /// to the next pass only, so a later resize forgets as before; a pass
    /// under the kept layout's signature takes it back either way.
    pub fn park_layout_on_resize(&mut self, source_id: impl std::hash::Hash + std::fmt::Debug) {
        if let Some(sc) = self.scroll.get_mut(&egui::Id::unique(source_id)) {
            sc.park_on_resize = true;
        }
    }

    /// Forget a scrollable viewer's scroll anchor and keep its measured
    /// layouts (md-viewer devlog 230): the next anchor passed starts afresh
    /// under the viewer's current layout signature, where an anchor set
    /// under another one would be released.
    pub fn reset_scroll_anchor(&mut self, source_id: impl std::hash::Hash + std::fmt::Debug) {
        if let Some(sc) = self.scroll.get_mut(&egui::Id::unique(source_id)) {
            sc.anchor = None;
        }
    }

    /// Used by the renderer at the start of a scrollable viewer's pass
    /// under `layout_signature` (md-viewer devlog 230). When the viewer's
    /// layout has another signature, it takes the parked layout back if
    /// that one was measured under it, parking the current layout in its
    /// place, or parks the current layout if
    /// [`park_layout_on_resize`](Self::park_layout_on_resize) asked for it.
    /// The scroll anchor stays with the viewer, the heading positions go
    /// with their layout. The pass then judges the layout it has as any
    /// other: a new text, revision or fold state forgets what it must.
    /// Returns whether the viewer's layout was swapped or parked.
    pub fn restore_or_park_layout(&mut self, source_id: egui::Id, layout_signature: u64) -> bool {
        let Some(sc) = self.scroll.get_mut(&source_id) else {
            return false;
        };
        let park = std::mem::take(&mut sc.park_on_resize);
        if sc.layout_signature == layout_signature {
            return false;
        }
        let restore = sc
            .parked
            .as_ref()
            .is_some_and(|parked| parked.layout.layout_signature == layout_signature);
        if !restore && !(park && sc.has_measured_layout()) {
            return false;
        }
        let anchor = sc.anchor.take();
        let restored = sc.parked.take().filter(|_| restore);
        // The reader's place (md-viewer devlog 231) goes with its layout: the
        // pane's scroll offset is in the place's coordinates, and without it
        // would land far past the measured part, which the pass would then
        // measure to at once.
        let current = crate::pulldown::ParkedLayout {
            layout: std::mem::take(sc),
            header_positions: std::mem::take(&mut self.header_positions),
        };
        if let Some(restored) = restored {
            *sc = restored.layout;
            self.header_positions = restored.header_positions;
        }
        sc.anchor = anchor;
        sc.parked = Some(Box::new(current));
        true
    }

    /// A scrollable viewer keeps the layout it measured for the start of a
    /// text that a new text leaves unchanged (md-viewer devlog 228). Call
    /// this with the destinations of link hooks registered or removed while
    /// that layout stands: text that spells one is laid out as a link or as
    /// prose depending on the hook, so the next new text keeps no layout
    /// from the first event that mentions one. A width, zoom or theme
    /// change, which measures everything again, forgets them. A layout kept
    /// aside for a later pass (devlog 230) takes them too.
    pub fn link_hooks_changed<S: Into<String>>(
        &mut self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        destinations: impl IntoIterator<Item = S>,
    ) {
        if let Some(sc) = self.scroll.get_mut(&egui::Id::unique(source_id)) {
            let destinations: Vec<String> = destinations.into_iter().map(Into::into).collect();
            if let Some(parked) = sc.parked.as_mut() {
                parked
                    .layout
                    .changed_hooks
                    .extend(destinations.iter().cloned());
            }
            sc.changed_hooks.extend(destinations);
        }
    }

    /// How far a progressively measured scrollable viewer has measured its
    /// document: the source byte offset where the measured part ends, or
    /// `None` once the whole document is measured (or the viewer has not
    /// been shown). Headings before this offset have a recorded position
    /// (see [`get_header_position`](Self::get_header_position)).
    pub fn measured_source_end(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<usize> {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .and_then(|sc| sc.measure_frontier)
            .map(|frontier| frontier.src_end)
    }

    /// Content y of the top of the top-level block that holds
    /// `source_offset` in a scrollable viewer's measured layout, or `None`
    /// when the viewer has no measured layout or has not measured that far
    /// (see [`measured_source_end`](Self::measured_source_end)).
    ///
    /// A block is the stretch between two of the viewer's split points, so a
    /// table counts as one block, and so does each item of a top-level list
    /// with everything nested in it and each top-level block of a top-level
    /// blockquote. Scrolling there makes
    /// the viewport slice lay out that block, which records the positions
    /// inside it, such as the active search match's
    /// ([`active_search_y`](Self::active_search_y)).
    pub fn measured_block_top(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        source_offset: usize,
    ) -> Option<f32> {
        let sc = self.scroll.get(&egui::Id::unique(source_id))?;
        sc.measured_block_span(source_offset).map(|(top, _)| top)
    }

    /// Like [`measured_block_top`](Self::measured_block_top), but the top of
    /// the measured unit holding `source_offset`: a table's row, a code
    /// block's line or a paragraph's or list item's wrapped row where the
    /// layout recorded them, else the block (md-viewer devlog 169, for a
    /// jump to a change). `None` past the measured part.
    pub fn measured_unit_top(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        source_offset: usize,
    ) -> Option<f32> {
        let sc = self.scroll.get(&egui::Id::unique(source_id))?;
        sc.measured_unit_span(source_offset).map(|(top, _)| top)
    }

    /// How far a scrollable viewer got with the scroll anchor passed with
    /// `CommonMarkViewer::scroll_anchor`, or `None` when it has none.
    /// Whether a scrollable viewer's scroll anchor has a move for its next
    /// pass: the view is about to change although this pass ended where it
    /// started (md-viewer devlog 157).
    pub fn scroll_anchor_moving(&self, source_id: impl std::hash::Hash + std::fmt::Debug) -> bool {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .and_then(|sc| sc.anchor)
            .is_some_and(|state| state.pending_move.is_some())
    }

    pub fn scroll_anchor_status(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<crate::pulldown::ScrollAnchorStatus> {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .and_then(|sc| sc.anchor)
            .map(|state| state.status)
    }

    /// The measured blocks of a scrollable viewer that overlap content y
    /// `ys`, in document order, each with its source range and content y
    /// span (blocks as in [`measured_block_top`](Self::measured_block_top)).
    /// Empty without a measured layout; nothing past the measured part.
    /// While the viewer shows a place laid out ahead of the measurement
    /// ([`shows_place_ahead`](Self::shows_place_ahead)), the blocks are the
    /// place's, in the view's coordinates.
    pub fn measured_blocks(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        ys: std::ops::Range<f32>,
    ) -> Vec<crate::pulldown::MeasuredBlock> {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .map(|sc| sc.view_layout().measured_blocks(ys))
            .unwrap_or_default()
    }

    /// Like [`measured_blocks`](Self::measured_blocks), but a table's rows or
    /// a code block's lines in its place, once its layout recorded them: the units a
    /// [`ScrollAnchor`](crate::pulldown::ScrollAnchor) keeps (md-viewer
    /// devlog 157). Like the blocks, the units of a place shown ahead of the
    /// measurement while there is one (devlog 231).
    pub fn measured_units(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        ys: std::ops::Range<f32>,
    ) -> Vec<crate::pulldown::MeasuredBlock> {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .map(|sc| sc.view_layout().measured_units(ys))
            .unwrap_or_default()
    }

    /// Whether a scrollable viewer shows the reader's place laid out ahead
    /// of the measurement from the top (md-viewer devlog 231). Its offset
    /// and [`measured_units`](Self::measured_units) are then the place's,
    /// while heading positions, [`measured_unit_top`](Self::measured_unit_top)
    /// and [`measured_source_end`](Self::measured_source_end) stay the
    /// measured layout's: a jump there waits for the measurement, which
    /// takes the view out of the place when it gets there.
    pub fn shows_place_ahead(&self, source_id: impl std::hash::Hash + std::fmt::Debug) -> bool {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .is_some_and(|sc| sc.place.is_some())
    }

    /// The source bytes of the closed `<details>` body or folded section
    /// that hides `offset` in a scrollable viewer, outermost, or `None`
    /// when the offset is shown (devlog 152, 195).
    pub fn closed_range_at(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        offset: usize,
    ) -> Option<std::ops::Range<usize>> {
        let closed = &self
            .scroll
            .get(&egui::Id::unique(source_id))?
            .details_closed;
        let after = closed.partition_point(|range| range.start <= offset);
        closed[..after]
            .last()
            .filter(|range| range.contains(&offset))
            .cloned()
    }

    /// If the user clicks on a link in the markdown render that has `name` as a link. The hook
    /// specified with this method will be set to true. It's status can be acquired
    /// with [`get_link_hook`](Self::get_link_hook). Be aware that all hook state is reset once
    /// [`CommonMarkViewer::show`] gets called
    ///
    /// # Why use link hooks
    ///
    /// egui provides a method for checking links afterwards so why use this instead?
    ///
    /// ```rust
    /// # use egui::__run_test_ctx;
    /// # __run_test_ctx(|ctx| {
    /// ctx.output_mut(|o| for command in &o.commands {
    ///     matches!(command, egui::OutputCommand::OpenUrl(_));
    /// });
    /// # });
    /// ```
    ///
    /// The main difference is that link hooks allows egui_commonmark to check for link hooks
    /// while rendering. Normally when hovering over a link, egui_commonmark will display the full
    /// url. With link hooks this feature is disabled, but to do that all hooks must be known.
    // Works when displayed through egui_commonmark
    #[allow(rustdoc::broken_intra_doc_links)]
    pub fn add_link_hook<S: Into<String>>(&mut self, name: S) {
        self.link_hooks.insert(name.into(), false);
    }

    /// Returns None if the link hook could not be found. Returns the last known status of the
    /// hook otherwise.
    pub fn remove_link_hook(&mut self, name: &str) -> Option<bool> {
        self.link_hooks.remove(name)
    }

    /// Get status of link. Returns true if it was clicked
    pub fn get_link_hook(&self, name: &str) -> Option<bool> {
        self.link_hooks.get(name).copied()
    }

    /// Remove all link hooks
    pub fn link_hooks_clear(&mut self) {
        self.link_hooks.clear();
    }

    /// All link hooks
    pub fn link_hooks(&self) -> &HashMap<String, bool> {
        &self.link_hooks
    }

    /// Raw access to link hooks
    pub fn link_hooks_mut(&mut self) -> &mut HashMap<String, bool> {
        &mut self.link_hooks
    }

    /// Set all link hooks to false
    fn deactivate_link_hooks(&mut self) {
        for v in self.link_hooks.values_mut() {
            *v = false;
        }
    }

    /// `code` coloured as the viewer draws a code block of `lang` in the code
    /// theme `theme`: for an app that shows the code for editing.
    pub fn code_job(
        &self,
        ui: &Ui,
        theme: &str,
        lang: &str,
        code: &str,
        line_height: f32,
    ) -> egui::text::LayoutJob {
        if lang.is_empty() {
            return plain_highlighting(ui, code, Some(line_height));
        }
        let options = CommonMarkOptions {
            #[cfg(feature = "better_syntax_highlighting")]
            theme_light: theme.to_owned(),
            #[cfg(feature = "better_syntax_highlighting")]
            theme_dark: theme.to_owned(),
            ..Default::default()
        };
        #[cfg(not(feature = "better_syntax_highlighting"))]
        let _ = theme;
        highlighted_job(self, &options, lang, ui, code, Some(line_height))
    }

    /// The background a code block has in the code theme `theme`; `None` for
    /// the default themes, which sit on the app's own.
    pub fn code_background(&self, theme: &str) -> Option<egui::Color32> {
        #[cfg(feature = "better_syntax_highlighting")]
        return Some(theme)
            .filter(|theme| ![DEFAULT_THEME_LIGHT, DEFAULT_THEME_DARK].contains(theme))
            .and_then(|theme| self.ts.themes.get(theme)?.settings.background)
            .map(syntect_color_to_egui);
        #[cfg(not(feature = "better_syntax_highlighting"))]
        {
            let _ = theme;
            None
        }
    }

    #[cfg(feature = "better_syntax_highlighting")]
    fn curr_theme(&self, ui: &Ui, options: &CommonMarkOptions) -> &Theme {
        theme_in_use(&self.ts, ui, options)
    }

    /// Set the current scroll offset before rendering.
    /// This is used to calculate content-relative header positions.
    pub fn set_scroll_offset(&mut self, offset: f32) {
        self.current_scroll_offset = offset;
    }

    /// Record the y-position of a header for scroll navigation.
    /// Converts viewport-relative position to content-relative using scroll offset.
    /// Always updates to reflect current layout (e.g. after zoom changes the content width).
    /// The `normalized_key` should be a pre-computed lowercase key for the header title.
    pub fn record_header_position(&mut self, normalized_key: &str, viewport_y: f32) {
        let content_y = self.current_scroll_offset + viewport_y;
        self.header_positions
            .insert(normalized_key.to_string(), content_y);
    }

    /// Record a header's already-content-relative y directly (no offset addition).
    /// The bootstrap path uses this with `y = cursor.y - ui.min_rect().top()`,
    /// which is invariant under scroll (cursor and min_rect both shift with
    /// `state.offset.y`). The other entry point — `record_header_position` —
    /// is for `show_viewport`, whose cursor is already viewport-relative so
    /// the offset addition is needed.
    pub fn record_header_content_y(&mut self, normalized_key: &str, content_y: f32) {
        self.header_positions
            .insert(normalized_key.to_string(), content_y);
    }

    /// Same as `record_header_content_y` but only stores if the key isn't
    /// already recorded. Subsequent paints can produce drifted y values
    /// (image-load completion, font-metric resolution, etc.) — pinning the
    /// first sighting keeps the cache stable and matches what the user sees
    /// in the layout that was first painted. Reflow events invalidate via
    /// `clear_header_positions`.
    pub fn record_header_content_y_if_absent(&mut self, normalized_key: &str, content_y: f32) {
        self.header_positions
            .entry(normalized_key.to_string())
            .or_insert(content_y);
    }

    /// Get the y-position of a header by its normalized title (content-relative).
    /// Returns None if the header hasn't been rendered yet.
    /// The `normalized_key` should be a pre-computed lowercase key for the header title.
    pub fn get_header_position(&self, normalized_key: &str) -> Option<f32> {
        self.header_positions.get(normalized_key).copied()
    }

    /// Clear all recorded header positions.
    /// Should be called when content changes.
    pub fn clear_header_positions(&mut self) {
        self.header_positions.clear();
    }

    /// Keep the positions of the headings that start before source byte
    /// `source_end` and forget the rest: a new text kept the layout up to
    /// there (md-viewer devlog 228). Positions recorded under other keys
    /// than [`header_position_key`] are forgotten too.
    pub fn keep_header_positions_before(&mut self, source_end: usize) {
        self.header_positions.retain(|key, _| {
            key.strip_prefix(HEADER_POSITION_PREFIX)
                .and_then(|start| start.parse::<usize>().ok())
                .is_some_and(|start| start < source_end)
        });
    }

    /// Replace the set of search-match byte ranges. Renderer paints a background color
    /// on text events that overlap these ranges. Ranges should be sorted by start and
    /// non-overlapping; the caller is responsible for that invariant.
    pub fn set_search_ranges(&mut self, ranges: Vec<std::ops::Range<usize>>) {
        self.search_ranges = ranges;
    }

    /// Mark the parts of the text a reload changed (md-viewer devlog 157): a
    /// scrollable viewer paints a bar left of each measured block a range
    /// overlaps, and a small wedge at the block boundary where an empty range
    /// lies (text removed there). Sorted by start, like the search ranges.
    pub fn set_change_marks(&mut self, marks: Vec<std::ops::Range<usize>>) {
        self.change_marks = marks;
    }

    pub fn clear_change_marks(&mut self) {
        self.change_marks.clear();
    }

    pub fn change_marks(&self) -> &[std::ops::Range<usize>] {
        &self.change_marks
    }

    /// Set the currently active match. Renderer uses a stronger highlight color for it.
    /// Resets the recorded y position; the renderer will re-record on next paint.
    pub fn set_active_search_range(&mut self, range: Option<std::ops::Range<usize>>) {
        if self.active_search_range != range {
            self.active_search_y = None;
        }
        self.active_search_range = range;
    }

    /// Forget the active match's recorded position, keeping the match. The
    /// scrollable viewer calls this when it drops its measured layout (new
    /// content, width, zoom or theme), so a position from the old layout is
    /// not mistaken for the current one.
    pub fn forget_active_search_y(&mut self) {
        self.active_search_y = None;
    }

    /// Clear all search-match state.
    pub fn clear_search_ranges(&mut self) {
        self.search_ranges.clear();
        self.active_search_range = None;
        self.active_search_y = None;
    }

    /// Record the actual content-relative y position of the active match.
    /// Called by the renderer when an Active highlight is emitted.
    /// `viewport_y` is the cursor y inside `show_viewport`; converted to
    /// content-relative by adding the scroll offset.
    pub fn record_active_search_y_viewport(&mut self, viewport_y: f32) {
        self.active_search_y = Some(self.current_scroll_offset + viewport_y);
    }

    /// Record an active search position already expressed in document space.
    pub fn record_active_search_content_y(&mut self, content_y: f32) {
        self.active_search_y = Some(content_y);
    }

    /// Get the recorded content-relative y of the active match, if it has rendered
    /// at least once since the active range was set. Used for precise scroll-into-view.
    pub fn active_search_y(&self) -> Option<f32> {
        self.active_search_y
    }

    pub fn layout_revision(&self) -> u64 {
        self.layout_revision
    }

    /// Number of code blocks whose syntax-highlighted layout is cached.
    /// Blocks laid out while off screen are not highlighted (devlog 101), so
    /// tests read this to see which blocks paid for syntect.
    #[doc(hidden)]
    pub fn highlighted_code_block_count(&self) -> usize {
        self.syntax_layouts.len()
    }

    pub fn mark_layout_changed(&mut self) {
        self.layout_revision = self.layout_revision.wrapping_add(1);
    }

    /// Record the size an image painted at. The renderer calls it for images
    /// it paints itself (right-to-left text, devlog 141).
    #[doc(hidden)]
    pub fn observe_image_size(&mut self, uri: &str, size: egui::Vec2) {
        match self.image_sizes.insert(uri.to_owned(), size) {
            // A later size change invalidates measurements taken against the
            // previous one.
            Some(previous) if (previous - size).length_sq() > 0.25 => {
                self.mark_layout_changed();
            }
            // `HashMap::insert` returns `None` the first time a key is written.
            // Images load asynchronously, so the first paint measured any row
            // containing this image with no size available; that measurement is
            // now stale and has to be redone. Without this arm the row keeps the
            // height it was given before the image existed (#124).
            None => {
                self.mark_layout_changed();
            }
            _ => {}
        }
    }

    /// Seed an observed image size without painting. Test-only: production
    /// code must go through the paint path so `layout_revision` is maintained.
    #[doc(hidden)]
    pub fn observe_image_size_for_test(&mut self, uri: &str, size: egui::Vec2) {
        self.observe_image_size(uri, size);
    }

    fn note_blocked_remote_image(&mut self, uri: &str) {
        if !self.blocked_remote_images.contains(uri) {
            self.blocked_remote_images.insert(uri.to_owned());
        }
    }

    fn request_remote_images(&mut self) {
        self.remote_images_requested = true;
    }

    /// How many distinct remote images were drawn as placeholders because
    /// remote loading is off. Grows as more of the document is laid out.
    pub fn blocked_remote_image_count(&self) -> usize {
        self.blocked_remote_images.len()
    }

    /// Whether a remote-image placeholder was clicked since the last call.
    pub fn take_remote_images_request(&mut self) -> bool {
        std::mem::take(&mut self.remote_images_requested)
    }

    /// Size of an image as last painted, if it has been painted at least once.
    ///
    /// Returns `None` before the first paint of that URI — callers must fall
    /// back rather than assume zero, or a row will collapse on the frame before
    /// the image loads.
    pub fn observed_image_size(&self, uri: &str) -> Option<egui::Vec2> {
        self.image_sizes.get(uri).copied()
    }

    /// Read-only view of stored search ranges (used by the renderer).
    pub fn search_ranges(&self) -> &[std::ops::Range<usize>] {
        &self.search_ranges
    }

    /// Read-only view of the active search range (used by the renderer).
    pub fn active_search_range(&self) -> Option<&std::ops::Range<usize>> {
        self.active_search_range.as_ref()
    }

    /// Content hash of the text whose parsed events are cached, if any. The
    /// renderer keys measurements of the document's blocks by it, so they are
    /// redone after any change to the text.
    pub fn cached_content_hash(&self) -> Option<u64> {
        self.cached_events.as_ref().map(|(hash, _)| *hash)
    }

    /// Get cached parsed events if the content hash matches. Their texts may
    /// borrow from the cached stream's source (devlog 226).
    pub fn get_cached_events(
        &self,
        content_hash: u64,
    ) -> Option<&[(pulldown_cmark::Event<'_>, std::ops::Range<usize>)]> {
        self.cached_events.as_ref().and_then(|(hash, events)| {
            if *hash == content_hash {
                Some(events.events())
            } else {
                None
            }
        })
    }

    /// Store parsed events in the cache.
    pub fn set_cached_events(
        &mut self,
        content_hash: u64,
        events: Vec<(pulldown_cmark::Event<'static>, std::ops::Range<usize>)>,
    ) {
        self.forget_parsed_tables_unless(content_hash);
        self.cached_events = Some((
            content_hash,
            std::sync::Arc::new(crate::pulldown::EventStream::from_owned(events)),
        ));
    }

    /// The cached events for `content_hash` as a shared handle, so a scroll
    /// cache can hold the same allocation instead of a second parse.
    pub fn cached_events_shared(&self, content_hash: u64) -> Option<crate::pulldown::ParsedEvents> {
        self.cached_events
            .as_ref()
            .filter(|(hash, _)| *hash == content_hash)
            .map(|(_, events)| std::sync::Arc::clone(events))
    }

    /// Store an already shared event stream for `content_hash`.
    pub fn set_cached_events_shared(
        &mut self,
        content_hash: u64,
        events: crate::pulldown::ParsedEvents,
    ) {
        self.forget_parsed_tables_unless(content_hash);
        self.cached_events = Some((content_hash, events));
    }

    fn forget_parsed_tables_unless(&mut self, content_hash: u64) {
        if self.cached_content_hash() != Some(content_hash) {
            self.parsed_tables.clear();
        }
    }

    /// The table `table_id` as parsed from the cached events, if it was
    /// parsed from the text whose events are cached now (devlog 134).
    pub fn parsed_table(
        &self,
        table_id: egui::Id,
    ) -> Option<std::sync::Arc<crate::pulldown::ParsedTable>> {
        let content_hash = self.cached_content_hash()?;
        self.parsed_tables
            .get(&table_id)
            .filter(|(hash, _)| *hash == content_hash)
            .map(|(_, table)| std::sync::Arc::clone(table))
    }

    /// Keep `table`, parsed from the cached events, for the next passes.
    /// Does nothing without cached events.
    pub fn store_parsed_table(
        &mut self,
        table_id: egui::Id,
        table: std::sync::Arc<crate::pulldown::ParsedTable>,
    ) {
        if let Some(content_hash) = self.cached_content_hash() {
            self.parsed_tables.insert(table_id, (content_hash, table));
        }
    }

    /// Move the cached events for `content_hash` out of the cache, so a pass
    /// can iterate them by reference while it holds the cache mutably. Put
    /// them back with [`Self::set_cached_events`]. They come out as owned
    /// copies, since the stream's texts borrow from its source (devlog 226);
    /// [`Self::cached_events_shared`] gives the stream itself.
    pub fn take_cached_events(
        &mut self,
        content_hash: u64,
    ) -> Option<Vec<(pulldown_cmark::Event<'static>, std::ops::Range<usize>)>> {
        match self.cached_events.take() {
            Some((hash, events)) if hash == content_hash => Some(events.to_owned_events()),
            other => {
                self.cached_events = other;
                None
            }
        }
    }

    /// Record which paragraphs and headings (by source start offset) are laid
    /// out right to left. Replaces the previous set.
    pub fn set_rtl_block_starts(&mut self, starts: std::collections::HashSet<usize>) {
        self.rtl_block_starts = starts;
    }

    /// Whether the paragraph or heading starting at `source_start` is laid out
    /// right to left.
    pub fn is_rtl_block(&self, source_start: usize) -> bool {
        self.rtl_block_starts.contains(&source_start)
    }

    /// Record which blockquotes (by source start offset) may be alerts.
    /// Replaces the previous set.
    pub fn set_alert_quote_starts(&mut self, starts: std::collections::HashSet<usize>) {
        self.alert_quote_starts = starts;
    }

    /// Whether the blockquote starting at `source_start` may be an alert: its
    /// first text starts with `[!`.
    pub fn is_alert_quote(&self, source_start: usize) -> bool {
        self.alert_quote_starts.contains(&source_start)
    }

    pub fn set_details(&mut self, details: crate::details::DetailsMap) {
        self.details = std::sync::Arc::new(details);
    }

    /// Record the footnotes of the cached events (devlog 177). Forgets
    /// which reference led to each definition.
    pub fn set_footnotes(&mut self, footnotes: FootnoteIndex) {
        self.footnotes = std::sync::Arc::new(footnotes);
        self.footnote_refs_used.clear();
    }

    /// Record what follows each piece of inline text without a space, from
    /// [`crate::glue::glue_index`].
    pub fn set_glue(&mut self, glue: HashMap<usize, Box<str>>) {
        self.glue = glue;
    }

    /// The text that must stay on a row with the end of the piece of inline
    /// text at `source_start`; empty for most.
    pub fn glue_after(&self, source_start: usize) -> &str {
        self.glue.get(&source_start).map_or("", |glue| glue)
    }

    /// The footnotes of the cached events.
    pub fn footnotes(&self) -> std::sync::Arc<FootnoteIndex> {
        std::sync::Arc::clone(&self.footnotes)
    }

    /// The references (source starts, in order) whose notes the app shows
    /// beside the text: they show no tooltip, and the one at `lit` is marked,
    /// as its note is pointed at (md-viewer devlog 261).
    pub fn set_footnotes_beside(&mut self, references: Vec<usize>, lit: Option<usize>) {
        self.footnotes_beside = references;
        self.lit_footnote = lit;
    }

    /// Whether the note of the reference at `source` is beside the text, and
    /// whether that is pointed at.
    #[doc(hidden)]
    pub fn footnote_beside(&self, source: usize) -> Option<bool> {
        self.footnotes_beside
            .binary_search(&source)
            .ok()
            .map(|_| self.lit_footnote == Some(source))
    }

    /// A block that reaches past the text is drawn at `rect`: the bars beside
    /// it have to stand clear of it.
    #[doc(hidden)]
    pub fn note_wide_block(&mut self, ui: &Ui, rect: egui::Rect) {
        if ui.is_visible() {
            self.wide_blocks.push(rect);
        }
        self.last_wide_block = Some(rect);
    }

    /// The one drawn since this was last asked.
    #[doc(hidden)]
    pub fn take_last_wide_block(&mut self) -> Option<egui::Rect> {
        self.last_wide_block.take()
    }

    /// Where the layout in view has blocks wider than the text: the content
    /// y of each and how far it reaches past the text at the right.
    pub fn wide_block_places(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
    ) -> Vec<crate::pulldown::WidePlace> {
        self.scroll
            .get(&egui::Id::unique(source_id))
            .map(|sc| sc.view_layout().wide_blocks.values().copied().collect())
            .unwrap_or_default()
    }

    /// Where the reference is on screen that was marked in the last pass.
    pub fn take_lit_footnote_rect(&mut self) -> Option<egui::Rect> {
        self.lit_footnote_rect.take()
    }

    #[doc(hidden)]
    pub fn note_lit_footnote(&mut self, ui: &Ui, rect: egui::Rect) {
        if ui.is_visible() {
            self.lit_footnote_rect = Some(rect);
        }
    }

    #[doc(hidden)]
    pub fn take_wide_blocks(&mut self) -> Vec<egui::Rect> {
        std::mem::take(&mut self.wide_blocks)
    }

    #[doc(hidden)]
    pub fn hover_footnote(&mut self, source: usize) {
        self.hovered_footnote = Some(source);
    }

    /// The reference pointed at in the last pass whose note is beside the
    /// text.
    pub fn take_hovered_footnote(&mut self) -> Option<usize> {
        self.hovered_footnote.take()
    }

    /// A click on the footnote reference at `reference` (a source start)
    /// for `label`: jump to its definition, and remember the reference
    /// for the way back. Nothing for a label with no definition.
    pub fn follow_footnote_reference(&mut self, label: &str, reference: usize) {
        let Some(definition) = self.footnotes.definitions.get(label) else {
            return;
        };
        self.footnote_jump = Some(definition.start);
        self.footnote_refs_used.insert(label.to_owned(), reference);
    }

    /// A click on the number of the definition of `label`: jump back to
    /// the reference last followed to it, else its first reference.
    pub fn follow_footnote_back(&mut self, label: &str) {
        let used = self.footnote_refs_used.get(label).copied();
        let first = self
            .footnotes
            .references
            .get(label)
            .and_then(|refs| refs.first().copied());
        if let Some(target) = used.or(first) {
            self.footnote_jump = Some(target);
        }
    }

    /// The source byte a footnote click asked to bring into view. Returns
    /// `Some` once per click.
    pub fn take_footnote_jump(&mut self) -> Option<usize> {
        self.footnote_jump.take()
    }

    /// The task marker (`[ ]` or `[x]`) that starts at `source` was clicked.
    #[doc(hidden)]
    pub fn click_task(&mut self, source: usize) {
        self.clicked_task = Some(source);
    }

    /// The source byte where the marker of the task item clicked starts,
    /// with `clickable_tasks`. Returns `Some` once per click.
    pub fn take_clicked_task(&mut self) -> Option<usize> {
        self.clicked_task.take()
    }

    /// The text at source byte `source` was clicked.
    #[doc(hidden)]
    pub fn click_text(&mut self, source: usize) {
        self.text_click = Some(source);
    }

    /// The source byte of the text clicked in a scrollable viewer, with
    /// `text_clicks` (md-viewer devlog 241): the character under the
    /// pointer, or for a click beside or between blocks the end of the text
    /// on that row. Links, images, checkboxes and buttons keep their clicks.
    /// Returns `Some` once per click.
    pub fn take_text_click(&mut self) -> Option<usize> {
        self.text_click.take()
    }

    #[doc(hidden)]
    pub fn set_text_rows(&mut self, rows: Vec<crate::text_places::TextRow>, pressed: bool) {
        self.text_rows = rows;
        self.text_pressed = pressed;
    }

    /// The rows of text on screen in the last pass with `text_places`
    /// (md-viewer devlog 274), in the order of the source. Pictures,
    /// formulas and HTML have none.
    pub fn text_rows(&self) -> &[crate::text_places::TextRow] {
        &self.text_rows
    }

    /// Whether a button was down on the text, or on the empty page around
    /// it, in the last pass with `text_places`.
    pub fn text_pressed(&self) -> bool {
        self.text_pressed
    }

    /// Give `run` the parsed events of the top-level blocks that `range`
    /// touches, with their source bytes.
    pub fn with_events<R>(
        &self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        range: &std::ops::Range<usize>,
        run: impl FnOnce(&[(pulldown_cmark::Event<'_>, std::ops::Range<usize>)]) -> R,
    ) -> Option<R> {
        let sc = self.scroll.get(&egui::Id::unique(source_id))?;
        Some(run(sc.events_of(range)))
    }

    #[doc(hidden)]
    pub fn set_block_gap_rect(&mut self, rect: Option<egui::Rect>) {
        self.block_gap_rect = rect;
    }

    /// Where the last pass left the gap of `block_gap`, in screen
    /// coordinates; `None` when it is out of view.
    pub fn block_gap_rect(&self) -> Option<egui::Rect> {
        self.block_gap_rect
    }

    /// The source bytes of a top-level block of the text a scrollable viewer
    /// last laid out, chosen from `source` (md-viewer devlog 241). Blocks
    /// that open or close a `<details>` region, and those a closed one or a
    /// folded section hides, are passed over.
    pub fn top_level_block(
        &mut self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        source: usize,
        pick: crate::pulldown::BlockPick,
    ) -> Option<std::ops::Range<usize>> {
        self.scroll
            .get_mut(&egui::Id::unique(source_id))?
            .top_level_block(source, pick)
    }

    /// Record that the pointer is on the hooked link `destination`.
    pub fn record_hovered_link(&mut self, destination: &str) {
        self.hovered_link = Some(destination.to_owned());
    }

    /// The hooked link the pointer was on while the viewer drew it, since
    /// the last call: taken once per frame, it is the link hovered in that
    /// frame. Links that are no hooks show their destination instead.
    pub fn take_hovered_link(&mut self) -> Option<String> {
        self.hovered_link.take()
    }

    /// The preview a hooked link shows on hover, after egui's tooltip
    /// delay: `Some((destination, preview))` for one link, `None` for none.
    pub fn set_link_preview(&mut self, preview: Option<(String, LinkPreview)>) {
        self.link_preview = preview;
    }

    /// The preview set for `destination`, if any.
    pub fn link_preview(&self, destination: &str) -> Option<&LinkPreview> {
        self.link_preview
            .as_ref()
            .filter(|(shown, _)| shown == destination)
            .map(|(_, preview)| preview)
    }

    /// The `<details>` regions of the cached events (devlog 152).
    pub fn details(&self) -> std::sync::Arc<crate::details::DetailsMap> {
        std::sync::Arc::clone(&self.details)
    }

    /// Ask for a region's state to change when the next frame starts.
    pub fn queue_details_toggle(&mut self, id: egui::Id, open: bool) {
        self.details_toggles.push((id, open));
    }

    /// The state changes asked for since they were last taken.
    pub fn take_details_toggles(&mut self) -> Vec<(egui::Id, bool)> {
        std::mem::take(&mut self.details_toggles)
    }

    /// Fold (`open == false`) or unfold every heading section of the
    /// document when the next pass starts. `<details>` blocks keep their
    /// state. Unlike a click, it does not release a scroll anchor given
    /// for the same pass, so the app can keep the reader's place.
    pub fn queue_fold_all(&mut self, open: bool) {
        self.fold_all = Some(open);
    }

    /// The Fold All / Unfold All asked for, if any. Taken by the renderer.
    pub fn take_fold_all(&mut self) -> Option<bool> {
        self.fold_all.take()
    }

    /// The reader's fold choices for the document last shown (devlog 200):
    /// each folded heading section or `<details>` region whose state differs
    /// from its default, by [`DetailsRegion::key`](crate::details::DetailsRegion::key)
    /// (its summary or heading text and occurrence, stable across edits
    /// elsewhere), with its open state. Kept up to date by the renderer when
    /// a state changes, so reading it costs nothing. Before the first pass
    /// after [`restore_fold_states`](Self::restore_fold_states) it returns
    /// the states given there.
    pub fn fold_states(&self) -> &[(u64, bool)] {
        &self.fold_states
    }

    /// Give a freshly loaded document the fold choices [`fold_states`]
    /// returned for it before, such as in an earlier run. They are applied
    /// when the next pass starts, before anything is laid out; keys of
    /// regions the document no longer has are ignored. Clicks queued
    /// meanwhile still apply after them.
    ///
    /// [`fold_states`]: Self::fold_states
    pub fn restore_fold_states(&mut self, states: Vec<(u64, bool)>) {
        self.fold_states = states.clone();
        self.fold_states_digest = None;
        self.fold_seed = Some(states);
    }

    /// The fold choices [`restore_fold_states`](Self::restore_fold_states)
    /// left to apply. Taken by the renderer.
    pub fn take_fold_seed(&mut self) -> Option<Vec<(u64, bool)>> {
        self.fold_seed.take()
    }

    /// Put fold choices back to apply on a later pass, when the regions are
    /// not known yet. Used by the renderer.
    pub fn defer_fold_seed(&mut self, states: Vec<(u64, bool)>) {
        self.fold_seed = Some(states);
    }

    /// Record the reader's fold choices, taken at the state digest `digest`,
    /// unless they were taken there already. `states` is called only then.
    /// Used by the renderer.
    pub fn record_fold_states(&mut self, digest: u64, states: impl FnOnce() -> Vec<(u64, bool)>) {
        if self.fold_states_digest != Some(digest) {
            self.fold_states = states();
            self.fold_states_digest = Some(digest);
        }
    }
}

pub fn scroll_cache<'a>(cache: &'a mut CommonMarkCache, id: &egui::Id) -> &'a mut ScrollableCache {
    if !cache.scroll.contains_key(id) {
        cache.scroll.insert(*id, Default::default());
    }
    cache.scroll.get_mut(id).unwrap()
}

/// The layout a pass of viewer `id` records into: the place's for a pass
/// that lays out the reader's place (md-viewer devlog 231), else the
/// measured one.
pub fn layout_cache<'a>(
    cache: &'a mut CommonMarkCache,
    id: &egui::Id,
    place: bool,
) -> &'a mut ScrollableCache {
    scroll_cache(cache, id).layout_mut(place)
}

/// Should be called before any rendering
pub fn prepare_show(cache: &mut CommonMarkCache, ctx: &egui::Context) {
    #[cfg(feature = "better_syntax_highlighting")]
    (cache.code_colours).begin(ctx.cumulative_frame_nr(), cache.current_scroll_offset);
    if !cache.has_installed_loaders {
        // Even though the install function can be called multiple times, its not the cheapest
        // so we ensure that we only call it once.
        // This could be done at the creation of the cache, however it is better to keep the
        // cache free from egui's Ui and Context types as this allows it to be created before
        // any egui instances. It also keeps the API similar to before the introduction of the
        // image loaders.
        #[cfg(feature = "embedded_image")]
        crate::data_url_loader::install_loader(ctx);

        egui_extras::install_image_loaders(ctx);
        cache.has_installed_loaders = true;
    }

    cache.deactivate_link_hooks();
}

#[cfg(all(test, feature = "mermaid"))]
mod mermaid_dark_tests {
    use super::{draw_mermaid_svg, mermaid_dark_pixel};
    use crate::diagram::Colours;

    const BG: [u8; 3] = [10, 10, 10];

    fn hue(rgb: [u8; 3]) -> f32 {
        let [r, g, b] = rgb.map(|v| v as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h * 60.0
    }

    #[test]
    fn white_becomes_the_background_and_dark_text_becomes_light() {
        assert_eq!(mermaid_dark_pixel([255, 255, 255], BG), BG);
        assert_eq!(mermaid_dark_pixel([0, 0, 0], BG), [255, 255, 255]);
        // mermaid's text colour #333 must end up light on the dark card.
        let text = mermaid_dark_pixel([0x33, 0x33, 0x33], BG);
        assert!(text.iter().all(|&c| c > 190), "text became {text:?}");
    }

    #[test]
    fn colours_keep_their_hue_and_light_fills_turn_dark() {
        // mermaid's node border #9370DB and pale node fill #ECECFF.
        for rgb in [[0x93, 0x70, 0xDB], [0xEC, 0xEC, 0xFF], [0xff, 0xff, 0xde]] {
            let out = mermaid_dark_pixel(rgb, [0, 0, 0]);
            assert!(
                (hue(out) - hue(rgb)).abs() < 2.0,
                "{rgb:?} -> {out:?} changed hue {} -> {}",
                hue(rgb),
                hue(out)
            );
        }
        let fill = mermaid_dark_pixel([0xEC, 0xEC, 0xFF], BG);
        assert!(
            fill.iter().all(|&c| c < 64),
            "pale fill stayed light: {fill:?}"
        );
    }

    #[test]
    fn rasterizing_recolours_only_in_dark_mode() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ffffff"/></svg>"##;
        let draw = |background, dark| {
            draw_mermaid_svg(svg, Colours { background, dark }, 2048)
                .expect("drawn")
                .image
        };
        let (light, dark) = (draw([255; 3], false), draw(BG, true));
        let px = |img: &egui::ColorImage| img.pixels[5].to_array();
        assert_eq!(px(&light), [255, 255, 255, 255]);
        assert_eq!(px(&dark), [BG[0], BG[1], BG[2], 255]);
    }
}

#[cfg(all(test, feature = "math"))]
mod inline_math_baseline_tests {
    use super::*;

    /// How far below the top of its picture a formula's line is.
    fn line(latex: &str) -> f32 {
        let page = math_page(latex, true, 18.0).unwrap();
        math_baseline_ratio(&page) * page.frame.height().to_pt() as f32
            - (page.frame.height().to_pt() as f32 - INLINE_MATH_ROOM_BELOW)
    }

    #[test]
    fn signs_set_by_their_middle_do_not_move_the_line() {
        // Without a descender the line is where the formula's box ends.
        for latex in ["x", "2", r"\sqrt{2}", r"\sqrt{x}"] {
            assert!(line(latex).abs() < 1.5, "{latex}: {}", line(latex));
        }
    }
}
