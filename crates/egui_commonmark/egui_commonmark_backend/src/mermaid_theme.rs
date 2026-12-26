//! Mermaid diagrams in the colours of the page (md-viewer devlogs 250, 257).
//!
//! merman writes mermaid's default theme into the SVG: purple and yellow
//! whatever the page looks like, white text on fills that a dark page turns
//! dark, and for git graphs and kanban boards no colours at all, which draws
//! black boxes. Parts of one kind get the accent's hue; parts that are told
//! apart by colour get [`SERIES`]. Everything is written for the light
//! rendering, which [`mermaid_dark_pixel`] turns dark.

use crate::misc::mermaid_dark_pixel;
use egui::{ecolor::Hsva, Color32};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Colours for things told apart, on a light and a dark page. Neighbours in
/// this order (and the last and the first) stay apart for colour-blind
/// readers, so it is turned to start near the accent but never reordered.
const SERIES: [(Color32, Color32); 8] = [
    (rgb(0x257DE0), rgb(0x338CED)),
    (rgb(0xF47230), rgb(0xE76624)),
    (rgb(0x00B894), rgb(0x00A888)),
    (rgb(0xF2A600), rgb(0xD28E05)),
    (rgb(0xEE7FAC), rgb(0xE24D8B)),
    (rgb(0x008A17), rgb(0x0AAC23)),
    (rgb(0x6A4CE2), rgb(0x9887EF)),
    (rgb(0xEC4647), rgb(0xEB6263)),
];

/// The red of [`SERIES`], for what is critical.
const RED: usize = 7;

/// Mermaid's colours of numbered parts, each with its number.
const SCALES: [(&str, usize); 45] = [
    // Sections of tree maps.
    ("hsl(240, 100%, 76.2745098039%)", 0),
    ("hsl(60, 100%, 73.5294117647%)", 1),
    ("hsl(80, 100%, 76.2745098039%)", 2),
    ("hsl(270, 100%, 76.2745098039%)", 3),
    ("hsl(300, 100%, 76.2745098039%)", 4),
    ("hsl(330, 100%, 76.2745098039%)", 5),
    ("hsl(0, 100%, 76.2745098039%)", 6),
    ("hsl(30, 100%, 76.2745098039%)", 7),
    ("hsl(240, 100%, 61.2745098039%)", 0),
    ("hsl(60, 100%, 48.5294117647%)", 1),
    ("hsl(80, 100%, 61.2745098039%)", 2),
    ("hsl(270, 100%, 61.2745098039%)", 3),
    ("hsl(300, 100%, 61.2745098039%)", 4),
    ("hsl(330, 100%, 61.2745098039%)", 5),
    ("hsl(0, 100%, 61.2745098039%)", 6),
    ("hsl(30, 100%, 61.2745098039%)", 7),
    // Bars and lines.
    ("#ECECFF", 0),
    ("#8493A6", 1),
    ("#FFC3A0", 2),
    ("#DCDDE1", 3),
    ("#B8E994", 4),
    ("#D1A36F", 5),
    ("#C3CDE6", 6),
    ("#FFB6C1", 7),
    ("#496078", 0),
    ("#F8F3E3", 1),
    // Flows.
    ("#4e79a7", 0),
    ("#f28e2c", 1),
    ("#e15759", 2),
    ("#76b7b2", 3),
    ("#59a14f", 4),
    ("#edc949", 5),
    ("#af7aa1", 6),
    ("#ff9da7", 7),
    ("#9c755f", 0),
    ("#bab0ab", 1),
    // People of a journey.
    ("#8FBC8F", 0),
    ("#7CFC00", 1),
    ("#00FFFF", 2),
    ("#20B2AA", 3),
    ("#B0E0E6", 4),
    ("#FFFFE0", 5),
    // Points of a quadrant chart; merman fails to compute their colour.
    ("hsl(240, 100%, NaN%)", 0),
    ("hsl(60, 100%, NaN%)", 0),
    ("hsl(240, 100%, -Infinity%)", 0),
];

/// The page a diagram is drawn on.
pub(crate) struct DiagramTheme {
    pub accent: Color32,
    pub background: [u8; 3],
    pub dark: bool,
}

/// `amount` of `color` over `under`.
fn mix(under: [u8; 3], color: Color32, amount: f32) -> Color32 {
    let over = [color.r(), color.g(), color.b()];
    let [r, g, b] = [0, 1, 2]
        .map(|i| (f32::from(under[i]) * (1.0 - amount) + f32::from(over[i]) * amount) as u8);
    Color32::from_rgb(r, g, b)
}

/// The colour that [`mermaid_dark_pixel`] turns into `color`.
fn before_dark(color: Color32, background: [u8; 3]) -> Color32 {
    let lifted = [color.r(), color.g(), color.b()];
    let [r, g, b] = [0, 1, 2].map(|i| {
        let (c, bg) = (f32::from(lifted[i]), f32::from(background[i]));
        (255.0 * ((c - bg) / (255.0 - bg).max(1.0)).clamp(0.0, 1.0)).round() as u8
    });
    // Turning the lightness round twice gives the colour back.
    let [r, g, b] = mermaid_dark_pixel([r, g, b], [0; 3]);
    Color32::from_rgb(r, g, b)
}

fn hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

fn luminance(color: Color32) -> f32 {
    let linear = egui::Rgba::from(color);
    0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
}

impl DiagramTheme {
    /// `color` as it has to stand in the SVG to be seen as itself.
    fn own(&self, color: Color32) -> String {
        hex(if self.dark {
            before_dark(color, self.background)
        } else {
            color
        })
    }

    /// The `index`th colour of parts told apart.
    fn series(&self, index: usize) -> Color32 {
        let hue = Hsva::from(self.accent).h;
        let apart = |color: Color32| {
            let apart = (Hsva::from(color).h - hue).abs();
            apart.min(1.0 - apart)
        };
        // An accent without a hue starts with the first.
        let first = if Hsva::from(self.accent).s < 0.08 {
            0
        } else {
            (0..SERIES.len())
                .min_by(|&a, &b| apart(SERIES[a].0).total_cmp(&apart(SERIES[b].0)))
                .unwrap_or(0)
        };
        self.of((first + index) % SERIES.len())
    }

    fn of(&self, slot: usize) -> Color32 {
        let (light, dark) = SERIES[slot];
        if self.dark {
            dark
        } else {
            light
        }
    }

    /// `amount` of `color` on the page: the fill of a box that holds text.
    fn tint(&self, color: Color32, amount: f32) -> String {
        self.own(mix(self.background, color, amount))
    }

    /// Black or white, whichever reads better on `fill`.
    fn ink_on(&self, fill: Color32) -> String {
        let light = luminance(fill);
        let white = 1.05 / (light + 0.05) > (light + 0.05) / 0.05;
        self.own(if white {
            Color32::WHITE
        } else {
            Color32::BLACK
        })
    }

    /// `svg`, merman's drawing of `source`, in these colours. Colours the
    /// `source` names itself stay.
    pub fn apply(&self, svg: &str, source: &str) -> String {
        let source = source.to_ascii_lowercase();
        let kind = attribute(svg, "aria-roledescription").unwrap_or_default();
        let mut svg = labels_as_html(svg);
        match kind.as_str() {
            "class" => svg = relation_ends(&svg),
            // `<<name>>` loses its end where the label is drawn as text.
            "requirement" => {
                for name in STEREOTYPES {
                    let cut = format!("&lt;&lt;{name}<");
                    svg = svg.replace(&cut, &format!("&lt;&lt;{name}&gt;&gt;<"));
                }
            }
            _ => {}
        }
        // merman gives these the same colours, or none, with a theme too.
        let fixed = ["pie", "gitGraph", "kanban", "block", "class"].contains(&kind.as_str());
        let own_theme = source.contains("themevariables") && !fixed;
        if !own_theme {
            if kind == "pie" {
                svg = self.pie(&svg);
            }
            // The same pale purple fills boxes elsewhere.
            let numbered = ["xychart", "treemap", "sankey", "journey", "quadrantChart"];
            if numbered.contains(&kind.as_str()) {
                for (own, index) in SCALES {
                    if own.eq_ignore_ascii_case("#ECECFF") && kind != "xychart" {
                        continue;
                    }
                    let color = self.own(self.series(index));
                    svg = replace(&svg, &source, own, &color);
                }
            }
            if kind == "treemap" || kind == "mindmap" {
                // White on some of mermaid's fills, which are pale now.
                let ink = self.own(self.ink());
                for (before, white) in [
                    ("fill:", "#ffffff"),
                    ("fill: ", "#ffffff"),
                    ("fill: ", "rgb(255, 255, 255)"),
                    ("fill=\"", "#ffffff"),
                ] {
                    let own = format!("{before}{white}");
                    svg = replace(&svg, &source, &own, &format!("{before}{ink}"));
                }
            }
            if kind == "gantt" {
                svg = svg.replace("rgba(102, 102, 255, 0.49)", &self.own(self.series(0)));
            }
        }
        svg = self.accented(&svg, &source);
        if let Some(end) = svg.find("</style>") {
            let id = attribute(&svg, "id").unwrap_or_default();
            // A browser's letters are wider than the boxes merman measured.
            // Some kinds leave out the rules for the HTML of their labels.
            let mut rules = format!(
                "#{id} foreignObject{{overflow:visible;}}#{id} p{{margin:0;}}\
                 #{id} foreignObject div{{font-family:\"trebuchet ms\",verdana,arial,sans-serif;}}"
            );
            if !own_theme {
                rules.push_str(&self.rules(&kind, &id));
            }
            svg.insert_str(end, &rules);
        }
        svg
    }

    fn ink(&self) -> Color32 {
        if self.dark {
            Color32::from_gray(225)
        } else {
            Color32::from_gray(45)
        }
    }

    /// Mermaid's purple and yellow in the hue of the accent.
    fn accented(&self, svg: &str, source: &str) -> String {
        let hue = Hsva::from(self.accent);
        // `amount` of the hue in white, or for a line a dark shade of it.
        let shade = |saturation: f32, value: f32| {
            hex(Color32::from(Hsva::new(hue.h, saturation, value, 1.0)))
        };
        let strength = hue.s.min(0.8);
        let edge = shade(strength * 0.45, 0.52);
        let line = shade(strength * 0.3, 0.72);
        let faint = shade(strength * 0.04, 0.985);
        let white = || "#ffffff".to_owned();
        let replaced = [
            // Boxes and their edges.
            ("#ECECFF", shade(strength * 0.08, 0.97)),
            ("#9370DB", edge),
            (
                "hsl(259.6261682243, 59.7765363128%, 87.9019607843%)",
                line.clone(),
            ),
            ("hsl(240, 60%, 86.2745098039%)", line.clone()),
            ("rgb(199, 199, 241)", line),
            // Groups, notes and active parts, and their edges.
            ("#ffffde", faint.clone()),
            ("#fff5ad", shade(strength * 0.18, 0.95)),
            ("#EDF2AE", shade(strength * 0.18, 0.95)),
            ("#aaaa33", shade(strength * 0.35, 0.72)),
            // Every other row, and the quarters of a quadrant chart.
            ("hsl(240, 100%, 97.2745098039%)", faint.clone()),
            ("#f1f1ff", faint.clone()),
            ("#f6f6ff", faint.clone()),
            ("#fbfbff", faint),
            // Behind a line's label.
            ("hsl(80, 100%, 96.2745098039%)", white()),
            ("rgba(248.6666666666, 255, 235.9999999999, 0.5)", white()),
            ("rgba(232,232,232,0.8)", white()),
            ("rgba(232,232,232, 0.8)", white()),
            ("rgba(232, 232, 232, 0.8)", white()),
            ("rgba(232, 232, 232, 0.5)", white()),
        ];
        let mut svg = svg.to_owned();
        for (own, themed) in replaced {
            svg = replace(&svg, source, own, &themed);
        }
        svg
    }

    /// Slices in the colours told apart, each percentage readable on its own.
    fn pie(&self, svg: &str) -> String {
        const SLICE: &str = "class=\"pieCircle\"";
        const LABEL: &str = "class=\"slice\" style=\"";
        let fills: Vec<String> = svg
            .match_indices(SLICE)
            .filter_map(|(at, _)| {
                let tag = &svg[svg[..at].rfind('<')?..at];
                attribute(tag, "fill")
            })
            .collect();
        // The same colour is the same entry of the legend.
        let mut kinds: Vec<&String> = Vec::new();
        for fill in &fills {
            if !kinds.contains(&fill) {
                kinds.push(fill);
            }
        }
        let color = |fill: &String| {
            let index = kinds.iter().position(|kind| *kind == fill).unwrap_or(0);
            self.series(index)
        };
        let mut parts = svg.split(LABEL);
        let mut out = parts.next().unwrap_or_default().to_owned();
        let all = svg.matches(LABEL).count() == fills.len();
        for (index, part) in parts.enumerate() {
            out.push_str(LABEL);
            if let Some(fill) = fills.get(index).filter(|_| all) {
                out.push_str(&format!("fill: {}; ", self.ink_on(color(fill))));
            }
            out.push_str(part);
        }
        for kind in &kinds {
            let color = self.own(color(kind));
            out = out.replace(kind.as_str(), &color);
            // The legend has some of them in numbers.
            let numbers = match kind.as_str() {
                "#ECECFF" => "rgb(236, 236, 255)",
                "#ffffde" => "rgb(255, 255, 222)",
                "hsl(80, 100%, 56.2745098039%)" => "rgb(181, 255, 32)",
                "hsl(240, 100%, 86.2745098039%)" => "rgb(185, 185, 255)",
                _ => continue,
            };
            out = out.replace(numbers, &color);
        }
        out
    }

    /// The rules mermaid's own colours are replaced with, or that merman
    /// leaves out, for this kind of diagram.
    fn rules(&self, kind: &str, id: &str) -> String {
        let mut css = String::new();
        let mut rule = |selectors: &str, style: String| {
            let selectors: Vec<_> = selectors
                .split(',')
                .map(|selector| format!("#{id} {selector}"))
                .collect();
            css.push_str(&format!("{}{{{style}}}", selectors.join(",")));
        };
        let ink = self.own(self.ink());
        let page = self.own(mix(self.background, Color32::BLACK, 0.0));
        match kind {
            "gitGraph" => {
                for i in 0..SERIES.len() {
                    let color = self.series(i);
                    let line = self.own(color);
                    let fill = self.tint(color, 0.22);
                    rule(&format!(".arrow{i}"), format!("stroke:{line};"));
                    rule(
                        &format!(".commit{i},.commit-highlight{i}"),
                        format!("fill:{line};stroke:{line};"),
                    );
                    rule(&format!(".label{i}"), format!("fill:{fill};stroke:{line};"));
                }
                rule(".arrow", "stroke-width:4;".to_owned());
                rule(
                    ".commit-merge,.commit-highlight-inner",
                    format!("fill:{page};stroke:{page};"),
                );
                rule(
                    ".commit-reverse",
                    format!("fill:none;stroke:{page};stroke-width:3;"),
                );
                rule(".commit-label-bkg", format!("fill:{page};opacity:0.8;"));
                rule(".commit-label", format!("fill:{ink};"));
                let color = self.series(0);
                let (fill, line) = (self.tint(color, 0.22), self.own(color));
                rule(".tag-label-bkg", format!("fill:{fill};stroke:{line};"));
                rule(".tag-hole", format!("fill:{ink};"));
                rule(".tag-label", format!("fill:{ink};font-size:10px;"));
            }
            "timeline" | "mindmap" => {
                // Numbered from -1; a mind map's is its middle.
                for section in -1..11 {
                    let color = self.series((section + 1) as usize);
                    let (fill, line) = (self.tint(color, 0.22), self.own(color));
                    rule(
                        &format!(
                            ".section-{section} rect,.section-{section} path,\
                             .section-{section} circle,.section-{section} polygon"
                        ),
                        format!("fill:{fill};"),
                    );
                    rule(&format!(".section-{section} span"), format!("color:{ink};"));
                    rule(&format!(".section-{section} text"), format!("fill:{ink};"));
                    rule(
                        &format!(".section-{section} line"),
                        format!("stroke:{line};"),
                    );
                    rule(
                        &format!(".section-edge-{section}"),
                        format!("stroke:{line};"),
                    );
                }
                let color = self.series(0);
                let fill = self.tint(color, 0.4);
                rule(
                    ".section-root rect,.section-root path,.section-root circle,\
                     .section-root polygon",
                    format!("fill:{fill};"),
                );
                rule(".section-root text", format!("fill:{ink};"));
                rule(".section-root span", format!("color:{ink};"));
                for depth in -1..11 {
                    let width = [5, 4, 3, 2][(depth + 1).min(3) as usize];
                    rule(
                        &format!(".edge-depth-{depth}"),
                        format!("stroke-width:{width};"),
                    );
                }
            }
            "block" => {
                // merman measures nothing here: a label starts at the middle.
                rule(
                    ".label foreignObject div",
                    "transform:translate(-50%,-50%);".to_owned(),
                );
                let color = self.series(0);
                let (fill, line) = (self.tint(color, 0.12), self.tint(color, 0.45));
                let shapes: Vec<_> = ["rect", "circle", "ellipse", "polygon", "path"]
                    .iter()
                    .map(|shape| format!(".node {shape}"))
                    .collect();
                rule(&shapes.join(","), format!("fill:{fill};stroke:{line};"));
                rule(".label rect", "fill:none;stroke:none;".to_owned());
                rule(
                    ".edgePath path,.flowchart-link,.edgePaths path",
                    format!("fill:none;stroke:{ink};"),
                );
                rule(".arrowMarkerPath", format!("fill:{ink};stroke:{ink};"));
            }
            "class" => {
                rule(
                    ".relation",
                    format!("fill:none;stroke:{ink};stroke-width:1;"),
                );
                rule(
                    ".dashed-line,.edge-pattern-dashed",
                    "stroke-dasharray:3;".to_owned(),
                );
                rule(".edge-pattern-dotted", "stroke-dasharray:2;".to_owned());
                // Hollow where the kind of relation is.
                for (marker, fill) in [
                    ("extension", &page),
                    ("aggregation", &page),
                    ("lollipop", &page),
                    ("composition", &ink),
                    ("dependency", &ink),
                ] {
                    rule(
                        &format!(".{marker},.{marker} path,.{marker} circle"),
                        format!("fill:{fill};stroke:{ink};stroke-width:1;stroke-dasharray:0;"),
                    );
                }
            }
            "kanban" => {
                let color = self.series(0);
                let (fill, line) = (self.tint(color, 0.12), self.tint(color, 0.45));
                rule(".cluster rect", format!("fill:{fill};stroke:{line};"));
                rule(".node rect", format!("fill:{page};stroke:{line};"));
            }
            "pie" => {
                rule(
                    ".pieCircle",
                    format!("opacity:1;stroke:{page};stroke-width:2px;"),
                );
                rule(".pieOuterCircle", "stroke:none;".to_owned());
            }
            "radar" => {
                for i in 0..12 {
                    let line = self.own(self.series(i));
                    rule(
                        &format!(".radarCurve-{i},.radarLegendBox-{i}"),
                        format!("fill:{line};fill-opacity:0.2;stroke:{line};stroke-width:2;"),
                    );
                }
            }
            "gantt" => {
                let boxes = |class: &str| {
                    let all: Vec<_> = (0..4).map(|i| format!(".{class}{i}")).collect();
                    all.join(",")
                };
                let color = self.series(0);
                let line = self.own(color);
                let red = self.of(RED);
                let style = |amount: f32| {
                    let fill = self.tint(color, amount);
                    format!("fill:{fill};stroke:{line};")
                };
                rule(".section0,.section2", format!("fill:{line};opacity:0.08;"));
                rule(&boxes("task"), style(0.22));
                rule(&boxes("active"), style(0.4));
                let done = self.own(mix(self.background, self.ink(), 0.12));
                let edge = self.own(mix(self.background, self.ink(), 0.4));
                rule(&boxes("done"), format!("fill:{done};stroke:{edge};"));
                let (fill, edge) = (self.tint(red, 0.22), self.own(red));
                for class in ["crit", "activeCrit", "doneCrit"] {
                    rule(&boxes(class), format!("fill:{fill};stroke:{edge};"));
                }
                for class in [
                    "taskText",
                    "activeText",
                    "doneText",
                    "critText",
                    "activeCritText",
                    "doneCritText",
                ] {
                    rule(&boxes(class), format!("fill:{ink}!important;"));
                }
            }
            _ => {}
        }
        css
    }
}

/// `svg` with the colour `own` as `themed`, unless the `source` (in lower
/// case) names it.
fn replace(svg: &str, source: &str, own: &str, themed: &str) -> String {
    let lower = own.to_ascii_lowercase();
    if source.contains(&lower) {
        return svg.to_owned();
    }
    let mut svg = svg.replace(own, themed);
    for other in [lower, own.to_ascii_uppercase()] {
        if other != own {
            svg = svg.replace(&other, themed);
        }
    }
    svg
}

/// The kinds of requirements, elements and relations.
const STEREOTYPES: [&str; 14] = [
    "Element",
    "Requirement",
    "Functional Requirement",
    "Interface Requirement",
    "Performance Requirement",
    "Physical Requirement",
    "Design Constraint",
    "contains",
    "copies",
    "derives",
    "satisfies",
    "verifies",
    "refines",
    "traces",
];

/// merman leaves out the namespace of some labels, without which a browser
/// does not draw them.
fn labels_as_html(svg: &str) -> String {
    let mut parts = svg.split("<foreignObject");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str("<foreignObject");
        let label = part.find("<div").map(|at| at + "<div".len());
        let own = label.and_then(|at| Some(&part[at..at + part[at..].find('>')?]));
        match (label, own) {
            (Some(at), Some(own)) if !own.contains("xmlns=") => {
                out.push_str(&part[..at]);
                out.push_str(" xmlns=\"http://www.w3.org/1999/xhtml\"");
                out.push_str(&part[at..]);
            }
            _ => out.push_str(part),
        }
    }
    out
}

/// The arrowheads of a class diagram with their tips at the ends of their
/// lines. Mermaid cuts the lines short for them, merman does not, and the
/// boxes covered the heads.
fn relation_ends(svg: &str) -> String {
    let mut svg = svg.to_owned();
    for kind in ["extension", "aggregation", "composition", "dependency"] {
        for (end, tip) in [("Start", "1"), ("End", "18")] {
            let Some(at) = svg.find(&format!("-{kind}{end}\" class=\"marker")) else {
                continue;
            };
            let Some(from) = svg[at..].find("refX=\"").map(|found| at + found + 6) else {
                continue;
            };
            if let Some(length) = svg[from..].find('"') {
                svg.replace_range(from..from + length, tip);
            }
        }
    }
    svg
}

/// The value of the first `name="…"` in `text`.
fn attribute(text: &str, name: &str) -> Option<String> {
    let from = text.find(&format!(" {name}=\""))? + name.len() + 3;
    let length = text[from..].find('"')?;
    Some(text[from..from + length].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [u8; 3] = [26, 26, 29];

    fn theme(dark: bool) -> DiagramTheme {
        DiagramTheme {
            accent: rgb(0x8FB3FF),
            background: if dark { PAGE } else { [255; 3] },
            dark,
        }
    }

    fn drawn(source: &str, dark: bool) -> String {
        let svg = merman::render::HeadlessRenderer::new()
            .render_svg_readable_sync(source)
            .unwrap()
            .unwrap();
        let svg = crate::misc::fix_double_escaped_xml_entities(&svg);
        theme(dark).apply(&svg, source)
    }

    #[test]
    fn a_colour_is_seen_as_itself_on_a_dark_page() {
        for (_, color) in SERIES {
            let own = before_dark(color, PAGE);
            let seen = mermaid_dark_pixel([own.r(), own.g(), own.b()], PAGE);
            let wanted = [color.r(), color.g(), color.b()];
            for ((seen, wanted), page) in seen.into_iter().zip(wanted).zip(PAGE) {
                // Nothing gets darker than the page.
                let wanted = wanted.max(page);
                assert!(seen.abs_diff(wanted) <= 2, "{color:?} is seen as {seen:?}");
            }
        }
    }

    #[test]
    fn the_series_starts_near_the_accent() {
        let first = |accent| {
            let theme = DiagramTheme {
                accent,
                ..theme(false)
            };
            theme.series(0)
        };
        assert_eq!(first(rgb(0x1D4FBF)), SERIES[0].0);
        assert_eq!(first(rgb(0x00B090)), SERIES[2].0);
        assert_eq!(first(Color32::GRAY), SERIES[0].0);
    }

    #[test]
    fn branches_and_boards_have_colours() {
        let git = drawn("gitGraph\n    commit\n    branch other\n    commit\n", true);
        let line = theme(true).own(theme(true).series(1));
        assert!(git.contains(&format!(".arrow1{{stroke:{line};}}")));
        let board = drawn("kanban\n  Todo\n    [Write]\n", false);
        assert!(board.contains(".cluster rect{fill:#"));
    }

    #[test]
    fn relations_and_blocks_are_drawn() {
        let classes = drawn("classDiagram\n    Animal <|-- Duck\n", false);
        assert!(classes.contains(".relation{fill:none;stroke:#"));
        let start = classes.find("-extensionStart\"").unwrap();
        assert_eq!(
            attribute(&classes[start..], "refX").as_deref(),
            Some("1"),
            "the tip is at the end of the line"
        );
        let blocks = drawn("block-beta\n  a[\"One\"]\n", false);
        assert!(blocks.contains(".node rect"));
        let source = "requirementDiagram\n    element app {\n    type: program\n    }\n";
        assert!(drawn(source, false).contains("&lt;&lt;Element&gt;&gt;"));
        let html = "<foreignObject width=\"1\"><div class=\"a\">x</div></foreignObject>";
        assert!(labels_as_html(html).contains("<div xmlns="));
    }

    #[test]
    fn each_slice_has_its_own_colour_and_the_legend_the_same() {
        let slices: String = (0..5).map(|i| format!("    \"S{i}\" : 20\n")).collect();
        let pie = drawn(&format!("pie\n{slices}"), false);
        for i in 0..5 {
            let color = theme(false).own(theme(false).series(i));
            assert!(pie.matches(&color).count() >= 2, "{i}: {color}");
        }
        assert!(!pie.contains("rgb(236, 236, 255)"));
        // A diagram with a theme of its own keeps it.
        let map = "%%{init: {'themeVariables': {'cScale0': '#112233'}}}%%\nmindmap\n  a\n    b\n";
        assert!(!drawn(map, false).contains(&theme(false).own(theme(false).series(1))));
    }
}
