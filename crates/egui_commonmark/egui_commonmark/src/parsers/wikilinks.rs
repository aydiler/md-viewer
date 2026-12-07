//! Obsidian-style wikilinks (`CommonMarkViewer::wikilinks`, md-viewer devlog
//! 149), settled after pulldown-cmark has found them.
//!
//! pulldown-cmark turns `[[target]]` into a link and `![[target]]` into an
//! image, both with `LinkType::WikiLink`. Two of its answers are not what a
//! reader of the document means:
//!
//! - `![[note]]` embeds a note. This renderer cannot show one inside another,
//!   and drawing it as an image that fails to load hides its name, so an embed
//!   that does not name an image becomes a link to the note.
//! - `[[1, 2], [3, 4]]` is a nested list written in prose, but pulldown-cmark
//!   pairs its first `[[` with its last `]]` and makes it a link to
//!   `1, 2], [3, 4`, dropping the outer brackets from the page. A note name
//!   cannot hold `[` or `]` in Obsidian, so such a "target" goes back to being
//!   the text it was.

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use std::ops::Range;

/// What the end event of an open link or image becomes.
#[derive(Clone, Copy)]
enum Close {
    Keep,
    /// An embed shown as a link ends the link instead of the image.
    AsLink,
    /// Restored text ends with the closing brackets.
    AsText,
}

/// Rewrite the wikilinks of a parsed event stream as the module docs
/// describe, one event for one, as the stream is read. Ranges keep mapping to
/// the source, and restored text maps to it byte for byte, so
/// `coalesce_adjacent_text` can join it to its prose.
pub(crate) fn settle_wikilinks<'a>(
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
) -> impl Iterator<Item = (Event<'a>, Range<usize>)> {
    let mut open = Vec::new();
    // Where the last event handed on ends: restored closing brackets follow
    // the text inside them.
    let mut last_end = 0;
    events.map(move |(event, range)| {
        let settled: (Event<'a>, Range<usize>) = match event {
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { has_pothole },
                dest_url,
                ..
            }) if !can_name_a_note(&dest_url) => {
                open.push(Close::AsText);
                opening_text("[[", &dest_url, has_pothole, &range)
            }
            Event::Start(Tag::Image {
                link_type: LinkType::WikiLink { has_pothole },
                dest_url,
                ..
            }) if !can_name_a_note(&dest_url) => {
                open.push(Close::AsText);
                opening_text("![[", &dest_url, has_pothole, &range)
            }
            Event::Start(Tag::Image {
                link_type: link_type @ LinkType::WikiLink { .. },
                dest_url,
                title,
                id,
            }) if !names_an_image(&dest_url) => {
                open.push(Close::AsLink);
                let link = Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                };
                (Event::Start(link), range)
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                open.push(Close::Keep);
                (event, range)
            }
            Event::End(TagEnd::Link | TagEnd::Image) => match open.pop() {
                Some(Close::AsText) => (Event::Text("]]".into()), last_end..last_end + 2),
                Some(Close::AsLink) => (Event::End(TagEnd::Link), range),
                Some(Close::Keep) | None => (event, range),
            },
            _ => (event, range),
        };
        last_end = settled.1.end;
        settled
    })
}

/// The destination of every wikilink the viewer draws as a link in `text`
/// ([`crate::wikilink_destination`]), each once and sorted, for an app that
/// registers them as link hooks. `math` and `frontmatter` must be the
/// viewer's: math is on with the `math` feature or a `math_fn`, frontmatter
/// with `render_frontmatter`. The text is parsed as the viewer parses it, so
/// bracketed prose, a wikilink inside a `\(…\)` formula and an embed that
/// names an image give none. Text without `[[` is not parsed, and the parse
/// is read as it goes, not made into the viewer's owned stream (devlog 224).
pub fn wikilink_destinations(text: &str, math: bool, frontmatter: bool) -> Vec<String> {
    if !text.contains("[[") {
        return Vec::new();
    }
    let mut destinations = Vec::new();
    super::latex_delimiters::visit_events(text, math, frontmatter, true, |event| {
        if let Event::Start(Tag::Link {
            link_type: LinkType::WikiLink { .. },
            dest_url,
            ..
        }) = event
        {
            destinations.push(crate::wikilink_destination(&dest_url));
        }
    });
    destinations.sort();
    destinations.dedup();
    destinations
}

/// Obsidian forbids `[` and `]` in note names, so a target holding one is
/// prose that pulldown-cmark paired across brackets.
fn can_name_a_note(target: &str) -> bool {
    !target.contains(['[', ']'])
}

/// The source text that opens a restored wikilink: its brackets, plus the
/// target and pipe when a label follows (the label's own events come next).
fn opening_text(
    brackets: &str,
    target: &str,
    has_pothole: bool,
    range: &Range<usize>,
) -> (Event<'static>, Range<usize>) {
    let text = if has_pothole {
        format!("{brackets}{target}|")
    } else {
        brackets.to_owned()
    };
    let end = range.start + text.len();
    (Event::Text(text.into()), range.start..end)
}

/// Whether an embed's target is a file the image loaders may show.
fn names_an_image(target: &str) -> bool {
    let Some((_, extension)) = target.rsplit_once('.') else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "avif"
    )
}

#[cfg(test)]
mod tests {
    use pulldown_cmark::{Event, Tag, TagEnd};

    /// The viewer's events of `markdown`, as owned copies (devlog 226).
    fn parse_events(
        markdown: &str,
        math: bool,
        frontmatter: bool,
        wikilinks: bool,
    ) -> Vec<(Event<'static>, std::ops::Range<usize>)> {
        crate::parsers::latex_delimiters::parse_events(markdown, math, frontmatter, wikilinks)
            .to_owned_events()
    }

    /// The destination of every link (`L`) and image (`I`) in `markdown`,
    /// with the text shown inside it.
    fn links(markdown: &str) -> Vec<(char, String, String)> {
        let mut out = Vec::new();
        let mut current: Option<(char, String, String)> = None;
        for (event, _) in parse_events(markdown, false, false, true) {
            match event {
                Event::Start(Tag::Link { dest_url, .. }) => {
                    current = Some(('L', dest_url.to_string(), String::new()));
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    current = Some(('I', dest_url.to_string(), String::new()));
                }
                Event::Text(text) => {
                    if let Some((_, _, shown)) = current.as_mut() {
                        shown.push_str(&text);
                    }
                }
                Event::End(TagEnd::Link | TagEnd::Image) => out.extend(current.take()),
                _ => {}
            }
        }
        out
    }

    /// The paragraph text of `markdown`, with each `Text` event's source
    /// range checked against its text.
    fn texts(markdown: &str) -> Vec<String> {
        parse_events(markdown, false, false, true)
            .into_iter()
            .filter_map(|(event, range)| match event {
                Event::Text(text) => {
                    assert_eq!(&markdown[range], text.as_ref(), "{markdown:?}");
                    Some(text.to_string())
                }
                _ => None,
            })
            .collect()
    }

    fn link(kind: char, target: &str, shown: &str) -> (char, String, String) {
        (kind, target.to_owned(), shown.to_owned())
    }

    #[test]
    fn every_wikilink_form_is_a_link_to_its_target() {
        assert_eq!(links("[[name]]"), [link('L', "name", "name")]);
        assert_eq!(links("[[name|label]]"), [link('L', "name", "label")]);
        assert_eq!(
            links("[[name#Heading]]"),
            [link('L', "name#Heading", "name#Heading")]
        );
        assert_eq!(links("[[#Heading]]"), [link('L', "#Heading", "#Heading")]);
        assert_eq!(links("[[name.md]]"), [link('L', "name.md", "name.md")]);
        assert_eq!(
            links("See [[folder/My Note|my note]] here."),
            [link('L', "folder/My Note", "my note")]
        );
    }

    #[test]
    fn wikilinks_are_text_unless_enabled() {
        let events = parse_events("[[name]]", false, false, false);
        assert!(!events
            .iter()
            .any(|(event, _)| matches!(event, Event::Start(Tag::Link { .. }))));
    }

    #[test]
    fn an_embed_is_an_image_only_when_it_names_one() {
        assert_eq!(links("![[pic.png]]"), [link('I', "pic.png", "pic.png")]);
        assert_eq!(
            links("![[Photo.JPEG|200]]"),
            [link('I', "Photo.JPEG", "200")]
        );
        assert_eq!(links("![[note]]"), [link('L', "note", "note")]);
        assert_eq!(links("![[note.md|Note]]"), [link('L', "note.md", "Note")]);
        // Every opened link is closed as a link.
        let events = parse_events("![[note]] and ![[pic.png]]", false, false, true);
        let opens = |tag: fn(&Event<'_>) -> bool| events.iter().filter(|(e, _)| tag(e)).count();
        assert_eq!(opens(|e| matches!(e, Event::Start(Tag::Link { .. }))), 1);
        assert_eq!(opens(|e| matches!(e, Event::End(TagEnd::Link))), 1);
        assert_eq!(opens(|e| matches!(e, Event::Start(Tag::Image { .. }))), 1);
        assert_eq!(opens(|e| matches!(e, Event::End(TagEnd::Image))), 1);
    }

    #[test]
    fn bracketed_prose_stays_text() {
        // pulldown-cmark makes this a link to `1, 2], [3, 4`.
        for markdown in [
            "The matrix [[1, 2], [3, 4]] is invertible.",
            "[[a]b]]",
            "[[a]b|label]]",
            "![[a]b]]",
        ] {
            assert!(links(markdown).is_empty(), "{markdown:?}");
            assert_eq!(texts(markdown), [markdown], "{markdown:?}");
        }
    }

    #[test]
    fn code_keeps_its_brackets() {
        assert!(links("`[[name]]`").is_empty());
        assert!(links("```\n[[name]]\n```\n").is_empty());
        assert!(links("    [[name]]\n").is_empty());
    }

    #[test]
    fn destinations_are_those_of_the_links_the_viewer_draws() {
        use super::wikilink_destinations;
        assert_eq!(
            wikilink_destinations(
                "[[note]], [[note|label]], ![[Beta]], [[a#H]] and [[note]]",
                true,
                true
            ),
            ["[[Beta]]", "[[a#H]]", "[[note]]"]
        );
        // Only wikilinks: other links beside them give none.
        assert_eq!(
            wikilink_destinations(
                "[[note]] beside [a link](b.md), <https://e.com> and ![img](i.png)",
                true,
                true
            ),
            ["[[note]]"]
        );
        let frontmatter = "---\ntitle: '[[x]]'\n---\n";
        for text in [
            "The matrix [[1, 2], [3, 4]] is invertible.",
            r"\([[a]]\)",
            r"\[[[a]]\]",
            "![[pic.png]]",
            "`[[code]]`",
            frontmatter,
            "no wikilink",
        ] {
            assert!(
                wikilink_destinations(text, true, true).is_empty(),
                "{text:?}"
            );
        }
        // The flags change what the viewer draws: without math `\(` is an
        // escaped bracket, without frontmatter the block is a heading.
        assert_eq!(wikilink_destinations(r"\([[a]]\)", false, true), ["[[a]]"]);
        assert_eq!(wikilink_destinations(frontmatter, true, false), ["[[x]]"]);
    }

    /// `wikilink_destinations` as it was before devlog 224: the viewer's
    /// whole owned, coalesced stream, read for its wikilinks.
    fn wikilink_destinations_reference(text: &str, math: bool, frontmatter: bool) -> Vec<String> {
        if !text.contains("[[") {
            return Vec::new();
        }
        let mut destinations: Vec<String> = parse_events(text, math, frontmatter, true)
            .into_iter()
            .filter_map(|(event, _)| match event {
                Event::Start(Tag::Link {
                    link_type: pulldown_cmark::LinkType::WikiLink { .. },
                    dest_url,
                    ..
                }) => Some(crate::wikilink_destination(&dest_url)),
                _ => None,
            })
            .collect();
        destinations.sort();
        destinations.dedup();
        destinations
    }

    #[test]
    fn destinations_match_those_of_the_owned_stream() {
        // Devlog 224: reading the parse as it goes finds the same wikilinks.
        let mut corpus = crate::parsers::latex_delimiters::tests::equivalence_corpus();
        corpus.extend(
            [
                "[[note]], [[note|label]], ![[Beta]], [[a#H]], [[#Only heading]] and [[note]]",
                "---\ntitle: '[[x]]'\n---\n\n[[after front matter]]\n",
                "+++\ntitle = '[[toml]]'\n+++\n\n[[after toml]]\n",
                "The matrix [[1, 2], [3, 4]] and [[a]b]] and [[a]b|label]] and ![[a]b]]",
                "\\([[inside inline math]]\\) and \\[[[inside display]]\\] then [[outside]]",
                "$[[dollar math]]$ and $$[[display dollar]]$$ then [[after]]",
                "![[pic.png]] ![[Photo.JPEG|200]] ![[note.md|Note]] ![[note]]",
                "`[[code]]`\n\n```\n[[fence]]\n```\n\n    [[indented]]\n\n[[real]]\n",
                "<span>[[in html]]</span>\n\n<div>\n[[html block]]\n</div>\n\n[[after html]]\n",
                "> [[in a quote]]\n\n- [[in an item]]\n  - [[nested]]\n\n| [[cell]] | b |\n|---|---|\n",
                "[[folder/My Note|my note]] [[Ünïcode note]] [[a & b]] [[x_y_z]]\r\n[[crlf]]\r\n",
                "[[unclosed and [[two]] [[]] [[ ]] [[|label]]",
                "no wikilink here, only [single] brackets and [a link](b.md)",
                "[[note]] beside [a link](b.md), [ref][r], <https://e.com> and ![img](i.png)\n\n[r]: c.md\n",
            ]
            .map(str::to_owned),
        );
        let flag_sets = [(false, false), (false, true), (true, false), (true, true)];
        let mut found = 0;
        for text in &corpus {
            for (math, frontmatter) in flag_sets {
                let destinations = super::wikilink_destinations(text, math, frontmatter);
                assert_eq!(
                    destinations,
                    wikilink_destinations_reference(text, math, frontmatter),
                    "math {math}, frontmatter {frontmatter}: {text:?}"
                );
                found += destinations.len();
            }
        }
        // The corpus does reach wikilinks that are drawn.
        assert!(found >= 60, "{found}");
    }
}
