//! A commonmark viewer for egui
//!
//! # Example
//!
//! ```
//! # use egui_commonmark_extended::*;
//! # use egui::__run_test_ui;
//! let markdown =
//! r"# Hello world
//!
//! * A list
//! * [ ] Checkbox
//! ";
//!
//! # __run_test_ui(|ui| {
//! let mut cache = CommonMarkCache::default();
//! CommonMarkViewer::new().show(ui, &mut cache, markdown);
//! # });
//!
//! ```
//!
//! Remember to opt into the image formats you want to use!
//!
//! ```toml
//! image = { version = "0.25", default-features = false, features = ["png"] }
//! ```
//! # FAQ
//!
//! ## URL is not displayed when hovering over a link
//!
//! By default egui does not show urls when you hover hyperlinks. To enable it,
//! you can do the following before calling any ui related functions:
//!
//! ```
//! # use egui::__run_test_ui;
//! # __run_test_ui(|ui| {
//! ui.style_mut().url_in_tooltip = true;
//! # });
//! ```
//!
//!
//! # Compile time evaluation of markdown
//!
//! If you want to embed markdown directly the binary then you can enable the `macros` feature.
//! This will do the parsing of the markdown at compile time and output egui widgets.
//!
//! ## Example
//!
//! ```
//! # // The macro only exists with the `macros` feature. rustdoc compiles a
//! # // doctest with the crate's own cfgs, so gating keeps this compiled and run
//! # // when the feature is on and trivially empty when it is off — rather than
//! # // failing a plain `cargo test` with `cannot find macro` (issue #122).
//! # #[cfg(feature = "macros")]
//! # fn main() {
//! use egui_commonmark_extended::{CommonMarkCache, commonmark};
//! # egui::__run_test_ui(|ui| {
//! let mut cache = CommonMarkCache::default();
//! let _response = commonmark!(ui, &mut cache, "# ATX Heading Level 1");
//! # });
//! # }
//! # #[cfg(not(feature = "macros"))]
//! # fn main() {}
//! ```
//!
//! Alternatively you can embed a file
//!
//!
//! ## Example
//!
//! ```rust,ignore
//! use egui_commonmark_extended::{CommonMarkCache, commonmark_str};
//! # egui::__run_test_ui(|ui| {
//! let mut cache = CommonMarkCache::default();
//! commonmark_str!(ui, &mut cache, "content.md");
//! # });
//! ```
//!
//! For more information check out the documentation for
//! [egui_commonmark_macros_extended](https://docs.rs/crate/egui_commonmark_macros_extended/latest)
#![cfg_attr(feature = "document-features", doc = "# Features")]
#![cfg_attr(feature = "document-features", doc = document_features::document_features!())]

use egui::{self, Id};
use egui_commonmark_backend_extended::elements::{
    paint_list_marker, reserve_list_marker, task_box_clicked, ListMarkerKind, ListMarkerSlot,
};

#[cfg(feature = "svg")]
mod mime_svg_loader;
mod parsers;

pub use egui_commonmark_backend_extended::alerts::{Alert, AlertBundle};
/// `<details>` regions of a parse (devlog 152), for consumers that need
/// to know which source bytes the renderer hides.
pub use egui_commonmark_backend_extended::details;
#[cfg(feature = "mermaid")]
pub use egui_commonmark_backend_extended::diagram::{on_pixels, Diagram};
pub use egui_commonmark_backend_extended::elements::{
    list_insets, set_task_fill, COPIED_ICON, COPY_ICON,
};
pub use egui_commonmark_backend_extended::html;
pub use egui_commonmark_backend_extended::html_table;
pub use egui_commonmark_backend_extended::misc::paint_page_fades;
#[cfg(feature = "better_syntax_highlighting")]
pub use egui_commonmark_backend_extended::misc::{
    bundled_syntax_themes, parse_syntax_theme, SyntaxTheme,
};
pub use egui_commonmark_backend_extended::misc::{
    follow_link, footnote_preview, header_position_key, wikilink_destination, wikilink_target,
    CommonMarkCache, FootnoteIndex, ImageGallery, LinkPreview, EMPHASIS_FONT_FAMILY,
    FOOTNOTE_PREVIEW_CHARS, HEADING_FONT_FAMILY, STRONG_EMPHASIS_FONT_FAMILY, STRONG_FONT_FAMILY,
};
pub use egui_commonmark_backend_extended::pulldown::{
    front_matter_end, parse_with_front_matter, BlockGap, BlockPick, MeasuredBlock, ScrollAnchor,
    ScrollAnchorStatus,
};
pub use egui_commonmark_backend_extended::text_places::{source_at, TextRow};
pub use egui_commonmark_backend_extended::typography::{Measurement, TypographyConfig};
#[cfg(feature = "math")]
pub use egui_commonmark_backend_extended::warm_math_fonts;
/// What the app's HTML export needs to draw code, diagrams and formulas as
/// the viewer does.
pub mod export {
    pub use egui_commonmark_backend_extended::misc::is_remote_image_uri;
    #[cfg(feature = "math")]
    pub use egui_commonmark_backend_extended::misc::math_svg;
    #[cfg(feature = "mermaid")]
    pub use egui_commonmark_backend_extended::misc::mermaid_svg;
    #[cfg(feature = "better_syntax_highlighting")]
    pub use egui_commonmark_backend_extended::misc::{
        bundled_syntax_theme, highlight_code_html, highlight_css, highlight_css_for,
    };
}
pub use egui_commonmark_backend_extended::RenderHtmlFn;
pub use egui_commonmark_backend_extended::RenderMathFn;
#[cfg(feature = "math")]
pub use egui_commonmark_backend_extended::{
    cached_inline_math_height, cached_inline_math_size, render_math, seed_inline_math_size_for_test,
};
pub use parsers::latex_delimiters::ReadText;
pub use parsers::pulldown::shown_text;
pub use parsers::wikilinks::wikilink_destinations;

#[doc(hidden)]
pub use parsers::pulldown::quote_events_laid_out_for_test;
#[doc(hidden)]
pub use parsers::pulldown::rtl_link_spans_for_test;
#[doc(hidden)]
pub use parsers::pulldown::table_cells_measured_for_test;
#[doc(hidden)]
pub use parsers::pulldown::tables_parsed_for_test;
#[doc(hidden)]
pub use parsers::pulldown::{set_table_width_bounds_for_test, table_texts_shaped_for_test};

#[cfg(feature = "macros")]
pub use egui_commonmark_macros_extended::*;

#[cfg(feature = "macros")]
// Do not rely on this directly!
#[doc(hidden)]
pub use egui_commonmark_backend_extended;

use egui_commonmark_backend_extended::*;

fn prepare_show(cache: &mut CommonMarkCache, ctx: &egui::Context) {
    egui_commonmark_backend_extended::prepare_show(cache, ctx);
    #[cfg(feature = "svg")]
    mime_svg_loader::install(ctx);
}

#[derive(Debug, Default)]
pub struct CommonMarkViewer<'f> {
    options: CommonMarkOptions<'f>,
    /// Caller-provided content version. When `Some`, the renderer uses this
    /// as the per-document cache key instead of hashing the entire text on
    /// every frame. Bump this counter on every load/reload.
    content_version: Option<u64>,
    /// Vertical scroll offset to apply this frame. Set this in place of the
    /// caller's old `ScrollArea::vertical_scroll_offset` — when the renderer
    /// owns the ScrollArea (via `show_scrollable`) the caller can no longer
    /// configure it directly.
    pending_scroll_offset: Option<f32>,
    /// Whether this frame must paint the complete document instead of a
    /// viewport slice. Navigation to an already measured Y does not need it.
    force_full_render: bool,
    /// Source byte offset the caller needs measured (a navigation target);
    /// see [`measure_to_source`](Self::measure_to_source).
    measure_to_source: Option<usize>,
    /// Where to keep the reader while the layout changes; see
    /// [`scroll_anchor`](Self::scroll_anchor).
    scroll_anchor: Option<ScrollAnchor>,
    /// Scroll source config for the renderer-owned ScrollArea. Useful when
    /// the caller needs to disable drag-scroll (e.g. to keep text selection
    /// working) while preserving wheel-scroll.
    scroll_source: Option<egui::scroll_area::ScrollSource>,
}

impl<'f> CommonMarkViewer<'f> {
    pub fn new() -> Self {
        Self::default()
    }

    /// The amount of spaces a bullet point is indented. By default this is 4
    /// spaces.
    pub fn indentation_spaces(mut self, spaces: usize) -> Self {
        self.options.indentation_spaces = spaces;
        self
    }

    /// The maximum size images are allowed to be. They will be scaled down if
    /// they are larger
    pub fn max_image_width(mut self, width: Option<usize>) -> Self {
        self.options.max_image_width = width;
        self
    }

    /// The default width of the ui. This is only respected if this is larger than
    /// the [`max_image_width`](Self::max_image_width)
    pub fn default_width(mut self, width: Option<usize>) -> Self {
        self.options.default_width = width;
        self
    }

    /// Independent width bound for tables (markdown and HTML). Lets wide
    /// tables use the full content pane while prose stays at the reading
    /// column set by [`default_width`](Self::default_width).
    pub fn table_max_width(mut self, width: Option<usize>) -> Self {
        self.options.table_max_width = width;
        self
    }

    /// Show alt text when hovering over images. By default this is enabled.
    pub fn show_alt_text_on_hover(mut self, show: bool) -> Self {
        self.options.show_alt_text_on_hover = show;
        self
    }

    /// Allows changing the default implicit `file://` uri scheme.
    /// This does nothing if [`explicit_image_uri_scheme`](`Self::explicit_image_uri_scheme`) is enabled
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().default_implicit_uri_scheme("https://example.org/");
    /// ```
    pub fn default_implicit_uri_scheme<S: Into<String>>(mut self, scheme: S) -> Self {
        self.options.default_implicit_uri_scheme = scheme.into();
        self
    }

    /// By default any image without a uri scheme such as `foo://` is assumed to
    /// be of the type `file://`. This assumption can sometimes be wrong or be done
    /// incorrectly, so if you want to always be explicit with the scheme then set
    /// this to `true`
    pub fn explicit_image_uri_scheme(mut self, use_explicit: bool) -> Self {
        self.options.use_explicit_uri_scheme = use_explicit;
        self
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Set the syntax theme to be used inside code blocks in light mode
    pub fn syntax_theme_light<S: Into<String>>(mut self, theme: S) -> Self {
        self.options.theme_light = theme.into();
        self
    }

    #[cfg(feature = "better_syntax_highlighting")]
    /// Set the syntax theme to be used inside code blocks in dark mode
    pub fn syntax_theme_dark<S: Into<String>>(mut self, theme: S) -> Self {
        self.options.theme_dark = theme.into();
        self
    }

    /// Specify what kind of alerts are supported. This can also be used to localize alerts.
    ///
    /// By default [github flavoured markdown style alerts](https://docs.github.com/en/get-started/writing-on-github/getting-started-with-writing-and-formatting-on-github/basic-writing-and-formatting-syntax#alerts)
    /// are used
    pub fn alerts(mut self, alerts: AlertBundle) -> Self {
        self.options.alerts = alerts;
        self
    }

    /// Allows rendering math. This has to be done manually as you might want a different
    /// implementation for the web and native.
    ///
    /// The example is template code for rendering a svg image. Make sure to enable the
    /// `egui_extras/svg` feature for the result to show up.
    ///
    /// ## Example
    ///
    /// ```
    /// # use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// let mut math_images = Rc::new(RefCell::new(HashMap::new()));
    /// CommonMarkViewer::new()
    ///     .render_math_fn(Some(&move |ui, math, inline| {
    ///         let mut map = math_images.borrow_mut();
    ///         let svg = map
    ///             .entry(math.to_string())
    ///             .or_insert_with(|| {
    ///                 if inline {
    ///                     // render as inline
    ///                     // dummy data for the example
    ///                     Arc::new([0])
    ///                 } else {
    ///                     Arc::new([0])
    ///                 }
    ///             });
    ///
    ///     let uri = format!("{}.svg", egui::IdSalt::new(math).value());
    ///     ui.add(
    ///          egui::Image::new(egui::ImageSource::Bytes {
    ///             uri: uri.into(),
    ///             bytes: egui::load::Bytes::Shared(svg.clone()),
    ///          })
    ///          .fit_to_original_size(1.0),
    ///     );
    ///     }));
    /// ```
    pub fn render_math_fn(mut self, func: Option<&'f RenderMathFn>) -> Self {
        self.options.math_fn = func;
        self
    }

    /// Allows custom handling of html. Enabling this will disable plain text rendering
    /// of html blocks. Nodes are included in the provided text
    pub fn render_html_fn(mut self, func: Option<&'f RenderHtmlFn>) -> Self {
        self.options.html_fn = func;
        self
    }

    // ========== Typography Methods ==========

    /// Opt into the named font family used for markdown strong text.
    ///
    /// Callers must register `STRONG_FONT_FAMILY` with egui before enabling
    /// this option. The default stays off so generic library consumers do not
    /// emit an unregistered font family for `**strong**` spans.
    pub fn use_strong_font_family(mut self, enabled: bool) -> Self {
        self.options.use_strong_font_family = enabled;
        self
    }

    /// Draw emphasis in the italic faces registered as `EMPHASIS_FONT_FAMILY`
    /// and `STRONG_EMPHASIS_FONT_FAMILY` instead of slanting the text.
    pub fn use_emphasis_font_family(mut self, enable: bool) -> Self {
        self.options.use_emphasis_font_family = enable;
        self
    }

    /// Draw tables with a line under each row and nothing else.
    pub fn table_lines_only(mut self, enable: bool) -> Self {
        self.options.table_lines_only = enable;
        self
    }

    /// Draw headings in the font family registered as `HEADING_FONT_FAMILY`.
    ///
    /// Callers must register that family with egui before enabling this.
    pub fn use_heading_font_family(mut self, enable: bool) -> Self {
        self.options.use_heading_font_family = enable;
        self
    }

    /// Measure a large document over several frames in
    /// [`show_scrollable`](Self::show_scrollable).
    ///
    /// Off by default: the first frame lays out the whole document to find
    /// its extent and block positions. With this on, the first frame lays out
    /// only the top of the document; later frames paint the visible part and
    /// measure the rest in time-limited chunks, and the scroll extent is an
    /// estimate until measurement finishes. Scrolling past the measured part,
    /// a scroll offset passed in, and [`force_full_render`](Self::force_full_render)
    /// measure what they need at once.
    pub fn progressive_measure(mut self, enabled: bool) -> Self {
        self.options.progressive_measure = enabled;
        self
    }

    /// Test hook: with progressive measurement, measure `blocks` block
    /// boundaries per frame instead of using the time budget.
    #[doc(hidden)]
    pub fn progressive_measure_blocks(mut self, blocks: Option<usize>) -> Self {
        self.options.progressive_measure_blocks = blocks;
        self
    }

    /// Fetch images whose URI is `http://` or `https://`. On by default.
    ///
    /// When off, such an image is drawn as a small placeholder with its alt
    /// text (or host) and nothing is requested from the network.
    /// [`CommonMarkCache::blocked_remote_image_count`] counts the placeholders
    /// and [`CommonMarkCache::take_remote_images_request`] reports a click on
    /// one, so the caller can offer to load them.
    pub fn load_remote_images(mut self, enabled: bool) -> Self {
        self.options.load_remote_images = enabled;
        self
    }

    /// Empty space above the document's first block, which scrolls away with
    /// it. None by default.
    pub fn top_padding(mut self, points: f32) -> Self {
        self.options.top_padding = points;
        self
    }

    /// Keep `points` free right of the text, for what the app draws beside
    /// it. The column stays centred in the pane while there is room for both,
    /// else it moves left and then gets narrower. Only for `show_scrollable`.
    pub fn side_room(mut self, points: f32) -> Self {
        self.options.side_room = points;
        self
    }

    /// Let a picture, a diagram or a table of the page that is wider than the
    /// text reach up to `left` and `right` points past it (a picture only with
    /// room at the left too). The caller sees to
    /// it that there is room.
    pub fn wide(mut self, left: f32, right: f32) -> Self {
        self.options.wide = [left, right];
        self
    }

    /// Draw first-level headings this much larger than usual.
    pub fn title_scale(mut self, scale: f32) -> Self {
        self.options.title_scale = scale;
        self
    }

    /// Whether the document has a scroll bar of the viewer's; without, the app
    /// draws one. Those of its tables and code stay. Only for
    /// `show_scrollable`.
    pub fn scroll_bar(mut self, shown: bool) -> Self {
        self.options.scroll_bar = shown;
        self
    }

    /// Draw the column `points` further right than its width puts it, or left
    /// where negative. No part of the layout. Only for `show_scrollable` with
    /// progressive measuring.
    pub fn column_shift(mut self, points: f32) -> Self {
        self.options.column_shift = points;
        self
    }

    /// Fade out at the top and bottom only in this range across the screen,
    /// for a page narrower than the viewer. Only for `show_scrollable`.
    pub fn fade_x(mut self, x: Option<egui::Rangef>) -> Self {
        self.options.fade_x = x;
        self
    }

    /// Let the checkboxes of task items take clicks. Off by default. The
    /// viewer does not change the text: read the clicked marker's place from
    /// [`CommonMarkCache::take_clicked_task`] after the pass, and change it.
    pub fn clickable_tasks(mut self, enabled: bool) -> Self {
        self.options.clickable_tasks = enabled;
        self
    }

    /// Report clicks on the document's text, which
    /// [`CommonMarkCache::take_text_click`] gives as source bytes after the
    /// pass. Off by default, and only with
    /// [`show_scrollable`](Self::show_scrollable).
    pub fn text_clicks(mut self, enabled: bool) -> Self {
        self.options.text_clicks = enabled;
        self
    }

    /// Tell where the text on screen lies and which source bytes it shows:
    /// [`CommonMarkCache::text_rows`] after the pass. Off by default, and
    /// only with [`show_scrollable`](Self::show_scrollable).
    pub fn text_places(mut self, enabled: bool) -> Self {
        self.options.text_places = enabled;
        self
    }

    /// Leave a gap instead of drawing one top-level block, to draw an editor
    /// for it there: [`CommonMarkCache::block_gap_rect`] gives its place
    /// after the pass. Only with [`show_scrollable`](Self::show_scrollable).
    pub fn block_gap(mut self, gap: Option<BlockGap>) -> Self {
        self.options.block_gap = gap;
        self
    }

    /// Number the lines of code blocks in a gutter on their left. Off by
    /// default. The numbers are painted, not text, so selecting the code or
    /// its copy button never includes them.
    pub fn code_line_numbers(mut self, enabled: bool) -> Self {
        self.options.code_line_numbers = enabled;
        self
    }

    /// Colour code blocks on a thread of their own, ahead of the reader, so
    /// that the first block of a language does not hold up the frame it comes
    /// into view in. Off by default: a block's colours may then come a few
    /// frames after its text.
    pub fn colour_code_ahead(mut self, enabled: bool) -> Self {
        self.options.colour_code_ahead = enabled;
        self
    }

    /// See [`CommonMarkOptions::inline_code_scale`].
    pub fn inline_code_scale(mut self, scale: f32) -> Self {
        self.options.inline_code_scale = scale;
        self
    }

    /// The text colour of inline code. `None` (the default) keeps the
    /// surrounding text's colour. The background is egui's
    /// `Visuals::code_bg_color`.
    pub fn inline_code_color(mut self, color: Option<egui::Color32>) -> Self {
        self.options.inline_code_color = color;
        self
    }

    /// Parse a leading `---` block as YAML frontmatter and render it as a
    /// key/value table instead of as document content.
    ///
    /// Off by default. This changes how the document is *parsed*, not only how
    /// it is painted: with it off, `---` opens a thematic break and the
    /// metadata lines become an ordinary paragraph. Enabling it by default
    /// would therefore change existing consumers' output.
    pub fn render_frontmatter(mut self, enabled: bool) -> Self {
        self.options.render_frontmatter = enabled;
        self
    }

    /// Parse Obsidian-style wikilinks: `[[target]]` shows `target` and
    /// `[[target|label]]` shows `label`, both as links whose destination is
    /// [`wikilink_destination`]`(target)`. Register a link hook for that
    /// destination to handle the click; without one a click does nothing.
    ///
    /// `![[target]]` stays an image when `target` names one (`png`, `jpg`,
    /// `svg`, …) and is shown as a link otherwise, since embedding a note is
    /// not supported. Text such as `[[1, 2], [3, 4]]`, whose target would
    /// contain a bracket, stays text.
    ///
    /// Off by default, like [`render_frontmatter`](Self::render_frontmatter):
    /// it changes how `[[…]]` is parsed.
    pub fn wikilinks(mut self, enabled: bool) -> Self {
        self.options.wikilinks = enabled;
        self
    }

    /// Lay out GitHub-style `<details>` blocks: a summary row with a
    /// disclosure triangle that opens and closes the Markdown between
    /// `<details>` and `</details>`, closed unless the tag says `open`.
    ///
    /// Only blocks at the top level of the document (or of an open block's
    /// body) are recognised; a `<details>` inside a list, quote, footnote or
    /// table, and unbalanced tags, stay plain HTML. A reader's choice
    /// survives a reload of the same text. With this on, a
    /// [`Self::measure_to_source`] target inside a closed block opens it, so
    /// a heading or find-bar jump lands on visible text.
    ///
    /// Off by default, so other consumers keep seeing the HTML blocks as
    /// before.
    pub fn details(mut self, enabled: bool) -> Self {
        self.options.details = enabled;
        self
    }

    /// Give each top-level heading a ▸/▾ toggle that hides its section: the
    /// blocks up to the next heading of the same or a higher level, the end
    /// of a `<details>` body holding the heading, or the end of the document.
    /// The heading row stays. Headings inside lists, quotes and footnotes get
    /// no toggle, nor does a heading with nothing under it.
    ///
    /// The toggle sits in the margin before the heading (after its text when
    /// the column has no margin), on the right for a right-to-left heading.
    /// It is an AccessKit disclosure triangle. The state is kept like a
    /// `<details>` block's (see [`Self::details`]): by the heading's text and
    /// its occurrence, so it survives a reload of the same text, and a
    /// [`Self::measure_to_source`] target or a new [`Self::scroll_anchor`]
    /// inside a folded section unfolds it.
    ///
    /// Off by default.
    pub fn heading_folding(mut self, enabled: bool) -> Self {
        self.options.heading_folding = enabled;
        self
    }

    /// Keep the open state of `<details>` regions and heading sections apart
    /// per `scope`, such as the document's path, when one viewer id (a tab)
    /// shows several documents in turn. Without it, a section folded in one
    /// document is folded in the next one with a heading of the same text.
    pub fn fold_scope(mut self, scope: impl std::hash::Hash) -> Self {
        use std::hash::Hasher as _;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        scope.hash(&mut hasher);
        self.options.fold_scope = Some(hasher.finish());
        self
    }

    /// Size of rendered formulas as a multiple of the resolved Body font size.
    ///
    /// `1.0` (the default) renders math at the same point size as body text.
    /// Math glyphs and dense fractions read as perceptually smaller than prose
    /// at equal point size, so a value slightly above 1.0 is often more
    /// legible. Application zoom is not a substitute — it scales the whole UI,
    /// leaving formulas and their surrounding text in the same ratio.
    ///
    /// Values are clamped to at least 1pt.
    pub fn math_scale(mut self, scale: f32) -> Self {
        self.options.math_scale = scale;
        self
    }

    /// Set line height as a multiplier of font size.
    ///
    /// Recommended value: 1.5 (per WCAG 2.1 SC 1.4.12)
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().line_height(1.5); // 150% of font size
    /// ```
    pub fn line_height(mut self, multiplier: f32) -> Self {
        self.options.typography.line_height = Some(Measurement::Multiplier(multiplier));
        self
    }

    /// Set line height as absolute pixels.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().line_height_px(24.0); // 24 pixels
    /// ```
    pub fn line_height_px(mut self, pixels: f32) -> Self {
        self.options.typography.line_height = Some(Measurement::Pixels(pixels));
        self
    }

    /// Set paragraph spacing as a multiplier of font size.
    ///
    /// This adds extra space between paragraphs beyond the default.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().paragraph_spacing(1.5); // 150% of font size
    /// ```
    pub fn paragraph_spacing(mut self, multiplier: f32) -> Self {
        self.options.typography.paragraph_spacing = Some(Measurement::Multiplier(multiplier));
        self
    }

    /// Set paragraph spacing as absolute pixels.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().paragraph_spacing_px(24.0); // 24 pixels
    /// ```
    pub fn paragraph_spacing_px(mut self, pixels: f32) -> Self {
        self.options.typography.paragraph_spacing = Some(Measurement::Pixels(pixels));
        self
    }

    /// Set spacing above headings as a multiplier of font size.
    ///
    /// Recommended value: 2.0
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().heading_spacing_above(2.0); // 200% of font size
    /// ```
    pub fn heading_spacing_above(mut self, multiplier: f32) -> Self {
        self.options.typography.heading_spacing_above = Some(Measurement::Multiplier(multiplier));
        self
    }

    /// Set spacing above headings as absolute pixels.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().heading_spacing_above_px(32.0); // 32 pixels
    /// ```
    pub fn heading_spacing_above_px(mut self, pixels: f32) -> Self {
        self.options.typography.heading_spacing_above = Some(Measurement::Pixels(pixels));
        self
    }

    /// Set spacing below headings as a multiplier of font size.
    ///
    /// Recommended value: 0.5
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().heading_spacing_below(0.5); // 50% of font size
    /// ```
    pub fn heading_spacing_below(mut self, multiplier: f32) -> Self {
        self.options.typography.heading_spacing_below = Some(Measurement::Multiplier(multiplier));
        self
    }

    /// Set spacing below headings as absolute pixels.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().heading_spacing_below_px(8.0); // 8 pixels
    /// ```
    pub fn heading_spacing_below_px(mut self, pixels: f32) -> Self {
        self.options.typography.heading_spacing_below = Some(Measurement::Pixels(pixels));
        self
    }

    /// Set line height for code blocks as a multiplier of font size.
    ///
    /// Recommended value: 1.3 (PPIG Conference research)
    /// Code benefits from tighter line height than prose (1.2-1.4× vs 1.5×)
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().code_line_height(1.3); // 130% of font size
    /// ```
    pub fn code_line_height(mut self, multiplier: f32) -> Self {
        self.options.typography.code_line_height = Some(Measurement::Multiplier(multiplier));
        self
    }

    /// Set line height for code blocks as absolute pixels.
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().code_line_height_px(18.0); // 18 pixels
    /// ```
    pub fn code_line_height_px(mut self, pixels: f32) -> Self {
        self.options.typography.code_line_height = Some(Measurement::Pixels(pixels));
        self
    }

    /// Apply evidence-based typography defaults for optimal readability.
    ///
    /// Based on peer-reviewed HCI research, WCAG 2.1, and vision science:
    /// - Line height: 1.5× (WCAG 2.1 SC 1.4.12, Reading University)
    /// - Code line height: 1.3× (PPIG Conference research)
    /// - Paragraph spacing: 2.0× font size (WCAG 1.4.12)
    /// - Heading spacing above: 2.0× font size
    /// - Heading spacing below: 0.75× font size
    ///
    /// # Example
    /// ```
    /// # use egui_commonmark_extended::CommonMarkViewer;
    /// CommonMarkViewer::new().typography_recommended();
    /// ```
    pub fn typography_recommended(mut self) -> Self {
        self.options.typography = TypographyConfig::recommended();
        self
    }

    /// Caller-provided content version. Bumped by the caller on every
    /// load/reload of the source text. Only consulted by `show_scrollable`;
    /// `show` falls back to its internal content-hash cache.
    pub fn content_version(mut self, version: u64) -> Self {
        self.content_version = Some(version);
        self
    }

    /// Vertical scroll offset to apply this frame. Pass `None` (or omit the
    /// call) to leave the scroll position untouched.
    ///
    /// Use this instead of the caller setting `vertical_scroll_offset` on an
    /// outer `ScrollArea` — `show_scrollable` owns the ScrollArea internally.
    pub fn pending_scroll_offset(mut self, offset: Option<f32>) -> Self {
        self.pending_scroll_offset = offset;
        self
    }

    /// Paint the complete document this frame so off-screen target positions
    /// can be measured. Keep this disabled for scrolling to a cached position.
    pub fn force_full_render(mut self, force: bool) -> Self {
        self.force_full_render = force;
        self
    }

    /// With [`progressive_measure`](Self::progressive_measure): the caller
    /// needs the document measured up to this source byte offset, typically
    /// a heading or a search match it wants to scroll to. Measurement
    /// continues with a larger
    /// per-frame time budget until the measured part reaches the offset, so
    /// the target's position is recorded within a few frames without laying
    /// out the whole document in one frame the way
    /// [`force_full_render`](Self::force_full_render) does. The current view
    /// keeps painting meanwhile. Pass `None` when there is no target.
    pub fn measure_to_source(mut self, offset: Option<usize>) -> Self {
        self.measure_to_source = offset;
        self
    }

    /// Keep the reader at a place in the document while its layout changes,
    /// typically after the text was reloaded (md-viewer devlog 157): the
    /// block holding a source offset at a distance from the top of the pane,
    /// or the end of the document. The viewer measures toward it, moves the
    /// view there in the same frame (the pass painted at the old offset is
    /// discarded) and follows it while formulas, diagrams and images settle.
    /// Pass the same anchor every frame until
    /// [`CommonMarkCache::scroll_anchor_status`] says
    /// [`ScrollAnchorStatus::Released`]: the reader scrolled, an explicit
    /// [`pending_scroll_offset`](Self::pending_scroll_offset) was given, or
    /// the column width changed. Pass `None` to drop it.
    pub fn scroll_anchor(mut self, anchor: Option<ScrollAnchor>) -> Self {
        self.scroll_anchor = anchor;
        self
    }

    /// Configure which scroll inputs the renderer-owned ScrollArea reacts to.
    ///
    /// Default is whatever `egui::ScrollArea::vertical()` provides. Callers
    /// can pass e.g. `ScrollSource { drag: false, scroll_bar: true,
    /// mouse_wheel: true }` to preserve text selection while scrolling.
    pub fn scroll_source(mut self, source: egui::scroll_area::ScrollSource) -> Self {
        self.scroll_source = Some(source);
        self
    }

    /// Shows rendered markdown
    pub fn show(
        self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &str,
    ) -> egui::InnerResponse<()> {
        prepare_show(cache, ui.ctx());

        let (response, _) = parsers::pulldown::CommonMarkViewerInternal::new().show(
            ui,
            cache,
            &self.options,
            text,
            None,
        );

        response
    }

    /// Shows rendered markdown, and allows the rendered ui to mutate the source text.
    ///
    /// The only currently implemented mutation is allowing checkboxes to be toggled through the ui.
    pub fn show_mut(
        mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &mut String,
    ) -> egui::InnerResponse<()> {
        self.options.mutable = true;
        prepare_show(cache, ui.ctx());

        let (mut inner_response, checkmark_events) =
            parsers::pulldown::CommonMarkViewerInternal::new().show(
                ui,
                cache,
                &self.options,
                text,
                None,
            );

        // Update source text for checkmarks that were clicked
        for ev in checkmark_events {
            if ev.checked {
                text.replace_range(ev.span, "[x]")
            } else {
                text.replace_range(ev.span, "[ ]")
            }

            inner_response.response.mark_changed();
        }

        inner_response
    }

    /// Shows markdown inside a [`ScrollArea`] with viewport-clipped rendering.
    ///
    /// Renders only the events whose layout y-positions intersect the visible
    /// viewport, using waypoints (split_points) populated on the first paint
    /// and a layout signature (width / font size / theme) that invalidates
    /// them when the rendering context changes.
    ///
    /// # Content change contract
    ///
    /// Pass a monotonic [`content_version`] that the caller bumps on every
    /// content reload, so the renderer can drop the per-document cache without
    /// hashing the entire text on every frame. When `content_version` is
    /// unset, the renderer falls back to a content hash.
    ///
    /// [`ScrollArea`]: egui::ScrollArea
    /// [`content_version`]: CommonMarkViewer::content_version
    #[cfg(feature = "pulldown_cmark")]
    pub fn show_scrollable(
        self,
        source_id: impl std::hash::Hash + std::fmt::Debug,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &str,
    ) -> egui::scroll_area::ScrollAreaOutput<()> {
        prepare_show(cache, ui.ctx());
        parsers::pulldown::CommonMarkViewerInternal::new().show_scrollable(
            Id::unique(source_id),
            ui,
            cache,
            &self.options,
            text,
            self.content_version,
            self.pending_scroll_offset,
            self.force_full_render,
            self.measure_to_source,
            self.scroll_anchor,
            self.scroll_source,
        )
    }
}

pub(crate) struct ListLevel {
    current_number: Option<u64>,
}

#[derive(Default)]
pub(crate) struct List {
    items: Vec<ListLevel>,
    has_list_begun: bool,
    /// Marker slots reserved by `start_item` but not painted yet, waiting for
    /// the item's first line to be laid out.
    pending_markers: Vec<(ListMarkerSlot, ListMarkerKind)>,
    /// The source start of the pending checkbox, when it takes clicks.
    pending_task: Option<usize>,
    clicked_task: Option<usize>,
}

std::thread_local! {
    static LIST_ITEMS_STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many list items this thread has started laying out. A frame lays out
/// only the items of a long top-level list near the viewport (devlog 132);
/// tests read this to check that.
#[doc(hidden)]
pub fn list_items_started_for_test() -> usize {
    LIST_ITEMS_STARTED.with(std::cell::Cell::get)
}

impl List {
    /// The state between two items of a top-level list, as a pass that starts
    /// there needs it: one level, numbered from `current_number`, with the
    /// next item's row already open (see [`Self::open_next_item_row`]).
    pub fn resumed_top_level(current_number: Option<u64>) -> Self {
        Self {
            items: vec![ListLevel { current_number }],
            has_list_begun: false,
            pending_markers: Vec::new(),
            pending_task: None,
            clicked_task: None,
        }
    }

    /// The state between two nested items of a top-level item, as a pass that
    /// starts there needs it: two levels, numbered from `outer` and `nested`,
    /// with the next nested item's row already open (devlog 151).
    pub fn resumed_nested(outer: Option<u64>, nested: Option<u64>) -> Self {
        Self {
            items: vec![
                ListLevel {
                    current_number: outer,
                },
                ListLevel {
                    current_number: nested,
                },
            ],
            has_list_begun: false,
            pending_markers: Vec::new(),
            pending_task: None,
            clicked_task: None,
        }
    }

    /// Number the next item of the outermost level gets, `None` for bullets.
    pub fn outer_number(&self) -> Option<u64> {
        self.items.first().and_then(|level| level.current_number)
    }

    /// Number the next item of the innermost level gets, `None` for bullets.
    pub fn current_number(&self) -> Option<u64> {
        self.items.last().and_then(|level| level.current_number)
    }

    /// Start the next item's row now instead of in [`Self::start_item`].
    /// That is the first thing `start_item` does, after flushing markers
    /// that the previous item's end has already flushed, so the layout is the
    /// same; but the boundary between the items then sits at the top of the
    /// next item's row, where a pass can start (devlog 132).
    pub fn open_next_item_row(&mut self, ui: &mut egui::Ui) {
        self.flush_pending_markers(ui, None);
        newline(ui);
        self.has_list_begun = false;
    }

    pub fn start_level_with_number(&mut self, start_number: u64) {
        self.items.push(ListLevel {
            current_number: Some(start_number),
        });
    }

    pub fn start_level_without_number(&mut self) {
        self.items.push(ListLevel {
            current_number: None,
        });
    }

    pub fn is_inside_a_list(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn is_last_level(&self) -> bool {
        self.items.len() == 1
    }

    /// Start a list item. A right-to-left item (#108) reserves nothing on the
    /// left: its marker kind is returned and painted to the right of the
    /// item's text once that is laid out (`render_rtl_item`).
    pub fn start_item(
        &mut self,
        ui: &mut egui::Ui,
        options: &CommonMarkOptions,
        rtl: bool,
    ) -> Option<ListMarkerKind> {
        // A nested list starts a new item before the outer item has painted any
        // text; flush the outer marker here so it stays on its own row.
        LIST_ITEMS_STARTED.with(|count| count.set(count.get() + 1));
        self.flush_pending_markers(ui, None);

        // To ensure that newlines are only inserted within the list and not before it
        if self.has_list_begun {
            newline(ui);
        } else {
            self.has_list_begun = true;
        }

        let len = self.items.len();
        if rtl {
            let item = self.items.last_mut()?;
            return Some(match &mut item.current_number {
                Some(number) => {
                    let kind = ListMarkerKind::Number(number.to_string());
                    *number += 1;
                    kind
                }
                None if len > 1 => ListMarkerKind::BulletHollow,
                None => ListMarkerKind::Bullet,
            });
        }
        if let Some(item) = self.items.last_mut() {
            // A nested list starts at its parent's text already.
            let indent = if len > 1 {
                options.indentation_spaces
            } else {
                0
            };
            ui.label(" ".repeat(indent));

            // The marker's box must match the item text's line box, and the
            // text's line height is resolved against the font size. Resolving
            // against `text_style_height` (the font's natural ≈1.2× height)
            // makes the box 27.6 px where the text's line box is 24 px at a
            // 16 px body with a 1.5× line height — that mismatch is what pushed
            // this line's glyphs down (issue #196).
            let row_height = crate::parsers::pulldown::body_line_height(ui, options);

            let slot = reserve_list_marker(ui, row_height);
            let kind = if let Some(number) = &mut item.current_number {
                let kind = ListMarkerKind::Number(number.to_string());
                *number += 1;
                kind
            } else if len > 1 {
                ListMarkerKind::BulletHollow
            } else {
                ListMarkerKind::Bullet
            };

            // The marker cannot be painted yet. egui anchors a wrapping label's
            // galley at the cursor's top edge and sizes its first row from the
            // cursor's height at label time, so anything that still joins this
            // line — the task checkbox, inline images, the text itself — moves
            // the text relative to this slot. Paint once the item's first text
            // is about to be laid out (`flush_pending_markers`); items whose
            // first content is not text are covered by the fallbacks.
            self.pending_markers.push((slot, kind));
        } else {
            unreachable!();
        }

        ui.add_space(LIST_MARKER_GAP);
        None
    }

    /// Nesting depth of the current item: 1 for a top-level list.
    pub fn depth(&self) -> usize {
        self.items.len()
    }

    /// Turn the item's bullet into a checkbox. `false` for a numbered item, or
    /// when no marker is outstanding: the box is then drawn beside it.
    /// `source`, where the task's marker starts, makes the box take clicks.
    pub fn mark_task(&mut self, checked: bool, source: Option<usize>) -> bool {
        match self.pending_markers.last_mut() {
            Some((_, kind @ (ListMarkerKind::Bullet | ListMarkerKind::BulletHollow))) => {
                *kind = ListMarkerKind::Task(checked);
                self.pending_task = source;
                true
            }
            _ => false,
        }
    }

    /// Paint every reserved list marker that is still outstanding.
    ///
    /// `format` is the text format of the label the markers are being aligned
    /// with; `None` falls back to the body style. Must be called right before
    /// that label is laid out, with no widget in between, so the cursor egui
    /// reads here is the cursor the label will read.
    pub fn flush_pending_markers(&mut self, ui: &mut egui::Ui, format: Option<egui::TextFormat>) {
        if self.pending_markers.is_empty() {
            return;
        }
        for (slot, kind) in self.pending_markers.drain(..) {
            let task = paint_list_marker(ui, &slot, &kind, format.as_ref());
            if let (Some(rect), ListMarkerKind::Task(checked)) = (task, kind) {
                if let Some(source) = self.pending_task.take() {
                    if task_box_clicked(ui, rect, source, checked) {
                        self.clicked_task = Some(source);
                    }
                }
            }
        }
    }

    /// The marker of the task whose box was clicked, once.
    pub fn take_clicked_task(&mut self) -> Option<usize> {
        self.clicked_task.take()
    }

    pub fn end_level(&mut self, ui: &mut egui::Ui, insert_newline: bool) {
        self.items.pop();

        if self.items.is_empty() && insert_newline {
            newline(ui);
        }
    }
}
