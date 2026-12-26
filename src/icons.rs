// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's own icons and the widgets that show them (devlog 237).
//!
//! Every icon is strokes on one 16 pt grid drawn with the painter: one weight
//! and one size at any zoom, and no font has to have the glyph.

use eframe::egui::{self, emath::RectTransform, pos2, vec2, Color32, Pos2, Rect, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    /// A window with its left panel.
    Explorer,
    /// A window with its right panel.
    Outline,
    Back,
    Forward,
    Up,
    Down,
    Plus,
    Close,
    ExpandAll,
    CollapseAll,
    Refresh,
    Sort,
    ChevronRight,
    ChevronDown,
    File,
    Folder,
}

/// The side of the grid icons are drawn on.
const GRID: f32 = 16.0;
/// The side of an icon button.
pub(crate) const BUTTON_SIZE: f32 = 24.0;

/// Paint `icon` in `rect`, which should be square.
pub(crate) fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let to_screen = RectTransform::from_to(
        Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(GRID)),
        rect,
    );
    let stroke = Stroke::new(1.3 * rect.width() / GRID, color);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points
                .iter()
                .map(|&(x, y)| to_screen * pos2(x, y))
                .collect(),
            stroke,
        ));
    };
    let window = || {
        painter.rect_stroke(
            Rect::from_min_max(to_screen * pos2(2.0, 3.0), to_screen * pos2(14.0, 13.0)),
            2.5 * rect.width() / GRID,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Explorer => {
            window();
            line(&[(6.5, 3.0), (6.5, 13.0)]);
        }
        Icon::Outline => {
            window();
            line(&[(9.5, 3.0), (9.5, 13.0)]);
        }
        Icon::Back => {
            line(&[(13.0, 8.0), (3.0, 8.0)]);
            line(&[(7.0, 4.0), (3.0, 8.0), (7.0, 12.0)]);
        }
        Icon::Forward => {
            line(&[(3.0, 8.0), (13.0, 8.0)]);
            line(&[(9.0, 4.0), (13.0, 8.0), (9.0, 12.0)]);
        }
        Icon::Up => {
            line(&[(8.0, 13.0), (8.0, 3.0)]);
            line(&[(4.0, 7.0), (8.0, 3.0), (12.0, 7.0)]);
        }
        Icon::Down => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(4.0, 9.0), (8.0, 13.0), (12.0, 9.0)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.5), (8.0, 12.5)]);
            line(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Close => {
            line(&[(4.5, 4.5), (11.5, 11.5)]);
            line(&[(11.5, 4.5), (4.5, 11.5)]);
        }
        Icon::ExpandAll => {
            line(&[(4.5, 6.0), (8.0, 2.5), (11.5, 6.0)]);
            line(&[(4.5, 10.0), (8.0, 13.5), (11.5, 10.0)]);
        }
        Icon::CollapseAll => {
            line(&[(5.0, 1.5), (8.0, 4.5), (11.0, 1.5)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
            line(&[(5.0, 14.5), (8.0, 11.5), (11.0, 14.5)]);
        }
        Icon::Refresh => {
            // Most of a circle, clockwise, and the arrow at its end.
            let arc: Vec<(f32, f32)> = (0..=20)
                .map(|step| {
                    let angle = (-10.0 + 15.0 * step as f32).to_radians();
                    (8.0 + 5.0 * angle.cos(), 8.0 + 5.0 * angle.sin())
                })
                .collect();
            line(&arc);
            line(&[(12.9, 2.6), (12.9, 7.1), (8.6, 7.1)]);
        }
        Icon::Sort => {
            line(&[(3.0, 4.5), (13.0, 4.5)]);
            line(&[(3.0, 8.0), (10.0, 8.0)]);
            line(&[(3.0, 11.5), (7.0, 11.5)]);
        }
        Icon::ChevronRight => line(&[(6.25, 4.5), (9.75, 8.0), (6.25, 11.5)]),
        Icon::ChevronDown => line(&[(4.5, 6.25), (8.0, 9.75), (11.5, 6.25)]),
        Icon::File => {
            line(&[
                (9.5, 2.0),
                (3.5, 2.0),
                (3.5, 14.0),
                (12.5, 14.0),
                (12.5, 5.0),
                (9.5, 2.0),
                (9.5, 5.0),
                (12.5, 5.0),
            ]);
        }
        Icon::Folder => {
            line(&[
                (2.0, 12.5),
                (2.0, 3.5),
                (6.5, 3.5),
                (8.0, 5.0),
                (14.0, 5.0),
                (14.0, 12.5),
                (2.0, 12.5),
                (2.0, 11.0),
            ]);
        }
    }
}

/// `egui::CollapsingHeader`'s icon: the chevron of the side panels' rows.
pub(crate) fn disclosure(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let icon = if openness > 0.5 {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let rect = Rect::from_center_size(response.rect.center(), egui::Vec2::splat(12.0));
    paint(ui.painter(), rect, icon, color);
}

/// The ring around a widget that has the keyboard.
pub(crate) fn paint_focus_ring(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
        egui::StrokeKind::Inside,
    );
}

/// A square button with only an icon. `label` names it for a screen reader.
pub(crate) fn button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    sized_button(ui, icon, label, BUTTON_SIZE)
}

/// [`button`] with sides of `size`.
pub(crate) fn sized_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.to_owned()));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let color = if response.hovered() {
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        };
        if response.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(rect, 6.0, visuals.widgets.active.weak_bg_fill);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
        }
        paint(
            ui.painter(),
            Rect::from_center_size(rect.center(), egui::Vec2::splat(GRID)),
            icon,
            color,
        );
        if response.has_focus() {
            paint_focus_ring(ui, rect);
        }
    }
    response
}

/// The interface's bold face, once the app has its fonts.
pub(crate) fn strong_family(ctx: &egui::Context) -> egui::FontFamily {
    let family = egui::FontFamily::Name(crate::system_fonts::INTERFACE_STRONG_FONT_FAMILY.into());
    if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        family
    } else {
        egui::FontFamily::Proportional
    }
}

/// One row of the explorer or the outline, as wide as the list. A text that
/// does not fit ends in "…" and shows whole on hover.
pub(crate) struct SideRow<'a> {
    pub(crate) text: &'a str,
    pub(crate) indent: f32,
    pub(crate) height: f32,
    /// The row of the document or section shown.
    pub(crate) selected: bool,
    /// Room for a chevron, and whether it points down (open).
    pub(crate) chevron: Option<Option<bool>>,
    pub(crate) icon: Option<Icon>,
    /// A dot after the text.
    pub(crate) dot: Option<Color32>,
    /// On screen: in the text's own colour.
    pub(crate) near: bool,
    /// How much of an open row's chevron shows; a closed one always does.
    pub(crate) chevron_shown: f32,
}

pub(crate) struct SideRowResponse {
    pub(crate) row: egui::Response,
    /// The chevron's own click area, when it has one to click.
    pub(crate) chevron: Option<egui::Response>,
}

/// How wide a `SideRow` needs to be to show all of `text`.
pub(crate) fn side_row_width(
    ui: &egui::Ui,
    text: &str,
    indent: f32,
    chevron: bool,
    icon: bool,
) -> f32 {
    let mut font = egui::TextStyle::Button.resolve(ui.style());
    if crate::theme::row_fill(ui.visuals()).is_none() {
        // The row of the document shown is bold.
        font.family = strong_family(ui.ctx());
    }
    let text = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let before = if chevron { 18.0 } else { 0.0 } + if icon { 20.0 } else { 0.0 };
    // Room for the dot too, or it cuts the text when it appears.
    12.0 + indent + before + text.size().x + 13.0
}

/// The rows' fills let the outline's band behind them through.
fn soft_fill(visuals: &egui::Visuals, strength: f32) -> Color32 {
    let strength = strength * if visuals.dark_mode { 1.0 } else { 0.6 };
    visuals.strong_text_color().gamma_multiply(strength)
}

impl SideRow<'_> {
    pub(crate) fn show(self, ui: &mut egui::Ui) -> SideRowResponse {
        const PAD: f32 = 6.0;
        const CHEVRON: f32 = 18.0;
        const ICON: f32 = 14.0;
        const ICON_GAP: f32 = 6.0;
        const DOT: f32 = 12.0;
        const SHORTEST: f32 = 40.0;
        let mut font = egui::TextStyle::Button.resolve(ui.style());
        let row_fill = crate::theme::row_fill(ui.visuals());
        if self.selected && row_fill.is_none() {
            font.family = strong_family(ui.ctx());
        }
        let chevron_width = if self.chevron.is_some() { CHEVRON } else { 0.0 };
        let icon_width = if self.icon.is_some() {
            ICON + ICON_GAP
        } else {
            0.0
        };
        let lead = PAD + self.indent;
        let dot_width = if self.dot.is_some() { DOT } else { 0.0 };
        let around = lead + chevron_width + icon_width + dot_width + PAD;
        // Deep in a tree some of the name still shows; the list scrolls there.
        let room = (ui.available_width() - around).max(SHORTEST);
        let mut job = egui::text::LayoutJob::simple_singleline(
            self.text.to_owned(),
            font,
            Color32::PLACEHOLDER,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = ui.painter().layout_job(job);
        let elided = galley.elided;
        let width = (around + room).max(ui.available_width());
        let (rect, row) = ui.allocate_exact_size(vec2(width, self.height), egui::Sense::click());
        let enabled = ui.is_enabled();
        row.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                enabled,
                self.selected,
                self.text.to_owned(),
            )
        });
        let chevron_rect = Rect::from_min_size(
            pos2(rect.left() + lead, rect.top()),
            vec2(CHEVRON, rect.height()),
        );
        // After the row, so it takes the click there.
        let chevron = self.chevron.flatten().map(|open| {
            let response = ui.interact(chevron_rect, row.id.with("chevron"), egui::Sense::click());
            response.widget_info(|| {
                let label = format!("{} {}", if open { "Collapse" } else { "Expand" }, self.text);
                egui::WidgetInfo::labeled(egui::Role::Button, enabled, label)
            });
            (open, response)
        });

        if ui.is_rect_visible(rect) {
            let visuals = ui.visuals();
            let over_chevron = chevron.as_ref().is_some_and(|(_, r)| r.hovered());
            let hovered = row.hovered() || over_chevron;
            if self.selected {
                let fill = soft_fill(visuals, if hovered { 0.13 } else { 0.09 });
                ui.painter().rect_filled(rect, 6.0, fill);
                if let Some(marker) = crate::theme::row_marker(visuals) {
                    let bar = Rect::from_min_size(
                        pos2(rect.left(), rect.top() + 5.0),
                        vec2(3.0, rect.height() - 10.0),
                    );
                    ui.painter().rect_filled(bar, 1.5, marker);
                }
            } else if hovered {
                let fill = soft_fill(visuals, 0.06);
                ui.painter().rect_filled(rect, 6.0, fill);
            }
            if let Some((open, response)) = &chevron {
                let shown = if *open && !response.has_focus() {
                    self.chevron_shown
                } else {
                    1.0
                };
                paint(
                    ui.painter(),
                    Rect::from_center_size(chevron_rect.center(), egui::Vec2::splat(12.0)),
                    if *open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    if response.hovered() {
                        visuals.strong_text_color()
                    } else {
                        visuals.weak_text_color()
                    }
                    .gamma_multiply(shown),
                );
            }
            let mut x = rect.left() + lead + chevron_width;
            if let Some(icon) = self.icon {
                paint(
                    ui.painter(),
                    Rect::from_min_size(
                        pos2(x, rect.center().y - ICON * 0.5),
                        egui::Vec2::splat(ICON),
                    ),
                    icon,
                    visuals.weak_text_color(),
                );
                x += icon_width;
            }
            let text_width = galley.size().x;
            let text_pos = pos2(x, rect.center().y - galley.size().y * 0.5);
            let color = if self.selected {
                visuals.strong_text_color()
            } else if self.near {
                visuals.text_color()
            } else {
                crate::theme::row_text(visuals)
            };
            ui.painter().galley(text_pos, galley, color);
            if let Some(dot) = self.dot {
                ui.painter()
                    .circle_filled(pos2(x + text_width + 8.0, rect.center().y), 3.0, dot);
            }
            if row.has_focus() {
                paint_focus_ring(ui, rect);
            } else if let Some((_, response)) = chevron.as_ref().filter(|(_, r)| r.has_focus()) {
                paint_focus_ring(ui, response.rect);
            }
        }
        let row = if elided {
            row.on_hover_text(self.text)
        } else {
            row
        };
        SideRowResponse {
            row,
            chevron: chevron.map(|(_, response)| response),
        }
    }
}
