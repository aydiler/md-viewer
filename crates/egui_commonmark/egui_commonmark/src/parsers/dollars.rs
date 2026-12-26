//! Which `$` belong to a formula and which are money (md-viewer devlog 265).
//!
//! pulldown-cmark pairs any two dollar signs that touch text on the inside, so
//! `~$340/month → ~$0` holds a "formula" there, and the bold text, links and
//! signs inside it are gone. The signs of such pairs are found here and
//! escaped before the text is parsed for good.

use egui_commonmark_backend_extended::pulldown::parse_with_front_matter;
use pulldown_cmark::{Event, LinkType, Options, Tag, TagEnd};
use std::ops::Range;

/// The dollar signs of `text` that pulldown-cmark would take for a formula's
/// and that are none, in order. `options` are those of the parse to come.
pub(super) fn plain_dollars(text: &str, options: Options) -> Vec<usize> {
    if !may_need_escapes(text) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut run = Run::default();
    // Inside code, or a link whose text is also its address or label, where a
    // backslash would stay.
    let mut literal = 0usize;
    for (event, range) in parse_with_front_matter(text, options) {
        let is_literal = match &event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                Some(*link_type != LinkType::Inline)
            }
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::HtmlBlock) => Some(true),
            _ => None,
        };
        if literal > 0 {
            match event {
                Event::Start(_) => literal += 1,
                Event::End(_) => literal -= 1,
                _ => {}
            }
            continue;
        }
        if is_literal == Some(true) {
            literal = 1;
            continue;
        }
        match event {
            Event::Text(_) => run.signs.extend(dollars(text, range)),
            Event::InlineMath(_) => {
                run.signs.extend(dollars(text, range.clone()));
                run.formulas.push(range);
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::FootnoteReference(_)
            | Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::Link { .. }
                | Tag::Image { .. },
            )
            | Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            // A formula reaches over none of the others.
            _ => run.finish(text, &mut out),
        }
    }
    run.finish(text, &mut out);
    out
}

/// A stretch of prose a formula could reach across.
#[derive(Default)]
struct Run {
    signs: Vec<usize>,
    /// What pulldown-cmark took for formulas, signs included.
    formulas: Vec<Range<usize>>,
}

impl Run {
    fn finish(&mut self, text: &str, out: &mut Vec<usize>) {
        if !self.formulas.is_empty() {
            let (pairs, lone) = pair(text, &self.signs);
            // Text whose formulas are all right stays as it is.
            if self.formulas.iter().any(|range| !pairs.contains(range)) {
                out.extend(lone.iter().flat_map(|&at| {
                    let about = at.checked_sub(1).filter(|&at| is_about(text, at));
                    about.into_iter().chain([at])
                }));
            }
        }
        self.signs.clear();
        self.formulas.clear();
    }
}

/// Whether the sign at `at`, before a price, is a `~` for "about" and does not
/// strike the text up to the next one out, as pulldown-cmark reads
/// `(~$3) or (~$4)`.
fn is_about(text: &str, at: usize) -> bool {
    // Not a `~` at all, maybe within a character.
    if text.as_bytes()[at] != b'~' {
        return false;
    }
    let line = text[at..].lines().next().unwrap_or_default();
    line.strip_prefix('~').is_some_and(|rest| {
        !text[..at].ends_with(['~', '\\'])
            && rest
                .split_once('~')
                .is_none_or(|(struck, _)| !struck.ends_with(char::is_alphanumeric))
    })
}

/// Whether some paragraph has two or more dollar signs that do not all belong
/// to formulas: without parsing, so code counts too.
fn may_need_escapes(text: &str) -> bool {
    let mut signs = Vec::new();
    let mut end = 0;
    for at in dollars(text, 0..text.len()) {
        if at >= end {
            if signs.len() > 1 && !pair(text, &signs).1.is_empty() {
                return true;
            }
            signs.clear();
            end = text[at..].find("\n\n").map_or(text.len(), |len| at + len);
        }
        signs.push(at);
    }
    signs.len() > 1 && !pair(text, &signs).1.is_empty()
}

/// The single, unescaped dollar signs in `range`.
fn dollars(text: &str, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    let first = range.start;
    text[range]
        .match_indices('$')
        .map(move |(at, _)| first + at)
        .filter(move |&at| {
            let doubled = (at > 0 && bytes[at - 1] == b'$') || bytes.get(at + 1) == Some(&b'$');
            let slashes = bytes[..at].iter().rev().take_while(|&&b| b == b'\\');
            !doubled && slashes.count() % 2 == 0
        })
}

/// Pairs neighbouring signs around formulas; also returns those left over.
fn pair(text: &str, signs: &[usize]) -> (Vec<Range<usize>>, Vec<usize>) {
    let (mut pairs, mut lone) = (Vec::new(), Vec::new());
    let mut at = 0;
    while let Some(&open) = signs.get(at) {
        match signs.get(at + 1) {
            Some(&close)
                if is_formula(&text[open + 1..close], text[close + 1..].chars().next()) =>
            {
                pairs.push(open..close + 1);
                at += 2;
            }
            _ => {
                lone.push(open);
                at += 1;
            }
        }
    }
    (pairs, lone)
}

/// Whether `content`, between two dollar signs with `after` behind them, is a
/// formula and not a price and the words up to the next one.
fn is_formula(content: &str, after: Option<char>) -> bool {
    if content.is_empty()
        || content.starts_with(char::is_whitespace)
        || content.ends_with(char::is_whitespace)
        || after == Some('{')
    {
        return false;
    }
    let words = |least: usize| {
        content
            .split_whitespace()
            .map(|word| word.trim_matches(|c: char| c.is_ascii_punctuation()))
            .filter(|word| word.chars().count() >= least && word.chars().all(char::is_alphabetic))
            .count()
    };
    // A command, a group or an exponent: nothing else looks like it.
    let command = content
        .split('\\')
        .skip(1)
        .any(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic() || "{},;!|".contains(c)));
    if command || content.contains(['{', '}']) {
        return true;
    }
    if content.contains('^') {
        return content.split_whitespace().count() <= 5;
    }
    // `$5–$10`: the second sign opens the next price.
    if after.is_some_and(|c| c.is_ascii_digit()) {
        return false;
    }
    if ["**", "__", "~~", "`", "](", "<br"]
        .iter()
        .any(|sign| content.contains(sign))
        || content.contains(['€', '£', '¥'])
        || !is_balanced(content)
        || words(3) >= 3
    {
        return false;
    }
    let joins = |c: char| "+-*/:&–—→".contains(c);
    if content.ends_with(joins) && after.is_some_and(char::is_alphabetic) {
        return false;
    }
    if content.contains(['=', '<', '>']) {
        return true;
    }
    if content.contains('_') {
        return content.split_whitespace().count() <= 5;
    }
    let spaced = content.contains(char::is_whitespace);
    // The longest word that is not a function's name, as in `rank(A)`.
    let mut longest = 0;
    let mut length = 0;
    for c in content.chars().chain([' ']) {
        if c.is_alphabetic() {
            length += 1;
            continue;
        }
        if c != '(' {
            longest = longest.max(length);
        }
        length = 0;
    }
    if content.contains(['(', '[']) {
        return longest < 4 || !spaced;
    }
    if content
        .chars()
        .all(|c| c.is_ascii_digit() || ".,%".contains(c))
    {
        return true;
    }
    if spaced {
        // `a + b`, `x, y`, not `5 to 10`.
        longest <= 1
            && content.contains(|c: char| {
                c.is_ascii_punctuation() || !(c.is_alphanumeric() || c.is_whitespace())
            })
    } else {
        // `a+b`, `2n`, `dx/dt`, `ABC`, not `340/month`.
        longest <= 2 || (longest == 3 && content.len() == 3)
    }
}

/// Whether every bracket is closed, by one of any kind: `[0, 1)` is a range.
fn is_balanced(content: &str) -> bool {
    let mut open = 0;
    for c in content.chars() {
        match c {
            '(' | '[' => open += 1,
            ')' | ']' if open == 0 => return false,
            ')' | ']' => open -= 1,
            _ => {}
        }
    }
    open == 0
}

#[cfg(test)]
mod tests {
    use super::super::latex_delimiters::tests::owned_parse_events;
    use super::*;

    /// The prose and the formulas of `text`, a formula as `⟨tex⟩`.
    fn read(text: &str) -> String {
        let mut out = String::new();
        for (event, range) in owned_parse_events(text, true, false, false) {
            match event {
                Event::Text(piece) => {
                    assert_eq!(&text[range], &*piece, "the range is not the text's: {text}");
                    out.push_str(&piece);
                }
                Event::InlineMath(tex) => {
                    assert!(text[range].contains(&*tex));
                    out.push_str(&format!("⟨{tex}⟩"));
                }
                Event::Code(code) => out.push_str(&code),
                Event::SoftBreak => out.push(' '),
                Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => out.push('*'),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn prices_keep_their_signs() {
        for text in [
            "Costs: ~$340/month → ~$0",
            "From $5 to $10 per seat.",
            "It costs $20 and saves $30/month.",
            "Between $1,000-$2,000 a year.",
            "Pay $5/$10/$15 by plan.",
            "(~$3) or (~$4) each",
            "Plan A ($12), Plan B ($24), Plan C ($48)",
            "US$100 → US$90, $1.5M–$2M",
            "$HOME/$USER and ${A}/${B}",
            "It was $5 (five US$).",
            "$17.57 and $3,000–$4,000, or 5$ and 6$",
            "$/t is worse than $/kg, $/m and $/l",
        ] {
            assert_eq!(read(text), text);
        }
        assert_eq!(read("**$50** vs **$60**"), "*$50* vs *$60*");
        assert_eq!(read("from **$5 to** $10"), "from *$5 to* $10");
        assert_eq!(read("~$5/$6~ then"), "$5/$6 then");
        assert_eq!(read("> $5 or\n> $6/$7"), "$5 or $6/$7");
        assert_eq!(read("| A |\n|---|\n| $5 → $10 |"), "A$5 → $10");
        assert_eq!(read("a \\$5 b $6 c $7"), "a $5 b $6 c $7");
        assert_eq!(read("`$a$` $5/$6 `$b`"), "$a$ $5/$6 $b");
    }

    #[test]
    fn formulas_stay_formulas() {
        for tex in [
            "a+b",
            "a + b",
            "x",
            "n=5",
            "O(n)",
            "O(n log n)",
            "p<0.05",
            "10^6",
            "\\alpha",
            "x_i",
            "8.5",
            "-1.38",
            "+2.6",
            "=0",
            "[-1.1,-1.0]",
            "[0, 1)",
            "2n",
            "dx/dt",
            "x, y",
            "95\\%",
            ">",
            "n/2",
            "f(x) = 3",
            "rank(A B)",
        ] {
            assert_eq!(read(&format!("so ${tex}$ is")), format!("so ⟨{tex}⟩ is"));
            assert_eq!(
                read(&format!("so \\({tex}\\) is")),
                format!("so ⟨{tex}⟩ is")
            );
        }
        assert_eq!(read("\\(5 apples\\)"), "⟨5 apples⟩");
        assert_eq!(
            read("$x$ costs $5 and $y$ costs $6."),
            "⟨x⟩ costs $5 and ⟨y⟩ costs $6."
        );
        assert_eq!(read("\\(x\\) costs $5–$6"), "⟨x⟩ costs $5–$6");
    }

    #[test]
    fn a_link_keeps_its_address() {
        for text in [
            "<https://a.de/?p=$5/$6>",
            "[US$5/$6]\n\n[US$5/$6]: https://a.de",
        ] {
            let links = |text: &str| {
                owned_parse_events(text, true, false, false)
                    .into_iter()
                    .filter(|(event, _)| matches!(event, Event::Start(Tag::Link { dest_url, .. }) if !dest_url.contains('\\')))
                    .count()
            };
            assert_eq!(links(text), 1, "{text}");
        }
    }

    #[test]
    fn a_text_of_formulas_is_not_parsed_twice() {
        assert!(!may_need_escapes("$a$ and $b$\n\n$5 alone\n\n$c+d$"));
        assert!(may_need_escapes("$a$ and $b$ for $5"));
    }
}
