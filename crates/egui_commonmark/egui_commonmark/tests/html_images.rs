//! Pictures written as HTML, the way READMEs write their banners, badges and
//! icon tables, are drawn; their tags are not shown as text.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use std::sync::Arc;

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

/// Serves `test://` images 40 by 20, so the tests need no decoder.
struct TestImages;

impl egui::load::ImageLoader for TestImages {
    fn id(&self) -> &str {
        "html_images::TestImages"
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
            image: Arc::new(egui::ColorImage::filled([40, 20], egui::Color32::RED)),
        })
    }
    fn forget(&self, _uri: &str) {}
    fn forget_all(&self) {}
    fn byte_size(&self) -> usize {
        0
    }
}

#[derive(Default)]
struct Painted {
    text: String,
    /// Each text shape: its text, colour and width.
    labels: Vec<(String, egui::Color32, f32)>,
    images: Vec<Rect>,
}

fn walk(shape: &Shape, painted: &mut Painted) {
    match shape {
        Shape::Text(t) => {
            painted.text.push_str(&t.galley.job.text);
            painted.text.push('\n');
            let color = t.galley.job.sections.first().map(|s| s.format.color);
            painted.labels.push((
                t.galley.job.text.clone(),
                color.unwrap_or_default(),
                t.galley.size().x,
            ));
        }
        Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
            painted.images.push(r.rect)
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, painted)),
        _ => {}
    }
}

fn render(markdown: &str) -> Painted {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = |cache: &mut CommonMarkCache, markdown: &str| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 800.0))),
            ..Default::default()
        };
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(600))
                    .show_scrollable("html-doc", ui, cache, markdown);
            });
        });
        let mut painted = Painted::default();
        for clipped in &full.shapes {
            walk(&clipped.shape, &mut painted);
        }
        painted
    };
    // The renderer installs egui_extras' loaders on its first frame, and the
    // last loader added is asked first.
    frame(&mut cache, "");
    ctx.add_image_loader(Arc::new(TestImages));
    let mut painted = Painted::default();
    for _ in 0..4 {
        painted = frame(&mut cache, markdown);
    }
    painted
}

#[test]
fn a_centred_banner_takes_the_column_and_shows_no_markup() {
    let painted = render(
        "<p align=\"center\"><img src=\"test://banner.png\" alt=\"Banner\" width=\"100%\"></p>\n",
    );
    assert_eq!(painted.images.len(), 1, "{:?}", painted.images);
    assert!(
        (painted.images[0].width() - 600.0).abs() < 1.0,
        "{:?}",
        painted.images
    );
    assert!(
        (painted.images[0].height() - 300.0).abs() < 1.0,
        "{:?}",
        painted.images
    );
    assert!(!painted.text.contains('<'), "{}", painted.text);
}

#[test]
fn badges_share_a_centred_row() {
    let painted = render(
        "<p align=\"center\">\n<img src=\"test://a.png\">\n<img src=\"test://b.png\">\n</p>\n",
    );
    assert_eq!(painted.images.len(), 2, "{:?}", painted.images);
    let (a, b) = (painted.images[0], painted.images[1]);
    assert!(
        (a.top() - b.top()).abs() < 1.0 && a.right() + 3.0 < b.left(),
        "{a:?} {b:?}"
    );
    let column_middle = painted.images.iter().map(|r| r.center().x).sum::<f32>() / 2.0;
    assert!((column_middle - 450.0).abs() < 20.0, "{a:?} {b:?}");
}

#[test]
fn an_icon_table_shows_its_icons_and_links() {
    let painted = render(
        "<table>\n<tr>\n<td><img src=\"test://i.png\" width=\"28\" alt=\"\"><br><a href=\"a.md\"><b>One Click</b></a><br>Plain text.</td>\n<td><img src=\"test://j.png\" width=\"28\"><br>Second</td>\n</tr>\n</table>\n",
    );
    assert_eq!(painted.images.len(), 2, "{:?}", painted.images);
    assert!(
        (painted.images[0].width() - 28.0).abs() < 1.0,
        "{:?}",
        painted.images
    );
    for words in ["One Click", "Plain text.", "Second"] {
        assert!(painted.text.contains(words), "{words}: {}", painted.text);
    }
}

#[test]
fn an_inline_linked_img_is_drawn_and_sub_tags_are_hidden() {
    let painted = render(
        "<a href=\"a.md\"><img src=\"test://badge.png\"></a> after\n\n<sub>Small print.</sub>\n",
    );
    assert_eq!(painted.images.len(), 1, "{:?}", painted.images);
    assert!(painted.text.contains("Small print."), "{}", painted.text);
    assert!(!painted.text.contains('<'), "{}", painted.text);
}

#[test]
fn an_inline_text_link_stays_a_link() {
    let painted =
        render("Read the <a href=\"x.md\">guide</a>.\n\nAn <a href=\"y.md\">open one\n\nAfter.\n");
    let link_color = egui::Visuals::dark().hyperlink_color;
    for word in ["guide", "open one"] {
        assert!(
            painted
                .labels
                .iter()
                .any(|(t, c, _)| t == word && *c == link_color),
            "{word}: {:?}",
            painted.labels
        );
    }
    assert!(painted
        .labels
        .iter()
        .any(|(t, c, _)| t == "After." && *c != link_color));
    assert!(!painted.text.contains('<'), "{}", painted.text);
}

#[test]
fn a_pipe_table_holds_an_img_at_its_size() {
    let painted = render(
        "| Picture | Text |\n|---|---|\n| <img src=\"test://a.png\" width=\"200\" alt=\"a long description of the picture\"> | x |\n\nAfter.\n",
    );
    assert_eq!(painted.images.len(), 1, "{:?}", painted.images);
    let image = painted.images[0];
    assert!((image.width() - 200.0).abs() < 1.0, "{image:?}");
    assert!((image.height() - 100.0).abs() < 1.0, "{image:?}");
    assert!(!painted.text.contains('<'), "{}", painted.text);
}
