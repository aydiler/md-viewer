// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws a frame's shapes into a picture on the CPU, as the graphics card
//! would, so the check needs no display.

use eframe::egui::{
    self,
    epaint::{textures::TexturesDelta, ImageData, Primitive},
    Color32, Pos2, TextureId,
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Painter {
    textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)>,
}

impl Painter {
    /// Take the textures a frame brings; every frame's are needed.
    pub(crate) fn update(&mut self, delta: &TexturesDelta) {
        for (id, delta) in delta
            .set
            .iter()
            .flat_map(|(id, all)| all.iter().map(move |d| (id, d)))
        {
            let ImageData::Color(image) = &delta.image;
            match delta.pos {
                None => {
                    self.textures
                        .insert(*id, (image.size, image.pixels.clone()));
                }
                Some([x, y]) => {
                    let Some((size, pixels)) = self.textures.get_mut(id) else {
                        continue;
                    };
                    for (row, line) in image.pixels.chunks_exact(image.size[0]).enumerate() {
                        let start = (y + row) * size[0] + x;
                        pixels[start..start + line.len()].copy_from_slice(line);
                    }
                }
            }
        }
    }

    fn sample(&self, id: TextureId, uv: Pos2) -> Color32 {
        let Some((size, pixels)) = self.textures.get(&id) else {
            return Color32::WHITE;
        };
        let x = uv.x * size[0] as f32 - 0.5;
        let y = uv.y * size[1] as f32 - 0.5;
        let texel = |x: f32, y: f32| {
            let x = (x.max(0.0) as usize).min(size[0] - 1);
            let y = (y.max(0.0) as usize).min(size[1] - 1);
            pixels[y * size[0] + x]
        };
        let (left, top) = (x.floor(), y.floor());
        let upper = texel(left, top).lerp_to_gamma(texel(left + 1.0, top), x - left);
        let lower = texel(left, top + 1.0).lerp_to_gamma(texel(left + 1.0, top + 1.0), x - left);
        upper.lerp_to_gamma(lower, y - top)
    }

    /// The frame `out` as a picture.
    pub(crate) fn draw(&self, ctx: &egui::Context, out: &egui::FullOutput) -> image::RgbaImage {
        let scale = out.pixels_per_point;
        let size = ctx.content_rect().size() * scale;
        let (width, height) = (size.x.round() as usize, size.y.round() as usize);
        let mut pixels = vec![Color32::BLACK; width * height];
        for part in ctx.tessellate(out.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = &part.primitive else {
                continue;
            };
            let clip = part.clip_rect * scale;
            let (left, right) = (
                clip.left().round().max(0.0),
                clip.right().round().min(width as f32),
            );
            let (top, bottom) = (
                clip.top().round().max(0.0),
                clip.bottom().round().min(height as f32),
            );
            for corners in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] =
                    [corners[0], corners[1], corners[2]].map(|i| mesh.vertices[i as usize]);
                let [pa, pb, pc] = [a, b, c].map(|v| v.pos.to_vec2() * scale);
                let whole = (pb - pa).x * (pc - pa).y - (pb - pa).y * (pc - pa).x;
                if whole == 0.0 {
                    continue;
                }
                let span = |x: f32, y: f32, z: f32| (x.min(y).min(z), x.max(y).max(z));
                let (x0, x1) = span(pa.x, pb.x, pc.x);
                let (y0, y1) = span(pa.y, pb.y, pc.y);
                let plain =
                    (a.uv == b.uv && b.uv == c.uv && a.color == b.color && b.color == c.color)
                        .then(|| {
                            let texel = self.sample(mesh.texture_id, a.uv);
                            multiply(a.color.to_array().map(f32::from), texel)
                        });
                if let Some(color) = plain {
                    // One colour: the triangle's part of each row at once.
                    for y in y0.floor().max(top) as usize..y1.ceil().clamp(0.0, bottom) as usize {
                        let at = y as f32 + 0.5;
                        let (mut from, mut to) = (f32::MAX, f32::MIN);
                        for (p, q) in [(pa, pb), (pb, pc), (pc, pa)] {
                            if (p.y <= at) != (q.y <= at) {
                                let x = p.x + (at - p.y) / (q.y - p.y) * (q.x - p.x);
                                from = from.min(x);
                                to = to.max(x);
                            }
                        }
                        let from = (from - 0.5).ceil().max(left);
                        let to = (to - 0.5).ceil().min(right);
                        if from < to {
                            let row =
                                &mut pixels[y * width + from as usize..y * width + to as usize];
                            if color.is_opaque() {
                                row.fill(color);
                            } else {
                                row.iter_mut().for_each(|under| *under = under.blend(color));
                            }
                        }
                    }
                    continue;
                }
                for y in y0.floor().max(top) as usize..y1.ceil().clamp(0.0, bottom) as usize {
                    for x in x0.floor().max(left) as usize..x1.ceil().clamp(0.0, right) as usize {
                        let p = egui::vec2(x as f32 + 0.5, y as f32 + 0.5);
                        let part = |q: egui::Vec2, r: egui::Vec2| {
                            ((r - q).x * (p - q).y - (r - q).y * (p - q).x) / whole
                        };
                        let (wa, wb, wc) = (part(pb, pc), part(pc, pa), part(pa, pb));
                        if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                            continue;
                        }
                        let mix = |f: fn(Color32) -> u8| {
                            f32::from(f(a.color)) * wa
                                + f32::from(f(b.color)) * wb
                                + f32::from(f(c.color)) * wc
                        };
                        let uv = (a.uv.to_vec2() * wa + b.uv.to_vec2() * wb + c.uv.to_vec2() * wc)
                            .to_pos2();
                        let texel = self.sample(mesh.texture_id, uv);
                        let color = multiply(
                            [
                                mix(|c| c.r()),
                                mix(|c| c.g()),
                                mix(|c| c.b()),
                                mix(|c| c.a()),
                            ],
                            texel,
                        );
                        let under = &mut pixels[y * width + x];
                        *under = under.blend(color);
                    }
                }
            }
        }
        let bytes = pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]);
        image::RgbaImage::from_raw(width as u32, height as u32, bytes.collect()).unwrap()
    }
}

fn multiply(color: [f32; 4], texel: Color32) -> Color32 {
    let texel = texel.to_array().map(f32::from);
    let [r, g, b, a] = std::array::from_fn(|i| (color[i] * texel[i] / 255.0).round() as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}
