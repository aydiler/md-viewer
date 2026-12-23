use crate::elements::blockquote;
use egui::Ui;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Alert {
    /// The color that will be used to put emphasis to the alert
    pub accent_color: egui::Color32,
    /// The icon that will be displayed
    pub icon: char,
    /// The identifier that will be used to look for the blockquote such as NOTE and TIP
    pub identifier: String,
    /// The identifier that will be shown when rendering. E.g: Note and Tip
    pub identifier_rendered: String,
}

// Seperate function to not leak into the public API
pub fn alert_ui(alert: &Alert, ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let accent = accent_on_page(ui, alert.accent_color);
    blockquote(ui, accent, |ui| {
        if GFM_ICONS.contains(&(alert.identifier.as_str(), alert.icon)) {
            paint_gfm_icon(ui, &alert.identifier, accent);
        } else {
            ui.colored_label(accent, alert.icon.to_string());
        }
        ui.add_space(6.0);
        ui.colored_label(accent, &alert.identifier_rendered);
        // Makes the title's row a few points taller, downwards: the gap to
        // the content, whose own line break ends this row.
        let row = ui.cursor().height();
        ui.allocate_exact_size(egui::vec2(1.0, row + 6.0), egui::Sense::hover());
        add_contents(ui);
    })
}

/// The accent as it shows on the page: the bundled ones are dark, chosen for
/// a white page, so on a dark one they are lightened. On a light one they are
/// darkened until the title reads: 4.5:1, WCAG's measure for text.
fn accent_on_page(ui: &Ui, accent: egui::Color32) -> egui::Color32 {
    if ui.visuals().dark_mode {
        accent.lerp_to_gamma(egui::Color32::WHITE, 0.4)
    } else {
        let page = luminance(ui.visuals().panel_fill);
        (0..=10)
            .map(|step| accent.lerp_to_gamma(egui::Color32::BLACK, step as f32 * 0.05))
            .find(|color| (page + 0.05) / (luminance(*color) + 0.05) >= 4.6)
            .unwrap_or(accent)
    }
}

/// Relative luminance (WCAG 2).
/// `color`, moved away from `background` until text in it reads: 4.5:1.
pub(crate) fn readable_on(color: egui::Color32, background: egui::Color32) -> egui::Color32 {
    let below = luminance(background);
    let away = if below < 0.2 {
        egui::Color32::WHITE
    } else {
        egui::Color32::BLACK
    };
    (0..=20)
        .map(|step| color.lerp_to_gamma(away, step as f32 * 0.05))
        .find(|color| {
            let text = luminance(*color);
            (text.max(below) + 0.05) / (text.min(below) + 0.05) >= 4.6
        })
        .unwrap_or(away)
}

fn luminance(color: egui::Color32) -> f32 {
    let linear = egui::Rgba::from(color);
    0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
}

/// The alerts whose icon is drawn. An alert given another icon shows that
/// character.
const GFM_ICONS: [(&str, char); 5] = [
    ("NOTE", '❕'),
    ("TIP", '💡'),
    ("IMPORTANT", '💬'),
    ("WARNING", '⚠'),
    ("CAUTION", '🔴'),
];

/// Draw a bundled alert's icon in its accent, whatever fonts are installed.
fn paint_gfm_icon(ui: &mut Ui, identifier: &str, color: egui::Color32) {
    let row = ui.text_style_height(&egui::TextStyle::Body);
    let size = (row * 0.75).round();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, row), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let scale = size / 16.0;
    let stroke = egui::Stroke::new(1.5 * scale, color);
    let center = rect.center();
    // On a 16 pt grid around the centre.
    let at = |x: f32, y: f32| center + egui::vec2(x - 8.0, y - 8.0) * scale;
    let painter = ui.painter();
    let closed = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::closed_line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let mark = |top: f32, bottom: f32, dot: f32| {
        painter.line_segment([at(8.0, top), at(8.0, bottom)], stroke);
        painter.circle_filled(at(8.0, dot), 1.1 * scale, color);
    };
    match identifier {
        "NOTE" => {
            painter.circle_stroke(center, 6.5 * scale, stroke);
            mark(7.5, 11.5, 4.9);
        }
        "TIP" => {
            closed(&[
                (6.0, 11.0),
                (6.0, 9.8),
                (4.0, 7.6),
                (3.8, 5.0),
                (5.4, 2.6),
                (8.0, 1.6),
                (10.6, 2.6),
                (12.2, 5.0),
                (12.0, 7.6),
                (10.0, 9.8),
                (10.0, 11.0),
            ]);
            painter.line_segment([at(6.5, 14.0), at(9.5, 14.0)], stroke);
        }
        "IMPORTANT" => {
            closed(&[
                (1.5, 2.0),
                (14.5, 2.0),
                (14.5, 12.0),
                (8.0, 12.0),
                (5.0, 14.8),
                (5.0, 12.0),
                (1.5, 12.0),
            ]);
            mark(4.4, 7.4, 9.6);
        }
        "WARNING" => {
            closed(&[(8.0, 1.8), (15.0, 14.0), (1.0, 14.0)]);
            mark(6.2, 9.4, 11.7);
        }
        _ => {
            closed(&[
                (5.2, 1.5),
                (10.8, 1.5),
                (14.5, 5.2),
                (14.5, 10.8),
                (10.8, 14.5),
                (5.2, 14.5),
                (1.5, 10.8),
                (1.5, 5.2),
            ]);
            mark(4.6, 8.4, 11.0);
        }
    }
}

#[derive(Debug, Clone)]
pub struct AlertBundle {
    /// the key is `[!identifier]`
    alerts: HashMap<String, Alert>,
}

impl AlertBundle {
    pub fn from_alerts(alerts: Vec<Alert>) -> Self {
        let mut map = HashMap::with_capacity(alerts.len());
        for alert in alerts {
            // Store it the way it will be in text to make lookup easier
            map.insert(format!("[!{}]", alert.identifier), alert);
        }

        Self { alerts: map }
    }

    pub fn into_alerts(self) -> Vec<Alert> {
        // since the rendered field can be changed it is better to force creation of
        // a new bundle with from_alerts after a potential modification

        self.alerts.into_values().collect::<Vec<_>>()
    }

    pub fn empty() -> Self {
        AlertBundle {
            alerts: Default::default(),
        }
    }

    /// github flavoured markdown alerts
    /// `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` and `[!CAUTION]`.
    ///
    /// This is used by default
    pub fn gfm() -> Self {
        Self::from_alerts(vec![
            Alert {
                accent_color: egui::Color32::from_rgb(10, 80, 210),
                icon: '❕',
                identifier: "NOTE".to_owned(),
                identifier_rendered: "Note".to_owned(),
            },
            Alert {
                accent_color: egui::Color32::from_rgb(0, 130, 20),
                icon: '💡',
                identifier: "TIP".to_owned(),
                identifier_rendered: "Tip".to_owned(),
            },
            Alert {
                accent_color: egui::Color32::from_rgb(150, 30, 140),
                icon: '💬',
                identifier: "IMPORTANT".to_owned(),
                identifier_rendered: "Important".to_owned(),
            },
            Alert {
                accent_color: egui::Color32::from_rgb(200, 120, 0),
                icon: '⚠',
                identifier: "WARNING".to_owned(),
                identifier_rendered: "Warning".to_owned(),
            },
            Alert {
                accent_color: egui::Color32::from_rgb(220, 0, 0),
                icon: '🔴',
                identifier: "CAUTION".to_owned(),
                identifier_rendered: "Caution".to_owned(),
            },
        ])
    }

    /// See if the bundle contains no alerts
    pub fn is_empty(&self) -> bool {
        self.alerts.is_empty()
    }
}

pub fn try_get_alert<'a>(bundle: &'a AlertBundle, text: &str) -> Option<&'a Alert> {
    bundle.alerts.get(&text.to_uppercase())
}
