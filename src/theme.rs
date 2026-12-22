//! md-viewer's colours and widget shapes (devlog 237).
//!
//! Three neutral layers: the page (`Visuals::panel_fill`, which the renderer
//! also uses as the page background), the side panels (`side_fill`) and
//! menus and dialogs (`Visuals::window_fill`). Blue is kept for links and
//! selected text.

use eframe::egui::{self, Color32, CornerRadius, Stroke};

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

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
}

const LIGHT: Palette = Palette {
    page: rgb(0xFFFFFF),
    side: rgb(0xFAFAF9),
    menu: rgb(0xFFFFFF),
    well: rgb(0xF7F7F5),
    tint: rgb(0xF7F7F5),
    chip: rgb(0xF0EFED),
    border: rgb(0xE4E3E0),
    text: rgb(0x2B2B29),
    strong: rgb(0x111110),
    weak: rgb(0x6B6A66),
    button: rgb(0xF1F0EE),
    hover: rgb(0xEEEDEA),
    active: rgb(0xE6E5E1),
    link: rgb(0x1F62C7),
    selection: rgb(0xC5DCFA),
    warn: rgb(0x8F5A00),
    error: rgb(0xB3261E),
    shadow: Color32::from_black_alpha(28),
};

const DARK: Palette = Palette {
    page: rgb(0x111110),
    side: rgb(0x171716),
    menu: rgb(0x20201F),
    well: rgb(0x1A1A19),
    tint: rgb(0x1C1C1B),
    chip: rgb(0x2A2A28),
    border: rgb(0x2E2E2C),
    text: rgb(0xDEDDD9),
    strong: rgb(0xF7F6F3),
    weak: rgb(0x9C9A94),
    button: rgb(0x2A2A28),
    hover: rgb(0x2B2B29),
    active: rgb(0x363633),
    link: rgb(0x7FB2F5),
    selection: rgb(0x264B7A),
    warn: rgb(0xF0B95B),
    error: rgb(0xF2857B),
    shadow: Color32::from_black_alpha(110),
};

fn palette(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// The background of the explorer and the outline.
pub(crate) fn side_fill(visuals: &egui::Visuals) -> Color32 {
    palette(visuals.dark_mode).side
}

/// The fill of a selected tab, row or toggle.
pub(crate) fn selected_fill(visuals: &egui::Visuals) -> Color32 {
    palette(visuals.dark_mode).active
}

/// The track of a segmented control.
pub(crate) fn track_fill(visuals: &egui::Visuals) -> Color32 {
    palette(visuals.dark_mode).chip
}

/// The chosen segment, raised off its track.
pub(crate) fn raised_fill(visuals: &egui::Visuals) -> Color32 {
    if visuals.dark_mode {
        rgb(0x4A4A46)
    } else {
        palette(false).page
    }
}

/// egui's visuals in md-viewer's colours, before the user's own.
pub(crate) fn visuals(dark: bool) -> egui::Visuals {
    let p = palette(dark);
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

    #[test]
    fn text_reads_on_every_layer() {
        // WCAG AA for body text: 4.5:1.
        for p in [&LIGHT, &DARK] {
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
            assert!(contrast(p.text, p.chip) >= 4.5);
            assert!(contrast(p.text, p.selection) >= 4.5);
            assert!(contrast(p.strong, p.active) >= 4.5);
        }
    }
}
