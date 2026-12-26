// SPDX-License-Identifier: GPL-3.0-or-later
//! File → Export as HTML (devlog 181): one self-contained page for a
//! document, drawn as the viewer draws it where the viewer's renderer can
//! provide it. Code blocks are highlighted with the viewer's syntaxes and
//! themes, mermaid diagrams and formulas become SVG, and local images are
//! embedded as `data:` URIs, so the page needs no other file. It holds no
//! script of its own, except the page File → Print… opens (devlog 196).

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::code_theme::{DEFAULT_CODE_THEME_DARK, DEFAULT_CODE_THEME_LIGHT};
use crate::heading_slug::{heading_slug, HeadingAnchors};
use base64::Engine as _;
use egui_commonmark_extended::SyntaxTheme;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, LinkType, Options, Tag, TagEnd};

/// The size formulas are set at, in points: the body text's 16 px.
const MATH_SIZE_PT: f32 = 12.0;
/// The space `math_page` leaves below an inline formula's layout box, in
/// points (6 pt above it); the stylesheet's `.math-inline svg` margins take
/// both back.
const INLINE_MATH_PAD_BOTTOM: f32 = 9.0;

/// What an export needs to know about the document besides its text.
pub struct ExportInput {
    /// The Markdown text.
    pub markdown: String,
    /// The file the text came from (for a stdin tab its pseudo path); local
    /// images and relative links resolve against its folder.
    pub document_path: PathBuf,
    /// The page's `<title>`.
    pub title: String,
    /// The file each `[[wikilink]]` resolved to, keyed by its destination
    /// (`Tab::wikilink_paths`).
    pub wikilinks: HashMap<String, PathBuf>,
    /// The code themes chosen under Settings → Code (devlog 201); `None`
    /// writes the default ones.
    pub code_colours: Option<CodeColours>,
}

/// Where a code theme for the page comes from: a bundled theme by name, or
/// a `.tmTheme` file already read.
#[derive(Clone)]
pub enum ThemeSource {
    Bundled(String),
    Custom(Box<SyntaxTheme>),
}

/// The code themes a page is written with: `light` for light screens and
/// paper, `dark` for screens in dark mode.
#[derive(Clone)]
pub struct CodeColours {
    pub light: ThemeSource,
    pub dark: ThemeSource,
}

impl CodeColours {
    /// The stylesheet for the page's highlighted code. A bundled name that
    /// does not exist (a theme file since deleted) gives the default theme.
    fn css(&self) -> String {
        let resolve = |source: &ThemeSource, default: &str| match source {
            ThemeSource::Custom(theme) => Some((**theme).clone()),
            ThemeSource::Bundled(name) => {
                egui_commonmark_extended::export::bundled_syntax_theme(name)
                    .or_else(|| egui_commonmark_extended::export::bundled_syntax_theme(default))
            }
        };
        match (
            resolve(&self.light, DEFAULT_CODE_THEME_LIGHT),
            resolve(&self.dark, DEFAULT_CODE_THEME_DARK),
        ) {
            (Some(light), Some(dark)) => {
                egui_commonmark_extended::export::highlight_css_for(&light, &dark)
            }
            _ => highlight_css(),
        }
    }
}

/// The default dark code theme sits on the page's own colour, as in the
/// viewer, where its words are easier to read; a chosen one brings its
/// ground.
fn default_code_ground(colours: Option<&CodeColours>) -> &'static str {
    let default = match colours.map(|colours| &colours.dark) {
        None => true,
        Some(ThemeSource::Bundled(name)) => {
            name == DEFAULT_CODE_THEME_DARK
                || egui_commonmark_extended::export::bundled_syntax_theme(name).is_none()
        }
        Some(ThemeSource::Custom(_)) => false,
    };
    if default {
        "@media screen and (prefers-color-scheme: dark) { pre.hl-code { background: var(--code-bg); } }\n"
    } else {
        ""
    }
}

/// Where a page goes, which decides how it links to other files.
#[derive(Clone, Copy, Debug)]
pub enum PageTarget<'a> {
    /// An HTML file the user keeps, in this folder: wikilinks are made
    /// relative to it.
    File(&'a Path),
    /// A page in the system's temp folder for a headless browser to print to
    /// PDF (devlog 196): links to other files become `file://` URLs of the
    /// document's folder, so they lead where the document's links lead.
    Pdf,
    /// As `Pdf`, and the page opens the browser's print dialog once it has
    /// loaded (File → Print…).
    Print,
}

/// The script the Print page ends with.
pub const PRINT_SCRIPT: &str =
    "<script>window.addEventListener(\"load\", function () { window.print(); });</script>\n";

/// The page for `input`, to be written into `out_dir`: links to other files
/// are made relative to it.
pub fn export_html(input: &ExportInput, out_dir: &Path) -> String {
    export_page(input, PageTarget::File(out_dir))
}

/// The page for `input`, written for `target`.
pub fn export_page(input: &ExportInput, target: PageTarget) -> String {
    let document_dir = input
        .document_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let links = match target {
        PageTarget::File(out_dir) => Links::RelativeTo(out_dir),
        PageTarget::Pdf | PageTarget::Print => Links::Absolute,
    };
    // Only the first block can be front matter (#390).
    let read = egui_commonmark_extended::ReadText::new(&input.markdown, Options::all());
    let events: Vec<Event> = read
        .events_with_all_cells()
        .into_iter()
        .map(|(event, _)| event)
        .collect();
    let ids = heading_ids(&events);
    let events = rewrite_events(events, &ids, &document_dir, links, &input.wikilinks);

    let mut body = String::with_capacity(input.markdown.len() * 2);
    pulldown_cmark::html::push_html(&mut body, events.into_iter());

    let mut page = String::with_capacity(body.len() + 8192);
    page.push_str("<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    page.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    page.push_str("<meta name=\"generator\" content=\"md-viewer\">\n<title>");
    page.push_str(&escape_text(&input.title));
    page.push_str("</title>\n<style>\n");
    page.push_str(PAGE_CSS);
    // The dark colours are for screens only: printed, the page is light.
    let code_css = input
        .code_colours
        .as_ref()
        .map_or_else(highlight_css, CodeColours::css);
    page.push_str(&code_css.replacen(
        "@media (prefers-color-scheme: dark)",
        "@media screen and (prefers-color-scheme: dark)",
        1,
    ));
    page.push_str(default_code_ground(input.code_colours.as_ref()));
    page.push_str("</style>\n</head>\n<body>\n<main>\n");
    page.push_str(&body);
    page.push_str("</main>\n");
    if matches!(target, PageTarget::Print) {
        page.push_str(PRINT_SCRIPT);
    }
    page.push_str("</body>\n</html>\n");
    page
}

/// How a page links to other local files.
#[derive(Clone, Copy)]
enum Links<'a> {
    /// Wikilinks relative to the page's folder; Markdown links as written.
    RelativeTo(&'a Path),
    /// Every local link as a `file://` URL.
    Absolute,
}

/// Whether `dest` names a local file by a relative or absolute path: no
/// scheme (a one-letter one is a Windows drive), not `#fragment` only, not
/// `//host`.
fn is_local_path_link(dest: &str) -> bool {
    if dest.is_empty() || dest.starts_with('#') || dest.starts_with("//") {
        return false;
    }
    let scheme = dest
        .split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| {
            scheme.len() > 1
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        });
    scheme.is_none()
}

/// A local link `dest` as a `file://` URL, resolved against `document_dir`,
/// with its `?query` and `#fragment` kept.
fn absolute_file_link(dest: &str, document_dir: &Path) -> String {
    let split = dest.find(['?', '#']).unwrap_or(dest.len());
    let (path, rest) = dest.split_at(split);
    let decoded = percent_decode(path);
    let path = Path::new(&decoded);
    let path = if path.is_absolute() || decoded.starts_with('/') {
        path.to_path_buf()
    } else {
        document_dir.join(path)
    };
    format!("{}{rest}", crate::desktop_launch::file_uri(&path))
}

/// Each heading's `id`, as GitHub makes them (`HeadingAnchors`, shared with
/// the outline's "Copy Link to Heading" and `#fragment` navigation): the
/// slug of its text, `-1`, `-2` … after a repeat, or its `{#id}`.
pub(crate) fn heading_ids(events: &[Event]) -> Vec<Option<String>> {
    let mut ids = Vec::new();
    let mut anchors = HeadingAnchors::new();
    // The open heading's explicit `{#id}`, and its text so far.
    let mut current: Option<(Option<String>, String)> = None;
    for event in events {
        match event {
            Event::Start(Tag::Heading { id, .. }) => {
                ids.push(None);
                current = Some((id.as_ref().map(|id| id.to_string()), String::new()));
            }
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) => {
                if let Some((_, text)) = current.as_mut() {
                    text.push_str(t);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((explicit, text)) = current.take() {
                    if let Some(last) = ids.last_mut() {
                        *last = Some(anchors.next(&text, explicit.as_deref()));
                    }
                }
            }
            _ => {}
        }
    }
    ids
}

/// The viewer's drawing of the parts `push_html` would leave plain.
fn rewrite_events<'a>(
    events: Vec<Event<'a>>,
    ids: &[Option<String>],
    document_dir: &Path,
    links: Links,
    wikilinks: &HashMap<String, PathBuf>,
) -> Vec<Event<'a>> {
    // Footnotes are written here, not by `push_html`, to give each reference
    // an id and each note a ↩ back to its first reference. Numbers follow
    // `push_html`'s rule: in order of first sight, reference or note.
    let referenced: HashSet<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::FootnoteReference(label) => Some(label.to_string()),
            _ => None,
        })
        .collect();
    let mut footnote_numbers: HashMap<String, usize> = HashMap::new();
    let mut references_seen: HashMap<String, usize> = HashMap::new();
    let mut open_notes: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(events.len());
    let mut headings = ids.iter();
    let mut code: Option<(String, String)> = None;
    for event in events {
        if let Some((_, text)) = code.as_mut() {
            match event {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, text) = code.take().unwrap_or_default();
                    out.push(Event::Html(code_block_html(&lang, &text).into()));
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Heading {
                level,
                id: _,
                classes,
                attrs,
            }) => {
                let id = headings.next().cloned().flatten().map(CowStr::from);
                out.push(Event::Start(Tag::Heading {
                    level,
                    id,
                    classes,
                    attrs,
                }));
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                let lang = info.split_whitespace().next().unwrap_or("").to_owned();
                code = Some((lang, String::new()));
            }
            Event::Start(Tag::BlockQuote(Some(kind))) => {
                let (class, title) = alert_class_and_title(kind);
                out.push(Event::Html(
                    format!(
                        "<blockquote class=\"markdown-alert markdown-alert-{class}\">\n<p class=\"markdown-alert-title\">{title}</p>\n"
                    )
                    .into(),
                ));
            }
            Event::End(TagEnd::BlockQuote(Some(_))) => {
                out.push(Event::Html("</blockquote>\n".into()));
            }
            Event::TaskListMarker(done) => {
                // Named, so that a screen reader says more than "checkbox".
                let (checked, name) = if done {
                    (" checked", "Done")
                } else {
                    ("", "Open")
                };
                out.push(Event::InlineHtml(
                    format!("<input type=\"checkbox\" disabled aria-label=\"{name}\"{checked}>")
                        .into(),
                ));
            }
            Event::FootnoteReference(label) => {
                let number = footnote_number(&mut footnote_numbers, &label);
                let seen = references_seen.entry(label.to_string()).or_insert(0);
                *seen += 1;
                let id = escape_attr(&label);
                out.push(Event::InlineHtml(
                    format!(
                        "<sup class=\"footnote-reference\" id=\"fnref-{id}-{seen}\"><a href=\"#{id}\">{number}</a></sup>"
                    )
                    .into(),
                ));
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let number = footnote_number(&mut footnote_numbers, &label);
                let id = escape_attr(&label);
                out.push(Event::Html(
                    format!(
                        "<div class=\"footnote-definition\" id=\"{id}\"><sup class=\"footnote-definition-label\">{number}</sup>"
                    )
                    .into(),
                ));
                open_notes.push(label.to_string());
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                let mut html = String::new();
                if let Some(label) = open_notes.pop() {
                    if referenced.contains(&label) {
                        let id = escape_attr(&label);
                        html.push_str(&format!(
                            " <a href=\"#fnref-{id}-1\" class=\"footnote-backref\" title=\"Back to the reference\">↩</a>"
                        ));
                    }
                }
                html.push_str("</div>\n");
                out.push(Event::Html(html.into()));
            }
            Event::InlineMath(latex) => out.push(Event::InlineHtml(math_html(&latex, true).into())),
            Event::DisplayMath(latex) => out.push(Event::Html(math_html(&latex, false).into())),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = embedded_image(&dest_url, document_dir)
                    .map(CowStr::from)
                    .unwrap_or(dest_url);
                out.push(Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
            }
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { has_pothole },
                dest_url,
                title,
                id,
            }) => {
                let key = egui_commonmark_extended::wikilink_destination(&dest_url);
                let (note, heading) = dest_url.split_once('#').unwrap_or((&dest_url, ""));
                let mut href = match (wikilinks.get(&key), links) {
                    (Some(path), Links::RelativeTo(out_dir)) => relative_url(out_dir, path),
                    (Some(path), Links::Absolute) => crate::desktop_launch::file_uri(path),
                    (None, _) if note.is_empty() => String::new(),
                    (None, Links::RelativeTo(_)) => format!("{}.md", percent_encode_path(note)),
                    (None, Links::Absolute) => {
                        crate::desktop_launch::file_uri(&document_dir.join(format!("{note}.md")))
                    }
                };
                if !heading.is_empty() {
                    href.push('#');
                    href.push_str(&heading_slug(heading));
                }
                out.push(Event::Start(Tag::Link {
                    link_type: LinkType::WikiLink { has_pothole },
                    dest_url: href.into(),
                    title,
                    id,
                }));
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) if matches!(links, Links::Absolute) && is_local_path_link(&dest_url) => {
                out.push(Event::Start(Tag::Link {
                    link_type,
                    dest_url: absolute_file_link(&dest_url, document_dir).into(),
                    title,
                    id,
                }));
            }
            other => out.push(other),
        }
    }
    out
}

/// A footnote's number: the one it was given, or the next.
fn footnote_number(numbers: &mut HashMap<String, usize>, label: &str) -> usize {
    let next = numbers.len() + 1;
    *numbers.entry(label.to_owned()).or_insert(next)
}

/// The class suffix and title of a GitHub alert (`> [!NOTE]`), as GitHub
/// writes them.
fn alert_class_and_title(kind: pulldown_cmark::BlockQuoteKind) -> (&'static str, &'static str) {
    use pulldown_cmark::BlockQuoteKind;
    match kind {
        BlockQuoteKind::Note => ("note", "Note"),
        BlockQuoteKind::Tip => ("tip", "Tip"),
        BlockQuoteKind::Important => ("important", "Important"),
        BlockQuoteKind::Warning => ("warning", "Warning"),
        BlockQuoteKind::Caution => ("caution", "Caution"),
    }
}

/// A fenced code block: a mermaid diagram as an image of its SVG (an `<img>`
/// keeps each diagram's ids and styles to itself), other code highlighted.
fn code_block_html(lang: &str, text: &str) -> String {
    if lang.eq_ignore_ascii_case("mermaid") {
        if let Some(svg) = mermaid_svg(text) {
            let data = base64::engine::general_purpose::STANDARD.encode(svg.as_bytes());
            return format!(
                "<figure class=\"mermaid\"><img alt=\"diagram\" src=\"data:image/svg+xml;base64,{data}\"></figure>\n"
            );
        }
    }
    let class = if lang.is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{}\"", escape_attr(lang))
    };
    let inner = (!lang.is_empty())
        .then(|| highlight_code_html(text, lang))
        .flatten()
        .unwrap_or_else(|| escape_text(text));
    // `hl-code` is the class of the code theme's own rule (`highlight_css_for`):
    // its text colour and background, as the viewer draws every code block.
    format!("<pre class=\"code hl-code\" tabindex=\"0\"><code{class}>{inner}</code></pre>\n")
}

/// A formula as inline SVG in the text's colour, an inline one lowered so its
/// baseline sits on the text's. One that does not render keeps its source.
fn math_html(latex: &str, inline: bool) -> String {
    match math_svg(latex, inline) {
        Some((svg, height, baseline)) if inline => {
            // The formula's page has `INLINE_MATH_PAD_BOTTOM` below its ink
            // and 6 pt above it (`math_page`); the stylesheet
            // takes both back with negative margins, so a formula does not
            // make its line taller than its ink does. A replaced element sits
            // on its bottom margin edge, the padding's top: the baseline is
            // `below` minus the padding under that edge.
            let below = height * (1.0 - baseline) - INLINE_MATH_PAD_BOTTOM;
            format!("<span class=\"math math-inline\" style=\"vertical-align: -{below:.2}pt\">{svg}</span>")
        }
        Some((svg, _, _)) => {
            format!("<div class=\"math math-display\" tabindex=\"0\">{svg}</div>\n")
        }
        None if inline => format!(
            "<code class=\"math-source\">${}$</code>",
            escape_text(latex)
        ),
        None => format!(
            "<pre class=\"math-source\"><code>$$\n{}\n$$</code></pre>\n",
            escape_text(latex)
        ),
    }
}

fn mermaid_svg(source: &str) -> Option<String> {
    egui_commonmark_extended::export::mermaid_svg(source)
}

fn math_svg(latex: &str, inline: bool) -> Option<(String, f32, f32)> {
    egui_commonmark_extended::export::math_svg(latex, inline, MATH_SIZE_PT).ok()
}

fn highlight_code_html(text: &str, lang: &str) -> Option<String> {
    egui_commonmark_extended::export::highlight_code_html(text, lang)
}

fn highlight_css() -> String {
    egui_commonmark_extended::export::highlight_css()
}

/// A local image as a `data:` URI, or `None` to keep the destination (a
/// remote image, a data URI already, or a file that cannot be read).
fn embedded_image(dest: &str, document_dir: &Path) -> Option<String> {
    if dest.starts_with("data:") || egui_commonmark_extended::export::is_remote_image_uri(dest) {
        return None;
    }
    let raw = dest.strip_prefix("file://").unwrap_or(dest);
    let raw = raw.split(['?', '#']).next().unwrap_or(raw);
    let decoded = percent_decode(raw);
    let path = Path::new(&decoded);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        document_dir.join(path)
    };
    let mime = image_mime(&path)?;
    let bytes = std::fs::read(&path).ok()?;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{data}"))
}

fn image_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        _ => return None,
    })
}

/// `%XX` sequences decoded; anything that does not decode stays as written.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if bytes[i] == b'%' {
            if let Some(byte) = hex {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `to` as a URL relative to the folder `from`, or a `file://` URL when they
/// share no root (another drive).
fn relative_url(from: &Path, to: &Path) -> String {
    let from: Vec<Component> = from.components().collect();
    let to_parts: Vec<Component> = to.components().collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return format!("file://{}", percent_encode_path(&to.to_string_lossy()));
    }
    let mut parts: Vec<String> = vec!["..".to_owned(); from.len() - common];
    parts.extend(
        to_parts[common..]
            .iter()
            .map(|part| part.as_os_str().to_string_lossy().into_owned()),
    );
    percent_encode_path(&parts.join("/"))
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(text: &str) -> String {
    escape_text(text)
}

/// The document's title for the page: its first `#` heading, else the file's
/// name without its extension.
pub fn page_title(document_title: Option<&str>, path: &Path) -> String {
    document_title
        .map(str::to_owned)
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Document".to_owned())
}

/// `notes.md` → `notes.html`.
pub fn default_export_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    format!("{stem}.html")
}

const PAGE_CSS: &str = r#":root {
  color-scheme: light dark;
  --text: #1f2328; --muted: #59636e; --bg: #ffffff; --code-bg: #f6f8fa;
  --border: #d1d9e0; --link: #0969da; --quote: #d1d9e0;
  --note: #0969da; --tip: #1a7f37; --important: #8250df; --warning: #9a6700; --caution: #d1242f;
}
@media screen and (prefers-color-scheme: dark) {
  :root {
    --text: #e6edf3; --muted: #9198a1; --bg: #0d1117; --code-bg: #151b23;
    --border: #3d444d; --link: #4493f8; --quote: #3d444d;
    --note: #4493f8; --tip: #3fb950; --important: #ab7df8; --warning: #d29922; --caution: #f85149;
  }
}
html { background: var(--bg); color: var(--text); }
body { margin: 0; font: 16px/1.6 system-ui, -apple-system, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif; }
main { max-width: 46em; margin: 0 auto; padding: 2em 16px 4em; overflow-wrap: break-word; }
h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.5em 0 0.5em; }
h1 { font-size: 2em; border-bottom: 1px solid var(--border); padding-bottom: 0.3em; }
h2 { font-size: 1.5em; border-bottom: 1px solid var(--border); padding-bottom: 0.3em; }
h3 { font-size: 1.25em; }
a { color: var(--link); text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 0.2em; }
a:hover { text-decoration-thickness: 2px; }
:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }
img { max-width: 100%; }
hr { border: 0; border-top: 1px solid var(--border); margin: 2em 0; }
code { font-family: ui-monospace, "SFMono-Regular", "DejaVu Sans Mono", Menlo, Consolas, monospace; font-size: 0.9em;
  background: var(--code-bg); padding: 0.15em 0.35em; border-radius: 4px; }
pre { background: var(--code-bg); padding: 0.9em 1em; border-radius: 6px; overflow-x: auto; line-height: 1.45; }
pre code { background: none; padding: 0; font-size: 0.875em; }
pre.hl-code { box-shadow: inset 0 0 0 1px var(--border); }
blockquote { margin: 1em 0; padding: 0 1em; color: var(--muted); border-left: 0.25em solid var(--quote); }
.markdown-alert { color: var(--text); padding: 0.5em 1em; }
.markdown-alert > :last-child { margin-bottom: 0; }
.markdown-alert-title { font-weight: 600; margin: 0 0 0.5em; }
.markdown-alert-note .markdown-alert-title { color: var(--note); }
.markdown-alert-tip .markdown-alert-title { color: var(--tip); }
.markdown-alert-important .markdown-alert-title { color: var(--important); }
.markdown-alert-warning .markdown-alert-title { color: var(--warning); }
.markdown-alert-caution .markdown-alert-title { color: var(--caution); }
.markdown-alert-note { border-left-color: var(--note); }
.markdown-alert-tip { border-left-color: var(--tip); }
.markdown-alert-important { border-left-color: var(--important); }
.markdown-alert-warning { border-left-color: var(--warning); }
.markdown-alert-caution { border-left-color: var(--caution); }
table { border-collapse: collapse; display: block; max-width: 100%; overflow-x: auto; margin: 1em 0; }
th, td { border: 1px solid var(--border); padding: 0.4em 0.8em; }
th { font-weight: 600; }
tr:nth-child(2n) td { background: var(--code-bg); }
li > p { margin: 0.25em 0; }
input[type="checkbox"] { margin-right: 0.4em; }
li:has(> input[type="checkbox"]), li:has(> p:first-child > input[type="checkbox"]) { list-style: none; }
li:has(> input[type="checkbox"]) > input { margin-left: -1.4em; }
.math-inline svg { display: inline; margin: -6pt 0 -9pt; }
.math-display { text-align: center; overflow-x: auto; margin: 1em 0; }
.math svg { overflow: visible; }
figure.mermaid { margin: 1em 0; text-align: center; }
figure.mermaid img { background: #ffffff; border-radius: 6px; padding: 0.5em; }
.footnote-definition { font-size: 0.9em; margin-top: 0.5em; }
.footnote-definition p { display: inline; }
.footnote-definition-label { margin-right: 0.4em; }
.footnote-reference a, .footnote-backref { text-decoration: none; padding: 0.2em 0.4em; }
details { margin: 1em 0; }
summary { cursor: pointer; }
@media print {
  :root { color-scheme: light; }
  html { background: #ffffff; color: #1f2328; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
  main { max-width: none; margin: 0; padding: 0; }
  pre { white-space: pre-wrap; overflow: visible; }
  table, .math-display { overflow: visible; }
  pre, table, img, figure, .math-display, .markdown-alert { break-inside: avoid; }
  h1, h2, h3, h4, h5, h6 { break-after: avoid; }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("md-viewer-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn input(markdown: &str, dir: &Path) -> ExportInput {
        ExportInput {
            markdown: markdown.to_owned(),
            document_path: dir.join("doc.md"),
            title: "Doc".to_owned(),
            wikilinks: HashMap::new(),
            code_colours: None,
        }
    }

    #[test]
    fn cells_past_a_tables_columns_are_written() {
        let dir = test_dir("extra-cells");
        let page = export_html(
            &input("| a | b |\n|---|---|\n| 1 | 2 | *three* |\n", &dir),
            &dir,
        );
        assert!(page.contains("<td><em>three</em></td>"), "{page}");
        assert_eq!(page.matches("<th>").count(), 3);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Not a test: writes a page with everything in it, for `ui-check`.
    ///
    /// `MDV_EXPORT_SAMPLE=<folder> cargo test --bin md-viewer sample_page -- --ignored`,
    /// then `ui-check <folder>/light.html <folder>/dark.html`.
    #[test]
    #[ignore = "writes files for a check by hand"]
    fn write_a_sample_page() {
        let dir = PathBuf::from(std::env::var_os("MDV_EXPORT_SAMPLE").expect("a folder"));
        image::RgbaImage::from_pixel(240, 120, image::Rgba([200, 60, 60, 255]))
            .save(dir.join("dot.png"))
            .unwrap();
        let mut sample = input(SAMPLE, &dir);
        sample.title = "Spring launch".to_owned();
        let page = export_html(&sample, &dir);
        // The browser of the check prefers light: one page always dark.
        let dark = page
            .replace("screen and (prefers-color-scheme: dark)", "screen")
            .replace("(prefers-color-scheme: light)", "not all")
            .replace("color-scheme: light dark", "color-scheme: dark");
        assert_ne!(page, dark);
        std::fs::write(dir.join("light.html"), page).unwrap();
        std::fs::write(dir.join("dark.html"), dark).unwrap();
    }

    const SAMPLE: &str = r#"# Spring launch

We open the **new shop** on Monday. The [checklist](list.md) has everything that is *still open*, ~~not this~~, and `make deploy` puts the site live.[^1]

![A red square](dot.png)

## What is left

- [ ] Photos for the front page
- [x] Prices
- Ask Ana
  - and its size

1. First
2. Second

> Keep the old shop running for one more week.

> [!NOTE]
> A note with a [link](https://example.com).

> [!TIP]
> A tip.

> [!IMPORTANT]
> Important.

> [!WARNING]
> Not on a Friday.

> [!CAUTION]
> Never both at once.

| Item | Owner | A column with a longer name | Another one | And a last one |
| --- | --- | :-: | --: | --- |
| Banner | Ana | yes | 12 | a_very_long_name_in_one_piece_that_nobody_would_want_to_type_twice |
| Prices | Ben | `code` | 3 | [link](list.md) |

```rust
// opens the shop
#[derive(Debug)]
fn main() {
    let count: usize = 42;
    println!("open {count}"); // a_very_long_name_in_one_piece_that_nobody_would_want_to_type_twice
}
```

### a_very_long_name_in_one_piece_that_nobody_would_want_to_type_twice_2026_12

<details>
<summary>More</summary>

Hidden text.

</details>

Inline $a^2 + b^2 = c^2$ here, and alone:

$$\int_0^1 x^2 \, dx = \frac{1}{3} + \sum_{k=1}^{n} \frac{k^2 + 2k + 1}{k^3 + 4} + \prod_{j=1}^{m} \left( 1 + \frac{1}{j^2} \right) + \sqrt{a + b + c + d}$$

```mermaid
flowchart LR
  A[Plan] --> B[Build] --> C[Check]
```

[^1]: The note at the end.
"#;

    #[test]
    fn headings_get_github_ids_and_repeats_are_numbered() {
        let dir = std::env::temp_dir();
        let html = export_html(
            &input("# Hello World\n\n## Hello World\n\n## A `b` c!\n", &dir),
            &dir,
        );
        assert!(html.contains("<h1 id=\"hello-world\">"), "{html}");
        assert!(html.contains("<h2 id=\"hello-world-1\">"), "{html}");
        assert!(html.contains("<h2 id=\"a-b-c\">"), "{html}");
    }

    #[test]
    fn a_dash_block_in_the_body_is_not_front_matter() {
        // #390: only the first block can be front matter. A later block
        // between two `---` lines is a rule and ordinary Markdown.
        let dir = std::env::temp_dir();
        let md = "---\ntitle: repro\n---\n\n---\n## B heading\nBody B\n---\n";
        let html = export_html(&input(md, &dir), &dir);
        assert!(!html.contains("title: repro"), "{html}");
        assert!(html.contains("<hr"), "{html}");
        assert!(
            html.contains("<h2 id=\"b-heading\">B heading</h2>"),
            "{html}"
        );
        assert!(!html.contains("## B heading"), "{html}");
    }

    #[test]
    fn the_page_has_no_script_and_a_title() {
        let dir = std::env::temp_dir();
        let html = export_html(&input("# T\n\ntext <b>bold</b>\n", &dir), &dir);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Doc</title>"));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn only_the_print_page_has_the_print_script() {
        let dir = std::env::temp_dir();
        let doc = input("# T\n\ntext\n", &dir);
        let html = export_html(&doc, &dir);
        let pdf = export_page(&doc, PageTarget::Pdf);
        let print = export_page(&doc, PageTarget::Print);
        assert!(!html.contains("window.print()"), "{html}");
        assert!(!pdf.contains("window.print()"), "{pdf}");
        assert!(!pdf.contains("<script"), "{pdf}");
        assert!(print.contains(PRINT_SCRIPT), "{print}");
        assert!(print.contains("window.print()"));
        // Inside the body, after the document.
        let script = print.find(PRINT_SCRIPT).unwrap();
        assert!(print.find("</main>").unwrap() < script);
        assert!(script < print.find("</body>").unwrap());
    }

    #[test]
    fn the_stylesheet_prints_light_on_the_whole_page() {
        let dir = std::env::temp_dir();
        let html = export_html(&input("```rust\nfn main() {}\n```\n", &dir), &dir);
        let print = &PAGE_CSS[PAGE_CSS.find("@media print").expect("no print block")..];
        assert!(print.contains("color-scheme: light"), "{print}");
        assert!(print.contains("main { max-width: none;"), "{print}");
        assert!(print.contains("print-color-adjust: exact"), "{print}");
        assert!(
            print.contains(
                "pre, table, img, figure, .math-display, .markdown-alert { break-inside: avoid; }"
            ),
            "{print}"
        );
        assert!(
            print.contains("h1, h2, h3, h4, h5, h6 { break-after: avoid; }"),
            "{print}"
        );
        // The dark colours, the page's and the code's, are for screens only.
        assert!(
            html.contains("@media screen and (prefers-color-scheme: dark)"),
            "{html}"
        );
        assert!(
            !html.contains("@media (prefers-color-scheme: dark)"),
            "{html}"
        );
    }

    #[test]
    fn a_page_for_the_temp_folder_links_to_the_documents_folder() {
        let root = test_dir("absolute");
        let note = root.join("notes").join("Alpha.md");
        let mut doc = input(
            "[guide](guide.md#setup) [up](../x%20y.md) [web](https://example.com) [here](#top) [mail](mailto:a@b.c) [[Alpha]] [[Missing]]",
            &root,
        );
        doc.wikilinks.insert("[[Alpha]]".to_owned(), note.clone());
        let uri = crate::desktop_launch::file_uri;
        for target in [PageTarget::Pdf, PageTarget::Print] {
            let html = export_page(&doc, target);
            assert!(
                html.contains(&format!("href=\"{}#setup\"", uri(&root.join("guide.md")))),
                "{html}"
            );
            assert!(
                html.contains(&format!("href=\"{}\"", uri(&root.join("../x y.md")))),
                "{html}"
            );
            assert!(html.contains("href=\"https://example.com\""), "{html}");
            assert!(html.contains("href=\"#top\""), "{html}");
            assert!(html.contains("href=\"mailto:a@b.c\""), "{html}");
            assert!(html.contains(&format!("href=\"{}\"", uri(&note))), "{html}");
            assert!(
                html.contains(&format!("href=\"{}\"", uri(&root.join("Missing.md")))),
                "{html}"
            );
        }
        // The HTML export keeps them as written.
        let html = export_html(&doc, &root);
        assert!(html.contains("href=\"guide.md#setup\""), "{html}");
    }

    #[test]
    fn code_is_highlighted_and_unknown_languages_are_escaped() {
        let dir = std::env::temp_dir();
        let html = export_html(
            &input("```rust\nfn main() {}\n```\n\n```nolang\n<a>\n```\n", &dir),
            &dir,
        );
        assert!(html.contains("<span class=\"hl-"), "{html}");
        assert!(html.contains("&lt;a&gt;"), "{html}");
        assert!(html.contains(".hl-"), "the stylesheet styles the classes");
    }

    #[test]
    fn code_blocks_take_the_code_themes_background() {
        let dir = std::env::temp_dir();
        let mut page = input("```rust\nfn main() {}\n```\n\n```\nplain\n```\n", &dir);
        page.code_colours = Some(CodeColours {
            light: ThemeSource::Bundled("Solarized (dark)".into()),
            dark: ThemeSource::Bundled("InspiredGitHub".into()),
        });
        let html = export_html(&page, &dir);
        // Every code block, with a language or without, as in the viewer.
        assert_eq!(
            html.matches("<pre class=\"code hl-code\" tabindex=\"0\">")
                .count(),
            2,
            "{html}"
        );
        // The theme's own rule gives that class its background: Solarized
        // (dark) on paper and light screens, InspiredGitHub's white in dark.
        let style = &html[..html.find("</style>").unwrap()];
        let light_rule = &style[style.find(".hl-code {\n").unwrap()..];
        let light_rule = &light_rule[..light_rule.find('}').unwrap()];
        assert!(
            light_rule.contains("background-color: #002b36"),
            "{light_rule}"
        );
        let dark = &style[style
            .rfind("@media screen and (prefers-color-scheme: dark)")
            .unwrap()..];
        let dark_rule = &dark[dark.find(".hl-code {\n").unwrap()..];
        let dark_rule = &dark_rule[..dark_rule.find('}').unwrap()];
        assert!(
            dark_rule.contains("background-color: #ffffff"),
            "{dark_rule}"
        );
        // A block on the page's own colour keeps its edge.
        assert!(style.contains("pre.hl-code { box-shadow"), "{style}");
    }

    #[test]
    fn formulas_become_svg_and_a_broken_one_keeps_its_source() {
        let dir = std::env::temp_dir();
        let html = export_html(
            &input("Inline $x^2$ here.\n\n$$\\frac{a}{b}$$\n", &dir),
            &dir,
        );
        assert!(html.contains("<span class=\"math math-inline\""), "{html}");
        assert!(
            html.contains("<div class=\"math math-display\" tabindex=\"0\"><svg"),
            "{html}"
        );
        assert!(html.contains("currentColor"), "ink follows the text colour");
        let broken = math_html("\\frac{", true);
        assert!(broken.contains("math-source"), "{broken}");
    }

    #[test]
    fn a_mermaid_block_becomes_an_svg_image() {
        let dir = std::env::temp_dir();
        let html = export_html(&input("```mermaid\ngraph TD\n  A --> B\n```\n", &dir), &dir);
        assert!(
            html.contains(
                "<figure class=\"mermaid\"><img alt=\"diagram\" src=\"data:image/svg+xml;base64,"
            ),
            "{html}"
        );
    }

    #[test]
    fn a_local_image_is_embedded_and_a_remote_one_kept() {
        let dir = test_dir("image");
        std::fs::write(dir.join("a b.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let html = export_html(
            &input(
                "![one](a%20b.png) ![two](https://example.com/x.png) ![three](missing.png)",
                &dir,
            ),
            &dir,
        );
        assert!(
            html.contains("src=\"data:image/png;base64,iVBORw==\""),
            "{html}"
        );
        assert!(html.contains("src=\"https://example.com/x.png\""), "{html}");
        assert!(html.contains("src=\"missing.png\""), "{html}");
    }

    #[test]
    fn wikilinks_point_at_the_resolved_note_relative_to_the_output() {
        let root = test_dir("wikilink");
        let note = root.join("notes").join("Alpha.md");
        let mut doc = input("See [[Alpha#Some Part]] and [[Missing]].", &root);
        doc.wikilinks.insert("[[Alpha#Some Part]]".to_owned(), note);
        let html = export_html(&doc, &root.join("out"));
        assert!(
            html.contains("href=\"../notes/Alpha.md#some-part\""),
            "{html}"
        );
        assert!(html.contains("href=\"Missing.md\""), "{html}");
    }

    #[test]
    fn alerts_keep_their_title() {
        let dir = std::env::temp_dir();
        let html = export_html(&input("> [!WARNING]\n> Careful.\n", &dir), &dir);
        assert!(
            html.contains("<blockquote class=\"markdown-alert markdown-alert-warning\">"),
            "{html}"
        );
        assert!(
            html.contains("<p class=\"markdown-alert-title\">Warning</p>"),
            "{html}"
        );
        assert!(html.contains("Careful."), "{html}");
    }

    #[test]
    fn the_stylesheet_takes_back_the_inline_formula_padding() {
        assert!(PAGE_CSS.contains(&format!(
            ".math-inline svg {{ display: inline; margin: -6pt 0 -{INLINE_MATH_PAD_BOTTOM}pt; }}"
        )));
    }

    #[test]
    fn a_mermaid_label_is_drawn_once() {
        let svg = mermaid_svg("graph LR\n  A[Start] --> B[Done]\n").unwrap();
        assert_eq!(svg.matches(">Start<").count(), 1, "{svg}");
        assert!(!svg.contains("data-merman-foreignobject=\"fallback\""));
    }

    #[test]
    fn footnotes_link_both_ways() {
        let dir = std::env::temp_dir();
        let md = "One[^b] two[^a] three[^b].\n\n[^a]: Note A.\n[^b]: Note B.\n[^c]: Never cited.\n";
        let html = export_html(&input(md, &dir), &dir);
        // Numbered in order of first sight, as push_html does: b is 1, a is 2.
        assert!(
            html.contains(
                "<sup class=\"footnote-reference\" id=\"fnref-b-1\"><a href=\"#b\">1</a></sup>"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "<sup class=\"footnote-reference\" id=\"fnref-a-1\"><a href=\"#a\">2</a></sup>"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "<sup class=\"footnote-reference\" id=\"fnref-b-2\"><a href=\"#b\">1</a></sup>"
            ),
            "{html}"
        );
        // Each cited note goes back to its first reference.
        assert!(html.contains("<div class=\"footnote-definition\" id=\"a\"><sup class=\"footnote-definition-label\">2</sup>"), "{html}");
        assert!(
            html.contains("href=\"#fnref-b-1\" class=\"footnote-backref\""),
            "{html}"
        );
        assert!(
            html.contains("href=\"#fnref-a-1\" class=\"footnote-backref\""),
            "{html}"
        );
        // A note nobody cites has no way back.
        assert!(!html.contains("#fnref-c-"), "{html}");
        assert_eq!(
            html.matches("<div class=\"footnote-definition\"").count(),
            3,
            "{html}"
        );
    }

    #[test]
    fn percent_decoding_leaves_broken_escapes_alone() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn every_doc_exports_without_panicking() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        let out = std::env::temp_dir();
        for entry in std::fs::read_dir(&docs).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "md") {
                let markdown = std::fs::read_to_string(&path).unwrap();
                let html = export_html(
                    &ExportInput {
                        markdown,
                        document_path: path.clone(),
                        title: "x".to_owned(),
                        wikilinks: HashMap::new(),
                        code_colours: None,
                    },
                    &out,
                );
                assert!(html.ends_with("</html>\n"), "{}", path.display());
            }
        }
    }
}
