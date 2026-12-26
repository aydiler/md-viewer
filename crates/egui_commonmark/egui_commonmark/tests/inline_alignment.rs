//! Words on both sides of an inline image taller than the line sit on one
//! line (devlog 150).
//!
//! egui lays a wrapping row out one widget at a time and only grows it
//! downward, so a label after a tall image sees a taller row than a label
//! before it. Centred text, egui's default, dropped the words after the image
//! to its middle, below the words before it and below links, which were
//! already top-aligned. Text in a row an image made taller is now top-aligned
//! (`inline_text_valign`), where a later widget cannot move it; other rows,
//! including rows a formula made taller, keep their alignment.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use std::sync::Arc;

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const COLUMN_WIDTH: usize = 600;
/// Texels, and points at this scale, of the test image: three body lines high.
const TALL_IMAGE: [usize; 2] = [40, 72];

/// Serves `test://` images of `TALL_IMAGE` texels, so the tests need no
/// decoder.
struct TestImages;

impl egui::load::ImageLoader for TestImages {
    fn id(&self) -> &str {
        "inline_alignment::TestImages"
    }
    fn load(
        &self,
        _ctx: &Context,
        uri: &str,
        _size_hint: egui::load::SizeHint,
    ) -> egui::load::ImageLoadResult {
        if !uri.starts_with("test://") {
            return Err(egui::load::LoadError::NotSupported);
        }
        Ok(egui::load::ImagePoll::Ready {
            image: Arc::new(egui::ColorImage::filled(TALL_IMAGE, egui::Color32::RED)),
        })
    }
    fn forget(&self, _uri: &str) {}
    fn forget_all(&self) {}
    fn byte_size(&self) -> usize {
        0
    }
}

/// What a frame painted: each text with the baseline and x-height of its first
/// visible glyph (a leading space has no height), the images, and the list
/// bullets' centres.
#[derive(Default)]
struct Painted {
    texts: Vec<(String, f32, f32)>,
    images: Vec<Rect>,
    dots: Vec<Pos2>,
}

fn walk(shape: &Shape, painted: &mut Painted) {
    match shape {
        Shape::Text(t) => {
            let first = t.galley.rows.iter().find_map(|row| {
                row.glyphs
                    .iter()
                    .find(|glyph| !glyph.chr.is_whitespace())
                    .map(|glyph| (row, glyph))
            });
            if let Some((row, glyph)) = first {
                painted.texts.push((
                    t.galley.job.text.clone(),
                    t.pos.y + row.pos.y + glyph.pos.y,
                    glyph.uv_rect.size.y,
                ));
            }
        }
        Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
            painted.images.push(r.rect)
        }
        Shape::Circle(c) => painted.dots.push(c.center),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, painted)),
        _ => {}
    }
}

fn context() -> Context {
    let ctx = Context::default();
    let mut style = (*ctx.global_style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, egui::FontId::proportional(16.0));
    ctx.set_global_style(style);
    ctx
}

fn frame(ctx: &Context, cache: &mut CommonMarkCache, markdown: &str) -> Painted {
    frame_of(ctx, cache, markdown, CommonMarkViewer::new)
}

fn frame_of(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    viewer: impl Fn() -> CommonMarkViewer<'static>,
) -> Painted {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 800.0))),
        ..Default::default()
    };
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            viewer().default_width(Some(COLUMN_WIDTH)).show_scrollable(
                "inline-doc",
                ui,
                cache,
                markdown,
            );
        });
    });
    let mut painted = Painted::default();
    for clipped in &full.shapes {
        walk(&clipped.shape, &mut painted);
    }
    painted
}

/// `markdown` as painted once it has settled. The renderer installs
/// egui_extras' image loaders on its first frame, and the last loader added
/// is asked first, so the test's goes in after that frame.
fn render(markdown: &str) -> Painted {
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    frame(&ctx, &mut cache, "");
    ctx.add_image_loader(Arc::new(TestImages));
    let mut painted = Painted::default();
    for _ in 0..3 {
        painted = frame(&ctx, &mut cache, markdown);
    }
    painted
}

#[track_caller]
fn text_with<'a>(painted: &'a Painted, word: &str) -> &'a (String, f32, f32) {
    painted
        .texts
        .iter()
        .find(|(text, ..)| text.contains(word))
        .unwrap_or_else(|| {
            let texts: Vec<&String> = painted.texts.iter().map(|(text, ..)| text).collect();
            panic!("no painted text holds {word:?}; painted {texts:?}")
        })
}

/// Every word in `words` is painted on the baseline of the first.
#[track_caller]
fn assert_one_baseline(painted: &Painted, words: &[&str], what: &str) {
    let first = text_with(painted, words[0]).1;
    for word in &words[1..] {
        let y = text_with(painted, word).1;
        assert!(
            (y - first).abs() < 0.5,
            "{what}: {word:?} has its baseline at {y:.1}, {:+.1} pt from {:?} at {first:.1}",
            y - first,
            words[0]
        );
    }
}

/// The painted tall image, and the first word's baseline lying beside it.
#[track_caller]
fn tall_image_beside(painted: &Painted, word: &str, what: &str) -> Rect {
    let [image] = painted.images[..] else {
        panic!("{what}: expected one image, painted {:?}", painted.images)
    };
    assert!(
        (image.height() - TALL_IMAGE[1] as f32).abs() < 0.5,
        "{what}: the image is drawn at its own size: {image:?}"
    );
    let y = text_with(painted, word).1;
    assert!(
        y > image.top() && y < image.bottom(),
        "{what}: {word:?} (baseline {y:.1}) is not on the image's row {image:?}"
    );
    image
}

/// Before the fix the words after the image sat 24 pt below the words before
/// it, and the link and its neighbours were 24 pt apart.
#[test]
fn words_around_a_tall_inline_image_share_one_baseline() {
    let cases = [
        (
            "paragraph",
            "alpha ![x](test://tall.png) bravo [charlie](https://example.com/c) delta `echo` foxtrot\n",
        ),
        (
            "blockquote",
            "> alpha ![x](test://tall.png) bravo [charlie](https://example.com/c) delta `echo` foxtrot\n",
        ),
    ];
    for (what, markdown) in cases {
        let painted = render(markdown);
        tall_image_beside(&painted, "alpha", what);
        assert_one_baseline(
            &painted,
            &["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"],
            what,
        );
    }
}

/// In a table cell the words after the image join the link's baseline. A
/// cell's first row starts a little taller than a line of text, so centred
/// text sits 1 pt below links there on any row, as it did before; the words
/// before the image keep that pre-existing offset, not the 27 pt drop.
#[test]
fn a_table_cell_with_a_tall_inline_image_keeps_its_words_on_the_links_line() {
    let what = "table cell";
    let painted = render(
        "| head |\n|---|\n| alpha ![x](test://tall.png) bravo [charlie](https://example.com/c) delta `echo` foxtrot |\n",
    );
    tall_image_beside(&painted, "alpha", what);
    assert_one_baseline(
        &painted,
        &["charlie", "bravo", "delta", "echo", "foxtrot"],
        what,
    );
    let (before, link) = (
        text_with(&painted, "alpha").1,
        text_with(&painted, "charlie").1,
    );
    assert!(
        (before - link) >= 0.0 && (before - link) <= 1.0,
        "{what}: the words before the image are {:+.1} pt from the link, not the cell's 0 to 1 pt",
        before - link
    );
}

/// A list item that starts with the image: its bullet is placed from the
/// first text's layout, so it must follow that text to the top of the row.
#[test]
fn a_bullet_before_a_tall_inline_image_stays_on_the_text_line() {
    for (what, markdown) in [
        (
            "item led by the image",
            "- ![x](test://tall.png) xray [charlie](https://example.com/c) delta\n",
        ),
        (
            "item led by text",
            "- xray ![x](test://tall.png) bravo [charlie](https://example.com/c) delta\n",
        ),
    ] {
        let painted = render(markdown);
        tall_image_beside(&painted, "xray", what);
        assert_one_baseline(&painted, &["xray", "charlie", "delta"], what);
        let (_, baseline, x_height) = *text_with(&painted, "xray");
        // The item text starts with an `x`, so the bullet's target, the
        // lowercase optical centre, comes from the painted glyph itself.
        let expected = baseline - x_height / 2.0;
        let dot = painted
            .dots
            .iter()
            .min_by(|a, b| (a.y - expected).abs().total_cmp(&(b.y - expected).abs()))
            .expect("the bullet paints a circle");
        assert!(
            (dot.y - expected).abs() <= 1.0,
            "{what}: bullet at {:.1}, the text's optical centre at {expected:.1}",
            dot.y
        );
    }
}

/// An ordinary line does not move: links, code and plain text already shared
/// a baseline when the row is no taller than the text.
#[test]
fn an_ordinary_line_keeps_one_baseline() {
    let painted = render(
        "alpha [charlie](https://example.com/c) delta `echo` **golf** *hotel* ~~india~~ foxtrot\n",
    );
    assert!(painted.images.is_empty());
    assert_one_baseline(
        &painted,
        &[
            "alpha", "charlie", "delta", "echo", "golf", "hotel", "india", "foxtrot",
        ],
        "ordinary line",
    );
}

/// The picture of a formula without a descender ends this far below its line.
#[cfg(feature = "math")]
const ROOM_BELOW_FORMULA: f32 = 9.0;

/// Small formulas stood 2 to 3 pt above the line (devlog 265).
#[test]
#[cfg(feature = "math")]
fn a_formula_stands_on_the_line_of_its_text() {
    for (what, markdown) in [
        ("paragraph", "alpha $x$ bravo\n"),
        ("root", "alpha $\\sqrt{x}$ bravo\n"),
        ("list item", "- alpha $x$ bravo\n"),
        ("table cell", "| head |\n|---|\n| alpha $x$ bravo |\n"),
    ] {
        // The room a line has in md-viewer.
        let viewer = || CommonMarkViewer::new().line_height(1.5);
        let ctx = context();
        let mut cache = CommonMarkCache::default();
        let mut painted = Painted::default();
        for _ in 0..400 {
            painted = frame_of(&ctx, &mut cache, markdown, viewer);
            if !painted.images.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        // The row's height settles.
        for _ in 0..3 {
            painted = frame_of(&ctx, &mut cache, markdown, viewer);
        }
        let [formula] = painted.images[..] else {
            panic!("{what}: expected one formula, painted {:?}", painted.images)
        };
        let line = text_with(&painted, "bravo").1;
        let stands = formula.bottom() - ROOM_BELOW_FORMULA;
        assert!(
            (stands - line).abs() <= 1.5,
            "{what}: the formula stands at {stands:.1}, the text at {line:.1}"
        );
        assert_one_baseline(&painted, &["alpha", "bravo"], what);
    }
}

/// A picture that is not there showed a warning sign and no name (devlog 265).
#[test]
fn a_missing_picture_is_named() {
    let painted =
        render("![Floor plan](file:///nowhere/plan%20b.png) and ![](file:///nowhere/c.png)\n");
    text_with(&painted, "Could not load image: Floor plan (plan b.png)");
    text_with(&painted, "Could not load image: c.png");
}

/// A link that wraps to a heading's second row stands on the line of what
/// follows it, also with a heading font of its own and without a line height
/// (devlog 268).
#[test]
fn a_wrapped_link_in_a_heading_stands_on_its_line() {
    let heading = egui::FontFamily::Name(egui_commonmark_extended::HEADING_FONT_FAMILY.into());
    for own_font in [false, true] {
        for line_height in [None, Some(1.0), Some(1.5)] {
            let ctx = context();
            let mut fonts = egui::FontDefinitions::default();
            let mono = fonts.families[&egui::FontFamily::Monospace].clone();
            fonts.families.insert(heading.clone(), mono);
            ctx.set_fonts(fonts);
            let mut cache = CommonMarkCache::default();
            for level in ["#", "##", "###"] {
                let before = match level {
                    "#" => "A heading with enough words before",
                    "##" => "A heading with enough words before it",
                    _ => "A heading with quite enough words before its own",
                };
                let markdown = format!("{level} {before} [neighbourhood](x.md), and more\n");
                let viewer = || {
                    let viewer = CommonMarkViewer::new().use_heading_font_family(own_font);
                    match line_height {
                        Some(height) => viewer.line_height(height),
                        None => viewer,
                    }
                };
                let mut painted = Painted::default();
                for _ in 0..3 {
                    painted = frame_of(&ctx, &mut cache, &markdown, viewer);
                }
                let what = format!("{level}, own font {own_font}, line height {line_height:?}");
                let first = text_with(&painted, "A heading").1;
                let link = text_with(&painted, "neighbourhood").1;
                assert!(link > first + 10.0, "{what}: the link wrapped");
                assert_one_baseline(&painted, &["and more", "neighbourhood"], &what);
                // And in the middle of a row.
                let markdown = format!("{level} One [two](x.md) three\n");
                for _ in 0..3 {
                    painted = frame_of(&ctx, &mut cache, &markdown, viewer);
                }
                assert_one_baseline(&painted, &["One", "two", "three"], &what);
            }
        }
    }
}
