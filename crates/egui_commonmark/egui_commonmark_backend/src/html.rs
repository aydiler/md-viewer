//! The little HTML a README puts around its pictures: `<img>`, `<a>`, bold
//! and line breaks. Every other tag is dropped and its text kept.
//! String-based, like `html_table`.

/// A `width` or `height` attribute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HtmlLength {
    Points(f32),
    Percent(f32),
}

impl HtmlLength {
    /// As a browser reads a dimension attribute: the leading number, a
    /// percentage when `%` follows it, and nothing after that counts, so the
    /// all-contributors table's `100px;` is 100.
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim_start();
        let digits = |text: &str| {
            text.find(|c: char| !c.is_ascii_digit())
                .unwrap_or(text.len())
        };
        let mut end = digits(value);
        if let Some(fraction) = value[end..].strip_prefix('.') {
            let fraction = digits(fraction);
            if fraction > 0 {
                end += 1 + fraction;
            }
        }
        let number: f32 = value[..end].parse().ok()?;
        let percent = value[end..].starts_with('%');
        if !(number.is_finite() && number > 0.0) {
            return None;
        }
        Some(if percent {
            Self::Percent(number)
        } else {
            Self::Points(number)
        })
    }

    /// The length in points, in a column `column` points wide.
    pub fn points(self, column: f32) -> f32 {
        match self {
            Self::Points(points) => points,
            Self::Percent(percent) => column * percent / 100.0,
        }
    }
}

/// An `<img>` with a source.
#[derive(Debug, Clone, PartialEq)]
pub struct HtmlImage {
    pub src: String,
    pub alt: String,
    pub width: Option<HtmlLength>,
    pub height: Option<HtmlLength>,
}

/// One thing a fragment shows.
#[derive(Debug, Clone, PartialEq)]
pub enum HtmlPiece {
    Image {
        image: HtmlImage,
        link: Option<String>,
    },
    Text {
        text: String,
        link: Option<String>,
        strong: bool,
    },
    Break,
}

/// A parsed HTML fragment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HtmlFragment {
    pub pieces: Vec<HtmlPiece>,
    /// An `align="center"` attribute or a `<center>` tag.
    pub centered: bool,
}

impl HtmlFragment {
    pub fn has_images(&self) -> bool {
        self.pieces
            .iter()
            .any(|piece| matches!(piece, HtmlPiece::Image { .. }))
    }

    /// Whether it holds more than plain text: a picture, a link or bold.
    pub fn is_rich(&self) -> bool {
        self.pieces.iter().any(|piece| match piece {
            HtmlPiece::Image { .. } => true,
            HtmlPiece::Text { link, strong, .. } => link.is_some() || *strong,
            HtmlPiece::Break => false,
        })
    }

    /// The pieces between the line breaks.
    pub fn lines(&self) -> impl Iterator<Item = &[HtmlPiece]> {
        self.pieces
            .split(|piece| *piece == HtmlPiece::Break)
            .filter(|line| !line.is_empty())
    }
}

struct Tag<'a> {
    name: String,
    closing: bool,
    attributes: &'a str,
}

enum Token<'a> {
    Text(&'a str),
    Tag(Tag<'a>),
}

/// Text and tags in order; comments are skipped. A `<` that starts no tag is
/// text.
fn tokens(html: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = html;
    let mut text_from = 0;
    let mut at = 0;
    while let Some(offset) = rest[at..].find('<') {
        let start = at + offset;
        let after = &rest[start + 1..];
        if after.starts_with("!--") {
            if start > text_from {
                tokens.push(Token::Text(&rest[text_from..start]));
            }
            let end = rest[start..]
                .find("-->")
                .map_or(rest.len(), |p| start + p + 3);
            rest = &rest[end..];
            (text_from, at) = (0, 0);
            continue;
        }
        let closing = after.starts_with('/');
        let name_from = start + 1 + usize::from(closing);
        if !rest[name_from..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            at = start + 1;
            continue;
        }
        // The closing `>`, outside quoted attribute values.
        let mut quote = None;
        let end = rest[name_from..].char_indices().find_map(|(i, c)| {
            match quote {
                Some(open) if c == open => quote = None,
                Some(_) => {}
                None if c == '"' || c == '\'' => quote = Some(c),
                None if c == '>' => return Some(name_from + i),
                None => {}
            }
            None
        });
        let Some(end) = end else { break };
        if start > text_from {
            tokens.push(Token::Text(&rest[text_from..start]));
        }
        let inner = &rest[name_from..end];
        let name_len = inner
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(inner.len());
        tokens.push(Token::Tag(Tag {
            name: inner[..name_len].to_ascii_lowercase(),
            closing,
            attributes: &inner[name_len..],
        }));
        rest = &rest[end + 1..];
        (text_from, at) = (0, 0);
    }
    if rest.len() > text_from {
        tokens.push(Token::Text(&rest[text_from..]));
    }
    tokens
}

/// The value of attribute `wanted`, entities decoded.
fn attribute(attributes: &str, wanted: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_len = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len())
            .max(1);
        let name_len = (name_len..=rest.len())
            .find(|&i| rest.is_char_boundary(i))
            .unwrap_or(rest.len());
        let name = &rest[..name_len];
        rest = rest[name_len..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            if let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let body = &after[1..];
                let end = body.find(quote).unwrap_or(body.len());
                value = &body[..end];
                rest = body.get(end + 1..).unwrap_or("");
            } else {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                value = &after[..end];
                rest = &after[end..];
            }
        }
        if name.eq_ignore_ascii_case(wanted) {
            return Some(decode_entities(value));
        }
    }
}

fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", "\u{00A0}")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn image(tag: &Tag<'_>) -> Option<HtmlImage> {
    if tag.name != "img" || tag.closing {
        return None;
    }
    let src = attribute(tag.attributes, "src").filter(|src| !src.trim().is_empty())?;
    Some(HtmlImage {
        src: src.trim().to_owned(),
        alt: attribute(tag.attributes, "alt").unwrap_or_default(),
        width: attribute(tag.attributes, "width").and_then(|v| HtmlLength::parse(&v)),
        height: attribute(tag.attributes, "height").and_then(|v| HtmlLength::parse(&v)),
    })
}

/// The image of an inline HTML event that is a single `<img>` tag.
pub fn parse_img(html: &str) -> Option<HtmlImage> {
    match tokens(html.trim()).as_slice() {
        [Token::Tag(tag)] => image(tag),
        _ => None,
    }
}

/// Whether an inline HTML event is a single `<a …>` or `</a>` tag, with or
/// without `href`: `<a name>` and `<a id>` are link targets and show nothing.
pub fn is_link_tag(html: &str) -> bool {
    matches!(tokens(html.trim()).as_slice(), [Token::Tag(tag)] if tag.name == "a")
}

/// Every `<a href>` of an HTML chunk.
pub fn hrefs(html: &str) -> Vec<String> {
    tokens(html)
        .iter()
        .filter_map(|token| match token {
            Token::Tag(tag) if tag.name == "a" && !tag.closing => attribute(tag.attributes, "href"),
            _ => None,
        })
        .collect()
}

/// Drop the space a line ends with, and add a break unless one is there.
fn end_line(pieces: &mut Vec<HtmlPiece>) {
    if let Some(HtmlPiece::Text { text, .. }) = pieces.last_mut() {
        text.truncate(text.trim_end_matches(' ').len());
        if text.is_empty() {
            pieces.pop();
        }
    }
    if !matches!(pieces.last(), None | Some(HtmlPiece::Break)) {
        pieces.push(HtmlPiece::Break);
    }
}

pub fn parse_fragment(html: &str) -> HtmlFragment {
    let mut fragment = HtmlFragment::default();
    let pieces = &mut fragment.pieces;
    let mut link: Option<String> = None;
    let mut strong = 0usize;
    let mut skipped: Option<String> = None;
    // Whether whitespace is owed before the next thing on this line.
    let mut space = false;
    for token in tokens(html) {
        match token {
            Token::Text(raw) => {
                if skipped.is_some() {
                    continue;
                }
                let words = raw
                    .split(|c: char| c.is_ascii_whitespace())
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if words.is_empty() {
                    space = true;
                    continue;
                }
                let mut text = String::new();
                let line_start = matches!(pieces.last(), None | Some(HtmlPiece::Break));
                if !line_start && (space || raw.starts_with(|c: char| c.is_ascii_whitespace())) {
                    text.push(' ');
                }
                text.push_str(&decode_entities(&words));
                space = raw.ends_with(|c: char| c.is_ascii_whitespace());
                pieces.push(HtmlPiece::Text {
                    text,
                    link: link.clone(),
                    strong: strong > 0,
                });
            }
            Token::Tag(tag) => {
                if let Some(name) = &skipped {
                    if tag.closing && tag.name == *name {
                        skipped = None;
                    }
                    continue;
                }
                if !tag.closing
                    && (tag.name == "center"
                        || attribute(tag.attributes, "align")
                            .is_some_and(|align| align.eq_ignore_ascii_case("center")))
                {
                    fragment.centered = true;
                }
                match tag.name.as_str() {
                    "img" => {
                        if let Some(image) = image(&tag) {
                            pieces.push(HtmlPiece::Image {
                                image,
                                link: link.clone(),
                            });
                            space = false;
                        }
                    }
                    "a" => {
                        link = (!tag.closing)
                            .then(|| attribute(tag.attributes, "href"))
                            .flatten();
                    }
                    "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        if tag.name.starts_with('h') {
                            end_line(pieces);
                        }
                        strong = if tag.closing {
                            strong.saturating_sub(1)
                        } else {
                            strong + 1
                        };
                    }
                    "br" => end_line(pieces),
                    "p" | "div" | "li" | "ul" | "ol" => end_line(pieces),
                    "script" | "style" if !tag.closing => skipped = Some(tag.name.clone()),
                    _ => {}
                }
            }
        }
    }
    end_line(pieces);
    pieces.pop_if(|piece| *piece == HtmlPiece::Break);
    fragment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_banner() {
        let fragment = parse_fragment(
            "<p align=\"center\"><img src=\"a/banner.svg\" alt=\"x > y\" width=\"100%\"></p>\n",
        );
        assert!(fragment.centered);
        assert_eq!(
            fragment.pieces,
            vec![HtmlPiece::Image {
                image: HtmlImage {
                    src: "a/banner.svg".into(),
                    alt: "x > y".into(),
                    width: Some(HtmlLength::Percent(100.0)),
                    height: None,
                },
                link: None,
            }]
        );
    }

    #[test]
    fn icon_link_and_bold() {
        let fragment = parse_fragment(
            "<img src='i.svg' width=28><br><a href=\"a.md\"><b>One  Click</b></a><br>Plain &amp; simple.",
        );
        let lines: Vec<_> = fragment.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[1],
            [HtmlPiece::Text {
                text: "One Click".into(),
                link: Some("a.md".into()),
                strong: true,
            }]
        );
        assert_eq!(
            lines[2],
            [HtmlPiece::Text {
                text: "Plain & simple.".into(),
                link: None,
                strong: false,
            }]
        );
    }

    #[test]
    fn comments_and_stray_brackets_are_not_tags() {
        let fragment = parse_fragment("<!-- <img src=x> -->a < b");
        assert!(!fragment.has_images());
        assert_eq!(
            fragment.pieces,
            vec![HtmlPiece::Text {
                text: "a < b".into(),
                link: None,
                strong: false,
            }]
        );
    }

    #[test]
    fn lengths_read_the_leading_number() {
        let parse = HtmlLength::parse;
        assert_eq!(parse("100px;"), Some(HtmlLength::Points(100.0)));
        assert_eq!(parse(" 28"), Some(HtmlLength::Points(28.0)));
        assert_eq!(parse("60%"), Some(HtmlLength::Percent(60.0)));
        assert_eq!(parse("14.28%"), Some(HtmlLength::Percent(14.28)));
        assert_eq!(parse("12.px"), Some(HtmlLength::Points(12.0)));
        assert_eq!(parse(".5em"), Some(HtmlLength::Points(0.5)));
        for none in ["", "auto", "px", "0", "-5", "."] {
            assert_eq!(parse(none), None, "{none:?}");
        }
    }

    #[test]
    fn link_tags() {
        for tag in [
            "<a name=\"x\">",
            "<A id=x>",
            "<a href=\"b.md\">",
            "</a>",
            " </A> ",
        ] {
            assert!(is_link_tag(tag), "{tag}");
        }
        for tag in ["<abbr>", "<a name=x>text</a>", "<img src=a.png>", "<b>"] {
            assert!(!is_link_tag(tag), "{tag}");
        }
    }

    #[test]
    fn single_inline_img() {
        assert_eq!(parse_img("<img src=\"a.png\">").unwrap().src, "a.png");
        assert!(parse_img("<imgx src=\"a.png\">").is_none());
        assert!(parse_img("<img alt=\"no source\">").is_none());
        assert_eq!(hrefs("<a href=\"b.md\">b</a>"), vec!["b.md".to_owned()]);
    }
}
