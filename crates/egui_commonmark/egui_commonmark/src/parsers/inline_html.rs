//! The small HTML tags people write inside a line (md-viewer devlog 248):
//! `<br>`, `<kbd>`, `<sub>`, `<b>` and the like.
//!
//! A pair of them becomes the events Markdown itself has for the same thing,
//! right after parsing, so that everything reading the events (drawing, table
//! measuring, wrapping, right-to-left text) needs to know nothing about them.
//! `<mark>` and `<u>` have no such events and stay, spelled in one way, for
//! `inline_html`. A tag without its partner stays as it was written.

use pulldown_cmark::{Event, Tag, TagEnd};
use std::ops::Range;

type Item<'a> = (Event<'a>, Range<usize>);

/// What a tag that is still open becomes with its closing tag.
#[derive(Clone, Copy, PartialEq)]
enum Pair {
    Inline(TagEnd),
    /// Shown like inline code.
    Code,
    Mark,
    Underline,
    /// Nothing to show.
    Drop,
}

/// The name of a tag such as `<kbd class="x">` or `</kbd>`, and whether it is
/// a closing one.
fn tag_name(tag: &str) -> Option<(String, bool)> {
    let inside = tag.strip_prefix('<')?.strip_suffix('>')?;
    let (inside, closing) = match inside.strip_prefix('/') {
        Some(rest) => (rest, true),
        None => (inside, false),
    };
    let end = inside
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(inside.len());
    (end > 0).then(|| (inside[..end].to_ascii_lowercase(), closing))
}

fn pair(name: &str) -> Option<Pair> {
    Some(match name {
        "b" | "strong" => Pair::Inline(TagEnd::Strong),
        "i" | "em" | "var" | "cite" | "dfn" => Pair::Inline(TagEnd::Emphasis),
        "s" | "del" | "strike" => Pair::Inline(TagEnd::Strikethrough),
        "sub" => Pair::Inline(TagEnd::Subscript),
        "sup" => Pair::Inline(TagEnd::Superscript),
        "kbd" | "code" | "samp" | "tt" => Pair::Code,
        "mark" => Pair::Mark,
        "u" | "ins" => Pair::Underline,
        "small" | "big" | "span" | "font" | "abbr" | "center" => Pair::Drop,
        _ => return None,
    })
}

fn start(end: TagEnd) -> Tag<'static> {
    match end {
        TagEnd::Strong => Tag::Strong,
        TagEnd::Emphasis => Tag::Emphasis,
        TagEnd::Strikethrough => Tag::Strikethrough,
        TagEnd::Subscript => Tag::Subscript,
        _ => Tag::Superscript,
    }
}

/// An open tag: an HTML one, or a Markdown one, across whose end no pair of
/// HTML tags is made.
enum Open {
    Html { name: String, pair: Pair, at: usize },
    Markdown,
}

/// Rewrite the pairs in `events` as the module docs describe.
pub(crate) fn settle_inline_html(events: &mut Vec<Item<'_>>) {
    if !events
        .iter()
        .any(|(event, _)| matches!(event, Event::InlineHtml(_)))
    {
        return;
    }
    let mut open: Vec<Open> = Vec::new();
    let mut dropped: Vec<usize> = Vec::new();
    let mut heading = false;
    for index in 0..events.len() {
        let tag = match &events[index].0 {
            Event::InlineHtml(tag) => tag_name(tag),
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. }
                | Tag::Superscript
                | Tag::Subscript,
            ) => {
                open.push(Open::Markdown);
                continue;
            }
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image
                | TagEnd::Superscript
                | TagEnd::Subscript,
            ) => {
                while !matches!(open.pop(), Some(Open::Markdown) | None) {}
                continue;
            }
            // Another block.
            Event::Start(tag) => {
                heading = matches!(tag, Tag::Heading { .. });
                open.clear();
                continue;
            }
            Event::End(_) => {
                heading = false;
                open.clear();
                continue;
            }
            _ => continue,
        };
        let Some((name, closing)) = tag else {
            continue;
        };
        if name == "br" {
            events[index].0 = if heading {
                Event::Text(" ".into())
            } else {
                Event::HardBreak
            };
        } else if !closing {
            if let Some(pair) = pair(&name) {
                open.push(Open::Html {
                    name,
                    pair,
                    at: index,
                });
            }
        } else {
            let since = open
                .iter()
                .rposition(|open| matches!(open, Open::Markdown))
                .map_or(0, |at| at + 1);
            let partner = open[since..].iter().rposition(
                |open| matches!(open, Open::Html { name: opened, .. } if *opened == name),
            );
            let Some(partner) = partner else {
                continue;
            };
            let Some(Open::Html { pair, at, .. }) = open.drain(since + partner..).next() else {
                continue;
            };
            close(events, at, index, pair, &mut dropped);
        }
    }
    if !dropped.is_empty() {
        dropped.sort_unstable();
        let mut dropped = dropped.into_iter().peekable();
        let mut index = 0;
        events.retain(|_| {
            let drop = dropped.next_if_eq(&index).is_some();
            index += 1;
            !drop
        });
    }
}

fn close(events: &mut [Item<'_>], at: usize, end: usize, pair: Pair, dropped: &mut Vec<usize>) {
    match pair {
        Pair::Inline(tag) => {
            events[at].0 = Event::Start(start(tag));
            events[end].0 = Event::End(tag);
        }
        Pair::Code => {
            // Only words can be code; anything else in it is shown as it is.
            for item in &mut events[at + 1..end] {
                if let Event::Text(text) = &mut item.0 {
                    let text = std::mem::replace(text, "".into());
                    item.0 = Event::Code(text);
                }
            }
            dropped.extend([at, end]);
        }
        Pair::Mark => {
            events[at].0 = Event::InlineHtml("<mark>".into());
            events[end].0 = Event::InlineHtml("</mark>".into());
        }
        Pair::Underline => {
            events[at].0 = Event::InlineHtml("<u>".into());
            events[end].0 = Event::InlineHtml("</u>".into());
        }
        Pair::Drop => dropped.extend([at, end]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(text: &str) -> String {
        let mut events: Vec<_> = pulldown_cmark::Parser::new_ext(
            text,
            egui_commonmark_backend_extended::pulldown::parser_options(),
        )
        .into_offset_iter()
        .collect();
        settle_inline_html(&mut events);
        events
            .iter()
            .map(|(event, _)| match event {
                Event::Text(text) => text.to_string(),
                Event::Code(text) => format!("`{text}`"),
                Event::InlineHtml(tag) => format!("{{{tag}}}"),
                Event::HardBreak => "/".to_owned(),
                Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => "*".to_owned(),
                Event::Start(Tag::Subscript) | Event::End(TagEnd::Subscript) => "_".to_owned(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn pairs_become_what_markdown_has() {
        assert_eq!(settled("<kbd>Ctrl</kbd>+<KBD>C</KBD>"), "`Ctrl`+`C`");
        assert_eq!(settled("H<sub>2</sub>O<br/>x<br>y"), "H_2_O/x/y");
        assert_eq!(settled("a <b>c</b> <span id=x>d</span>"), "a *c* d");
        assert_eq!(
            settled("<mark class=\"y\">m</mark> <ins>n</ins>"),
            "{<mark>}m{</mark>} {<u>}n{</u>}"
        );
    }

    #[test]
    fn a_tag_without_its_partner_stays() {
        assert_eq!(settled("a <b> c"), "a {<b>} c");
        assert_eq!(settled("a </b> c"), "a {</b>} c");
        assert_eq!(settled("<b>one\n\ntwo</b> x"), "{<b>}onetwo{</b>} x");
        // Not across the end of Markdown's own bold.
        assert_eq!(settled("**x <kbd>a** b</kbd>"), "*x {<kbd>}a* b{</kbd>}");
        assert_eq!(settled("Vec<T> <foo>x</foo>"), "Vec{<T>} {<foo>}x{</foo>}");
    }
}
