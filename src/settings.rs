//! The Settings dialog (devlog 252): what is set once and then left alone.
//! What changes from day to day stays in the View menu.

use crate::egui;
use crate::{
    code_theme, desktop_launch, icons, main_button, outlined_field, side_dialog,
    spawn_font_family_scan, theme, FontPreset, MarkdownApp, PageWidth, RemoteImages, TextSizeClass,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Appearance,
    Text,
    Code,
    General,
}

impl Page {
    pub(crate) const ALL: [Self; 4] = [Self::Appearance, Self::Text, Self::Code, Self::General];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Text => "Text",
            Self::Code => "Code",
            Self::General => "General",
        }
    }
}

/// The name of a group of settings.
fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(text).strong());
}

/// A switch with a line under it that says what it does.
fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str, what: &str) {
    ui.add_space(6.0);
    ui.scope(|ui| {
        // An edge, or an empty box is lost on the dialog.
        let edge = egui::Stroke::new(1.0, ui.visuals().weak_text_color());
        ui.visuals_mut().widgets.inactive.bg_stroke = edge;
        let button = ui.checkbox(on, label);
        if button.has_focus() {
            icons::paint_focus_ring(ui, button.rect.expand(2.0));
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        let what = egui::RichText::new(what).small().weak();
        ui.add(egui::Label::new(what).wrap());
    });
}

/// A value to choose; the chosen one has an edge in the accent colour.
fn option_button(ui: &mut egui::Ui, chosen: bool, label: &str) -> egui::Response {
    let button = ui.add(egui::Button::new(label).selected(chosen));
    if chosen {
        ui.painter().rect_stroke(
            button.rect,
            ui.visuals().widgets.inactive.corner_radius,
            egui::Stroke::new(1.5, ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    button
}

/// One of several values, side by side.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    chosen: &mut T,
    values: impl IntoIterator<Item = (T, &'static str, &'static str)>,
) {
    ui.horizontal_wrapped(|ui| {
        for (value, label, what) in values {
            let mut button = option_button(ui, *chosen == value, label);
            if !what.is_empty() {
                button = button.on_hover_text(what);
            }
            if button.clicked() {
                *chosen = value;
            }
        }
    });
}

impl MarkdownApp {
    pub(crate) fn render_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        // At the right edge, so the text it changes stays in sight.
        let height = (ctx.content_rect().height() - 180.0).clamp(120.0, 640.0);
        side_dialog(ctx, "Settings", 420.0, &mut open, |ui| {
            // Shows that there is more below.
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.dormant_handle_opacity = 0.6;
            scroll.dormant_background_opacity = 0.2;
            ui.horizontal_wrapped(|ui| {
                for page in Page::ALL {
                    let button = if page == self.settings_page {
                        main_button(ui, page.label())
                    } else {
                        egui::Button::new(page.label())
                    };
                    if ui.add(button).clicked() {
                        self.settings_page = page;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(self.settings_page.label())
                .auto_shrink([false, true])
                .max_height(height)
                // egui stops at the height a new window has otherwise.
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    // Clear of the scroll bar.
                    ui.set_max_width(ui.available_width() - 14.0);
                    match self.settings_page {
                        Page::Appearance => self.appearance_settings(ui),
                        Page::Text => self.text_settings(ui, height),
                        Page::Code => self.code_settings(ui),
                        Page::General => self.general_settings(ui),
                    }
                });
        });
        self.settings_open = open;
    }

    fn appearance_settings(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Light or dark (Ctrl+D)");
        let mut mode = (!self.follow_system_theme).then_some(self.dark_mode);
        let before = mode;
        choice(
            ui,
            &mut mode,
            [
                (Some(false), "Light", ""),
                (Some(true), "Dark", ""),
                (None, "Like the system", ""),
            ],
        );
        if mode != before {
            self.follow_system_theme = mode.is_none();
            self.dark_mode = mode.unwrap_or(self.dark_mode);
            ui.ctx().request_repaint();
        }

        heading(ui, "Theme");
        let looks = theme::Look::ALL.map(|look| (look, look.label(), look.description()));
        choice(ui, &mut self.look, looks);
        ui.weak(egui::RichText::new(self.look.description()).small());

        heading(ui, "Page");
        choice(
            ui,
            &mut self.framed_page,
            [
                (false, "Open", "Text, lists and bars on one ground"),
                (true, "Framed", "The page set off from what is around it"),
            ],
        );

        switch(
            ui,
            &mut self.show_tab_bar,
            "Show the tab bar",
            "If hidden, it still appears while you edit.",
        );

        heading(ui, "Your own colors");
        self.color_settings(ui);
    }

    fn text_settings(&mut self, ui: &mut egui::Ui, height: f32) {
        heading(ui, "Page width (Ctrl+Shift+W)");
        let widths = PageWidth::ALL.map(|width| (width, width.label(), ""));
        let own = matches!(self.page_width, PageWidth::Custom(_))
            .then(|| (self.page_width, self.page_width.label(), ""));
        choice(ui, &mut self.page_width, widths.into_iter().chain(own));
        ui.weak("Or drag the left or right edge of the page.");
        switch(
            ui,
            &mut self.side_notes,
            "Footnotes beside the text",
            "Where the window has room; the notes at the end stay.",
        );

        // At least six fonts, and in a high window what the rest leaves.
        self.font_settings(ui, (height - 400.0).max(168.0));

        heading(ui, "Formulas, beside the text");
        // Zoom scales text and formulas alike; this only the formulas.
        ui.horizontal_wrapped(|ui| {
            for (label, scale) in [
                ("100%", 1.0f32),
                ("110%", 1.1),
                ("125%", 1.25),
                ("150%", 1.5),
            ] {
                let chosen = (self.math_scale - scale).abs() < 0.001;
                if option_button(ui, chosen, label).clicked() {
                    self.math_scale = scale;
                }
            }
        });
        switch(
            ui,
            &mut self.smooth_text_rendering,
            "Smooth text rendering",
            "Letters may stand between pixels: less jagged at an odd zoom.",
        );
    }

    fn code_settings(&mut self, ui: &mut egui::Ui) {
        switch(
            ui,
            &mut self.code_line_numbers,
            "Line numbers",
            "Beside the lines of code blocks; copying leaves them out.",
        );
        heading(ui, "Colors of code blocks");
        // Reads a theme put into the folder since the last time.
        self.code_themes.menu_shown();
        let bundled = self.code_themes.bundled().to_vec();
        if bundled.is_empty() {
            ui.weak("Reading themes…");
            return;
        }
        let names: Vec<String> = bundled
            .into_iter()
            .chain(self.code_themes.custom_names().iter().cloned())
            .collect();
        for (label, current) in [
            ("In dark mode", &mut self.code_themes.dark),
            ("In light mode", &mut self.code_themes.light),
        ] {
            ui.horizontal(|ui| {
                let height = ui.spacing().interact_size.y;
                ui.allocate_ui_with_layout(
                    egui::vec2(110.0, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(110.0);
                        ui.label(label);
                    },
                );
                egui::ComboBox::from_id_salt(label)
                    .width(200.0)
                    .selected_text(current.as_str())
                    .show_ui(ui, |ui| {
                        for name in &names {
                            ui.selectable_value(current, name.clone(), name);
                        }
                    })
                    .response
                    .accessible_name(label);
            });
        }

        ui.add_space(8.0);
        let skipped = self.code_themes.skipped();
        if !skipped.is_empty() {
            let names: Vec<String> = skipped
                .iter()
                .map(|(name, reason)| format!("{name}.tmTheme: {reason}"))
                .collect();
            ui.label(
                egui::RichText::new(format!("{} theme file(s) not loaded", skipped.len()))
                    .text_style(egui::TextStyle::Button)
                    .weak(),
            )
            .on_hover_text(names.join("\n"));
        }
        let folder_btn = ui
            .add(egui::Button::new("Open Code Theme Folder"))
            .on_hover_text(
                "Put .tmTheme files there to add more; they show up the next time this page opens",
            );
        if folder_btn.clicked() {
            match code_theme::themes_dir() {
                Some(dir) => match std::fs::create_dir_all(&dir) {
                    Ok(()) => {
                        self.launch_in_background(dir, ui.ctx(), "in the file manager", |path| {
                            vec![desktop_launch::default_app_launch(
                                path,
                                desktop_launch::DesktopPlatform::current(),
                            )]
                        })
                    }
                    Err(error) => {
                        let _ = self
                            .launch_errors
                            .0
                            .send(format!("Unable to create {}: {error}", dir.display()));
                    }
                },
                None => {
                    let _ = self
                        .launch_errors
                        .0
                        .send("No folder for themes: the home folder is unknown".to_owned());
                }
            }
        }
    }

    fn general_settings(&mut self, ui: &mut egui::Ui) {
        switch(
            ui,
            &mut self.click_to_edit,
            "Click to edit",
            "A click on a paragraph, heading or list opens it for editing.",
        );
        if cfg!(unix) {
            switch(
                ui,
                &mut self.one_window,
                "Open files in this window",
                "A file from the file manager or the terminal gets a tab here.",
            );
        }
        heading(ui, "Pictures from the web");
        let policies = RemoteImages::ALL.map(|policy| (policy, policy.label(), ""));
        choice(ui, &mut self.remote_images, policies);
    }

    fn color_settings(&mut self, ui: &mut egui::Ui) {
        let mut new_highlight_color: Option<Option<egui::Color32>> = None;
        let mut new_link_color: Option<Option<egui::Color32>> = None;
        let mut new_code_bg_color: Option<Option<egui::Color32>> = None;
        let mut new_code_text_color: Option<Option<egui::Color32>> = None;
        // Read the currently *effective* colours (override or theme
        // default — update() already applied Visuals for this frame)
        // rather than re-deriving egui's own defaults by hand.
        let highlight = ui.visuals().selection.bg_fill;
        if let Some(change) =
            self.color_row(ui, "Highlight", highlight, self.highlight_color.is_some())
        {
            new_highlight_color = Some(change);
        }
        let link = ui.visuals().hyperlink_color;
        if let Some(change) = self.color_row(ui, "Links", link, self.link_color.is_some()) {
            new_link_color = Some(change);
        }

        // Inline code (#389). The background may be made fully
        // transparent with the picker's alpha.
        let code_bg = ui.visuals().code_bg_color;
        if let Some(change) =
            self.color_row(ui, "Code background", code_bg, self.code_bg_color.is_some())
        {
            new_code_bg_color = Some(change);
        }
        let code_text = self
            .code_text_color
            .unwrap_or_else(|| ui.visuals().text_color());
        if let Some(change) =
            self.color_row(ui, "Code text", code_text, self.code_text_color.is_some())
        {
            new_code_text_color = Some(change);
        }
        if let Some(color) = new_highlight_color {
            self.highlight_color = color;
        }
        if let Some(color) = new_link_color {
            self.link_color = color;
        }
        if let Some(color) = new_code_bg_color {
            self.code_bg_color = color;
        }
        if let Some(color) = new_code_text_color {
            self.code_text_color = color;
        }
    }

    fn font_settings(&mut self, ui: &mut egui::Ui, list_height: f32) {
        // The family list is only needed here, so scan on first open rather
        // than at every startup (devlog 109).
        self.font_families.request(spawn_font_family_scan);
        // The list's rows borrow the names while they are drawn, so a picked
        // name is applied after them.
        let mut new_selection: Option<Option<String>> = None;
        // Markdown font presets. Missing preset faces degrade to the
        // app's own fallback chain.
        heading(ui, "Fonts and spacing like");
        let presets = FontPreset::ALL.map(|preset| {
            let label = match preset {
                FontPreset::Current => "md-viewer",
                _ => preset.label(),
            };
            (preset, label, preset.description())
        });
        choice(ui, &mut self.font_preset, presets);
        if self.selected_font_family.is_some() {
            ui.small(
                "A picked family leads the body chain; presets still \
                         set the code font and line heights.",
            );
        }

        // Shared text-size classes: one scale for every preset.
        heading(ui, "Text size");
        let sizes = TextSizeClass::ALL.map(|size| (size, size.label(), ""));
        choice(ui, &mut self.text_size_class, sizes);

        heading(ui, "Font");

        ui.horizontal(|ui| {
            ui.label("Search:");
            let filter_edit = outlined_field(
                ui,
                egui::TextEdit::singleline(&mut self.font_filter).desired_width(f32::INFINITY),
            )
            .accessible_name("Search fonts");
            #[cfg(feature = "mcp")]
            self.mcp_bridge
                .register_widget("Font Dialog: Search", "textbox", &filter_edit, None);
            #[cfg(not(feature = "mcp"))]
            let _ = filter_edit;
        });

        // One canonical name per body-capable family, scanned once in
        // the background when the dialog first opens. While the scan is
        // running, only "System Default" is offered.
        if self.font_families.scanning() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Scanning installed fonts…");
            });
        }

        // Only the empty-filter (common) case avoids allocating: it
        // reuses `font_families.names` directly. A non-empty
        // filter needs one Vec<usize> of matching indices, built from
        // the precomputed lowercase names (no per-name allocation).
        let filter = self.font_filter.to_ascii_lowercase();
        let filtered_indices: Option<Vec<usize>> = if filter.is_empty() {
            None
        } else {
            Some(
                self.font_families
                    .names_lower
                    .iter()
                    .enumerate()
                    .filter(|(_, lower)| lower.contains(&filter))
                    .map(|(i, _)| i)
                    .collect(),
            )
        };
        let match_count = filtered_indices
            .as_ref()
            .map_or(self.font_families.names.len(), Vec::len);

        let row_height = ui.spacing().interact_size.y;
        // auto_shrink_x = false: egui's default (TRUE) shrinks the
        // area to its widest row, which paints the floating scrollbar
        // mid-dialog instead of at the window's right edge.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(list_height)
            .show_rows(
                ui,
                row_height,
                match_count + 1, // + 1 for the pinned "System Default" row
                |ui, rows| {
                    for row in rows {
                        if row == 0 {
                            let default_selected = self.selected_font_family.is_none();
                            let default_btn =
                                ui.selectable_label(default_selected, "System Default");
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                "Font Dialog: System Default",
                                "button",
                                &default_btn,
                                Some(if default_selected { "selected" } else { "" }),
                            );
                            if default_btn.clicked() {
                                new_selection = Some(None);
                            }
                            continue;
                        }
                        let font_index = filtered_indices
                            .as_ref()
                            .map_or(row - 1, |indices| indices[row - 1]);
                        let name = &self.font_families.names[font_index];
                        let is_selected =
                            self.selected_font_family.as_deref() == Some(name.as_str());
                        if ui.selectable_label(is_selected, name).clicked() {
                            new_selection = Some(Some(name.clone()));
                        }
                    }
                },
            );
        if let Some(choice) = new_selection {
            self.selected_font_family = choice;
        }
    }
}
