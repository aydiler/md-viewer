//! Where the text on screen lies and which source bytes it shows (md-viewer
//! devlog 274).

mod common;

use egui::{Context, Pos2, RawInput, Rect};
use egui_commonmark_extended::{source_at, CommonMarkCache, CommonMarkViewer, TextRow};

const DOC: &str = "\
# A *slanted* title with [a link](https://a.example/title)

Some **bold words** and `code here`, a [linked **strong** text](https://a.example/x), \
AT&amp;T and a \\* star. Some words again, long enough to be wrapped onto a second row of \
the page, and maybe a third.
Softly broken.

- first item
- second item
  - nested item

1. numbered

| left | right |
|------|-------|
| cell | other |

> quoted text

```rust
let x = 1;
let yy = 2;
```

    indented code

שלום עולם

Last one.
";

fn rows(text: &str) -> Vec<TextRow> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..4 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(700.0, 1600.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            CommonMarkViewer::new()
                .text_clicks(true)
                .text_places(true)
                .show_scrollable("doc", ui, &mut cache, text);
        });
        out.textures_delta.clear();
    }
    cache.text_rows().to_vec()
}

#[test]
fn every_word_is_found_where_it_is_shown() {
    let rows = rows(DOC);
    for word in [
        "slanted",
        "title with",
        "a link",
        "Some",
        "bold words",
        "code here",
        "linked",
        "strong",
        "and a",
        "Softly",
        "first item",
        "second item",
        "nested item",
        "numbered",
        "left",
        "other",
        "quoted text",
        "let x",
        "yy = 2",
        "indented code",
        "Last one",
    ] {
        let at = DOC.find(word).unwrap();
        let range = at..at + word.len();
        let marks: Vec<Rect> = rows.iter().flat_map(|row| row.marked(&range)).collect();
        assert_eq!(marks.len(), 1, "{word}: {marks:?}");
        let mark = marks[0];
        assert!(mark.width() > 5.0, "{word}: {mark:?}");
        let y = mark.center().y;
        // From its ends on screen back to its ends in the source.
        let start = source_at(&rows, egui::pos2(mark.left() + 0.5, y));
        let end = source_at(&rows, egui::pos2(mark.right() - 0.5, y));
        assert_eq!((start, end), (Some(range.start), Some(range.end)), "{word}");
    }
}

#[test]
fn text_written_another_way_is_taken_whole() {
    let rows = rows(DOC);
    // The entity and its text are one piece: half of it is all of it.
    let at = DOC.find("&amp;").unwrap();
    let marks: Vec<Rect> = rows
        .iter()
        .flat_map(|row| row.marked(&(at + 1..at + 2)))
        .collect();
    assert_eq!(marks.len(), 1);
    for x in [marks[0].left(), marks[0].right()] {
        let found = source_at(&rows, egui::pos2(x, marks[0].center().y)).unwrap();
        assert!(DOC.is_char_boundary(found));
        assert!(found <= at || at + 5 <= found, "{found} in {at}");
    }
}

#[test]
fn right_to_left_text_starts_at_its_right_end() {
    if !common::require_bidi(&egui::Context::default()) {
        return;
    }
    let rows = rows(DOC);
    let at = DOC.find("שלום").unwrap();
    let end = at + "שלום עולם".len();
    let row = rows
        .iter()
        .find(|row| row.source() == (at..end))
        .expect("a row of Hebrew");
    let y = row.rect.center().y;
    assert_eq!(
        source_at(&rows, egui::pos2(row.rect.right() + 5.0, y)),
        Some(at)
    );
    assert_eq!(
        source_at(&rows, egui::pos2(row.rect.left() - 5.0, y)),
        Some(end)
    );
}

#[test]
fn the_nearest_row_answers_beside_and_below_the_text() {
    let rows = rows(DOC);
    let last = DOC.find("Last one.").unwrap();
    assert_eq!(
        source_at(&rows, egui::pos2(650.0, 1590.0)),
        Some(last + "Last one.".len())
    );
    assert_eq!(source_at(&rows, egui::pos2(0.0, 1590.0)), Some(last));
}
