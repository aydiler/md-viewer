// SPDX-License-Identifier: GPL-3.0-or-later
//! A check of the window the way people use it (devlog 242), run by
//! `cargo test ui_check` and `scripts/ui-check.sh`: contrast, cut-off and
//! overlapping text, crowded buttons, small or nameless controls, and a walk
//! through the window with Tab.
//!
//! It reads what a frame hands over: the shapes to paint, and the widgets
//! with the names screen readers get. `screens` brings the app into each
//! state; `picture` draws what the frame shows, without a display.

mod picture;
mod screens;

use eframe::egui::{
    self,
    accesskit::{Node, NodeId, Role},
    epaint::{ClippedShape, Mesh, TextShape},
    Color32, Id, Pos2, Rect, Shape,
};
use std::collections::HashMap;

/// WCAG 2.2 AA: text, large text, and what a control is recognised by.
const TEXT_CONTRAST: f32 = 4.5;
const LARGE_TEXT_CONTRAST: f32 = 3.0;
const PART_CONTRAST: f32 = 3.0;
const LARGE_TEXT: f32 = 24.0;
/// The smallest control (WCAG 2.5.8), unless it has as much room around it.
const TARGET: f32 = 24.0;
/// The room between the words and the side of their button.
const SIDE_ROOM: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Kind {
    TextContrast,
    PartContrast,
    CutOff,
    Overlap,
    SticksOut,
    Tight,
    Small,
    Nameless,
    FocusUnseen,
    FocusBehind,
    Unreachable,
}

#[derive(Clone, Debug)]
pub(crate) struct Problem {
    pub(crate) kind: Kind,
    /// The text or the control's name.
    pub(crate) what: String,
    pub(crate) detail: String,
    pub(crate) at: Rect,
}

/// A filled area. Text has one too: the chips behind inline code.
#[derive(Clone, Debug)]
enum Area {
    Box(Rect),
    Triangles(Vec<[Pos2; 3]>),
}

impl Area {
    fn contains(&self, at: Pos2) -> bool {
        match self {
            Area::Box(rect) => rect.contains(at),
            Area::Triangles(all) => all.iter().any(|[a, b, c]| {
                let side = |p: Pos2, q: Pos2| (q - p).rot90().dot(at - p);
                let (x, y, z) = (side(*a, *b), side(*b, *c), side(*c, *a));
                (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
            }),
        }
    }
}

#[derive(Clone, Debug)]
enum Drawn {
    Fill {
        area: Area,
        color: Color32,
    },
    /// The edge of a box: a frame, a field.
    Edge {
        rect: Rect,
        color: Color32,
    },
    /// A line, an icon's stroke.
    Line {
        rect: Rect,
        color: Color32,
    },
    /// The letters of one colour in one row.
    Text {
        text: String,
        ink: Rect,
        color: Color32,
        size: f32,
    },
    /// A picture, or what fades: only its strongest colour is known, to tell
    /// whether it changed.
    Picture(Rect, Color32),
}

#[derive(Clone, Debug)]
struct Item {
    drawn: Drawn,
    clip: Rect,
}

impl Item {
    fn rect(&self) -> Rect {
        match &self.drawn {
            Drawn::Fill { area, .. } => match area {
                Area::Box(rect) => *rect,
                Area::Triangles(all) => Rect::from_points(&all.concat()),
            },
            Drawn::Edge { rect, .. }
            | Drawn::Line { rect, .. }
            | Drawn::Text { ink: rect, .. }
            | Drawn::Picture(rect, _) => *rect,
        }
    }

    fn color(&self) -> Option<Color32> {
        match self.drawn {
            Drawn::Fill { color, .. }
            | Drawn::Edge { color, .. }
            | Drawn::Line { color, .. }
            | Drawn::Text { color, .. } => Some(color),
            Drawn::Picture(..) => None,
        }
    }
}

/// Something that takes a click.
#[derive(Clone, Debug)]
struct Control {
    id: Id,
    rect: Rect,
    /// What of it can be seen and pressed.
    seen: Rect,
    layer: egui::LayerId,
    /// Whether its layer is the topmost one there.
    open: bool,
    role: Role,
    name: String,
    enabled: bool,
}

impl Control {
    fn label(&self) -> String {
        if self.name.is_empty() {
            format!("{:?} without a name", self.role)
        } else {
            self.name.clone()
        }
    }
}

/// What one frame shows.
pub(crate) struct Window {
    screen: Rect,
    items: Vec<Item>,
    controls: Vec<Control>,
    /// Menus, dialogs and other layers over the page.
    layers: Vec<(String, Rect)>,
    /// Boxes whose text may be cut off sideways, as they scroll.
    pub(crate) scrolls: Vec<Rect>,
}

impl Window {
    /// Read the last pass of `ctx`. AccessKit must be on.
    pub(crate) fn read(ctx: &egui::Context, out: &egui::FullOutput) -> Self {
        let screen = ctx.content_rect();
        let mut items = Vec::new();
        for ClippedShape {
            clip_rect, shape, ..
        } in &out.shapes
        {
            read_shape(shape, clip_rect.intersect(screen), &mut items);
        }
        let nodes: HashMap<NodeId, &Node> = out
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| &update.nodes)
            .map(|(id, node)| (*id, node))
            .collect();
        let name = |node: &Node| {
            let own = node.label().filter(|name| !name.is_empty());
            let others = || {
                let words: Vec<&str> = node
                    .labelled_by()
                    .iter()
                    .filter_map(|id| nodes.get(id)?.value())
                    .collect();
                (!words.is_empty()).then(|| words.join(" "))
            };
            own.map(str::to_owned)
                .or_else(others)
                .or_else(|| node.placeholder().map(str::to_owned))
                .or_else(|| {
                    (node.role() == Role::Label)
                        .then(|| node.value().unwrap_or_default().to_owned())
                })
                .unwrap_or_default()
        };
        let mut controls: Vec<Control> = ctx.viewport(|viewport| {
            let widgets = &viewport.prev_pass.widgets;
            widgets
                .layers()
                .flat_map(|(_, widgets)| widgets)
                .filter(|w| w.sense.senses_click() && w.visible)
                .filter(|w| w.interact_rect.intersect(screen).is_positive())
                .filter_map(|w| {
                    let node = nodes.get(&w.id.accesskit_id())?;
                    if structural(node.role(), w.rect) {
                        return None;
                    }
                    Some(Control {
                        id: w.id,
                        rect: w.rect,
                        seen: w.interact_rect.intersect(screen),
                        layer: w.layer_id,
                        open: true,
                        role: node.role(),
                        name: name(node),
                        enabled: w.enabled && !node.is_disabled(),
                    })
                })
                .collect()
        });
        for control in &mut controls {
            control.open = ctx
                .layer_id_at(control.seen.center())
                .is_none_or(|top| top == control.layer);
        }
        let layers = ctx.memory(|memory| {
            let over = |layer: &&egui::LayerId| {
                matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
            };
            memory
                .areas()
                .visible_layer_ids()
                .iter()
                .filter(over)
                .filter_map(|layer| {
                    let first = controls
                        .iter()
                        .find(|c| c.layer == *layer && !c.name.is_empty())?;
                    Some((first.name.clone(), memory.area_rect(layer.id)?))
                })
                .collect()
        });
        Self {
            screen,
            items,
            controls,
            layers,
            scrolls: Vec::new(),
        }
    }

    /// The colour under item `before` at `at`; `None` over a picture.
    fn backdrop(&self, before: usize, at: Pos2) -> Option<Color32> {
        let mut over: Vec<Color32> = Vec::new();
        for item in self.items[..before].iter().rev() {
            if !item.clip.contains(at) {
                continue;
            }
            match &item.drawn {
                Drawn::Fill { area, color } if area.contains(at) => {
                    over.push(*color);
                    if color.is_opaque() {
                        break;
                    }
                }
                Drawn::Picture(rect, _) if rect.contains(at) => return None,
                _ => {}
            }
        }
        Some(
            over.into_iter()
                .rev()
                .fold(Color32::BLACK, |below, color| below.blend(color)),
        )
    }

    /// Whether something opaque was painted at `at` between the two items.
    fn covered(&self, after: usize, before: usize, at: Pos2) -> bool {
        self.items[after + 1..before]
            .iter()
            .any(|item| match &item.drawn {
                Drawn::Fill { area, color } => {
                    color.a() > 200 && item.clip.contains(at) && area.contains(at)
                }
                Drawn::Picture(rect, _) => item.clip.contains(at) && rect.contains(at),
                _ => false,
            })
    }

    /// The least contrast of item `index` with what lies under it.
    fn contrast_of(&self, index: usize) -> Option<f32> {
        let item = &self.items[index];
        let color = item.color()?;
        let seen = item.rect().intersect(item.clip);
        let y = seen.center().y;
        [seen.left() + 0.5, seen.center().x, seen.right() - 0.5]
            .into_iter()
            .filter_map(|x| {
                let below = self.backdrop(index, Pos2::new(x, y))?;
                Some(contrast(below.blend(color), below))
            })
            .min_by(f32::total_cmp)
    }

    /// Everything that can be told from one frame.
    pub(crate) fn problems(&self) -> Vec<Problem> {
        let mut found = Vec::new();
        // What a menu holds outside the window is not even painted.
        for (first, rect) in &self.layers {
            if !self.screen.expand(1.0).contains_rect(*rect) {
                found.push(Problem {
                    kind: Kind::CutOff,
                    what: format!("the layer that starts with \"{first}\""),
                    detail: "runs out of the window".to_owned(),
                    at: *rect,
                });
            }
        }
        self.check_texts(&mut found);
        self.check_overlaps(&mut found);
        self.check_boxes(&mut found);
        self.check_controls(&mut found);
        found
    }

    /// The letters on screen: item, text, ink and size.
    fn texts(&self) -> impl Iterator<Item = (usize, &str, Rect, f32)> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match &item.drawn {
                Drawn::Text {
                    text, ink, size, ..
                } if item.color()?.a() > 0 => Some((index, text.as_str(), *ink, *size)),
                _ => None,
            })
    }

    /// Whether what lies at `at` is still seen once the frame is complete.
    fn seen(&self, index: usize, at: Pos2) -> bool {
        self.items[index].clip.contains(at) && !self.covered(index, self.items.len(), at)
    }

    fn check_texts(&self, found: &mut Vec<Problem>) {
        for (index, text, ink, size) in self.texts() {
            let clip = self.items[index].clip;
            let shown = ink.intersect(clip);
            // In reading mode the page's own scroll area is that large.
            let page = |rect: &Rect| rect.contains_rect(self.screen.shrink(24.0));
            let window =
                clip.contains_rect(self.screen.shrink(1.0)) && !self.scrolls.iter().any(page);
            let outside = window && !self.screen.contains_rect(ink.shrink(1.0));
            if !outside && !(shown.is_positive() && self.seen(index, shown.center())) {
                continue;
            }
            let mut problem = |kind, detail| {
                found.push(Problem {
                    kind,
                    what: text.to_owned(),
                    detail,
                    at: ink,
                });
            };
            // A line scrolled half out of view is cut off above or below;
            // sideways it is lost, unless the box scrolls that way.
            let sideways = ink.left() < clip.left() - 1.5 || ink.right() > clip.right() + 1.5;
            let scrolls = self.scrolls.iter().any(|rect| rect.intersects(shown));
            if outside {
                problem(Kind::CutOff, "runs out of the window".to_owned());
            } else if sideways && !scrolls {
                let lost = (clip.left() - ink.left()).max(ink.right() - clip.right());
                problem(Kind::CutOff, format!("{lost:.0} px cut off at the side"));
            } else if clip.height() < 2.0 * ink.height()
                && clip.bottom() < self.screen.bottom() - 1.0
                && (ink.top() < clip.top() - 1.5 || ink.bottom() > clip.bottom() + 1.5)
            {
                // A box no higher than one line is no pane that scrolls,
                // unless it is the last of one at the window's edge.
                problem(Kind::CutOff, "its row cuts it above or below".to_owned());
            }
            let off = self
                .controls
                .iter()
                .any(|c| !c.enabled && c.seen.contains(shown.center()));
            if off || !shown.is_positive() {
                continue;
            }
            let need = if size >= LARGE_TEXT {
                LARGE_TEXT_CONTRAST
            } else {
                TEXT_CONTRAST
            };
            if let Some(ratio) = self.contrast_of(index).filter(|ratio| *ratio < need) {
                problem(Kind::TextContrast, format!("{ratio:.2}:1, needs {need}:1"));
            }
        }
    }

    fn check_overlaps(&self, found: &mut Vec<Problem>) {
        let texts: Vec<_> = self.texts().collect();
        for (at, &(first, one, a, _)) in texts.iter().enumerate() {
            for &(second, other, b, _) in &texts[at + 1..] {
                let both = a
                    .intersect(b)
                    .intersect(self.items[first].clip)
                    .intersect(self.items[second].clip);
                if both.width() > 2.0
                    && both.height() > 2.0
                    && !self.covered(first, second, both.center())
                    && self.seen(second, both.center())
                {
                    found.push(Problem {
                        kind: Kind::Overlap,
                        what: one.to_owned(),
                        detail: format!("lies under \"{other}\""),
                        at: both,
                    });
                }
            }
        }
    }

    /// Words against the sides of the painted box of their control.
    fn check_boxes(&self, found: &mut Vec<Problem>) {
        for control in self.controls.iter().filter(|c| c.open) {
            let words = matches!(control.role, Role::Label | Role::Link);
            if words
                || matches!(control.role, Role::TextInput | Role::MultilineTextInput)
                || control.rect.height() > 60.0
            {
                continue;
            }
            let painted = self.items.iter().position(|item| {
                let visible = match &item.drawn {
                    Drawn::Fill {
                        area: Area::Box(_),
                        color,
                    } => {
                        let rect = item.rect();
                        let beside = Pos2::new(rect.left() - 2.0, rect.center().y);
                        self.backdrop(self.items.len(), beside) != Some(*color) && color.a() > 0
                    }
                    Drawn::Edge { .. } => true,
                    _ => false,
                };
                visible && near(item.rect(), control.rect, 3.0)
            });
            let Some(painted) = painted else {
                continue;
            };
            let rect = self.items[painted].rect();
            for (index, text, ink, _) in self.texts() {
                if index < painted
                    || text.chars().count() < 3
                    || !rect.contains(ink.center())
                    || !control.seen.contains(ink.center())
                    || !self.seen(index, ink.center())
                {
                    continue;
                }
                let room = (ink.left() - rect.left()).min(rect.right() - ink.right());
                let kind = if room < -1.0 {
                    Kind::SticksOut
                } else if room < SIDE_ROOM - 0.5 {
                    Kind::Tight
                } else {
                    continue;
                };
                found.push(Problem {
                    kind,
                    what: text.to_owned(),
                    detail: format!("{room:.1} px to the side of its button"),
                    at: ink,
                });
            }
        }
    }

    fn check_controls(&self, found: &mut Vec<Problem>) {
        let real: Vec<&Control> = self
            .controls
            .iter()
            .filter(|c| c.enabled && c.open)
            // A sidebar's edge is thin and shows by the two colours it parts.
            .filter(|c| !matches!(c.role, Role::Label | Role::Link | Role::Splitter))
            .filter(|c| c.seen.area() > c.rect.area() * 0.9)
            .collect();
        for control in &real {
            let mut problem = |kind, detail| {
                found.push(Problem {
                    kind,
                    what: control.label(),
                    detail,
                    at: control.rect,
                });
            };
            if control.name.is_empty() {
                problem(Kind::Nameless, "nothing for a screen reader".to_owned());
            }
            let size = control.rect.size();
            if size.min_elem() < TARGET {
                let round =
                    Rect::from_center_size(control.rect.center(), egui::Vec2::splat(TARGET));
                let crowded = real.iter().any(|other| {
                    other.id != control.id
                        && other.layer == control.layer
                        && !other.rect.contains_rect(control.rect)
                        && other.rect.distance_to_pos(round.center()) < TARGET / 2.0 - 0.5
                });
                if crowded {
                    problem(
                        Kind::Small,
                        format!("{:.0} × {:.0}, with a neighbour close by", size.x, size.y),
                    );
                }
            }
            let best = self.recognised_by(control);
            if let Some(best) = best.filter(|best| *best < PART_CONTRAST) {
                problem(
                    Kind::PartContrast,
                    format!("{best:.2}:1, needs {PART_CONTRAST}:1"),
                );
            }
        }
    }

    /// The best contrast among the parts that show a control without words:
    /// an icon's lines, the edge or fill of a field or checkbox. `None` when
    /// words show it, or nothing is painted there.
    fn recognised_by(&self, control: &Control) -> Option<f32> {
        // A document's editor is the page itself.
        if control.role == Role::MultilineTextInput {
            return None;
        }
        let field = control.role == Role::TextInput;
        let zone = control.rect.expand(if field { 8.0 } else { 0.5 });
        if !field
            && self
                .texts()
                .any(|(_, _, ink, _)| control.rect.contains(ink.center()))
        {
            return None;
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(index, item)| {
                let rect = item.rect();
                zone.contains_rect(rect)
                    && self.seen(*index, rect.center())
                    && !matches!(item.drawn, Drawn::Text { .. })
                    && (!field || rect.width() > control.rect.width() - 8.0)
            })
            .filter_map(|(index, item)| {
                let color = item.color()?;
                let below = self.backdrop(index, item.rect().center())?;
                Some(contrast(below.blend(color), below))
            })
            .max_by(f32::total_cmp)
    }

    /// What is painted around `rect`, to tell whether a control changed.
    fn painted_around(&self, rect: Rect) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| rect.expand(5.0).contains_rect(item.rect()))
            .map(|item| match &item.drawn {
                Drawn::Picture(rect, strongest) => format!("{rect:?} {strongest:?}"),
                drawn => format!("{drawn:?}"),
            })
            .collect()
    }

    fn control(&self, id: Id) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }

    /// Where the control or text named `name` is.
    pub(crate) fn find(&self, name: &str) -> Option<Rect> {
        self.controls
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.seen)
    }
}

/// Press Tab through the window: `frame` runs a frame with these events and
/// returns what it shows.
pub(crate) fn keyboard_walk(
    ctx: &egui::Context,
    mut frame: impl FnMut(Vec<egui::Event>) -> Window,
) -> Vec<Problem> {
    const MOST: usize = 150;
    let mut found = Vec::new();
    let mut reached: Vec<Id> = Vec::new();
    let mut before = frame(vec![]);
    for _ in 0..MOST {
        let _ = frame(key(egui::Key::Tab, egui::Modifiers::NONE));
        let mut now = frame(vec![]);
        // An animated highlight has its colours after a moment.
        for _ in 0..12 {
            now = frame(vec![]);
        }
        let Some(id) = ctx.memory(|memory| memory.focused()) else {
            before = now;
            continue;
        };
        if reached.contains(&id) {
            break;
        }
        reached.push(id);
        let Some(control) = now.control(id).cloned() else {
            before = now;
            continue;
        };
        let mut problem = |kind, detail: &str| {
            found.push(Problem {
                kind,
                what: control.label(),
                detail: detail.to_owned(),
                at: control.rect,
            });
        };
        if !control.open {
            problem(Kind::FocusBehind, "has the focus behind another layer");
        // A field shows the focus by its caret, which blinks.
        } else if control.role != Role::TextInput
            && control.role != Role::MultilineTextInput
            && before.painted_around(control.rect) == now.painted_around(control.rect)
        {
            problem(Kind::FocusUnseen, "looks the same with the focus");
        }
        before = now;
    }
    if reached.len() < MOST {
        for control in &before.controls {
            if control.enabled
                && control.open
                && !matches!(control.role, Role::Label)
                && !reached.contains(&control.id)
            {
                found.push(Problem {
                    kind: Kind::Unreachable,
                    what: control.label(),
                    detail: "Tab never gets there".to_owned(),
                    at: control.rect,
                });
            }
        }
    }
    found
}

pub(crate) fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

/// What takes clicks but is no control: a scroll bar (the wheel and the keys
/// scroll too), a whole layer or scrolling box, a table's column line.
fn structural(role: Role, rect: Rect) -> bool {
    match role {
        Role::ScrollBar => true,
        Role::Unknown | Role::GenericContainer | Role::Window => {
            rect.width() > 60.0 || rect.width() < 10.0
        }
        _ => false,
    }
}

fn near(a: Rect, b: Rect, by: f32) -> bool {
    b.expand(by).contains_rect(a) && a.expand(by).contains_rect(b)
}

fn luminance(color: Color32) -> f32 {
    let channel = |value: u8| {
        let v = f32::from(value) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn read_shape(shape: &Shape, clip: Rect, items: &mut Vec<Item>) {
    let mut add = |drawn| items.push(Item { drawn, clip });
    let line = |rect: Rect, color: Color32| Drawn::Line { rect, color };
    match shape {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(all) => {
            for shape in all {
                read_shape(shape, clip, items);
            }
        }
        Shape::Rect(rect) => {
            // A blurred box is a shadow.
            if rect.blur_width > 0.0 {
                return;
            }
            if rect.brush.is_some() {
                add(Drawn::Picture(rect.rect, rect.fill));
            } else if rect.fill.a() > 0 {
                add(Drawn::Fill {
                    area: Area::Box(rect.rect),
                    color: rect.fill,
                });
            }
            if rect.stroke.width > 0.0 && rect.stroke.color.a() > 0 {
                add(Drawn::Edge {
                    rect: rect.rect,
                    color: rect.stroke.color,
                });
            }
        }
        Shape::Circle(circle) => {
            let rect =
                Rect::from_center_size(circle.center, egui::Vec2::splat(circle.radius * 2.0));
            if circle.fill.a() > 0 {
                add(line(rect, circle.fill));
            }
            if circle.stroke.width > 0.0 {
                add(line(rect, circle.stroke.color));
            }
        }
        Shape::LineSegment { points, stroke } if stroke.width > 0.0 => {
            add(line(Rect::from_points(points), stroke.color));
        }
        Shape::Path(path) => {
            let rect = Rect::from_points(&path.points);
            if path.fill.a() > 0 && path.points.len() > 2 {
                let first = path.points[0];
                let fan = path.points[1..].windows(2).map(|p| [first, p[0], p[1]]);
                add(Drawn::Fill {
                    area: Area::Triangles(fan.collect()),
                    color: path.fill,
                });
            }
            match path.stroke.color {
                egui::epaint::ColorMode::Solid(color) if path.stroke.width > 0.0 => {
                    add(line(rect, color));
                }
                _ => {}
            }
        }
        Shape::Mesh(mesh) => read_mesh(mesh, &mut add),
        Shape::Text(text) => read_text(text, &mut add),
        _ => {}
    }
}

fn read_mesh(mesh: &Mesh, add: &mut impl FnMut(Drawn)) {
    let Some(first) = mesh.vertices.first() else {
        return;
    };
    let plain = mesh.texture_id == egui::TextureId::default()
        && mesh.vertices.iter().all(|v| v.color == first.color);
    if plain {
        add(Drawn::Fill {
            area: Area::Triangles(triangles(mesh, mesh.indices.len(), egui::Vec2::ZERO)),
            color: first.color,
        });
    } else {
        let colors = mesh.vertices.iter().map(|vertex| vertex.color);
        let strongest = colors.max_by_key(|color| color.a()).unwrap_or_default();
        add(Drawn::Picture(mesh.calc_bounds(), strongest));
    }
}

fn triangles(mesh: &Mesh, indices: usize, by: egui::Vec2) -> Vec<[Pos2; 3]> {
    mesh.indices[..indices]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos + by))
        .collect()
}

fn read_text(shape: &TextShape, add: &mut impl FnMut(Drawn)) {
    let color_of = |color: Color32| {
        let color = if color == Color32::PLACEHOLDER {
            shape.fallback_color
        } else {
            color
        };
        color.gamma_multiply(shape.opacity_factor)
    };
    for row in &shape.galley.rows {
        let by = shape.pos.to_vec2() + row.pos.to_vec2();
        let visuals = &row.visuals;
        let mesh = &visuals.mesh;
        // The chips behind inline code and the selection, one colour each.
        let mut chips: Vec<(Color32, Vec<[Pos2; 3]>)> = Vec::new();
        for (triangle, corners) in triangles(mesh, visuals.glyph_index_start, by)
            .into_iter()
            .zip(mesh.indices.as_chunks::<3>().0)
        {
            // Feathering fades to transparent: the full corners count.
            let color = corners
                .iter()
                .map(|i| mesh.vertices[*i as usize].color)
                .max_by_key(|color| color.a())
                .unwrap_or_default();
            match chips.last_mut() {
                Some((same, all)) if *same == color => all.push(triangle),
                _ => chips.push((color, vec![triangle])),
            }
        }
        for (color, all) in chips {
            add(Drawn::Fill {
                area: Area::Triangles(all),
                color: color_of(color),
            });
        }
        let mut letters = mesh.vertices[visuals.glyph_vertex_range.clone()]
            .as_chunks::<4>()
            .0
            .iter();
        let mut run: Option<(String, Rect, Color32, f32)> = None;
        let mut spaces = String::new();
        for glyph in &row.glyphs {
            if glyph.uv_rect.is_nothing() {
                spaces.push(glyph.chr);
                continue;
            }
            let Some(corners) = letters.next() else {
                break;
            };
            let ink = Rect::from_points(&[corners[0].pos, corners[3].pos]).translate(by);
            if glyph.is_color {
                continue;
            }
            let color = color_of(shape.override_text_color.unwrap_or(corners[0].color));
            match &mut run {
                Some((text, all, same, _)) if *same == color => {
                    text.push_str(&spaces);
                    text.push(glyph.chr);
                    *all = all.union(ink);
                }
                _ => {
                    if let Some((text, ink, color, size)) = run.take() {
                        add(Drawn::Text {
                            text,
                            ink,
                            color,
                            size,
                        });
                    }
                    run = Some((glyph.chr.to_string(), ink, color, glyph.font_height));
                }
            }
            spaces.clear();
        }
        if let Some((text, ink, color, size)) = run {
            add(Drawn::Text {
                text,
                ink,
                color,
                size,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the check finds in a small window drawn by `draw`.
    fn found(walk: bool, mut draw: impl FnMut(&mut egui::Ui)) -> Vec<Kind> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| draw(ui));
            });
            out.textures_delta.clear();
            Window::read(&ctx, &out)
        };
        let mut window = frame(vec![]);
        for _ in 0..3 {
            window = frame(vec![]);
        }
        let mut problems = window.problems();
        if walk {
            problems.extend(keyboard_walk(&ctx, frame));
        }
        println!("{problems:#?}");
        problems.into_iter().map(|p| p.kind).collect()
    }

    fn page(ui: &mut egui::Ui) {
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        ui.spacing_mut().button_padding = egui::vec2(8.0, 5.0);
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        ui.spacing_mut().interact_size.y = 26.0;
    }

    #[test]
    fn a_sound_window_has_no_findings() {
        let kinds = found(true, |ui| {
            page(ui);
            ui.label("Words on the page");
            let _ = ui.button("Open the file");
            let _ = ui.button("Close it again");
        });
        assert_eq!(kinds, []);
    }

    #[test]
    fn every_planted_fault_is_found() {
        let faint = Color32::from_gray(70);
        let find = |walk, kind, draw: &mut dyn FnMut(&mut egui::Ui)| {
            let kinds = found(walk, |ui| {
                page(ui);
                draw(ui);
            });
            assert!(kinds.contains(&kind), "{kind:?}: {kinds:?}");
        };
        find(false, Kind::TextContrast, &mut |ui| {
            ui.visuals_mut().override_text_color = None;
            ui.colored_label(faint, "Hard to read");
        });
        find(false, Kind::CutOff, &mut |ui| {
            ui.set_clip_rect(Rect::from_min_size(ui.cursor().min, egui::vec2(60.0, 40.0)));
            ui.add(egui::Label::new("a_very_long_name_in_one_piece").extend());
        });
        find(false, Kind::CutOff, &mut |ui| {
            let at = Pos2::new(350.0, 100.0);
            ui.painter().text(
                at,
                egui::Align2::LEFT_TOP,
                "past the edge",
                egui::FontId::default(),
                Color32::WHITE,
            );
        });
        find(false, Kind::CutOff, &mut |ui| {
            egui::Area::new(Id::unique("tall"))
                .fixed_pos(Pos2::new(20.0, 200.0))
                .order(egui::Order::Foreground)
                .constrain(false)
                .show(ui.ctx(), |ui| {
                    for row in 0..12 {
                        let _ = ui.button(format!("Row {row}"));
                    }
                });
        });
        find(false, Kind::CutOff, &mut |ui| {
            let row = Rect::from_min_size(ui.cursor().min, egui::vec2(200.0, 12.0));
            ui.set_clip_rect(row);
            ui.label("Many happy pages");
        });
        find(false, Kind::Overlap, &mut |ui| {
            for x in [100.0, 110.0] {
                let at = Pos2::new(x, 100.0);
                let font = egui::FontId::default();
                ui.painter()
                    .text(at, egui::Align2::LEFT_TOP, "Twice", font, Color32::WHITE);
            }
        });
        find(false, Kind::Tight, &mut |ui| {
            ui.spacing_mut().button_padding.x = 1.0;
            let _ = ui.button("Crowded");
        });
        find(false, Kind::SticksOut, &mut |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(40.0, 24.0), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Longer than it")
            });
            ui.painter().rect_filled(rect, 4.0, Color32::from_gray(60));
            let font = egui::FontId::default();
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter().text(
                rect.center(),
                middle,
                "Longer than it",
                font,
                Color32::WHITE,
            );
        });
        find(false, Kind::Small, &mut |ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.horizontal(|ui| {
                for name in ["one", "two"] {
                    let (_, response) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::click());
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                }
            });
        });
        find(false, Kind::Nameless, &mut |ui| {
            ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
        });
        let mut icon = |ui: &mut egui::Ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Icon"));
            let stroke = egui::Stroke::new(1.5, Color32::from_gray(60));
            ui.painter()
                .line_segment([rect.left_top(), rect.right_bottom()], stroke);
        };
        find(false, Kind::PartContrast, &mut icon);
        find(true, Kind::FocusUnseen, &mut icon);
        find(true, Kind::Unreachable, &mut |ui| {
            let sense = egui::Sense::CLICK;
            let (_, response) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), sense);
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mouse only"));
            let _ = ui.button("Fine");
        });
        find(true, Kind::FocusBehind, &mut |ui| {
            let _ = ui.button("Under the dialog");
            egui::Area::new(Id::unique("over"))
                .fixed_pos(Pos2::ZERO)
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    ui.allocate_exact_size(egui::vec2(300.0, 200.0), egui::Sense::hover());
                });
        });
    }
}
