//! A rendered diagram, drawn again at the size it is shown at.
//!
//! A diagram is a picture. Drawn once and scaled to the column, its small
//! letters go soft, so [`Diagram::texture_at`] draws the vector picture on a
//! thread at exactly the pixels it takes on screen (md-viewer devlog 266).

use std::sync::{Arc, Mutex};

/// The most pixels one drawing may have, for a diagram zoomed far in.
const MAX_PIXELS: f32 = 16.0e6;

/// What a drawing needs beside the vector picture.
#[derive(Clone, Copy)]
pub(crate) struct Colours {
    pub background: [u8; 3],
    pub dark: bool,
}

struct Shared {
    tree: resvg::usvg::Tree,
    colours: Colours,
    /// Twice the diagram's own size: shown until the exact one is there.
    base: egui::TextureHandle,
}

#[derive(Default)]
struct Exact {
    /// The width in pixels asked for, and its drawing.
    ready: Option<(usize, egui::TextureHandle)>,
    /// The width a thread is drawing.
    drawing: Option<usize>,
}

/// A diagram's vector picture and its drawings. A clone shares the picture
/// and keeps an exact drawing of its own, so the page and an enlarged view can
/// show it at two sizes.
pub struct Diagram {
    shared: Arc<Shared>,
    exact: Arc<Mutex<Exact>>,
}

impl Clone for Diagram {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            exact: Arc::default(),
        }
    }
}

/// `width` pixels, or as many as a picture of this shape may have.
fn allowed_width(size: egui::Vec2, width: f32, max_side: usize) -> usize {
    let ratio = size.y / size.x;
    let side = max_side as f32;
    width
        .min(side)
        .min(side / ratio)
        .min((MAX_PIXELS / ratio).sqrt())
        .round()
        .max(1.0) as usize
}

impl Diagram {
    pub(crate) fn new(
        ctx: &egui::Context,
        name: String,
        tree: resvg::usvg::Tree,
        colours: Colours,
        image: egui::ColorImage,
    ) -> Self {
        // Shown at a fraction of its size, where plain sampling skips whole
        // lines.
        let options =
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        let base = ctx.load_texture(name, image, options);
        Self {
            shared: Arc::new(Shared {
                tree,
                colours,
                base,
            }),
            exact: Arc::default(),
        }
    }

    /// The diagram's own size in points.
    pub fn size(&self) -> egui::Vec2 {
        tree_size(&self.shared.tree)
    }

    /// The best drawing there is for a width of `width` points. One at
    /// exactly that size is drawn on a thread when there is none; a repaint
    /// is asked for once it is ready.
    pub fn texture_at(&self, ctx: &egui::Context, width: f32) -> egui::TextureId {
        let max_side = ctx.input(|i| i.max_texture_side);
        let wanted = allowed_width(self.size(), width * ctx.pixels_per_point(), max_side);
        let mut exact = self.exact.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, texture)) = exact.ready.as_ref().filter(|(w, _)| *w == wanted) {
            return texture.id();
        }
        // One thread at a time: while the width is dragged, the next one
        // draws the width of that moment.
        if exact.drawing.is_none() {
            exact.drawing = Some(wanted);
            let (shared, slot, ctx) = (
                Arc::clone(&self.shared),
                Arc::clone(&self.exact),
                ctx.clone(),
            );
            let spawned = std::thread::Builder::new()
                .name("diagram".into())
                .spawn(move || {
                    let image = draw(&shared.tree, wanted, shared.colours);
                    let texture = image.map(|image| {
                        ctx.load_texture("diagram_exact", image, egui::TextureOptions::LINEAR)
                    });
                    let mut exact = slot.lock().unwrap_or_else(|e| e.into_inner());
                    exact.drawing = None;
                    if let Some(texture) = texture {
                        exact.ready = Some((wanted, texture));
                    }
                    drop(exact);
                    ctx.request_repaint();
                });
            if spawned.is_err() {
                exact.drawing = None;
            }
        }
        // Until then the larger drawing: it loses less than a small one
        // stretched.
        match &exact.ready {
            Some((width, texture)) if *width > self.shared.base.size()[0] => texture.id(),
            _ => self.shared.base.id(),
        }
    }
}

/// The vector picture in `svg`.
///
/// Lines marked `crispEdges`, as a schedule's grid, are drawn without
/// smoothing, and those thinner than a pixel fall between two: they are
/// smoothed like the others.
pub(crate) fn parse(svg: &[u8], options: &resvg::usvg::Options<'_>) -> Option<resvg::usvg::Tree> {
    let svg = std::str::from_utf8(svg)
        .ok()?
        .replace("crispEdges", "geometricPrecision");
    resvg::usvg::Tree::from_str(&svg, options).ok()
}

pub(crate) fn tree_size(tree: &resvg::usvg::Tree) -> egui::Vec2 {
    egui::vec2(tree.size().width(), tree.size().height())
}

/// The width of the first drawing: twice the diagram's own.
pub(crate) fn base_width(tree: &resvg::usvg::Tree, max_side: usize) -> usize {
    let size = tree_size(tree);
    allowed_width(size, size.x * 2.0, max_side)
}

/// `rect` moved to whole pixels, so an exact drawing is not smeared over two.
pub fn on_pixels(ctx: &egui::Context, rect: egui::Rect) -> egui::Rect {
    let pixels = ctx.pixels_per_point();
    let round = |v: f32| (v * pixels).round() / pixels;
    egui::Rect::from_min_size(
        egui::pos2(round(rect.min.x), round(rect.min.y)),
        egui::vec2(
            round(rect.width()).max(1.0 / pixels),
            round(rect.height()).max(1.0 / pixels),
        ),
    )
}

/// The picture `width` pixels wide, in the theme's colours.
pub(crate) fn draw(
    tree: &resvg::usvg::Tree,
    width: usize,
    colours: Colours,
) -> Option<egui::ColorImage> {
    let size = tree_size(tree);
    let scale = width as f32 / size.x;
    let height = (size.y * scale).round().max(1.0) as usize;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width as u32, height as u32)?;
    resvg::render(
        tree,
        // The rounded height is met exactly.
        resvg::tiny_skia::Transform::from_scale(scale, height as f32 / size.y),
        &mut pixmap.as_mut(),
    );

    // Premultiplied to straight alpha, for egui.
    let pixels = pixmap.data();
    let mut rgba = Vec::with_capacity(pixels.len());
    for chunk in pixels.chunks_exact(4) {
        let a = f32::from(chunk[3]) / 255.0;
        if a > 0.0 {
            let rgb = [0, 1, 2].map(|i| (f32::from(chunk[i]) / a).min(255.0) as u8);
            let rgb = if colours.dark {
                crate::misc::mermaid_dark_pixel(rgb, colours.background)
            } else {
                // The diagram's white becomes the frame's colour.
                [0, 1, 2].map(|i| {
                    let share = f32::from(colours.background[i]) / 255.0;
                    (f32::from(rgb[i]) * share).round() as u8
                })
            };
            rgba.extend_from_slice(&rgb);
        } else {
            rgba.extend_from_slice(&[0, 0, 0]);
        }
        rgba.push(chunk[3]);
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &rgba,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Colours = Colours {
        background: [255; 3],
        dark: false,
    };

    fn tree(width: u32, height: u32) -> resvg::usvg::Tree {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="{width}" height="{height}" fill="#ffffff"/></svg>"##
        );
        resvg::usvg::Tree::from_data(svg.as_bytes(), &Default::default()).unwrap()
    }

    fn diagram(ctx: &egui::Context) -> Diagram {
        let tree = tree(300, 100);
        let image = draw(&tree, base_width(&tree, 8192), WHITE).unwrap();
        Diagram::new(ctx, "test".into(), tree, WHITE, image)
    }

    fn wait(diagram: &Diagram) -> usize {
        for _ in 0..500 {
            let exact = diagram.exact.lock().unwrap();
            if let (None, Some((width, _))) = (exact.drawing, &exact.ready) {
                return *width;
            }
            drop(exact);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no exact drawing");
    }

    #[test]
    fn a_shrunk_diagram_is_drawn_at_the_pixels_it_takes() {
        let ctx = egui::Context::default();
        let diagram = diagram(&ctx);
        let base = diagram.shared.base.id();
        assert_eq!(diagram.texture_at(&ctx, 170.0), base);
        assert_eq!(wait(&diagram), 170);
        let exact = diagram.texture_at(&ctx, 170.0);
        assert_ne!(exact, base);
        // Another width falls back to the large drawing, never to the small.
        assert_eq!(diagram.texture_at(&ctx, 200.0), base);
        assert_eq!(wait(&diagram), 200);
    }

    #[test]
    fn no_line_goes_missing_in_a_small_drawing() {
        let mut svg = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="100"><style>.tick{shape-rendering:crispEdges}</style><g class="tick" stroke="#000000">"##,
        );
        for i in 0..20 {
            let x = i as f32 * 48.3 + 20.5;
            svg.push_str(&format!(r##"<line x1="{x}" x2="{x}" y1="0" y2="100"/>"##));
        }
        svg.push_str("</g></svg>");
        let tree = parse(svg.as_bytes(), &Default::default()).unwrap();
        for width in [400, 530, 647, 900] {
            let image = draw(&tree, width, WHITE).unwrap();
            let row = &image.pixels[width * 20..width * 21];
            let lines = (0..width)
                .filter(|&x| row[x].a() > 40 && (x == 0 || row[x - 1].a() <= 40))
                .count();
            assert_eq!(lines, 20, "{width} pixels wide");
        }
    }

    #[test]
    fn a_clone_keeps_its_own_size() {
        let ctx = egui::Context::default();
        let page = diagram(&ctx);
        page.texture_at(&ctx, 170.0);
        wait(&page);
        let enlarged = page.clone();
        enlarged.texture_at(&ctx, 900.0);
        assert_eq!(wait(&enlarged), 900);
        assert_eq!(wait(&page), 170);
    }

    #[test]
    fn no_drawing_is_larger_than_a_texture_may_be() {
        let size = egui::vec2(1000.0, 4000.0);
        assert_eq!(allowed_width(size, 500.0, 8192), 500);
        assert_eq!(allowed_width(size, 9000.0, 8192), 2000);
        assert_eq!(allowed_width(size, 9000.0, 2048), 512);
        let tall = tree(10, 5000);
        assert!(base_width(&tall, 2048) as f32 * 500.0 <= 2048.0);
    }

    #[test]
    fn a_picture_is_put_on_whole_pixels() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(10.4, 3.5), egui::vec2(99.7, 20.2));
        let rect = on_pixels(&ctx, rect);
        assert_eq!(rect.min, egui::pos2(10.0, 4.0));
        assert_eq!(rect.size(), egui::vec2(100.0, 20.0));
    }
}
