//! The line the text's width is dragged by (devlog 263): short, faint and
//! level with the pointer. It comes up as the pointer gets near and is clear
//! once it can be dragged. The sidebars have the same line (devlog
//! 271), and a side of the document has one of the two (devlog 277).

use crate::egui::{self, epaint, pos2, Color32, Pos2, Rangef, Rect};

/// One of the two lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Edge {
    pub(crate) x: f32,
    /// Where the pointer takes hold of it.
    pub(crate) grab: Rangef,
}

/// How far outside the page a line stands.
const OUT: f32 = 14.0;
/// How far from the line it can be taken.
const GRAB: f32 = 12.0;
/// What stays free of the handle next to the page.
const CLEAR: f32 = 4.0;
/// The sidebar's own handle, at the edge of the document area.
const SIDEBAR: f32 = 4.0;
/// Where the scroll bar is, from the document area's right edge.
const BAR: Rangef = Rangef {
    min: 13.0,
    max: 20.0,
};

/// The lines beside a page, or something wider on it, that is `page` wide in
/// the document area `area`: left and right. On a sheet they are its edges.
pub(crate) fn edges(page: Rangef, area: Rangef, sheet: bool) -> [Edge; 2] {
    let out = if sheet { 0.0 } else { OUT };
    let left = (page.min - out).max(area.min + SIDEBAR + 5.0);
    let mut right = page.max + out;
    let bar = Rangef::new(area.max - BAR.max, area.max - BAR.min);
    // Not against the scroll bar: before it, or where there is no gap, past it.
    const APART: f32 = 6.0;
    if right > bar.min - APART {
        right = if page.max + APART <= bar.min - APART {
            bar.min - APART
        } else {
            area.max - SIDEBAR - 4.0
        };
    }
    let mut grab = Rangef::new(right - GRAB, right + GRAB);
    grab.min = grab.min.max(page.max + CLEAR).min(right - 4.0);
    // The scroll bar keeps its place.
    if right > bar.max {
        grab.min = grab.min.max(bar.max);
        grab.max = grab.max.min(area.max - SIDEBAR);
    } else {
        grab.max = grab.max.min(bar.min).max(right);
    }
    [
        Edge {
            x: left,
            grab: Rangef::new(
                (left - GRAB).max(area.min + SIDEBAR),
                (left + GRAB).min(page.min - CLEAR).max(left + 4.0),
            ),
        },
        Edge { x: right, grab },
    ]
}

/// Half the line's height, and half of the part that does not fade.
pub(crate) const REACH: f32 = 40.0;
const SOLID: f32 = 14.0;
const THICK: f32 = 3.0;
/// From how far away the pointer brings it up.
const NEAR: f32 = 90.0;
/// The same for a sidebar's: its rows and the text can lie right beside it.
const NEAR_SIDEBAR: f32 = 40.0;

/// A line `REACH` up and down from `at` that fades at both ends.
fn faded(painter: &egui::Painter, at: Pos2, colour: Color32, thick: f32) {
    let pixel = 1.0 / painter.pixels_per_point();
    let left = ((at.x - thick / 2.0) / pixel).round() * pixel;
    let mut mesh = epaint::Mesh::default();
    for (y, colour) in [
        (-REACH, Color32::TRANSPARENT),
        (-SOLID, colour),
        (SOLID, colour),
        (REACH, Color32::TRANSPARENT),
    ] {
        mesh.colored_vertex(pos2(left, at.y + y), colour);
        mesh.colored_vertex(pos2(left + thick, at.y + y), colour);
    }
    for row in [0, 2, 4] {
        mesh.add_triangle(row, row + 1, row + 2);
        mesh.add_triangle(row + 1, row + 2, row + 3);
    }
    painter.add(mesh);
}

fn mixed(visuals: &egui::Visuals, share: f32) -> Color32 {
    visuals
        .panel_fill
        .lerp_to_gamma(visuals.text_color(), share)
}

/// The line at `at` while something is dragged by it, or can be.
fn clear(painter: &egui::Painter, visuals: &egui::Visuals, at: Pos2) {
    // Wide tables and pictures can lie under it.
    faded(painter, at, visuals.panel_fill, THICK + 2.0);
    faded(painter, at, mixed(visuals, 0.75), THICK);
}

/// Draw the line a sidebar is dragged by, at its edge `x`, like the text's.
pub(crate) fn paint_sidebar(painter: &egui::Painter, x: f32, y: Rangef, held: &egui::Response) {
    let style = painter.ctx().global_style();
    if held.hovered() || held.dragged() {
        let pointer = painter.ctx().input(|i| i.pointer.latest_pos());
        let level = pointer.map_or(y.center(), |p| y.clamp(p.y));
        clear(painter, &style.visuals, pos2(x, level));
    } else if held.has_focus() {
        let colour = style.visuals.hyperlink_color;
        faded(painter, pos2(x, y.center()), colour, THICK);
    } else if let Some(p) = painter.ctx().input(|i| i.pointer.latest_pos()) {
        // Not for a pointer that drags something else or is over a menu.
        let ctx = painter.ctx();
        let free = y.contains(p.y)
            && !ctx.input(|i| i.pointer.any_down())
            && ctx
                .layer_id_at(p)
                .is_none_or(|layer| layer.order == egui::Order::Background);
        let away = (p.x - x).abs() / NEAR_SIDEBAR;
        if free && away < 1.0 {
            let colour = mixed(&style.visuals, 0.5).gamma_multiply((1.0 - away).sqrt());
            faded(painter, pos2(x, p.y), colour, THICK);
        }
    }
}

/// Draw the line at `x` of the document area `area`, beside the page's edge at
/// `page` or something wider.
pub(crate) fn paint(ui: &egui::Ui, x: f32, page: f32, held: &egui::Response, area: Rect) {
    let visuals = ui.visuals();
    let painter = ui.painter().with_clip_rect(area);
    let pointer = ui.input(|i| i.pointer.latest_pos());
    if held.hovered() || held.dragged() {
        // Dragged, it is under the pointer: beside a wide picture the text's
        // edge moves without it.
        let x = match pointer {
            Some(p) if held.dragged() => area.x_range().clamp(p.x),
            _ => x,
        };
        let y = pointer.map_or(area.center().y, |p| area.y_range().clamp(p.y));
        clear(&painter, visuals, pos2(x, y));
    } else if held.has_focus() {
        // Who uses the keyboard has no pointer to look at.
        faded(
            &painter,
            pos2(x, area.center().y),
            visuals.hyperlink_color,
            THICK,
        );
    } else if let Some(p) = pointer {
        // Not for a pointer that selects text or is over a menu.
        let free = area.contains(p)
            && !ui.input(|i| i.pointer.any_down())
            && ui
                .ctx()
                .layer_id_at(p)
                .is_none_or(|layer| layer == ui.layer_id());
        // From the page's edge on: beside a wide picture that is far from it.
        let between = Rangef::new(x.min(page), x.max(page));
        let away = (p.x - between.clamp(p.x)).abs() / NEAR;
        if free && away < 1.0 {
            let strength = (1.0 - away).sqrt();
            faded(
                &painter,
                pos2(x, p.y),
                mixed(visuals, 0.5).gamma_multiply(strength),
                THICK,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines stand clear of text, scroll bar and sidebars, and there
    /// is room to take them.
    #[test]
    fn the_lines_have_room_of_their_own() {
        let area = Rangef::new(346.0, 1146.0);
        for column in (360..=736).map(|column| column as f32) {
            let middle = area.center();
            let text = Rangef::new(middle - column / 2.0, middle + column / 2.0);
            let page = Rangef::new(text.min - 32.0, text.max + 32.0);
            for sheet in [false, true] {
                let [left, right] = edges(page, area, sheet);
                for edge in [left, right] {
                    assert!(edge.grab.contains(edge.x), "{column} {edge:?}");
                    assert!(edge.grab.span() >= 8.0, "{column} {edge:?}");
                }
                assert!(left.grab.min >= area.min + SIDEBAR);
                assert!(right.grab.max <= area.max - SIDEBAR);
                let bar = Rangef::new(area.max - BAR.max, area.max - BAR.min);
                assert!(right.grab.max <= bar.min || right.grab.min >= bar.max);
                assert!(right.x <= bar.min - 5.0 || right.x >= bar.max + 5.0);
                // Text that fills the area has no margin.
                if !sheet && page.min - CLEAR > area.min + 10.0 {
                    assert!(left.x < page.min - CLEAR && right.x > page.max + CLEAR);
                }
            }
        }
    }
}
