//! Cells beyond a table's columns.
//!
//! GitHub's Markdown says a row's cells past the header's are ignored, and
//! pulldown-cmark gives no event for them: what was written there is missing
//! from the page without a sign. A `|` inside code or a formula is enough for
//! that. So a table with such a row gets the columns it needs, without a name
//! (md-viewer devlog 279).

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

type Spanned<'a> = (Event<'a>, Range<usize>);

/// Add the cells that rows of `source` hold past their table's columns to
/// `events`, pulldown-cmark's for `source`, and empty ones to the other rows.
/// Without such a row the events stay as they are.
pub(crate) fn keep_extra_cells<'a>(source: &'a str, events: &mut Vec<Spanned<'a>>, options: Options) {
    let mut at = 0;
    while let Some(found) = events[at..]
        .iter()
        .position(|(event, _)| matches!(event, Event::Start(Tag::Table(_))))
    {
        let start = at + found;
        let Some(len) = events[start..]
            .iter()
            .position(|(event, _)| matches!(event, Event::End(TagEnd::Table)))
        else {
            return;
        };
        let end = start + len;
        let extra: Vec<Vec<Range<usize>>> = rows(&events[start..end])
            .map(|(row, last_cell)| extra_cells(source, row, last_cell))
            .collect();
        let added = extra.iter().map(Vec::len).max().unwrap_or(0);
        at = end + 1;
        if added == 0 {
            continue;
        }
        let mut extra = extra.into_iter();
        let mut table = Vec::with_capacity(len + 2 * added * extra.len());
        for (mut event, range) in events.drain(start..end) {
            if let Event::Start(Tag::Table(alignments)) = &mut event {
                alignments.extend((0..added).map(|_| pulldown_cmark::Alignment::None));
            }
            if is_row_end(&event) {
                let cells = extra.next().unwrap_or_default();
                let none = range.end..range.end;
                let cells = cells.into_iter().chain(std::iter::repeat(none)).take(added);
                for cell in cells {
                    table.push((Event::Start(Tag::TableCell), cell.clone()));
                    table.extend(cell_events(source, cell.clone(), options));
                    table.push((Event::End(TagEnd::TableCell), cell));
                }
            }
            table.push((event, range));
        }
        at = start + table.len() + 1;
        events.splice(start..start, table);
    }
}

fn is_row_end(event: &Event<'_>) -> bool {
    matches!(event, Event::End(TagEnd::TableHead | TagEnd::TableRow))
}

/// The end of each row's source, and of its last cell's.
fn rows<'e>(table: &'e [Spanned<'_>]) -> impl Iterator<Item = (usize, usize)> + 'e {
    let mut last_cell = None;
    table.iter().filter_map(move |(event, range)| match event {
        Event::End(TagEnd::TableCell) => {
            last_cell = Some(range.end);
            None
        }
        event if is_row_end(event) => Some((range.end, last_cell.take().unwrap_or(range.end))),
        _ => None,
    })
}

/// Where the text of each cell after `from` lies, up to the last with any.
fn extra_cells(source: &str, row: usize, from: usize) -> Vec<Range<usize>> {
    let Some(rest) = source.get(from..row) else {
        return Vec::new();
    };
    let rest = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let mut cells = Vec::new();
    // The one the last cell ends at.
    let mut start = None;
    let mut escaped = false;
    let bars = rest.char_indices().filter_map(|(at, c)| {
        let bar = c == '|' && !escaped;
        escaped = c == '\\' && !escaped;
        bar.then_some(at)
    });
    for bar in bars.chain([rest.len()]) {
        if let Some(start) = start {
            let cell: &str = &rest[start..bar];
            let text = cell.trim();
            let lead = cell.len() - cell.trim_start().len();
            let at = from + start + lead;
            cells.push(at..at + text.len());
        }
        start = Some(bar + 1);
    }
    while cells.last().is_some_and(Range::is_empty) {
        cells.pop();
    }
    cells
}

/// What a cell holds, as in any other: one line of text. Links to places in
/// the folder stay plain, since the app does not know of them.
fn cell_events<'a>(source: &'a str, cell: Range<usize>, options: Options) -> Vec<Spanned<'a>> {
    let text = &source[cell.clone()];
    if text.is_empty() {
        return Vec::new();
    }
    let mut events: Vec<Spanned<'a>> = Parser::new_ext(text, options)
        .into_offset_iter()
        .map(|(event, range)| (event, cell.start + range.start..cell.start + range.end))
        .collect();
    let paragraph = matches!(events.first(), Some((Event::Start(Tag::Paragraph), _)))
        && matches!(events.last(), Some((Event::End(TagEnd::Paragraph), _)));
    if !paragraph {
        // `# a` and `- a` are no heading and no list in a cell.
        return vec![(Event::Text(text.into()), cell)];
    }
    events.pop();
    events.remove(0);
    let mut kept = Vec::new();
    events.retain(|(event, _)| match event {
        Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
            let keep = dest_url.contains("://");
            kept.push(keep);
            keep
        }
        Event::End(TagEnd::Link | TagEnd::Image) => kept.pop().unwrap_or(false),
        _ => true,
    });
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells of each row, their texts joined; `<…>` around strong ones.
    fn table(source: &str) -> Vec<Vec<String>> {
        let options = Options::ENABLE_TABLES;
        let mut events: Vec<_> = Parser::new_ext(source, options)
            .into_offset_iter()
            .collect();
        keep_extra_cells(source, &mut events, options);
        let mut rows = vec![Vec::new()];
        for (event, range) in events {
            let row = rows.last_mut().expect("one");
            match event {
                Event::Start(Tag::TableCell) => row.push(String::new()),
                Event::Text(text) | Event::Code(text) => {
                    assert!(source[range].contains(&*text));
                    if let Some(cell) = row.last_mut() {
                        cell.push_str(&text);
                    }
                }
                Event::Start(Tag::Strong) => row.last_mut().expect("a cell").push('<'),
                Event::End(TagEnd::Strong) => row.last_mut().expect("a cell").push('>'),
                Event::End(TagEnd::TableHead | TagEnd::TableRow) => rows.push(Vec::new()),
                _ => {}
            }
        }
        rows.retain(|row| !row.is_empty());
        rows
    }

    #[test]
    fn cells_past_the_columns_stay() {
        let source = "| a | b |\n|---|---|\n| 1 | 2 | 3 | **4** x |\n| 5 |\n| 6 | 7 | \\| 8\n";
        assert_eq!(
            table(source),
            [
                ["a", "b", "", ""],
                ["1", "2", "3", "<4> x"],
                ["5", "", "", ""],
                ["6", "7", "| 8", ""],
            ]
        );
    }

    #[test]
    fn a_table_whose_rows_fit_stays_as_it_is() {
        for source in [
            "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 | |\n| 5 | 6 |  |  |\n| 7\n",
            "a | b\n--|--\n1 | 2\n",
            "no table | here\n",
        ] {
            let options = Options::ENABLE_TABLES;
            let events: Vec<_> = Parser::new_ext(source, options)
                .into_offset_iter()
                .collect();
            let mut kept = events.clone();
            keep_extra_cells(source, &mut kept, options);
            assert_eq!(kept, events, "{source}");
        }
    }

    #[test]
    fn every_table_and_a_table_in_a_quote() {
        let source = "a|b\n-|-\n1|2|# 3\n\n> | c |\n> |---|\n> | 4 | [5](x.md) |\n\nend\n\nd|e\n-|-\n6|`7`|8";
        assert_eq!(
            table(source),
            [
                vec!["a", "b", ""],
                vec!["1", "2", "# 3"],
                vec!["c", ""],
                vec!["4", "5"],
                vec!["d", "e", ""],
                vec!["6", "7", "8"],
            ]
        );
    }
}
