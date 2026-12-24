//! Selecting the page's text with the mouse, as egui does it for labels
//! (md-viewer devlog 275): links take part, and the room between two blocks
//! has no mark, which covered the first letter of the text below it.

use egui::{pos2, Color32, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const DOC: &str = "\
# Title

We take the [night train](https://a.example/x) back on Sunday.

## Packing

- Rain jacket
- See [the *other* list](other.md)

> A quote with [a link](https://a.example/y).

The end.
";

const MARK: Color32 = Color32::from_rgb(1, 200, 2);

struct Page {
    ctx: Context,
    cache: CommonMarkCache,
    copied: String,
    /// The text of each label drawn last, and the marks in it on screen.
    labels: Vec<(String, Vec<Rect>)>,
}

impl Page {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.visuals.selection.bg_fill = MARK);
        let mut page = Self {
            ctx,
            cache: CommonMarkCache::default(),
            copied: String::new(),
            labels: Vec::new(),
        };
        for _ in 0..3 {
            page.frame(vec![]);
        }
        page
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(700.0, 700.0))),
            events,
            ..Default::default()
        };
        let cache = &mut self.cache;
        let mut out = self.ctx.run_ui(input, |ui| {
            CommonMarkViewer::new().show_scrollable("doc", ui, cache, DOC);
        });
        out.textures_delta.clear();
        for command in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                self.copied = text.clone();
            }
        }
        self.labels.clear();
        for clipped in &out.shapes {
            self.note(&clipped.shape);
        }
    }

    fn note(&mut self, shape: &Shape) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.note(shape)),
            Shape::Text(text) => {
                let mut marks = Vec::new();
                for row in &text.galley.rows {
                    let vertices = &row.visuals.mesh.vertices;
                    let marked = vertices.iter().filter(|vertex| vertex.color == MARK);
                    let points: Vec<Pos2> = marked.map(|vertex| vertex.pos).collect();
                    if !points.is_empty() {
                        let by = text.pos.to_vec2() + row.pos.to_vec2();
                        marks.push(Rect::from_points(&points).translate(by));
                    }
                }
                self.labels.push((text.galley.text().to_owned(), marks));
            }
            _ => {}
        }
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for step in 1..=8 {
            self.frame(vec![Event::PointerMoved(from.lerp(to, step as f32 / 8.0))]);
        }
        self.button(to, false);
        self.frame(vec![]);
    }

    fn marks(&self, label: &str) -> &[Rect] {
        let found = self.labels.iter().find(|(text, _)| text == label);
        &found.unwrap_or_else(|| panic!("no {label:?}")).1
    }
}

#[test]
fn a_selection_takes_the_links_and_covers_no_letter() {
    let mut page = Page::new();
    page.drag(pos2(1.0, 20.0), pos2(690.0, 690.0));

    for link in ["night train", "the other list", "a link"] {
        assert!(!page.marks(link).is_empty(), "{link} has no mark");
    }
    let blank = |text: &str| text.trim().is_empty();
    for (text, marks) in &page.labels {
        assert!(
            !text.contains('\n') || !blank(text) || marks.is_empty(),
            "a blank row is marked: {marks:?}"
        );
    }

    page.frame(vec![Event::Copy]);
    let copied = &page.copied;
    for line in [
        "We take the night train back on Sunday.",
        "See the other list",
        "A quote with a link.",
        "The end.",
    ] {
        assert!(copied.lines().any(|it| it.trim() == line), "{copied}");
    }
}

/// A click on a link still opens it, and a drag that begins on it selects.
#[test]
fn a_link_is_clicked_or_dragged_over() {
    let mut page = Page::new();
    let center = {
        page.drag(pos2(1.0, 20.0), pos2(690.0, 690.0));
        page.marks("night train")[0].center()
    };
    let mut opened = |to: Pos2| {
        page.frame(vec![Event::PointerMoved(center)]);
        page.button(center, true);
        page.frame(vec![Event::PointerMoved(to)]);
        let input = RawInput {
            events: vec![Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let cache = &mut page.cache;
        let out = page.ctx.run_ui(input, |ui| {
            CommonMarkViewer::new().show_scrollable("doc", ui, cache, DOC);
        });
        let mut commands = out.platform_output.commands.iter();
        commands.any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
    };
    assert!(opened(center));
    assert!(!opened(center + egui::vec2(120.0, 0.0)));
}
