//! md-viewer's colours and widget shapes (devlog 237).
//!
//! Three neutral layers: the page (`Visuals::panel_fill`, which the renderer
//! also uses as the page background), the lighter of the two in light and in
//! dark, so it stands out from the bars and panels around it (`side_fill`,
//! devlog 250), and menus and dialogs (`Visuals::window_fill`). The accent is kept for links,
//! selected text and the selected row's marker.

use eframe::egui::{self, Color32, CornerRadius, Stroke};
use serde::{Deserialize, Serialize};

/// The colours and heading face md-viewer is drawn in, in light and in dark
/// (View → Theme, devlog 238).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Look {
    /// Cool greys and teal, bold headings.
    #[default]
    Slate,
    /// Warm greys and blue, serif headings.
    Paper,
    /// Green-tinted panels, plain headings.
    Forest,
    /// A white sheet in a warm frame, set in a book face (devlog 251).
    Folio,
}

impl Look {
    pub(crate) const ALL: [Look; 4] = [Look::Slate, Look::Paper, Look::Forest, Look::Folio];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Look::Slate => "Slate",
            Look::Paper => "Paper",
            Look::Forest => "Forest",
            Look::Folio => "Folio",
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Look::Slate => "Cool greys and teal, bold headings",
            Look::Paper => "Warm greys and blue, serif headings",
            Look::Forest => "Green panels, plain headings",
            Look::Folio => "A sheet in a warm frame, book type",
        }
    }

    /// The page is a sheet with round corners in the frame of the bars and
    /// panels, without lines between them.
    pub(crate) fn has_sheet(self) -> bool {
        self == Look::Folio
    }
}

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[derive(Clone, Copy)]
struct Palette {
    page: Color32,
    side: Color32,
    menu: Color32,
    /// Code blocks and text fields.
    well: Color32,
    /// Table headers and other faint tints on the page.
    tint: Color32,
    /// Inline code's chip.
    chip: Color32,
    border: Color32,
    text: Color32,
    strong: Color32,
    weak: Color32,
    /// A button at rest, under the pointer, and pressed or selected.
    button: Color32,
    hover: Color32,
    active: Color32,
    link: Color32,
    selection: Color32,
    warn: Color32,
    error: Color32,
    shadow: Color32,
    /// The chosen segment of a segmented control.
    raised: Color32,
    /// See [`Palette::open`].
    open: bool,
    /// A bar at the start of the selected explorer or outline row.
    marker: Option<Color32>,
}

const PAPER_LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    side: rgb(0xF4F3F0),
    menu: rgb(0xFFFFFF),
    well: rgb(0xF7F7F5),
    tint: rgb(0xF7F7F5),
    chip: rgb(0xF0EFED),
    border: rgb(0xE4E3E0),
    text: rgb(0x2B2B29),
    strong: rgb(0x111110),
    weak: rgb(0x64635F),
    button: rgb(0xF1F0EE),
    hover: rgb(0xE9E7E3),
    active: rgb(0xDEDCD6),
    link: rgb(0x1F62C7),
    selection: rgb(0xC5DCFA),
    warn: rgb(0x8F5A00),
    error: rgb(0xB3261E),
    shadow: Color32::from_black_alpha(28),
    open: false,
    raised: rgb(0xFFFFFF),
    marker: None,
};

const PAPER_DARK: Palette = Palette {
    page: rgb(0x1C1C1B),
    side: rgb(0x121211),
    menu: rgb(0x272725),
    well: rgb(0x141413),
    tint: rgb(0x242422),
    chip: rgb(0x2F2F2C),
    border: rgb(0x353532),
    text: rgb(0xDEDDD9),
    strong: rgb(0xF7F6F3),
    weak: rgb(0x9C9A94),
    button: rgb(0x2B2B29),
    hover: rgb(0x262624),
    active: rgb(0x363633),
    link: rgb(0x7FB2F5),
    selection: rgb(0x264B7A),
    warn: rgb(0xF0B95B),
    error: rgb(0xF2857B),
    shadow: Color32::from_black_alpha(110),
    open: false,
    raised: rgb(0x4C4C48),
    marker: None,
};

const SLATE_LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    side: rgb(0xEDF1F5),
    menu: rgb(0xFFFFFF),
    well: rgb(0xF5F7F9),
    tint: rgb(0xF1F4F7),
    chip: rgb(0xE9EDF2),
    border: rgb(0xD9DFE6),
    text: rgb(0x1F2933),
    strong: rgb(0x0B1520),
    weak: rgb(0x566270),
    button: rgb(0xECF0F4),
    hover: rgb(0xE1E8EF),
    active: rgb(0xD2DEE9),
    link: rgb(0x0A6A7C),
    selection: rgb(0xBFE3EC),
    warn: rgb(0x8A5600),
    error: rgb(0xB3261E),
    shadow: Color32::from_black_alpha(28),
    open: false,
    raised: rgb(0xFFFFFF),
    marker: Some(rgb(0x0A6A7C)),
};

const SLATE_DARK: Palette = Palette {
    page: rgb(0x1B2129),
    side: rgb(0x11151A),
    menu: rgb(0x262D36),
    well: rgb(0x141920),
    tint: rgb(0x222932),
    chip: rgb(0x2D3641),
    border: rgb(0x333D48),
    text: rgb(0xD8DEE6),
    strong: rgb(0xF3F6FA),
    weak: rgb(0x97A3B1),
    button: rgb(0x2A323C),
    hover: rgb(0x222A33),
    active: rgb(0x303B47),
    link: rgb(0x5CC3D6),
    selection: rgb(0x1F5563),
    warn: rgb(0xF0B95B),
    error: rgb(0xF2857B),
    shadow: Color32::from_black_alpha(110),
    open: false,
    raised: rgb(0x485563),
    marker: Some(rgb(0x5CC3D6)),
};

const FOREST_LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    side: rgb(0xE6EFE9),
    menu: rgb(0xFFFFFF),
    well: rgb(0xF3F7F3),
    tint: rgb(0xEAF2EC),
    chip: rgb(0xE4EDE6),
    border: rgb(0xD3DFD6),
    text: rgb(0x24302A),
    strong: rgb(0x12392A),
    weak: rgb(0x55645B),
    button: rgb(0xE6EEE8),
    hover: rgb(0xD9E6DD),
    active: rgb(0xC6DBCD),
    link: rgb(0x1B6E4B),
    selection: rgb(0xBFE5CF),
    warn: rgb(0x855000),
    error: rgb(0xB3261E),
    shadow: Color32::from_black_alpha(28),
    open: false,
    raised: rgb(0xFFFFFF),
    marker: None,
};

const FOREST_DARK: Palette = Palette {
    page: rgb(0x19211C),
    side: rgb(0x0F1411),
    menu: rgb(0x232E28),
    well: rgb(0x111713),
    tint: rgb(0x202B25),
    chip: rgb(0x2A3831),
    border: rgb(0x32423A),
    text: rgb(0xD7E0DA),
    strong: rgb(0xE9F7EE),
    weak: rgb(0x94A59B),
    button: rgb(0x27342D),
    hover: rgb(0x202B25),
    active: rgb(0x30443A),
    link: rgb(0x7CCFA3),
    selection: rgb(0x235B41),
    warn: rgb(0xF0B95B),
    error: rgb(0xF2857B),
    shadow: Color32::from_black_alpha(110),
    open: false,
    raised: rgb(0x435A4D),
    marker: None,
};

const FOLIO_LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    side: rgb(0xECEBE8),
    menu: rgb(0xFFFFFF),
    well: rgb(0xF5F4F2),
    tint: rgb(0xF6F5F3),
    chip: rgb(0xF0EEEA),
    border: rgb(0xDDDBD6),
    text: rgb(0x28282A),
    strong: rgb(0x121214),
    weak: rgb(0x57565A),
    button: rgb(0xE4E2DD),
    hover: rgb(0xE1DFDA),
    active: rgb(0xD7D4CE),
    link: rgb(0x1D4FBF),
    selection: rgb(0xC9D8F8),
    warn: rgb(0x864900),
    error: rgb(0xB3261E),
    shadow: Color32::from_black_alpha(28),
    open: false,
    raised: rgb(0xFFFFFF),
    marker: None,
};

const FOLIO_DARK: Palette = Palette {
    page: rgb(0x232326),
    side: rgb(0x161618),
    menu: rgb(0x2D2D31),
    well: rgb(0x1A1A1D),
    tint: rgb(0x2B2B2F),
    chip: rgb(0x343439),
    border: rgb(0x3A3A40),
    text: rgb(0xDCDCDF),
    strong: rgb(0xF5F5F7),
    weak: rgb(0xA6A6AE),
    button: rgb(0x303036),
    hover: rgb(0x28282C),
    active: rgb(0x36363C),
    link: rgb(0x8FB3FF),
    selection: rgb(0x2F4A80),
    warn: rgb(0xF0B35E),
    error: rgb(0xF2857B),
    shadow: Color32::from_black_alpha(110),
    open: false,
    raised: rgb(0x4C4C54),
    marker: None,
};

impl Palette {
    /// For a window all on the page's own ground (devlog 261): nothing around
    /// the text has a colour of its own.
    const fn open(self) -> Self {
        let [r, g, b, _] = self.border.to_array();
        Self {
            side: self.page,
            // One step off, so that visuals lead back to this one.
            border: Color32::from_rgb(r, g, b ^ 1),
            open: true,
            ..self
        }
    }
}

fn palette(look: Look, dark: bool, framed: bool) -> &'static Palette {
    static OPEN: [Palette; 8] = [
        SLATE_LIGHT.open(),
        SLATE_DARK.open(),
        PAPER_LIGHT.open(),
        PAPER_DARK.open(),
        FOREST_LIGHT.open(),
        FOREST_DARK.open(),
        FOLIO_LIGHT.open(),
        FOLIO_DARK.open(),
    ];
    if !framed {
        return &OPEN[look as usize * 2 + usize::from(dark)];
    }
    match (look, dark) {
        (Look::Slate, false) => &SLATE_LIGHT,
        (Look::Slate, true) => &SLATE_DARK,
        (Look::Paper, false) => &PAPER_LIGHT,
        (Look::Paper, true) => &PAPER_DARK,
        (Look::Forest, false) => &FOREST_LIGHT,
        (Look::Forest, true) => &FOREST_DARK,
        (Look::Folio, false) => &FOLIO_LIGHT,
        (Look::Folio, true) => &FOLIO_DARK,
    }
}

/// The palette `visuals` was made from. Found by its border colour, which
/// each palette has to itself and none of the user's own colours replace, so
/// the painting code needs only the `Visuals` it has at hand.
fn palette_of(visuals: &egui::Visuals) -> &'static Palette {
    Look::ALL
        .into_iter()
        .flat_map(|look| [true, false].map(|framed| palette(look, visuals.dark_mode, framed)))
        .find(|p| p.border == visuals.window_stroke.color)
        .unwrap_or_else(|| palette(Look::default(), visuals.dark_mode, true))
}

/// The background of the explorer and the outline.
pub(crate) fn side_fill(visuals: &egui::Visuals) -> Color32 {
    palette_of(visuals).side
}

/// The fill of a selected tab, row or toggle.
pub(crate) fn selected_fill(visuals: &egui::Visuals) -> Color32 {
    palette_of(visuals).active
}

/// The fill of the explorer or outline row of what is shown; none on an open
/// page, where its bold name says it.
pub(crate) fn row_fill(visuals: &egui::Visuals) -> Option<Color32> {
    let palette = palette_of(visuals);
    (!palette.open).then_some(palette.active)
}

/// The fill of the tab shown: the sheet's own colour in a look that has one.
pub(crate) fn tab_fill(visuals: &egui::Visuals) -> Color32 {
    let palette = palette_of(visuals);
    if has_sheet(visuals) {
        palette.raised
    } else {
        palette.active
    }
}

/// An explorer or outline row's text when it is not the selected one.
pub(crate) fn row_text(visuals: &egui::Visuals) -> Color32 {
    let palette = palette_of(visuals);
    if has_sheet(visuals) || palette.open {
        palette.weak
    } else {
        palette.text
    }
}

fn has_sheet(visuals: &egui::Visuals) -> bool {
    [false, true]
        .map(|dark| palette(Look::Folio, dark, true).border)
        .contains(&visuals.window_stroke.color)
}

/// The track of a segmented control.
pub(crate) fn track_fill(visuals: &egui::Visuals) -> Color32 {
    palette_of(visuals).chip
}

/// The chosen segment, raised off its track.
pub(crate) fn raised_fill(visuals: &egui::Visuals) -> Color32 {
    palette_of(visuals).raised
}

/// The bar at the start of a selected row, in a look that has one.
pub(crate) fn row_marker(visuals: &egui::Visuals) -> Option<Color32> {
    palette_of(visuals).marker
}

/// The background of text a change removed, and of the words in it that are
/// gone.
pub(crate) fn removed(visuals: &egui::Visuals) -> (Color32, Color32) {
    if visuals.dark_mode {
        (rgb(0x33201F), rgb(0x63302D))
    } else {
        (rgb(0xFDF0EE), rgb(0xF8CFC9))
    }
}

/// The line from a comment to its changed text, as the bar beside changes.
pub(crate) const CHANGED: Color32 = rgb(0x46A05A);

/// The background of text a change added, and of the new words in it.
pub(crate) fn added(visuals: &egui::Visuals) -> (Color32, Color32) {
    if visuals.dark_mode {
        (rgb(0x1A2B20), rgb(0x265438))
    } else {
        (rgb(0xECF8EF), rgb(0xBFE8CA))
    }
}

/// A small label on the colour of added text.
pub(crate) fn changed_badge(ui: &mut egui::Ui, text: &str) -> egui::Response {
    egui::Frame::new()
        .fill(added(ui.visuals()).1)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().strong())
        })
        .response
}

/// egui's visuals in md-viewer's colours, before the user's own.
pub(crate) fn visuals(look: Look, dark: bool, framed: bool) -> egui::Visuals {
    let p = palette(look, dark, framed);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.page;
    v.window_fill = p.menu;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.well;
    v.text_edit_bg_color = Some(p.well);
    v.faint_bg_color = p.tint;
    v.code_bg_color = p.chip;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.weak);
    v.hyperlink_color = p.link;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.strong);

    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: p.shadow,
    };

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    for (state, fill, text) in [
        (&mut w.noninteractive, p.page, p.text),
        (&mut w.inactive, p.button, p.text),
        (&mut w.hovered, p.hover, p.strong),
        (&mut w.active, p.active, p.strong),
        (&mut w.open, p.active, p.strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, p.border);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = radius;
        // Growing on hover makes rows and tabs jitter.
        state.expansion = 0.0;
    }
    // Widgets rest without an outline; the fill says enough.
    w.inactive.bg_stroke = Stroke::NONE;
    w.open.bg_stroke = Stroke::NONE;
    // Also the line of a divider under the pointer (panels, table columns,
    // Split mode), so it must show. Buttons drop it (`ChromeButtonStyle`).
    w.hovered.bg_stroke = Stroke::new(1.0, p.weak);
    // egui paints a focused widget as active: keep a visible ring for
    // keyboard users.
    w.active.bg_stroke = Stroke::new(1.0, p.weak);
    // The scroll bar's handle at rest.
    w.inactive.bg_fill = p.active;
    v
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn all_palettes() -> impl Iterator<Item = &'static Palette> {
        Look::ALL
            .into_iter()
            .flat_map(|look| [(look, false), (look, true)])
            .flat_map(|(look, dark)| [true, false].map(|framed| palette(look, dark, framed)))
    }

    #[test]
    fn visuals_lead_back_to_their_palette() {
        for look in Look::ALL {
            for (dark, framed) in [(false, true), (true, true), (false, false), (true, false)] {
                let mut v = visuals(look, dark, framed);
                // The user's own colours do not hide it.
                v.selection.bg_fill = Color32::RED;
                v.hyperlink_color = Color32::RED;
                v.code_bg_color = Color32::RED;
                assert!(
                    std::ptr::eq(palette_of(&v), palette(look, dark, framed)),
                    "{look:?}, dark {dark}, framed {framed}"
                );
            }
        }
    }

    #[test]
    fn text_reads_on_every_layer() {
        // WCAG AA for body text: 4.5:1.
        for p in all_palettes() {
            for (name, text) in [
                ("text", p.text),
                ("strong", p.strong),
                ("weak", p.weak),
                ("link", p.link),
                ("warn", p.warn),
                ("error", p.error),
            ] {
                for (layer, fill) in [
                    ("page", p.page),
                    ("side", p.side),
                    ("menu", p.menu),
                    ("well", p.well),
                    ("tint", p.tint),
                ] {
                    let ratio = contrast(text, fill);
                    assert!(ratio >= 4.5, "{name} on {layer}: {ratio:.2}");
                }
            }
            for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
                // The palette's own mode is the one its text can be read in.
                if (luminance(p.page) < 0.5) == visuals.dark_mode {
                    for (fill, mark) in [removed(&visuals), added(&visuals)] {
                        assert!(contrast(p.text, fill) >= 4.5 && contrast(p.text, mark) >= 4.5);
                    }
                }
            }
            assert!(contrast(p.text, p.chip) >= 4.5);
            assert!(contrast(p.text, p.selection) >= 4.5);
            assert!(contrast(p.strong, p.active) >= 4.5);
        }
    }
}
