#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, IsTerminal};
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use eframe::egui;
use egui_commonmark_extended::{
    header_position_key, wikilink_destinations, wikilink_target, CommonMarkCache, CommonMarkViewer,
    ScrollAnchor, ScrollAnchorStatus,
};
use notify::{PollWatcher, RecommendedWatcher};
use notify_debouncer_mini::{new_debouncer, new_debouncer_opt, DebouncedEventKind, Debouncer};
use regex::Regex;
use reload_diff::{merge_marks, TextChange};
use serde::{Deserialize, Serialize};

mod backlinks;
mod bookmarks;
mod code_theme;
mod desktop_launch;
mod export_html;
mod fold_memory;
mod folder_search;
mod heading_slug;
mod link_preview;
mod print_pdf;
mod reload_diff;
mod system_fonts;
mod url_fetch;
use system_fonts::{
    base_covers, install_fonts, scan_pickable_font_families, setup_fonts, FontLoader, FontPreset,
    FontScope, TextSizeClass,
};

#[cfg(feature = "mcp")]
use egui_mcp_bridge::{McpBridge, McpUiExt};

const APP_KEY: &str = "md-viewer-state";

// Welcome page recent-files: how many to keep, and how many to show before "Show more".
const RECENT_FILES_CAP: usize = 20;
const RECENT_FOLDERS_CAP: usize = 20;
const RECENT_SHOWN: usize = 6;

const MAX_WATCHER_RETRIES: u32 = 3;
const FLASH_DURATION_MS: u64 = 600;

fn next_watcher_retry(current: u32) -> Option<u32> {
    (current < MAX_WATCHER_RETRIES).then(|| current + 1)
}

// Optimal widths for initial window sizing (based on typography research)
// Content: 600px optimal for 55-75 CPL readability
// Explorer: 200px default with 16px inner margins
// Outline: 200px default with 8px inner margins
// Plus ~16px for panel separators
const CONTENT_OPTIMAL_WIDTH: f32 = 600.0;
const EXPLORER_DEFAULT_WIDTH: f32 = 216.0; // 200 + 16 margins
const OUTLINE_DEFAULT_WIDTH: f32 = 208.0; // 200 + 8 margins
const PANEL_SEPARATORS: f32 = 16.0;
const OPTIMAL_WINDOW_HEIGHT: f32 = 750.0;
const SIDEBAR_MIN_WIDTH: f32 = 70.0;
const SIDEBAR_RESIZE_GRAB_RADIUS: f32 = 3.0;
const EXPLORER_RIGHT_RESIZE_GUTTER: i8 = 12;
const CONTENT_RIGHT_RESIZE_GUTTER: i8 = 10;

// Keyboard document scroll deltas are centralized so shortcut wiring and tests
// share the same line/page behavior.
const KEYBOARD_LINE_SCROLL_STEP: f32 = 48.0;
const KEYBOARD_PAGE_SCROLL_RATIO: f32 = 0.9;

// App-level keyboard scroll actions; kept private until shortcut wiring needs
// to pass them through `MarkdownApp::update`.
#[derive(Clone, Copy, Debug)]
enum KeyboardScrollAction {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    /// Home: the top of the document.
    Top,
    /// End: the bottom of the document, as far as it is measured.
    Bottom,
}

// Compute the next clamped document scroll offset without touching egui state.
fn keyboard_scroll_target(
    current_offset: f32,
    viewport_height: f32,
    content_height: f32,
    action: KeyboardScrollAction,
) -> f32 {
    let page_step = viewport_height * KEYBOARD_PAGE_SCROLL_RATIO;
    let delta = match action {
        KeyboardScrollAction::LineUp => -KEYBOARD_LINE_SCROLL_STEP,
        KeyboardScrollAction::LineDown => KEYBOARD_LINE_SCROLL_STEP,
        KeyboardScrollAction::PageUp => -page_step,
        KeyboardScrollAction::PageDown => page_step,
        KeyboardScrollAction::Top => f32::NEG_INFINITY,
        KeyboardScrollAction::Bottom => f32::INFINITY,
    };
    let max_scroll = (content_height - viewport_height).max(0.0);

    (current_offset + delta).clamp(0.0, max_scroll)
}

/// The outline heading Ctrl+↓ (`forward`) or Ctrl+↑ goes to (devlog 178),
/// among `len` headings, from the `active` one. Forward: the next heading,
/// or the first while the reader is above every heading. Backward: the
/// active heading itself while the reader is inside its section
/// (`at_active` false), else the one before it. `None` at either end: the
/// keys do not wrap.
fn adjacent_heading(
    active: Option<usize>,
    at_active: bool,
    len: usize,
    forward: bool,
) -> Option<usize> {
    let target = match (active, forward) {
        (None, true) => 0,
        (None, false) => return None,
        (Some(index), true) => index + 1,
        (Some(index), false) if !at_active => index,
        (Some(index), false) => index.checked_sub(1)?,
    };
    (target < len).then_some(target)
}

/// What folds in the preview: `<details>` blocks, as on GitHub (devlog
/// 152), and the section under each top-level heading (devlog 195).
/// A reader's choices are kept per document: a tab that moves to another
/// document does not fold its headings of the same name.
fn with_folding<'f>(viewer: CommonMarkViewer<'f>, document: &Path) -> CommonMarkViewer<'f> {
    viewer
        .details(true)
        .heading_folding(true)
        .fold_scope(document)
}

fn content_default_width(full_width_content: bool) -> Option<usize> {
    if full_width_content {
        None
    } else {
        Some(CONTENT_OPTIMAL_WIDTH as usize)
    }
}

/// Points scrolled per mouse-wheel line: 2x egui's native default, the
/// per-click distance md-viewer has always had (see `MarkdownApp::new`).
const WHEEL_LINE_SCROLL_SPEED: f32 = 80.0;

/// Button theme that sizes button text with `TextStyle::Button`.
///
/// egui 0.37's default button theme sets button text from `TextStyle::Body`.
/// md-viewer sets `Body` to the document size (16 px), so every button,
/// menu entry, tab and outline row grew from 13 px to 16 px with the
/// upgrade. This wraps the default theme and only swaps the font back to
/// `Button`; everything else (frames, colors, states) stays egui's
/// (devlog 089).
struct ChromeButtonStyle(egui::theme::DefaultStyle);

impl egui::theme::StyleProvider<egui::widget_style::ButtonStyle> for ChromeButtonStyle {
    fn style(
        &mut self,
        args: &egui::widget_style::StyleArgs<'_>,
    ) -> egui::widget_style::ButtonStyle {
        let mut style: egui::widget_style::ButtonStyle =
            egui::theme::StyleProvider::style(&mut self.0, args);
        style.atom_layout.text_style.font_id = egui::TextStyle::Button.resolve(args.style);
        style
    }
}

fn content_width_limit(full_width_content: bool, available_width: f32) -> usize {
    let available_width = available_width.max(0.0) as usize;
    content_default_width(full_width_content)
        .map_or(available_width, |preferred| preferred.min(available_width))
}

/// Draw a visible affordance for a resizable sidebar's drag strip.
///
/// egui's `SidePanel` resize interaction paints nothing — the only hint is a
/// cursor change on hover — and the strip (`±SIDEBAR_RESIZE_GRAB_RADIUS`
/// around the panel border) sits over the content pane's edge, where users
/// reach for table column separators and scrollbars. Pressing there grabs the
/// sidebar resizer instead of the content, and the reflow reads as "the table
/// slid behind the sidebar". A line that brightens on hover and while
/// resizing makes the grab zone discoverable.
fn paint_sidebar_resize_affordance(
    ctx: &egui::Context,
    boundary_x: f32,
    y_range: egui::Rangef,
    panel_id: egui::Id,
) {
    // egui reads this same response at the top of `SidePanel::show`, so one
    // frame of latency is already inherent to hover feedback there.
    let Some(resize_response) = ctx.read_response(panel_id.with("__resize")) else {
        return;
    };
    let resizing = resize_response.dragged();
    let hover = resize_response.hovered();
    if !hover && !resizing {
        return;
    }
    let visuals = &ctx.global_style().visuals;
    let stroke = if resizing {
        visuals.widgets.active.bg_stroke
    } else {
        visuals.widgets.hovered.bg_stroke
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique(panel_id).with("resize_affordance"),
    ));
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(boundary_x - 1.0, y_range.min),
            egui::pos2(boundary_x + 1.0, y_range.max),
        ),
        0.0,
        stroke.color,
    );
}

/// Height of one Explorer row: the tallest thing a row holds (a folder
/// name in the Body style, a button in the Button style, or egui's minimum
/// interact height). Every row is drawn exactly this tall, which is what
/// lets `show_rows` place rows by index (devlog 120).
fn explorer_row_height(ui: &egui::Ui) -> f32 {
    let spacing = &ui.style().spacing;
    let body = ui.text_style_height(&egui::TextStyle::Body);
    let button = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * spacing.button_padding.y;
    spacing.interact_size.y.max(body).max(button)
}

/// Draw a small vector "document" icon (page with folded corner) for file
/// rows in the explorer. Pure painter drawing — no font or emoji involved.
fn paint_file_icon(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let stroke = egui::Stroke::new(1.2_f32, ui.visuals().weak_text_color());
    let body = egui::Rect::from_min_max(
        rect.left_top() + egui::vec2(2.0, 1.0),
        rect.right_bottom() - egui::vec2(2.0, 1.0),
    );
    let fold = body.width() * 0.3;
    // Page outline: top edge stops at the fold, then a diagonal to the right.
    painter.line_segment(
        [
            egui::pos2(body.right_top().x - fold, body.top()),
            body.left_top(),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(body.right_top().x - fold, body.top()),
            body.right_top() + egui::vec2(0.0, fold),
        ],
        stroke,
    );
    painter.line_segment([body.left_top(), body.left_bottom()], stroke);
    painter.line_segment([body.left_bottom(), body.right_bottom()], stroke);
    painter.line_segment(
        [
            body.right_bottom(),
            body.right_top() + egui::vec2(0.0, fold),
        ],
        stroke,
    );
}

/// Draw a small vector folder icon for directory rows in the explorer.
/// An expanded folder is drawn slightly open (raised tab, lighter fill).
fn paint_folder_icon(ui: &mut egui::Ui, size: f32, expanded: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    let stroke = egui::Stroke::new(1.2_f32, visuals.weak_text_color());
    let fill = if expanded {
        visuals.extreme_bg_color
    } else {
        visuals.faint_bg_color
    };
    let tab_w = rect.width() * 0.5;
    let tab_h = rect.height() * 0.25;
    let body_top = rect.top() + tab_h;
    // Tab (only spans the left half, like a real folder).
    painter.rect_filled(
        egui::Rect::from_min_max(
            rect.left_top() + egui::vec2(1.0, 1.0),
            egui::pos2(rect.left() + tab_w, body_top + 1.0),
        ),
        2.0,
        fill,
    );
    painter.rect_stroke(
        egui::Rect::from_min_max(
            rect.left_top() + egui::vec2(1.0, 1.0),
            egui::pos2(rect.left() + tab_w, body_top + 1.0),
        ),
        2.0,
        stroke,
        egui::StrokeKind::Middle,
    );
    // Body.
    let body = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 1.0, body_top),
        rect.right_bottom() - egui::vec2(1.0, 1.0),
    );
    painter.rect_filled(body, 2.0, fill);
    painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Middle);
}

/// Check whether the desktop portal exposes the interface used by rfd's
/// Linux folder picker. Calling rfd without this interface fails like a user
/// cancellation, so checking first lets us distinguish that case and use a
/// local fallback without opening a second dialog after a real cancellation.
///
/// The probe runs in-process over the session bus. It used to shell out to
/// `gdbus`, which the snap and its core22 base do not ship, so the probe
/// always failed there and fell through to a Tkinter picker that strict
/// confinement cannot run either (#206).
#[cfg(target_os = "linux")]
fn portal_file_chooser_available() -> bool {
    match portal_file_chooser_version() {
        Ok(version) => {
            log::debug!("XDG Desktop Portal FileChooser available (version {version})");
            true
        }
        Err(error) => {
            log::info!("XDG Desktop Portal FileChooser probe failed: {error}");
            false
        }
    }
}

/// Read `org.freedesktop.portal.FileChooser`'s `version` property. Succeeds
/// only if the portal service exists *and* implements the FileChooser
/// interface; D-Bus activation starts the portal if it is not yet running.
#[cfg(target_os = "linux")]
fn portal_file_chooser_version() -> zbus::Result<u32> {
    let connection = zbus::blocking::connection::Builder::session()?
        .method_timeout(std::time::Duration::from_secs(5))
        .build()?;
    let reply = connection.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.freedesktop.portal.FileChooser", "version"),
    )?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
    u32::try_from(value).map_err(zbus::Error::from)
}

#[cfg(target_os = "linux")]
fn path_from_picker_output(stdout: Vec<u8>) -> Option<PathBuf> {
    if stdout.is_empty() {
        None
    } else {
        // Python writes os.fsencode(path), so preserve arbitrary Unix path
        // bytes rather than requiring the selected directory to be UTF-8.
        Some(PathBuf::from(OsString::from_vec(stdout)))
    }
}

/// Use Python's Tk binding as a fallback file picker on Linux desktops where
/// xdg-desktop-portal is not available.
#[cfg(target_os = "linux")]
fn pick_file_with_tkinter(initial_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    const SCRIPT: &str = r#"
import os
import sys
import tkinter as tk
from tkinter import filedialog

root = tk.Tk()
root.withdraw()
try:
    options = {
        "title": "Open Markdown File",
        "parent": root,
        "filetypes": [
            ("Markdown", ("*.md", "*.markdown")),
            ("Text", "*.txt"),
            ("All Files", "*"),
        ],
    }
    if len(sys.argv) > 1 and os.path.isdir(sys.argv[1]):
        options["initialdir"] = sys.argv[1]
    selected = filedialog.askopenfilename(**options)
    if selected:
        sys.stdout.buffer.write(os.fsencode(selected))
finally:
    root.destroy()
"#;

    let mut command = Command::new("python3");
    command
        .arg("-c")
        .arg(SCRIPT)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped());
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        command.arg(directory);
    }

    let output = command
        .output()
        .map_err(|error| format!("Tkinter file picker could not start: {error}"))?;

    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if details.is_empty() {
            "Tkinter file picker exited with an error".to_string()
        } else {
            format!("Tkinter file picker failed: {details}")
        });
    }

    let selected = path_from_picker_output(output.stdout);
    if let Some(path) = &selected {
        if !path.is_file() {
            return Err(format!(
                "File picker returned a file that does not exist: {}",
                path.display()
            ));
        }
    }
    Ok(selected)
}

fn pick_file(initial_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut dialog = rfd::FileDialog::new()
        .add_filter("Markdown", &["md", "markdown"])
        .add_filter("Text", &["txt"])
        .add_filter("All Files", &["*"]);
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        dialog = dialog.set_directory(directory);
    }

    #[cfg(target_os = "linux")]
    {
        if portal_file_chooser_available() {
            return Ok(dialog.pick_file());
        }

        log::info!("XDG Desktop Portal FileChooser is unavailable; using the Tkinter file picker");
        pick_file_with_tkinter(initial_dir)
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(dialog.pick_file())
    }
}

/// Use Python's Tk binding as a fallback folder picker on Linux desktops where
/// xdg-desktop-portal is not available. The initial directory is passed as a
/// process argument, never interpolated into Python.
#[cfg(target_os = "linux")]
fn pick_folder_with_tkinter(initial_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    const SCRIPT: &str = r#"
import os
import sys
import tkinter as tk
from tkinter import filedialog

root = tk.Tk()
root.withdraw()
try:
    options = {"title": "Open Folder", "mustexist": True, "parent": root}
    if len(sys.argv) > 1 and os.path.isdir(sys.argv[1]):
        options["initialdir"] = sys.argv[1]
    selected = filedialog.askdirectory(**options)
    if selected:
        sys.stdout.buffer.write(os.fsencode(selected))
finally:
    root.destroy()
"#;

    let mut command = Command::new("python3");
    command
        .arg("-c")
        .arg(SCRIPT)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped());
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        command.arg(directory);
    }

    let output = command
        .output()
        .map_err(|error| format!("Tkinter folder picker could not start: {error}"))?;

    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if details.is_empty() {
            "Tkinter folder picker exited with an error".to_string()
        } else {
            format!("Tkinter folder picker failed: {details}")
        });
    }

    let selected = path_from_picker_output(output.stdout);
    if let Some(path) = &selected {
        if !path.is_dir() {
            return Err(format!(
                "Folder picker returned a directory that does not exist: {}",
                path.display()
            ));
        }
    }
    Ok(selected)
}

fn pick_folder(initial_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        dialog = dialog.set_directory(directory);
    }

    #[cfg(target_os = "linux")]
    {
        if portal_file_chooser_available() {
            return Ok(dialog.pick_folder());
        }

        log::info!(
            "XDG Desktop Portal FileChooser is unavailable; using the Tkinter folder picker"
        );
        pick_folder_with_tkinter(initial_dir)
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(dialog.pick_folder())
    }
}

/// Use Python's Tk binding as a fallback save dialog on Linux desktops where
/// xdg-desktop-portal is not available (devlog 181).
#[cfg(target_os = "linux")]
fn save_file_with_tkinter(
    initial_dir: Option<&Path>,
    file_name: &str,
    kind: SaveKind,
) -> Result<Option<PathBuf>, String> {
    const SCRIPT: &str = r#"
import os
import sys
import tkinter as tk
from tkinter import filedialog

root = tk.Tk()
root.withdraw()
try:
    options = {
        "title": sys.argv[2],
        "parent": root,
        "initialfile": sys.argv[1],
        "defaultextension": "." + sys.argv[4].split()[0],
        "filetypes": [(sys.argv[3], tuple("*." + ext for ext in sys.argv[4].split())), ("All Files", "*")],
    }
    if len(sys.argv) > 5 and os.path.isdir(sys.argv[5]):
        options["initialdir"] = sys.argv[5]
    selected = filedialog.asksaveasfilename(**options)
    if selected:
        sys.stdout.buffer.write(os.fsencode(selected))
finally:
    root.destroy()
"#;

    let mut command = Command::new("python3");
    command
        .arg("-c")
        .arg(SCRIPT)
        .arg(file_name)
        .arg(kind.title())
        .arg(kind.filter_name())
        .arg(kind.extensions().join(" "))
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped());
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        command.arg(directory);
    }
    let output = command
        .output()
        .map_err(|error| format!("Tkinter save dialog could not start: {error}"))?;
    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if details.is_empty() {
            "Tkinter save dialog exited with an error".to_string()
        } else {
            format!("Tkinter save dialog failed: {details}")
        });
    }
    Ok(path_from_picker_output(output.stdout))
}

/// What a save dialog asks for: an HTML page or a PDF (devlog 196).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveKind {
    Html,
    Pdf,
}

impl SaveKind {
    fn title(self) -> &'static str {
        match self {
            Self::Html => "Export as HTML",
            Self::Pdf => "Export as PDF",
        }
    }

    fn filter_name(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Pdf => "PDF",
        }
    }

    /// The extensions offered, the default first.
    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Html => &["html", "htm"],
            Self::Pdf => &["pdf"],
        }
    }
}

/// Ask where to save a file of `kind`, starting in `initial_dir` with
/// `file_name`.
fn pick_save_file(
    initial_dir: Option<&Path>,
    file_name: &str,
    kind: SaveKind,
) -> Result<Option<PathBuf>, String> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(kind.title())
        .set_file_name(file_name)
        .add_filter(kind.filter_name(), kind.extensions());
    if let Some(directory) = initial_dir.filter(|path| path.is_dir()) {
        dialog = dialog.set_directory(directory);
    }

    #[cfg(target_os = "linux")]
    {
        if portal_file_chooser_available() {
            return Ok(dialog.save_file());
        }

        log::info!("XDG Desktop Portal FileChooser is unavailable; using the Tkinter save dialog");
        save_file_with_tkinter(initial_dir, file_name, kind)
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(dialog.save_file())
    }
}

/// Display-zoom bounds and step, shared by keyboard, menu, and Ctrl+wheel
/// zooming. Steps are multiplicative so the perceived change stays uniform
/// across the whole range (like browsers and the lightbox already do).
const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;
const ZOOM_STEP: f32 = 1.25;

/// Where a zoom step keeps the reader (#375, devlog 191): the source byte of
/// the measured unit at the middle of the pane, how far the middle sits into
/// that unit, and the zoom the anchor waits for. Zoom is egui's zoom factor,
/// which applies a frame or two after it is set and changes the pane's height
/// in points (and its width, so the layout is measured again); kept as is,
/// the offset would keep the top line and lose the one being read.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ZoomAnchor {
    source: usize,
    into: f32,
    zoom: f32,
}

/// How far below the top of the pane Fold All leaves the heading the
/// reader was under: where a heading jump leaves one.
const FOLD_ALL_HEADING_INSET: f32 = 50.0;

/// The heading that still shows over heading `index` once every section is
/// folded: the first whose section holds it (itself when none does).
fn outermost_section(headers: &[Header], index: usize) -> Option<usize> {
    let start = headers.get(index)?.source_start;
    headers[..=index]
        .iter()
        .position(|header| header.section.contains(&start))
        .or(Some(index))
}

/// The unit holding content y `mid` among `units`, and how far `mid` is into
/// it: the first that spans it, else the first given.
fn middle_unit(
    units: &[egui_commonmark_extended::MeasuredBlock],
    mid: f32,
) -> Option<(usize, f32)> {
    units
        .iter()
        .find(|unit| unit.top <= mid && mid < unit.bottom)
        .or_else(|| units.first())
        .map(|unit| (unit.source.start, mid - unit.top))
}

/// The scroll anchor that puts the point `into` points down a unit at the
/// middle of a pane `pane_height` tall. A source anchor's `delta` is how far
/// the pane's top is below the unit's top, so the middle takes half the pane
/// off.
fn zoom_scroll_anchor(anchor: ZoomAnchor, pane_height: f32) -> ScrollAnchor {
    ScrollAnchor::Source {
        source: anchor.source,
        delta: anchor.into - pane_height / 2.0,
    }
}

/// One multiplicative zoom step applied to `current`, clamped to the app's
/// zoom bounds. Neutral, non-finite, or non-positive factors are no-ops —
/// egui reports `zoom_delta() == 1.0` on frames without a zoom gesture.
fn zoomed(current: f32, factor: f32) -> f32 {
    if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < 1e-3 {
        return current.clamp(ZOOM_MIN, ZOOM_MAX);
    }
    (current * factor).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// A recently opened file, for the welcome page's "Recent" list.
#[derive(Serialize, Deserialize, Clone)]
struct RecentEntry {
    path: PathBuf,
    /// Seconds since the Unix epoch when the file was last opened.
    last_opened: u64,
    /// Where the reader was when the file was last left (devlog 192);
    /// opening it again goes back there. `None` is the top, and what state
    /// written before devlog 192 holds.
    #[serde(default)]
    place: Option<ReadingPlace>,
}

/// A reading position that survives a new layout (devlog 192): the source
/// byte of the unit at the top of the pane and how far the pane's top is
/// below that unit's top, the `ScrollAnchor::Source` a live reload and
/// leaving Edit mode use.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct ReadingPlace {
    source: usize,
    delta: f32,
}

impl ReadingPlace {
    /// This place in `content`, which may have changed since it was taken:
    /// the source byte moved back to a character boundary, or `None` (the
    /// top) when the text is now shorter than that.
    fn within(self, content: &str) -> Option<ReadingPlace> {
        if self.source >= content.len() || !self.delta.is_finite() {
            return None;
        }
        let mut source = self.source;
        while !content.is_char_boundary(source) {
            source -= 1;
        }
        Some(ReadingPlace { source, ..self })
    }
}

/// A step of a tab's Back / Forward history (devlog 192): a document and
/// where the reader was in it (`None`: the top).
#[derive(Clone, Debug, PartialEq)]
struct HistoryEntry {
    path: PathBuf,
    place: Option<ReadingPlace>,
}

/// Current time in seconds since the Unix epoch (0 if the clock is before epoch).
fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Push a path to the front of the recent list, deduped and capped (most-recent first).
fn push_recent(list: &mut Vec<RecentEntry>, path: &Path, now: u64) {
    let place = list
        .iter()
        .find(|e| e.path.as_path() == path)
        .and_then(|e| e.place);
    list.retain(|e| e.path.as_path() != path);
    list.insert(
        0,
        RecentEntry {
            path: path.to_path_buf(),
            last_opened: now,
            place,
        },
    );
    list.truncate(RECENT_FILES_CAP);
}

/// Whether the outline panel is drawn: the outline is on and the active tab
/// (`has_headings`, `None` without one) has headings, or, without them, notes
/// link to it or mention it (`backlink_rows`), for "Linked from" alone
/// (devlog 207).
fn outline_panel_shown(
    show_outline: bool,
    has_headings: Option<bool>,
    backlink_rows: bool,
) -> bool {
    show_outline && has_headings.is_some_and(|headings| headings || backlink_rows)
}

/// The fold memory saved in the session state, without the documents that
/// no longer exist (devlog 206). A GVFS path is kept unchecked, as the note
/// walk leaves those alone: a network mount can be slow to answer.
fn restored_fold_memory(saved: Vec<fold_memory::FoldEntry>) -> fold_memory::FoldMemory {
    let mut memory = fold_memory::FoldMemory::from_saved(saved);
    memory.forget_missing(|path| is_gvfs_path(path) || path.exists());
    memory
}

/// The bookmarks saved in the session state, without the documents that no
/// longer exist (devlog 211), as `restored_fold_memory` keeps the folds.
fn restored_bookmarks(saved: Vec<bookmarks::BookmarkEntry>) -> bookmarks::BookmarkMemory {
    let mut memory = bookmarks::BookmarkMemory::from_saved(saved);
    memory.forget_missing(|path| is_gvfs_path(path) || path.exists());
    memory
}

/// How far below the pane's top a bookmark jump leaves the line: where a
/// heading jump leaves a heading.
const BOOKMARK_INSET: f32 = 50.0;

/// Folds across documents and restarts (devlog 200): remember the folds of
/// the documents `tabs` left, and give each newly loaded document the folds
/// remembered for it, before its first preview pass.
fn sync_folds(memory: &mut fold_memory::FoldMemory, tabs: &mut [Tab]) {
    for tab in tabs {
        for (path, states) in tab.take_left_folds() {
            memory.record(&path, &states);
        }
        if tab.folds_wanted {
            tab.folds_wanted = false;
            if let Some(states) = memory.get(&tab.path).filter(|_| tab.has_file()) {
                tab.cache.restore_fold_states(states.to_vec());
            }
        }
    }
}

/// Remember a tab's folds (devlog 200): those of the documents it left, and
/// of the one it shows.
fn remember_tab_folds(memory: &mut fold_memory::FoldMemory, tab: &mut Tab) {
    for (path, states) in tab.take_left_folds() {
        memory.record(&path, &states);
    }
    if let Some(states) = tab.folds_to_remember() {
        memory.record(&tab.path, states);
    }
}

/// Set the place of `left.path`'s recent entry, if it has one (devlog 192).
fn remember_place(list: &mut [RecentEntry], left: HistoryEntry) {
    if let Some(entry) = list.iter_mut().find(|entry| entry.path == left.path) {
        entry.place = left.place;
    }
}

fn push_recent_folder(folders: &mut Vec<PathBuf>, path: &Path) {
    folders.retain(|folder| folder != path);
    folders.insert(0, path.to_path_buf());
    folders.truncate(RECENT_FOLDERS_CAP);
}

/// The Explorer's root at startup: a folder given on the command line, even
/// after Close Folder; otherwise none if the folder was closed (#297), else
/// the folder of the document given on the command line (a file, or the
/// stdin document's pseudo path in the current directory), the saved root,
/// the first restored tab's folder, or the current directory.
fn initial_explorer_root(
    closed: bool,
    cli_folder: Option<&Path>,
    cli_file: Option<&Path>,
    saved_root: Option<PathBuf>,
    first_tab: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(folder) = cli_folder {
        return Some(folder.to_path_buf());
    }
    if closed {
        return None;
    }
    cli_file
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| saved_root.filter(|path| path.exists()))
        .or_else(|| first_tab.and_then(Path::parent).map(Path::to_path_buf))
        .or_else(|| std::env::current_dir().ok())
}

/// The Explorer's root at startup for `target`. Standard input leaves the
/// Explorer as a launch without a path does: on the saved folder, or empty
/// after Close Folder. Its tab's pseudo path lies in the current directory,
/// which would otherwise re-root the Explorer there (from `~`, the home
/// folder, scanned and saved as the folder).
fn startup_explorer_root(
    target: &StartupTarget,
    closed: bool,
    saved_root: Option<PathBuf>,
    first_tab: Option<&Path>,
) -> Option<PathBuf> {
    let (cli_folder, cli_file, first_tab) = match target {
        StartupTarget::Folder(folder) => (Some(folder.as_path()), None, first_tab),
        StartupTarget::File(path) => (None, Some(path.as_path()), first_tab),
        StartupTarget::Stdin(_) | StartupTarget::Url(_) => (None, None, None),
        StartupTarget::Session => (None, None, first_tab),
    };
    initial_explorer_root(closed, cli_folder, cli_file, saved_root, first_tab)
}

/// Format an epoch-seconds timestamp as a short relative time ("3m ago").
fn format_relative_time(epoch_secs: u64, now: u64) -> String {
    let diff = now.saturating_sub(epoch_secs);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 172_800 {
        "yesterday".to_string()
    } else if diff < 604_800 {
        format!("{}d ago", diff / 86_400)
    } else if diff < 2_592_000 {
        format!("{}w ago", diff / 604_800)
    } else {
        format!("{}mo ago", diff / 2_592_000)
    }
}

/// The tab bar shows when the user has not hidden it (#208), and always while
/// the active tab is in Edit mode: the bar carries the Preview|Edit toggle,
/// the unsaved-changes marker and the save confirmation.
fn tab_bar_visible(show_tab_bar: bool, active_tab_editing: bool) -> bool {
    show_tab_bar || active_tab_editing
}

/// Persisted state saved between sessions
#[derive(Serialize, Deserialize, Default)]
struct PersistedState {
    dark_mode: Option<bool>,
    zoom_level: Option<f32>,
    show_outline: Option<bool>,
    /// Tab bar visibility (#208). `None` (older state files) shows it.
    show_tab_bar: Option<bool>,
    /// Line numbers beside code blocks (devlog 189). `None` (older state
    /// files) leaves them off.
    code_line_numbers: Option<bool>,
    /// The code colour theme in dark and light mode (devlog 197): a bundled
    /// syntect theme or a `.tmTheme` file's stem. `None` is base16-ocean.
    code_theme_dark: Option<String>,
    code_theme_light: Option<String>,
    full_width_content: Option<bool>,
    math_scale: Option<f32>,
    /// Selection/highlight background color override, stored as premultiplied
    /// RGBA bytes (`Color32`'s canonical representation — see `Color32::r/g/b/a`
    /// and `Color32::from_rgba_premultiplied`). `None` = current theme default.
    highlight_color: Option<[u8; 4]>,
    /// Hyperlink text color override, same premultiplied-RGBA encoding as
    /// `highlight_color`. `None` = current theme default.
    link_color: Option<[u8; 4]>,
    /// Inline code background and text colour overrides (#389), same
    /// encoding. `None` = the theme's (a transparent background is allowed).
    code_bg_color: Option<[u8; 4]>,
    code_text_color: Option<[u8; 4]>,
    /// Preferred document body/heading font family name. `None` means use the
    /// auto-detected system sans-serif (see `system_fonts::setup_fonts`).
    selected_font_family: Option<String>,
    /// Disable egui's pixel-snapping for glyph positions (see
    /// `TessellationOptions::round_text_to_pixels`). Off by default, matching
    /// today's behavior; `Some(true)` trades a touch of sharpness for glyphs
    /// that no longer look unevenly spaced at fractional zoom levels.
    smooth_text_rendering: Option<bool>,
    /// Remote image policy (#289); `None` (older state) loads them.
    remote_images: Option<RemoteImages>,
    /// Which markdown viewer's font choices lead the font chains.
    font_preset: Option<FontPreset>,
    /// Shared text-size class; `None` keeps the Normal default.
    text_size_class: Option<TextSizeClass>,
    open_tabs: Option<Vec<PathBuf>>,
    active_tab: Option<usize>,
    // File explorer state
    show_explorer: Option<bool>,
    explorer_root: Option<PathBuf>,
    /// Missing in older sessions, which may infer a root from an open file.
    explorer_closed: Option<bool>,
    expanded_dirs: Option<Vec<PathBuf>>,
    explorer_sort_order: Option<SortOrder>,
    explorer_width: Option<f32>,
    outline_width: Option<f32>,
    /// Split mode's divider: the editor's share of the panes (devlog 216);
    /// `None` in older state.
    split_ratio: Option<f32>,
    recent_files: Option<Vec<RecentEntry>>,
    recent_folders: Option<Vec<PathBuf>>,
    /// The find bar's options (devlog 187); `None` in older state.
    search_options: Option<SearchOptions>,
    /// Folded headings and opened or closed `<details>` blocks per document
    /// (devlog 200), most recently used first; `None` in older state.
    fold_states: Option<Vec<fold_memory::FoldEntry>>,
    /// Bookmarked lines per document (devlog 211), most recently used
    /// first; `None` in older state.
    bookmarks: Option<Vec<bookmarks::BookmarkEntry>>,
}

fn restored_sidebar_width(width: Option<f32>, default: f32) -> f32 {
    width
        .filter(|width| width.is_finite())
        .map(|width| width.max(SIDEBAR_MIN_WIDTH))
        .unwrap_or(default)
}

/// The active tab's index among the tabs the session saves (`saved` true per
/// tab): the saved tabs before it. An unsaved active tab selects the next.
fn saved_tab_index(saved: impl Iterator<Item = bool>, active: usize) -> usize {
    saved.take(active).filter(|&saved| saved).count()
}

/// The widest a sidebar is drawn in a window `window` points wide with
/// `shown` sidebars open (devlog 148). The document keeps
/// `CONTENT_OPTIMAL_WIDTH`, or 60 % of a window narrower than 1000 pt, and
/// the open sidebars share the rest equally, each at least
/// `SIDEBAR_MIN_WIDTH`. A window of unknown width caps nothing.
#[cfg(test)]
fn sidebar_cap(window: f32, shown: usize) -> f32 {
    sidebar_cap_for(window, shown, false)
}

/// `sidebar_cap` for a document area that holds the Split editor too
/// (devlog 213): with `split`, the document keeps room for two columns of
/// `CONTENT_OPTIMAL_WIDTH` and the gap between them, still at most 60 % of
/// the window, so the sidebars give the two panes their room first.
fn sidebar_cap_for(window: f32, shown: usize, split: bool) -> f32 {
    if !(window.is_finite() && window > 0.0) {
        return f32::INFINITY;
    }
    let content = if split {
        2.0 * CONTENT_OPTIMAL_WIDTH + SPLIT_PANE_GAP
    } else {
        CONTENT_OPTIMAL_WIDTH
    };
    let content_min = content.min(0.6 * window);
    let room = (window - content_min).max(0.0);
    (room / shown.max(1) as f32).max(SIDEBAR_MIN_WIDTH)
}

/// A sidebar's width for one frame (devlog 148).
///
/// `explorer_width` and `outline_width` are the widths the user chose by
/// dragging a divider. A sidebar is drawn at its chosen width capped by
/// `sidebar_cap`, so a narrow window leaves the document its room and a wide
/// one gives the sidebar its chosen width back. Only a resize by the user
/// changes the chosen width.
#[derive(Clone, Copy, Debug)]
struct SidebarSizing {
    /// The width the sidebar is drawn at: the chosen width, capped.
    width: f32,
    /// The widest the user can drag it.
    cap: f32,
    /// The user resizes the panel this frame: drags its divider, lets go of
    /// it, or resizes it through an assistive technology.
    resizing: bool,
}

impl SidebarSizing {
    /// Size the sidebar panel `panel_id` for this frame. Call it before the
    /// panel is shown.
    fn begin(ctx: &egui::Context, panel_id: egui::Id, chosen: f32, cap: f32) -> Self {
        // egui's id for a panel's divider (`resize_widget_id` in its
        // `panel.rs`); `paint_sidebar_resize_affordance` reads it too.
        let resize_id = panel_id.with("__resize");
        let dragging = ctx
            .read_response(resize_id)
            .is_some_and(|response| response.dragged() || response.drag_stopped());
        let assistive = ctx.input(|input| {
            use egui::accesskit::Action;
            [Action::Increment, Action::Decrement, Action::SetValue]
                .into_iter()
                .any(|action| input.has_accesskit_action_request(resize_id, action))
        });
        let resizing = dragging || assistive;
        if !resizing {
            // egui draws a panel at the width it remembers from the last
            // frame and uses `default_size` only without one. Forgotten, the
            // panel follows `width` when the window or the other sidebar
            // changes, and is back at its chosen width once there is room.
            // While the user resizes, the remembered width stays: a screen
            // reader's step starts from it. Not `exact_size`: its one-point
            // range makes egui show a one-way resize cursor and tell
            // assistive technologies the divider cannot move.
            ctx.data_mut(|data| data.remove::<egui::PanelState>(panel_id));
        }
        Self {
            width: chosen.min(cap),
            cap,
            resizing,
        }
    }

    /// `panel` with this frame's width and drag range.
    fn size(self, panel: egui::Panel) -> egui::Panel {
        panel
            .default_size(self.width)
            .size_range(SIDEBAR_MIN_WIDTH..=self.cap)
    }

    /// The chosen width once the panel was drawn `drawn` wide. Only a resize
    /// by the user changes it: a narrow window draws the panel at its cap and
    /// a tiny one squeezes it further, and neither is the user's choice.
    fn chosen_after(self, chosen: f32, drawn: f32) -> f32 {
        if self.resizing && (drawn - self.width).abs() > 0.5 {
            drawn.max(SIDEBAR_MIN_WIDTH)
        } else {
            chosen
        }
    }
}

/// A pending scroll to a heading that has not been measured yet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingHeaderJump {
    /// The heading's source byte offset, which also keys its recorded
    /// position (`header_position_key`).
    source_start: usize,
    /// For the line-ratio fallback if the heading never records a position.
    line_number: usize,
}

impl PendingHeaderJump {
    fn new(header: &Header) -> Self {
        Self {
            source_start: header.source_start,
            line_number: header.line_number,
        }
    }
}

/// What the post-render step does with a pending heading jump.
#[derive(Debug, PartialEq)]
enum HeaderJumpStep {
    /// The heading's position is recorded: scroll there.
    ScrollTo(f32),
    /// The measured part has not reached the heading yet: keep measuring.
    Wait,
    /// The document is measured past the heading but no position was
    /// recorded: fall back to the line-ratio estimate.
    Estimate,
}

/// How far below the pane's top a heading jump leaves the heading.
const HEADER_JUMP_INSET: f32 = 50.0;

/// Decide a pending heading jump after a frame. `measured_source_end` is
/// `None` once the whole document is measured.
fn resolve_header_jump(
    position: Option<f32>,
    measured_source_end: Option<usize>,
    source_start: usize,
) -> HeaderJumpStep {
    match position {
        Some(y) => HeaderJumpStep::ScrollTo((y - HEADER_JUMP_INSET).max(0.0)),
        None if measured_source_end.is_some_and(|end| end <= source_start) => HeaderJumpStep::Wait,
        None => HeaderJumpStep::Estimate,
    }
}

/// The outline's reading line, in points below the top of the document pane
/// (devlog 145). It lies below the 50 pt a heading jump leaves above its
/// heading (`resolve_header_jump`), so the heading a click lands on becomes
/// the active one, with room for the 11 pt (at 16 px text) by which a
/// viewport slice that starts at a heading block can place the headings after
/// it lower than measured. The next heading is further down: even after an
/// empty section it sits at least 40 pt below the clicked one.
const OUTLINE_READING_LINE: f32 = 75.0;

/// How close to the end of the scroll range, in body-line heights, the outline
/// counts the view as at the bottom. The renderer pads the document end with
/// two body lines, and its first paint at the bottom adds them to the extent
/// again, so a heading jump that stopped at the measured bottom is left that
/// far above the new end. The third line absorbs rounding.
const OUTLINE_BOTTOM_BODY_LINES: f32 = 3.0;

/// Heading-position lookups `active_heading` may make in one frame. A binary
/// search over 15k headings needs 15; the rest absorbs headings without a
/// recorded position. A long run of those (an outline parsed from different
/// text than the rendered one) keeps the highlight instead of scanning.
const ACTIVE_HEADING_LOOKUPS: usize = 64;

/// A heading the reader jumped to (an outline click or a `#fragment` link).
/// The outline keeps it active until the reader scrolls: near the end of the
/// document the jump's scroll is clamped, and the reading-position rule would
/// pick a later heading than the one just chosen (devlog 145).
#[derive(Clone, Copy, Debug, PartialEq)]
struct JumpedHeader {
    /// Its `outline_headers` index.
    index: usize,
    /// The scroll offset the jump landed at, once no jump or scroll is
    /// pending any more.
    landed_at: Option<f32>,
}

/// Where a reload keeps the reader (devlog 157): the anchor the viewer gets,
/// and the text it was last taken from exactly.
#[derive(Clone, Debug, PartialEq)]
struct ReloadAnchor {
    anchor: ScrollAnchor,
    /// Set while the anchor sits where a reload could only guess, because
    /// the text under it was removed or rewritten: the text it was taken
    /// from and its place there. The next reload maps it from that text,
    /// not from the guess, so a file rewritten in stages (emptied first, or
    /// written in parts) brings the reader back to where they were.
    base: Option<AnchorBase>,
}

#[derive(Clone, Debug, PartialEq)]
struct AnchorBase {
    text: String,
    source: usize,
    delta: f32,
}

impl ReloadAnchor {
    /// Keep the end of the document at the bottom of the pane.
    fn end() -> Self {
        Self {
            anchor: ScrollAnchor::End,
            base: None,
        }
    }

    /// The unit at byte `source`, `delta` points above the top of the pane,
    /// mapped through `change`: exact on an unchanged line, or in the text a
    /// replaced line kept at its start or end (devlog 167). Otherwise where
    /// its text went, with `base` (the text it was taken from) kept to map
    /// from next time:
    /// - removed: what came after it at the top of the pane;
    /// - rewritten: the same distance into what replaced it, as the pixel
    ///   offset alone would keep it.
    fn mapped(
        change: &TextChange,
        source: usize,
        delta: f32,
        base: impl FnOnce() -> AnchorBase,
    ) -> Self {
        let mapped = change.map(source);
        // Exact also where a replaced line kept the text (devlog 167).
        if mapped.exact {
            return Self {
                anchor: ScrollAnchor::Source {
                    source: mapped.offset,
                    delta,
                },
                base: None,
            };
        }
        Self {
            anchor: ScrollAnchor::Source {
                source: mapped.offset,
                delta: if mapped.removed { 0.0 } else { delta },
            },
            base: Some(base()),
        }
    }
}

/// What the reading position says about the outline's active heading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ActiveHeading {
    /// No heading position is known: keep the current highlight.
    Unknown,
    /// The view is above the first heading: nothing is active.
    BeforeFirst,
    /// The section of this heading (an `outline_headers` index) is being read.
    At(usize),
}

/// The heading whose section is being read: the last heading whose recorded
/// top is at or above the reading line. A short final section never reaches
/// that line, so at the bottom (the view has left the top and at most
/// `bottom_slack` of scroll range is left) it is the last heading whose top
/// is in view.
///
/// `position(i)` is heading `i`'s recorded content y; positions grow with the
/// index, so a binary search finds the heading in O(log n) lookups. Only the
/// first `measured` headings can have one (progressive measurement), and the
/// viewport always lies in the measured part. A measured heading without a
/// position, which the renderer never drew as a heading, is skipped.
fn active_heading(
    measured: usize,
    position: impl Fn(usize) -> Option<f32>,
    scroll_offset: f32,
    viewport_height: f32,
    content_height: f32,
    bottom_slack: f32,
) -> ActiveHeading {
    let max_scroll = content_height - viewport_height;
    // A document that scrolls less than the slack must not start out with
    // its last heading active.
    let at_bottom = scroll_offset > 0.5 && scroll_offset + bottom_slack >= max_scroll;
    let line = scroll_offset
        + if at_bottom {
            viewport_height
        } else {
            OUTLINE_READING_LINE
        };
    let mut lookups = 0;
    let mut known = false;
    let mut found = None;
    // Invariant: every positioned heading before `lo` is at or above the
    // line, the last of them is `found`, and from `hi` on all are below it.
    let (mut lo, mut hi) = (0, measured);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        // The nearest positioned heading at or before `mid`.
        let mut probe = None;
        for i in (lo..=mid).rev() {
            if lookups == ACTIVE_HEADING_LOOKUPS {
                return ActiveHeading::Unknown;
            }
            lookups += 1;
            if let Some(y) = position(i) {
                probe = Some((i, y));
                break;
            }
        }
        match probe {
            Some((i, y)) if y > line => {
                known = true;
                hi = i;
            }
            Some((i, _)) => {
                known = true;
                found = Some(i);
                lo = mid + 1;
            }
            // Nothing in `lo..=mid` has a position: none of it can be active.
            None => lo = mid + 1,
        }
    }
    match found {
        Some(i) => ActiveHeading::At(i),
        None if known => ActiveHeading::BeforeFirst,
        None => ActiveHeading::Unknown,
    }
}

/// The outline row that shows heading `index`: its own row, or the row of the
/// collapsed ancestor hiding it. `visible` lists the shown headings in order.
/// Everything between a collapsed heading and a hidden descendant lies in the
/// collapsed subtree, so the last shown heading at or before `index` is that
/// ancestor.
fn outline_row_of(visible: &[usize], index: usize) -> Option<usize> {
    visible.partition_point(|&i| i <= index).checked_sub(1)
}

/// The outline scroll offset that shows row `row` of `rows` with one more row
/// beyond it, or `None` when the row is in view already. Rows are laid out
/// like `ScrollArea::show_rows` does: `height` tall, `step` apart. `offset`
/// and `view` are the outline's scroll offset and height.
fn outline_reveal_offset(
    row: usize,
    rows: usize,
    height: f32,
    step: f32,
    offset: f32,
    view: f32,
) -> Option<f32> {
    let top = row as f32 * step;
    let bottom = top + height;
    let target = if top < offset {
        top - step
    } else if bottom > offset + view {
        bottom + step - view
    } else {
        return None;
    };
    // Past the end, egui would spring the offset back (overscroll).
    let max_offset = (rows as f32 * step - (step - height) - view).max(0.0);
    Some(target.clamp(0.0, max_offset))
}

/// Blank rows the outline needs after its `rows` rows so that its content
/// still reaches the bottom of a `view` tall viewport scrolled to `offset`
/// (devlog 145). A collapse near the end otherwise leaves the content shorter
/// than offset + view: egui clamps the offset and every row slides down. Rows
/// are laid out as `ScrollArea::show_rows` does, `height` tall and `step`
/// apart, so `n` rows are `n * step - (step - height)` tall.
fn outline_hold_padding(offset: f32, view: f32, height: f32, step: f32, rows: usize) -> usize {
    let needed = ((offset + view + (step - height)) / step).ceil();
    if needed.is_finite() && needed > rows as f32 {
        needed as usize - rows
    } else {
        0
    }
}

/// Blank rows kept below the outline after a fold toggle collapsed headings,
/// so the rows stay where they were (devlog 145). It belongs to one tab and
/// the text the outline was parsed from, and `rows` only shrinks: scrolling
/// back up uses the blank rows up, and scrolling down cannot add more.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OutlineHold {
    tab: egui::Id,
    content_version: u64,
    rows: usize,
}

/// A find-bar jump to a match whose position may not be recorded yet
/// (devlog 130).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingSearchJump {
    /// The match's source byte offset: the renderer measures toward it.
    source_start: usize,
    /// For the line-ratio estimate when there is no measured layout.
    line_number: usize,
    /// The view was moved to the block holding the match. From then on the
    /// viewport slice lays the match out, so a missing position means the
    /// match has nothing to draw.
    located: bool,
}

impl PendingSearchJump {
    fn new(found: &SearchMatch) -> Self {
        Self {
            source_start: found.byte_start,
            line_number: found.line_number,
            located: false,
        }
    }
}

/// What the post-render step does with a pending find-bar jump.
#[derive(Debug, PartialEq)]
enum SearchJumpStep {
    /// The match's position is recorded: bring it into view.
    Reveal(f32),
    /// The measured part has not reached the match yet: keep measuring.
    Wait,
    /// The match's block is measured, but the match was not laid out this
    /// frame: scroll to that block (its top here), so the next frame's
    /// viewport slice lays the match out and records its position.
    Locate(f32),
    /// The block was brought into view and the match still has no position
    /// (a match with nothing to draw): leave the view at its block.
    Stop,
    /// There is no measured layout to search: use the line-ratio estimate.
    Estimate,
}

/// Decide a pending find-bar jump after a frame. `measured_source_end` is
/// `None` once the whole document is measured; `block_top` is the top of the
/// measured block holding the match.
fn resolve_search_jump(
    jump: PendingSearchJump,
    position: Option<f32>,
    measured_source_end: Option<usize>,
    block_top: Option<f32>,
) -> SearchJumpStep {
    if let Some(y) = position {
        return SearchJumpStep::Reveal(y);
    }
    if measured_source_end.is_some_and(|end| end <= jump.source_start) {
        return SearchJumpStep::Wait;
    }
    match block_top {
        _ if jump.located => SearchJumpStep::Stop,
        Some(top) => SearchJumpStep::Locate(top),
        None => SearchJumpStep::Estimate,
    }
}

/// Where a find-bar jump puts its target: about a third of the way down the
/// pane, so the lines before the match stay visible.
fn search_target_inset(viewport_height: f32) -> f32 {
    if viewport_height > 0.0 {
        viewport_height * 0.35
    } else {
        100.0
    }
}

/// The tab bar's labels for tabs titled `tabs[i].0` showing file
/// `tabs[i].1` (`None` for standard input): the title, and for titles
/// several tabs share, the end of the folder path that tells their files
/// apart, `README.md — api` beside `README.md — web` (devlog 175). Two tabs
/// on one file keep the bare title.
fn tab_labels(tabs: &[(String, Option<&Path>)]) -> Vec<String> {
    let folders = |path: Option<&Path>| -> Vec<String> {
        path.and_then(Path::parent)
            .map(|parent| {
                parent
                    .components()
                    .rev()
                    .filter_map(|part| match part {
                        std::path::Component::Normal(name) => {
                            Some(name.to_string_lossy().into_owned())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    tabs.iter()
        .map(|(title, path)| {
            let mine = folders(*path);
            let others: Vec<Vec<String>> = tabs
                .iter()
                .filter(|(other, other_path)| other == title && other_path != path)
                .map(|(_, other_path)| folders(*other_path))
                .collect();
            if others.is_empty() || mine.is_empty() {
                return title.clone();
            }
            // The fewest trailing folders no other tab of this title shares.
            let depth = (1..=mine.len())
                .find(|&depth| {
                    others
                        .iter()
                        .all(|other| other.get(..depth) != mine.get(..depth))
                })
                .unwrap_or(mine.len());
            let suffix: Vec<&str> = mine[..depth].iter().rev().map(String::as_str).collect();
            format!("{title} — {}", suffix.join("/"))
        })
        .collect()
}

/// The index of the character that holds byte `byte` of `text`, as egui's
/// text cursors count (devlog 175). A byte inside a character counts as
/// that character; one past the end, as the end.
fn byte_to_char_index(text: &str, byte: usize) -> usize {
    let mut end = byte.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].chars().count()
}

/// The byte where character `index` of `text` starts; the text's length for
/// an index at or past its end.
fn char_index_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// Each key pressed in a frame (repeats included, like `key_pressed`) with
/// the modifiers held when it went down. A shortcut must read these, not the
/// frame's `InputState::modifiers`: a chord pressed and released within one
/// frame (fast typing, or a tool such as xdotool) ends the frame with no
/// modifier held, and Ctrl+E would read as a bare E.
fn key_presses(events: &[egui::Event]) -> Vec<(egui::Key, egui::Modifiers)> {
    events
        .iter()
        .filter_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            _ => None,
        })
        .collect()
}

/// What a tab's context menu asks for its file (devlog 180).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabPathAction {
    OpenInEditor,
    RevealInFolder,
}

/// How long the top bar says where an export went.
const EXPORT_NOTICE: Duration = Duration::from_secs(8);

/// What File → Export as HTML…, Export as PDF… and Print… make (devlog 196).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportKind {
    Html,
    Pdf,
    Print,
}

impl ExportKind {
    /// The top bar's label while the export runs.
    fn running_label(self) -> &'static str {
        match self {
            Self::Html | Self::Pdf => "Exporting…",
            Self::Print => "Preparing to print…",
        }
    }

    /// The top bar's label once it is done, for the file `name`.
    fn done_label(self, name: &str) -> String {
        match self {
            Self::Html | Self::Pdf => format!("Exported to {name}"),
            Self::Print => "Opened in the browser to print".to_owned(),
        }
    }

    /// The thread's name.
    fn thread_name(self) -> &'static str {
        match self {
            Self::Html => "export-html",
            Self::Pdf => "export-pdf",
            Self::Print => "print-page",
        }
    }

    /// What the error bar says when the thread ends without an answer.
    fn stopped_message(self) -> &'static str {
        match self {
            Self::Html => "The HTML export stopped unexpectedly",
            Self::Pdf => "The PDF export stopped unexpectedly",
            Self::Print => "Preparing the page to print stopped unexpectedly",
        }
    }
}

/// The label of the count beside LIVE: "3 changes", or "2 of 3" while the
/// reader is on the second (devlog 171).
fn change_count_label(count: usize, current: Option<usize>) -> String {
    match current {
        Some(index) => format!("{} of {count}", index + 1),
        None if count == 1 => "1 change".to_owned(),
        None => format!("{count} changes"),
    }
}

/// Where a jump to the change `mark` lands (devlog 169): its first
/// character that is not whitespace, since a code line's or a list item's
/// unit starts at its text, not at the line's indentation. A removal (an
/// empty mark) lands where the text went.
fn change_target(content: &str, mark: &std::ops::Range<usize>) -> usize {
    let start = mark.start.min(content.len());
    let end = mark.end.clamp(start, content.len());
    content
        .get(start..end)
        .and_then(|text| text.char_indices().find(|(_, c)| !c.is_whitespace()))
        .map_or(start, |(at, _)| start + at)
}

/// The change to jump to from the unit on the reading line, whose source is
/// `current` (devlog 169): forward, the first target at or after its end;
/// backward, the last one before its start. Both wrap around, as the find
/// bar does. `targets` are in document order.
fn next_change(targets: &[usize], current: std::ops::Range<usize>, forward: bool) -> Option<usize> {
    if forward {
        targets
            .iter()
            .copied()
            .find(|&target| target >= current.end)
            .or_else(|| targets.first().copied())
    } else {
        targets
            .iter()
            .rev()
            .copied()
            .find(|&target| target < current.start)
            .or_else(|| targets.last().copied())
    }
}

/// Which outline headings' own text a change touched (devlog 169): from a
/// heading's line to the next heading's, of any level, so a change in a
/// subsection marks the subsection and not its parent. A removal (an empty
/// mark) counts in the text it lies in.
fn changed_headers(headers: &[Header], marks: &[std::ops::Range<usize>], len: usize) -> Vec<bool> {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| {
            let start = header.section.start;
            let end = headers
                .get(index + 1)
                .map_or(len, |next| next.section.start);
            marks.iter().any(|mark| {
                if mark.is_empty() {
                    (start..end).contains(&mark.start)
                } else {
                    mark.start < end && mark.end > start
                }
            })
        })
        .collect()
}

/// What the post-render step does with a pending jump to a change.
#[derive(Debug, PartialEq)]
enum ChangeJumpStep {
    /// The change's unit is measured: bring its top to the reading line.
    Reveal(f32),
    /// The measured part has not reached the change yet: keep measuring.
    Wait,
    /// Measured, with no position: leave the view where it is.
    Stop,
}

/// Decide a pending jump to the change at `target` after a frame (devlog
/// 169). `unit_top` is `CommonMarkCache::measured_unit_top` for it;
/// `measured_source_end` is `None` once the whole document is measured.
fn resolve_change_jump(
    target: usize,
    unit_top: Option<f32>,
    measured_source_end: Option<usize>,
) -> ChangeJumpStep {
    match unit_top {
        Some(top) => ChangeJumpStep::Reveal(top),
        None if measured_source_end.is_some_and(|end| end <= target) => ChangeJumpStep::Wait,
        None => ChangeJumpStep::Stop,
    }
}

/// How many times a change or footnote jump asks for its offset again
/// while the view is clamped short of it.
const CHANGE_JUMP_REVEALS: u8 = 4;

/// Whether a jump that wants offset `want` has landed at `offset`: there,
/// or clamped where the last request left it too (the end of the document),
/// or out of requests. Else the reveal state to keep for the next request:
/// the offset now and the requests so far.
fn change_jump_landing(
    want: f32,
    offset: f32,
    last: Option<(f32, u8)>,
) -> (bool, Option<(f32, u8)>) {
    if (want - offset).abs() <= 0.5 {
        return (true, None);
    }
    match last {
        Some((before, _)) if (offset - before).abs() <= 0.5 => (true, None),
        Some((_, tries)) if tries >= CHANGE_JUMP_REVEALS => (true, None),
        Some((_, tries)) => (false, Some((offset, tries + 1))),
        None => (false, Some((offset, 1))),
    }
}

/// Represents a markdown header for the outline
#[derive(Clone)]
struct Header {
    level: u8,
    title: String,
    /// Byte offset of the heading's Start event. The renderer records the
    /// position under the same source-stable key, independent of formatting.
    source_start: usize,
    line_number: usize,
    /// The heading's section in the parsed text: from the start of its line
    /// to the start of the line of the next heading of the same or a higher
    /// level, or to the end of the text. "Copy Section as Markdown" copies
    /// it (devlog 146).
    section: std::ops::Range<usize>,
    /// The heading's `#fragment` anchor as GitHub and the HTML export make
    /// it: its explicit `{#id}`, or the slug of its text with `-1`, `-2` …
    /// after a repeat (`heading_slug::HeadingAnchors`, devlog 188). Empty for
    /// a heading built by hand in a test: fragments then fall back to the
    /// title's slug.
    anchor: String,
}

/// Result of parsing markdown headers
struct ParsedHeaders {
    /// Document title (first h1, if any)
    document_title: Option<String>,
    /// Outline headers (excludes the first h1)
    outline_headers: Vec<Header>,
}

/// A single match in a tab's content, identified by byte range and 1-based line number
#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchMatch {
    byte_start: usize,
    byte_end: usize,
    line_number: usize,
}

/// Per-frame return from `render_search_bar`
#[derive(Default)]
struct SearchBarOutcome {
    close_requested: bool,
    prev_clicked: bool,
    next_clicked: bool,
}

/// App-level search state — only one find bar is visible at a time
#[derive(Default)]
struct SearchState {
    is_open: bool,
    query: String,
    /// Shadow copy of `query` used to detect changes across frames
    last_query: String,
    /// Tab index the cached matches were built for; `None` forces rebuild
    last_tab: Option<usize>,
    /// Set after Ctrl+F so the text input is focused next frame
    focus_requested: bool,
    /// Index into the active tab's `search_matches`
    active_match_index: usize,
    /// Match letters as typed, not folded (devlog 187). Alt+C or "Aa".
    case_sensitive: bool,
    /// Only matches with no letter, digit or `_` either side. Alt+W or "ab".
    whole_word: bool,
    /// The query is a regular expression (the `regex` crate). Alt+R or ".*".
    regex: bool,
    /// The options the cached matches were built with.
    last_options: SearchOptions,
    /// Why the query is no regular expression, with the regex option on;
    /// set with the matches. The field shows red and nothing is found.
    pattern_error: Option<String>,
}

impl SearchState {
    /// The find bar's options as one value.
    fn options(&self) -> SearchOptions {
        SearchOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }

    /// Flip the option `key` names (C, W or R), as Alt+key does.
    fn toggle_option(&mut self, key: egui::Key) -> bool {
        let flag = match key {
            egui::Key::C => &mut self.case_sensitive,
            egui::Key::W => &mut self.whole_word,
            egui::Key::R => &mut self.regex,
            _ => return false,
        };
        *flag = !*flag;
        true
    }
}

/// How the find bar matches its query (devlog 187); kept across runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct SearchOptions {
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
}

/// How many matching files the quick-open palette lists (devlog 158).
const QUICK_OPEN_ROWS: usize = 50;

/// One file the quick-open palette can offer (devlog 158).
#[derive(Clone, Debug)]
struct QuickOpenEntry {
    path: PathBuf,
    /// The file name, the row's title.
    name: String,
    /// The folder shown after the name: relative to the Explorer's root, or
    /// the whole parent path for a file outside it.
    folder: String,
    /// The path relative to the root, or the whole path for a file outside
    /// it: `folder`, a separator, then `name`.
    shown_path: String,
    /// `name`, lower-cased, as characters.
    name_lower: Vec<char>,
    /// `shown_path`, lower-cased.
    path_lower: Vec<char>,
}

impl QuickOpenEntry {
    fn new(path: PathBuf, root: Option<&Path>) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let relative = root.and_then(|root| path.strip_prefix(root).ok());
        let folder = match relative {
            Some(rel) => rel
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let shown_path = relative.unwrap_or(&path).to_string_lossy().into_owned();
        Self {
            name_lower: lowered(&name).0,
            path_lower: lowered(&shown_path).0,
            path,
            name,
            folder,
            shown_path,
        }
    }

    /// The letters `query` (lower-cased characters) matched, for the row:
    /// in the name when it matches there, as `quick_open_rank` ranks it,
    /// else in the folder and the name of the path (devlog 166).
    fn marks(&self, query: &[char]) -> RowMarks {
        if let Some(name) = marked_ranges(query, &self.name) {
            return RowMarks {
                title: name,
                detail: Vec::new(),
            };
        }
        let mut marks = RowMarks::default();
        let Some(ranges) = marked_ranges(query, &self.shown_path) else {
            return marks;
        };
        // `shown_path` is `folder`, a separator and `name`; a match on the
        // separator marks nothing.
        let name_start = self
            .shown_path
            .ends_with(&self.name)
            .then(|| self.shown_path.len() - self.name.len());
        for range in ranges {
            if range.end <= self.folder.len() && self.shown_path.starts_with(&self.folder) {
                marks.detail.push(range);
            } else if let Some(start) = name_start.filter(|&start| range.start >= start) {
                marks.title.push(range.start - start..range.end - start);
            }
        }
        marks
    }
}

/// The byte ranges a quick-open row draws in the mark colour: in its title
/// (a file name or a heading) and its detail (the folder), each sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RowMarks {
    title: Vec<std::ops::Range<usize>>,
    detail: Vec<std::ops::Range<usize>>,
}

/// `text` lower-cased as characters, and for each of them the byte range of
/// the character of `text` it came from. One character may lower-case to
/// more than one (`İ` to `i̇`), so the two do not line up by index.
fn lowered(text: &str) -> (Vec<char>, Vec<std::ops::Range<usize>>) {
    let mut chars = Vec::with_capacity(text.len());
    let mut sources = Vec::with_capacity(text.len());
    for (at, original) in text.char_indices() {
        for lower in original.to_lowercase() {
            chars.push(lower);
            sources.push(at..at + original.len_utf8());
        }
    }
    (chars, sources)
}

/// The byte ranges of `text` whose characters the best alignment of `query`
/// (lower-cased characters) takes, one per character, or `None` if `query`
/// does not match.
fn marked_ranges(query: &[char], text: &str) -> Option<Vec<std::ops::Range<usize>>> {
    let (chars, sources) = lowered(text);
    let (_, positions) = fuzzy_match(query, &chars)?;
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for position in positions {
        let source = sources[position].clone();
        match ranges.last_mut() {
            // Two lower-cased characters of one original character.
            Some(last) if last.end > source.start => last.end = last.end.max(source.end),
            _ => ranges.push(source),
        }
    }
    Some(ranges)
}

/// The palette's files: recent files first, then the folder's notes, each
/// path once.
fn quick_open_entries(
    root: Option<&Path>,
    recent: &[PathBuf],
    notes: &[PathBuf],
) -> Vec<QuickOpenEntry> {
    let mut seen = HashSet::new();
    recent
        .iter()
        .chain(notes)
        .filter(|path| seen.insert((*path).clone()))
        .map(|path| QuickOpenEntry::new(path.clone(), root))
        .collect()
}

/// How well `query` matches `text` as a subsequence (both lower-cased), or
/// `None` if it does not. Each matched character scores 1, more at the start
/// of `text` or after a separator, more again right after the previous
/// matched character; a gap between two matched characters costs its length,
/// at most 10. The best alignment counts, so "rd" in "red-dog" pairs the two
/// word starts rather than the first `d`.
fn fuzzy_score(query: &[char], text: &[char]) -> Option<i32> {
    fuzzy_match(query, text).map(|(score, _)| score)
}

/// [`fuzzy_score`] and the positions in `text` of the alignment that scores
/// it, one per character of `query`, ascending (devlog 166). Each step keeps
/// the earlier position its best score came from; on a tie the nearer one,
/// so the marked letters sit together.
fn fuzzy_match(query: &[char], text: &[char]) -> Option<(i32, Vec<usize>)> {
    const NONE: i32 = i32::MIN / 2;
    const MAX_GAP: usize = 10;
    let is_separator = |c: char| matches!(c, '/' | '\\' | '-' | '_' | ' ' | '.');
    let bonus = |j: usize| -> i32 {
        if j == 0 || is_separator(text[j - 1]) {
            9
        } else {
            1
        }
    };
    let first = *query.first()?;
    // best[j]: the best score of the query so far with its last character at j.
    let mut best: Vec<i32> = (0..text.len())
        .map(|j| if text[j] == first { bonus(j) } else { NONE })
        .collect();
    // from[i][j]: where query character i (from the second on) at j found
    // the previous character.
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(query.len().saturating_sub(1));
    for &wanted in &query[1..] {
        let mut next = vec![NONE; text.len()];
        let mut step_from = vec![0; text.len()];
        // The best earlier score more than MAX_GAP characters back, and where.
        let mut far = NONE;
        let mut far_at = 0;
        for j in 0..text.len() {
            if j > MAX_GAP && best[j - MAX_GAP - 1] > far {
                far = best[j - MAX_GAP - 1];
                far_at = j - MAX_GAP - 1;
            }
            if text[j] != wanted {
                continue;
            }
            let (mut score, mut score_from) = if far > NONE {
                (far - MAX_GAP as i32, far_at)
            } else {
                (NONE, 0)
            };
            let near = j.saturating_sub(MAX_GAP);
            for (k, &earlier) in best.iter().enumerate().take(j).skip(near) {
                if earlier > NONE {
                    let step = if k + 1 == j { 5 } else { -((j - k - 1) as i32) };
                    if earlier + step >= score {
                        score = earlier + step;
                        score_from = k;
                    }
                }
            }
            if score > NONE {
                next[j] = score + bonus(j);
                step_from[j] = score_from;
            }
        }
        best = next;
        from.push(step_from);
    }
    let (end, score) = best
        .into_iter()
        .enumerate()
        .filter(|&(_, score)| score > NONE)
        .max_by_key(|&(_, score)| score)?;
    let mut positions = vec![end; query.len()];
    for i in (0..from.len()).rev() {
        positions[i] = from[i][positions[i + 1]];
    }
    Some((score, positions))
}

/// The entries matching `query`, best first: a match in the file name before
/// one in the path, then by score, then the shorter name, then the path. An
/// empty query keeps the entries' order (devlog 158).
fn quick_open_rank(query: &str, entries: &[QuickOpenEntry]) -> Vec<usize> {
    let query = quick_open_query_chars(query);
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let mut scored: Vec<(bool, i32, usize, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            if let Some(score) = fuzzy_score(&query, &entry.name_lower) {
                Some((true, score, entry.name_lower.len(), index))
            } else {
                fuzzy_score(&query, &entry.path_lower)
                    .map(|score| (false, score, entry.name_lower.len(), index))
            }
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.cmp(&a.1))
            .then(a.2.cmp(&b.2))
            .then_with(|| entries[a.3].path_lower.cmp(&entries[b.3].path_lower))
    });
    scored.into_iter().map(|(_, _, _, index)| index).collect()
}

/// The query as the matcher takes it: lower-cased, without whitespace.
fn quick_open_query_chars(query: &str) -> Vec<char> {
    query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The heading query of a palette query that starts with `#`, or `None`
/// for a file query (devlog 166).
fn heading_query(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix('#')
}

/// A file larger than this is left out of the heading index.
const HEADING_SCAN_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// A heading the quick-open palette can go to (devlog 166).
#[derive(Clone, Debug, PartialEq, Eq)]
struct IndexedHeading {
    level: u8,
    title: String,
    /// The heading's position in the file's `outline_headers`.
    index: usize,
}

/// One file's headings, and the length and modification time of the file
/// they were read from.
#[derive(Debug)]
struct IndexedFile {
    modified: Option<std::time::SystemTime>,
    len: u64,
    headings: Vec<IndexedHeading>,
}

/// The heading index: each file's headings by path.
type HeadingFiles = HashMap<PathBuf, Arc<IndexedFile>>;

/// The headings of `paths`, as the outline lists them. A file `previous`
/// read at the same length and modification time keeps its headings
/// unread; others are read and parsed. Files that cannot be read, and files
/// over `HEADING_SCAN_MAX_BYTES`, are left out. Runs on the `heading-scan`
/// thread.
fn scan_headings(paths: &[PathBuf], previous: &HeadingFiles) -> HeadingFiles {
    let mut files = HashMap::with_capacity(paths.len());
    for path in paths {
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > HEADING_SCAN_MAX_BYTES {
            continue;
        }
        let modified = meta.modified().ok();
        if let Some(known) = previous.get(path) {
            if modified.is_some() && known.modified == modified && known.len == meta.len() {
                files.insert(path.clone(), Arc::clone(known));
                continue;
            }
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        let headings = parse_headers(&String::from_utf8_lossy(&bytes))
            .outline_headers
            .into_iter()
            .enumerate()
            .map(|(index, header)| IndexedHeading {
                level: header.level,
                title: header.title,
                index,
            })
            .collect();
        files.insert(
            path.clone(),
            Arc::new(IndexedFile {
                modified,
                len: meta.len(),
                headings,
            }),
        );
    }
    files
}

/// One heading row of the palette.
#[derive(Clone, Debug)]
struct QuickOpenHeading {
    path: PathBuf,
    title: String,
    /// The heading's position in the file's `outline_headers`.
    index: usize,
    /// `title`, lower-cased, as characters.
    title_lower: Vec<char>,
    /// The file's name and folder, shown after the title.
    detail: Arc<str>,
}

/// The palette's headings: the current document's first, in document
/// order, then every other file's, by path.
fn quick_open_headings(
    root: Option<&Path>,
    current: Option<&Path>,
    files: &HeadingFiles,
) -> Vec<QuickOpenHeading> {
    let mut paths: Vec<&PathBuf> = files.keys().collect();
    paths.sort_by_key(|path| (Some(path.as_path()) != current, *path));
    let mut headings = Vec::new();
    for path in paths {
        let file = &files[path];
        if file.headings.is_empty() {
            continue;
        }
        let entry = QuickOpenEntry::new(path.clone(), root);
        let detail: Arc<str> = if entry.folder.is_empty() {
            entry.name.into()
        } else {
            format!("{} \u{b7} {}", entry.name, entry.folder).into()
        };
        for heading in &file.headings {
            headings.push(QuickOpenHeading {
                path: path.clone(),
                title: heading.title.clone(),
                index: heading.index,
                title_lower: lowered(&heading.title).0,
                detail: Arc::clone(&detail),
            });
        }
    }
    headings
}

/// The headings matching `query`, best first: by score, then the shorter
/// title, then the given order. An empty query keeps the given order.
fn quick_open_heading_rank(query: &str, headings: &[QuickOpenHeading]) -> Vec<usize> {
    let query = quick_open_query_chars(query);
    if query.is_empty() {
        return (0..headings.len()).collect();
    }
    let mut scored: Vec<(i32, usize, usize)> = headings
        .iter()
        .enumerate()
        .filter_map(|(index, heading)| {
            fuzzy_score(&query, &heading.title_lower)
                .map(|score| (score, heading.title_lower.len(), index))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    scored.into_iter().map(|(_, _, index)| index).collect()
}

/// What a heading index was read for: it is read again when any of these
/// changes, so a file edited since the palette last opened shows its new
/// headings.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeadingScanKey {
    root: Option<PathBuf>,
    tree_version: u64,
    /// `QuickOpenState::openings` when it was read.
    opening: u64,
    current: Option<PathBuf>,
}

struct HeadingIndex {
    key: HeadingScanKey,
    files: HeadingFiles,
}

/// A `heading-scan` thread in flight.
struct PendingHeadingScan {
    key: HeadingScanKey,
    receiver: Receiver<HeadingFiles>,
}

/// Where a palette row leads.
#[derive(Clone, Debug, PartialEq, Eq)]
enum QuickOpenTarget {
    File(PathBuf),
    /// A heading: its file, its position in the file's outline when the
    /// index read it, and its title, which finds it if the file changed.
    Heading {
        path: PathBuf,
        index: usize,
        title: String,
    },
}

/// Append `text` to `job`, the bytes in `marks` (sorted, on character
/// boundaries) in `mark` colour and underlined, the rest in `format`.
fn append_marked(
    job: &mut egui::text::LayoutJob,
    text: &str,
    leading_space: f32,
    marks: &[std::ops::Range<usize>],
    format: egui::TextFormat,
    mark: egui::Color32,
) {
    let marked = egui::TextFormat {
        color: mark,
        underline: egui::Stroke::new(1.0, mark),
        ..format.clone()
    };
    let mut leading_space = leading_space;
    let mut at = 0;
    let mut push = |job: &mut egui::text::LayoutJob, range: std::ops::Range<usize>, format| {
        if !range.is_empty() {
            job.append(&text[range], leading_space, format);
            leading_space = 0.0;
        }
    };
    for range in marks {
        let range = range.start.max(at).min(text.len())..range.end.min(text.len());
        if range.is_empty()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            continue;
        }
        push(job, at..range.start, format.clone());
        push(job, range.clone(), marked.clone());
        at = range.end;
    }
    push(job, at..text.len(), format);
}

/// The quick-open palette (Ctrl+P, devlog 158).
#[derive(Default)]
struct QuickOpenState {
    is_open: bool,
    query: String,
    /// Row selected among the ranked matches.
    selected: usize,
    /// Set when the palette opens, so its text field takes the focus.
    focus_requested: bool,
    /// The keyboard moved the selection: scroll it into view.
    scroll_to_selected: bool,
    entries: Vec<QuickOpenEntry>,
    /// The root and `tree_version` the entries were built from.
    entries_key: Option<(Option<PathBuf>, u64)>,
    /// Indices into `entries`, best match first.
    ranked: Vec<usize>,
    /// The query `ranked` was computed for; `None` forces a ranking.
    ranked_query: Option<String>,
    /// The marked letters of the first `QUICK_OPEN_ROWS` rows of `ranked`.
    marks: Vec<RowMarks>,
    /// `ranked` indexes `headings`, not `entries`: the query starts with
    /// `#` (devlog 166).
    heading_mode: bool,
    headings: Vec<QuickOpenHeading>,
    /// The `heading_index_version` the headings were built from.
    headings_key: Option<u64>,
    heading_index: Option<HeadingIndex>,
    /// Bumped when a heading index lands.
    heading_index_version: u64,
    pending_heading_scan: Option<PendingHeadingScan>,
    /// Bumped each time the palette opens.
    openings: u64,
}

impl QuickOpenState {
    /// How many rows the palette shows.
    fn rows(&self) -> usize {
        self.ranked.len().min(QUICK_OPEN_ROWS)
    }

    /// Row `row`'s title and detail.
    fn row_text(&self, row: usize) -> Option<(&str, &str)> {
        let index = *self.ranked.get(row)?;
        if self.heading_mode {
            let heading = self.headings.get(index)?;
            Some((&heading.title, &heading.detail))
        } else {
            let entry = self.entries.get(index)?;
            Some((&entry.name, &entry.folder))
        }
    }

    /// Where row `row` leads.
    fn target(&self, row: usize) -> Option<QuickOpenTarget> {
        let index = *self.ranked.get(row)?;
        if self.heading_mode {
            let heading = self.headings.get(index)?;
            Some(QuickOpenTarget::Heading {
                path: heading.path.clone(),
                index: heading.index,
                title: heading.title.clone(),
            })
        } else {
            let entry = self.entries.get(index)?;
            Some(QuickOpenTarget::File(entry.path.clone()))
        }
    }

    /// Rank the rows for the query, and mark the letters of those shown.
    fn rank(&mut self) {
        let query = self.query.clone();
        self.heading_mode = heading_query(&query).is_some();
        if let Some(text) = heading_query(&query) {
            self.ranked = quick_open_heading_rank(text, &self.headings);
        } else {
            self.ranked = quick_open_rank(&query, &self.entries);
        }
        let chars = quick_open_query_chars(heading_query(&query).unwrap_or(&query));
        self.marks = (0..self.rows())
            .map(|row| {
                let index = self.ranked[row];
                if chars.is_empty() {
                    RowMarks::default()
                } else if self.heading_mode {
                    RowMarks {
                        title: marked_ranges(&chars, &self.headings[index].title)
                            .unwrap_or_default(),
                        detail: Vec::new(),
                    }
                } else {
                    self.entries[index].marks(&chars)
                }
            })
            .collect();
        self.ranked_query = Some(query);
        self.selected = 0;
    }
}

/// What the palette asks for, applied after it is drawn.
enum QuickOpenAction {
    Close,
    Open {
        target: QuickOpenTarget,
        new_tab: bool,
    },
}

/// Action from file explorer interaction
#[derive(Default)]
struct ExplorerAction {
    /// File selected with the primary mouse button. The caller decides whether
    /// it replaces the active document or opens a tab from the Ctrl modifier.
    file_to_open: Option<PathBuf>,
    /// File to close (middle-click on open file)
    file_to_close: Option<PathBuf>,
    /// Directory to toggle expansion (deferred to avoid clone)
    dir_to_toggle: Option<PathBuf>,
}

/// What md-viewer does with images that would be fetched over the network
/// (#289). Local and `data:` images always load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
enum RemoteImages {
    /// Load them as the document is shown, as before #289.
    #[default]
    Load,
    /// Show placeholders, and a bar per document offering to load them.
    Ask,
    /// Show placeholders only.
    Block,
}

impl RemoteImages {
    const ALL: [RemoteImages; 3] = [Self::Load, Self::Ask, Self::Block];

    fn label(self) -> &'static str {
        match self {
            Self::Load => "Load automatically",
            Self::Ask => "Ask per document",
            Self::Block => "Block",
        }
    }

    /// Whether the renderer may fetch remote images for a tab whose
    /// "Load images" was clicked (`allowed_for_tab`).
    fn allows(self, allowed_for_tab: bool) -> bool {
        match self {
            Self::Load => true,
            Self::Ask => allowed_for_tab,
            Self::Block => false,
        }
    }
}

/// Sort order for file explorer
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum SortOrder {
    #[default]
    NameAsc,
    NameDesc,
    DateAsc,
    DateDesc,
}

impl SortOrder {
    fn label(&self) -> &'static str {
        match self {
            SortOrder::NameAsc => "Name A-Z",
            SortOrder::NameDesc => "Name Z-A",
            SortOrder::DateAsc => "Oldest First",
            SortOrder::DateDesc => "Newest First",
        }
    }
}

/// A node in the file explorer tree
#[derive(Clone)]
enum FileTreeNode {
    File {
        path: PathBuf,
        name: String,
        modified: Option<std::time::SystemTime>,
    },
    Directory {
        path: PathBuf,
        name: String,
        modified: Option<std::time::SystemTime>,
        /// None = not yet loaded, Some = loaded (may be empty)
        children: Option<Vec<FileTreeNode>>,
    },
}

impl FileTreeNode {
    fn name(&self) -> &str {
        match self {
            FileTreeNode::File { name, .. } => name,
            FileTreeNode::Directory { name, .. } => name,
        }
    }

    fn modified(&self) -> Option<std::time::SystemTime> {
        match self {
            FileTreeNode::File { modified, .. } => *modified,
            FileTreeNode::Directory { modified, .. } => *modified,
        }
    }

    fn is_directory(&self) -> bool {
        matches!(self, FileTreeNode::Directory { .. })
    }
}

struct ExplorerScanResult {
    root: PathBuf,
    sort_order: SortOrder,
    tree: Vec<FileTreeNode>,
    bulk_expansion: Option<(HashSet<PathBuf>, bool)>,
}

struct PendingExplorerScan {
    receiver: Receiver<ExplorerScanResult>,
    expands_all: bool,
    discarded: bool,
}

/// How many directory entries (files and folders, hidden ones included) a
/// walk of the Explorer's folder for wikilink notes reads before it stops
/// (devlog 149). A vault is far smaller; a home folder is not.
const NOTE_WALK_BUDGET: usize = 50_000;

/// Every note under the Explorer's folder, so that a wikilink finds notes in
/// folders the Explorer has not loaded (devlog 149). Walked on a background
/// thread the first time a document needs it (`request_folder_notes`).
struct FolderNotes {
    /// The folder walked.
    root: PathBuf,
    /// The notes, sorted by path.
    notes: Vec<PathBuf>,
    /// Indices into `notes` by lower-cased file name.
    by_name: HashMap<String, Vec<usize>>,
    /// Directory entries read.
    entries_read: usize,
    /// The walk ran out of budget before it read every folder.
    truncated: bool,
    /// Notes or folders were added or removed, or the Explorer refreshed,
    /// since the walk: a note it does not list may exist, so the next note
    /// that is not found walks again.
    stale: bool,
}

/// A walk for [`FolderNotes`] in flight.
struct PendingNoteWalk {
    root: PathBuf,
    receiver: Receiver<FolderNotes>,
    /// Refresh was pressed while it ran: its list starts stale.
    stale: bool,
    /// What the watcher reported under the root while it ran. When the walk
    /// lands, these are compared with its list: a note created or removed
    /// makes the list stale, an edited note does not. Without a list to
    /// compare with, an agent rewriting the open note made every walk land
    /// stale and the next miss walk again.
    changed: Vec<PathBuf>,
}

/// Paths `PendingNoteWalk::changed` keeps; more mark the walk stale.
const NOTE_WALK_CHANGES_KEPT: usize = 256;

impl FolderNotes {
    /// Walk `root` by the Explorer's rules: a note is a file
    /// `FileExplorer::is_markdown_file` accepts, hidden entries are skipped,
    /// and folders are entered down to `FileExplorer::MAX_EXPAND_DEPTH`
    /// levels, as Expand All does. Stops after reading `budget` entries.
    /// Breadth first, so a cut walk keeps the notes nearest the root, which
    /// are also the ones a duplicate name resolves to.
    fn walk(root: &Path, budget: usize) -> Self {
        let mut notes = Vec::new();
        let mut entries_read = 0;
        let mut truncated = false;
        let mut folders = VecDeque::from([(root.to_path_buf(), 0)]);
        'walk: while let Some((folder, depth)) = folders.pop_front() {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                if entries_read == budget {
                    truncated = true;
                    break 'walk;
                }
                entries_read += 1;
                let name = entry.file_name();
                if name.to_string_lossy().starts_with('.') {
                    continue;
                }
                // The entry's type costs no system call; a link is followed,
                // as `scan_directory_shallow`'s `is_dir` follows it.
                let is_dir = match entry.file_type() {
                    Ok(kind) if !kind.is_symlink() => kind.is_dir(),
                    _ => entry.path().is_dir(),
                };
                if is_dir {
                    if depth < FileExplorer::MAX_EXPAND_DEPTH {
                        folders.push_back((entry.path(), depth + 1));
                    }
                } else if FileExplorer::is_markdown_file(Path::new(&name)) {
                    notes.push(entry.path());
                }
            }
        }
        Self {
            entries_read,
            truncated,
            ..Self::from_paths(root, notes)
        }
    }

    /// The notes `notes` under `root`, as a walk that found them would list
    /// them: what the backlinks scan (devlog 193) resolves wikilinks against.
    fn from_paths(root: &Path, mut notes: Vec<PathBuf>) -> Self {
        notes.sort_unstable();
        notes.dedup();
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, path) in notes.iter().enumerate() {
            let name = path.file_name().unwrap_or_default();
            by_name
                .entry(name.to_string_lossy().to_lowercase())
                .or_default()
                .push(index);
        }
        Self {
            root: root.to_path_buf(),
            notes,
            by_name,
            entries_read: 0,
            truncated: false,
            stale: false,
        }
    }

    /// The notes whose lower-cased file name is `name`.
    fn named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Path> + 'a {
        let indices = self.by_name.get(name).map_or(&[][..], Vec::as_slice);
        indices
            .iter()
            .map(move |&index| self.notes[index].as_path())
    }

    fn lists(&self, path: &Path) -> bool {
        self.notes
            .binary_search_by(|note| note.as_path().cmp(path))
            .is_ok()
    }

    /// Whether a note lies inside `folder`. Paths order by component, so
    /// those inside a folder follow it in one run.
    fn lists_any_in(&self, folder: &Path) -> bool {
        let first = self.notes.partition_point(|note| note.as_path() <= folder);
        self.notes
            .get(first)
            .is_some_and(|note| note.starts_with(folder))
    }

    /// Whether the watcher's event for `path` may have added or removed a
    /// note `notes` lists. Editing a listed note does not.
    fn changed_by(path: &Path, notes: &Self) -> bool {
        // A folder that appeared may hold notes.
        if path.is_dir() {
            return true;
        }
        // A note that appeared or vanished, or a folder of notes that
        // vanished. An edited note is listed before and after; a vanished
        // image or temporary file held no notes.
        (FileExplorer::is_markdown_file(path) && path.is_file() != notes.lists(path))
            || notes.lists_any_in(path)
    }
}

/// File explorer state
#[derive(Default)]
struct FileExplorer {
    root: Option<PathBuf>,
    tree: Vec<FileTreeNode>,
    expanded_dirs: HashSet<PathBuf>,
    sort_order: SortOrder,
    /// Receiver for asynchronous root-directory scan results.
    pending_scan: Option<PendingExplorerScan>,
    /// Bumped whenever the root, the files in `tree` or `folder_notes` may
    /// have changed, or a pending scan ended, so open documents know to
    /// resolve their wikilinks again (devlog 149).
    tree_version: u64,
    /// The notes under `root`, once a wikilink needed them (devlog 149).
    folder_notes: Option<FolderNotes>,
    /// The walk that will replace `folder_notes`.
    pending_note_walk: Option<PendingNoteWalk>,
}

impl FileExplorer {
    /// Scan a directory shallowly - only one level, subdirectories marked as unloaded
    fn scan_directory_shallow(path: &PathBuf, sort_order: SortOrder) -> Vec<FileTreeNode> {
        let Ok(entries) = fs::read_dir(path) else {
            return Vec::new();
        };

        let mut nodes: Vec<FileTreeNode> = Vec::new();

        for entry in entries.flatten() {
            let entry_path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();

            // Skip hidden files
            if name.starts_with('.') {
                continue;
            }

            let modified = entry.metadata().ok().and_then(|m| m.modified().ok());

            if entry_path.is_dir() {
                // Show all directories - let users expand what they want
                // (Avoids O(n×m) scanning during initial directory scan)
                nodes.push(FileTreeNode::Directory {
                    path: entry_path,
                    name,
                    modified,
                    children: None, // Lazy - not loaded yet
                });
            } else if Self::is_markdown_file(&entry_path) {
                nodes.push(FileTreeNode::File {
                    path: entry_path,
                    name,
                    modified,
                });
            }
        }

        Self::sort_nodes(&mut nodes, sort_order);
        nodes
    }

    /// Sort nodes according to the given sort order (directories always on top)
    fn sort_nodes(nodes: &mut [FileTreeNode], sort_order: SortOrder) {
        nodes.sort_by(|a, b| {
            // Directories always come first
            match (a.is_directory(), b.is_directory()) {
                (true, false) => return std::cmp::Ordering::Less,
                (false, true) => return std::cmp::Ordering::Greater,
                _ => {}
            }

            // Within the same type, sort by the selected criteria
            match sort_order {
                SortOrder::NameAsc => a.name().cmp(b.name()),
                SortOrder::NameDesc => b.name().cmp(a.name()),
                SortOrder::DateAsc => {
                    // Oldest first: None (unknown) sorts last
                    match (a.modified(), b.modified()) {
                        (Some(a_time), Some(b_time)) => a_time.cmp(&b_time),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => a.name().cmp(b.name()),
                    }
                }
                SortOrder::DateDesc => {
                    // Newest first: None (unknown) sorts last
                    match (a.modified(), b.modified()) {
                        (Some(a_time), Some(b_time)) => b_time.cmp(&a_time),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => a.name().cmp(b.name()),
                    }
                }
            }
        });
    }

    fn is_markdown_file(path: &Path) -> bool {
        path.extension()
            .map(|ext| {
                let ext = ext.to_string_lossy().to_lowercase();
                ext == "md" || ext == "markdown" || ext == "txt"
            })
            .unwrap_or(false)
    }

    /// Set root directory and start a shallow background scan.
    fn set_root(&mut self, path: PathBuf) {
        // Convert empty path to current directory
        let path = if path.as_os_str().is_empty() {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else {
            path
        };
        self.root = Some(path.clone());
        self.tree_version += 1;
        self.forget_folder_notes();
        if !self.start_root_scan(path.clone(), false) {
            self.tree = Self::scan_directory_shallow(&path, self.sort_order);
            Self::restore_expanded_children(&mut self.tree, &self.expanded_dirs, self.sort_order);
        }
    }

    fn close_root(&mut self) {
        self.root = None;
        self.tree.clear();
        self.tree_version += 1;
        self.forget_folder_notes();
        self.expanded_dirs.clear();
        self.pending_scan = None;
    }

    fn start_root_scan(&mut self, path: PathBuf, expands_all: bool) -> bool {
        let sort_order = self.sort_order;
        let expanded_dirs = (!expands_all).then(|| self.expanded_dirs.clone());
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("explorer-scan".to_owned())
            .spawn(move || {
                let mut tree = Self::scan_directory_shallow(&path, sort_order);
                let bulk_expansion = if let Some(expanded_dirs) = expanded_dirs {
                    Self::restore_expanded_children(&mut tree, &expanded_dirs, sort_order);
                    None
                } else {
                    let mut expanded = HashSet::new();
                    let truncated = Self::expand_children(&mut tree, sort_order, &mut expanded);
                    Some((expanded, truncated))
                };
                let _ = tx.send(ExplorerScanResult {
                    root: path,
                    sort_order,
                    tree,
                    bulk_expansion,
                });
            });
        self.pending_scan = spawned.is_ok().then_some(PendingExplorerScan {
            receiver: rx,
            expands_all,
            discarded: false,
        });
        self.pending_scan.is_some()
    }

    /// Apply a completed scan. Return whether the expansion budget was hit.
    fn poll_pending_scan(&mut self) -> Option<bool> {
        let pending = self.pending_scan.as_ref()?;
        let discarded = pending.discarded;
        let received = pending.receiver.try_recv();
        let mut result = match received {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.pending_scan = None;
                self.tree_version += 1;
                return None;
            }
        };
        self.pending_scan = None;
        // A document whose wikilinks waited for the scan resolves again even
        // when the scan is dropped (`request_folder_notes`).
        self.tree_version += 1;
        if discarded || self.root.as_deref() != Some(result.root.as_path()) {
            return None;
        }
        if result.sort_order != self.sort_order {
            Self::resort_tree_recursive(&mut result.tree, self.sort_order);
        }
        let truncated = if let Some((expanded, truncated)) = result.bulk_expansion {
            self.expanded_dirs = expanded;
            truncated
        } else {
            // Reuse the snapshot and load any directories expanded since it started.
            Self::restore_expanded_children(&mut result.tree, &self.expanded_dirs, self.sort_order);
            false
        };
        self.tree = result.tree;
        Some(truncated)
    }

    /// Refresh the file tree in the background.
    fn refresh(&mut self) {
        // The walked notes may miss files the watcher did not report.
        self.folder_notes_changed();
        // A pending Expand All rescans the same root and replaces the tree
        // when it lands; a plain scan started now would drop it.
        if self
            .pending_scan
            .as_ref()
            .is_some_and(|scan| scan.expands_all && !scan.discarded)
        {
            return;
        }
        if let Some(root) = &self.root.clone() {
            if self.start_root_scan(root.clone(), false) {
                return;
            }
            self.tree = Self::scan_directory_shallow(root, self.sort_order);
            Self::restore_expanded_children(&mut self.tree, &self.expanded_dirs, self.sort_order);
            self.tree_version += 1;
        }
    }

    fn restore_expanded_children(
        tree: &mut [FileTreeNode],
        expanded_dirs: &HashSet<PathBuf>,
        sort_order: SortOrder,
    ) {
        // Parents must be loaded before their expanded descendants can be
        // found in the lazy tree.
        let mut expanded: Vec<&PathBuf> = expanded_dirs.iter().collect();
        expanded.sort_by_key(|path| path.components().count());
        for path in expanded {
            Self::load_children_in_tree(tree, path, sort_order);
        }
    }

    /// Rescan only one changed directory while preserving the rest of the tree.
    fn refresh_directory(&mut self, directory: &Path) {
        let Some(root) = self.root.as_ref() else {
            return;
        };
        self.tree_version += 1;
        if directory == root {
            self.tree = Self::scan_directory_shallow(&root.clone(), self.sort_order);
        } else {
            let mut replacement = Some(Self::scan_directory_shallow(
                &directory.to_path_buf(),
                self.sort_order,
            ));
            if !Self::replace_directory_children(&mut self.tree, directory, &mut replacement) {
                return;
            }
        }

        // Restore expanded descendants from shallowest to deepest so their
        // parents exist before lazy children are loaded.
        let mut expanded: Vec<PathBuf> = self.expanded_dirs.iter().cloned().collect();
        expanded.sort_by_key(|path| path.components().count());
        for path in expanded {
            self.load_children(&path);
        }
    }

    fn replace_directory_children(
        nodes: &mut [FileTreeNode],
        directory: &Path,
        replacement: &mut Option<Vec<FileTreeNode>>,
    ) -> bool {
        for node in nodes {
            if let FileTreeNode::Directory { path, children, .. } = node {
                if path == directory {
                    *children = replacement.take();
                    return true;
                }
                if let Some(children) = children {
                    if Self::replace_directory_children(children, directory, replacement) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Load children for a specific directory (lazy loading)
    fn load_children(&mut self, dir_path: &PathBuf) {
        Self::load_children_in_tree(&mut self.tree, dir_path, self.sort_order);
        self.tree_version += 1;
    }

    /// Recursively find and load children for a directory in the tree
    fn load_children_in_tree(
        nodes: &mut [FileTreeNode],
        target_path: &PathBuf,
        sort_order: SortOrder,
    ) -> bool {
        for node in nodes.iter_mut() {
            if let FileTreeNode::Directory { path, children, .. } = node {
                if path == target_path {
                    // Found the target directory - load its children if not loaded
                    if children.is_none() {
                        *children = Some(Self::scan_directory_shallow(path, sort_order));
                    }
                    return true;
                }
                // Recurse into loaded children
                if let Some(ref mut child_nodes) = children {
                    if Self::load_children_in_tree(child_nodes, target_path, sort_order) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Toggle directory expansion (loads children if not yet loaded)
    fn toggle_expanded(&mut self, path: &PathBuf) {
        self.discard_pending_expansion();
        if self.expanded_dirs.contains(path) {
            self.expanded_dirs.remove(path);
        } else {
            // Load children before expanding if not yet loaded
            self.load_children(path);
            self.expanded_dirs.insert(path.clone());
        }
    }

    /// The rows the Explorer lists, in display order, with their depth:
    /// every node, descending into expanded directories whose children are
    /// loaded. Expanded directories whose children are not loaded yet go to
    /// `unloaded`, so they can be loaded once the frame is drawn.
    fn visible_rows<'a>(
        nodes: &'a [FileTreeNode],
        expanded: &HashSet<PathBuf>,
        depth: usize,
        rows: &mut Vec<(usize, &'a FileTreeNode)>,
        unloaded: &mut Vec<PathBuf>,
    ) {
        for node in nodes {
            rows.push((depth, node));
            if let FileTreeNode::Directory { path, children, .. } = node {
                if expanded.contains(path) {
                    match children {
                        Some(children) => {
                            Self::visible_rows(children, expanded, depth + 1, rows, unloaded)
                        }
                        None => unloaded.push(path.clone()),
                    }
                }
            }
        }
    }

    /// Check if a directory is expanded
    fn is_expanded(&self, path: &PathBuf) -> bool {
        self.expanded_dirs.contains(path)
    }

    /// Set sort order and re-sort the tree in place
    fn set_sort_order(&mut self, order: SortOrder) {
        if self.sort_order != order {
            self.sort_order = order;
            Self::resort_tree_recursive(&mut self.tree, order);
        }
    }

    /// Recursively re-sort all nodes in the tree
    fn resort_tree_recursive(nodes: &mut [FileTreeNode], sort_order: SortOrder) {
        Self::sort_nodes(nodes, sort_order);
        for node in nodes.iter_mut() {
            if let FileTreeNode::Directory {
                children: Some(ref mut child_nodes),
                ..
            } = node
            {
                Self::resort_tree_recursive(child_nodes, sort_order);
            }
        }
    }

    /// Get children for a directory by path (looks up in original tree, not clone).
    /// Only tests look folders up by path; the panel walks the tree once per
    /// frame (`visible_rows`).
    #[cfg(test)]
    fn get_children(&self, target_path: &PathBuf) -> Option<&Vec<FileTreeNode>> {
        Self::find_children_in_tree(&self.tree, target_path)
    }

    /// Recursively find children for a directory in the tree
    #[cfg(test)]
    fn find_children_in_tree<'a>(
        nodes: &'a [FileTreeNode],
        target_path: &PathBuf,
    ) -> Option<&'a Vec<FileTreeNode>> {
        for node in nodes {
            if let FileTreeNode::Directory { path, children, .. } = node {
                if path == target_path {
                    return children.as_ref();
                }
                // Recurse into loaded children
                if let Some(child_nodes) = children {
                    if let Some(found) = Self::find_children_in_tree(child_nodes, target_path) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    // Limit bulk operations by both depth and directory count. Even a
    // shallow tree can otherwise generate thousands of reads and watches.
    const MAX_EXPAND_DEPTH: usize = 10;
    const BULK_EXPANSION_LIMIT: usize = 256;
    /// Expand All also stops before the Explorer would list more rows than
    /// this. When the Explorer laid out every row each frame, 6,400 rows took
    /// 72 % of a core in an optimized build while the pointer moved over it,
    /// against 22 % for the 1,024 rows of the unexpanded tree. It now draws
    /// only the visible rows (devlog 120), so this limit could be raised.
    const BULK_ROW_LIMIT: usize = 2048;

    /// Restore a saved expansion set, returning whether it was truncated.
    ///
    /// The saved set can hold folders from roots opened earlier (`set_root`
    /// keeps them). When it has to be cut, folders under `root` go first, so
    /// earlier roots cannot crowd out the one being shown.
    fn restore_expansion(&mut self, mut paths: Vec<PathBuf>, root: Option<&Path>) -> bool {
        if paths.len() > Self::BULK_EXPANSION_LIMIT {
            let outside = |path: &PathBuf| root.is_some_and(|root| !path.starts_with(root));
            // Then parents before descendants, with ties broken by path, so
            // the result is independent of the saved HashSet iteration order.
            paths.sort_unstable_by(|a, b| {
                outside(a)
                    .cmp(&outside(b))
                    .then_with(|| a.components().count().cmp(&b.components().count()))
                    .then_with(|| a.cmp(b))
            });
            paths.dedup();
        }
        let truncated = paths.len() > Self::BULK_EXPANSION_LIMIT;
        paths.truncate(Self::BULK_EXPANSION_LIMIT);
        self.expanded_dirs = paths.into_iter().collect();
        truncated
    }

    /// Start a bounded expansion on the existing background scan path.
    fn expand_all(&mut self) -> bool {
        self.root
            .clone()
            .is_some_and(|root| self.start_root_scan(root, true))
    }

    fn discard_pending_expansion(&mut self) {
        if let Some(scan) = &mut self.pending_scan {
            scan.discarded = scan.expands_all;
        }
    }

    /// Expand directories level by level until the folder or row budget is
    /// spent, so a deep first subdirectory cannot take every slot from its
    /// siblings. Returns whether a budget cut the expansion short.
    fn expand_children(
        nodes: &mut [FileTreeNode],
        sort_order: SortOrder,
        expanded: &mut HashSet<PathBuf>,
    ) -> bool {
        // Breadth-first over paths, then graft the scanned levels into the
        // tree; a queue of `&mut` nodes would need the whole tree borrowed.
        let mut queue: VecDeque<(PathBuf, usize)> = nodes
            .iter()
            .filter_map(|node| match node {
                FileTreeNode::Directory { path, .. } => Some((path.clone(), 0)),
                FileTreeNode::File { .. } => None,
            })
            .collect();
        let mut scanned: HashMap<PathBuf, Vec<FileTreeNode>> = HashMap::new();
        let mut truncated = false;
        // The top level is listed whether or not anything is expanded.
        let mut rows = nodes.len();
        while let Some((path, depth)) = queue.pop_front() {
            if expanded.len() == Self::BULK_EXPANSION_LIMIT {
                truncated = true;
                break;
            }
            let children = Self::scan_directory_shallow(&path, sort_order);
            if rows + children.len() > Self::BULK_ROW_LIMIT {
                truncated = true;
                break;
            }
            rows += children.len();
            if depth + 1 < Self::MAX_EXPAND_DEPTH {
                queue.extend(children.iter().filter_map(|node| match node {
                    FileTreeNode::Directory { path, .. } => Some((path.clone(), depth + 1)),
                    FileTreeNode::File { .. } => None,
                }));
            }
            expanded.insert(path.clone());
            scanned.insert(path, children);
        }
        Self::graft_children(nodes, &mut scanned);
        truncated
    }

    /// Attach scanned child lists to their directories, depth first.
    fn graft_children(
        nodes: &mut [FileTreeNode],
        scanned: &mut HashMap<PathBuf, Vec<FileTreeNode>>,
    ) {
        for node in nodes {
            if let FileTreeNode::Directory { path, children, .. } = node {
                if let Some(loaded) = scanned.remove(path) {
                    let children = children.get_or_insert(loaded);
                    Self::graft_children(children, scanned);
                }
            }
        }
    }

    /// Collapse all directories in the tree
    fn collapse_all(&mut self) {
        self.discard_pending_expansion();
        self.expanded_dirs.clear();
    }

    /// Keep the root and a bounded set of its expanded local subdirectories,
    /// and say whether the budget cut the set. Open tabs are watched
    /// separately.
    fn watch_directories(&self) -> (Vec<PathBuf>, bool) {
        let Some(root) = self.root.as_ref().filter(|root| !is_gvfs_path(root)) else {
            return (Vec::new(), false);
        };
        // Drop folders that no longer exist before cutting, so they cannot
        // take slots from ones that do.
        let mut expanded: Vec<_> = self
            .expanded_dirs
            .iter()
            .filter(|path| {
                *path != root && path.starts_with(root) && !is_gvfs_path(path) && path.is_dir()
            })
            .collect();
        let cut = expanded.len() > Self::BULK_EXPANSION_LIMIT;
        if cut {
            expanded.sort_unstable();
            expanded.truncate(Self::BULK_EXPANSION_LIMIT);
        }
        let dirs = std::iter::once(root).chain(expanded).cloned().collect();
        (dirs, cut)
    }

    /// Every note under the root this explorer knows of: the files of the
    /// loaded tree and the walked notes, sorted, each once (devlog 158).
    fn note_paths(&self) -> Vec<PathBuf> {
        fn collect(nodes: &[FileTreeNode], out: &mut Vec<PathBuf>) {
            for node in nodes {
                match node {
                    FileTreeNode::File { path, .. } => out.push(path.clone()),
                    FileTreeNode::Directory {
                        children: Some(children),
                        ..
                    } => collect(children, out),
                    FileTreeNode::Directory { .. } => {}
                }
            }
        }
        let mut paths = Vec::new();
        collect(&self.tree, &mut paths);
        if let Some(notes) = self.folder_notes() {
            paths.extend(notes.notes.iter().cloned());
        }
        paths.sort();
        paths.dedup();
        paths
    }

    /// The walked notes, if they are the current root's.
    fn folder_notes(&self) -> Option<&FolderNotes> {
        self.folder_notes
            .as_ref()
            .filter(|notes| self.root.as_deref() == Some(notes.root.as_path()))
    }

    /// Start walking the root for wikilink notes (devlog 149) unless its
    /// notes are listed and not stale, a walk is running, or a scan is
    /// loading the tree, which may hold the note: documents resolve again
    /// when a scan ends. A remote (GVFS) folder is not walked. Returns
    /// whether a walk started.
    fn request_folder_notes(&mut self) -> bool {
        let Some(root) = self.root.clone() else {
            return false;
        };
        let listed = self.folder_notes().is_some_and(|notes| !notes.stale);
        let walking = self
            .pending_note_walk
            .as_ref()
            .is_some_and(|walk| walk.root == root);
        if listed || walking || self.pending_scan.is_some() || is_gvfs_path(&root) {
            return false;
        }
        let (tx, rx) = mpsc::channel();
        let walk_root = root.clone();
        let spawned = std::thread::Builder::new()
            .name("note-walk".to_owned())
            .spawn(move || {
                let started = Instant::now();
                let notes = FolderNotes::walk(&walk_root, NOTE_WALK_BUDGET);
                let elapsed = started.elapsed();
                log::info!(
                    "Walked {} for wikilinks: {} notes in {} entries, {elapsed:.0?}",
                    walk_root.display(),
                    notes.notes.len(),
                    notes.entries_read,
                );
                if notes.truncated {
                    log::warn!(
                        "The walk of {} stopped after {NOTE_WALK_BUDGET} entries; \
                         wikilinks find notes past them only in folders the Explorer loaded",
                        walk_root.display()
                    );
                }
                let _ = tx.send(notes);
            });
        match spawned {
            Ok(_) => {
                log::info!("Walking {} for wikilink notes", root.display());
                self.pending_note_walk = Some(PendingNoteWalk {
                    root,
                    receiver: rx,
                    stale: false,
                    changed: Vec::new(),
                });
                true
            }
            Err(error) => {
                log::error!("Unable to start the wikilink note walk: {error}");
                false
            }
        }
    }

    /// Take a finished walk, unless the root changed meanwhile, and make
    /// documents resolve their wikilinks again. Returns whether one landed.
    fn poll_note_walk(&mut self) -> bool {
        let Some(pending) = &self.pending_note_walk else {
            return false;
        };
        let received = pending.receiver.try_recv();
        let mut notes = match received {
            Ok(notes) => notes,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.pending_note_walk = None;
                return false;
            }
        };
        let Some(pending) = self.pending_note_walk.take() else {
            return false;
        };
        if self.root.as_deref() != Some(notes.root.as_path()) {
            return false;
        }
        notes.stale = pending.stale
            || pending
                .changed
                .iter()
                .any(|path| FolderNotes::changed_by(path, &notes));
        self.folder_notes = Some(notes);
        self.tree_version += 1;
        true
    }

    /// Drop the walked notes and any walk in flight: the root changed.
    fn forget_folder_notes(&mut self) {
        self.folder_notes = None;
        self.pending_note_walk = None;
    }

    /// Files may have been added or removed anywhere under the root: the
    /// walked notes, or the walk in flight, may miss some.
    fn folder_notes_changed(&mut self) {
        if let Some(notes) = &mut self.folder_notes {
            notes.stale = true;
        }
        if let Some(walk) = &mut self.pending_note_walk {
            walk.stale = true;
        }
    }

    /// The watcher reported `path`: mark the walked notes stale if a note
    /// or a folder the walk would list was added or removed there.
    fn watched_path_changed(&mut self, path: &Path) {
        let Some(inside) = self
            .root
            .as_deref()
            .and_then(|root| path.strip_prefix(root).ok())
        else {
            return;
        };
        // The walk skips hidden entries and does not go deeper than
        // `MAX_EXPAND_DEPTH` folders.
        let hidden = inside
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with('.'));
        if hidden || inside.components().count() > Self::MAX_EXPAND_DEPTH + 1 {
            return;
        }
        if let Some(notes) = &mut self.folder_notes {
            if !notes.stale && FolderNotes::changed_by(path, notes) {
                notes.stale = true;
            }
        }
        if let Some(walk) = &mut self.pending_note_walk {
            // Judged against the list once the walk lands.
            if !walk.stale && !walk.changed.iter().any(|changed| changed == path) {
                if walk.changed.len() == NOTE_WALK_CHANGES_KEPT {
                    walk.stale = true;
                    walk.changed.clear();
                } else {
                    walk.changed.push(path.to_path_buf());
                }
            }
        }
    }
}

/// File name of the pseudo path a document read from standard input gets, in
/// the directory its relative links resolve against. No file of that name is
/// read or written; `<` and `>` cannot occur in Windows file names, and a file
/// called `<stdin>` is unlikely elsewhere.
const STDIN_DOCUMENT_NAME: &str = "<stdin>";
/// Tab and window title of a document read from standard input.
const STDIN_TAB_TITLE: &str = "stdin";

fn is_stdin_document(path: &Path) -> bool {
    path.file_name() == Some(OsStr::new(STDIN_DOCUMENT_NAME))
}

/// Start and end of the file name of a web document's pseudo path
/// (devlog 212): `<url-…>`, with a hash of the address between them, so two
/// web documents get two paths (tabs, egui ids and history steps go by
/// path). Like `<stdin>`, no file of that name is read or written.
const URL_DOCUMENT_PREFIX: &str = "<url-";
const URL_DOCUMENT_SUFFIX: &str = ">";

/// The pseudo file name of the web document at `url`: FNV-1a of the
/// address, stable across runs.
fn url_document_name(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{URL_DOCUMENT_PREFIX}{hash:016x}{URL_DOCUMENT_SUFFIX}")
}

fn is_url_document(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| {
            name.starts_with(URL_DOCUMENT_PREFIX) && name.ends_with(URL_DOCUMENT_SUFFIX)
        })
}

/// Whether `path` is the pseudo path of a document with no file on disk:
/// standard input or a web address.
fn is_virtual_document(path: &Path) -> bool {
    is_stdin_document(path) || is_url_document(path)
}

/// A document kept in memory because no file holds it (devlog 212): the
/// Markdown read from standard input, or fetched from `url`.
#[derive(Clone, Debug)]
struct VirtualDocument {
    /// Its pseudo path (`<stdin>` or `<url-…>`), the tab's path while it is
    /// shown and its history steps' path.
    path: PathBuf,
    markdown: String,
    /// The web address it was read from, as the reader gave it; `None` for
    /// standard input.
    url: Option<String>,
}

/// An action that would lose unsaved edits, held while the reader answers
/// the Save / Don't Save / Cancel question (devlog 214). Tabs are named by
/// id: the list may change before the answer comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterPrompt {
    CloseTab(egui::Id),
    /// Close every tab but this one.
    CloseOthers(egui::Id),
    /// Back (`back`) or Forward to another document in this tab.
    History {
        tab: egui::Id,
        back: bool,
    },
    Quit,
}

/// The reader's answer to the unsaved-edits question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptChoice {
    Save,
    DontSave,
    Cancel,
}

/// The tabs whose unsaved edits `action` would lose, by index: none means
/// it can run at once.
fn unsaved_tabs_for(tabs: &[Tab], action: AfterPrompt) -> Vec<usize> {
    let unsaved = |index: &usize| tabs[*index].has_unsaved_edits();
    let position = |id: egui::Id| tabs.iter().position(|tab| tab.id == id);
    match action {
        AfterPrompt::CloseTab(id) => position(id).filter(unsaved).into_iter().collect(),
        AfterPrompt::History { tab, back } => position(tab)
            .filter(unsaved)
            .filter(|&index| tabs[index].history_leaves_document(back))
            .into_iter()
            .collect(),
        AfterPrompt::CloseOthers(id) => (0..tabs.len())
            .filter(|&index| tabs[index].id != id)
            .filter(unsaved)
            .collect(),
        AfterPrompt::Quit => (0..tabs.len()).filter(unsaved).collect(),
    }
}

/// The question for `names`, the documents `action` would lose edits in.
fn unsaved_prompt_text(names: &[String], action: AfterPrompt) -> String {
    let when = match action {
        AfterPrompt::CloseTab(_) | AfterPrompt::CloseOthers(_) => "before closing",
        AfterPrompt::History { .. } => "before leaving it",
        AfterPrompt::Quit => "before quitting",
    };
    match names {
        [name] => format!("Save changes to {name} {when}?"),
        _ => format!(
            "{} documents have unsaved changes. Save them {when}?",
            names.len()
        ),
    }
}

/// Save the tabs at `indices` (the Save answer). The first that fails
/// stops it, with the message for the error bar; the action then does not
/// run, so nothing is lost.
fn save_unsaved_tabs(tabs: &mut [Tab], indices: &[usize]) -> Result<(), String> {
    for &index in indices {
        let tab = &mut tabs[index];
        if let Err(error) = tab.save_to_disk() {
            return Err(format!("Unable to save {}: {error}", tab.path.display()));
        }
    }
    Ok(())
}

/// How a tab shows its document (devlog 213): the rendered preview, the
/// raw Markdown in an editor, or both side by side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ViewMode {
    #[default]
    Preview,
    Edit,
    /// The editor on the left, the live preview on the right.
    Split,
}

impl ViewMode {
    /// The editor is shown: the text can change, be dirty and be saved.
    fn is_editing(self) -> bool {
        matches!(self, ViewMode::Edit | ViewMode::Split)
    }

    /// The rendered document is shown: its positions, the outline's active
    /// heading, change marks and jumps mean something.
    fn shows_preview(self) -> bool {
        matches!(self, ViewMode::Preview | ViewMode::Split)
    }
}

/// The mode a toggle for `mode` (Ctrl+E for Edit, Ctrl+Alt+E for Split, or
/// their View menu entries) switches to from `current`: `mode`, or back to
/// Preview when the tab is in it already (devlog 213).
fn toggled_view_mode(current: ViewMode, mode: ViewMode) -> ViewMode {
    if current == mode {
        ViewMode::Preview
    } else {
        mode
    }
}

/// The gap between Split mode's panes, with the divider in its middle. The
/// whole gap is the divider's handle (devlog 216).
const SPLIT_PANE_GAP: f32 = 16.0;

/// The editor's share of Split mode's panes until the divider is dragged,
/// and after a double-click on it (devlog 216).
const SPLIT_RATIO_DEFAULT: f32 = 0.5;
/// The narrowest share either pane keeps: the divider stops there.
const SPLIT_RATIO_MIN: f32 = 0.2;
const SPLIT_RATIO_MAX: f32 = 1.0 - SPLIT_RATIO_MIN;

/// `ratio` as an editor share Split mode can draw: within
/// `SPLIT_RATIO_MIN..=SPLIT_RATIO_MAX`, the default for no number.
fn clamped_split_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(SPLIT_RATIO_MIN, SPLIT_RATIO_MAX)
    } else {
        SPLIT_RATIO_DEFAULT
    }
}

/// The divider position saved in the session, sanitized (devlog 216): none
/// (state from before it existed) is the default.
fn restored_split_ratio(ratio: Option<f32>) -> f32 {
    ratio.map_or(SPLIT_RATIO_DEFAULT, clamped_split_ratio)
}

/// Split mode's panes in the document area `area` (devlog 213): the editor
/// on the left with the share `ratio` of the width the gap leaves (clamped,
/// devlog 216), the preview on the right with the rest, `SPLIT_PANE_GAP`
/// between.
fn split_pane_rects(area: egui::Rect, ratio: f32) -> (egui::Rect, egui::Rect) {
    let room = (area.width() - SPLIT_PANE_GAP).max(0.0);
    let editor_width = room * clamped_split_ratio(ratio);
    let editor = egui::Rect::from_min_size(area.min, egui::vec2(editor_width, area.height()));
    let preview = egui::Rect::from_min_max(
        egui::pos2(area.right() - (room - editor_width), area.top()),
        area.max,
    );
    (editor, preview)
}

/// The editor share that puts the middle of the divider at pointer x `x` in
/// the document area `area` (devlog 216), clamped like any other.
fn split_ratio_at(area: egui::Rect, x: f32) -> f32 {
    let room = area.width() - SPLIT_PANE_GAP;
    if !(room.is_finite() && room > 0.0) {
        return SPLIT_RATIO_DEFAULT;
    }
    clamped_split_ratio((x - area.left() - SPLIT_PANE_GAP / 2.0) / room)
}

/// The divider between Split mode's panes, in the gap `split_pane_rects`
/// leaves.
fn split_divider_rect(editor: egui::Rect, preview: egui::Rect) -> egui::Rect {
    egui::Rect::from_x_y_ranges(editor.right()..=preview.left(), editor.y_range())
}

/// What the divider's `response` this frame does to the editor's share
/// `ratio` of the document area `area` (devlog 216): a drag (and its
/// release) puts the divider under the pointer, a double-click puts it back
/// in the middle. Returns whether a drag holds it (or let it go this frame).
/// The pointer's place, not its motion, sets it, so a pass egui runs again
/// does the same.
fn split_divider_input(
    response: Option<&egui::Response>,
    area: egui::Rect,
    ratio: &mut f32,
) -> bool {
    let Some(response) = response else {
        return false;
    };
    if response.double_clicked() {
        *ratio = SPLIT_RATIO_DEFAULT;
    } else if response.dragged() || response.drag_stopped() {
        if let Some(pointer) = response.interact_pointer_pos() {
            *ratio = split_ratio_at(area, pointer.x);
        }
    }
    response.dragged() || response.drag_stopped()
}

/// The Split pane under the pointer at `pos`, if any.
fn split_pane_at(editor: egui::Rect, preview: egui::Rect, pos: egui::Pos2) -> Option<SplitPane> {
    if editor.contains(pos) {
        Some(SplitPane::Editor)
    } else if preview.contains(pos) {
        Some(SplitPane::Preview)
    } else {
        None
    }
}

/// Whether a click on the hooked link `link` may show another document: not
/// a `#fragment` of this one, nor a `[[#heading]]` wikilink.
fn leaves_document(link: &str) -> bool {
    if link.starts_with('#') {
        return false;
    }
    !split_wikilink(link).is_some_and(|(note, _)| note.is_empty())
}

/// One of the two panes of Split mode (devlog 213).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SplitPane {
    #[default]
    Editor,
    Preview,
}

impl SplitPane {
    fn other(self) -> Self {
        match self {
            SplitPane::Editor => SplitPane::Preview,
            SplitPane::Preview => SplitPane::Editor,
        }
    }
}

/// Where a pane's top was when the sync last looked (devlog 213).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Synced {
    /// Not synced yet: the pane's first known top moves the other pane.
    #[default]
    Never,
    /// The sync was moving this pane: its next known top is the sync's own
    /// doing, not the reader's, and moves nothing.
    Moving,
    /// The source byte at the pane's top.
    At(usize),
}

/// Split mode's scroll sync (devlog 213): the pane the reader last scrolled
/// or pointed at leads, and where each pane's top was when the sync last
/// looked at it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SplitSync {
    leader: SplitPane,
    editor: Synced,
    preview: Synced,
}

/// The sync rule (devlog 213): the follower moves only when the leader's
/// top source byte is known and differs from the one last synced (or the
/// leader was never synced), never for a top the sync itself was moving
/// the leader to. Returns the pane to move.
fn split_sync(
    leader: SplitPane,
    top_byte: Option<usize>,
    last_synced: Synced,
) -> Option<SplitPane> {
    let top = top_byte?;
    let moved = match last_synced {
        Synced::Never => true,
        Synced::Moving => false,
        Synced::At(last) => last != top,
    };
    moved.then_some(leader.other())
}

impl SplitSync {
    /// One frame with the panes' top bytes (`None` while unknown, or while
    /// a placement moves the pane). Returns the pane to move to the
    /// leader's text. The follower's top is recorded every frame (`Moving`
    /// while it moves), so a move the sync made never counts as the
    /// reader's once that pane leads: the panes never feed back.
    fn step(&mut self, editor_top: Option<usize>, preview_top: Option<usize>) -> Option<SplitPane> {
        let (top, follower_top, last, follower) = match self.leader {
            SplitPane::Editor => (editor_top, preview_top, &mut self.editor, &mut self.preview),
            SplitPane::Preview => (preview_top, editor_top, &mut self.preview, &mut self.editor),
        };
        *follower = follower_top.map_or(Synced::Moving, Synced::At);
        let moved = split_sync(self.leader, top, *last);
        if let Some(top) = top {
            *last = Synced::At(top);
        }
        moved
    }

    /// The preview took a new text, so its layout moved. When the editor
    /// leads, its text is synced again into the new layout, even unmoved;
    /// when the preview leads (the pointer went to it while a slow preview
    /// waited for a pause in typing, devlog 215), its new top is the
    /// layout's move, not the reader's, and the editor stays.
    fn preview_relaid_out(&mut self) {
        match self.leader {
            SplitPane::Editor => self.editor = Synced::Never,
            SplitPane::Preview => self.preview = Synced::Moving,
        }
    }
}

/// Per-tab state for a document
struct Tab {
    id: egui::Id,
    path: PathBuf,
    content: String,
    cache: CommonMarkCache,
    document_title: Option<String>,
    outline_headers: Vec<Header>,
    /// Set of header indices that are collapsed in the outline
    collapsed_headers: HashSet<usize>,
    /// The outline heading whose section is being read, recomputed after
    /// each document pass (`update_active_header`, devlog 145).
    active_header: Option<usize>,
    /// The heading the reader jumped to, active until they scroll.
    jumped_header: Option<JumpedHeader>,
    /// The editor has changed `content` since the outline was parsed, so the
    /// outline's offsets are from an older text. Only a load or reload
    /// parses the outline again (devlog 146).
    outline_stale: bool,
    scroll_offset: f32,
    pending_scroll_offset: Option<f32>,
    /// A heading the outline click or a `#fragment` link wants to scroll to
    /// whose position is not recorded yet. The renderer keeps measuring
    /// toward it (`measure_to_source`), and the post-render step jumps once
    /// the position is there (`resolve_header_jump`, devlog 115).
    pending_header_jump: Option<PendingHeaderJump>,
    /// "Load images" was clicked for this tab while remote images are set to
    /// Ask (#289). Session only.
    remote_images_allowed: bool,
    /// A find-bar jump in progress, armed by `scroll_to_active_match`
    /// (jump_match / search-open / tab-switch / query-rebuild). The renderer
    /// measures toward the match, and the post-render step scrolls once its
    /// position is recorded (`resolve_search_jump`, devlog 130). The jump is
    /// consumed by its last scroll: a correction that re-fired every frame
    /// while `active_search_y` stays populated fought the user's wheel input
    /// and locked the view to the match (issue #19, devlog 031).
    pending_search_jump: Option<PendingSearchJump>,
    /// Where to keep the reader after a reload (devlog 157). Passed to the
    /// viewer until it releases it: the reader scrolled, the app scrolled the
    /// view, or the tab left the preview.
    reload_anchor: Option<ReloadAnchor>,
    /// A body line's height in the last preview pass: the bottom rule of
    /// `reload_anchor_for` counts in it.
    last_body_line_height: f32,
    /// What the last reload changed, painted as bars beside those blocks
    /// until the next change (devlog 157). Kept here because a reload
    /// replaces the cache that paints them.
    change_marks: Vec<std::ops::Range<usize>>,
    /// For each outline heading, whether a change mark touches its own text
    /// (devlog 169): the outline draws a dot beside it.
    changed_headers: Vec<bool>,
    /// A jump to a change (F7, devlog 169) or to a footnote or its
    /// reference (`jump_to_source`, devlog 177) whose unit may not be
    /// measured yet: its source offset.
    pending_change_jump: Option<usize>,
    /// Where a zoom step keeps the reader until the new zoom is in effect
    /// (#375, devlog 191).
    pending_zoom_anchor: Option<ZoomAnchor>,
    /// The scroll offset when `settle_change_jump` last asked for one, and
    /// how many times it has: a jump near the end is clamped against an
    /// extent that may still grow, so it asks again until the offset holds.
    change_jump_reveal: Option<(f32, u8)>,
    /// The change the last jump went to, while it may still be on screen: a
    /// view clamped at the document's end cannot bring it to the reading
    /// line, and the next jump must not pick it again.
    change_cursor: Option<usize>,
    /// A preview pass ran since the last reload. Until then a reload adds its
    /// marks to the earlier ones, so changes made while the tab was not shown
    /// stay marked.
    shown_since_reload: bool,
    last_content_height: f32,
    last_viewport_height: f32,
    content_lines: usize,
    /// Words in `content`, shown in the top bar with a reading time
    /// (devlog 179): counted by the load's parse, and again in Edit mode
    /// at most every `WORD_RECOUNT_INTERVAL` while the text changes.
    word_count: usize,
    /// The editor changed `content` since `word_count` was counted.
    words_dirty: bool,
    /// When Edit mode last counted the words (egui's `input.time`).
    words_counted_at: f64,
    local_links: Vec<String>,
    /// The file each `[[wikilink]]` hook in `local_links` resolved to; a
    /// wikilink that names no file found is missing (devlog 149).
    wikilink_paths: HashMap<String, PathBuf>,
    /// The `content_version` and Explorer `tree_version` that
    /// `wikilink_paths` was resolved for (`resolve_wikilinks`).
    wikilinks_resolved_for: Option<(u64, u64)>,
    /// Source spans of `<details>` and `<summary>` tags the renderer hides
    /// (devlog 152): the find bar does not count matches there.
    details_hidden: Vec<std::ops::Range<usize>>,
    /// Cached base URI for markdown image/link resolution (e.g. "file:///path/to/dir/")
    base_uri: String,
    /// Back / Forward steps (devlog 192): other documents, and places in
    /// this one an outline click, a `#fragment` link or a footnote left.
    history_back: Vec<HistoryEntry>,
    history_forward: Vec<HistoryEntry>,
    /// The document this tab last left and where (devlog 192), for the app
    /// to remember in the recent files (`take_left_place`).
    left_place: Option<HistoryEntry>,
    /// Documents this tab left since the app last took them, with the
    /// reader's fold choices there (devlog 200; `take_left_folds`).
    left_folds: Vec<(PathBuf, Vec<(u64, bool)>)>,
    /// The document was loaded and has not been given its remembered fold
    /// choices yet (`MarkdownApp::sync_tab_folds`). Its cache's states are
    /// not the reader's until then, so nothing records them.
    folds_wanted: bool,
    /// Cached matches for the current search query; empty when bar is closed or query is empty
    search_matches: Vec<SearchMatch>,
    /// Monotonic counter bumped on every content load/reload. Used as the
    /// invalidation key for the renderer's per-document scroll cache so
    /// parsed events and split_points can survive across frames without
    /// re-hashing the entire content.
    content_version: u64,
    /// Preview, Edit (a TextEdit instead of CommonMarkViewer) or Split (both
    /// side by side, devlog 213). Read through `is_editing` and
    /// `shows_preview`.
    view_mode: ViewMode,
    /// Split mode's scroll sync between the editor and the preview.
    split_sync: SplitSync,
    /// When Split mode last parsed the edited text again for the outline,
    /// the link hooks and the word count (egui's `input.time`).
    split_parsed_at: f64,
    /// How long the last preview pass on a new text took, in seconds: the
    /// parse and first layout an edit costs the preview (devlog 215).
    preview_change_cost: f64,
    /// The text changed since the last preview pass, so the next one is
    /// timed for `preview_change_cost`. A mode switch re-lays the same
    /// text out without parsing it again, so it does not count.
    time_next_pass: bool,
    /// Split mode, when the preview is slow to take a new text (devlog
    /// 215): the text it shows, as of the last pause in typing. `None`: it
    /// shows `content`.
    split_preview: Option<String>,
    /// When the editor last changed the text while the preview keeps an
    /// older one (egui's `input.time`); `None` while it shows the editor's.
    split_edited_at: Option<f64>,

    /// Split mode's pane widths (editor, preview) in the last frame, so a
    /// frame that changes them (the divider, the window, a sidebar) keeps
    /// each pane's text (`keep_split_places`, devlog 216). `None` until
    /// Split mode draws.
    split_widths: Option<(f32, f32)>,
    /// Snapshot of the on-disk content at last load/save. The edit buffer is
    /// dirty when `content != saved_content`.
    saved_content: String,
    /// "Saved ✓" / "Save failed" flash trigger for the edit toolbar
    /// (true = success, false = failure).
    save_flash: Option<(bool, Instant)>,
    /// Scroll ratio (0..=1) captured when entering edit mode, applied to the
    /// editor's ScrollArea on its first frame.
    pending_edit_scroll: Option<f32>,
    /// The editor offset computed from `pending_edit_scroll` once the editor's
    /// content height is known, applied through the ScrollArea's offset
    /// builder on the following frame (egui 0.37 keeps `State::offset`
    /// private; the old direct `State` store also took effect one frame later).
    pending_edit_offset: Option<f32>,
    /// The editor's focus and selection, kept through a scrollbar press (#258).
    edit_focus: EditorFocus,
    /// View-mode content height captured when entering edit mode; converts
    /// the edit scroll ratio back to an absolute offset when leaving edit.
    pre_edit_view_content_height: f32,
    /// Where the editor opens (devlog 175): the source byte of the unit at
    /// the top of the preview and how far the pane top was below that unit's
    /// top. Placed on the editor's first frame; the ratio in
    /// `pending_edit_scroll` is only the fallback when nothing was measured.
    pending_edit_target: Option<(usize, f32)>,
    /// The editor's text at the top of its pane, from its last frame: the
    /// source byte that opens the top row and how far the pane top is below
    /// that row. Leaving Edit mode anchors the preview there.
    edit_top: Option<(usize, f32)>,
    /// The target the editor's last frame placed (`pending_edit_target`
    /// taken), until a frame shows it at the top: meanwhile `edit_top` was
    /// read at the offset before the placement, and this is the editor's
    /// text (devlog 216).
    edit_placing: Option<(usize, f32)>,
    /// The documents of this tab read from standard input (`md-viewer -`)
    /// or a web address (devlog 212), kept so Back can return to them after
    /// a link was followed: they exist nowhere else. Empty for tabs opened
    /// from a file. One per pseudo path: a web tab that followed links to
    /// other web documents (devlog 217) holds each one its history still
    /// reaches (`prune_virtual_docs`).
    virtual_docs: Vec<VirtualDocument>,
}

impl Tab {
    fn compute_base_uri(path: &std::path::Path) -> String {
        path.parent()
            .map(|p| format!("file://{}/", p.display()))
            .unwrap_or_else(|| "file://".to_string())
    }

    fn new(path: PathBuf) -> io::Result<Self> {
        // Canonicalize path for consistent comparison with watcher events
        let path = path.canonicalize().unwrap_or(path);
        let content = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        Ok(Self::with_content(path, content))
    }

    /// A tab for Markdown read from standard input (`md-viewer -`). Its
    /// pseudo path `<base_dir>/<stdin>` makes relative links and images
    /// resolve against `base_dir`; nothing is read from or written to it,
    /// and it is not watched, saved in the session or added to Recent Files.
    fn from_stdin(markdown: &str, base_dir: &Path) -> Self {
        let path = base_dir.join(STDIN_DOCUMENT_NAME);
        let mut tab = Self::with_content(path.clone(), markdown.to_owned());
        tab.keep_virtual_doc(VirtualDocument {
            path,
            markdown: markdown.to_owned(),
            url: None,
        });
        tab
    }

    /// A tab for Markdown read from the web address `url` (devlog 212),
    /// backed like the standard-input tab: its pseudo path
    /// `<base_dir>/<url-…>` is never read or written, and it is not watched,
    /// saved in the session or added to Recent Files. Relative links and
    /// images resolve against the address's folder (`base_uri`); its links
    /// are left to the renderer except `#fragment`s, so a relative link opens
    /// the web address it resolves to (`url_fetch::resolve_link`).
    fn from_url(url: &str, markdown: &str, base_dir: &Path) -> Self {
        let path = base_dir.join(url_document_name(url));
        let mut tab = Self::with_content(path.clone(), markdown.to_owned());
        tab.keep_virtual_doc(VirtualDocument {
            path,
            markdown: markdown.to_owned(),
            url: Some(url.to_owned()),
        });
        // `with_content` could not know the address. Its link hooks did
        // not need it: they are the document's fragments and wikilinks.
        tab.base_uri = tab.document_base_uri();
        tab
    }

    /// The document this tab keeps in memory at the pseudo path `path`.
    fn virtual_doc_at(&self, path: &Path) -> Option<&VirtualDocument> {
        if !is_virtual_document(path) {
            return None;
        }
        self.virtual_docs.iter().find(|doc| doc.path == path)
    }

    /// Keep `doc` for Back, in place of the one at its path.
    fn keep_virtual_doc(&mut self, doc: VirtualDocument) {
        match self
            .virtual_docs
            .iter_mut()
            .find(|kept| kept.path == doc.path)
        {
            Some(kept) => *kept = doc,
            None => self.virtual_docs.push(doc),
        }
    }

    /// Forget the documents kept in memory that neither the tab nor its
    /// history shows any more (devlog 217): each can be 10 MiB.
    fn prune_virtual_docs(&mut self) {
        let Self {
            virtual_docs,
            path,
            history_back,
            history_forward,
            ..
        } = self;
        virtual_docs.retain(|doc| {
            doc.path == *path
                || history_back
                    .iter()
                    .chain(history_forward.iter())
                    .any(|entry| entry.path == doc.path)
        });
    }

    /// Show the web document `url`, read as `markdown`, in this tab
    /// (devlog 217) as a step Back returns from: the reader's place in the
    /// document shown is pushed, and the new one is kept in memory at its
    /// pseudo path in `base_dir`, as `from_url` keeps it. The same address
    /// again only takes the new text.
    fn open_web_document(&mut self, url: &str, markdown: String, base_dir: &Path) {
        let path = base_dir.join(url_document_name(url));
        let here = self.here();
        let another = path != self.path;
        self.keep_virtual_doc(VirtualDocument {
            path: path.clone(),
            markdown,
            url: Some(url.to_owned()),
        });
        self.load_virtual_doc(&path);
        if another {
            self.left_place = Some(here.clone());
            self.push_history_step(here);
        }
        self.prune_virtual_docs();
    }

    /// Whether the document shown is the one read from standard input.
    fn is_stdin(&self) -> bool {
        is_stdin_document(&self.path)
            && self
                .virtual_doc_at(&self.path)
                .is_some_and(|doc| doc.url.is_none())
    }

    /// The web address of the document shown, if it was read from one.
    fn source_url(&self) -> Option<&str> {
        self.virtual_doc_at(&self.path)
            .and_then(|doc| doc.url.as_deref())
    }

    /// Whether the document shown has no file on disk (standard input or a
    /// web address): no Edit mode, reload, watch or save, and it is not
    /// saved in the session or the recent files.
    fn is_virtual(&self) -> bool {
        self.is_stdin() || self.source_url().is_some()
    }

    /// Where the document shown lives, for the top bar and the tab's hover
    /// text: its web address, or its path.
    fn location(&self) -> String {
        self.source_url()
            .map_or_else(|| self.path.display().to_string(), str::to_owned)
    }

    /// What relative links and images resolve against: the web document's
    /// folder, else the file's.
    fn document_base_uri(&self) -> String {
        match self.source_url() {
            Some(url) => url_fetch::url_base(&url_fetch::raw_url(url)),
            None => Self::compute_base_uri(&self.path),
        }
    }

    /// Whether the document shown is a file that exists: those are watched
    /// and saved in the session. Standard input, web documents and deleted
    /// files are not.
    fn has_file(&self) -> bool {
        !self.is_virtual() && self.path.exists()
    }

    /// The editor changed the text since it was read or saved (devlog
    /// 214), in any view mode: leaving Edit keeps the unsaved text.
    /// Standard input and web documents have nothing to save to.
    fn has_unsaved_edits(&self) -> bool {
        !self.is_virtual() && self.content != self.saved_content
    }

    /// Whether Back (`back`) or Forward would load another document, which
    /// replaces the text; a step within this one keeps it.
    fn history_leaves_document(&self, back: bool) -> bool {
        let entry = if back {
            self.history_back.last()
        } else {
            self.history_forward.last()
        };
        entry.is_some_and(|entry| entry.path != self.path)
    }

    /// Whether a reload changed the document since the tab was last shown:
    /// the tab bar marks it (devlog 170). Only the active tab gets preview
    /// passes, so a tab reloaded in the background keeps the mark until the
    /// reader switches to it.
    fn has_unseen_changes(&self) -> bool {
        !self.change_marks.is_empty() && !self.shown_since_reload && self.shows_preview()
    }

    /// Count the words again after an edit, at most every
    /// `WORD_RECOUNT_INTERVAL` seconds (`now` is egui's `input.time`).
    /// Returns how long to wait before an edit that is still uncounted can
    /// be counted, so the caller can ask for a repaint then.
    fn refresh_word_count(&mut self, now: f64) -> Option<f64> {
        // Split mode counts them with its parse of the edited text
        // (`refresh_split_parse`), which waits for the preview.
        if !self.words_dirty || self.view_mode == ViewMode::Split {
            return None;
        }
        let since = now - self.words_counted_at;
        if since < WORD_RECOUNT_INTERVAL {
            return Some(WORD_RECOUNT_INTERVAL - since);
        }
        self.word_count = count_words(&self.content);
        self.words_dirty = false;
        self.words_counted_at = now;
        None
    }

    fn with_content(path: PathBuf, content: String) -> Self {
        let (parsed, local_links, details_hidden, stats) =
            parse_document_with_stats(&content, &path);
        let content_lines = content.lines().count();
        let base_uri = Self::compute_base_uri(&path);
        let local_links = document_link_hooks(&path, local_links);

        let mut cache = CommonMarkCache::default();
        for link in &local_links {
            cache.add_link_hook(link);
        }

        let saved_content = content.clone();
        Self {
            id: egui::Id::unique(&path),
            path,
            content,
            cache,
            document_title: parsed.document_title,
            outline_headers: parsed.outline_headers,
            collapsed_headers: HashSet::new(),
            active_header: None,
            jumped_header: None,
            outline_stale: false,
            scroll_offset: 0.0,
            pending_scroll_offset: None,
            pending_header_jump: None,
            remote_images_allowed: false,
            pending_search_jump: None,
            reload_anchor: None,
            last_body_line_height: 0.0,
            change_marks: Vec::new(),
            changed_headers: Vec::new(),
            pending_change_jump: None,
            pending_zoom_anchor: None,
            change_jump_reveal: None,
            change_cursor: None,
            shown_since_reload: false,
            last_content_height: 0.0,
            last_viewport_height: 0.0,
            content_lines,
            word_count: stats.words,
            words_dirty: false,
            words_counted_at: f64::NEG_INFINITY,
            local_links,
            wikilink_paths: HashMap::new(),
            wikilinks_resolved_for: None,
            details_hidden,
            base_uri,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            left_place: None,
            left_folds: Vec::new(),
            folds_wanted: true,
            search_matches: Vec::new(),
            content_version: 1,
            view_mode: ViewMode::Preview,
            split_sync: SplitSync::default(),
            split_parsed_at: f64::NEG_INFINITY,
            preview_change_cost: 0.0,
            time_next_pass: true,
            split_preview: None,
            split_edited_at: None,

            split_widths: None,
            saved_content,
            save_flash: None,
            pending_edit_scroll: None,
            pending_edit_offset: None,
            edit_focus: EditorFocus::default(),
            pre_edit_view_content_height: 0.0,
            pending_edit_target: None,
            edit_top: None,
            edit_placing: None,
            virtual_docs: Vec::new(),
        }
    }

    /// The editor is shown (Edit or Split mode, devlog 213): the text can be
    /// changed and saved.
    fn is_editing(&self) -> bool {
        self.view_mode.is_editing()
    }

    /// The rendered document is shown (Preview or Split mode).
    fn shows_preview(&self) -> bool {
        self.view_mode.shows_preview()
    }

    /// Switch between the rendered view and the editor, as Ctrl+E does from
    /// Preview or Edit mode.
    #[cfg(test)]
    fn set_edit_mode(&mut self, to_edit: bool) {
        self.set_view_mode(if to_edit {
            ViewMode::Edit
        } else {
            ViewMode::Preview
        });
    }

    /// The unit at the top of the preview: its source byte and how far the
    /// pane top is below its top (devlog 175).
    fn preview_top(&self) -> Option<(usize, f32)> {
        self.cache
            .measured_units(self.id, self.scroll_offset..self.scroll_offset + 1.0)
            .into_iter()
            .next()
            .map(|unit| (unit.source.start, self.scroll_offset - unit.top))
    }

    /// Switch to Preview, Edit or Split mode (DSH-better-sidebar-style mode
    /// toggle), keeping the text at the top of the pane. Standard input and
    /// web documents have no file to edit and save, so they stay in Preview.
    fn set_view_mode(&mut self, to: ViewMode) {
        let from = self.view_mode;
        if from == to || (to.is_editing() && self.is_virtual()) {
            return;
        }
        self.reload_anchor = None;
        self.change_marks.clear();
        self.changed_headers.clear();
        self.pending_change_jump = None;
        self.change_cursor = None;
        self.cache.clear_change_marks();
        // Across the mode switch the text at the top of the pane stays there
        // (devlog 175): the preview's top unit opens the editor, the editor's
        // top row anchors the preview. A ratio of the scroll range is only the
        // fallback: images, diagrams and formulas are one source line tall
        // and many rows on screen, so a ratio lands far from the text.
        let ratio = self.scroll_offset / self.last_content_height.max(1.0);
        if !from.is_editing() {
            // Preview -> Edit or Split: the editor opens at the preview's
            // top unit.
            self.pending_edit_target = self.preview_top();
            self.pending_edit_scroll = self.pending_edit_target.is_none().then_some(ratio);
            self.pre_edit_view_content_height = self.last_content_height;
            self.edit_top = None;
        } else if to.is_editing() {
            // Edit <-> Split: the editor moves to another pane, whose scroll
            // state is its own, and opens at the text it showed (devlog 213).
            self.pending_edit_target = self.edit_top;
            self.pending_edit_scroll = None;
        } else if let Some((source, delta)) = self.edit_top.take() {
            self.pending_scroll_offset = None;
            self.reload_anchor = Some(ReloadAnchor {
                anchor: ScrollAnchor::Source { source, delta },
                base: None,
            });
        } else if from == ViewMode::Split {
            // Split -> Preview with nothing measured in the editor: the
            // preview's own offset, at the wider width.
            self.pending_scroll_offset = Some(self.scroll_offset);
        } else {
            // Leaving edit: first-frame estimate for the view; the
            // renderer's own correctives refine it after.
            self.pending_scroll_offset = Some(ratio * self.pre_edit_view_content_height.max(1.0));
        }
        if to == ViewMode::Split {
            // The editor leads at first: the preview follows the text it
            // opens at (devlog 213).
            self.split_sync = SplitSync::default();
            self.split_parsed_at = f64::NEG_INFINITY;
            // The panes' first widths are no resize (devlog 216).
            self.split_widths = None;
        }
        // A document whose preview is slow to take a new text keeps the
        // one it shows while the reader types (devlog 215); other modes
        // show `content` itself.
        self.split_edited_at = None;
        self.split_preview =
            (to == ViewMode::Split && self.split_preview_slow()).then(|| self.content.clone());
        self.view_mode = to;
        self.cache.clear_scrollable();
        self.content_version = self.content_version.wrapping_add(1);
    }

    /// Split mode, after both panes' passes (devlog 213): move the pane
    /// that follows to the leader's text when the leader's top changed.
    /// `editor_settled` is false while the editor waits for a placement, so
    /// its top is not the reader's yet. Returns whether a pane was moved.
    fn sync_split_panes(&mut self, editor_settled: bool) -> bool {
        // While the preview keeps an older text (devlog 215) its bytes are
        // not the editor's: the panes sync again once it takes the text.
        if self.view_mode != ViewMode::Split || self.split_edited_at.is_some() {
            return false;
        }
        let editor = self.edit_top.filter(|_| editor_settled);
        // A preview the sync is moving (its anchor measured toward, or a
        // move waiting for the next pass) has no top of the reader's yet.
        let preview_moving = self.cache.scroll_anchor_moving(self.id)
            || self.cache.scroll_anchor_status(self.id) == Some(ScrollAnchorStatus::Measuring);
        let preview = self.preview_top().filter(|_| !preview_moving);
        match self.split_sync.step(
            editor.map(|(source, _)| source),
            preview.map(|(source, _)| source),
        ) {
            Some(SplitPane::Preview) => {
                let (source, delta) = editor.expect("the editor led with a top");
                self.pending_scroll_offset = None;
                self.reload_anchor = Some(ReloadAnchor {
                    anchor: ScrollAnchor::Source { source, delta },
                    base: None,
                });
                true
            }
            Some(SplitPane::Editor) => {
                self.pending_edit_target = preview;
                true
            }
            None => false,
        }
    }

    /// Split mode: the editor changed the text (devlog 213). The preview
    /// parses it again (`content_version`), and the editor leads: its text
    /// is synced to the preview again, whose layout changed. The find
    /// bar's byte ranges belong to the older text until the next parse.
    /// A preview slow to take a new text keeps the one it shows until
    /// typing pauses (devlog 215, `refresh_split_parse`); `now` is egui's
    /// `input.time`.
    fn split_edited(&mut self, now: f64) {
        self.split_sync.leader = SplitPane::Editor;
        if self.split_preview.is_some() {
            self.split_edited_at = Some(now);
            return;
        }
        self.preview_takes_content();
    }

    /// The preview parses `content` again: its version moves on, the find
    /// bar's byte ranges belong to the older text, and the leader's text is
    /// synced again into the new layout.
    fn preview_takes_content(&mut self) {
        self.content_version = self.content_version.wrapping_add(1);
        self.time_next_pass = true;
        self.search_matches.clear();
        self.split_sync.preview_relaid_out();
    }

    /// Whether the last preview pass on a new text was too slow to follow
    /// each keystroke in Split mode (devlog 215).
    fn split_preview_slow(&self) -> bool {
        self.preview_change_cost > SPLIT_LIVE_BUDGET
    }

    /// The text the preview shows: `content`, or in Split mode on a
    /// document slow to lay out, the text as of the last pause in typing
    /// (devlog 215). The find bar's byte ranges are this text's.
    fn preview_text(&self) -> &str {
        self.split_preview.as_deref().unwrap_or(&self.content)
    }

    /// After a preview pass that took `seconds` (devlog 215). The first
    /// pass on a new text gives what an edit costs the preview: in Split
    /// mode a slow one makes the preview keep its text while the reader
    /// types, and a fast one lets it follow each keystroke again.
    fn preview_pass_timed(&mut self, seconds: f64) {
        if !std::mem::take(&mut self.time_next_pass) {
            return;
        }
        self.preview_change_cost = seconds;
        // An edit made while the preview keeps an older text waits for its
        // pause; until then `split_preview` is the text the pass showed.
        if self.view_mode != ViewMode::Split || self.split_edited_at.is_some() {
            return;
        }
        if !self.split_preview_slow() {
            self.split_preview = None;
        } else if self.split_preview.is_none() {
            self.split_preview = Some(self.content.clone());
        }
    }

    /// Split mode, before the panes' passes (devlog 216): a pane now
    /// `editor_width` / `preview_width` wide that had another width last
    /// frame (the divider dragged, the window or a sidebar resized) keeps
    /// the text at its top while its text wraps anew. The editor is placed
    /// again at its text: the target being placed, else its top. The preview
    /// keeps its anchor, else anchors its top unit. The viewer releases an
    /// anchor set under another width, so the preview's scroll state is
    /// forgotten too (the new width forgets its layout anyway) and the
    /// anchor is a fresh one under the new width. The lead stays: each pane
    /// keeps its own text, and the sync goes on from there. Returns whether
    /// a width changed.
    fn keep_split_places(&mut self, editor_width: f32, preview_width: f32) -> bool {
        let Some((last_editor, last_preview)) =
            self.split_widths.replace((editor_width, preview_width))
        else {
            return false;
        };
        if editor_width != last_editor {
            // `edit_top` is the reader's only once no offset waits.
            let top = self.edit_top.filter(|_| self.pending_edit_offset.is_none());
            if let Some(place) = self.pending_edit_target.or(self.edit_placing).or(top) {
                self.pending_edit_target = Some(place);
            }
        }
        if preview_width != last_preview {
            let anchor = self.reload_anchor.take().or_else(|| {
                // At the very top the top stays without one.
                let (source, delta) = self.preview_top().filter(|_| self.scroll_offset >= 0.5)?;
                Some(ReloadAnchor {
                    anchor: ScrollAnchor::Source { source, delta },
                    base: None,
                })
            });
            if anchor.is_some() {
                self.reload_anchor = anchor;
                self.cache.clear_scrollable_with_id(self.id);
            }
        }
        (editor_width, preview_width) != (last_editor, last_preview)
    }

    /// Whether a scroll or a jump waits for the preview: an offset (a key,
    /// a find-bar step), or a heading, find-bar or change jump.
    fn preview_scroll_requested(&self) -> bool {
        self.pending_scroll_offset.is_some()
            || self.pending_header_jump.is_some()
            || self.pending_search_jump.is_some()
            || self.pending_change_jump.is_some()
    }

    /// Split mode (devlog 213): parse the edited text again for the
    /// outline, the link hooks, the hidden `<details>` spans and the word
    /// count, at most every `WORD_RECOUNT_INTERVAL` seconds (`now` is
    /// egui's `input.time`), so the outline and links follow the preview.
    /// A preview slow to take a new text (devlog 215) takes the editor's
    /// once typing has paused for `split_pause`, and this parse with it,
    /// so the outline's offsets and the find bar's matches stay the
    /// preview's.
    /// Returns `Ok(true)` when it parsed, `Err(wait)` while an edit waits.
    fn refresh_split_parse(&mut self, now: f64) -> Result<bool, f64> {
        if self.view_mode != ViewMode::Split
            || (!self.outline_stale && self.split_edited_at.is_none())
        {
            return Ok(false);
        }
        if let Some(edited) = self.split_edited_at {
            let wait = split_pause(self.preview_change_cost) - (now - edited);
            if wait > 0.0 {
                return Err(wait);
            }
            self.split_edited_at = None;
            if let Some(text) = self.split_preview.as_mut() {
                text.clone_from(&self.content);
            }
            self.preview_takes_content();
        } else {
            let since = now - self.split_parsed_at;
            if since < WORD_RECOUNT_INTERVAL {
                return Err(WORD_RECOUNT_INTERVAL - since);
            }
        }
        self.split_parsed_at = now;
        let (parsed, local_links, details_hidden, stats) =
            parse_document_with_stats(&self.content, &self.path);
        if parsed.outline_headers.len() != self.outline_headers.len() {
            self.collapsed_headers.clear();
        }
        self.document_title = parsed.document_title;
        self.outline_headers = parsed.outline_headers;
        self.active_header = self
            .active_header
            .filter(|&index| index < self.outline_headers.len());
        self.jumped_header = None;
        self.outline_stale = false;
        self.details_hidden = details_hidden;
        self.word_count = stats.words;
        self.words_dirty = false;
        self.words_counted_at = now;
        self.content_lines = self.content.lines().count();
        let hooked: HashSet<&String> = self.local_links.iter().collect();
        let added: Vec<&String> = local_links
            .iter()
            .filter(|link| !hooked.contains(link))
            .collect();
        for link in added {
            self.cache.add_link_hook(link);
        }
        self.local_links = local_links;
        Ok(true)
    }

    /// After an editor frame whose text laid out as `galley`, its top
    /// `galley_top` into the scrolled content, scrolled to `offset`
    /// (devlog 175): place a pending target, the text the preview showed, at
    /// the top of the pane, and record the text at the top for leaving Edit
    /// mode. Returns whether a placement waits for the next frame.
    fn editor_frame(&mut self, galley: &egui::Galley, galley_top: f32, offset: f32) -> bool {
        self.edit_placing = self.pending_edit_target.take();
        let placed = self.edit_placing.map(|(source, delta)| {
            let index = byte_to_char_index(&self.content, source);
            let row_top = galley
                .pos_from_cursor(egui::text::CCursor::new(index))
                .top();
            self.pending_edit_offset = Some((galley_top + row_top + delta).max(0.0));
        });
        let pane_top = offset - galley_top;
        let top = galley.cursor_from_pos(egui::vec2(0.0, pane_top));
        let byte = char_index_to_byte(&self.content, top.index.0);
        // A blank line at the top belongs to the block above it in the
        // preview: anchor the text after it, starting below the pane top.
        let text = self.content[byte..]
            .find(|c: char| !c.is_whitespace())
            .map_or(byte, |skip| byte + skip);
        let row_top = galley
            .pos_from_cursor(egui::text::CCursor::new(byte_to_char_index(
                &self.content,
                text,
            )))
            .top();
        let delta = pane_top - row_top;
        self.edit_top = Some((text, if text == byte { delta.max(0.0) } else { delta }));
        placed.is_some()
    }

    fn title(&self) -> String {
        if self.is_stdin() {
            return STDIN_TAB_TITLE.to_string();
        }
        if let Some(url) = self.source_url() {
            return url_fetch::url_file_name(url);
        }
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Unknown".to_string())
    }

    /// Read the file again and show it, unless its text is the one shown:
    /// an agent rewriting a file unchanged, or our own save echoing back
    /// through the watcher, then keeps the layout, the outline's folds and
    /// the scroll position (devlog 157). Returns the change when the text
    /// changed.
    fn reload(&mut self) -> io::Result<Option<TextChange>> {
        // Nothing on disk to reload standard input or a web document from.
        if self.is_virtual() {
            return Ok(None);
        }
        let content = String::from_utf8_lossy(&fs::read(&self.path)?).into_owned();
        if content == self.content {
            return Ok(None);
        }
        let change = TextChange::new(&self.content, &content);
        let held = self.reload_anchor.take();
        // An anchor sitting on a guess keeps the text the reader was reading
        // (devlog 157): what changed for them is the diff from there.
        let from_base = held
            .as_ref()
            .and_then(|held| held.base.as_ref())
            .map(|base| TextChange::new(&base.text, &content));
        let anchor = self.reload_anchor_for(&change, from_base.as_ref(), held);
        // A jump in progress survives when the line it goes to did; it then
        // decides where the view goes. Their offsets are for the old text.
        let header_jump = self
            .pending_header_jump
            .map(|jump| change.map(jump.source_start))
            .filter(|mapped| mapped.unchanged);
        let search_jump = self
            .pending_search_jump
            .map(|jump| change.map(jump.source_start))
            .filter(|mapped| mapped.unchanged);
        // The heading the reader jumped to stays pinned in the outline when
        // its line did (devlog 145).
        let jumped = self
            .jumped_header
            .and_then(|jump| self.outline_headers.get(jump.index))
            .map(|header| change.map(header.source_start))
            .filter(|mapped| mapped.unchanged);
        self.apply_loaded_content(self.path.clone(), content, false);
        // Against the reader's text when a staged rewrite is under way: the
        // stages in between (an empty file) would mark everything.
        let marks = match &from_base {
            Some(from_base) => from_base.marks(),
            None if self.shown_since_reload => change.marks(),
            None => {
                let mut marks = change.marks();
                marks.extend(
                    self.change_marks
                        .iter()
                        .map(|mark| change.map_range(mark.clone())),
                );
                marks
            }
        };
        self.change_marks = merge_marks(marks);
        self.cache.set_change_marks(self.change_marks.clone());
        self.changed_headers = changed_headers(
            &self.outline_headers,
            &self.change_marks,
            self.content.len(),
        );
        // The marks are new: a jump to one of the old ones is void.
        self.pending_change_jump = None;
        self.change_cursor = None;
        self.shown_since_reload = false;
        self.pending_header_jump = header_jump.and_then(|mapped| {
            self.outline_headers
                .iter()
                .find(|header| header.source_start == mapped.offset)
                .map(PendingHeaderJump::new)
        });
        self.pending_search_jump = search_jump.map(|mapped| PendingSearchJump {
            source_start: mapped.offset,
            line_number: mapped.line + 1,
            located: false,
        });
        // Where it lands is decided anew: the view may move with the anchor.
        self.jumped_header = jumped.and_then(|mapped| {
            self.outline_headers
                .iter()
                .position(|header| header.source_start == mapped.offset)
                .map(|index| JumpedHeader {
                    index,
                    landed_at: None,
                })
        });
        self.reload_anchor =
            if self.pending_header_jump.is_some() || self.pending_search_jump.is_some() {
                None
            } else {
                anchor
            };
        // A pixel offset asked for in the old layout would release the anchor
        // and land in the wrong place; the anchor holds where it meant to go.
        if self.reload_anchor.is_some() {
            self.pending_scroll_offset = None;
        }
        Ok(Some(change))
    }

    /// After a reload with the find bar open: the matches of `query` in the
    /// new text, and the index of the one to keep active, the first at or
    /// after where the active match (at `active_start` in the old text) is
    /// now. The bar keeps its place instead of jumping to the first match
    /// while the reload anchor keeps the view (devlog 157).
    fn rebuild_search_after_reload(
        &mut self,
        query: &str,
        options: SearchOptions,
        active_start: Option<usize>,
        change: &TextChange,
    ) -> usize {
        self.rebuild_search(query, options);
        let Some(start) = active_start else {
            return 0;
        };
        let now = change.map(start).offset;
        self.search_matches
            .iter()
            .position(|found| found.byte_start >= now)
            .unwrap_or(0)
    }

    /// Where a step to `zoom` keeps this tab's reader (#375, devlog 191):
    /// the unit at the middle of the pane. An anchor still waiting for an
    /// earlier step keeps its text; none at the very top (the top stays) or
    /// while the view follows the end, and none in Edit mode, whose editor
    /// scrolls on its own.
    fn zoom_anchor(&self, zoom: f32) -> Option<ZoomAnchor> {
        if !self.shows_preview() {
            return None;
        }
        if let Some(waiting) = self.pending_zoom_anchor {
            return Some(ZoomAnchor { zoom, ..waiting });
        }
        let following_end = self
            .reload_anchor
            .as_ref()
            .is_some_and(|held| matches!(held.anchor, ScrollAnchor::End));
        if self.scroll_offset < 0.5 || following_end {
            return None;
        }
        let mid = self.scroll_offset + self.last_viewport_height / 2.0;
        let units = self.cache.measured_units(self.id, mid..mid + 1.0);
        middle_unit(&units, mid).map(|(source, into)| ZoomAnchor { source, into, zoom })
    }

    /// Turns a zoom step's anchor into the scroll anchor once `zoom_factor`
    /// (the zoom egui lays out with) is the step's: the pane is then
    /// `pane_height` tall, and the fresh anchor carries the new layout
    /// signature, which the viewer would release an older one for.
    fn apply_zoom_anchor(&mut self, zoom_factor: f32, pane_height: f32) {
        let Some(zoom_anchor) = self.pending_zoom_anchor else {
            return;
        };
        if (zoom_factor - zoom_anchor.zoom).abs() < 1e-4 {
            self.pending_zoom_anchor = None;
            self.reload_anchor = Some(ReloadAnchor {
                anchor: zoom_scroll_anchor(zoom_anchor, pane_height),
                base: None,
            });
        }
    }

    /// This frame's scroll requests for the preview: an offset asked for,
    /// and the source offset of a heading or find-bar jump in progress
    /// (devlogs 115, 130). Either wins over the reload anchor (devlog 157).
    fn take_scroll_requests(&mut self) -> (Option<f32>, Option<usize>) {
        let measure_target = [
            self.pending_header_jump.map(|jump| jump.source_start),
            self.pending_search_jump.map(|jump| jump.source_start),
            self.pending_change_jump,
        ]
        .into_iter()
        .flatten()
        .min();
        let pending = self.pending_scroll_offset.take();
        if pending.is_some() || measure_target.is_some() {
            self.reload_anchor = None;
        }
        (pending, measure_target)
    }

    /// What a preview pass left: the scroll position and sizes, and whether
    /// the viewer released the reload anchor (devlog 157).
    fn record_preview_pass(
        &mut self,
        output: &egui::scroll_area::ScrollAreaOutput<()>,
        body_line_height: f32,
    ) {
        self.scroll_offset = output.state.unclamped_offset().y;
        self.last_viewport_height = output.inner_rect.height();
        self.last_content_height = output.content_size.y;
        self.last_body_line_height = body_line_height;
        self.shown_since_reload = true;
        if self.cache.scroll_anchor_status(self.id) == Some(ScrollAnchorStatus::Released) {
            self.reload_anchor = None;
        }
    }

    /// Where to keep the reader across a reload whose line diff is `change`,
    /// from the layout of the text still shown (devlog 157):
    /// - an anchor the viewer has not released (`held`) is mapped on: the
    ///   view may not have reached it yet. One that sits on a guess is
    ///   mapped from the text it was taken from exactly (`from_base`, the
    ///   diff from its base to the new text);
    /// - at the top of the document, none, so text inserted at the top shows;
    /// - at the end of a fully measured document taller than the pane, the
    ///   end, so appended text shows;
    /// - otherwise the first unit on screen (a table row, else a block) the
    ///   reload left unchanged, at its distance from the top of the pane
    ///   (the top unit when every unit on screen changed).
    fn reload_anchor_for(
        &self,
        change: &TextChange,
        from_base: Option<&TextChange>,
        held: Option<ReloadAnchor>,
    ) -> Option<ReloadAnchor> {
        if !self.shows_preview() {
            return None;
        }
        if let Some(held) = held {
            return Some(match (held.anchor, held.base, from_base) {
                (ScrollAnchor::Source { .. }, Some(base), Some(from_base)) => {
                    ReloadAnchor::mapped(from_base, base.source, base.delta, || base)
                }
                (ScrollAnchor::Source { source, delta }, None, _) => {
                    ReloadAnchor::mapped(change, source, delta, || self.base_at(source, delta))
                }
                // The end, or an anchor this build does not know: as it is.
                (anchor, base, _) => ReloadAnchor { anchor, base },
            });
        }
        let offset = self.pending_scroll_offset.unwrap_or(self.scroll_offset);
        if offset <= 0.5 {
            return None;
        }
        let deepest = self.last_content_height - self.last_viewport_height;
        let fully_measured = self.cache.measured_source_end(self.id).is_none();
        if fully_measured
            && deepest > 0.0
            && offset >= deepest - OUTLINE_BOTTOM_BODY_LINES * self.last_body_line_height
        {
            return Some(ReloadAnchor::end());
        }
        let units = self
            .cache
            .measured_units(self.id, offset..offset + self.last_viewport_height.max(1.0));
        let unit = units
            .iter()
            .find(|unit| !change.changed(unit.source.clone()))
            .or_else(|| units.first())?;
        let (source, delta) = (unit.source.start, offset - unit.top);
        Some(ReloadAnchor::mapped(change, source, delta, || {
            self.base_at(source, delta)
        }))
    }

    /// The shown text as the base of an anchor at `source` (devlog 157).
    fn base_at(&self, source: usize, delta: f32) -> AnchorBase {
        AnchorBase {
            text: self.content.clone(),
            source,
            delta,
        }
    }

    /// Atomic save: write a temp file next to the target, then rename over
    /// it (mirrors the dsh-better-sidebar editor's tmp+rename save path).
    /// On success `saved_content` is refreshed so the buffer is no longer
    /// dirty.
    fn save_to_disk(&mut self) -> io::Result<()> {
        // Never create a `<stdin>` or `<url-…>` file next to the user's
        // documents.
        if self.is_virtual() {
            let what = if self.is_stdin() {
                "standard input"
            } else {
                "a web document"
            };
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("{what} has no file to save to"),
            ));
        }
        let tmp = PathBuf::from(format!(
            "{}.mdv-tmp-{}",
            self.path.display(),
            std::process::id()
        ));
        fs::write(&tmp, &self.content)?;
        if let Err(error) = fs::rename(&tmp, &self.path) {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        self.saved_content = self.content.clone();
        Ok(())
    }

    /// Rebuild `search_matches` for `query`. Empty query clears matches.
    fn rebuild_search(&mut self, query: &str, options: SearchOptions) {
        // The preview's text: in Split mode it may keep an older one while
        // the reader types (devlog 215).
        self.search_matches =
            find_matches_with(self.preview_text(), query, options, &self.details_hidden);
    }

    /// The Markdown source of outline row `index`'s section, read from
    /// `content`, which holds the editor's unsaved changes too (devlog 146).
    /// Once the editor has changed the text, the outline's offsets no longer
    /// fit it: the text is parsed again and the row's heading found there by
    /// its title, counting the earlier headings with that title. `None` when
    /// the edited text no longer has the heading.
    /// An outline heading's link (devlog 188): `#anchor`, or with `with_file`
    /// the document's path before it. The anchor is the one the HTML export
    /// and GitHub give the heading, so the link reaches it in md-viewer
    /// (`find_fragment_target`), in an exported page and on GitHub.
    fn heading_link(&self, index: usize, with_file: bool) -> Option<String> {
        let header = self.outline_headers.get(index)?;
        let anchor = if header.anchor.is_empty() {
            heading_slug::heading_slug(&header.title)
        } else {
            header.anchor.clone()
        };
        Some(heading_link_text(&self.path, &anchor, with_file))
    }

    fn section_source(&self, index: usize) -> Option<&str> {
        let header = self.outline_headers.get(index)?;
        if !self.outline_stale {
            return section_markdown(&self.content, header);
        }
        let same_title = |h: &&Header| h.title == header.title;
        let occurrence = self.outline_headers[..index]
            .iter()
            .filter(same_title)
            .count();
        let current = parse_headers(&self.content).outline_headers;
        let heading = current.iter().filter(same_title).nth(occurrence)?;
        section_markdown(&self.content, heading)
    }

    /// Start a find-bar jump to match `index`. Nothing scrolls yet: the
    /// post-render step scrolls once the match's position or block is known
    /// (`resolve_search_jump`). Jumping to a line-ratio estimate first asked
    /// for an offset the renderer could only honour by measuring the whole
    /// document in one frame (devlog 130).
    fn start_search_jump(&mut self, index: usize) {
        if let Some(found) = self.search_matches.get(index) {
            self.pending_search_jump = Some(PendingSearchJump::new(found));
        }
    }

    /// Recompute the outline's active heading from this frame's scroll
    /// position and recorded heading positions (devlog 145). Called after the
    /// document pass with the body text's line height; returns whether the
    /// heading changed. While no position is known, as right after a reload,
    /// the previous heading stays.
    fn update_active_header(&mut self, body_line_height: f32) -> bool {
        // A heading the reader jumped to stays active until they scroll away
        // from where the jump landed.
        if let Some(jump) = self.jumped_header.as_mut() {
            // A reload anchor still measuring, or with a move for the next
            // pass, moves the view on: the pass that found the move is
            // discarded, and settling there pinned the old offset.
            let settled = self.pending_header_jump.is_none()
                && self.pending_scroll_offset.is_none()
                && self.cache.scroll_anchor_status(self.id) != Some(ScrollAnchorStatus::Measuring)
                && !self.cache.scroll_anchor_moving(self.id);
            match jump.landed_at {
                None if settled => jump.landed_at = Some(self.scroll_offset),
                Some(landed) if (self.scroll_offset - landed).abs() > 1.0 => {
                    self.jumped_header = None;
                }
                _ => {}
            }
        }
        if let Some(index) = self
            .jumped_header
            .map(|jump| jump.index)
            .filter(|&index| index < self.outline_headers.len())
        {
            let changed = self.active_header != Some(index);
            self.active_header = Some(index);
            return changed;
        }
        let headers = &self.outline_headers;
        // Headings before the end of the measured part have a position.
        let measured = match self.cache.measured_source_end(self.id) {
            Some(end) => headers.partition_point(|header| header.source_start < end),
            None => headers.len(),
        };
        let cache = &self.cache;
        let active = match active_heading(
            measured,
            |i| cache.get_header_position(&header_position_key(headers[i].source_start)),
            self.scroll_offset,
            self.last_viewport_height,
            self.last_content_height,
            OUTLINE_BOTTOM_BODY_LINES * body_line_height,
        ) {
            ActiveHeading::Unknown => self.active_header.filter(|&i| i < headers.len()),
            ActiveHeading::BeforeFirst => None,
            ActiveHeading::At(i) => Some(i),
        };
        let changed = active != self.active_header;
        self.active_header = active;
        changed
    }

    fn load_file(&mut self, path: &Path) -> io::Result<()> {
        if self.load_virtual_doc(path) {
            return Ok(());
        }
        let content = String::from_utf8_lossy(&fs::read(path)?).into_owned();
        self.apply_loaded_content(path.to_path_buf(), content, true);
        Ok(())
    }

    /// Show the document read from standard input or the web that this tab
    /// keeps at `path`, if it keeps one: Back returns to it, or a web link
    /// opened it here (devlog 217). It is read-only even if Back came from
    /// Edit mode.
    fn load_virtual_doc(&mut self, path: &Path) -> bool {
        let Some(markdown) = self.virtual_doc_at(path).map(|doc| doc.markdown.clone()) else {
            return false;
        };
        self.apply_loaded_content(path.to_path_buf(), markdown, true);
        self.view_mode = ViewMode::Preview;
        true
    }

    fn apply_loaded_content(&mut self, path: PathBuf, content: String, reset_scroll: bool) {
        // Another document (devlog 200): the one left keeps its folds for
        // the app to remember, and the new one waits for its own. A reload
        // carries the folds over the new cache, so they are still there to
        // save even when the tab is not shown before then.
        let kept_folds = if reset_scroll {
            if !self.folds_wanted && !self.is_virtual() {
                self.left_folds
                    .push((self.path.clone(), self.cache.fold_states().to_vec()));
            }
            self.folds_wanted = true;
            Vec::new()
        } else {
            self.cache.fold_states().to_vec()
        };
        self.content_lines = content.lines().count();
        self.content = content;
        self.saved_content = self.content.clone();
        // The preview shows the new text, and its first pass tells whether
        // Split mode can follow each keystroke on it (devlog 215).
        self.split_preview = None;
        self.split_edited_at = None;
        self.time_next_pass = true;
        self.path = path;
        self.id = egui::Id::unique(&self.path);
        self.cache = CommonMarkCache::default();
        if !kept_folds.is_empty() {
            self.cache.restore_fold_states(kept_folds);
        }
        self.content_version = self.content_version.wrapping_add(1);
        // The jumped-to heading may have moved or gone.
        self.jumped_header = None;
        if reset_scroll {
            self.scroll_offset = 0.0;
            self.pending_scroll_offset = None;
            self.reload_anchor = None;
            self.change_marks.clear();
            self.changed_headers.clear();
            self.pending_change_jump = None;
            self.change_cursor = None;
            // Another document; a reload keeps its heading until measured.
            self.active_header = None;
        }
        self.base_uri = self.document_base_uri();

        let (parsed, local_links, details_hidden, stats) =
            parse_document_with_stats(&self.content, &self.path);
        let local_links = document_link_hooks(&self.path, local_links);
        self.details_hidden = details_hidden;
        self.word_count = stats.words;
        self.words_dirty = false;
        self.document_title = parsed.document_title;
        self.outline_headers = parsed.outline_headers;
        self.collapsed_headers.clear();
        self.outline_stale = false;

        self.local_links = local_links;
        for link in &self.local_links {
            self.cache.add_link_hook(link);
        }

        // Stale byte ranges; caller rebuilds if search bar is open.
        self.search_matches.clear();
    }

    fn navigate_to_link(&mut self, link: &str) -> io::Result<bool> {
        // A same-document fragment scrolls this tab — no path resolution, no
        // history entry, the same semantics as clicking the heading in the
        // outline. Unmatched fragments do nothing rather than error: the
        // document opened fine, the anchor simply does not exist.
        if let Some(fragment) = link.strip_prefix('#') {
            let here = self.here();
            let jumped = apply_fragment_navigation(self, fragment);
            if jumped {
                self.push_history_step(here);
            }
            return Ok(jumped);
        }

        // Share resolution and error handling with the ctrl+click path. These
        // used to differ: #78 taught percent-decoding and `file://` handling
        // to `resolve_local_link_path`, but this function still did a raw
        // `join`, so a link with an encoded space opened in a new tab on
        // ctrl+click and silently did nothing on a plain click.
        let (destination, fragment) = split_link_fragment(link);
        let Some(target_path) = self.resolve_link(destination)? else {
            return Ok(false);
        };

        if target_path == self.path || !target_path.is_file() {
            return Ok(false);
        }
        let previous = self.here();
        self.load_file(&target_path)?;
        // `guide.md#section` opens the document *and* lands on the heading —
        // the #141 decision that an anchor selects a place in the document,
        // not just the document. Applied after `load_file`, whose
        // `reset_scroll` would otherwise clear it.
        if let Some(fragment) = &fragment {
            apply_fragment_navigation(self, fragment);
        }
        self.left_place = Some(previous.clone());
        self.push_history_step(previous);
        Ok(true)
    }

    /// Replace this tab's document and record a browser-like history entry.
    /// Returns whether navigation happened; failures leave history untouched.
    /// Jump to the next (or previous) change the last reload marked (devlog
    /// 169), from the unit on the reading line. Returns whether there was
    /// one to go to.
    fn jump_to_change(&mut self, forward: bool) -> bool {
        if !self.shows_preview() || self.change_marks.is_empty() {
            return false;
        }
        let targets: Vec<usize> = self
            .change_marks
            .iter()
            .map(|mark| change_target(&self.content, mark))
            .collect();
        let mut current = if self.scroll_offset <= 0.5 {
            // At the top every change is ahead, also one already on screen.
            0..0
        } else {
            let line = self.scroll_offset + search_target_inset(self.last_viewport_height);
            self.cache
                .measured_units(self.id, line..line + 1.0)
                .into_iter()
                .next()
                .map_or(0..0, |unit| unit.source)
        };
        // The last change jumped to, still on screen, counts as the current
        // one even where the view could not bring it to the reading line.
        if let Some(cursor) = self.change_cursor_on_screen() {
            current = current.start.min(cursor)..current.end.max(cursor + 1);
        }
        let Some(target) = next_change(&targets, current, forward) else {
            return false;
        };
        self.pending_change_jump = Some(target);
        self.change_jump_reveal = None;
        self.change_cursor = Some(target);
        self.pending_header_jump = None;
        self.pending_search_jump = None;
        true
    }

    /// Bring the unit holding source byte `target` to the reading line, as a
    /// change jump does (a footnote click, devlog 177). Unlike F7 it leaves
    /// the change cursor alone.
    fn jump_to_source(&mut self, target: usize) {
        if !self.shows_preview() {
            return;
        }
        self.pending_change_jump = Some(target);
        self.change_jump_reveal = None;
        self.pending_header_jump = None;
        self.pending_search_jump = None;
    }

    /// The last change jumped to, while its unit is on screen (devlog 169).
    fn change_cursor_on_screen(&self) -> Option<usize> {
        let cursor = self.change_cursor?;
        self.cache
            .measured_unit_top(self.id, cursor)
            .is_some_and(|top| {
                top >= self.scroll_offset - 0.5
                    && top < self.scroll_offset + self.last_viewport_height
            })
            .then_some(cursor)
    }

    /// Which of the marked changes the reader is on, counted from 0: the one
    /// last jumped to, while it is on screen (devlog 171).
    fn current_change(&self) -> Option<usize> {
        if !self.shows_preview() {
            return None;
        }
        let cursor = self.change_cursor_on_screen()?;
        self.change_marks
            .iter()
            .position(|mark| change_target(&self.content, mark) == cursor)
    }

    /// After a preview pass, move a pending jump to a change on (devlog
    /// 169): its unit's top to the reading line once measured; until then
    /// the renderer measures toward it (`take_scroll_requests`). Returns
    /// whether another frame is needed.
    fn settle_change_jump(&mut self) -> bool {
        let Some(target) = self.pending_change_jump else {
            return false;
        };
        match resolve_change_jump(
            target,
            self.cache.measured_unit_top(self.id, target),
            self.cache.measured_source_end(self.id),
        ) {
            ChangeJumpStep::Reveal(top) => {
                let want = (top - search_target_inset(self.last_viewport_height)).max(0.0);
                let (done, reveal) =
                    change_jump_landing(want, self.scroll_offset, self.change_jump_reveal);
                self.change_jump_reveal = reveal;
                if done {
                    self.pending_change_jump = None;
                    self.change_jump_reveal = None;
                    false
                } else {
                    self.pending_scroll_offset = Some(want);
                    true
                }
            }
            ChangeJumpStep::Wait => true,
            ChangeJumpStep::Stop => {
                self.pending_change_jump = None;
                false
            }
        }
    }

    /// Fold All (`open == false`) or Unfold All (devlog 210): every heading
    /// section of the document, through the renderer's `queue_fold_all`.
    /// The reader stays put: after Fold All at the heading that still
    /// shows above what they were reading (`outermost_section`), after
    /// Unfold All at the text in the middle of the pane, as a zoom step
    /// keeps it. Nothing moves at the top of the document.
    fn fold_all(&mut self, open: bool) {
        if !self.shows_preview() {
            return;
        }
        self.cache.queue_fold_all(open);
        if self.scroll_offset < 0.5 {
            return;
        }
        let anchor = if open {
            self.zoom_anchor(0.0)
                .map(|anchor| zoom_scroll_anchor(anchor, self.last_viewport_height))
        } else {
            self.active_header
                .and_then(|active| outermost_section(&self.outline_headers, active))
                .map(|index| ScrollAnchor::Source {
                    source: self.outline_headers[index].source_start,
                    delta: -FOLD_ALL_HEADING_INSET,
                })
        };
        if let Some(anchor) = anchor {
            self.pending_zoom_anchor = None;
            self.jumped_header = None;
            self.reload_anchor = Some(ReloadAnchor { anchor, base: None });
        }
    }

    /// Jump to outline heading `idx`, as an outline click does, and pin it
    /// as the active heading.
    fn jump_to_header(&mut self, idx: usize) {
        let Some(header) = self.outline_headers.get(idx) else {
            return;
        };
        self.jumped_header = Some(JumpedHeader {
            index: idx,
            landed_at: None,
        });
        // The renderer records the same source-stable key, so formatting
        // and duplicate display titles cannot redirect the click.
        let key = header_position_key(header.source_start);
        // A recorded position scrolls at once. A heading the
        // progressive measurement has not reached yet is measured
        // toward over the next frames, and the post-render step jumps
        // when its position is recorded (devlog 115). Jumping to a
        // line-ratio estimate first would ask for an offset past the
        // measured part, which lays out the whole document in one
        // frame.
        if let Some(y_pos) = self.cache.get_header_position(&key) {
            self.pending_scroll_offset = Some((y_pos - 50.0).max(0.0));
        } else {
            self.pending_header_jump = Some(PendingHeaderJump::new(header));
        }
    }

    /// Ctrl+↓ / Ctrl+↑ (devlog 178): jump to the next or previous outline
    /// heading from the active one, as an outline click does. Returns
    /// whether it jumped.
    fn jump_to_adjacent_header(&mut self, forward: bool) -> bool {
        if !self.shows_preview() {
            return false;
        }
        let active = self
            .active_header
            .filter(|&index| index < self.outline_headers.len());
        // At the active heading: just jumped to it, or scrolled to where a
        // jump to it lands. Then ↑ goes on to the one before it.
        let at_active = active.is_some_and(|index| {
            self.jumped_header.is_some_and(|jump| jump.index == index)
                || self
                    .cache
                    .get_header_position(&header_position_key(
                        self.outline_headers[index].source_start,
                    ))
                    .is_some_and(|y| {
                        ((y - HEADER_JUMP_INSET).max(0.0) - self.scroll_offset).abs() <= 1.0
                    })
        });
        let Some(target) = adjacent_heading(active, at_active, self.outline_headers.len(), forward)
        else {
            return false;
        };
        self.jump_to_header(target);
        true
    }

    /// The outline heading a quick-open heading row names (devlog 166):
    /// the one at `index` if it still has `title`, else the first with
    /// `title`, since the file may have changed since its headings were
    /// read.
    fn outline_heading(&self, index: usize, title: &str) -> Option<usize> {
        if self
            .outline_headers
            .get(index)
            .is_some_and(|header| header.title == title)
        {
            return Some(index);
        }
        self.outline_headers
            .iter()
            .position(|header| header.title == title)
    }

    fn navigate_to_path(&mut self, target_path: &Path) -> io::Result<bool> {
        let Ok(target_path) = target_path.canonicalize() else {
            return Ok(false);
        };
        if target_path == self.path || !target_path.is_file() {
            return Ok(false);
        }

        let previous = self.here();
        self.load_file(&target_path)?;
        self.left_place = Some(previous.clone());
        self.push_history_step(previous);
        Ok(true)
    }

    fn check_link_hooks(&self) -> Option<String> {
        for link in &self.local_links {
            if let Some(true) = self.cache.get_link_hook(link) {
                return Some(link.clone());
            }
        }
        None
    }

    /// Resolve this document's `[[wikilinks]]` (devlog 149) when it has been
    /// parsed again or the Explorer's files have changed since the last
    /// time. Called every frame, it otherwise returns at once. The
    /// Explorer's folder is searched only for a document inside it. Returns
    /// whether such a document has a note that was not found, so the caller
    /// can have the folder walked for it (`request_folder_notes`).
    fn resolve_wikilinks(&mut self, explorer: &FileExplorer) -> bool {
        let stamp = (self.content_version, explorer.tree_version);
        if self.wikilinks_resolved_for == Some(stamp) {
            return false;
        }
        self.wikilinks_resolved_for = Some(stamp);
        self.wikilink_paths.clear();
        // A web document's notes are web addresses next to it (devlog 217,
        // `web_document_click`), not files near its pseudo path.
        if self.source_url().is_some() {
            return false;
        }
        let notes: Vec<(&String, &str)> = self
            .local_links
            .iter()
            .filter_map(|key| Some((key, split_wikilink(key)?.0)))
            .filter(|(_, note)| !note.is_empty())
            .collect();
        if notes.is_empty() {
            return false;
        }
        let index = explorer
            .root
            .as_deref()
            .filter(|root| {
                root.canonicalize()
                    .is_ok_and(|root| self.path.starts_with(root))
            })
            .map(|root| NoteIndex::new(root, &explorer.tree, explorer.folder_notes()));
        let document_dir = self.path.parent().unwrap_or_else(|| Path::new("."));
        let mut missing = false;
        for (key, note) in notes {
            match resolve_wikilink(note, document_dir, index.as_ref()) {
                Some(path) => {
                    self.wikilink_paths.insert(key.clone(), path);
                }
                None => missing = true,
            }
        }
        missing && index.is_some()
    }

    fn can_go_back(&self) -> bool {
        !self.history_back.is_empty()
    }

    fn can_go_forward(&self) -> bool {
        !self.history_forward.is_empty()
    }

    fn navigate_back(&mut self) -> io::Result<bool> {
        let Some(entry) = self.history_back.last().cloned() else {
            return Ok(false);
        };
        let here = self.here();
        self.step_to(&entry)?;
        self.history_back.pop();
        self.history_forward.push(here);
        Ok(true)
    }

    fn navigate_forward(&mut self) -> io::Result<bool> {
        let Some(entry) = self.history_forward.last().cloned() else {
            return Ok(false);
        };
        let here = self.here();
        self.step_to(&entry)?;
        self.history_forward.pop();
        self.history_back.push(here);
        Ok(true)
    }

    /// Back or Forward to `entry` (devlog 192): its document, loaded only
    /// when it is another one, and the place the reader left there.
    fn step_to(&mut self, entry: &HistoryEntry) -> io::Result<()> {
        if entry.path != self.path {
            let left = self.here();
            self.load_file(&entry.path)?;
            self.left_place = Some(left);
        }
        self.go_to_place(entry.place);
        Ok(())
    }

    /// Where the reader is (devlog 192): the unit at the top of the pane and
    /// how far the pane's top is below it, as entering Edit mode takes it.
    /// `None` at the top, in Edit mode, or before anything is measured.
    fn reading_place(&self) -> Option<ReadingPlace> {
        if !self.shows_preview() || self.scroll_offset < 0.5 {
            return None;
        }
        self.cache
            .measured_units(self.id, self.scroll_offset..self.scroll_offset + 1.0)
            .into_iter()
            .next()
            .map(|unit| ReadingPlace {
                source: unit.source.start,
                delta: self.scroll_offset - unit.top,
            })
    }

    /// This document and the reader's place in it, as a history step.
    fn here(&self) -> HistoryEntry {
        HistoryEntry {
            path: self.path.clone(),
            place: self.reading_place(),
        }
    }

    /// Scroll to `place` in this document (devlog 192) through the reload
    /// anchor, so the renderer measures to it and it holds while the
    /// document is measured; `None`, or a place past the end of a text that
    /// got shorter, is the top. Jumps in progress are dropped.
    fn go_to_place(&mut self, place: Option<ReadingPlace>) {
        self.pending_header_jump = None;
        self.pending_search_jump = None;
        self.pending_change_jump = None;
        self.change_jump_reveal = None;
        self.jumped_header = None;
        match place.and_then(|place| place.within(&self.content)) {
            Some(ReadingPlace { source, delta }) => {
                self.pending_scroll_offset = None;
                self.reload_anchor = Some(ReloadAnchor {
                    anchor: ScrollAnchor::Source { source, delta },
                    base: None,
                });
            }
            None => {
                self.reload_anchor = None;
                self.pending_scroll_offset = Some(0.0);
            }
        }
    }

    /// The reader left `here` for another document, or jumped within this
    /// one with an outline click, a `#fragment` link or a footnote (devlog
    /// 192): Back returns there. The same place is not recorded twice in a
    /// row.
    fn push_history_step(&mut self, here: HistoryEntry) {
        if self.history_back.last() != Some(&here) {
            self.history_back.push(here);
        }
        self.history_forward.clear();
    }

    /// The document this tab last left and where, once (devlog 192).
    fn take_left_place(&mut self) -> Option<HistoryEntry> {
        self.left_place.take()
    }

    /// The documents this tab left since the last call, with their fold
    /// choices (devlog 200).
    fn take_left_folds(&mut self) -> Vec<(PathBuf, Vec<(u64, bool)>)> {
        std::mem::take(&mut self.left_folds)
    }

    /// The reader's fold choices in the document shown, to remember for
    /// it: none for standard input, a deleted file, or a document not given
    /// its remembered choices yet.
    fn folds_to_remember(&self) -> Option<&[(u64, bool)]> {
        (!self.folds_wanted && self.has_file()).then(|| self.cache.fold_states())
    }

    fn resolve_link(&self, link: &str) -> io::Result<Option<PathBuf>> {
        if link.starts_with('#') {
            return Ok(None);
        }

        let Some(current_dir) = self.path.parent() else {
            return Ok(None);
        };
        // `?` rather than a discard: a destination that cannot be decoded is
        // reported through the same error bar as a missing file (#181), instead
        // of rendering as an internal link that does nothing when clicked.
        let Some(target_path) = resolve_local_link_path(link, current_dir)? else {
            return Ok(None);
        };
        target_path.canonicalize().map(Some)
    }
}

/// Split a clicked destination into its file part and `#fragment`, if the
/// fragment is non-empty. A trailing `#` with nothing after it is a link with
/// no anchor, not a navigation request.
fn split_link_fragment(link: &str) -> (&str, Option<&str>) {
    match link.split_once('#') {
        Some((path, fragment)) if !fragment.is_empty() => (path, Some(fragment)),
        _ => (link, None),
    }
}

/// The text "Copy Link to Heading" copies: `#anchor`, or the file's path
/// and the anchor. A path with a space is written in angle brackets, as a
/// Markdown link destination must be.
fn heading_link_text(path: &Path, anchor: &str, with_file: bool) -> String {
    if !with_file {
        return format!("#{anchor}");
    }
    let path = path.display().to_string();
    if path.contains(char::is_whitespace) {
        format!("<{path}#{anchor}>")
    } else {
        format!("{path}#{anchor}")
    }
}

/// Where a `#fragment` landed inside a document.
enum FragmentTarget<'a> {
    /// The document title (the first `h1`, which the outline excludes) — the
    /// very top of the document.
    DocumentTop,
    Header(&'a Header),
    Missing,
}

/// Resolve a `#fragment` against a document's headings using slug semantics:
/// exact slug match, first heading wins. The document title is matched before
/// the outline headers because it is the page's primary anchor.
fn find_fragment_target<'a>(
    document_title: Option<&str>,
    headers: &'a [Header],
    fragment: &str,
) -> FragmentTarget<'a> {
    let wanted = heading_slug::heading_slug(fragment);
    if wanted.is_empty() {
        return FragmentTarget::Missing;
    }
    if let Some(title) = document_title {
        if heading_slug::heading_slug(title) == wanted {
            return FragmentTarget::DocumentTop;
        }
    }
    // A heading's own anchor first, so `#setup-1` reaches the second "Setup"
    // and `#custom` a heading written `{#custom}` (devlog 188); then any
    // heading whose title slugs to the fragment.
    headers
        .iter()
        .find(|header| !header.anchor.is_empty() && header.anchor == wanted)
        .or_else(|| {
            headers
                .iter()
                .find(|header| heading_slug::heading_slug(&header.title) == wanted)
        })
        .map(FragmentTarget::Header)
        .unwrap_or(FragmentTarget::Missing)
}

/// Point a tab at the heading a `#fragment` names, mirroring the outline-click
/// flow: a cached heading position scrolls immediately, and a fresh document
/// (no measured height, nothing cached) starts at the top and lets the
/// post-render corrective pass snap to the recorded position once the
/// bootstrap has painted. Returns whether the fragment named a heading.
fn apply_fragment_navigation(tab: &mut Tab, fragment: &str) -> bool {
    match find_fragment_target(
        tab.document_title.as_deref(),
        &tab.outline_headers,
        fragment,
    ) {
        FragmentTarget::DocumentTop => {
            tab.pending_scroll_offset = Some(0.0);
            true
        }
        FragmentTarget::Header(header) => {
            tab.jumped_header = tab
                .outline_headers
                .iter()
                .position(|candidate| std::ptr::eq(candidate, header))
                .map(|index| JumpedHeader {
                    index,
                    landed_at: None,
                });
            let key = header_position_key(header.source_start);
            if let Some(y_pos) = tab.cache.get_header_position(&key) {
                tab.pending_scroll_offset = Some((y_pos - 50.0).max(0.0));
            } else {
                // Not measured yet: the renderer measures toward it and the
                // post-render step jumps once it is recorded (devlog 115).
                tab.pending_header_jump = Some(PendingHeaderJump::new(header));
            }
            true
        }
        FragmentTarget::Missing => false,
    }
}

/// After a quick-open heading row opened its file (devlog 166): jump to
/// the heading if `tab` shows that file. Returns whether it jumped.
fn jump_to_named_heading(tab: &mut Tab, path: &Path, index: usize, title: &str) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if tab.path != path {
        return false;
    }
    let Some(index) = tab.outline_heading(index, title) else {
        return false;
    };
    let here = tab.here();
    tab.jump_to_header(index);
    tab.push_history_step(here);
    true
}

/// Handle a renderer link hook without coupling path resolution to the UI.
///
/// Plain click navigates the current tab, while Ctrl/Cmd+click returns a path
/// and `#fragment` for the caller to open in a new tab. Both modes surface
/// path-resolution errors consistently.
fn handle_local_link_click(
    tab: &mut Tab,
    clicked_link: &str,
    open_in_new_tab: bool,
) -> (Option<(PathBuf, Option<String>)>, Option<String>) {
    let result = if open_in_new_tab {
        let (destination, fragment) = split_link_fragment(clicked_link);
        tab.resolve_link(destination)
            .map(|path| path.map(|p| (p, fragment.map(str::to_owned))))
    } else {
        tab.navigate_to_link(clicked_link)
            .map(|_| None::<(PathBuf, Option<String>)>)
    };

    match result {
        Ok(target) => (target, None),
        Err(error) => (
            None,
            Some(format!("Unable to open {clicked_link}: {error}")),
        ),
    }
}

/// A click on a `[[wikilink]]` (devlog 149), in the two modes of
/// [`handle_local_link_click`]: a plain click opens the note in this tab and
/// lands on its heading, Ctrl/Cmd+click asks for a new tab. A note that was
/// not found is reported like a broken Markdown link.
fn handle_wikilink_click(
    tab: &mut Tab,
    key: &str,
    open_in_new_tab: bool,
) -> (Option<(PathBuf, Option<String>)>, Option<String>) {
    let Some((note, heading)) = split_wikilink(key) else {
        return (None, None);
    };
    let target = if note.is_empty() {
        tab.path.clone()
    } else if let Some(path) = tab.wikilink_paths.get(key).filter(|path| path.is_file()) {
        path.clone()
    } else {
        let file = if has_markdown_extension(Path::new(note)) {
            note.to_owned()
        } else {
            format!("{note}.md")
        };
        return (
            None,
            Some(format!(
                "Unable to open {key}: {file} is not next to this document \
                 or in the folder opened in the Explorer"
            )),
        );
    };
    let heading = heading.map(str::to_owned);
    if open_in_new_tab {
        return (Some((target, heading)), None);
    }
    let same_document = target == tab.path;
    if !same_document {
        match tab.navigate_to_path(&target) {
            Ok(true) => {}
            Ok(false) => return (None, None),
            Err(error) => return (None, Some(format!("Unable to open {key}: {error}"))),
        }
    }
    if let Some(heading) = &heading {
        let here = tab.here();
        if apply_fragment_navigation(tab, heading) && same_document {
            tab.push_history_step(here);
        }
    }
    (None, None)
}

/// What the hooked link `destination` of `tab` leads to, for its hover
/// preview (devlog 194): resolved as a click resolves it
/// (`handle_wikilink_click`, `navigate_to_link`), without reading the note.
fn link_preview_target(tab: &Tab, destination: &str) -> link_preview::LinkTarget {
    use link_preview::LinkTarget;
    if let Some((note, heading)) = split_wikilink(destination) {
        let fragment = heading.map(str::to_owned);
        if note.is_empty() {
            return LinkTarget::Note {
                path: tab.path.clone(),
                fragment,
            };
        }
        // A web document's note is on the web (devlog 217): pointing at it
        // reads nothing.
        if tab.source_url().is_some() {
            return LinkTarget::Unpreviewed;
        }
        return match tab.wikilink_paths.get(destination) {
            Some(path) => LinkTarget::Note {
                path: path.clone(),
                fragment,
            },
            None => LinkTarget::Missing {
                name: if has_markdown_extension(Path::new(note)) {
                    note.to_owned()
                } else {
                    format!("{note}.md")
                },
            },
        };
    }
    if let Some(fragment) = destination.strip_prefix('#') {
        return LinkTarget::Note {
            path: tab.path.clone(),
            fragment: Some(fragment.to_owned()).filter(|fragment| !fragment.is_empty()),
        };
    }
    if is_local_source_link(destination) {
        return LinkTarget::Unpreviewed;
    }
    let (file, fragment) = split_link_fragment(destination);
    match tab.resolve_link(file) {
        Ok(Some(path)) => LinkTarget::Note {
            path,
            fragment: fragment.map(str::to_owned),
        },
        Ok(None) | Err(_) => LinkTarget::Missing {
            name: file.to_owned(),
        },
    }
}

/// The note and heading a `[[wikilink]]` hook key names (devlog 149):
/// `[[note#Heading]]` gives `("note", Some("Heading"))`, and `[[#Heading]]`
/// gives an empty note, the current document. `None` for any other link.
fn split_wikilink(key: &str) -> Option<(&str, Option<&str>)> {
    let target = wikilink_target(key)?;
    // In a table the pipe before a label is written `\|`, which leaves its
    // backslash on the target.
    let target = target.strip_suffix('\\').unwrap_or(target);
    let (note, heading) = match target.split_once('#') {
        // `[[note#Parent#Child]]` lands on the last heading it names.
        Some((note, heading)) => (note, heading.rsplit('#').next()),
        None => (target, None),
    };
    let heading = heading.map(str::trim).filter(|heading| !heading.is_empty());
    Some((note.trim(), heading))
}

/// Where a wikilink's note can be in the open folder (devlog 149): the
/// Explorer's loaded files, plus every note a walk of the folder found
/// (`FolderNotes`) once there is one. The loaded tree still counts: it can
/// hold a folder expanded past the walk's depth or budget, or refreshed
/// after the walk. Building the index reads nothing from disk.
struct NoteIndex<'a> {
    root: &'a Path,
    /// The loaded tree's files by lower-cased file name.
    by_name: HashMap<String, Vec<&'a Path>>,
    walked: Option<&'a FolderNotes>,
}

impl<'a> NoteIndex<'a> {
    fn new(root: &'a Path, tree: &'a [FileTreeNode], walked: Option<&'a FolderNotes>) -> Self {
        fn add<'t>(nodes: &'t [FileTreeNode], by_name: &mut HashMap<String, Vec<&'t Path>>) {
            for node in nodes {
                match node {
                    FileTreeNode::File { path, name, .. } => {
                        by_name.entry(name.to_lowercase()).or_default().push(path);
                    }
                    FileTreeNode::Directory {
                        children: Some(children),
                        ..
                    } => add(children, by_name),
                    FileTreeNode::Directory { children: None, .. } => {}
                }
            }
        }
        let mut by_name = HashMap::new();
        add(tree, &mut by_name);
        Self {
            root,
            by_name,
            walked,
        }
    }

    /// The files whose path inside the folder ends with `relative`
    /// (`name.md` or `folder/name.md`), ignoring case: the one the fewest
    /// folders down first, then by path.
    fn find(&self, relative: &str) -> Vec<&'a Path> {
        fn lowercase_components(path: &Path) -> Vec<String> {
            path.components()
                .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
                .collect()
        }
        let wanted = lowercase_components(Path::new(relative));
        let Some(name) = wanted.last() else {
            return Vec::new();
        };
        let loaded = self.by_name.get(name).into_iter().flatten().copied();
        let walked = self.walked.into_iter().flat_map(|notes| notes.named(name));
        let mut found: Vec<&'a Path> = loaded
            .chain(walked)
            .filter(|path| {
                path.strip_prefix(self.root)
                    .is_ok_and(|inside| lowercase_components(inside).ends_with(&wanted))
            })
            .collect();
        found.sort_unstable_by_key(|path| (path.components().count(), *path));
        found.dedup();
        found
    }
}

/// The file a wikilink's note resolves to, canonical (devlog 149):
/// `note.md` or `note.markdown` (or `note` as written, when it has a
/// Markdown extension) next to the document first, then that path from the
/// open folder's root, then a match among the open folder's files
/// ([`NoteIndex`]).
fn resolve_wikilink(
    note: &str,
    document_dir: &Path,
    index: Option<&NoteIndex<'_>>,
) -> Option<PathBuf> {
    let candidates = if has_markdown_extension(Path::new(note)) {
        vec![note.to_owned()]
    } else {
        vec![format!("{note}.md"), format!("{note}.markdown")]
    };
    let folders = std::iter::once(document_dir).chain(index.map(|index| index.root));
    for folder in folders {
        for candidate in &candidates {
            let path = folder.join(candidate);
            if path.is_file() {
                return path.canonicalize().ok();
            }
        }
    }
    let index = index?;
    // A walked note can have been deleted since the walk: the next match
    // stands in for it.
    candidates
        .iter()
        .flat_map(|candidate| index.find(candidate))
        .find_map(|path| path.canonicalize().ok())
}

/// Parse explicit links plus bare local Markdown file references, skipping code blocks.
/// The app uses [`parse_document`]; this single pass is the tests' reference.
#[cfg(test)]
fn parse_local_links(content: &str, document_path: &Path) -> Vec<String> {
    let mut links = LinkCollector::new(document_path);
    for (event, _) in
        egui_commonmark_extended::parse_with_front_matter(content, pulldown_cmark::Options::all())
    {
        links.event(&event);
    }
    links.add_wikilinks(content);
    links.finish()
}

/// Rewrite this frame's `OpenUrl` commands for links clicked in a document
/// (devlogs 212, 217): the renderer hands an unhooked link's destination to
/// the browser as written. In a web document (`document_url`) each is
/// classified by `url_fetch::web_link_action`: a link to a web Markdown file
/// is taken out and returned, to read into this tab, or with Ctrl a new one;
/// one to the document itself is taken out and returned as a jump within
/// it; the browser gets the rest, a relative destination made absolute. In
/// any other document, with Ctrl held, a command for an `http(s)` Markdown
/// file is taken out and returned, to open in a tab of its own.
fn redirect_link_opens(
    commands: &mut Vec<egui::OutputCommand>,
    document_url: Option<&str>,
    ctrl_held: bool,
) -> Vec<url_fetch::WebLinkAction> {
    use url_fetch::WebLinkAction;
    let mut taken = Vec::new();
    commands.retain_mut(|command| {
        let egui::OutputCommand::OpenUrl(open) = command else {
            return true;
        };
        let action = match document_url {
            Some(document) => url_fetch::web_link_action(&open.url, document, ctrl_held),
            None if ctrl_held && url_fetch::is_markdown_url(&open.url) => {
                let (url, fragment) = url_fetch::split_fragment(&open.url);
                WebLinkAction::Fetch {
                    url: url.to_owned(),
                    new_tab: true,
                    fragment: fragment.map(str::to_owned),
                }
            }
            None => return true,
        };
        match action {
            WebLinkAction::Browser(url) => {
                open.url = url;
                true
            }
            action => {
                taken.push(action);
                false
            }
        }
    });
    taken
}

/// The tab a fetched web document lands in (devlog 217): for a
/// `FetchTarget::Tab`, the one still showing the document the link was
/// clicked in, the active tab first if two show it. `None` for a new tab:
/// asked for, or no tab shows that document any more.
fn landing_tab(tabs: &[Tab], active: usize, target: url_fetch::FetchTarget) -> Option<usize> {
    let url_fetch::FetchTarget::Tab(document) = target else {
        return None;
    };
    tabs.get(active)
        .filter(|tab| tab.id == document)
        .map(|_| active)
        .or_else(|| tabs.iter().position(|tab| tab.id == document))
}

/// The link hooks of the document at `path`: all of `links`, but for a web
/// document (devlog 212) only its `#fragment`s and `[[wikilinks]]`. Its
/// other links name web addresses, not files next to the pseudo path: they
/// are left to the renderer, and a click resolves them against the address
/// (`redirect_link_opens`). A wikilink names a note next to the web
/// document (devlog 217, `web_document_click`).
fn document_link_hooks(path: &Path, mut links: Vec<String>) -> Vec<String> {
    if is_url_document(path) {
        links.retain(|link| link.starts_with('#') || wikilink_target(link).is_some());
    }
    links
}

/// What a click on the hooked link `clicked` in the web document at
/// `document_url` does (devlog 217): a `[[note#heading]]` wikilink names
/// `note.md` next to the document (`url_fetch::wikilink_action`), any other
/// link is resolved as `redirect_link_opens` resolves the renderer's.
/// `None` when it leads nowhere.
fn web_document_click(
    document_url: &str,
    clicked: &str,
    ctrl: bool,
) -> Option<url_fetch::WebLinkAction> {
    match split_wikilink(clicked) {
        Some((note, heading)) => url_fetch::wikilink_action(document_url, note, heading, ctrl),
        None => Some(url_fetch::web_link_action(clicked, document_url, ctrl)),
    }
}

/// The outline and the link hooks of a document from one parse. Loading a
/// document used to parse it once for each (devlog 110). The `[[…]]` hooks
/// come from the renderer's parse instead, only when the text holds `[[`.
#[cfg(test)]
fn parse_document(
    content: &str,
    document_path: &Path,
) -> (ParsedHeaders, Vec<String>, Vec<std::ops::Range<usize>>) {
    let (headers, links, hidden, _) = parse_document_with_stats(content, document_path);
    (headers, links, hidden)
}

/// One `pulldown_cmark` pass for the outline, the link hooks, the hidden
/// `<details>` spans and the word count (devlog 179).
fn parse_document_with_stats(
    content: &str,
    document_path: &Path,
) -> (
    ParsedHeaders,
    Vec<String>,
    Vec<std::ops::Range<usize>>,
    DocumentStats,
) {
    let mut headers = HeaderCollector::new(content);
    let mut links = LinkCollector::new(document_path);
    let mut details = egui_commonmark_extended::details::DetailsCollector::new(content);
    let mut words = WordCounter::default();
    for (event, range) in
        egui_commonmark_extended::parse_with_front_matter(content, pulldown_cmark::Options::all())
    {
        headers.event(&event, &range);
        links.event(&event);
        details.event(&event, &range);
        words.event(&event);
    }
    links.add_wikilinks(content);
    (
        headers.finish(),
        links.finish(),
        details.finish().hidden,
        DocumentStats {
            words: words.finish(),
        },
    )
}

/// What the top bar says about a document's length (devlog 179).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DocumentStats {
    words: usize,
}

/// Words a minute the reading time assumes.
const READING_WORDS_PER_MINUTE: usize = 230;

/// How often Edit mode counts the words again while the text changes.
const WORD_RECOUNT_INTERVAL: f64 = 0.3;

/// Split mode (devlog 215): when the preview's pass on a new text takes
/// longer than this (seconds), the preview keeps the text it shows while
/// the reader types and takes the edited one once typing pauses.
const SPLIT_LIVE_BUDGET: f64 = 0.032;

/// How long typing must pause before a preview slow to take a new text
/// takes it (devlog 215): twice what that costs, so a slow typist's gaps
/// between keys do not set it off each time, within these bounds.
fn split_pause(cost: f64) -> f64 {
    (2.0 * cost).clamp(0.15, 1.0)
}

/// Counts the words a reader reads: the text of prose, headings, lists,
/// tables and inline code. Code blocks, HTML, front matter, math and image
/// descriptions are not read as prose and are skipped. A word is a run of
/// characters between whitespace that holds a letter or digit, so
/// `**bold**er` is one word and a lone dash none; each Han, Hiragana or
/// Katakana character is a word of its own, since those scripts put no
/// spaces between words.
#[derive(Default)]
struct WordCounter {
    words: usize,
    /// Code blocks, metadata blocks and images entered and not yet left.
    skip_depth: usize,
    /// The current run of non-space characters has been counted.
    counted_run: bool,
}

impl WordCounter {
    fn event(&mut self, event: &pulldown_cmark::Event<'_>) {
        use pulldown_cmark::{Event, Tag, TagEnd};
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::Image { .. }) => {
                self.skip_depth += 1;
                self.counted_run = false;
            }
            Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_) | TagEnd::Image) => {
                self.skip_depth = self.skip_depth.saturating_sub(1);
                self.counted_run = false;
            }
            // Inline tags do not end a word: `**bold**er` is one.
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::Link { .. },
            )
            | Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link,
            ) => {}
            Event::Text(text) | Event::Code(text) if self.skip_depth == 0 => self.text(text),
            // Block boundaries, breaks, HTML, math, rules and markers.
            _ => self.counted_run = false,
        }
    }

    fn text(&mut self, text: &str) {
        for c in text.chars() {
            if is_ideographic_word(c) {
                self.words += 1;
                self.counted_run = false;
            } else if c.is_whitespace() {
                self.counted_run = false;
            } else if c.is_alphanumeric() && !self.counted_run {
                self.words += 1;
                self.counted_run = true;
            }
        }
    }

    fn finish(self) -> usize {
        self.words
    }
}

/// A character of a script written without spaces between words, counted
/// as a word of its own: Han, Hiragana and Katakana. Hangul is spaced like
/// Latin text and counts by runs.
fn is_ideographic_word(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF       // Hiragana, Katakana
        | 0x31F0..=0x31FF     // Katakana phonetic extensions
        | 0x3400..=0x4DBF     // CJK extension A
        | 0x4E00..=0x9FFF     // CJK unified ideographs
        | 0xF900..=0xFAFF     // CJK compatibility ideographs
        | 0xFF66..=0xFF9F     // half-width Katakana
        | 0x20000..=0x2FA1F   // CJK extensions B.. and compatibility supplement
    )
}

/// The words of `content` alone, for Edit mode, where nothing else needs a
/// parse.
fn count_words(content: &str) -> usize {
    let mut words = WordCounter::default();
    for (event, _) in
        egui_commonmark_extended::parse_with_front_matter(content, pulldown_cmark::Options::all())
    {
        words.event(&event);
    }
    words.finish()
}

/// Whole minutes to read `words`, rounded up.
fn reading_minutes(words: usize) -> usize {
    words.div_ceil(READING_WORDS_PER_MINUTE)
}

/// `1234567` as `1,234,567`.
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The top bar's label and its hover text, or `None` for no words.
fn word_count_label(words: usize) -> Option<(String, String)> {
    if words == 0 {
        return None;
    }
    let count = group_thousands(words);
    let noun = if words == 1 { "word" } else { "words" };
    let minutes = reading_minutes(words);
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    Some((
        format!("{count} {noun} · {minutes} min"),
        format!(
            "{count} {noun}, about {minutes} {unit} to read at {READING_WORDS_PER_MINUTE} words a minute"
        ),
    ))
}

/// The per-event half of [`parse_local_links`].
struct LinkCollector<'p> {
    links: HashSet<String>,
    document_dir: &'p Path,
    in_code_block: bool,
}

impl<'p> LinkCollector<'p> {
    fn new(document_path: &'p Path) -> Self {
        Self {
            links: HashSet::new(),
            document_dir: document_path.parent().unwrap_or_else(|| Path::new(".")),
            in_code_block: false,
        }
    }

    // Let CommonMark decide which bytes are visible text. Event::Text excludes
    // fenced/indented code and link destinations, while Event::Code preserves
    // the viewer extension that makes an inline-code filename clickable.
    fn event(&mut self, event: &pulldown_cmark::Event<'_>) {
        match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_)) => {
                self.in_code_block = true;
            }
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
                self.in_code_block = false;
            }
            // `[[…]]` links are hooked by `add_wikilinks`: this parse is not
            // the viewer's, which leaves bracketed prose and `\(…\)` math
            // unlinked, and shows an embed that names no image as a link.
            // Here a `[[note.md]]` would also pass for a Markdown link.
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Link {
                link_type: pulldown_cmark::LinkType::WikiLink { .. },
                ..
            }) => {}
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Link { dest_url, .. }) => {
                let destination = dest_url.as_ref();
                if is_local_markdown_link(destination)
                    || destination.starts_with('#')
                    || is_local_source_link(destination)
                {
                    self.links.insert(destination.to_owned());
                }
            }
            pulldown_cmark::Event::Code(code) => {
                register_existing_markdown_path(code, self.document_dir, &mut self.links);
            }
            pulldown_cmark::Event::Text(text) if !self.in_code_block => {
                register_bare_markdown_paths(text, self.document_dir, &mut self.links);
            }
            _ => {}
        }
    }

    /// Hook every wikilink the viewer draws as a link by the destination it
    /// gives the link (`[[target]]`), for `Tab::resolve_wikilinks` (devlog
    /// 149). The flags are the viewer's: the renderer's `math` feature and
    /// `.render_frontmatter(true)`.
    fn add_wikilinks(&mut self, content: &str) {
        self.links
            .extend(wikilink_destinations(content, true, true));
    }

    fn finish(self) -> Vec<String> {
        let mut links: Vec<_> = self.links.into_iter().collect();
        links.sort();
        links
    }
}

fn register_bare_markdown_paths(text: &str, document_dir: &Path, links: &mut HashSet<String>) {
    for token in text.split_whitespace() {
        let destination = token.trim_matches(|ch: char| {
            matches!(
                ch,
                '`' | '*'
                    | '_'
                    | '"'
                    | '\''
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '<'
                    | '>'
                    | ','
                    | '.'
                    | ';'
                    | ':'
                    | '!'
                    | '?'
                    | '，'
                    | '。'
                    | '；'
                    | '：'
                    | '！'
                    | '？'
                    | '（'
                    | '）'
                    | '【'
                    | '】'
                    | '《'
                    | '》'
            )
        });
        register_existing_markdown_path(destination, document_dir, links);
    }
}

fn register_existing_markdown_path(
    destination: &str,
    document_dir: &Path,
    links: &mut HashSet<String>,
) {
    if !is_local_markdown_link(destination) {
        return;
    }
    // A bare mention stays existence-gated, and an undecodable one is simply not
    // registered: only an *explicit* Markdown link should be able to report a
    // broken target, which is the boundary #181 drew.
    if resolve_local_link_path(destination, document_dir)
        .ok()
        .flatten()
        .is_some_and(|path| path.is_file())
    {
        links.insert(destination.to_owned());
    }
}

/// One classification of a destination's shape, used by *both* the gate that
/// decides which destinations become clickable and the resolver that turns one
/// into a path.
///
/// They used to classify separately and disagreed on four shapes, which #188
/// pinned: a query string produced a path with `?v=2` in the file name while
/// the gate rejected it; an unencoded `#` produced an extensionless path; an
/// empty destination produced the directory itself; and a destination whose
/// percent escapes are not UTF-8 passed the gate but resolved to nothing, so
/// the link rendered as internal and a click did nothing at all — no
/// navigation and no error. Sharing one classification is what makes those
/// disagreements unrepresentable rather than merely fixed.
enum DestinationShape<'a> {
    /// A leading `#`: within the current document, no path involved.
    Fragment,
    /// Nothing this viewer opens from the filesystem — a non-`file` scheme, a
    /// `file://` URI with a non-local authority, a protocol-relative URL, or a
    /// destination with nothing left to name a file with.
    External,
    /// Names a local file. `raw` keeps the source spelling with fragment and
    /// query removed, because the extension test has to run on what the author
    /// wrote; `decoded` is `None` when the percent escapes are not UTF-8.
    Local {
        raw: &'a str,
        decoded: Option<std::borrow::Cow<'a, str>>,
    },
}

fn classify_destination(destination: &str) -> DestinationShape<'_> {
    if destination.starts_with('#') {
        return DestinationShape::Fragment;
    }
    // A protocol-relative URL carries no scheme, so the path branch below would
    // read `//host/path` as an absolute filesystem path — the reinterpretation
    // #141 point 8 forbids.
    if destination.starts_with("//") {
        return DestinationShape::External;
    }
    if let Some(scheme) = explicit_uri_scheme(destination) {
        if !scheme.eq_ignore_ascii_case("file") {
            return DestinationShape::External;
        }
        // `to_file_path` decodes the path and rejects a non-local authority.
        let Some(path) = url::Url::parse(destination)
            .ok()
            .and_then(|url| url.to_file_path().ok())
        else {
            return DestinationShape::External;
        };
        return match path.into_os_string().into_string() {
            Ok(decoded) => DestinationShape::Local {
                raw: destination,
                decoded: Some(std::borrow::Cow::Owned(decoded)),
            },
            Err(_) => DestinationShape::Local {
                raw: destination,
                decoded: None,
            },
        };
    }
    // Fragment first, then query: `guide.md?v=2#s` names `guide.md`. Stripping
    // the query is what stops `?v=2` becoming part of the file name.
    let without_fragment = destination.split('#').next().unwrap_or(destination);
    let raw = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    if raw.is_empty() {
        // Nothing left to name a file with. The resolver used to answer with the
        // containing directory here, which only stayed unreachable because
        // `Tab::resolve_link` guarded a leading `#` separately.
        return DestinationShape::External;
    }
    DestinationShape::Local {
        raw,
        decoded: percent_encoding::percent_decode_str(raw).decode_utf8().ok(),
    }
}

/// A link to a local file this viewer does not show itself: source code, a
/// config file, an image, a folder (devlog 186). A click opens it in a text
/// editor or its default program; without a hook the renderer handed the
/// raw relative destination to `open_url`, which resolved it against nothing.
fn is_local_source_link(destination: &str) -> bool {
    match classify_destination(destination) {
        DestinationShape::Local { raw, .. } => {
            !raw.is_empty() && !has_markdown_extension(Path::new(raw))
        }
        DestinationShape::Fragment | DestinationShape::External => false,
    }
}

/// The line a source link's fragment names, as GitHub writes them: `L42`,
/// `L42-L50` or `L42C5` (the first line of a range). `None` for any other
/// fragment, and for line 0.
fn source_line_fragment(fragment: &str) -> Option<u32> {
    let rest = fragment.strip_prefix(['L', 'l'])?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (digits, after) = rest.split_at(end);
    let tail_ok = after.is_empty() || after.starts_with('-') || after.starts_with(['C', 'c']);
    if !tail_ok {
        return None;
    }
    digits.parse().ok().filter(|&line| line > 0)
}

/// Where a clicked source link points (devlog 186): the file, resolved
/// against the document's folder, and the line its `#L42` fragment names.
fn source_link_target(link: &str, document_dir: &Path) -> Result<(PathBuf, Option<u32>), String> {
    let (destination, fragment) = split_link_fragment(link);
    let path = resolve_local_link_path(destination, document_dir)
        .map_err(|error| format!("Unable to open {link}: {error}"))?
        .ok_or_else(|| format!("Unable to open {link}"))?;
    if !path.exists() {
        return Err(format!(
            "Unable to open {link}: {} does not exist",
            path.display()
        ));
    }
    Ok((path, fragment.and_then(source_line_fragment)))
}

fn has_markdown_extension(path: &Path) -> bool {
    path.extension()
        .map(|ext| {
            let ext = ext.to_string_lossy().to_lowercase();
            ext == "md" || ext == "markdown" || ext == "txt"
        })
        .unwrap_or(false)
}

/// Check if a link destination points to a local markdown file.
///
/// The extension test runs on the source spelling, not the decoded path: an
/// author writing `bad%FF.md` plainly means a Markdown file, and it has to pass
/// this gate for a click to be able to *report* that it cannot be opened.
fn is_local_markdown_link(destination: &str) -> bool {
    // The extension test needs a literal `.` in the source spelling, so a
    // destination without one can never pass. This answers most of a
    // document's words without classifying them: `parse_local_links` asks
    // about every word of plain text, which took 93 ms on 5 MB of prose
    // (devlog 110).
    destination.contains('.') && classified_as_local_markdown(destination)
}

fn classified_as_local_markdown(destination: &str) -> bool {
    match classify_destination(destination) {
        DestinationShape::Local { raw, .. } => has_markdown_extension(Path::new(raw)),
        DestinationShape::Fragment | DestinationShape::External => false,
    }
}

/// Return an RFC 3986 URI scheme when the destination explicitly contains one.
///
/// Markdown link destinations are URIs, so a colon after a valid scheme prefix
/// is not a filesystem separator. On Windows, preserve drive-letter paths such
/// as `C:\docs\guide.md` instead of classifying `C` as a URI scheme.
fn explicit_uri_scheme(destination: &str) -> Option<&str> {
    let colon = destination.find(':')?;
    let scheme = &destination[..colon];
    let mut chars = scheme.chars();
    if !chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }

    #[cfg(target_os = "windows")]
    if scheme.len() == 1 {
        return None;
    }

    Some(scheme)
}

/// Resolve a relative/absolute filesystem path or a `file:` URI against the
/// directory containing the Markdown document.
/// Turn a destination into a path to try.
///
/// `Ok(None)` means there is nothing to open — a fragment, or a destination
/// this viewer treats as external. `Err` means the destination names a local
/// file that cannot be turned into a path at all, which callers must surface
/// rather than swallow: before #141 that case returned `None` like the others,
/// so an internal-looking link did nothing whatsoever when clicked.
fn resolve_local_link_path(destination: &str, document_dir: &Path) -> io::Result<Option<PathBuf>> {
    match classify_destination(destination) {
        DestinationShape::Fragment | DestinationShape::External => Ok(None),
        DestinationShape::Local { raw, decoded: None } => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{raw} is not valid UTF-8 after percent-decoding"),
        )),
        DestinationShape::Local {
            decoded: Some(decoded),
            ..
        } => {
            let path = Path::new(decoded.as_ref());
            Ok(Some(if path.is_absolute() {
                path.to_path_buf()
            } else {
                document_dir.join(path)
            }))
        }
    }
}

/// Parse headings with the same CommonMark rules used by the renderer.
/// The outline alone. Loading a document uses [`parse_document`]; this
/// single pass is the tests' reference, and reads the headings of text the
/// editor changed when a section is copied (`Tab::section_source`).
fn parse_headers(content: &str) -> ParsedHeaders {
    let mut headers = HeaderCollector::new(content);
    for (event, range) in
        egui_commonmark_extended::parse_with_front_matter(content, pulldown_cmark::Options::all())
    {
        headers.event(&event, &range);
    }
    headers.finish()
}

/// The per-event half of [`parse_headers`].
struct HeaderCollector {
    line_starts: Vec<usize>,
    text_len: usize,
    all_headers: Vec<Header>,
    current: Option<(u8, usize, usize, String)>,
    /// The open heading's explicit `{#id}` and the text its anchor is made
    /// of: what the HTML export reads (text, code, math), without the
    /// footnote labels the title shows.
    current_anchor: Option<(Option<String>, String)>,
    /// Each collected heading's explicit id and anchor text, in order.
    anchor_sources: Vec<(Option<String>, String)>,
}

impl HeaderCollector {
    fn new(content: &str) -> Self {
        Self {
            line_starts: std::iter::once(0)
                .chain(content.match_indices('\n').map(|(offset, _)| offset + 1))
                .collect(),
            text_len: content.len(),
            all_headers: Vec::new(),
            current: None,
            current_anchor: None,
            anchor_sources: Vec::new(),
        }
    }

    fn event(&mut self, event: &pulldown_cmark::Event<'_>, range: &std::ops::Range<usize>) {
        use pulldown_cmark::{Event, HeadingLevel, Tag, TagEnd};

        fn level_number(level: HeadingLevel) -> u8 {
            match level {
                HeadingLevel::H1 => 1,
                HeadingLevel::H2 => 2,
                HeadingLevel::H3 => 3,
                HeadingLevel::H4 => 4,
                HeadingLevel::H5 => 5,
                HeadingLevel::H6 => 6,
            }
        }

        match event {
            Event::Start(Tag::Heading { level, id, .. }) => {
                self.current_anchor = Some((id.as_ref().map(|id| id.to_string()), String::new()));
                let line_number = self
                    .line_starts
                    .partition_point(|line_start| *line_start <= range.start)
                    .saturating_sub(1);
                self.current = Some((
                    level_number(*level),
                    range.start,
                    line_number,
                    String::new(),
                ));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, source_start, line_number, title)) = self.current.take() {
                    // An untitled heading is kept until `finish`: it is no
                    // outline entry, but it still ends the section above it.
                    let line_start = self.line_starts[line_number];
                    self.all_headers.push(Header {
                        level,
                        title: title.trim().to_owned(),
                        source_start,
                        line_number,
                        section: line_start..self.text_len,
                        anchor: String::new(),
                    });
                    self.anchor_sources
                        .push(self.current_anchor.take().unwrap_or_default());
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, _, _, title)) = self.current.as_mut() {
                    title.push_str(text);
                }
                if let Some((_, anchor_text)) = self.current_anchor.as_mut() {
                    anchor_text.push_str(text);
                }
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                if let Some((_, _, _, title)) = self.current.as_mut() {
                    title.push_str(text);
                }
                if let Some((_, anchor_text)) = self.current_anchor.as_mut() {
                    anchor_text.push_str(text);
                }
            }
            Event::FootnoteReference(label) => {
                if let Some((_, _, _, title)) = self.current.as_mut() {
                    title.push('[');
                    title.push_str(label);
                    title.push(']');
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, _, title)) = self.current.as_mut() {
                    title.push(' ');
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> ParsedHeaders {
        let mut all_headers = self.all_headers;
        // Anchors are numbered over every heading in order, untitled ones
        // included, as the HTML export and GitHub number them.
        let mut anchors = heading_slug::HeadingAnchors::new();
        for (header, (explicit, text)) in all_headers.iter_mut().zip(&self.anchor_sources) {
            header.anchor = anchors.next(text, explicit.as_deref());
        }
        // A section ends where the next heading of the same or a higher level
        // starts. A scan only passes deeper headings, and there are six
        // levels, so all the scans together stay linear in the headings.
        for index in 0..all_headers.len() {
            let level = all_headers[index].level;
            if let Some(next) = all_headers[index + 1..].iter().find(|h| h.level <= level) {
                all_headers[index].section.end = next.section.start;
            }
        }
        all_headers.retain(|h| !h.title.is_empty());
        let document_title = all_headers
            .iter()
            .find(|h| h.level == 1)
            .map(|h| h.title.clone());
        let outline_headers = all_headers;

        ParsedHeaders {
            document_title,
            outline_headers,
        }
    }
}

/// Find all occurrences of `query` in `content`, case-insensitive (ASCII only).
///
/// Byte offsets are 1:1 with `content` because `to_ascii_lowercase` does not change
/// byte length. Non-ASCII letters match literally (`É` does not match `é`) — see the
/// devlog future-improvements list for the case-toggle and full Unicode case folding.
///
/// Matches spanning a newline are excluded (a search bar should not jump to results
/// the user cannot interpret as a single line).
///
/// Matches inside markdown that's not visibly rendered are also excluded:
/// - Image alt-text `![alt](url)` — alt is hover/screen-reader only
/// - Image URL `![alt](url)` — never visible
/// - Link URL `[text](url)` — never visible (only the text part is)
///
/// Without this, cycling lands on invisible matches: the user sees no visible
/// highlight change and the scroll target points to a paragraph where the rendered
/// text doesn't contain the searched bytes.
/// [`find_matches_with`] with the default options: case folded, anywhere,
/// literal.
#[cfg(test)]
fn find_matches(content: &str, query: &str, hidden: &[std::ops::Range<usize>]) -> Vec<SearchMatch> {
    find_matches_with(content, query, SearchOptions::default(), hidden)
}

/// The find bar's regular expression for `query`, or why it is not one
/// (devlog 187). `None` when the regex option is off.
fn search_regex(query: &str, options: SearchOptions) -> Option<Result<Regex, String>> {
    options.regex.then(|| {
        regex::RegexBuilder::new(query)
            .case_insensitive(!options.case_sensitive)
            .build()
            .map_err(|error| error.to_string())
    })
}

/// Whether `content[start..end]` stands as a word: no letter, digit or `_`
/// right before or right after it (checked on characters, so `é` is a
/// letter).
fn is_whole_word(content: &str, start: usize, end: usize) -> bool {
    let word_char = |c: char| c.is_alphanumeric() || c == '_';
    !content[..start].chars().next_back().is_some_and(word_char)
        && !content[end..].chars().next().is_some_and(word_char)
}

/// Matches of `query` in `content` with the find bar's `options`, except
/// where the text is never shown: link URLs, image alt text, and the `hidden`
/// spans (`<details>` tags). Without the case option, letters are folded as
/// before: ASCII only for a literal query, Unicode for a regex. An invalid
/// regex finds nothing ([`search_regex`] says why).
fn find_matches_with(
    content: &str,
    query: &str,
    options: SearchOptions,
    hidden: &[std::ops::Range<usize>],
) -> Vec<SearchMatch> {
    if query.is_empty() || content.is_empty() {
        return Vec::new();
    }
    let candidates: Vec<(usize, usize)> = match search_regex(query, options) {
        Some(Ok(re)) => re
            .find_iter(content)
            .filter(|found| !found.is_empty())
            .map(|found| (found.start(), found.end()))
            .collect(),
        Some(Err(_)) => return Vec::new(),
        None if options.case_sensitive => content
            .match_indices(query)
            .map(|(start, found)| (start, start + found.len()))
            .collect(),
        None => {
            // `to_ascii_lowercase` keeps byte lengths, so offsets carry over.
            let content_lc = content.to_ascii_lowercase();
            let query_lc = query.to_ascii_lowercase();
            content_lc
                .match_indices(&query_lc)
                .map(|(start, found)| (start, start + found.len()))
                .collect()
        }
    };

    // Identify byte ranges of non-renderable markdown parts so we can skip matches
    // inside them. Pattern: `(!?)[alt-or-text](url)`.
    // - Group 1 = `!` for images, empty for links
    // - Group 2 = alt (image) or text (link); exclude only if image (group 1 = `!`)
    // - Group 3 = url; always exclude (URLs are never visible inline)
    let skip_spans: Vec<std::ops::Range<usize>> = {
        static MD_LINK_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        let re = MD_LINK_RE.get_or_init(|| {
            Regex::new(r"(!?)\[([^\]]*)\]\(([^)]*)\)").expect("static regex must compile")
        });
        let mut spans = Vec::new();
        for cap in re.captures_iter(content) {
            let is_image = cap.get(1).map(|m| !m.as_str().is_empty()).unwrap_or(false);
            // Always exclude URL (group 3)
            if let Some(url) = cap.get(3) {
                spans.push(url.start()..url.end());
            }
            // For images, also exclude alt (group 2)
            if is_image {
                if let Some(alt) = cap.get(2) {
                    spans.push(alt.start()..alt.end());
                }
            }
        }
        spans
    };

    let in_skip = |start: usize, end: usize| -> bool {
        skip_spans.iter().any(|s| start >= s.start && end <= s.end)
    };

    let mut matches = Vec::new();
    let mut line_number = 1usize;
    let mut cursor = 0usize;

    for (byte_start, byte_end) in candidates {
        // Count newlines between cursor and this match's start
        line_number += content[cursor..byte_start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
        cursor = byte_start;

        if options.whole_word && !is_whole_word(content, byte_start, byte_end) {
            continue;
        }
        if content[byte_start..byte_end].contains('\n') {
            continue; // Skip matches that cross line boundaries
        }
        if in_skip(byte_start, byte_end) {
            continue; // Skip matches inside image alt-text or URL portions of links/images
        }
        // A match that touches hidden tag text is not shown whole.
        if hidden
            .iter()
            .any(|span| byte_start < span.end && span.start < byte_end)
        {
            continue;
        }

        matches.push(SearchMatch {
            byte_start,
            byte_end,
            line_number,
        });
    }

    matches
}

/// Indices of the outline headings that no collapsed ancestor hides, in
/// order. One forward pass: a collapsed heading that is shown hides every
/// heading after it until one of its own level or higher. `header_is_hidden`
/// walked back from every heading to its ancestors, which crossed all earlier
/// siblings and made a long outline O(n²): 95 ms per frame for 16,654
/// headings (devlog 156).
fn visible_header_indices(headers: &[Header], collapsed: &HashSet<usize>) -> Vec<usize> {
    let mut visible = Vec::with_capacity(headers.len());
    // The level of the collapsed heading whose section is being skipped.
    let mut hiding_below: Option<u8> = None;
    for (index, header) in headers.iter().enumerate() {
        if let Some(level) = hiding_below {
            if header.level > level {
                continue;
            }
            hiding_below = None;
        }
        visible.push(index);
        if collapsed.contains(&index) {
            hiding_below = Some(header.level);
        }
    }
    visible
}

/// Check if header at `index` should be hidden because an ancestor is
/// collapsed. The reference `visible_header_indices` is tested against.
#[cfg(test)]
fn header_is_hidden(headers: &[Header], index: usize, collapsed: &HashSet<usize>) -> bool {
    if index == 0 || index >= headers.len() {
        return false;
    }
    let mut search_level = headers[index].level;
    // Walk backwards to find ancestors
    for i in (0..index).rev() {
        let h = &headers[i];
        // Only consider headers with lower level than what we're searching for
        if h.level < search_level {
            // Found an ancestor
            if collapsed.contains(&i) {
                return true;
            }
            // This ancestor is not collapsed, but check its ancestors too
            // Update search_level to only look for even lower level headers
            search_level = h.level;
        }
        // Headers at same or higher level are siblings/cousins, skip them
    }
    false
}

/// The source of `header`'s section in `content`, the text it was parsed
/// from: byte for byte, without the blank lines at its end.
fn section_markdown<'a>(content: &'a str, header: &Header) -> Option<&'a str> {
    content
        .get(header.section.clone())
        .map(trim_trailing_blank_lines)
}

/// `text` without the blank lines at its end. The last line with content
/// keeps its line break.
fn trim_trailing_blank_lines(text: &str) -> &str {
    let mut end = text.len();
    for line in text.split_inclusive('\n').rev() {
        if !line
            .bytes()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        {
            break;
        }
        end -= line.len();
    }
    &text[..end]
}

/// Check if a header has any children (headers with higher level immediately following)
fn header_has_children(headers: &[Header], index: usize) -> bool {
    if index >= headers.len() {
        return false;
    }
    let current_level = headers[index].level;
    // Look at the next header
    if let Some(next) = headers.get(index + 1) {
        // A child has a higher level number (e.g., h3 is child of h2)
        next.level > current_level
    } else {
        false
    }
}

/// Check if any header in the list has children
fn any_header_has_children(headers: &[Header]) -> bool {
    for i in 0..headers.len() {
        if header_has_children(headers, i) {
            return true;
        }
    }
    false
}

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser, Debug)]
#[command(name = "md-viewer")]
#[command(version)]
#[command(about = "A lightweight markdown viewer", long_about = None)]
struct Args {
    /// Markdown file or folder to open, `-` to read Markdown from standard input,
    /// or an http(s):// address to read it from the web
    ///
    /// A folder becomes the Explorer root and opens its README, if it has one.
    /// Relative links and images in Markdown read from standard input resolve
    /// against the current directory; in a web document, against its address.
    /// GitHub file pages and gists are read from their raw text.
    #[arg(value_name = "PATH")]
    file: Option<PathBuf>,

    /// Disable live reload (watching is enabled by default)
    #[arg(long)]
    no_watch: bool,

    /// Keep the GUI process attached to the terminal for debugging/logs
    #[arg(long)]
    foreground: bool,

    /// Internal marker used by the detached child process to avoid respawn loops
    #[arg(long, hide = true)]
    no_detach: bool,
}

/// File → Open URL…'s dialog (devlog 212).
#[derive(Default)]
struct OpenUrlDialog {
    open: bool,
    /// The address typed so far; kept when the dialog is cancelled.
    text: String,
    /// Give the field the keyboard on the next frame.
    focus: bool,
}

impl OpenUrlDialog {
    fn show(&mut self) {
        self.open = true;
        self.focus = true;
    }
}

/// What the command line asks md-viewer to open.
#[derive(Debug, PartialEq)]
enum StartupTarget {
    /// No path: the previous session's tabs.
    Session,
    /// A document. A path that does not exist ends up here too and fails to
    /// open with the usual error.
    File(PathBuf),
    /// A folder, canonical: the Explorer root, its README the only tab.
    Folder(PathBuf),
    /// `-`: the Markdown read from standard input.
    Stdin(String),
    /// An `http://` or `https://` address: read in the background and
    /// shown in a tab like standard input (devlog 212).
    Url(String),
}

fn is_stdin_arg(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// Classify the command-line path; `stdin_markdown` is what `-` read.
fn startup_target(path: Option<&Path>, stdin_markdown: Option<String>) -> StartupTarget {
    match path {
        None => StartupTarget::Session,
        Some(path) if is_stdin_arg(path) => {
            StartupTarget::Stdin(stdin_markdown.unwrap_or_default())
        }
        Some(path) if path.to_str().is_some_and(url_fetch::is_web_url) => {
            StartupTarget::Url(path.to_string_lossy().trim().to_owned())
        }
        Some(path) if path.is_dir() => {
            StartupTarget::Folder(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
        }
        Some(path) => StartupTarget::File(path.to_path_buf()),
    }
}

/// The README a folder given on the command line opens with: `README.md` or
/// `README.markdown` in any letter case, `.md` first, and `README.md` before
/// `Readme.md` before `readme.md` where names differ only in case.
fn folder_readme(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            let rank = if name.eq_ignore_ascii_case("readme.md") {
                0
            } else if name.eq_ignore_ascii_case("readme.markdown") {
                1
            } else {
                return None;
            };
            path.is_file().then_some((rank, path))
        })
        .min()
        .map(|(_, path)| path)
}

/// The directory relative links and images in Markdown read from standard
/// input resolve against: the current one.
fn stdin_base_dir() -> PathBuf {
    std::env::current_dir()
        .map(|dir| dir.canonicalize().unwrap_or(dir))
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Keys that end input typed at a terminal.
const EOF_KEYS: &str = if cfg!(windows) {
    "Ctrl+Z, Enter"
} else {
    "Ctrl+D"
};

/// All of standard input, for `md-viewer -`, read to the end like a pipe:
/// typed at a terminal it ends with `EOF_KEYS`. A read error ends md-viewer
/// before it opens a window.
fn read_stdin_markdown() -> String {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        eprintln!("md-viewer: reading Markdown from the terminal until end of input ({EOF_KEYS})");
    }
    match read_markdown(stdin.lock()) {
        Ok(markdown) => markdown,
        Err(error) => {
            eprintln!("md-viewer: cannot read standard input: {error}");
            std::process::exit(1);
        }
    }
}

/// Read Markdown the way a file is read: every byte, invalid UTF-8 replaced.
fn read_markdown(mut reader: impl io::Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn should_detach(args: &Args, launched_from_terminal: bool) -> bool {
    launched_from_terminal && !args.foreground && !args.no_detach
}

/// Any standard stream on a terminal makes a terminal launch. That includes
/// `cat x.md | md-viewer -` and `md-viewer - < x.md`: stdin is a pipe or a
/// file there, but stdout and stderr are the terminal, so md-viewer detaches
/// and gives the prompt back as for a file. `main` has read stdin by then and
/// hands it to the detached child (`hand_off_markdown`).
fn launched_from_terminal() -> bool {
    std::io::stdin().is_terminal()
        || std::io::stdout().is_terminal()
        || std::io::stderr().is_terminal()
}

fn child_args_with_no_detach<I>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = OsString>,
{
    let mut child_args: Vec<OsString> = args.into_iter().skip(1).collect();
    let marker_position = child_args
        .iter()
        .position(|arg| arg == OsStr::new("--"))
        .unwrap_or(child_args.len());
    child_args.insert(marker_position, OsString::from("--no-detach"));
    child_args
}

/// Respawn md-viewer detached from the terminal. `stdin_markdown` is what
/// `-` read; the child gets it through a pipe as its own stdin.
fn spawn_detached_child(stdin_markdown: Option<&str>) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let child_args = child_args_with_no_detach(std::env::args_os());
    let mut command = Command::new(exe);

    command
        .args(child_args)
        .stdin(if stdin_markdown.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;

        // Start a new process group/session so the child survives after the
        // launching terminal hands control back to the shell.
        command.pre_exec(|| {
            extern "C" {
                fn setsid() -> i32;
            }

            if setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }

    let mut child = command.spawn()?;
    if let Some(markdown) = stdin_markdown {
        if let Err(error) = hand_off_markdown(&mut child, markdown) {
            // The caller falls back to the foreground: no second window.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    }
    Ok(())
}

/// Write `markdown` into the child's stdin pipe and close it. Returns once the
/// child has read all but what the pipe buffers, which it does first thing in
/// `main`; the rest stays in the pipe after this process exits. Nothing is
/// written to disk, so nothing is left behind if the child dies.
fn hand_off_markdown(child: &mut Child, markdown: &str) -> io::Result<()> {
    use std::io::Write;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("the child has no stdin pipe"))?;
    stdin.write_all(markdown.as_bytes())
}

fn main() -> eframe::Result<()> {
    env_logger::init();

    let args = Args::parse();

    // `-` reads the whole document while still attached to the terminal: a
    // detached child must not read a terminal the shell has taken back, and
    // a read error still reaches the user. The child is handed the text.
    let stdin_markdown = args
        .file
        .as_deref()
        .is_some_and(is_stdin_arg)
        .then(read_stdin_markdown);

    if should_detach(&args, launched_from_terminal()) {
        if let Err(err) = spawn_detached_child(stdin_markdown.as_deref()) {
            eprintln!("Failed to detach md-viewer process: {err}. Running in foreground.");
        } else {
            return Ok(());
        }
    }

    fall_back_to_x11_if_wayland_socket_is_dead();
    run_native_once(&args, stdin_markdown)
}

/// Build the native options and hand the app to eframe. Called once per
/// process: if the event loop cannot be created, winit forbids a second
/// attempt (`RecreationAttempt`), which is why backend selection is settled
/// up front instead of via retry.
fn run_native_once(args: &Args, stdin_markdown: Option<String>) -> eframe::Result<()> {
    // Calculate optimal window width assuming both sidebars are shown (the default)
    let optimal_width =
        CONTENT_OPTIMAL_WIDTH + EXPLORER_DEFAULT_WIDTH + OUTLINE_DEFAULT_WIDTH + PANEL_SEPARATORS;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([optimal_width, OPTIMAL_WINDOW_HEIGHT])
            .with_min_inner_size([400.0, 300.0])
            .with_title("Markdown Viewer")
            // Wayland app_id: GNOME matches running windows to pinned dock
            // icons via app_id (the Wayland WM_CLASS equivalent); without it
            // the launcher shows a second generic icon (#62). Must match the
            // StartupWMClass in the distributed .desktop file.
            .with_app_id("md-viewer")
            .with_drag_and_drop(true),
        // No vsync override: eframe 0.37 itself never blocks the swap on
        // Wayland (egui#5136), which is what devlog 073 fixed here for 0.33.
        ..Default::default()
    };

    let target = startup_target(args.file.as_deref(), stdin_markdown);
    let watch = !args.no_watch;

    eframe::run_native(
        "md-viewer",
        options,
        Box::new(move |cc| Ok(Box::new(MarkdownApp::new(cc, target, watch)))),
    )
}

/// winit 0.30 selects exactly one windowing backend from the environment and
/// never falls back: a non-empty WAYLAND_DISPLAY/WAYLAND_SOCKET commits it to
/// Wayland, and an unusable socket then aborts startup even when Xwayland is
/// available (seen in strict snaps on Ubuntu 26.04, #65). Probe the socket
/// before handing control to eframe; if it cannot be connected, clear the
/// Wayland variables so winit picks X11 up front.
#[cfg(unix)]
fn fall_back_to_x11_if_wayland_socket_is_dead() {
    // An inherited WAYLAND_SOCKET fd cannot be probed without consuming it;
    // trust it and let libwayland report any problem.
    if std::env::var_os("WAYLAND_SOCKET").is_some_and(|value| !value.is_empty()) {
        return;
    }

    let display = std::env::var("WAYLAND_DISPLAY")
        .ok()
        .filter(|v| !v.is_empty());
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    let Some(path) = wayland_display_socket_path(display.as_deref(), &runtime_dir) else {
        return;
    };

    if UnixStream::connect(&path).is_ok() {
        return;
    }

    log::warn!(
        "WAYLAND_DISPLAY points at {}, which cannot be connected to; falling back to X11",
        path.display()
    );
    std::env::remove_var("WAYLAND_DISPLAY");
    std::env::remove_var("WAYLAND_SOCKET");
}

#[cfg(not(unix))]
fn fall_back_to_x11_if_wayland_socket_is_dead() {}

/// Resolve the filesystem path of the Wayland socket from `WAYLAND_DISPLAY`
/// and `XDG_RUNTIME_DIR`, mirroring libwayland's lookup rules: an absolute
/// display name passes through, otherwise it is joined onto the runtime
/// directory. Returns `None` when the pair does not describe a concrete
/// socket — Wayland was never usable in that case, so there is nothing to
/// probe or clear.
fn wayland_display_socket_path(display: Option<&str>, runtime_dir: &OsStr) -> Option<PathBuf> {
    let name = Path::new(display?);
    if name.as_os_str().is_empty() {
        return None;
    }
    if name.is_absolute() {
        return Some(name.to_path_buf());
    }
    if runtime_dir.is_empty() {
        return None;
    }
    Some(Path::new(runtime_dir).join(name))
}

/// Source of a lightbox texture. Mermaid pre-rasterizes its own texture so we
/// own the handle to keep it alive; loader-managed images (egui_extras) just
/// give us an id whose lifetime is governed by the loader.
enum LightboxTexture {
    Owned(egui::TextureHandle),
    Loaded(egui::TextureId),
}

impl LightboxTexture {
    fn id(&self) -> egui::TextureId {
        match self {
            Self::Owned(handle) => handle.id(),
            Self::Loaded(id) => *id,
        }
    }
}

struct LightboxState {
    /// GPU-resident texture (mermaid-owned or loader-owned). Zoom scales it — instant.
    texture: LightboxTexture,
    /// Original rasterized pixel dimensions (before any zoom)
    base_size: egui::Vec2,
    zoom: f32,
    /// Unique ID per open — prevents stale egui Area/ScrollArea state between opens
    open_id: u64,
    /// Tracks scroll offset for zoom-to-cursor (we maintain our own copy because
    /// egui's ScrollArea may clamp the old offset when content size changes mid-zoom)
    scroll_offset: egui::Vec2,
    /// The document's images, when it has more than one and an image (not a
    /// diagram) was opened: ← / → step through them (devlog 176).
    gallery: Option<egui_commonmark_extended::ImageGallery>,
    /// The gallery image stepped to while its texture is still loading; the
    /// one shown stays until it is ready.
    pending_step: Option<usize>,
    /// The gallery image shown could not be loaded: its file name.
    load_failed: Option<String>,
}

impl LightboxState {
    fn new(texture: LightboxTexture, base_size: egui::Vec2, open_id: u64) -> Self {
        Self {
            texture,
            base_size,
            zoom: 1.0,
            open_id,
            scroll_offset: egui::Vec2::ZERO,
            gallery: None,
            pending_step: None,
            load_failed: None,
        }
    }

    /// Step to the next (or previous) image of the gallery, wrapping around.
    fn step(&mut self, forward: bool) {
        let Some(gallery) = &self.gallery else {
            return;
        };
        let from = self.pending_step.unwrap_or(gallery.index);
        self.pending_step = Some(step_index(gallery.uris.len(), from, forward));
    }

    /// "3 / 8": the position of the image shown, or stepped to.
    fn counter_label(&self) -> Option<String> {
        let gallery = self.gallery.as_ref()?;
        let index = self.pending_step.unwrap_or(gallery.index);
        Some(format!("{} / {}", index + 1, gallery.uris.len()))
    }
}

/// The image after (or before) `index` among `len`, wrapping around.
fn step_index(len: usize, index: usize, forward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    if forward {
        (index + 1) % len
    } else {
        (index + len - 1) % len
    }
}

/// The last path segment of an image URI, for the "could not load" notice.
fn image_uri_name(uri: &str) -> &str {
    uri.rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(uri)
}

/// Check if a path is on a GVFS FUSE mount (e.g., SFTP via Thunar/Nautilus).
fn is_gvfs_path(path: &Path) -> bool {
    path.starts_with("/run/user/") && path.components().any(|c| c.as_os_str() == "gvfs")
}

/// Wrapper for file watchers that supports both inotify (local) and poll (GVFS/remote).
enum FileWatcher {
    Inotify(Debouncer<RecommendedWatcher>),
    Poll(Debouncer<PollWatcher>),
    Dual {
        inotify: Debouncer<RecommendedWatcher>,
        poll: Debouncer<PollWatcher>,
    },
}

impl FileWatcher {
    fn inotify_watcher(&mut self) -> Option<&mut dyn notify::Watcher> {
        match self {
            FileWatcher::Inotify(d) | FileWatcher::Dual { inotify: d, .. } => Some(d.watcher()),
            FileWatcher::Poll(_) => None,
        }
    }

    fn poll_watcher(&mut self) -> Option<&mut dyn notify::Watcher> {
        match self {
            FileWatcher::Poll(d) | FileWatcher::Dual { poll: d, .. } => Some(d.watcher()),
            FileWatcher::Inotify(_) => None,
        }
    }
}

/// The Fonts dialog's family list. The scan behind it probes every installed
/// family's Latin coverage (`scan_pickable_font_families`, about 0.5 s of
/// CPU), so it starts only when the dialog first asks for it, at most once per
/// run (devlog 109).
#[derive(Default)]
struct FontFamilyList {
    /// One canonical name per body-capable family. Empty until the scan lands.
    names: Vec<String>,
    /// Lowercased `names`, computed once so the dialog's search filter does
    /// not re-lowercase every name on every frame.
    names_lower: Vec<String>,
    pending: Option<Receiver<Vec<String>>>,
    requested: bool,
}

impl FontFamilyList {
    /// Starts the scan unless one was already started in this run.
    fn request(&mut self, spawn: impl FnOnce() -> Option<Receiver<Vec<String>>>) {
        if self.requested {
            return;
        }
        self.requested = true;
        self.pending = spawn();
    }

    /// True while a started scan has not delivered yet.
    fn scanning(&self) -> bool {
        self.pending.is_some()
    }

    /// Collects a finished scan without blocking. Returns true when the list
    /// arrived this call.
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(names) => {
                self.names_lower = names.iter().map(|name| name.to_ascii_lowercase()).collect();
                self.names = names;
                self.pending = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                // The scan thread ended without sending (it panicked): stop
                // polling and keep "System Default" as the only choice.
                self.pending = None;
                false
            }
        }
    }
}

/// Runs `scan_pickable_font_families` on its own thread. `None` if the thread
/// could not be spawned; the dialog then offers only "System Default".
fn spawn_font_family_scan() -> Option<Receiver<Vec<String>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("font-family-scan".to_owned())
        .spawn(move || {
            let _ = tx.send(scan_pickable_font_families());
        })
        .ok()
        .map(|_| rx)
}

struct MarkdownApp {
    tabs: Vec<Tab>,
    active_tab: usize,
    dark_mode: bool,
    zoom_level: f32,
    show_outline: bool,
    /// Whether the tab bar is shown (#208). The bar is still shown while the
    /// active tab is in Edit mode, because it holds the Preview|Edit toggle
    /// and the unsaved-changes marker.
    show_tab_bar: bool,
    /// Number the lines of code blocks (View → Code Line Numbers, devlog 189).
    code_line_numbers: bool,
    /// The code colour themes and the ones to choose from (devlog 197).
    code_themes: code_theme::CodeThemes,
    full_width_content: bool,
    math_scale: f32,
    // Selection/highlight background color override. `None` = theme default.
    highlight_color: Option<egui::Color32>,
    // Mirrors `last_applied_dark_mode`: only rebuild Visuals when this changes.
    last_applied_highlight_color: Option<egui::Color32>,
    // Hyperlink text color override. `None` = theme default.
    link_color: Option<egui::Color32>,
    last_applied_link_color: Option<egui::Color32>,
    // Inline code background override (#389). `None` = theme default.
    code_bg_color: Option<egui::Color32>,
    last_applied_code_bg_color: Option<egui::Color32>,
    // Inline code text colour override (#389). `None` = the text's colour.
    code_text_color: Option<egui::Color32>,
    show_color_settings_dialog: bool,
    // Document body/heading font. `None` = auto-detected system sans-serif.
    selected_font_family: Option<String>,
    // Body-font families the picker offers, scanned in a background thread
    // the first time the Fonts dialog opens (devlog 109).
    font_families: FontFamilyList,
    // Mirrors the font setup inputs (picked family, preset, size class): only
    // reload fonts when this tuple changes.
    last_applied_font_config: Option<(Option<String>, FontPreset, TextSizeClass)>,
    // Full font set (every script and emoji fallback) being built off the UI
    // thread after a startup that only needed the base set (devlog 100). The
    // config is the one it was built for; a result for an older config is
    // dropped.
    pending_full_fonts: Option<Receiver<(FontConfig, egui::FontDefinitions)>>,
    show_font_dialog: bool,
    // Transient UI-only search text for the font picker (not persisted).
    font_filter: String,
    // Disables egui's glyph pixel-snapping when true. Applied unconditionally
    // every frame (see ctx.set_zoom_factor below) since it's a single write
    // into egui's own memory, not worth a last-applied change-gate.
    smooth_text_rendering: bool,
    // Whether images with an http(s) URI are fetched (#289).
    remote_images: RemoteImages,
    // Which markdown viewer's font choices lead the font chains.
    font_preset: FontPreset,
    // Shared text-size class across all presets.
    text_size_class: TextSizeClass,
    watch_enabled: bool,
    error_message: Option<String>,
    /// An action that would lose unsaved edits, waiting for the reader's
    /// Save / Don't Save / Cancel (devlog 214).
    unsaved_prompt: Option<AfterPrompt>,
    /// The reader answered the quit question: the next close request goes
    /// through.
    quit_confirmed: bool,
    /// Why an Open in Editor or Reveal in Folder failed, sent by its
    /// `desktop-launch` thread and shown in the error bar (devlog 180).
    launch_errors: (mpsc::Sender<String>, Receiver<String>),
    /// An export in flight (HTML, PDF or the Print page): its kind and the
    /// export thread's answer (devlogs 181, 196).
    export_rx: Option<(ExportKind, mpsc::Receiver<Result<PathBuf, String>>)>,
    /// The last export that finished, shown in the top bar for a while.
    export_done: Option<(ExportKind, PathBuf, Instant)>,
    /// Web documents being read on `url-fetch` threads (devlog 212).
    url_fetches: url_fetch::UrlFetches,
    /// File → Open URL…'s dialog.
    open_url_dialog: OpenUrlDialog,
    is_dragging: bool,
    /// The document area (the `CentralPanel` rect) as of this frame. The
    /// lightbox backdrop and the drop overlay cover exactly this area; egui
    /// 0.33's `Context::available_rect()` returned it after the panels were
    /// laid out, and egui 0.37 removed that method.
    document_rect: egui::Rect,
    // File watcher state (inotify for local, poll for GVFS/remote)
    watcher: Option<FileWatcher>,
    watcher_rx: Option<Receiver<Result<Vec<notify_debouncer_mini::DebouncedEvent>, notify::Error>>>,
    watcher_retry_count: u32,
    // Set of paths being watched (individual tab files)
    watched_paths: HashSet<PathBuf>,
    // Explorer directories being watched non-recursively: the root plus each
    // currently-expanded directory. Mirrors the lazy explorer tree so startup
    // doesn't recursively walk the whole root subtree (issue: ~6s hang on a
    // huge home directory).
    watched_explorer_dirs: HashSet<PathBuf>,
    /// Whether the last explorer watch set was cut to the budget, so the
    /// warning is logged once when it starts rather than on every reconcile.
    explorer_watches_cut: bool,
    // Tab being hovered for close button
    hovered_tab: Option<usize>,
    // File explorer state
    file_explorer: FileExplorer,
    show_explorer: bool,
    explorer_width: f32,
    outline_width: f32,
    /// Split mode's divider (devlog 216): the editor's share of the width
    /// the panes share, `SPLIT_RATIO_MIN..=SPLIT_RATIO_MAX`; the same for
    /// every tab.
    split_ratio: f32,
    /// The highlighted outline row last scrolled into view, as (tab id,
    /// heading index): the outline follows the active heading only when it
    /// changes, so it can still be scrolled by hand (devlog 145).
    outline_revealed: Option<(egui::Id, usize)>,
    /// A fold toggle (− / +) changed the outline last frame. The highlight
    /// may move with it (to a collapsed parent, or back to its child), but the
    /// outline does not scroll to it: a toggle never moves the list (devlog 145).
    outline_toggled: bool,
    /// Blank rows kept below the outline after a collapse (`OutlineHold`).
    outline_hold: Option<OutlineHold>,
    // Flash effect for updated files (path -> start time)
    flashing_paths: HashMap<PathBuf, Instant>,
    // True if running on virtual display (e.g., Xvfb :99) - limits frame rate
    is_virtual_display: bool,
    // Stored context for waking egui from the watcher bridge thread
    egui_ctx: egui::Context,
    // Track state to avoid unconditional repaints
    last_applied_dark_mode: Option<bool>,
    // Last zoom level handed to set_zoom_factor; skips redundant writes
    last_applied_zoom_level: Option<f32>,
    last_window_title: String,
    selftest_frames: usize,
    title_dirty: bool,
    /// Cached set of open tab paths for file explorer highlighting (avoids per-frame syscalls)
    open_tab_paths: HashSet<PathBuf>,
    // Lightbox overlay for enlarged mermaid diagrams
    lightbox: Option<LightboxState>,
    // Scroll delta captured from raw_input_hook for lightbox zoom (stripped from RawInput)
    lightbox_scroll: f32,
    // Counter for unique lightbox IDs (prevents stale egui state between opens)
    lightbox_open_count: u64,
    // Find-bar state (current-document search)
    search: SearchState,
    quick_open: QuickOpenState,
    /// Search in Folder (Ctrl+Shift+F, devlog 190).
    folder_search: folder_search::FolderSearchState,
    /// The outline's "Linked from" section (devlog 193).
    backlinks: backlinks::BacklinksState,
    /// The hover preview of a linked note (devlog 194).
    link_preview: link_preview::LinkPreviewState,
    /// Fold choices per document, kept across restarts (devlog 200).
    fold_memory: fold_memory::FoldMemory,
    /// Bookmarked lines per document (devlog 211).
    bookmarks: bookmarks::BookmarkMemory,
    // Recently opened files (most-recent first), shown on the welcome page
    recent_files: Vec<RecentEntry>,
    recent_folders: Vec<PathBuf>,
    // Welcome page: whether the recent list is expanded ("Show more")
    welcome_show_all: bool,
    // MCP bridge for E2E testing
    #[cfg(feature = "mcp")]
    mcp_bridge: McpBridge,
}

/// The inputs of a font setup: picked family, preset, size class.
type FontConfig = (Option<String>, FontPreset, TextSizeClass);

impl MarkdownApp {
    fn new(cc: &eframe::CreationContext<'_>, target: StartupTarget, watch: bool) -> Self {
        // Load persisted state (needed before font setup, which reads the
        // persisted font family, preset, and text-size class).
        let persisted: PersistedState = cc
            .storage
            .and_then(|s| eframe::get_value(s, APP_KEY))
            .unwrap_or_default();
        let selected_font_family = persisted.selected_font_family;
        let font_preset = persisted.font_preset.unwrap_or_default();
        let text_size_class = persisted.text_size_class.unwrap_or_default();

        // Install the base font set: the user's picked family (font picker)
        // or the preset's emulated stack, with its bold and mono faces. The
        // script and emoji fallbacks are added at the end of `new`, either
        // right away when the startup text needs them or on a background
        // thread (devlog 100).
        let mut font_loader = FontLoader::new();
        let base_fonts = font_loader.definitions(
            selected_font_family.as_deref(),
            font_preset,
            FontScope::Base,
        );
        install_fonts(&cc.egui_ctx, base_fonts.clone(), text_size_class);

        // Clear stale egui widget data loaded from disk (scroll offsets, panel sizes, etc.)
        // We don't persist egui memory (see persist_egui_memory), but eframe always
        // loads it if present. This purges the old blob so it doesn't waste startup time/RAM.
        cc.egui_ctx.memory_mut(|mem| mem.data = Default::default());

        // Disable egui's built-in Ctrl+/- zoom — we handle zoom ourselves
        cc.egui_ctx
            .options_mut(|opt| opt.zoom_with_keyboard = false);
        // One mouse-wheel click scrolls twice egui's default (40 pt per line).
        // Up to 0.3.5 that speed came, by accident, from a scroll-during-
        // selection workaround that re-applied every wheel delta on top of
        // egui's own scrolling; egui 0.37 removed the API it used. Keeping the
        // speed users know (devlog 089). Trackpad pixel deltas stay 1x.
        cc.egui_ctx
            .options_mut(|opt| opt.input_options.line_scroll_speed = WHEEL_LINE_SCROLL_SPEED);

        // Set constant styles once at init (never changes at runtime)
        cc.egui_ctx.global_style_mut(|style| {
            // Constant floating-scrollbar geometry (#139).
            //
            // egui's floating bar animates its width between `floating_width`
            // (2) and `bar_width` (10) on hover. A dormant floating bar is
            // hidden by `dormant_*_opacity: 0.0`, not by being thin, so that
            // width governs the bar's *interact* rect and nothing visible.
            // Beside a panel divider the growing and shrinking rect claims and
            // releases the pointer on alternating frames, and at the one pixel
            // just outside the resize handle the two never settle.
            //
            // Measured on Xvfb with the pointer held still: on `main` exactly
            // one x out of 36 cycles through four states, in both the painted
            // pixels and the cursor shape; with the width pinned, zero — and
            // both builds produce an identical state map across x, so this
            // removes the oscillation rather than moving it out of view.
            // `scripts/hover-stability.sh` is that measurement.
            style.spacing.scroll.floating_width = style.spacing.scroll.bar_width;
            style.url_in_tooltip = true;
            use egui::{FontId, TextStyle};
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(16.0));
            style
                .text_styles
                .insert(TextStyle::Heading, FontId::proportional(32.0));
            style
                .text_styles
                .insert(TextStyle::Small, FontId::proportional(13.0));
            style
                .text_styles
                .insert(TextStyle::Monospace, FontId::monospace(14.0));

            // Smoother scroll animation
            style.animation_time = 0.15;
            style.scroll_animation.points_per_second = 1500.0;

            // Reduce resize grab radius to prevent overlap with adjacent scrollbars
            style.interaction.resize_grab_radius_side = SIDEBAR_RESIZE_GRAB_RADIUS;

            // egui 0.37 enlarged the default button padding (4,1 -> 8,2) and
            // widget height (18 -> 20). Keep 0.33's compact chrome
            // (devlog 089).
            style.spacing.button_padding = egui::vec2(4.0, 1.0);
            style.spacing.interact_size.y = 18.0;
        });
        cc.egui_ctx
            .replace_widget_theme(ChromeButtonStyle(egui::theme::DefaultStyle));

        let dark_mode = persisted
            .dark_mode
            .unwrap_or_else(|| cc.egui_ctx.global_style().visuals.dark_mode);
        let zoom_level = persisted.zoom_level.unwrap_or(1.0).clamp(0.5, 3.0);
        let show_outline = persisted.show_outline.unwrap_or(true);
        let show_tab_bar = persisted.show_tab_bar.unwrap_or(true);
        let code_line_numbers = persisted.code_line_numbers.unwrap_or(false);
        let mut code_themes = code_theme::CodeThemes::new(
            persisted.code_theme_dark.clone(),
            persisted.code_theme_light.clone(),
        );
        // A custom theme chosen last time is read before code needs it.
        code_themes.rescan();
        let full_width_content = persisted.full_width_content.unwrap_or(true);
        let math_scale = persisted.math_scale.unwrap_or(1.0).clamp(1.0, 2.0);
        let highlight_color = persisted
            .highlight_color
            .map(|[r, g, b, a]| egui::Color32::from_rgba_premultiplied(r, g, b, a));
        let link_color = persisted
            .link_color
            .map(|[r, g, b, a]| egui::Color32::from_rgba_premultiplied(r, g, b, a));
        let code_bg_color = persisted
            .code_bg_color
            .map(|[r, g, b, a]| egui::Color32::from_rgba_premultiplied(r, g, b, a));
        let code_text_color = persisted
            .code_text_color
            .map(|[r, g, b, a]| egui::Color32::from_rgba_premultiplied(r, g, b, a));
        let smooth_text_rendering = persisted.smooth_text_rendering.unwrap_or(false);
        let remote_images = persisted.remote_images.unwrap_or_default();
        // A folder on the command line shows the Explorer, as Open Folder does.
        let show_explorer =
            matches!(target, StartupTarget::Folder(_)) || persisted.show_explorer.unwrap_or(true);
        let explorer_width =
            restored_sidebar_width(persisted.explorer_width, EXPLORER_DEFAULT_WIDTH);
        let outline_width = restored_sidebar_width(persisted.outline_width, OUTLINE_DEFAULT_WIDTH);
        let split_ratio = restored_split_ratio(persisted.split_ratio);

        // Determine initial tabs
        let mut startup_error = None;
        let initial_tabs: Vec<Tab> = if let StartupTarget::File(path) = &target {
            // CLI argument takes priority
            match Tab::new(path.clone()) {
                Ok(tab) => vec![tab],
                Err(error) => {
                    startup_error = Some(format!("Unable to open {}: {error}", path.display()));
                    Vec::new()
                }
            }
        } else if let StartupTarget::Folder(folder) = &target {
            // A folder opens its README, if any, not the previous session.
            let mut tabs = Vec::new();
            if let Some(readme) = folder_readme(folder) {
                match Tab::new(readme.clone()) {
                    Ok(tab) => tabs.push(tab),
                    Err(error) => {
                        startup_error =
                            Some(format!("Unable to open {}: {error}", readme.display()));
                    }
                }
            }
            tabs
        } else if let StartupTarget::Stdin(markdown) = &target {
            vec![Tab::from_stdin(markdown, &stdin_base_dir())]
        } else if let StartupTarget::Url(_) = &target {
            // The tab opens once the document is read (`poll_url_fetches`).
            Vec::new()
        } else if let Some(paths) = persisted.open_tabs {
            // Restore previous session tabs, each where it was read (devlog
            // 192).
            let recent = persisted.recent_files.as_deref().unwrap_or_default();
            paths
                .into_iter()
                .filter(|p| p.exists())
                .filter_map(|path| match Tab::new(path.clone()) {
                    Ok(mut tab) => {
                        let place = recent
                            .iter()
                            .find(|entry| entry.path == tab.path)
                            .and_then(|entry| entry.place);
                        if place.is_some() {
                            tab.go_to_place(place);
                        }
                        Some(tab)
                    }
                    Err(error) => {
                        log::warn!("Unable to restore {}: {error}", path.display());
                        None
                    }
                })
                .collect()
        } else {
            // No file and no saved session → start empty (welcome page).
            Vec::new()
        };

        let tabs = initial_tabs;

        let active_tab = persisted
            .active_tab
            .unwrap_or(0)
            .min(tabs.len().saturating_sub(1));

        // Initialize file explorer
        let mut file_explorer = FileExplorer::default();

        // Restore sort order before scanning (so initial scan uses correct order)
        if let Some(sort_order) = persisted.explorer_sort_order {
            file_explorer.sort_order = sort_order;
        }

        let explorer_root = startup_explorer_root(
            &target,
            persisted.explorer_closed.unwrap_or(false),
            persisted.explorer_root,
            tabs.first().map(|tab| tab.path.as_path()),
        );

        // Bound the expansion set before the background scan or watcher sees it.
        if let Some(root) = explorer_root {
            if let Some(expanded) = persisted.expanded_dirs {
                if file_explorer.restore_expansion(expanded, Some(&root)) {
                    let message = format!(
                        "Explorer restored only the first {} saved expanded directories.",
                        FileExplorer::BULK_EXPANSION_LIMIT
                    );
                    log::warn!("{message}");
                    startup_error.get_or_insert(message);
                }
            }
            file_explorer.set_root(root);
        }

        #[cfg(feature = "mcp")]
        let mcp_bridge = McpBridge::builder().port(9877).build();
        #[cfg(feature = "mcp")]
        log::info!("MCP bridge listening on port {}", mcp_bridge.port());

        // Detect virtual display (e.g., Xvfb :99) to limit frame rate
        // Virtual displays lack vsync, causing unlimited FPS and high CPU
        let is_virtual_display = std::env::var("DISPLAY")
            .map(|d| d != ":0" && d != ":0.0" && !d.is_empty())
            .unwrap_or(false);

        let mut app = Self {
            tabs,
            active_tab,
            dark_mode,
            zoom_level,
            show_outline,
            show_tab_bar,
            code_line_numbers,
            code_themes,
            full_width_content,
            math_scale,
            // Frame 1 always rebuilds Visuals anyway (last_applied_dark_mode
            // starts at None), so this just avoids a spurious second rebuild
            // afterward if nothing further changes.
            highlight_color,
            last_applied_highlight_color: highlight_color,
            link_color,
            last_applied_link_color: link_color,
            code_bg_color,
            last_applied_code_bg_color: code_bg_color,
            code_text_color,
            show_color_settings_dialog: false,
            // Already applied in `new` (base set, then the full set now or
            // from `pending_full_fonts`); last_applied starts in sync so
            // update() doesn't redundantly reload fonts on frame 1.
            last_applied_font_config: Some((
                selected_font_family.clone(),
                font_preset,
                text_size_class,
            )),
            selected_font_family,
            font_families: FontFamilyList::default(),
            pending_full_fonts: None,
            show_font_dialog: false,
            font_filter: String::new(),
            smooth_text_rendering,
            remote_images,
            font_preset,
            text_size_class,
            watch_enabled: watch,
            error_message: startup_error,
            unsaved_prompt: None,
            quit_confirmed: false,
            launch_errors: mpsc::channel(),
            export_rx: None,
            url_fetches: url_fetch::UrlFetches::default(),
            open_url_dialog: OpenUrlDialog::default(),
            export_done: None,
            is_dragging: false,
            document_rect: egui::Rect::NOTHING,
            watcher: None,
            watcher_rx: None,
            watcher_retry_count: 0,
            watched_paths: HashSet::new(),
            watched_explorer_dirs: HashSet::new(),
            explorer_watches_cut: false,
            hovered_tab: None,
            file_explorer,
            show_explorer,
            explorer_width,
            outline_width,
            split_ratio,
            outline_revealed: None,
            outline_toggled: false,
            outline_hold: None,
            flashing_paths: HashMap::new(),
            is_virtual_display,
            egui_ctx: cc.egui_ctx.clone(),
            last_applied_dark_mode: None,
            last_applied_zoom_level: None,
            last_window_title: String::new(),
            selftest_frames: 0,
            title_dirty: true,
            open_tab_paths: HashSet::new(),
            lightbox: None,
            lightbox_scroll: 0.0,
            lightbox_open_count: 0,
            search: {
                let options = persisted.search_options.unwrap_or_default();
                SearchState {
                    case_sensitive: options.case_sensitive,
                    whole_word: options.whole_word,
                    regex: options.regex,
                    ..SearchState::default()
                }
            },
            quick_open: QuickOpenState::default(),
            folder_search: folder_search::FolderSearchState::default(),
            backlinks: backlinks::BacklinksState::default(),
            link_preview: link_preview::LinkPreviewState::default(),
            fold_memory: restored_fold_memory(persisted.fold_states.unwrap_or_default()),
            bookmarks: restored_bookmarks(persisted.bookmarks.unwrap_or_default()),
            recent_files: persisted.recent_files.unwrap_or_default(),
            recent_folders: persisted.recent_folders.unwrap_or_default(),
            welcome_show_all: false,
            #[cfg(feature = "mcp")]
            mcp_bridge,
        };

        app.refresh_open_tab_paths();

        // Record a CLI-provided file as recent (an explicit open). Session-restored
        // tabs are not treated as explicit opens, so they are not recorded here.
        match &target {
            StartupTarget::File(f) => {
                let f = f.canonicalize().unwrap_or_else(|_| f.clone());
                app.record_recent(&f);
            }
            // As File → Open Folder… records it, and an Explorer click its README.
            StartupTarget::Folder(folder) => {
                push_recent_folder(&mut app.recent_folders, folder);
                if let Some(readme) = app.tabs.first().map(|tab| tab.path.clone()) {
                    app.record_recent(&readme);
                }
            }
            // Standard input cannot be opened again, so it is not recent.
            StartupTarget::Stdin(_) | StartupTarget::Session => {}
            // Nor is a web document a file to list there.
            StartupTarget::Url(url) => app.start_url_fetch(
                url_fetch::FetchRequest::new(url, url_fetch::FetchTarget::NewTab),
                &cc.egui_ctx,
            ),
        }

        if watch {
            app.start_watching();
        }

        app.finish_startup_fonts(&cc.egui_ctx, font_loader, &base_fonts);

        app
    }

    /// Text the first frames can draw: the active document, tab titles and
    /// paths, and the recent-files list. The explorer tree is scanned
    /// asynchronously and is not available yet; its names are covered once
    /// the full font set lands, a few hundred milliseconds in.
    fn startup_texts(&self) -> Vec<std::borrow::Cow<'_, str>> {
        let mut texts: Vec<std::borrow::Cow<'_, str>> = Vec::new();
        if let Some(tab) = self.tabs.get(self.active_tab) {
            texts.push(tab.content.as_str().into());
        }
        for tab in &self.tabs {
            texts.push(tab.path.to_string_lossy());
        }
        for entry in &self.recent_files {
            texts.push(entry.path.to_string_lossy());
        }
        texts
    }

    /// Complete the font setup `new` started with the base set.
    ///
    /// If the startup text has a character the base faces lack, install the
    /// full set now, so the first frame draws it (the behaviour before
    /// devlog 100). Otherwise build the full set on a background thread and
    /// let `update` install it.
    fn finish_startup_fonts(
        &mut self,
        ctx: &egui::Context,
        mut font_loader: FontLoader,
        base_fonts: &egui::FontDefinitions,
    ) {
        let config: FontConfig = (
            self.selected_font_family.clone(),
            self.font_preset,
            self.text_size_class,
        );
        let covered = {
            let texts = self.startup_texts();
            base_covers(base_fonts, texts.iter().map(|t| t.as_ref()))
        };
        if !covered {
            log::info!("Startup text needs fallback fonts; installing the full set now");
            let full = font_loader.definitions(config.0.as_deref(), config.1, FontScope::Full);
            install_fonts(ctx, full, config.2);
            return;
        }
        drop(font_loader);
        log::info!(
            "Startup text is covered by the base fonts; loading fallbacks in the background"
        );
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("font-fallbacks".to_owned())
            .spawn(move || {
                let full =
                    FontLoader::new().definitions(config.0.as_deref(), config.1, FontScope::Full);
                let _ = tx.send((config, full));
            })
            .is_ok();
        if spawned {
            self.pending_full_fonts = Some(rx);
        } else {
            // No thread: build it here, as before devlog 100.
            let full = FontLoader::new().definitions(
                self.selected_font_family.as_deref(),
                self.font_preset,
                FontScope::Full,
            );
            install_fonts(ctx, full, self.text_size_class);
        }
    }

    fn window_title(&self) -> String {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            format!("{} - Markdown Viewer", tab.title())
        } else {
            "Markdown Viewer".to_string()
        }
    }

    fn is_markdown_file(path: &std::path::Path) -> bool {
        path.extension()
            .map(|ext| {
                let ext = ext.to_string_lossy().to_lowercase();
                ext == "md" || ext == "markdown" || ext == "txt"
            })
            .unwrap_or(false)
    }

    fn open_file_dialog(&mut self) {
        let initial_dir = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.path.parent())
            .map(Path::to_path_buf)
            .or_else(|| self.file_explorer.root.clone());

        match pick_file(initial_dir.as_deref()) {
            Ok(Some(path)) => self.open_in_new_tab(path),
            Ok(None) => {}
            Err(error) => {
                log::error!("Unable to open file picker: {error}");
                self.error_message = Some(format!("Unable to open file picker: {error}"));
            }
        }
    }

    /// Every document zoom change (keys, Ctrl+wheel, the View menu) goes
    /// through here, so each tab keeps the text at the middle of its pane
    /// (#375, devlog 191): the tab notes where, and the anchor is set once
    /// the new zoom is in effect.
    fn set_zoom(&mut self, zoom: f32) {
        if zoom == self.zoom_level {
            return;
        }
        for tab in &mut self.tabs {
            tab.pending_zoom_anchor = tab.zoom_anchor(zoom);
        }
        self.zoom_level = zoom;
    }

    /// Open a native folder picker and point the file explorer at the chosen
    /// directory (issue #28). The chosen root is persisted via `save()`.
    fn open_folder_dialog(&mut self) {
        match pick_folder(self.file_explorer.root.as_deref()) {
            Ok(Some(path)) => self.open_folder(path),
            Ok(None) => {}
            Err(error) => {
                log::error!("Unable to open folder picker: {error}");
                self.error_message = Some(format!("Unable to open folder picker: {error}"));
            }
        }
    }

    /// Whether File → Export as HTML…, Export as PDF… and Print… have a
    /// document to export: a tab with text, and no export running already.
    fn can_export(&self) -> bool {
        self.export_rx.is_none()
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| !tab.content.is_empty())
    }

    /// What the export of the active tab needs from it, off the UI thread.
    fn active_export_input(&self) -> Option<export_html::ExportInput> {
        let tab = self.tabs.get(self.active_tab)?;
        let title = if tab.is_virtual() {
            tab.document_title.clone().unwrap_or_else(|| tab.title())
        } else {
            export_html::page_title(tab.document_title.as_deref(), &tab.path)
        };
        Some(export_html::ExportInput {
            markdown: tab.content.clone(),
            document_path: tab.path.clone(),
            title,
            wikilinks: tab.wikilink_paths.clone(),
            code_colours: Some(self.code_themes.export_colours()),
        })
    }

    /// Ask where to save the active tab's export of `kind`: next to its
    /// file, named after it. `None` when the user cancels or the dialog
    /// fails (the error bar says why).
    fn ask_export_path(&mut self, kind: SaveKind) -> Option<PathBuf> {
        let tab = self.tabs.get(self.active_tab)?;
        let initial_dir = tab.path.parent().map(Path::to_path_buf);
        // Standard input and a web document are named by their title:
        // `stdin.html`, `README.html`.
        let named = if tab.is_virtual() {
            PathBuf::from(tab.title())
        } else {
            tab.path.clone()
        };
        let file_name = match kind {
            SaveKind::Html => export_html::default_export_name(&named),
            SaveKind::Pdf => print_pdf::default_pdf_name(&named),
        };
        match pick_save_file(initial_dir.as_deref(), &file_name, kind) {
            Ok(out) => out,
            Err(error) => {
                log::error!("Unable to open save dialog: {error}");
                self.error_message = Some(format!("Unable to open save dialog: {error}"));
                None
            }
        }
    }

    /// Run `job` on a thread of its own and show its progress and answer in
    /// the top bar (devlogs 181, 196).
    fn start_export(
        &mut self,
        kind: ExportKind,
        job: impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name(kind.thread_name().to_owned())
            .spawn(move || {
                let _ = tx.send(job());
            });
        match spawned {
            Ok(_) => {
                self.export_done = None;
                self.export_rx = Some((kind, rx));
            }
            Err(error) => {
                self.error_message = Some(format!("Could not start the export: {error}"));
            }
        }
    }

    /// File → Export as HTML… (devlog 181): ask where to save the active
    /// tab's text (next to its file, named after it) and write the page on an
    /// `export-html` thread, since formulas and diagrams take a while.
    fn export_active_tab_html(&mut self) {
        if !self.can_export() {
            return;
        }
        let Some(out) = self.ask_export_path(SaveKind::Html) else {
            return;
        };
        let Some(input) = self.active_export_input() else {
            return;
        };
        self.start_export(ExportKind::Html, move || {
            let out_dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
            let html = export_html::export_html(&input, &out_dir);
            fs::write(&out, html)
                .map(|()| out.clone())
                .map_err(|error| format!("Could not write {}: {error}", out.display()))
        });
    }

    /// File → Export as PDF… (devlog 196): ask where to save the PDF, then
    /// on an `export-pdf` thread write the HTML export to the temp folder and
    /// have a headless Chromium-family browser print it there.
    fn export_active_tab_pdf(&mut self) {
        if !self.can_export() {
            return;
        }
        let Some(out) = self.ask_export_path(SaveKind::Pdf) else {
            return;
        };
        let Some(input) = self.active_export_input() else {
            return;
        };
        self.start_export(ExportKind::Pdf, move || {
            let browser = print_pdf::system_browser();
            print_pdf::export_pdf(&input, &out, browser.as_deref(), print_pdf::PDF_TIMEOUT)
        });
    }

    /// File → Print… (devlog 196): write the HTML export, with a script that
    /// opens the print dialog, to the temp folder on a `print-page` thread
    /// and open it in the default browser.
    /// Navigate → Add Bookmark (Ctrl+B, devlog 211): bookmark the line at
    /// the top of the pane, or the first line at the top of the document.
    /// Standard input has no file to keep them for.
    fn add_bookmark(&mut self) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if tab.is_virtual() || !tab.shows_preview() {
            return;
        }
        let source = tab.reading_place().map_or(0, |place| place.source);
        self.bookmarks.add(&tab.path, &tab.content, source);
    }

    /// Jump to the active document's bookmark `index`, found again by its
    /// line's text, as a Back step; folds holding it open. A line that is
    /// gone is reported.
    fn jump_to_bookmark(&mut self, index: usize) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(bookmark) = self.bookmarks.get(&tab.path).get(index).cloned() else {
            return;
        };
        match bookmarks::locate(&tab.content, &bookmark) {
            Some(source) => {
                let here = tab.here();
                tab.push_history_step(here);
                tab.go_to_place(Some(ReadingPlace {
                    source,
                    delta: -BOOKMARK_INSET,
                }));
            }
            None => {
                self.error_message = Some(format!(
                    "The bookmarked line \"{}\" is no longer in this document.",
                    bookmark.label()
                ));
            }
        }
    }

    /// Remove the active document's bookmark `index`.
    fn remove_bookmark(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            self.bookmarks.remove(&tab.path, index);
        }
    }

    fn print_active_tab(&mut self) {
        if !self.can_export() {
            return;
        }
        let Some(input) = self.active_export_input() else {
            return;
        };
        self.start_export(ExportKind::Print, move || {
            let page = print_pdf::write_print_page(&input)?;
            let platform = desktop_launch::DesktopPlatform::current();
            desktop_launch::launch(vec![desktop_launch::default_app_launch(&page, platform)])
                .map_err(|error| {
                    format!("Unable to open the page to print in a browser: {error}")
                })?;
            Ok(page)
        });
    }

    fn open_folder(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.error_message = Some(format!("Folder is unavailable: {}", path.display()));
            return;
        }
        push_recent_folder(&mut self.recent_folders, &path);
        self.file_explorer.set_root(path);
        self.show_explorer = true;
        if self.watch_enabled {
            self.start_watching();
        }
    }

    fn close_folder(&mut self) {
        self.file_explorer.close_root();
        // Keep the watcher even with no tab open: a file opened next is then
        // watched directly, not through the failed-watcher recovery path.
        self.reconcile_explorer_watches();
    }

    fn open_in_new_tab(&mut self, path: PathBuf) {
        self.open_in_new_tab_with_fragment(path, None);
    }

    /// Read the web document `request` names in the background (devlog
    /// 212); it opens in its tab when it arrives (`poll_url_fetches`).
    fn start_url_fetch(&mut self, request: url_fetch::FetchRequest, ctx: &egui::Context) {
        let url = request.url.clone();
        if let Err(error) = self.url_fetches.start(request, ctx) {
            self.error_message = Some(format!("Unable to open {url}: {error}"));
        }
    }

    /// Carry out the link clicks of a frame that read a web document or
    /// jump within one (devlog 217; `redirect_link_opens`,
    /// `web_document_click`), clicked in the document with id `document`.
    fn follow_web_links(
        &mut self,
        actions: Vec<url_fetch::WebLinkAction>,
        document: egui::Id,
        ctx: &egui::Context,
    ) {
        use url_fetch::{FetchRequest, FetchTarget, WebLinkAction};
        for action in actions {
            match action {
                WebLinkAction::Fetch {
                    url,
                    new_tab,
                    fragment,
                } => {
                    let target = if new_tab {
                        FetchTarget::NewTab
                    } else {
                        FetchTarget::Tab(document)
                    };
                    let request = FetchRequest {
                        url,
                        fragment,
                        target,
                    };
                    self.start_url_fetch(request, ctx);
                }
                WebLinkAction::InDocument(Some(fragment)) => {
                    let tab = self
                        .tabs
                        .get_mut(self.active_tab)
                        .filter(|tab| tab.id == document);
                    if let Some(tab) = tab {
                        let here = tab.here();
                        if apply_fragment_navigation(tab, &fragment) {
                            tab.push_history_step(here);
                        }
                    }
                }
                WebLinkAction::InDocument(None) => {}
                WebLinkAction::Browser(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            }
        }
    }

    /// Open the web documents read since the last frame, and report those
    /// that could not be: the tab clicked in keeps its document then.
    fn poll_url_fetches(&mut self, ctx: &egui::Context) {
        for done in self.url_fetches.poll() {
            let markdown = match done.result {
                Ok(markdown) => markdown,
                Err(error) => {
                    self.error_message = Some(format!("Unable to open {}: {error}", done.url));
                    continue;
                }
            };
            let fragment = done.fragment.as_deref();
            match landing_tab(&self.tabs, self.active_tab, done.target) {
                Some(index) => self.open_url_in_tab(index, &done.url, markdown, fragment),
                None => self.open_url_tab(&done.url, markdown, fragment),
            }
        }
        if self.url_fetches.is_busy() {
            // The deadline is checked here, even without a repaint from the
            // worker.
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    /// Show the Markdown read from `url` in the tab at `index`, in place of
    /// the web document it shows (devlog 217), as a step Back returns from.
    /// A `fragment` lands on its heading. The tab stays in the background
    /// if the reader went to another one meanwhile.
    fn open_url_in_tab(
        &mut self,
        index: usize,
        url: &str,
        markdown: String,
        fragment: Option<&str>,
    ) {
        let tab = &mut self.tabs[index];
        tab.open_web_document(url, markdown, &stdin_base_dir());
        if let Some(fragment) = fragment {
            apply_fragment_navigation(tab, fragment);
        }
        self.title_dirty = true;
        self.refresh_open_tab_paths();
    }

    /// Show the Markdown read from `url` in a tab: the tab already showing
    /// that address takes the new text (opening it again reads it again),
    /// else a new tab. A `fragment` lands on its heading.
    fn open_url_tab(&mut self, url: &str, markdown: String, fragment: Option<&str>) {
        let index = if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.source_url() == Some(url))
        {
            let tab = &mut self.tabs[index];
            let path = tab.path.clone();
            tab.keep_virtual_doc(VirtualDocument {
                path: path.clone(),
                markdown,
                url: Some(url.to_owned()),
            });
            if let Err(error) = tab.load_file(&path) {
                self.error_message = Some(format!("Unable to open {url}: {error}"));
                return;
            }
            index
        } else {
            self.tabs
                .push(Tab::from_url(url, &markdown, &stdin_base_dir()));
            self.tabs.len() - 1
        };
        if let Some(fragment) = fragment {
            apply_fragment_navigation(&mut self.tabs[index], fragment);
        }
        self.active_tab = index;
        self.title_dirty = true;
        self.refresh_open_tab_paths();
    }

    /// Open a document in its own tab, optionally landing on the heading a
    /// `#fragment` names. An already-open document is focused *and* scrolled
    /// to the fragment — the tab-switch must not silently drop the anchor.
    fn open_in_new_tab_with_fragment(&mut self, path: PathBuf, fragment: Option<String>) {
        let path = path.canonicalize().unwrap_or(path);
        // Check if already open
        if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
            self.active_tab = idx;
            self.title_dirty = true;
            if let Some(fragment) = &fragment {
                if let Some(tab) = self.tabs.get_mut(idx) {
                    let here = tab.here();
                    if apply_fragment_navigation(tab, fragment) {
                        tab.push_history_step(here);
                    }
                }
            }
            return;
        }

        // Add new tab
        let mut tab = match Tab::new(path.clone()) {
            Ok(tab) => tab,
            Err(error) => {
                self.error_message = Some(format!("Unable to open {}: {error}", path.display()));
                return;
            }
        };
        if let Some(fragment) = &fragment {
            apply_fragment_navigation(&mut tab, fragment);
        } else if let Some(place) = self.remembered_place(&tab.path) {
            tab.go_to_place(Some(place));
        }
        self.record_recent(&path);
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.title_dirty = true;
        self.refresh_open_tab_paths();

        // Update watcher if enabled
        if self.watch_enabled {
            self.update_watched_paths();
        }
    }

    fn navigate_active_tab_to(&mut self, path: &Path) {
        // A tab with unsaved edits keeps them: the document opens in a new
        // tab instead (devlog 214).
        if self.tabs.is_empty()
            || self
                .tabs
                .get(self.active_tab)
                .is_some_and(Tab::has_unsaved_edits)
        {
            self.open_in_new_tab(path.to_path_buf());
            return;
        }

        let changed = self
            .tabs
            .get_mut(self.active_tab)
            .is_some_and(|tab| tab.navigate_to_path(path).unwrap_or(false));
        if !changed {
            return;
        }

        let opened_path = self.tabs[self.active_tab].path.clone();
        if let Some(place) = self.remembered_place(&opened_path) {
            self.tabs[self.active_tab].go_to_place(Some(place));
        }
        self.record_recent(&opened_path);
        self.title_dirty = true;
        self.refresh_open_tab_paths();
        if self.watch_enabled {
            self.update_watched_paths();
        }
    }

    /// Jump the active tab to its next (or previous) change (devlog 169).
    fn jump_to_change(&mut self, forward: bool, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if tab.jump_to_change(forward) {
                ctx.request_repaint();
            }
        }
    }

    fn jump_to_adjacent_header(&mut self, forward: bool, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if tab.jump_to_adjacent_header(forward) {
                ctx.request_repaint();
            }
        }
    }

    /// Back or Forward in the active tab, asking first when the step would
    /// load another document over unsaved edits (devlog 214).
    fn navigate_active_history(&mut self, go_back: bool) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            self.request_unsaved_action(AfterPrompt::History {
                tab: tab.id,
                back: go_back,
            });
        }
    }

    fn navigate_active_history_now(&mut self, go_back: bool) {
        let result = self.tabs.get_mut(self.active_tab).map(|tab| {
            if go_back {
                tab.navigate_back()
            } else {
                tab.navigate_forward()
            }
        });
        match result {
            // The tab shows another file now: the Explorer's highlight, the
            // window title and the watched files follow it, as they do when a
            // tab opens or closes (devlog 154).
            Some(Ok(true)) => {
                self.title_dirty = true;
                self.refresh_open_tab_paths();
                if self.watch_enabled {
                    self.update_watched_paths();
                }
            }
            Some(Err(error)) => {
                self.error_message = Some(format!("Unable to navigate history: {error}"));
            }
            _ => {}
        }
    }

    /// Record a file in the recent list (most-recent first, deduped, capped).
    fn record_recent(&mut self, path: &Path) {
        push_recent(&mut self.recent_files, path, now_epoch_secs());
    }

    /// Note where the reader left a document (devlog 192), in its recent
    /// file entry, so opening it again goes back there.
    fn remember_place(&mut self, left: HistoryEntry) {
        remember_place(&mut self.recent_files, left);
    }

    /// Every tab's place, and the places tabs left since the last frame.
    fn remember_tab_places(&mut self, all: bool) {
        let mut left: Vec<HistoryEntry> = self
            .tabs
            .iter_mut()
            .filter_map(Tab::take_left_place)
            .collect();
        if all {
            left.extend(self.tabs.iter().filter(|tab| tab.has_file()).map(Tab::here));
        }
        for entry in left {
            self.remember_place(entry);
        }
    }

    /// Folds across documents and restarts (devlog 200): remember the folds
    /// of the documents tabs left, and give each newly loaded document the
    /// folds remembered for it before its first preview pass. Called before
    /// and after the document pass; it costs a flag check per tab when
    /// nothing was loaded.
    fn sync_tab_folds(&mut self) {
        sync_folds(&mut self.fold_memory, &mut self.tabs);
    }

    /// Where the reader last left `path`, from its recent file entry.
    fn remembered_place(&self, path: &Path) -> Option<ReadingPlace> {
        self.recent_files
            .iter()
            .find(|entry| entry.path == path)
            .and_then(|entry| entry.place)
    }

    /// Run `action` now when it loses no unsaved edits, else hold it behind
    /// the Save / Don't Save / Cancel question (devlog 214).
    fn request_unsaved_action(&mut self, action: AfterPrompt) {
        if unsaved_tabs_for(&self.tabs, action).is_empty() {
            self.perform_unsaved_action(action);
        } else {
            self.unsaved_prompt = Some(action);
            self.egui_ctx.request_repaint();
        }
    }

    /// Run `action`, whatever unsaved edits it loses: the reader answered,
    /// or there were none.
    fn perform_unsaved_action(&mut self, action: AfterPrompt) {
        let index_of = |tabs: &[Tab], id: egui::Id| tabs.iter().position(|tab| tab.id == id);
        match action {
            AfterPrompt::CloseTab(id) => {
                if let Some(index) = index_of(&self.tabs, id) {
                    self.close_tab_now(index);
                }
            }
            AfterPrompt::CloseOthers(id) => {
                if let Some(index) = index_of(&self.tabs, id) {
                    self.close_others_now(index);
                }
            }
            AfterPrompt::History { tab, back } => {
                // History acts on the active tab; the question is modal, so
                // it is still the one asked about.
                if index_of(&self.tabs, tab) == Some(self.active_tab) {
                    self.navigate_active_history_now(back);
                }
            }
            AfterPrompt::Quit => {
                self.quit_confirmed = true;
                self.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Ctrl+Q, File → Quit and the window's close button (devlog 214):
    /// quit, or ask first about unsaved edits.
    fn request_quit(&mut self) {
        self.request_unsaved_action(AfterPrompt::Quit);
    }

    /// The Save / Don't Save / Cancel question for a held action (devlog
    /// 214), as a modal over the window.
    fn render_unsaved_prompt(&mut self, ctx: &egui::Context) {
        let Some(action) = self.unsaved_prompt else {
            return;
        };
        let indices = unsaved_tabs_for(&self.tabs, action);
        if indices.is_empty() {
            // Saved meanwhile (Ctrl+S): nothing to lose any more.
            self.unsaved_prompt = None;
            self.perform_unsaved_action(action);
            return;
        }
        let names: Vec<String> = indices.iter().map(|&i| self.tabs[i].title()).collect();
        let question = unsaved_prompt_text(&names, action);
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("unsaved-prompt")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(egui::RichText::new(&question).strong());
            if names.len() > 1 {
                ui.add_space(4.0);
                for name in &names {
                    ui.label(format!("• {name}"));
                }
            }
            ui.add_space(6.0);
            ui.label("Your changes are lost if you don't save them.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let save = ui.button("Save");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Unsaved: Save", "button", &save, None);
                if save.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    choice = Some(PromptChoice::Save);
                }
                let discard = ui.button("Don't Save");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Unsaved: Don't Save", "button", &discard, None);
                if discard.clicked() {
                    choice = Some(PromptChoice::DontSave);
                }
                let cancel = ui.button("Cancel");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Unsaved: Cancel", "button", &cancel, None);
                if cancel.clicked() {
                    choice = Some(PromptChoice::Cancel);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(PromptChoice::Cancel);
        }
        match choice {
            None => {}
            Some(PromptChoice::Cancel) => self.unsaved_prompt = None,
            Some(PromptChoice::Save) => {
                self.unsaved_prompt = None;
                match save_unsaved_tabs(&mut self.tabs, &indices) {
                    Ok(()) => self.perform_unsaved_action(action),
                    Err(message) => self.error_message = Some(message),
                }
            }
            Some(PromptChoice::DontSave) => {
                self.unsaved_prompt = None;
                self.perform_unsaved_action(action);
            }
        }
    }

    /// Close tab `idx`, asking first when it has unsaved edits (devlog 214).
    fn close_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get(idx) {
            self.request_unsaved_action(AfterPrompt::CloseTab(tab.id));
        }
    }

    fn close_tab_now(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }

        let mut closed = self.tabs.remove(idx);
        if closed.has_file() {
            self.remember_place(closed.here());
        }
        remember_tab_folds(&mut self.fold_memory, &mut closed);
        self.title_dirty = true;
        self.refresh_open_tab_paths();

        // Adjust active tab index. Closing the last tab leaves `tabs` empty,
        // which renders the welcome page (active_tab kept in range / at 0).
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > idx {
            self.active_tab -= 1;
        }

        // Update watcher
        if self.watch_enabled {
            self.update_watched_paths();
        }
    }

    fn close_active_tab(&mut self) {
        self.close_tab(self.active_tab);
    }

    /// Ctrl+S: writes the edit buffer of the tab `id` when it is in Edit or
    /// Split mode with unsaved changes. The flash label in the edit toolbar
    /// reports the outcome; that toolbar is drawn before the document, so
    /// the next frame is asked for.
    fn save_tab_edits(&mut self, id: egui::Id, ctx: &egui::Context) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return;
        };
        if !tab.is_editing() || tab.content == tab.saved_content {
            return;
        }
        match tab.save_to_disk() {
            Ok(()) => {
                log::info!("Saved tab edits: {:?}", tab.path);
                tab.save_flash = Some((true, Instant::now()));
            }
            Err(error) => {
                log::error!("Failed to save {:?}: {error}", tab.path);
                self.error_message =
                    Some(format!("Unable to save {}: {error}", tab.path.display()));
                tab.save_flash = Some((false, Instant::now()));
            }
        }
        ctx.request_repaint();
    }

    fn next_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
            self.title_dirty = true;
        }
    }

    fn prev_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.active_tab = if self.active_tab == 0 {
                self.tabs.len() - 1
            } else {
                self.active_tab - 1
            };
            self.title_dirty = true;
        }
    }

    fn focus_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab = idx;
            self.title_dirty = true;
        }
    }

    fn get_open_tab_paths(&self) -> Vec<PathBuf> {
        self.tabs
            .iter()
            .filter(|t| t.has_file())
            .map(|t| t.path.clone())
            .collect()
    }

    /// Rebuild the cached open_tab_paths set (call after tab open/close/navigate)
    fn refresh_open_tab_paths(&mut self) {
        self.open_tab_paths.clear();
        for tab in &self.tabs {
            self.open_tab_paths.insert(tab.path.clone());
        }
    }

    /// Start watching because of a user action or configuration change.
    fn start_watching(&mut self) {
        self.watcher_retry_count = 0;
        self.start_watching_attempt();
    }

    /// Construct watchers without resetting the recovery-attempt counter.
    fn start_watching_attempt(&mut self) {
        self.stop_watching();

        let tab_paths = self.get_open_tab_paths();
        let explorer_root = self.file_explorer.root.clone();

        // Need something to watch
        if tab_paths.is_empty() && explorer_root.is_none() {
            return;
        }

        // Partition tab paths into local (inotify) and GVFS (poll)
        let (gvfs_paths, local_paths): (Vec<_>, Vec<_>) =
            tab_paths.iter().partition(|p| is_gvfs_path(p));
        let (explorer_dirs, watch_cut) = self.file_explorer.watch_directories();
        self.note_explorer_watch_cut(watch_cut);
        let has_local = !local_paths.is_empty() || !explorer_dirs.is_empty();
        let has_gvfs = !gvfs_paths.is_empty();

        // Both debouncers send to the same channel
        let (tx, debouncer_rx) = mpsc::channel();

        // Create inotify debouncer for local paths
        let inotify_debouncer = if has_local {
            match new_debouncer(Duration::from_millis(200), tx.clone()) {
                Ok(mut debouncer) => {
                    for path in &local_paths {
                        if let Err(e) = debouncer
                            .watcher()
                            .watch(path, notify::RecursiveMode::NonRecursive)
                        {
                            log::error!("Failed to watch file {:?}: {}", path, e);
                        } else {
                            self.watched_paths.insert((*path).clone());
                        }
                    }
                    for dir in &explorer_dirs {
                        if let Err(e) = debouncer
                            .watcher()
                            .watch(dir, notify::RecursiveMode::NonRecursive)
                        {
                            log::error!("Failed to watch explorer dir {:?}: {}", dir, e);
                        } else {
                            self.watched_explorer_dirs.insert(dir.clone());
                        }
                    }
                    Some(debouncer)
                }
                Err(e) => {
                    log::error!("Failed to create inotify watcher: {}", e);
                    None
                }
            }
        } else {
            None
        };

        // Create poll debouncer for GVFS/remote paths
        let poll_debouncer = if has_gvfs {
            let poll_config = notify_debouncer_mini::Config::default()
                .with_timeout(Duration::from_millis(200))
                .with_notify_config(
                    notify::Config::default().with_poll_interval(Duration::from_secs(2)),
                );
            match new_debouncer_opt::<_, PollWatcher>(poll_config, tx.clone()) {
                Ok(mut debouncer) => {
                    for path in &gvfs_paths {
                        if let Err(e) = debouncer
                            .watcher()
                            .watch(path, notify::RecursiveMode::NonRecursive)
                        {
                            log::error!("Failed to poll-watch file {:?}: {}", path, e);
                        } else {
                            self.watched_paths.insert((*path).clone());
                        }
                    }
                    // Skip recursive watching of GVFS explorer root — polling an
                    // entire remote directory tree every 2s causes lag from SFTP
                    // roundtrips (stat + read_dir for each entry). Users can refresh
                    // the explorer manually instead.
                    Some(debouncer)
                }
                Err(e) => {
                    log::error!("Failed to create poll watcher: {}", e);
                    None
                }
            }
        } else {
            None
        };

        // Build FileWatcher enum from whichever debouncers succeeded
        let file_watcher = match (inotify_debouncer, poll_debouncer) {
            (Some(i), Some(p)) => Some(FileWatcher::Dual {
                inotify: i,
                poll: p,
            }),
            (Some(d), None) => Some(FileWatcher::Inotify(d)),
            (None, Some(d)) => Some(FileWatcher::Poll(d)),
            (None, None) => None,
        };

        if let Some(fw) = file_watcher {
            let local_count = local_paths.len();
            let gvfs_count = gvfs_paths.len();
            log::info!(
                "Started watching {} local (inotify) + {} GVFS (poll) files, {} explorer dirs",
                local_count,
                gvfs_count,
                self.watched_explorer_dirs.len()
            );

            // Bridge thread: forward events and wake egui on demand
            let (bridge_tx, bridge_rx) = mpsc::channel();
            let ctx = self.egui_ctx.clone();
            let bridge = std::thread::Builder::new()
                .name("watcher-bridge".into())
                .spawn(move || {
                    while let Ok(event) = debouncer_rx.recv() {
                        let _ = bridge_tx.send(event);
                        ctx.request_repaint();
                    }
                });

            if let Err(error) = bridge {
                log::error!("Failed to spawn watcher bridge thread: {error}");
                self.error_message = Some(format!("Failed to start file watcher bridge: {error}"));
                return;
            }

            self.watcher = Some(fw);
            self.watcher_rx = Some(bridge_rx);
            self.watch_enabled = true;
        } else {
            log::error!("Failed to create any file watcher");
            self.error_message = Some("Failed to create file watcher".to_string());
        }
    }

    fn stop_watching(&mut self) {
        if self.watcher.is_some() {
            log::info!("Stopped watching files");
        }
        self.watcher = None;
        self.watcher_rx = None;
        self.watched_paths.clear();
        self.watched_explorer_dirs.clear();
    }

    fn update_watched_paths(&mut self) {
        if !self.watch_enabled {
            return;
        }

        let current_paths: HashSet<PathBuf> = self.get_open_tab_paths().into_iter().collect();

        if let Some(fw) = &mut self.watcher {
            // Check if we need a watcher type that doesn't currently exist
            let needs_poll = current_paths.iter().any(|p| is_gvfs_path(p));
            let needs_inotify = current_paths.iter().any(|p| !is_gvfs_path(p));
            let has_poll = fw.poll_watcher().is_some();
            let has_inotify = fw.inotify_watcher().is_some();

            if (needs_poll && !has_poll) || (needs_inotify && !has_inotify) {
                // Watcher configuration changed (e.g., first GVFS tab added), restart
                log::info!("Watcher type mismatch, restarting watchers");
                self.start_watching();
                return;
            }

            // Add new paths to the appropriate watcher
            for path in current_paths.difference(&self.watched_paths) {
                let watcher = if is_gvfs_path(path) {
                    fw.poll_watcher()
                } else {
                    fw.inotify_watcher()
                };
                if let Some(w) = watcher {
                    if let Err(e) = w.watch(path, notify::RecursiveMode::NonRecursive) {
                        log::error!("Failed to watch file {:?}: {}", path, e);
                    }
                }
            }

            // Remove old paths from the appropriate watcher
            for path in self.watched_paths.difference(&current_paths) {
                let watcher = if is_gvfs_path(path) {
                    fw.poll_watcher()
                } else {
                    fw.inotify_watcher()
                };
                if let Some(w) = watcher {
                    let _ = w.unwatch(path);
                }
            }
        }

        self.watched_paths = current_paths;
    }

    /// Log once when the explorer's watch set starts being cut to the budget,
    /// not on every reconcile while it stays cut.
    fn note_explorer_watch_cut(&mut self, cut: bool) {
        if cut && !self.explorer_watches_cut {
            log::warn!(
                "Explorer will auto-refresh only {} expanded directories. Use Refresh for the whole tree.",
                FileExplorer::BULK_EXPANSION_LIMIT
            );
        }
        self.explorer_watches_cut = cut;
    }

    /// Reconcile the non-recursive explorer-directory watches (root + expanded
    /// dirs) against the live watcher after the expanded set changes. Mirrors
    /// `update_watched_paths`'s incremental diff so expand/collapse doesn't tear
    /// down and rebuild the debouncer + bridge thread.
    fn reconcile_explorer_watches(&mut self) {
        if !self.watch_enabled {
            return;
        }

        let (dirs, watch_cut) = self.file_explorer.watch_directories();
        self.note_explorer_watch_cut(watch_cut);
        let desired: HashSet<_> = dirs.into_iter().collect();

        if let Some(fw) = &mut self.watcher {
            if let Some(w) = fw.inotify_watcher() {
                for path in self.watched_explorer_dirs.difference(&desired) {
                    let _ = w.unwatch(path);
                }
                for path in desired.difference(&self.watched_explorer_dirs) {
                    if let Err(e) = w.watch(path, notify::RecursiveMode::NonRecursive) {
                        log::error!("Failed to watch explorer dir {:?}: {}", path, e);
                    }
                }
            }
        }

        self.watched_explorer_dirs = desired;
    }

    fn check_file_changes(&mut self) -> Vec<PathBuf> {
        let Some(rx) = &self.watcher_rx else {
            // Attempt recovery if watching is enabled and there's something to watch
            // Check actual tabs and explorer root, not watched_paths (which may be empty after failure)
            // A stdin or web tab has no file: alone, it would only exhaust
            // the retries.
            let has_watchable =
                self.tabs.iter().any(|tab| !tab.is_virtual()) || self.file_explorer.root.is_some();
            if self.watch_enabled && has_watchable {
                if let Some(attempt) = next_watcher_retry(self.watcher_retry_count) {
                    self.watcher_retry_count = attempt;
                    log::info!("Attempting to recover file watcher (attempt {attempt})");
                    self.start_watching_attempt();
                    self.egui_ctx.request_repaint_after(Duration::from_secs(2));
                } else {
                    self.error_message = Some(format!(
                        "File watcher failed after {MAX_WATCHER_RETRIES} retries"
                    ));
                    self.watch_enabled = false;
                }
            }
            return Vec::new();
        };

        let mut changed_paths = Vec::new();

        while let Ok(result) = rx.try_recv() {
            match result {
                Ok(events) => {
                    self.watcher_retry_count = 0;
                    for event in events {
                        if event.kind == DebouncedEventKind::Any {
                            log::debug!("File change detected: {:?}", event.path);
                            changed_paths.push(event.path);
                        }
                    }
                }
                Err(e) => {
                    log::error!("File watcher error: {}", e);
                    self.watcher = None;
                    self.watcher_rx = None;

                    if let Some(attempt) = next_watcher_retry(self.watcher_retry_count) {
                        self.watcher_retry_count = attempt;
                        log::info!("Attempting watcher recovery (attempt {attempt})");
                        self.start_watching_attempt();
                        self.egui_ctx.request_repaint_after(Duration::from_secs(2));
                    } else {
                        self.error_message = Some(format!(
                            "File watcher failed after {} retries: {}",
                            MAX_WATCHER_RETRIES, e
                        ));
                        self.watch_enabled = false;
                    }
                    return Vec::new();
                }
            }
        }

        changed_paths
    }

    fn reload_changed_tabs(&mut self, changed_paths: Vec<PathBuf>) {
        let now = Instant::now();
        let mut refresh_directories = HashSet::new();

        for path in changed_paths {
            // A note added or removed under the root: the next wikilink not
            // found walks the folder again (devlog 149).
            self.file_explorer.watched_path_changed(&path);
            // Trigger flash effect for the changed file (use canonical path for consistent lookup)
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            self.flashing_paths.insert(canonical, now);

            // Also flash parent directories up to the explorer root
            if let Some(root) = &self.file_explorer.root {
                // Check if the changed path is within the explorer root
                if path.starts_with(root) {
                    if let Some(parent) = path.parent() {
                        refresh_directories.insert(parent.to_path_buf());
                    }
                }

                let mut current = path.parent();
                while let Some(parent) = current {
                    if parent.starts_with(root) || parent == root {
                        self.flashing_paths.insert(
                            parent
                                .canonicalize()
                                .unwrap_or_else(|_| parent.to_path_buf()),
                            now,
                        );
                    }
                    if parent == root {
                        break;
                    }
                    current = parent.parent();
                }
            }

            if let Some(error) =
                reload_tabs_showing(&mut self.tabs, self.active_tab, &mut self.search, &path)
            {
                self.error_message = Some(error);
            }
        }

        // Refresh only affected parents instead of rebuilding the entire tree.
        for directory in refresh_directories {
            log::debug!("Refreshing explorer directory: {:?}", directory);
            self.file_explorer.refresh_directory(&directory);
        }
    }

    /// Outcome of rendering the find bar (consumed after panel renders, before global input handler runs)
    fn render_search_bar(&mut self, ui: &mut egui::Ui) -> SearchBarOutcome {
        let mut outcome = SearchBarOutcome::default();
        if !self.search.is_open {
            return outcome;
        }

        let input_id = egui::Id::unique("search_input");
        let total_matches = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.search_matches.len())
            .unwrap_or(0);
        let active_idx = self.search.active_match_index;

        egui::Panel::top("search_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut text_edit = egui::TextEdit::singleline(&mut self.search.query)
                    .id(input_id)
                    .hint_text("Find in document")
                    .desired_width(280.0);
                if self.search.pattern_error.is_some() {
                    text_edit = text_edit.text_color(ui.visuals().error_fg_color);
                }
                let response = ui.add(text_edit);

                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Search: Input", "textbox", &response, None);

                if self.search.focus_requested {
                    response.request_focus();
                    self.search.focus_requested = false;
                }

                ui.add_space(8.0);

                // Match case, whole word, regex (devlog 187).
                for (on, label, hover, name) in [
                    (
                        &mut self.search.case_sensitive,
                        "Aa",
                        "Match case (Alt+C)",
                        "Search: Match Case",
                    ),
                    (
                        &mut self.search.whole_word,
                        "ab",
                        "Whole word (Alt+W)",
                        "Search: Whole Word",
                    ),
                    (
                        &mut self.search.regex,
                        ".*",
                        "Regular expression (Alt+R)",
                        "Search: Regex",
                    ),
                ] {
                    let toggle = ui
                        .selectable_label(*on, egui::RichText::new(label).monospace())
                        .on_hover_text(hover);
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        name,
                        "checkbox",
                        &toggle,
                        Some(if *on { "checked" } else { "unchecked" }),
                    );
                    #[cfg(not(feature = "mcp"))]
                    let _ = name;
                    if toggle.clicked() {
                        *on = !*on;
                    }
                }

                ui.add_space(8.0);

                let label_text = if self.search.query.is_empty() {
                    String::new()
                } else if self.search.pattern_error.is_some() {
                    "Invalid pattern".to_string()
                } else if total_matches == 0 {
                    "0 matches".to_string()
                } else {
                    format!("{} / {}", active_idx + 1, total_matches)
                };
                let label_color = if self.search.pattern_error.is_some() {
                    ui.visuals().error_fg_color
                } else {
                    ui.style().visuals.weak_text_color()
                };
                let mut label_response =
                    ui.label(egui::RichText::new(&label_text).color(label_color).small());
                if let Some(error) = &self.search.pattern_error {
                    label_response = label_response.on_hover_text(error);
                }

                #[cfg(feature = "mcp")]
                self.mcp_bridge.register_widget(
                    "Search: Match Count",
                    "label",
                    &label_response,
                    Some(&label_text),
                );
                #[cfg(not(feature = "mcp"))]
                let _ = label_response;

                ui.add_space(4.0);
                let prev_btn = ui
                    .add_enabled(total_matches > 0, egui::Button::new("↑").small())
                    .on_hover_text("Previous match (Shift+Enter / ↑)");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Search: Previous", "button", &prev_btn, None);
                if prev_btn.clicked() {
                    outcome.prev_clicked = true;
                }

                let next_btn = ui
                    .add_enabled(total_matches > 0, egui::Button::new("↓").small())
                    .on_hover_text("Next match (Enter / ↓)");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Search: Next", "button", &next_btn, None);
                if next_btn.clicked() {
                    outcome.next_clicked = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close_btn = ui.small_button("✕").on_hover_text("Close (Esc)");
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge
                        .register_widget("Search: Close", "button", &close_btn, None);
                    if close_btn.clicked() {
                        outcome.close_requested = true;
                    }
                });
            });
        });

        outcome
    }

    /// Move the active match index forward (dir > 0) or backward (dir < 0), wrapping
    /// around, and request a scroll-to-line via `pending_scroll_offset`.
    fn jump_match(&mut self, dir: i32) {
        let n = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.search_matches.len())
            .unwrap_or(0);
        if n == 0 {
            return;
        }
        let new_idx = if dir >= 0 {
            (self.search.active_match_index + 1) % n
        } else if self.search.active_match_index == 0 {
            n - 1
        } else {
            self.search.active_match_index - 1
        };
        self.search.active_match_index = new_idx;
        self.scroll_to_active_match();
    }

    /// Bring the current `active_match_index` into view. No-op when there's no
    /// active tab or no matches. Used both by `jump_match` (cycling) and by
    /// `maybe_rebuild_search` (so typing a fresh query or switching tabs lands
    /// the view on the first match instead of leaving the view at wherever the
    /// user previously scrolled). The scroll itself happens after rendering
    /// (`resolve_search_jump`).
    fn scroll_to_active_match(&mut self) {
        let idx = self.search.active_match_index;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.start_search_jump(idx);
        }
    }

    /// Rebuild the active tab's search matches if the query or active tab has changed.
    /// Cheap (no-op) when nothing changed.
    fn maybe_rebuild_search(&mut self) {
        if !self.search.is_open {
            return;
        }
        let tab_idx = self.active_tab;
        let options = self.search.options();
        let needs_rebuild = self.search.query != self.search.last_query
            || self.search.last_tab != Some(tab_idx)
            || self.search.last_options != options;
        if !needs_rebuild {
            return;
        }
        let q = self.search.query.clone();
        if let Some(tab) = self.tabs.get_mut(tab_idx) {
            tab.rebuild_search(&q, options);
        }
        self.search.pattern_error = search_regex(&q, options).and_then(Result::err);
        self.search.last_query = q;
        self.search.last_options = options;
        self.search.last_tab = Some(tab_idx);
        // Always start at the first match after any rebuild — query change, tab
        // change, or watcher reload. Match indices are not semantically comparable
        // across rebuilds; preserving a numeric index across docs is coincidental
        // (matches Firefox / Chrome / VS Code behavior).
        self.search.active_match_index = 0;
        // Scroll to the new first match so the user sees the active highlight
        // immediately rather than wherever they were previously scrolled. Without
        // this, the visible match (somewhere else on screen) gets the regular
        // highlight color, leaving the user with the impression that the active
        // highlight is "stuck on the previous result".
        self.scroll_to_active_match();
    }

    /// Close the find bar and clear highlight state on every tab.
    fn close_search(&mut self) {
        self.search.is_open = false;
        self.search.query.clear();
        self.search.last_query.clear();
        self.search.last_tab = None;
        self.search.focus_requested = false;
        self.search.active_match_index = 0;
        for tab in self.tabs.iter_mut() {
            tab.search_matches.clear();
            tab.cache.clear_search_ranges();
        }
    }

    /// Open `path` in a text editor (devlog 180): on a thread, since finding
    /// the system's editor starts `xdg-mime` and a launcher is waited for.
    /// View → Code Theme (devlog 197): a submenu per mode listing the
    /// bundled themes, then the themes folder's, and the folder itself.
    fn render_code_theme_menu(&mut self, ui: &mut egui::Ui) {
        for dark in [true, false] {
            let label = if dark { "Dark Mode" } else { "Light Mode" };
            ui.menu_button(label, |ui| {
                let bundled = self.code_themes.bundled().to_vec();
                let custom = self.code_themes.custom_names().to_vec();
                if bundled.is_empty() {
                    ui.label(
                        egui::RichText::new("Reading themes…")
                            .text_style(egui::TextStyle::Button)
                            .weak(),
                    );
                }
                let mut chosen = None;
                for (index, name) in bundled.iter().chain(custom.iter()).enumerate() {
                    if index == bundled.len() && !custom.is_empty() {
                        ui.separator();
                    }
                    let current = if dark {
                        &self.code_themes.dark
                    } else {
                        &self.code_themes.light
                    };
                    let text = if name == current {
                        format!("✓ {name}")
                    } else {
                        name.clone()
                    };
                    let btn = ui.add(egui::Button::new(text));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        &format!("Menu: Code Theme {label} → {name}"),
                        "button",
                        &btn,
                        Some(if name == current { "on" } else { "off" }),
                    );
                    if btn.clicked() {
                        chosen = Some(name.clone());
                    }
                }
                if let Some(name) = chosen {
                    if dark {
                        self.code_themes.dark = name;
                    } else {
                        self.code_themes.light = name;
                    }
                    ui.close();
                }
            });
        }
        ui.separator();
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
            .add(egui::Button::new("Open Themes Folder"))
            .on_hover_text("Put .tmTheme files here; they show up the next time this menu opens");
        #[cfg(feature = "mcp")]
        self.mcp_bridge
            .register_widget("Menu: Open Themes Folder", "button", &folder_btn, None);
        if folder_btn.clicked() {
            ui.close();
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

    fn open_in_editor(&self, path: PathBuf, ctx: &egui::Context) {
        self.launch_in_background(path, ctx, "in an editor", |path| {
            let platform = desktop_launch::DesktopPlatform::current();
            let env = desktop_launch::EditorEnv::from_system(platform);
            desktop_launch::editor_launches(path, &env, platform)
        });
    }

    /// Show `path` in the file manager (devlog 180).
    fn reveal_in_folder(&self, path: PathBuf, ctx: &egui::Context) {
        self.launch_in_background(path, ctx, "in the file manager", |path| {
            vec![desktop_launch::reveal_launch(
                path,
                desktop_launch::DesktopPlatform::current(),
            )]
        });
    }

    /// Open the file a source link points at (devlog 186): a folder, an
    /// image or another binary with its default program, anything else in a
    /// text editor at `line` when the editor takes one. Whether the file
    /// reads as text is checked on the launch thread.
    fn open_source_file(&self, path: PathBuf, line: Option<u32>, ctx: &egui::Context) {
        let binary = path.is_dir() || desktop_launch::has_binary_extension(&path);
        let what = if binary {
            "with its default program"
        } else {
            "in an editor"
        };
        self.launch_in_background(path, ctx, what, move |path| {
            let platform = desktop_launch::DesktopPlatform::current();
            if binary || !desktop_launch::looks_like_text(path) {
                return vec![desktop_launch::default_app_launch(path, platform)];
            }
            let env = desktop_launch::EditorEnv::from_system(platform);
            desktop_launch::editor_launches_at(path, line, &env, platform)
        });
    }

    fn launch_in_background(
        &self,
        path: PathBuf,
        ctx: &egui::Context,
        what: &'static str,
        launches: impl FnOnce(&Path) -> Vec<desktop_launch::Launch> + Send + 'static,
    ) {
        let errors = self.launch_errors.0.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("desktop-launch".into())
            .spawn(move || {
                if let Err(error) = desktop_launch::launch(launches(&path)) {
                    let name = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    );
                    let _ = errors.send(format!("Unable to open {name} {what}: {error}"));
                    ctx.request_repaint();
                }
            });
        if let Err(error) = spawned {
            let _ = self
                .launch_errors
                .0
                .send(format!("Unable to open a program: {error}"));
        }
    }

    /// The active tab's file, for File → Open in Editor: none for standard
    /// input or a file that is gone.
    fn active_file(&self) -> Option<PathBuf> {
        self.tabs
            .get(self.active_tab)
            .filter(|tab| tab.has_file())
            .map(|tab| tab.path.clone())
    }

    /// Render the custom tab bar
    fn render_tab_bar(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let mut tab_to_close: Option<usize> = None;
        let mut new_active: Option<usize> = None;
        let mut close_others: Option<usize> = None;
        // Open in Editor or Reveal in Folder from a tab's menu (devlog 180).
        let mut path_action: Option<(TabPathAction, PathBuf)> = None;

        // Collect tab info first to avoid borrow issues
        let tab_info: Vec<(String, bool, bool)> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| {
                (
                    tab.title(),
                    idx == self.active_tab,
                    tab.has_unseen_changes(),
                )
            })
            .collect();
        // Two tabs with one file name tell their folder (devlog 175).
        let labels = tab_labels(
            &self
                .tabs
                .iter()
                .map(|tab| {
                    (
                        tab.title(),
                        (!tab.is_virtual()).then_some(tab.path.as_path()),
                    )
                })
                .collect::<Vec<_>>(),
        );
        let paths: Vec<String> = self.tabs.iter().map(Tab::location).collect();
        // The file behind each tab; standard input and web documents have
        // none.
        let files: Vec<Option<PathBuf>> = self
            .tabs
            .iter()
            .map(|tab| (!tab.is_virtual()).then(|| tab.path.clone()))
            .collect();

        let tab_count = tab_info.len();
        let hovered_tab = self.hovered_tab;

        // Collect widget data for MCP registration (name, widget_type, rect, value)
        #[cfg(feature = "mcp")]
        let mut widget_data: Vec<(String, &'static str, egui::Rect, Option<String>)> = Vec::new();

        ui.horizontal(|ui| {
            // Scrollable tab area
            egui::ScrollArea::horizontal()
                .max_width(ui.available_width() - 30.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (idx, (title, is_active, changed)) in tab_info.iter().enumerate() {
                            let is_hovered = hovered_tab == Some(idx);

                            // Tab frame
                            let tab_response = ui.horizontal(|ui| {
                                // Tab button
                                let text = egui::RichText::new(&labels[idx]);
                                let text = if *is_active { text.strong() } else { text };

                                let mut response = ui.selectable_label(*is_active, text);
                                if labels[idx] != *title {
                                    response = response.on_hover_text(&paths[idx]);
                                }

                                // A reload changed it while another tab was
                                // shown (devlog 170).
                                if *changed {
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(6.0, response.rect.height()),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot.center(),
                                        3.0,
                                        change_dot_color(ui.visuals()),
                                    );
                                    response =
                                        response.on_hover_text("Changed since you last looked");
                                }

                                // Collect tab widget data for MCP
                                #[cfg(feature = "mcp")]
                                widget_data.push((
                                    format!("Tab: {}", title),
                                    "tab",
                                    response.rect,
                                    Some(if *is_active {
                                        "active".to_string()
                                    } else if *changed {
                                        "changed".to_string()
                                    } else {
                                        "".to_string()
                                    }),
                                ));

                                if response.clicked() {
                                    new_active = Some(idx);
                                }

                                // Middle-click to close
                                if response.middle_clicked() {
                                    tab_to_close = Some(idx);
                                }

                                // Close button (show on hover or active)
                                if *is_active || is_hovered {
                                    let close_btn = ui.small_button("×");

                                    // Collect close button widget data for MCP
                                    #[cfg(feature = "mcp")]
                                    widget_data.push((
                                        format!("Close Tab: {}", title),
                                        "button",
                                        close_btn.rect,
                                        None,
                                    ));

                                    if close_btn.clicked() {
                                        tab_to_close = Some(idx);
                                    }
                                }

                                // Context menu
                                response.context_menu(|ui| {
                                    if ui.button("Close").clicked() {
                                        tab_to_close = Some(idx);
                                        ui.close();
                                    }
                                    if tab_count > 1 && ui.button("Close Others").clicked() {
                                        close_others = Some(idx);
                                        ui.close();
                                    }
                                    // Only while the menu is open, so the
                                    // file is looked up then, not each frame.
                                    if let Some(path) =
                                        files[idx].as_ref().filter(|path| path.exists())
                                    {
                                        ui.separator();
                                        if ui.button("Copy Path").clicked() {
                                            ui.ctx().copy_text(path.display().to_string());
                                            ui.close();
                                        }
                                        if ui.button("Copy File URI").clicked() {
                                            ui.ctx().copy_text(desktop_launch::file_uri(path));
                                            ui.close();
                                        }
                                        ui.separator();
                                        if ui.button("Open in Editor").clicked() {
                                            path_action =
                                                Some((TabPathAction::OpenInEditor, path.clone()));
                                            ui.close();
                                        }
                                        if ui.button("Reveal in Folder").clicked() {
                                            path_action =
                                                Some((TabPathAction::RevealInFolder, path.clone()));
                                            ui.close();
                                        }
                                    }
                                });

                                response
                            });

                            // Track hover state
                            if tab_response.response.hovered() {
                                self.hovered_tab = Some(idx);
                            }

                            ui.separator();
                        }
                    });
                });

            // Placeholder hint when no document is open (the welcome page is showing)
            if tab_count == 0 {
                ui.add_space(4.0);
                ui.label(egui::RichText::new("No file open").weak());
                ui.add_space(4.0);
            }

            // Opening a file is what creates a new tab; there is no empty-tab state.
            let new_tab_btn = ui
                .button("+")
                .on_hover_text("Open File in New Tab... (Ctrl+T)");

            // Collect the open-file action for MCP.
            #[cfg(feature = "mcp")]
            widget_data.push((
                "Open File in New Tab".to_string(),
                "button",
                new_tab_btn.rect,
                None,
            ));

            if new_tab_btn.clicked() {
                self.open_file_dialog();
            }

            // Preview|Edit segmented toggle for the active tab, right-aligned
            // in the tab bar (DSH-better-sidebar editor-header placement).
            // Borderless on purpose: the tab bar strip already carries a
            // border, so only the filled active segment provides the frame.
            // Standard input and web documents are read-only, so they have
            // no toggle.
            if let Some(tab) = self
                .tabs
                .get_mut(self.active_tab)
                .filter(|tab| !tab.is_virtual())
            {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut switch_mode: Option<ViewMode> = None;
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(2))
                        .show(ui, |ui| {
                            ui.set_min_height(ui.text_style_height(&egui::TextStyle::Small));
                            ui.horizontal(|ui| {
                                // Added in Split, Edit, Preview order so the
                                // right-to-left layout renders
                                // [Preview|Edit|Split] (devlog 213).
                                for (label, mode) in [
                                    ("Split", ViewMode::Split),
                                    ("Edit", ViewMode::Edit),
                                    ("Preview", ViewMode::Preview),
                                ] {
                                    let active = tab.view_mode == mode;
                                    let text_color = if active {
                                        ui.visuals().text_color()
                                    } else {
                                        ui.visuals().weak_text_color()
                                    };
                                    let response = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(label).small().color(text_color),
                                        )
                                        .fill(if active {
                                            ui.visuals().widgets.inactive.weak_bg_fill
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        })
                                        .corner_radius(egui::CornerRadius::same(4)),
                                    );
                                    #[cfg(feature = "mcp")]
                                    widget_data.push((
                                        format!("View Mode: {label}"),
                                        "button",
                                        response.rect,
                                        Some(
                                            if active { "active" } else { "inactive" }.to_string(),
                                        ),
                                    ));
                                    if response.clicked() && !active {
                                        switch_mode = Some(mode);
                                    }
                                }
                            });
                        });
                    if let Some(mode) = switch_mode {
                        tab.set_view_mode(mode);
                    }
                    if tab.content != tab.saved_content {
                        ui.label(
                            egui::RichText::new("●")
                                .small()
                                .color(ui.visuals().warn_fg_color),
                        )
                        .on_hover_text("Unsaved changes — press Ctrl+S to save");
                    }
                    if let Some((ok, at)) = tab.save_flash {
                        if (at.elapsed().as_millis() as u64) < FLASH_DURATION_MS * 3 {
                            let (label, color) = if ok {
                                ("Saved ✓", egui::Color32::from_rgb(90, 200, 120))
                            } else {
                                ("Save failed", ui.visuals().error_fg_color)
                            };
                            ui.label(egui::RichText::new(label).small().color(color));
                        } else {
                            tab.save_flash = None;
                        }
                    }
                });
            }
        });

        // Register all collected widgets with MCP bridge
        #[cfg(feature = "mcp")]
        for (name, widget_type, rect, value) in widget_data {
            self.mcp_bridge
                .register_widget_rect(&name, widget_type, rect, value.as_deref());
        }

        // Apply new active tab
        if let Some(idx) = new_active {
            self.active_tab = idx;
            self.title_dirty = true;
        }

        match path_action {
            Some((TabPathAction::OpenInEditor, path)) => self.open_in_editor(path, ui.ctx()),
            Some((TabPathAction::RevealInFolder, path)) => self.reveal_in_folder(path, ui.ctx()),
            None => {}
        }

        // Handle close others, asking first about unsaved edits (devlog 214).
        if let Some(keep_idx) = close_others {
            if let Some(tab) = self.tabs.get(keep_idx) {
                self.request_unsaved_action(AfterPrompt::CloseOthers(tab.id));
            }
            return None;
        }

        tab_to_close
    }

    /// Close every tab but `keep_idx`.
    fn close_others_now(&mut self, keep_idx: usize) {
        if keep_idx < self.tabs.len() {
            let kept = self.tabs.remove(keep_idx);
            self.tabs.clear();
            self.tabs.push(kept);
            self.active_tab = 0;
            self.title_dirty = true;
            self.refresh_open_tab_paths();
            if self.watch_enabled {
                self.update_watched_paths();
            }
        }
    }

    /// Whether `render_outline` draws the outline this frame: it is on and
    /// the active document has headings.
    fn outline_shown(&self) -> bool {
        outline_panel_shown(
            self.show_outline,
            self.tabs
                .get(self.active_tab)
                .map(|tab| !tab.outline_headers.is_empty()),
            self.backlinks.has_rows(),
        )
    }

    /// The widest a sidebar is drawn this frame: `sidebar_cap` for the
    /// window's width and the sidebars drawn in it.
    fn current_sidebar_cap(&self, ctx: &egui::Context) -> f32 {
        let shown = usize::from(self.show_explorer) + usize::from(self.outline_shown());
        let split = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.view_mode == ViewMode::Split);
        sidebar_cap_for(ctx.content_rect().width(), shown, split)
    }

    /// Render the outline sidebar (right panel)
    /// Rendered at top level for proper layout space allocation
    fn render_outline(&mut self, ui: &mut egui::Ui) {
        // egui 0.37: panels are shown in the root `Ui`, not on the `Context`.
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;
        // Scanned whenever the outline is on, so a document without headings
        // finds the notes that would show it (devlog 207).
        if self.show_outline {
            self.refresh_backlinks(ctx);
        }
        if !self.outline_shown() {
            return;
        }
        let mut backlink_open = None;
        // Panel::id in egui 0.37: parent scope id combined with the salt.
        let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("outline"));
        let sizing = SidebarSizing::begin(
            ctx,
            panel_id,
            self.outline_width,
            self.current_sidebar_cap(ctx),
        );
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };

        // Handle outline header click (store index to access both title and line_number)
        let mut clicked_header_index: Option<usize> = None;
        // A row's context menu asked to copy its section (devlog 146).
        let mut copy_section_index: Option<usize> = None;
        // An outline row's "Copy Link to Heading" (false) or "Copy Link with
        // File" (true), devlog 188.
        let mut copy_link: Option<(usize, bool)> = None;
        let link_with_file = !tab.is_virtual();
        // The document's bookmarks (devlog 211): a row jumps, its menu
        // removes it (index, remove).
        let bookmark_labels: Vec<String> = if tab.is_virtual() {
            Vec::new()
        } else {
            self.bookmarks
                .get(&tab.path)
                .iter()
                .map(bookmarks::Bookmark::label)
                .collect()
        };
        let mut bookmark_action: Option<(usize, bool)> = None;

        // Collect widget data for MCP registration (name, widget_type, rect, value)
        #[cfg(feature = "mcp")]
        let mut widget_data: Vec<(String, &'static str, egui::Rect, Option<String>)> = Vec::new();

        let is_dragging = ctx.input(|i| i.pointer.any_down());

        let panel = sizing
            .size(egui::Panel::right("outline").resizable(true))
            .frame(
                egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(egui::Margin {
                    left: 8,
                    right: 0,
                    top: 8,
                    bottom: 0,
                }),
            )
            .show(ui, |ui| {
                // No headings: the panel holds "Linked from" alone, from the
                // top (devlog 207).
                if tab.outline_headers.is_empty() {
                    backlink_open = self.backlinks.show(ui);
                    return;
                }
                // "Linked from" (devlog 193): shown first, so it takes the
                // panel's bottom before the headings' list fills the rest.
                if self.backlinks.visible() {
                    egui::Panel::bottom("backlinks")
                        .resizable(false)
                        .exact_size(self.backlinks.panel_height() + 8.0)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 4)))
                        .show(ui, |ui| backlink_open = self.backlinks.show(ui));
                }
                // Bookmarks (devlog 211), above the headings.
                if !bookmark_labels.is_empty() {
                    egui::CollapsingHeader::new(format!("Bookmarks ({})", bookmark_labels.len()))
                        .id_salt("outline-bookmarks")
                        .default_open(true)
                        .show(ui, |ui| {
                            for (index, label) in bookmark_labels.iter().enumerate() {
                                let row = ui
                                    .selectable_label(false, label)
                                    .on_hover_text("Go to this line (right-click to remove)");
                                #[cfg(feature = "mcp")]
                                widget_data.push((
                                    format!("Outline: Bookmark: {label}"),
                                    "button",
                                    row.rect,
                                    None,
                                ));
                                if row.clicked() {
                                    bookmark_action = Some((index, false));
                                }
                                row.context_menu(|ui| {
                                    if ui.button("Remove Bookmark").clicked() {
                                        bookmark_action = Some((index, true));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    ui.separator();
                }
                // Expand/Collapse All buttons (only if there are nested headers)
                let has_nested = any_header_has_children(&tab.outline_headers);
                if has_nested {
                    // Wrapped: a capped outline can be narrower than the row,
                    // and a right panel's overflowing content shifts its rect
                    // into the document, which then covers it (devlog 148).
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(6.0);
                        let expand_btn = ui.small_button("Expand All");

                        // Collect Expand All button for MCP
                        #[cfg(feature = "mcp")]
                        widget_data.push((
                            "Outline: Expand All".to_string(),
                            "button",
                            expand_btn.rect,
                            None,
                        ));

                        if expand_btn.clicked() {
                            tab.collapsed_headers.clear();
                        }

                        let collapse_btn = ui.small_button("Collapse All");

                        // Collect Collapse All button for MCP
                        #[cfg(feature = "mcp")]
                        widget_data.push((
                            "Outline: Collapse All".to_string(),
                            "button",
                            collapse_btn.rect,
                            None,
                        ));

                        if collapse_btn.clicked() {
                            for i in 0..tab.outline_headers.len() {
                                if header_has_children(&tab.outline_headers, i) {
                                    tab.collapsed_headers.insert(i);
                                }
                            }
                        }
                    });
                    ui.separator();
                }
                // Pre-compute the visible header indices (skip those hidden
                // by collapsed ancestors). This lets us virtualize via
                // show_rows, paying O(visible-on-screen) instead of
                // O(total-headers) per frame. On a 100k-line doc with ~15k
                // headers this is the difference between visibly laggy and
                // smooth outline interactions.
                let visible_indices =
                    visible_header_indices(&tab.outline_headers, &tab.collapsed_headers);
                let show_fold_indicators = any_header_has_children(&tab.outline_headers);
                // Row height: fold indicator is 20px tall, fold-indicator-less
                // rows fall back to the standard interact_size which is
                // typically 18–20px anyway. A small fudge keeps neighboring
                // rows from clipping into each other.
                let row_height = ui.spacing().interact_size.y.max(20.0);
                // The row of the active heading, or of the collapsed ancestor
                // hiding it (devlog 145). Positions belong to the preview, so
                // Edit mode highlights nothing.
                let active_row = tab
                    .active_header
                    .filter(|_| tab.shows_preview())
                    .and_then(|index| outline_row_of(&visible_indices, index));
                let active_index = active_row.map(|row| visible_indices[row]);
                // Headings whose text the last reload changed (devlog 169),
                // by the row that shows them: a collapsed ancestor's when
                // they are hidden.
                let changed_rows: HashSet<usize> = tab
                    .changed_headers
                    .iter()
                    .enumerate()
                    .filter(|(_, changed)| **changed)
                    .filter_map(|(index, _)| outline_row_of(&visible_indices, index))
                    .map(|row| visible_indices[row])
                    .collect();
                let change_dot = change_dot_color(ui.visuals());
                // Scroll to it only when it changes, not every frame. The
                // offset goes in through the builder, which egui applies
                // before laying out the rows: a `scroll_to_rect` issued while
                // an earlier one still animates adds the step a second time.
                // Passing the stored offset back moves nothing.
                let revealed = active_index.map(|index| (tab.id, index));
                let outline_id = ui.make_persistent_id(egui::IdSalt::new("outline"));
                let mut outline_offset = egui::scroll_area::State::load(ui.ctx(), outline_id)
                    .map_or(0.0, |state| state.unclamped_offset().y);
                let step = row_height + ui.spacing().item_spacing.y;
                let view = ui.available_height();
                // Titles wider than the panel bring a horizontal scroll bar,
                // which covers the bottom of the view: reveal rows above it.
                let bar = &ui.spacing().scroll;
                let reveal_view = (view
                    - (bar.bar_inner_margin + bar.bar_width + bar.bar_outer_margin))
                    .max(step);
                // A fold toggle moves the highlight with it (to a collapsed
                // parent, or back to its child) but never scrolls the list.
                let toggled = std::mem::take(&mut self.outline_toggled);
                if let Some(row) =
                    active_row.filter(|_| !toggled && self.outline_revealed != revealed)
                {
                    if let Some(offset) = outline_reveal_offset(
                        row,
                        visible_indices.len(),
                        row_height,
                        step,
                        outline_offset,
                        reveal_view,
                    ) {
                        outline_offset = offset;
                    }
                }
                self.outline_revealed = revealed;
                // After a collapse, blank rows keep the content reaching the
                // bottom of the view, so egui has no reason to clamp the offset
                // and the rows stay where they were (devlog 145).
                let padding = match self.outline_hold {
                    Some(hold)
                        if hold.tab == tab.id && hold.content_version == tab.content_version =>
                    {
                        let rows = hold.rows.min(outline_hold_padding(
                            outline_offset,
                            view,
                            row_height,
                            step,
                            visible_indices.len(),
                        ));
                        self.outline_hold = (rows > 0).then_some(OutlineHold { rows, ..hold });
                        rows
                    }
                    _ => {
                        self.outline_hold = None;
                        0
                    }
                };
                let total_rows = visible_indices.len() + padding;
                // Set when a fold toggle is applied below: `Some(true)` for a
                // collapse.
                let mut toggle_applied: Option<bool> = None;

                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .id_salt("outline")
                    .vertical_scroll_offset(outline_offset)
                    .show_rows(ui, row_height, total_rows, |ui, row_range| {
                        let mut toggle_index: Option<usize> = None;
                        // The blank rows of a hold show no heading.
                        let shown = row_range.start.min(visible_indices.len())
                            ..row_range.end.min(visible_indices.len());
                        for &idx in &visible_indices[shown] {
                            let header = &tab.outline_headers[idx];

                            let has_children = header_has_children(&tab.outline_headers, idx);
                            let is_collapsed = tab.collapsed_headers.contains(&idx);

                            // Indent based on header level (h2 = 0, h3 = 1 indent, etc.)
                            let indent = (header.level.saturating_sub(2) as usize) * 12;

                            ui.horizontal(|ui| {
                                // Add base indent
                                if indent > 0 {
                                    ui.add_space(indent as f32);
                                }

                                // Fold indicator (fixed width area for alignment)
                                // Only allocate space if any header has children
                                if show_fold_indicators {
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(20.0, 20.0),
                                        egui::Sense::click(),
                                    );
                                    if has_children {
                                        let indicator = if is_collapsed { "+" } else { "-" };
                                        let text_color = if response.hovered() {
                                            ui.visuals().strong_text_color()
                                        } else {
                                            ui.visuals().text_color()
                                        };
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            indicator,
                                            egui::FontId::monospace(16.0),
                                            text_color,
                                        );

                                        // Collect fold indicator for MCP
                                        #[cfg(feature = "mcp")]
                                        widget_data.push((
                                            format!("Toggle: {}", header.title),
                                            "button",
                                            rect,
                                            Some(if is_collapsed {
                                                "collapsed".to_string()
                                            } else {
                                                "expanded".to_string()
                                            }),
                                        ));

                                        if !is_dragging && response.clicked() {
                                            toggle_index = Some(idx);
                                        }
                                    }
                                }

                                let response = ui.add(
                                    egui::Button::selectable(
                                        active_index == Some(idx),
                                        &header.title,
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                                let changed = changed_rows.contains(&idx);
                                if changed {
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, response.rect.height()),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(dot.center(), 3.0, change_dot);
                                }

                                // Collect header for MCP
                                #[cfg(feature = "mcp")]
                                widget_data.push((
                                    format!("Header: {}", header.title),
                                    "header",
                                    response.rect,
                                    Some(format!(
                                        "h{}{}{}",
                                        header.level,
                                        if active_index == Some(idx) {
                                            " active"
                                        } else {
                                            ""
                                        },
                                        if changed { " changed" } else { "" }
                                    )),
                                ));

                                if !is_dragging && response.clicked() {
                                    clicked_header_index = Some(idx);
                                }

                                response.context_menu(|ui| {
                                    let copy = ui.button("Copy Section as Markdown");
                                    #[cfg(feature = "mcp")]
                                    widget_data.push((
                                        "Outline: Copy Section as Markdown".to_string(),
                                        "button",
                                        copy.rect,
                                        None,
                                    ));
                                    if copy.clicked() {
                                        copy_section_index = Some(idx);
                                        ui.close();
                                    }
                                    let link = ui.button("Copy Link to Heading");
                                    #[cfg(feature = "mcp")]
                                    widget_data.push((
                                        "Outline: Copy Link to Heading".to_string(),
                                        "button",
                                        link.rect,
                                        None,
                                    ));
                                    if link.clicked() {
                                        copy_link = Some((idx, false));
                                        ui.close();
                                    }
                                    if link_with_file {
                                        let with_file = ui.button("Copy Link with File");
                                        #[cfg(feature = "mcp")]
                                        widget_data.push((
                                            "Outline: Copy Link with File".to_string(),
                                            "button",
                                            with_file.rect,
                                            None,
                                        ));
                                        if with_file.clicked() {
                                            copy_link = Some((idx, true));
                                            ui.close();
                                        }
                                    }
                                });
                            });
                        }
                        // Apply toggle after iteration to avoid borrow issues
                        if let Some(idx) = toggle_index {
                            if tab.collapsed_headers.contains(&idx) {
                                tab.collapsed_headers.remove(&idx);
                                toggle_applied = Some(false);
                            } else {
                                tab.collapsed_headers.insert(idx);
                                toggle_applied = Some(true);
                            }
                        }
                    });
                if let Some(collapsed) = toggle_applied {
                    self.outline_toggled = true;
                    if collapsed {
                        // The next frame works out how many blank rows it takes.
                        self.outline_hold = Some(OutlineHold {
                            tab: tab.id,
                            content_version: tab.content_version,
                            rows: usize::MAX,
                        });
                    }
                }
            });
        self.outline_width = sizing.chosen_after(self.outline_width, panel.response.rect.width());
        // Right panel: the draggable edge is its left border.
        paint_sidebar_resize_affordance(
            ctx,
            panel.response.rect.left(),
            panel.response.rect.y_range(),
            panel_id,
        );

        // Register all collected widgets with MCP bridge
        #[cfg(feature = "mcp")]
        for (name, widget_type, rect, value) in widget_data {
            self.mcp_bridge
                .register_widget_rect(&name, widget_type, rect, value.as_deref());
        }

        // Calculate scroll target if header was clicked
        if let Some(idx) = clicked_header_index {
            let here = tab.here();
            tab.jump_to_header(idx);
            tab.push_history_step(here);
        }

        if let Some((idx, with_file)) = copy_link {
            if let Some(link) = tab.heading_link(idx, with_file) {
                ctx.copy_text(link);
            }
        }

        if let Some(idx) = copy_section_index {
            match tab.section_source(idx) {
                Some(source) => ctx.copy_text(source.to_owned()),
                None => {
                    let title = tab
                        .outline_headers
                        .get(idx)
                        .map_or("", |h| h.title.as_str());
                    self.error_message = Some(format!(
                        "Unable to copy section \"{title}\": the edited text no longer has this heading"
                    ));
                }
            }
        }
        match bookmark_action {
            Some((index, false)) => {
                self.jump_to_bookmark(index);
                ui.ctx().request_repaint();
            }
            Some((index, true)) => self.remove_bookmark(index),
            None => {}
        }
        match backlink_open {
            Some(backlinks::BacklinkAction::Open(open)) => self.open_backlink(open),
            Some(backlinks::BacklinkAction::Link(path, link)) => {
                self.backlinks.link_mention(path, link);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
            }
            None => {}
        }
    }

    /// Take a finished backlinks scan and start the next one when the
    /// folder, its notes or the document changed (devlog 193). The folder's
    /// notes are walked first, as for Quick Open.
    fn refresh_backlinks(&mut self, ctx: &egui::Context) {
        let document = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| !tab.is_virtual())
            .map(|tab| (tab.path.clone(), tab.document_title.clone()));
        let key = self
            .file_explorer
            .root
            .clone()
            .zip(document)
            .map(|(root, (document, title))| backlinks::BacklinksKey {
                root,
                tree_version: self.file_explorer.tree_version,
                document,
                title,
            });
        if key.as_ref().is_some_and(|key| !self.backlinks.has(key)) {
            self.file_explorer.request_folder_notes();
        }
        if let Some(Err(error)) = self.backlinks.take_link_result() {
            self.error_message = Some(error);
        }
        if self.backlinks.linking() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let walking = self.file_explorer.pending_note_walk.is_some();
        let explorer = &self.file_explorer;
        if let Some(wait) = self
            .backlinks
            .update(key, walking, || explorer.note_paths())
        {
            ctx.request_repaint_after(wait);
        }
    }

    /// Open a backlink's note as an Explorer click does (a new tab with
    /// Ctrl) and bring the link to the reading line.
    fn open_backlink(&mut self, open: backlinks::BacklinkOpen) {
        if open.new_tab {
            self.open_in_new_tab(open.path.clone());
        } else {
            self.navigate_active_tab_to(&open.path);
        }
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if tab.path == open.path {
                tab.jump_to_source(open.offset);
            }
        }
    }

    /// Render the active tab's content
    /// Render the welcome / idle page shown when no document is open (issue #28).
    fn render_welcome(&mut self, ui: &mut egui::Ui) {
        let mut do_open_file = false;
        let mut do_open_folder = false;
        let mut open_path: Option<PathBuf> = None;
        let mut remove_recent = None;
        let mut clear_history = false;
        let mut toggle_show_all = false;
        let now = now_epoch_secs();

        // Snapshot the entries to display so we don't borrow self while acting on clicks.
        let shown = if self.welcome_show_all {
            RECENT_FILES_CAP
        } else {
            RECENT_SHOWN
        };
        let recents: Vec<(RecentEntry, bool)> = self
            .recent_files
            .iter()
            .take(shown)
            .map(|e| (e.clone(), e.path.exists()))
            .collect();
        let total_recent = self.recent_files.len();
        let show_all = self.welcome_show_all;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(64.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("Markdown").size(56.0).weak());
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("Open a file or folder")
                            .size(22.0)
                            .strong(),
                    );
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("No document is open.").weak());
                });
                ui.add_space(18.0);
                // Center the button row manually: a horizontal inside
                // vertical_centered expands to full width, defeating centering.
                ui.horizontal(|ui| {
                    let avail = ui.available_width();
                    ui.add_space(((avail - 230.0) / 2.0).max(0.0));
                    if ui
                        .button(egui::RichText::new("Open File…").size(15.0))
                        .clicked()
                    {
                        do_open_file = true;
                    }
                    ui.add_space(10.0);
                    if ui
                        .button(egui::RichText::new("Open Folder…").size(15.0))
                        .clicked()
                    {
                        do_open_folder = true;
                    }
                });

                if !recents.is_empty() {
                    ui.add_space(32.0);
                    // Center a fixed-width, left-aligned column for the recent list.
                    let avail = ui.available_width();
                    let col_w = (avail - 16.0).clamp(0.0, 560.0);
                    let margin = ((avail - col_w) / 2.0).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(margin);
                        ui.vertical(|ui| {
                            ui.set_width(col_w);
                            ui.horizontal_wrapped(|ui| {
                                ui.strong("Recent Files");
                                let clear = ui.small_button("Clear History");
                                #[cfg(feature = "mcp")]
                                self.mcp_bridge.register_widget(
                                    "Recent Files: Clear History",
                                    "button",
                                    &clear,
                                    None,
                                );
                                clear_history = clear.clicked();
                            });
                            ui.add_space(2.0);
                            ui.separator();
                            for (entry, exists) in &recents {
                                let name = entry
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| entry.path.to_string_lossy().to_string());
                                let dir = entry
                                    .path
                                    .parent()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let when = format_relative_time(entry.last_opened, now);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let remove_button = ui
                                            .small_button("✕")
                                            .on_hover_text("Remove from history");
                                        #[cfg(feature = "mcp")]
                                        self.mcp_bridge.register_widget(
                                            &format!("Remove Recent File: {name}"),
                                            "button",
                                            &remove_button,
                                            None,
                                        );
                                        if remove_button.clicked() {
                                            remove_recent = Some(entry.path.clone());
                                        }
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                // Keep long names out of the remove button's hit area.
                                                ui.set_clip_rect(
                                                    ui.clip_rect().intersect(ui.max_rect()),
                                                );
                                                let label =
                                                    egui::RichText::new(name.as_str()).size(14.0);
                                                let label =
                                                    if *exists { label } else { label.weak() };
                                                let resp = ui
                                                    .add_enabled(
                                                        *exists,
                                                        egui::Button::new(label)
                                                            .frame(false)
                                                            .truncate(),
                                                    )
                                                    .on_hover_text(entry.path.to_string_lossy())
                                                    .on_disabled_hover_text(format!(
                                                        "File not found: {}",
                                                        entry.path.display()
                                                    ));
                                                if resp.clicked() {
                                                    open_path = Some(entry.path.clone());
                                                }
                                                if ui.available_width() > 0.0 {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                "{dir}   ·   {when}"
                                                            ))
                                                            .weak()
                                                            .small(),
                                                        )
                                                        .truncate(),
                                                    );
                                                }
                                            },
                                        );
                                    },
                                );
                            }
                            if total_recent > RECENT_SHOWN {
                                ui.add_space(6.0);
                                let more = if show_all {
                                    "Show less"
                                } else {
                                    "Show more…"
                                };
                                if ui.link(more).clicked() {
                                    toggle_show_all = true;
                                }
                            }
                        });
                    });
                }
            });

        // Deferred actions (run after the borrow on self.recent_files is released).
        if clear_history {
            self.recent_files.clear();
            self.welcome_show_all = false;
        } else if let Some(path) = remove_recent {
            self.recent_files.retain(|entry| entry.path != path);
        }
        if do_open_file {
            self.open_file_dialog();
        }
        if do_open_folder {
            self.open_folder_dialog();
        }
        if let Some(p) = open_path {
            self.open_in_new_tab(p);
        }
        if toggle_show_all {
            self.welcome_show_all = !self.welcome_show_all;
        }
    }

    /// Render the active tab's content. Returns a path and optional
    /// `#fragment` when the renderer hook requests it be opened in a new tab.
    fn render_tab_content(
        &mut self,
        ui: &mut egui::Ui,
        ctrl_held: bool,
    ) -> Option<(PathBuf, Option<String>)> {
        let mut open_in_new_tab: Option<(PathBuf, Option<String>)> = None;
        let mut navigation_error = None;

        // Snapshot search state before taking a mutable borrow on the active tab
        let search_is_open = self.search.is_open;
        let remote_images = self.remote_images;
        let mut always_load_remote = false;
        let active_idx = self.search.active_match_index;

        // No document open → render the welcome / idle page instead.
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            self.render_welcome(ui);
            return None;
        };

        // The preview of the linked note under the pointer, if read (devlog
        // 194): the renderer shows it after egui's tooltip delay.
        tab.cache.set_link_preview(self.link_preview.shown());

        // Split mode (devlog 213): the outline, link hooks and word count
        // follow the edited text, parsed again at most every 0.3 s, and
        // so do the find bar's matches.
        let mut active_idx = active_idx;
        match tab.refresh_split_parse(ui.input(|i| i.time)) {
            Ok(true) if search_is_open => {
                tab.rebuild_search(&self.search.query, self.search.options());
                active_idx = active_idx.min(tab.search_matches.len().saturating_sub(1));
                self.search.active_match_index = active_idx;
            }
            Ok(_) => {}
            Err(wait) => ui
                .ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait)),
        }

        // Push current search match ranges into the cache so the renderer can paint highlights
        if search_is_open && !tab.search_matches.is_empty() {
            let ranges: Vec<_> = tab
                .search_matches
                .iter()
                .map(|m| m.byte_start..m.byte_end)
                .collect();
            let active = tab
                .search_matches
                .get(active_idx)
                .map(|m| m.byte_start..m.byte_end);
            tab.cache.set_search_ranges(ranges);
            tab.cache.set_active_search_range(active);
        } else {
            tab.cache.clear_search_ranges();
        }

        // Ask mode: offer to load the remote images this document skipped
        // (#289). The count grows as more of the document is laid out.
        let blocked_remote = tab.cache.blocked_remote_image_count();
        if remote_images == RemoteImages::Ask && !tab.remote_images_allowed && blocked_remote > 0 {
            ui.horizontal(|ui| {
                let plural = if blocked_remote == 1 { "" } else { "s" };
                ui.label(
                    egui::RichText::new(format!(
                        "{blocked_remote} remote image{plural} not loaded."
                    ))
                    .weak(),
                );
                let load = ui
                    .small_button("Load images")
                    .on_hover_text("Load the remote images in this document");
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Remote Images: Load", "button", &load, None);
                if load.clicked() {
                    tab.remote_images_allowed = true;
                }
                let always = ui
                    .small_button("Always load")
                    .on_hover_text("View → Remote Images → Load automatically");
                #[cfg(feature = "mcp")]
                self.mcp_bridge.register_widget(
                    "Remote Images: Always Load",
                    "button",
                    &always,
                    None,
                );
                if always.clicked() {
                    always_load_remote = true;
                }
            });
        }
        let load_remote_images = remote_images.allows(tab.remote_images_allowed);

        // Content area (no inner CentralPanel needed - we're already in one)
        // Left margin for breathing room, right margin prevents scrollbar/resize-handle overlap jitter
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 8,
                right: CONTENT_RIGHT_RESIZE_GUTTER,
                ..Default::default()
            })
            .show(ui, |ui| {
                let content_rect = ui.available_rect_before_wrap();

                // The renderer owns the ScrollArea now (via show_scrollable),
                // so we configure scroll_source / pending offset / content
                // version through builder methods. The returned ScrollAreaOutput
                // exposes state.offset and inner_rect for the post-render
                // selection-preserving wheel hack below.
                // View mode: CommonMarkViewer
                // Edit mode: scrollable TextEdit for raw markdown
                // Split mode: both, the editor left (devlog 213)
                // (the Preview|Edit|Split toggle lives in the tab bar)

                let mut scroll_output: Option<egui::scroll_area::ScrollAreaOutput<()>> = None;
                let mode = tab.view_mode;
                let split = mode == ViewMode::Split;
                // Split mode's divider (devlog 216). Its response to this
                // frame's input (egui hit-tests against last frame's
                // widgets) moves it before the panes are laid out, as egui's
                // own panels do, so the panes follow the pointer without a
                // frame's lag.
                let divider_id = tab.id.with("split-divider");
                let divider_held = split
                    && split_divider_input(
                        ui.ctx().read_response(divider_id).as_ref(),
                        content_rect,
                        &mut self.split_ratio,
                    );
                let (editor_rect, preview_rect) = split_pane_rects(content_rect, self.split_ratio);
                if split {
                    // A pane whose width changed keeps its text.
                    tab.keep_split_places(editor_rect.width(), preview_rect.width());
                }
                // Split mode: the pane the reader points at or scrolls with
                // leads the scroll sync (devlog 213). Only input moves the
                // lead, so a pointer resting on a pane does not take it back
                // while the other pane is being moved; nor does a pointer
                // dragging the divider into a pane.
                if split && !divider_held {
                    let (pointer, active) = ui.ctx().input(|i| {
                        (
                            i.pointer.hover_pos(),
                            i.pointer.delta() != egui::Vec2::ZERO
                                || i.smooth_scroll_delta != egui::Vec2::ZERO
                                || i.pointer.any_pressed(),
                        )
                    });
                    if let Some(pane) = pointer
                        .filter(|_| active)
                        .and_then(|pos| split_pane_at(editor_rect, preview_rect, pos))
                    {
                        tab.split_sync.leader = pane;
                    }
                }
                // Whether the editor's top is the reader's: no placement
                // waits for a later frame.
                let mut editor_settled = true;

                if mode.is_editing() {
                    // Split mode lays the editor out in the left pane.
                    let mut pane = split.then(|| {
                        ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("split-editor")
                                .max_rect(editor_rect)
                                .layout(*ui.layout()),
                        )
                    });
                    let ui = match pane.as_mut() {
                        Some(pane) => pane,
                        None => &mut *ui,
                    };
                    let content_rect = if split { editor_rect } else { content_rect };
                    // Edit mode: scrollable TextEdit with the raw markdown.
                    // The TextEdit's own ScrollArea handles the wheel natively;
                    // scroll_output stays None so the view-mode hacks below skip.
                    let pending_edit = tab.pending_edit_scroll.take();
                    let mut edit_area =
                        egui::ScrollArea::vertical().id_salt(tab.id.with("edit-scroll"));
                    if let Some(offset) = tab.pending_edit_offset.take() {
                        edit_area = edit_area.vertical_scroll_offset(offset);
                    }
                    let edit_out = edit_area
                        .auto_shrink(false)
                        .max_width(content_rect.width())
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                let frame = egui::Frame::NONE
                                    .inner_margin(egui::Margin::symmetric(4_i8, 2_i8));
                                frame
                                    .show(ui, |ui| {
                                        egui::TextEdit::multiline(&mut tab.content)
                                            .id_salt(ui.scope_id().with("edit"))
                                            .desired_width(content_rect.width() - 8.0)
                                            .desired_rows(24)
                                            .frame(egui::Frame::NONE)
                                            .show(ui)
                                    })
                                    .inner
                            })
                            .inner
                        });
                    let editor = &edit_out.inner;
                    // Where the galley's top sits in the scrolled content.
                    let galley_top = editor.galley_pos.y - edit_out.inner_rect.top()
                        + edit_out.state.unclamped_offset().y;
                    if tab.editor_frame(
                        &editor.galley,
                        galley_top,
                        edit_out.state.unclamped_offset().y,
                    ) {
                        editor_settled = false;
                        ui.ctx().request_repaint();
                    }
                    let edit_response = &editor.response.response;
                    if edit_response.changed() {
                        tab.outline_stale = true;
                        tab.words_dirty = true;
                        if split {
                            tab.split_edited(ui.input(|i| i.time));
                        }
                    }
                    // Drag-selecting past the top or bottom edge scrolls the
                    // text (#258). egui's TextEdit only scrolls to its cursor
                    // when the selection changes, and a pointer held still
                    // below the area changes nothing, so the view never moved.
                    if edit_response.dragged() {
                        if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                            let area = edit_out.inner_rect;
                            let speed = edge_autoscroll_speed(pointer.y, area.top(), area.bottom());
                            if speed != 0.0 {
                                let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
                                let max_offset = (edit_out.content_size.y - area.height()).max(0.0);
                                let offset = (edit_out.state.unclamped_offset().y + speed * dt)
                                    .clamp(0.0, max_offset);
                                tab.pending_edit_offset = Some(offset);
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                    tab.edit_focus.keep_through_scrollbar_press(
                        ui,
                        edit_response.id,
                        edit_out.inner_rect,
                    );
                    // In Split mode these are the preview's.
                    if !split {
                        tab.scroll_offset = edit_out.state.unclamped_offset().y;
                        tab.last_viewport_height = edit_out.inner_rect.height();
                        tab.last_content_height = edit_out.content_size.y;
                    }
                    if let Some(ratio) = pending_edit {
                        tab.pending_edit_offset = Some(ratio * edit_out.content_size.y.max(1.0));
                        ui.ctx().request_repaint();
                    }
                    editor_settled &= tab.pending_edit_offset.is_none();
                }
                if mode.shows_preview() {
                    // Split mode lays the preview out in the right pane.
                    let mut pane = split.then(|| {
                        ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("split-preview")
                                .max_rect(preview_rect)
                                .layout(*ui.layout()),
                        )
                    });
                    let ui = match pane.as_mut() {
                        Some(pane) => pane,
                        None => &mut *ui,
                    };
                    let content_rect = if split { preview_rect } else { content_rect };
                    // A jump or scroll asked of the preview (an outline click,
                    // the find bar, F7, a key) makes it lead the sync.
                    if split && tab.preview_scroll_requested() {
                        tab.split_sync.leader = SplitPane::Preview;
                    }
                    // Heading and find-bar jumps never force a full layout:
                    // the renderer measures toward their target instead
                    // (devlogs 115, 130).
                    // A zoom step's anchor (devlog 191), once the new zoom is
                    // in effect: the pane's height is then the new one, and
                    // a fresh anchor carries the new layout signature.
                    tab.apply_zoom_anchor(ui.ctx().zoom_factor(), ui.available_height());
                    let (pending, measure_target) = tab.take_scroll_requests();
                    let default_width = content_default_width(self.full_width_content);
                    let content_width =
                        content_width_limit(self.full_width_content, content_rect.width());
                    // Line heights follow the emulated viewer (GitHub 1.5/1.45,
                    // VS Code preview 1.6/1.36); the font preset owns the metrics.
                    let (preset_line_height, preset_code_line_height) =
                        self.font_preset.line_heights();
                    // The chosen code colours (devlog 197), or the default
                    // while a custom theme is not read yet.
                    let (code_theme_dark, code_theme_light) =
                        self.code_themes.prepare(&mut tab.cache);
                    // In Split mode on a document slow to lay out, the text
                    // as of the last pause in typing (devlog 215).
                    let preview_text = tab.split_preview.as_deref().unwrap_or(&tab.content);
                    let pass_started = Instant::now();
                    scroll_output = Some(
                        with_folding(CommonMarkViewer::new(), &tab.path)
                            .default_implicit_uri_scheme(&tab.base_uri)
                            .max_image_width(Some(800))
                            .default_width(default_width)
                            // Full Width governs the complete document layout. With
                            // the reading cap active, tables reflow within it; their
                            // horizontal scroller still handles minimum-width or
                            // user-resized overflow (#110).
                            .table_max_width(Some(content_width))
                            .indentation_spaces(2)
                            .use_strong_font_family(true)
                            // Large documents: lay out the first screens in the
                            // first frame and measure the rest over the next
                            // frames, instead of all of it before the first
                            // paint (devlog 103).
                            .progressive_measure(true)
                            // Frontmatter is metadata, not prose: show it as a
                            // key/value table rather than a thematic break plus a
                            // paragraph of raw `key: value` lines (#117).
                            .render_frontmatter(true)
                            // `[[note]]` links between notes (devlog 149).
                            .wikilinks(true)
                            .math_scale(self.math_scale)
                            .load_remote_images(load_remote_images)
                            .code_line_numbers(self.code_line_numbers)
                            .inline_code_color(self.code_text_color)
                            .show_alt_text_on_hover(true)
                            .syntax_theme_dark(code_theme_dark)
                            .syntax_theme_light(code_theme_light)
                            .line_height(preset_line_height)
                            .code_line_height(preset_code_line_height)
                            .paragraph_spacing(2.0)
                            .heading_spacing_above(2.0)
                            .heading_spacing_below(0.75)
                            .content_version(tab.content_version)
                            .pending_scroll_offset(pending)
                            .measure_to_source(measure_target)
                            .scroll_anchor(tab.reload_anchor.as_ref().map(|held| held.anchor))
                            .scroll_source(egui::scroll_area::ScrollSource {
                                scroll_bar: true,
                                drag: egui::scroll_area::DragScroll::Never,
                                mouse_wheel: true,
                            })
                            .show_scrollable(tab.id, ui, &mut tab.cache, preview_text),
                    );
                    tab.preview_pass_timed(pass_started.elapsed().as_secs_f64());

                    if let Some(so) = scroll_output.as_ref() {
                        let body_line_height = ui.text_style_height(&egui::TextStyle::Body);
                        tab.record_preview_pass(so, body_line_height);
                        // The outline was drawn before this pass: show a
                        // new active heading on the next frame.
                        if tab.update_active_header(body_line_height) {
                            ui.ctx().request_repaint();
                        }
                    }
                }
                if split {
                    // The panes were laid out in children: take their room,
                    // and draw the divider between them. Its handle is the
                    // gap, on top of the panes (devlog 216).
                    ui.allocate_rect(content_rect, egui::Sense::hover());
                    let divider = ui.interact(
                        split_divider_rect(editor_rect, preview_rect),
                        divider_id,
                        egui::Sense::click_and_drag(),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Split: Divider",
                        "splitter",
                        &divider,
                        Some(&format!("{:.2}", self.split_ratio)),
                    );
                    let visuals = &ui.visuals().widgets;
                    let stroke = if divider.dragged() {
                        visuals.active.fg_stroke
                    } else if divider.hovered() {
                        visuals.hovered.fg_stroke
                    } else {
                        visuals.noninteractive.bg_stroke
                    };
                    if divider.hovered() || divider.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    ui.painter()
                        .vline(divider.rect.center().x, content_rect.y_range(), stroke);
                    if tab.sync_split_panes(editor_settled) {
                        ui.ctx().request_repaint();
                    }
                }

                // Pending find-bar jump: bring the match into view once its
                // position is recorded. Until then, measure toward it, or move
                // the view to its measured block so the viewport slice lays
                // it out (devlog 130). The jump is consumed by its last
                // scroll, so it never fights the wheel afterwards (#19).
                // Pending jump to a change (F7, devlog 169).
                if scroll_output.is_none() {
                    tab.pending_change_jump = None;
                } else if tab.settle_change_jump() {
                    ui.ctx().request_repaint();
                }
                if let Some(jump) = tab.pending_search_jump {
                    match scroll_output.as_ref() {
                        // Edit mode renders no document; drop the jump.
                        None => tab.pending_search_jump = None,
                        Some(so) => {
                            let current_scroll = so.state.unclamped_offset().y;
                            let viewport_height = tab.last_viewport_height;
                            let inset = search_target_inset(viewport_height);
                            match resolve_search_jump(
                                jump,
                                tab.cache.active_search_y(),
                                tab.cache.measured_source_end(tab.id),
                                tab.cache.measured_block_top(tab.id, jump.source_start),
                            ) {
                                SearchJumpStep::Reveal(actual_y) => {
                                    tab.pending_search_jump = None;
                                    // Scroll only when the match is outside the
                                    // view, with a small margin.
                                    let margin_outside = 20.0_f32;
                                    let needs_scroll = actual_y < current_scroll + margin_outside
                                        || actual_y
                                            > current_scroll + viewport_height - margin_outside;
                                    let want_scroll = (actual_y - inset).max(0.0);
                                    if needs_scroll
                                        && viewport_height > 0.0
                                        && (want_scroll - current_scroll).abs() > 2.0
                                    {
                                        tab.pending_scroll_offset = Some(want_scroll);
                                    }
                                }
                                SearchJumpStep::Wait => ui.ctx().request_repaint(),
                                SearchJumpStep::Locate(block_top) => {
                                    tab.pending_search_jump = Some(PendingSearchJump {
                                        located: true,
                                        ..jump
                                    });
                                    let want_scroll = (block_top - inset).max(0.0);
                                    if (want_scroll - current_scroll).abs() > 2.0 {
                                        tab.pending_scroll_offset = Some(want_scroll);
                                    }
                                    ui.ctx().request_repaint();
                                }
                                SearchJumpStep::Stop => tab.pending_search_jump = None,
                                SearchJumpStep::Estimate => {
                                    tab.pending_search_jump = None;
                                    if tab.last_content_height > 0.0 && tab.content_lines > 0 {
                                        let estimated_y = (jump.line_number as f32
                                            / tab.content_lines as f32)
                                            * tab.last_content_height;
                                        tab.pending_scroll_offset =
                                            Some((estimated_y - inset).max(0.0));
                                    }
                                }
                            }
                        }
                    }
                }

                // Pending heading jump (outline click, `#fragment`): scroll once
                // the heading's position is recorded, keep measuring toward it
                // until then, and fall back to the line-ratio estimate if the
                // document is measured past it without a position (devlog 115).
                if let Some(jump) = tab.pending_header_jump {
                    match scroll_output.as_ref() {
                        // Edit mode renders no document; drop the jump.
                        None => tab.pending_header_jump = None,
                        Some(so) => {
                            let position = tab
                                .cache
                                .get_header_position(&header_position_key(jump.source_start));
                            match resolve_header_jump(
                                position,
                                tab.cache.measured_source_end(tab.id),
                                jump.source_start,
                            ) {
                                HeaderJumpStep::ScrollTo(want_scroll) => {
                                    tab.pending_header_jump = None;
                                    let current_scroll = so.state.unclamped_offset().y;
                                    if (want_scroll - current_scroll).abs() > 2.0 {
                                        tab.pending_scroll_offset = Some(want_scroll);
                                    }
                                }
                                HeaderJumpStep::Wait => ui.ctx().request_repaint(),
                                HeaderJumpStep::Estimate => {
                                    tab.pending_header_jump = None;
                                    if tab.last_content_height > 0.0 && tab.content_lines > 0 {
                                        let estimated_y = (jump.line_number as f32
                                            / tab.content_lines as f32)
                                            * tab.last_content_height;
                                        tab.pending_scroll_offset =
                                            Some((estimated_y - 50.0).max(0.0));
                                    }
                                }
                            }
                        }
                    }
                }

                // Request repaint during smooth scrolling
                if ui.ctx().input(|i| i.smooth_scroll_delta.length_sq() > 0.0) {
                    ui.ctx().request_repaint();
                }
            });

        // A click on a remote-image placeholder loads this document's remote
        // images in Ask mode; Block keeps them blocked.
        if tab.cache.take_remote_images_request() && remote_images == RemoteImages::Ask {
            tab.remote_images_allowed = true;
            ui.ctx().request_repaint();
        }

        // Check for clicked links. Wikilinks are resolved first, which does
        // nothing unless the document or the Explorer's files changed. A
        // note not found in the Explorer's folder has the folder walked for
        // its notes, once (devlog 149).
        if tab.resolve_wikilinks(&self.file_explorer) && self.file_explorer.request_folder_notes() {
            ui.ctx().request_repaint();
        }
        let document_url = tab.source_url().map(str::to_owned);
        let mut source_file = None;
        // Clicks in a web document that read another one, or jump within
        // it (devlog 217).
        let mut web_links = Vec::new();
        if let Some(clicked_link) = tab.check_link_hooks() {
            // With unsaved edits (devlogs 213, 214) a link to another
            // document opens in a new tab, so this tab keeps the edits.
            let ctrl_held =
                ctrl_held || (leaves_document(&clicked_link) && tab.has_unsaved_edits());
            let web_wikilink = document_url
                .as_deref()
                .filter(|_| wikilink_target(&clicked_link).is_some());
            if let Some(document_url) = web_wikilink {
                web_links.extend(web_document_click(document_url, &clicked_link, ctrl_held));
            } else if wikilink_target(&clicked_link).is_some() {
                (open_in_new_tab, navigation_error) =
                    handle_wikilink_click(tab, &clicked_link, ctrl_held);
            } else if is_local_source_link(&clicked_link) {
                // A file the viewer does not show opens in another program
                // (devlog 186), with or without Ctrl.
                let document_dir = tab.path.parent().unwrap_or_else(|| Path::new("."));
                match source_link_target(&clicked_link, document_dir) {
                    Ok(target) => source_file = Some(target),
                    Err(error) => navigation_error = Some(error),
                }
            } else {
                (open_in_new_tab, navigation_error) =
                    handle_local_link_click(tab, &clicked_link, ctrl_held);
            }
        }
        // The hooked link under the pointer this frame: a new one is
        // resolved as a click would and its note read in the background.
        let hovered = tab.cache.take_hovered_link();
        let document = tab.path.clone();
        let document_id = tab.id;
        let tab_view: &Tab = tab;
        if let Some(after) = self.link_preview.update(
            hovered,
            &document,
            |destination| link_preview_target(tab_view, destination),
            |path| {
                (path == tab_view.path).then(|| link_preview::OpenText {
                    tab: tab_view.id,
                    version: tab_view.content_version,
                    text: tab_view.content.clone(),
                })
            },
        ) {
            ui.ctx().request_repaint_after(after);
        }
        if let Some((path, line)) = source_file {
            self.open_source_file(path, line, ui.ctx());
        }
        // Links the renderer handed to the browser this frame (devlogs 212,
        // 217): in a web document a web Markdown file is read into this tab
        // (Ctrl: a new one) and the rest get their absolute address; in any
        // document Ctrl+Click on a web Markdown file opens it here instead.
        web_links.extend(ui.ctx().output_mut(|output| {
            redirect_link_opens(&mut output.commands, document_url.as_deref(), ctrl_held)
        }));
        self.follow_web_links(web_links, document_id, ui.ctx());

        if let Some(error) = navigation_error {
            self.error_message = Some(error);
        }
        if always_load_remote {
            self.remote_images = RemoteImages::Load;
        }

        open_in_new_tab
    }

    /// Render the file explorer sidebar
    /// Returns actions for files to open or close
    fn render_empty_explorer(&mut self, ui: &mut egui::Ui) {
        ui.strong("No folder open");
        if ui.button("Open Folder…").clicked() {
            self.open_folder_dialog();
            return;
        }

        ui.separator();
        ui.strong("Recent Folders");
        if self.recent_folders.is_empty() {
            ui.label(egui::RichText::new("No recent folders yet.").weak());
            return;
        }

        let clear = ui.small_button("Clear History");
        #[cfg(feature = "mcp")]
        self.mcp_bridge
            .register_widget("Recent Folders: Clear History", "button", &clear, None);
        if clear.clicked() {
            self.recent_folders.clear();
            return;
        }

        // Which folders still exist, checked while the list is shown, as the
        // welcome page does for recent files.
        let folders: Vec<(PathBuf, bool)> = self
            .recent_folders
            .iter()
            .map(|path| (path.clone(), path.is_dir()))
            .collect();
        let mut open = None;
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("recent_folders")
            .show(ui, |ui| {
                for (index, (path, exists)) in folders.iter().enumerate() {
                    let full_path = path.to_string_lossy();
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_else(|| full_path.clone());
                    let row_size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                    ui.allocate_ui_with_layout(
                        row_size,
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            // Reserve the remove button's actual width before laying out the name.
                            let remove_button =
                                ui.small_button("✕").on_hover_text("Remove from history");
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                &format!("Remove Recent Folder: {name}"),
                                "button",
                                &remove_button,
                                None,
                            );
                            if remove_button.clicked() {
                                remove = Some(index);
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                                    let label = egui::RichText::new(name.as_ref());
                                    let label = if *exists { label } else { label.weak() };
                                    let folder_button = ui
                                        .add_enabled(*exists, egui::Button::new(label).truncate())
                                        .on_hover_text(full_path.as_ref())
                                        .on_disabled_hover_text(format!(
                                            "Folder not found: {full_path}"
                                        ));
                                    #[cfg(feature = "mcp")]
                                    self.mcp_bridge.register_widget(
                                        &format!("Recent Folder: {name}"),
                                        "button",
                                        &folder_button,
                                        (!*exists).then_some("missing"),
                                    );
                                    if folder_button.clicked() {
                                        open = Some(path.clone());
                                    }
                                },
                            );
                        },
                    );
                }
            });
        if let Some(index) = remove {
            self.recent_folders.remove(index);
        }
        if let Some(path) = open {
            self.open_folder(path);
        }
    }

    fn render_file_explorer(&mut self, ui: &mut egui::Ui) -> ExplorerAction {
        // egui 0.37: panels are shown in the root `Ui`, not on the `Context`.
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;
        let mut action = ExplorerAction::default();

        if !self.show_explorer {
            return action;
        }

        let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("file_explorer"));
        let sizing = SidebarSizing::begin(
            ctx,
            panel_id,
            self.explorer_width,
            self.current_sidebar_cap(ctx),
        );
        let panel = sizing
            .size(egui::Panel::left("file_explorer").resizable(true))
            .frame(
                egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(egui::Margin {
                    left: 8,
                    right: EXPLORER_RIGHT_RESIZE_GUTTER,
                    top: 8,
                    bottom: 8,
                }),
            )
            .show(ui, |ui| {
                // Header with folder name - OUTSIDE ScrollArea
                if let Some(root) = &self.file_explorer.root {
                    let folder_name = root
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| root.display().to_string());
                    ui.strong(&folder_name);
                } else {
                    self.render_empty_explorer(ui);
                    return;
                }

                // Expand/collapse/refresh buttons - OUTSIDE ScrollArea
                ui.horizontal(|ui| {
                    let expand_btn = ui
                        .add_enabled(
                            self.file_explorer.root.is_some()
                                && self.file_explorer.pending_scan.is_none(),
                            egui::Button::new("⊞").small(),
                        )
                        .on_hover_text("Expand all directories");
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Explorer: Expand All",
                        "button",
                        &expand_btn,
                        None,
                    );
                    if expand_btn.clicked() && !self.file_explorer.expand_all() {
                        self.error_message = Some("Unable to start expanding directories.".into());
                    }

                    let collapse_btn = ui
                        .small_button("⊟")
                        .on_hover_text("Collapse all directories");
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Explorer: Collapse All",
                        "button",
                        &collapse_btn,
                        None,
                    );
                    if collapse_btn.clicked() {
                        self.file_explorer.collapse_all();
                        self.reconcile_explorer_watches();
                    }

                    if ui.small_button("↻").on_hover_text("Refresh").clicked() {
                        self.file_explorer.refresh();
                    }
                });

                // Sort order dropdown, wrapped below its label when a capped
                // Explorer is narrower than the row (devlog 148).
                ui.horizontal_wrapped(|ui| {
                    ui.label("Sort:");
                    #[allow(unused_variables)]
                    let current_label = self.file_explorer.sort_order.label();
                    let combo_response = egui::ComboBox::from_id_salt("explorer_sort")
                        .selected_text(self.file_explorer.sort_order.label())
                        .show_ui(ui, |ui| {
                            for order in [
                                SortOrder::NameAsc,
                                SortOrder::NameDesc,
                                SortOrder::DateAsc,
                                SortOrder::DateDesc,
                            ] {
                                let is_selected = self.file_explorer.sort_order == order;
                                if ui.selectable_label(is_selected, order.label()).clicked() {
                                    self.file_explorer.set_sort_order(order);
                                }
                            }
                        });
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Explorer: Sort Order",
                        "combobox",
                        &combo_response.response,
                        Some(current_label),
                    );
                    #[cfg(not(feature = "mcp"))]
                    let _ = combo_response;
                });

                ui.separator();

                // Take the tree so its rows can be borrowed while `self`
                // renders them, then put it back.
                let tree = std::mem::take(&mut self.file_explorer.tree);
                // Clone the small set of open tab paths (avoids borrow conflict with &mut self)
                let open_paths = self.open_tab_paths.clone();
                let mut rows = Vec::new();
                let mut unloaded = Vec::new();
                FileExplorer::visible_rows(
                    &tree,
                    &self.file_explorer.expanded_dirs,
                    0,
                    &mut rows,
                    &mut unloaded,
                );
                let row_height = explorer_row_height(ui);

                // Lay out only the rows in view: an expanded tree can list
                // thousands, and laying them all out every frame cost most
                // of a core while the pointer moved (devlog 120).
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .id_salt("file_explorer")
                    .show_rows(ui, row_height, rows.len(), |ui, row_range| {
                        for &(depth, node) in &rows[row_range] {
                            let row_action =
                                self.render_tree_row(ui, node, depth, &open_paths, row_height);
                            if row_action.file_to_open.is_some() {
                                action.file_to_open = row_action.file_to_open;
                            }
                            if row_action.file_to_close.is_some() {
                                action.file_to_close = row_action.file_to_close;
                            }
                            if row_action.dir_to_toggle.is_some() {
                                action.dir_to_toggle = row_action.dir_to_toggle;
                            }
                        }
                    });
                drop(rows);

                // Put tree back and apply deferred toggle
                self.file_explorer.tree = tree;
                // Expanded folders whose children are not loaded yet (a
                // restored or refreshed tree) load now and list next frame.
                if !unloaded.is_empty() {
                    for dir in &unloaded {
                        self.file_explorer.load_children(dir);
                    }
                    ui.ctx().request_repaint();
                }
                if let Some(ref dir_path) = action.dir_to_toggle {
                    self.file_explorer.toggle_expanded(dir_path);
                    // Keep the non-recursive explorer watches in sync with the
                    // newly expanded/collapsed directory.
                    self.reconcile_explorer_watches();
                }
            });
        self.explorer_width = sizing.chosen_after(self.explorer_width, panel.response.rect.width());
        // Left panel: the draggable edge is its right border.
        paint_sidebar_resize_affordance(
            ctx,
            panel.response.rect.right(),
            panel.response.rect.y_range(),
            panel_id,
        );

        action
    }

    /// Calculate flash intensity for a path (0.0 = no flash, 1.0 = full flash)
    fn get_flash_intensity(&self, path: &PathBuf) -> f32 {
        if self.flashing_paths.is_empty() {
            return 0.0;
        }

        if let Some(start_time) = self.flashing_paths.get(path) {
            let elapsed = start_time.elapsed().as_millis() as u64;
            if elapsed < FLASH_DURATION_MS {
                // Fade out: 1.0 -> 0.0 over the duration
                1.0 - (elapsed as f32 / FLASH_DURATION_MS as f32)
            } else {
                0.0
            }
        } else {
            0.0
        }
    }

    /// Render one Explorer row, exactly `row_height` tall so `show_rows` can
    /// place rows by index. Children are separate rows (`visible_rows`).
    fn render_tree_row(
        &mut self,
        ui: &mut egui::Ui,
        node: &FileTreeNode,
        depth: usize,
        open_paths: &HashSet<PathBuf>,
        row_height: f32,
    ) -> ExplorerAction {
        let mut action = ExplorerAction::default();
        let indent = depth * 16;

        match node {
            FileTreeNode::File { path, name, .. } => {
                // Calculate flash intensity for this file
                let flash_intensity = self.get_flash_intensity(path);
                let dark_mode = self.dark_mode;

                // Render file row and get its rect
                let row_response = ui.horizontal(|ui| {
                    ui.set_min_height(row_height);
                    ui.add_space(indent as f32);

                    // File icon (vector-drawn — no emoji in app chrome)
                    paint_file_icon(ui, 14.0);

                    // Highlight if file is open in a tab
                    let is_open = open_paths.contains(path);
                    let text = if is_open {
                        egui::RichText::new(name.as_str()).strong()
                    } else {
                        egui::RichText::new(name.as_str())
                    };

                    let response = ui.add(
                        egui::Button::selectable(is_open, text)
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                    #[cfg(feature = "mcp")]
                    {
                        let state_value = if is_open { "open" } else { "" };
                        self.mcp_bridge.register_widget(
                            &format!("File: {}", name),
                            "button",
                            &response,
                            Some(state_value),
                        );
                    }

                    if response.clicked() {
                        action.file_to_open = Some(path.clone());
                    }
                    // Middle-click to close tab (only if file is open)
                    if response.middle_clicked() && is_open {
                        action.file_to_close = Some(path.clone());
                    }

                    // Context menu for file actions
                    response.context_menu(|ui| {
                        if ui.button("Copy Contents").clicked() {
                            if let Ok(contents) = fs::read_to_string(path) {
                                ui.ctx().copy_text(contents);
                            }
                            ui.close();
                        }
                        if ui.button("Copy Path").clicked() {
                            ui.ctx().copy_text(path.display().to_string());
                            ui.close();
                        }
                        if ui.button("Copy File URI").clicked() {
                            ui.ctx().copy_text(desktop_launch::file_uri(path));
                            ui.close();
                        }
                    });
                });

                // Paint flash overlay on top using the row rect
                if flash_intensity > 0.0 {
                    let alpha = ((flash_intensity * 180.0) as u8).max(60);
                    let flash_color = if dark_mode {
                        egui::Color32::from_rgba_unmultiplied(60, 200, 60, alpha)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(80, 200, 80, alpha)
                    };
                    let rect = row_response.response.rect;
                    // Use debug_painter which draws on top of everything
                    ui.ctx().debug_painter().rect_filled(rect, 4.0, flash_color);
                }
            }
            FileTreeNode::Directory { path, name, .. } => {
                // Calculate flash intensity for this directory
                let flash_intensity = self.get_flash_intensity(path);
                let dark_mode = self.dark_mode;

                // Track if we should toggle this frame (detected in closure, applied after)
                let mut should_toggle = false;

                // Get current expansion state
                let is_expanded = self.file_explorer.is_expanded(path);

                // Render directory row
                let row_response = ui.horizontal(|ui| {
                    ui.set_min_height(row_height);
                    ui.add_space(indent as f32);

                    // Expand/collapse indicator
                    let indicator = if is_expanded { "v" } else { ">" };

                    #[cfg(feature = "mcp")]
                    let expand_btn = ui.mcp_small_button(format!("Toggle: {}", name), indicator);
                    #[cfg(not(feature = "mcp"))]
                    let expand_btn = ui.small_button(indicator);

                    if expand_btn.clicked() {
                        should_toggle = true;
                    }

                    // Vector folder icon; expanded state shows in the fill.
                    paint_folder_icon(ui, 14.0, is_expanded);

                    let response = ui.add(
                        egui::Label::new(name.as_str())
                            .extend()
                            .selectable(false)
                            .sense(egui::Sense::click()),
                    );
                    #[cfg(feature = "mcp")]
                    {
                        let state_value = if is_expanded { "expanded" } else { "collapsed" };
                        self.mcp_bridge.register_widget(
                            &format!("Directory: {}", name),
                            "button",
                            &response,
                            Some(state_value),
                        );
                    }

                    // Click directory name to toggle expansion
                    if response.clicked() {
                        should_toggle = true;
                    }
                });

                // Defer toggle to after tree is restored (avoids clone)
                if should_toggle {
                    action.dir_to_toggle = Some(path.clone());
                }

                // Paint flash overlay on top using the row rect
                if flash_intensity > 0.0 {
                    let alpha = ((flash_intensity * 180.0) as u8).max(60);
                    let flash_color = if dark_mode {
                        egui::Color32::from_rgba_unmultiplied(60, 200, 60, alpha)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(80, 200, 80, alpha)
                    };
                    let rect = row_response.response.rect;
                    // Use debug_painter which draws on top of everything
                    ui.ctx().debug_painter().rect_filled(rect, 4.0, flash_color);
                }
            }
        }

        action
    }

    /// File → Open URL…'s dialog (devlog 212): an address field with Open
    /// and Cancel; Enter opens, Esc cancels. Returns the address to open,
    /// which the caller fetches after the UI pass.
    fn render_open_url_dialog(&mut self, ctx: &egui::Context) -> Option<String> {
        if !self.open_url_dialog.open {
            return None;
        }
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        let valid = url_fetch::is_web_url(&self.open_url_dialog.text);
        egui::Window::new("Open URL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Address of a Markdown document (http:// or https://):");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.open_url_dialog.text)
                        .hint_text("https://github.com/owner/repo/blob/main/README.md")
                        .desired_width(420.0),
                );
                #[cfg(feature = "mcp")]
                self.mcp_bridge.register_widget(
                    "Open URL: Address",
                    "textbox",
                    &field,
                    Some(self.open_url_dialog.text.as_str()),
                );
                if std::mem::take(&mut self.open_url_dialog.focus) {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                let typed = !self.open_url_dialog.text.trim().is_empty();
                if typed && !valid {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Enter an address that starts with http:// or https://",
                    );
                }
                ui.horizontal(|ui| {
                    let open_btn = ui.add_enabled(valid, egui::Button::new("Open"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge
                        .register_widget("Open URL: Open", "button", &open_btn, None);
                    if open_btn.clicked() {
                        submit = true;
                    }
                    let cancel_btn = ui.button("Cancel");
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Open URL: Cancel",
                        "button",
                        &cancel_btn,
                        None,
                    );
                    if cancel_btn.clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            self.open_url_dialog.open = false;
            return None;
        }
        if submit && valid {
            self.open_url_dialog.open = false;
            return Some(
                std::mem::take(&mut self.open_url_dialog.text)
                    .trim()
                    .to_owned(),
            );
        }
        None
    }

    fn render_color_settings(&mut self, ctx: &egui::Context) {
        if !self.show_color_settings_dialog {
            return;
        }

        let mut open = true;
        // Set inside the window closure, applied after `.show()` returns —
        // same one-shot-flag pattern the font/tab-close deferred actions use
        // elsewhere in this file. Each row is independently resettable, so
        // each gets its own flag.
        let mut new_highlight_color: Option<Option<egui::Color32>> = None;
        let mut new_link_color: Option<Option<egui::Color32>> = None;
        let mut new_code_bg_color: Option<Option<egui::Color32>> = None;
        let mut new_code_text_color: Option<Option<egui::Color32>> = None;

        egui::Window::new("Colors")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                // Read the currently *effective* colours (override or theme
                // default — update() already applied Visuals for this frame)
                // rather than re-deriving egui's own defaults by hand.
                let highlight = ui.visuals().selection.bg_fill;
                if let Some(change) = self.color_row(
                    ui,
                    "Highlight Color",
                    highlight,
                    self.highlight_color.is_some(),
                ) {
                    new_highlight_color = Some(change);
                }
                let link = ui.visuals().hyperlink_color;
                if let Some(change) =
                    self.color_row(ui, "Link Color", link, self.link_color.is_some())
                {
                    new_link_color = Some(change);
                }

                // Inline code (#389). The background may be made fully
                // transparent with the picker's alpha.
                let code_bg = ui.visuals().code_bg_color;
                if let Some(change) =
                    self.color_row(ui, "Code Background", code_bg, self.code_bg_color.is_some())
                {
                    new_code_bg_color = Some(change);
                }
                let code_text = self
                    .code_text_color
                    .unwrap_or_else(|| ui.visuals().text_color());
                if let Some(change) =
                    self.color_row(ui, "Code Text", code_text, self.code_text_color.is_some())
                {
                    new_code_text_color = Some(change);
                }
            });

        self.show_color_settings_dialog = open;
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

    /// One row of the Colors dialog: `label`, a colour button showing
    /// `current` and a Reset button enabled while an override is set.
    /// Returns `Some(Some(colour))` for a pick, `Some(None)` for Reset.
    fn color_row(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        current: egui::Color32,
        overridden: bool,
    ) -> Option<Option<egui::Color32>> {
        let mut change = None;
        ui.horizontal(|ui| {
            ui.label(format!("{label}:"));
            let mut color = current;
            let color_btn = ui.color_edit_button_srgba(&mut color);
            #[cfg(feature = "mcp")]
            self.mcp_bridge.register_widget(
                &format!("Colors Dialog: {label}"),
                "color",
                &color_btn,
                None,
            );
            if color_btn.changed() {
                change = Some(Some(color));
            }
            let reset_btn = ui.add_enabled(overridden, egui::Button::new("Reset"));
            #[cfg(feature = "mcp")]
            self.mcp_bridge.register_widget(
                &format!("Colors Dialog: {label} Reset"),
                "button",
                &reset_btn,
                None,
            );
            if reset_btn.clicked() {
                change = Some(None);
            }
        });
        change
    }

    /// Open the quick-open palette with an empty query. The folder's notes
    /// are walked in the background if they are not listed yet, and the
    /// palette's list fills in when the walk lands (devlog 158).
    fn open_quick_open(&mut self) {
        self.folder_search.is_open = false;
        self.file_explorer.request_folder_notes();
        self.quick_open.is_open = true;
        self.quick_open.query.clear();
        self.quick_open.selected = 0;
        self.quick_open.focus_requested = true;
        self.quick_open.entries_key = None;
        self.quick_open.ranked_query = None;
        self.quick_open.openings += 1;
    }

    /// Open Search in Folder (devlog 190), keeping the last query and its
    /// results. The folder's notes are walked in the background if they are
    /// not listed yet, as for Quick Open.
    fn open_folder_search(&mut self) {
        self.quick_open.is_open = false;
        self.file_explorer.request_folder_notes();
        self.folder_search.is_open = true;
        self.folder_search.focus_requested = true;
    }

    /// Take a finished folder search and start the next one when the query,
    /// the options or the folder's notes changed.
    fn refresh_folder_search(&mut self, ctx: &egui::Context) {
        let key = folder_search::FolderSearchKey {
            query: self.folder_search.query.clone(),
            options: self.search.options(),
            root: self.file_explorer.root.clone(),
            tree_version: self.file_explorer.tree_version,
        };
        let explorer = &self.file_explorer;
        if let Some(wait) = self
            .folder_search
            .update(key, || explorer.note_paths(), Instant::now())
        {
            ctx.request_repaint_after(wait);
        }
    }

    /// Open a folder search hit: its file in the current tab (a new one with
    /// Ctrl), then the find bar with the same query, on that occurrence.
    fn open_folder_search_hit(&mut self, path: PathBuf, occurrence: usize, new_tab: bool) {
        self.folder_search.is_open = false;
        if new_tab {
            self.open_in_new_tab(path.clone());
        } else {
            self.navigate_active_tab_to(&path);
        }
        self.search.query = self.folder_search.query.clone();
        self.search.is_open = true;
        // Rebuild now, on the text just loaded, and land on the hit's
        // occurrence instead of the first match.
        self.search.last_tab = None;
        self.maybe_rebuild_search();
        let matches = self
            .tabs
            .get(self.active_tab)
            .map_or(0, |tab| tab.search_matches.len());
        if matches > 0 {
            self.search.active_match_index = occurrence.min(matches - 1);
            self.scroll_to_active_match();
        }
    }

    /// The Search in Folder panel (devlog 190): a query field with the find
    /// bar's options, and the hits grouped by file. Returns what the user
    /// asked for.
    fn render_folder_search(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<folder_search::FolderSearchAction> {
        use folder_search::FolderSearchAction;
        if !self.folder_search.is_open {
            return None;
        }
        self.refresh_folder_search(ctx);
        let screen = ctx.content_rect();
        let mut action = None;
        egui::Area::new(egui::Id::unique("folder_search_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let response = ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(96));
                if response.clicked() {
                    action = Some(FolderSearchAction::Close);
                }
            });
        let width = (screen.width() * 0.7).clamp(360.0, 760.0);
        let ctrl_held = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let walking = self.file_explorer.pending_note_walk.is_some();
        let no_folder = self.file_explorer.root.is_none();
        egui::Area::new(egui::Id::unique("folder_search"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(
                screen.center().x - width / 2.0,
                screen.top() + 60.0,
            ))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    let pattern_error = self.folder_search.results.pattern_error.clone();
                    ui.horizontal(|ui| {
                        let mut field = egui::TextEdit::singleline(&mut self.folder_search.query)
                            .hint_text("Search the folder's notes")
                            .desired_width(ui.available_width() - 110.0);
                        if pattern_error.is_some() {
                            field = field.text_color(ui.visuals().error_fg_color);
                        }
                        let input = ui.add(field);
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            "Folder Search: Input",
                            "textbox",
                            &input,
                            None,
                        );
                        if input.changed() {
                            self.folder_search.edited_at = Some(Instant::now());
                        }
                        if self.folder_search.focus_requested {
                            input.request_focus();
                            self.folder_search.focus_requested = false;
                        } else if !input.has_focus() && action.is_none() {
                            input.request_focus();
                        }
                        // The find bar's options (devlog 187), shared with it.
                        for (on, label, hover, name) in [
                            (
                                &mut self.search.case_sensitive,
                                "Aa",
                                "Match case (Alt+C)",
                                "Folder Search: Match Case",
                            ),
                            (
                                &mut self.search.whole_word,
                                "ab",
                                "Whole word (Alt+W)",
                                "Folder Search: Whole Word",
                            ),
                            (
                                &mut self.search.regex,
                                ".*",
                                "Regular expression (Alt+R)",
                                "Folder Search: Regex",
                            ),
                        ] {
                            let toggle = ui
                                .selectable_label(*on, egui::RichText::new(label).monospace())
                                .on_hover_text(hover);
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                name,
                                "checkbox",
                                &toggle,
                                Some(if *on { "checked" } else { "unchecked" }),
                            );
                            #[cfg(not(feature = "mcp"))]
                            let _ = name;
                            if toggle.clicked() {
                                *on = !*on;
                            }
                        }
                    });
                    let state = &mut self.folder_search;
                    let results = &state.results;
                    let status = if no_folder {
                        "Open a folder to search it".to_owned()
                    } else if pattern_error.is_some() {
                        "Invalid pattern".to_owned()
                    } else if state.query.is_empty() {
                        "Type to search every note of the folder".to_owned()
                    } else if state.searching() || walking {
                        "Searching…".to_owned()
                    } else if results.total == 0 {
                        "No match".to_owned()
                    } else {
                        let files = results.files.len();
                        let mut text = format!(
                            "{} {} in {} {}",
                            results.total,
                            if results.total == 1 {
                                "match"
                            } else {
                                "matches"
                            },
                            files,
                            if files == 1 { "file" } else { "files" }
                        );
                        if results.truncated {
                            text.push_str(" (first ones shown)");
                        }
                        text
                    };
                    let status = ui.weak(status);
                    if let Some(error) = &pattern_error {
                        status.on_hover_text(error);
                    }
                    ui.separator();
                    let mark = ui.visuals().hyperlink_color;
                    let selected_mark = ui.visuals().selection.stroke.color;
                    let weak = ui.visuals().weak_text_color();
                    let strong = ui.visuals().strong_text_color();
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let mut clicked = None;
                    // Sized for the rows up front, as Quick Open's list: a
                    // scroll area otherwise takes its height from the last
                    // frame's content, and an idle window draws no frame
                    // after the results land.
                    let row_height = (ui.text_style_height(&egui::TextStyle::Body)
                        + 2.0 * ui.spacing().button_padding.y)
                        .max(ui.spacing().interact_size.y)
                        + ui.spacing().item_spacing.y;
                    let lines = results.files.len() + results.row_count();
                    let list_height = (lines as f32 * row_height).min(420.0);
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let mut row = 0usize;
                            for file in &results.files {
                                let more = file.total.saturating_sub(file.hits.len());
                                let mut header = format!("{}  ({})", file.shown, file.total);
                                if more > 0 {
                                    header = format!(
                                        "{}  ({}, {} not listed)",
                                        file.shown, file.total, more
                                    );
                                }
                                ui.label(egui::RichText::new(header).color(strong).strong());
                                for hit in &file.hits {
                                    let selected = row == state.selected;
                                    let mut job = egui::text::LayoutJob::default();
                                    job.append(
                                        &format!("{:>5}  ", hit.line_number),
                                        0.0,
                                        egui::TextFormat::simple(body.clone(), weak),
                                    );
                                    append_marked(
                                        &mut job,
                                        &hit.excerpt,
                                        0.0,
                                        std::slice::from_ref(&hit.mark),
                                        egui::TextFormat::simple(
                                            body.clone(),
                                            ui.visuals().text_color(),
                                        ),
                                        if selected { selected_mark } else { mark },
                                    );
                                    let response = ui.add(
                                        egui::Button::selectable(selected, job)
                                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                                    );
                                    #[cfg(feature = "mcp")]
                                    self.mcp_bridge.register_widget(
                                        &format!(
                                            "Folder Search: {}:{}",
                                            file.shown, hit.line_number
                                        ),
                                        "button",
                                        &response,
                                        selected.then_some("selected"),
                                    );
                                    if selected && state.scroll_to_selected {
                                        response.scroll_to_me(None);
                                    }
                                    if response.clicked() {
                                        clicked = Some((file.path.clone(), hit.occurrence));
                                    }
                                    row += 1;
                                }
                            }
                        });
                    state.scroll_to_selected = false;
                    if let Some((path, occurrence)) = clicked {
                        action = Some(FolderSearchAction::Open {
                            path,
                            occurrence,
                            new_tab: ctrl_held,
                        });
                    }
                });
            });
        action
    }

    fn apply_folder_search(&mut self, action: folder_search::FolderSearchAction) {
        match action {
            folder_search::FolderSearchAction::Close => self.folder_search.is_open = false,
            folder_search::FolderSearchAction::Open {
                path,
                occurrence,
                new_tab,
            } => self.open_folder_search_hit(path, occurrence, new_tab),
        }
    }

    fn apply_quick_open(&mut self, action: QuickOpenAction) {
        self.quick_open.is_open = false;
        match action {
            QuickOpenAction::Close => {}
            // As an Explorer click does: the current tab, or a new one with
            // Ctrl.
            // The current document opens as no change.
            QuickOpenAction::Open { target, new_tab } => {
                let (path, heading) = match target {
                    QuickOpenTarget::File(path) => (path, None),
                    QuickOpenTarget::Heading { path, index, title } => (path, Some((index, title))),
                };
                if new_tab {
                    self.open_in_new_tab(path.clone());
                } else {
                    self.navigate_active_tab_to(&path);
                }
                if let Some((index, title)) = heading {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        jump_to_named_heading(tab, &path, index, &title);
                    }
                }
            }
        }
    }

    /// Take a heading index the `heading-scan` thread finished, and start
    /// one when the index is missing or was read for another folder, tree,
    /// palette opening or current document (devlog 166). A file the last
    /// index read unchanged keeps its headings without being read again.
    fn refresh_heading_index(&mut self) {
        let quick_open = &mut self.quick_open;
        if let Some(pending) = &quick_open.pending_heading_scan {
            let files = match pending.receiver.try_recv() {
                Ok(files) => Some(files),
                Err(TryRecvError::Empty) => None,
                // The thread died: an empty index, so it is not restarted
                // every frame.
                Err(TryRecvError::Disconnected) => Some(HeadingFiles::new()),
            };
            if let Some(files) = files {
                let key = pending.key.clone();
                quick_open.pending_heading_scan = None;
                quick_open.heading_index = Some(HeadingIndex { key, files });
                quick_open.heading_index_version += 1;
            }
        }
        if quick_open.pending_heading_scan.is_some() {
            return;
        }
        let current = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| tab.has_file())
            .map(|tab| tab.path.clone());
        let key = HeadingScanKey {
            root: self.file_explorer.root.clone(),
            tree_version: self.file_explorer.tree_version,
            opening: quick_open.openings,
            current: current.clone(),
        };
        if quick_open.heading_index.as_ref().map(|index| &index.key) == Some(&key) {
            return;
        }
        let mut paths = self.file_explorer.note_paths();
        if let Some(current) = current {
            if !paths.contains(&current) {
                paths.push(current);
            }
        }
        let previous = quick_open
            .heading_index
            .as_ref()
            .map(|index| index.files.clone())
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("heading-scan".to_owned())
            .spawn(move || {
                let started = Instant::now();
                let files = scan_headings(&paths, &previous);
                log::info!(
                    "Read the headings of {} files in {:.0?}",
                    files.len(),
                    started.elapsed()
                );
                let _ = tx.send(files);
            });
        match spawned {
            Ok(_) => {
                quick_open.pending_heading_scan = Some(PendingHeadingScan { key, receiver: rx });
            }
            Err(error) => {
                log::error!("Unable to start the heading scan: {error}");
                quick_open.heading_index = Some(HeadingIndex {
                    key,
                    files: HeadingFiles::new(),
                });
            }
        }
    }

    /// Rebuild the palette's files when the folder or its known notes
    /// changed, and rank them when the query changed.
    fn refresh_quick_open(&mut self) {
        let root = self.file_explorer.root.clone();
        let key = (root.clone(), self.file_explorer.tree_version);
        if self.quick_open.entries_key.as_ref() != Some(&key) {
            // The document on screen is not a place to go: the recent files
            // start with the one before it, so Ctrl+P, Enter switches back.
            let current = self.tabs.get(self.active_tab).map(|tab| tab.path.clone());
            let recent: Vec<PathBuf> = self
                .recent_files
                .iter()
                .map(|entry| entry.path.clone())
                .filter(|path| Some(path) != current.as_ref() && path.exists())
                .collect();
            let notes = self.file_explorer.note_paths();
            self.quick_open.entries = quick_open_entries(root.as_deref(), &recent, &notes);
            self.quick_open.entries_key = Some(key);
            self.quick_open.ranked_query = None;
        }
        if heading_query(&self.quick_open.query).is_some() {
            self.refresh_heading_index();
            let version = self.quick_open.heading_index_version;
            if self.quick_open.headings_key != Some(version) {
                let current = self
                    .tabs
                    .get(self.active_tab)
                    .filter(|tab| tab.has_file())
                    .map(|tab| tab.path.clone());
                self.quick_open.headings = self
                    .quick_open
                    .heading_index
                    .as_ref()
                    .map(|index| {
                        quick_open_headings(root.as_deref(), current.as_deref(), &index.files)
                    })
                    .unwrap_or_default();
                self.quick_open.headings_key = Some(version);
                self.quick_open.ranked_query = None;
            }
        }
        if self.quick_open.ranked_query.as_deref() != Some(self.quick_open.query.as_str()) {
            self.quick_open.rank();
        }
    }

    /// The quick-open palette: a text field and the matching files, over a
    /// dimmed window (devlog 158). Returns what the user asked for.
    fn render_quick_open(&mut self, ctx: &egui::Context) -> Option<QuickOpenAction> {
        if !self.quick_open.is_open {
            return None;
        }
        self.refresh_quick_open();
        let screen = ctx.content_rect();
        let mut action = None;
        egui::Area::new(egui::Id::unique("quick_open_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let response = ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(96));
                if response.clicked() {
                    action = Some(QuickOpenAction::Close);
                }
            });
        let width = (screen.width() * 0.6).clamp(320.0, 640.0);
        let ctrl_held = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let walking = self.file_explorer.pending_note_walk.is_some();
        let reading_headings =
            self.quick_open.heading_mode && self.quick_open.pending_heading_scan.is_some();
        if reading_headings {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let truncated = self
            .file_explorer
            .folder_notes()
            .is_some_and(|notes| notes.truncated);
        egui::Area::new(egui::Id::unique("quick_open"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(
                screen.center().x - width / 2.0,
                screen.top() + 60.0,
            ))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.quick_open.query)
                            .hint_text("Go to a file by name, or # and a heading")
                            .desired_width(f32::INFINITY),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge
                        .register_widget("Quick Open: Input", "textbox", &input, None);
                    if self.quick_open.focus_requested {
                        input.request_focus();
                        self.quick_open.focus_requested = false;
                    } else if !input.has_focus() && action.is_none() {
                        // Typing goes to the field even after a row click
                        // took the focus.
                        input.request_focus();
                    }
                    ui.separator();
                    let quick_open = &mut self.quick_open;
                    let rows = quick_open.rows();
                    if rows == 0 {
                        let message = if quick_open.heading_mode {
                            if reading_headings || walking {
                                "Reading headings…"
                            } else {
                                "No matching heading"
                            }
                        } else if walking {
                            "Searching the folder…"
                        } else if quick_open.entries.is_empty() {
                            "No Markdown files: open a folder to search it"
                        } else {
                            "No matching file"
                        };
                        ui.weak(message);
                    }
                    // Sized for the rows up front: a scroll area otherwise
                    // takes its height from the previous frame's content, and
                    // an idle window draws no further frame after a keystroke.
                    let row_height = (ui.text_style_height(&egui::TextStyle::Body)
                        + 2.0 * ui.spacing().button_padding.y)
                        .max(ui.spacing().interact_size.y)
                        + ui.spacing().item_spacing.y;
                    let list_height = (rows as f32 * row_height).min(360.0);
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let weak = ui.visuals().weak_text_color();
                            let strong = ui.visuals().strong_text_color();
                            // The selected row's fill is the selection
                            // colour, which a link-coloured mark would
                            // vanish into: there the marks take the
                            // selection's text colour, underlined.
                            let mark = ui.visuals().hyperlink_color;
                            let selected_mark = ui.visuals().selection.stroke.color;
                            for row in 0..rows {
                                let Some((title, detail)) = quick_open.row_text(row) else {
                                    continue;
                                };
                                let selected = row == quick_open.selected;
                                let mark = if selected { selected_mark } else { mark };
                                let no_marks = RowMarks::default();
                                let marks = quick_open.marks.get(row).unwrap_or(&no_marks);
                                let mut job = egui::text::LayoutJob::default();
                                let body = egui::TextStyle::Body.resolve(ui.style());
                                append_marked(
                                    &mut job,
                                    title,
                                    0.0,
                                    &marks.title,
                                    egui::TextFormat::simple(body.clone(), strong),
                                    mark,
                                );
                                if !detail.is_empty() {
                                    append_marked(
                                        &mut job,
                                        detail,
                                        12.0,
                                        &marks.detail,
                                        egui::TextFormat::simple(body, weak),
                                        mark,
                                    );
                                }
                                let response = ui.add(
                                    egui::Button::selectable(selected, job)
                                        .min_size(egui::vec2(ui.available_width(), 0.0)),
                                );
                                #[cfg(feature = "mcp")]
                                self.mcp_bridge.register_widget(
                                    &if quick_open.heading_mode {
                                        format!("Quick Open Heading: {title}")
                                    } else {
                                        format!("Quick Open: {title}")
                                    },
                                    "button",
                                    &response,
                                    selected.then_some("selected"),
                                );
                                if selected && quick_open.scroll_to_selected {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    action = quick_open.target(row).map(|target| {
                                        QuickOpenAction::Open {
                                            target,
                                            new_tab: ctrl_held,
                                        }
                                    });
                                }
                            }
                            quick_open.scroll_to_selected = false;
                        });
                    if reading_headings && rows > 0 {
                        ui.weak("Reading headings…");
                    } else if walking && rows > 0 {
                        ui.weak("Searching the folder…");
                    } else if truncated {
                        ui.weak("The folder is large: only part of it was searched");
                    }
                });
            });
        action
    }

    fn render_font_settings(&mut self, ctx: &egui::Context) {
        if !self.show_font_dialog {
            return;
        }
        // The family list is only needed here, so scan on first open rather
        // than at every startup (devlog 109).
        self.font_families.request(spawn_font_family_scan);

        let mut open = true;
        // Set inside the window closure, applied after `.show()` returns —
        // the list rows borrow `font_families.names` while the closure
        // runs, so a picked name can't mutate `self` in place.
        let mut new_selection: Option<Option<String>> = None;

        // Single font dialog: preset, text size, and family picker in one
        // place. Handlers only mutate state — the `last_applied_font_config`
        // diff gate in update() rebuilds the font chains once per change.
        egui::Window::new("Fonts")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(360.0)
            .show(ctx, |ui| {
                // Markdown font presets. Missing preset faces degrade to the
                // app's own fallback chain.
                ui.label("Preset");
                ui.horizontal_wrapped(|ui| {
                    for preset in FontPreset::ALL {
                        let active = self.font_preset == preset;
                        let preset_btn = ui
                            .selectable_label(active, preset.label())
                            .on_hover_text(preset.description());
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            &format!("Font Dialog: Preset: {}", preset.label()),
                            "button",
                            &preset_btn,
                            Some(if active { "selected" } else { "" }),
                        );
                        if preset_btn.clicked() && !active {
                            self.font_preset = preset;
                        }
                    }
                });
                if self.selected_font_family.is_some() {
                    ui.small(
                        "A picked family leads the body chain; presets still \
                         set the code font and line heights.",
                    );
                }

                // Shared text-size classes: one scale for every preset.
                ui.add_space(2.0);
                ui.label("Text Size");
                ui.horizontal_wrapped(|ui| {
                    for size in TextSizeClass::ALL {
                        let active = self.text_size_class == size;
                        let size_btn = ui
                            .selectable_label(active, size.label())
                            .on_hover_text("Base text size; headings and code scale with it");
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            &format!("Font Dialog: Size: {}", size.label()),
                            "button",
                            &size_btn,
                            Some(if active { "selected" } else { "" }),
                        );
                        if size_btn.clicked() && !active {
                            self.text_size_class = size;
                        }
                    }
                });

                ui.add_space(4.0);
                ui.separator();
                ui.label("Family");

                ui.horizontal(|ui| {
                    ui.label("Search:");
                    let filter_edit = ui.text_edit_singleline(&mut self.font_filter);
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Font Dialog: Search",
                        "textbox",
                        &filter_edit,
                        None,
                    );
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
                    .max_height(300.0)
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
            });

        self.show_font_dialog = open;
        if let Some(choice) = new_selection {
            self.selected_font_family = choice;
        }
    }

    fn render_lightbox(&mut self, ctx: &egui::Context) {
        let Some(lightbox) = &mut self.lightbox else {
            return;
        };

        let screen_rect = self.document_rect;
        let mut should_close = false;

        // ← / →: the previous or next image of the document (devlog 176).
        if lightbox.gallery.is_some() {
            ctx.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    lightbox.step(false);
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    lightbox.step(true);
                }
            });
        }
        // Swap in the image stepped to once its texture is loaded.
        if let (Some(target), Some(gallery)) = (lightbox.pending_step, &mut lightbox.gallery) {
            let uri = &gallery.uris[target];
            match ctx.try_load_texture(
                uri,
                egui::TextureOptions::default(),
                egui::load::SizeHint::default(),
            ) {
                Ok(egui::load::TexturePoll::Ready { texture }) => {
                    gallery.index = target;
                    lightbox.texture = LightboxTexture::Loaded(texture.id);
                    lightbox.base_size = texture.size;
                    lightbox.zoom = 1.0;
                    lightbox.scroll_offset = egui::Vec2::ZERO;
                    lightbox.pending_step = None;
                    lightbox.load_failed = None;
                    self.lightbox_open_count += 1;
                    lightbox.open_id = self.lightbox_open_count;
                }
                Ok(egui::load::TexturePoll::Pending { .. }) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }
                Err(_) => {
                    gallery.index = target;
                    lightbox.load_failed = Some(image_uri_name(uri).to_owned());
                    lightbox.pending_step = None;
                    self.lightbox_open_count += 1;
                    lightbox.open_id = self.lightbox_open_count;
                }
            }
        }

        // 1. Semi-transparent backdrop (visual only, drawn below Tooltip layers)
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("lightbox_backdrop"),
        ))
        .rect_filled(
            screen_rect,
            0.0,
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 200),
        );

        // 2. Full-screen input sink at Tooltip order — blocks all input to lower layers.
        //    Clicking on the sink (outside image/close) closes the lightbox.
        let oid = lightbox.open_id;
        egui::Area::new(egui::Id::unique("lightbox_sink").with(oid))
            .order(egui::Order::Tooltip)
            .movable(false)
            .fixed_pos(screen_rect.min)
            .show(ctx, |ui| {
                let r = ui.allocate_response(screen_rect.size(), egui::Sense::click());
                if r.clicked() {
                    should_close = true;
                }
            });

        // 3. Apply scroll-wheel zoom (proportional to scroll amount for smooth feel)
        let old_zoom = lightbox.zoom;
        if self.lightbox_scroll != 0.0 {
            // ~10% per scroll notch, smooth with proportional delta
            let factor = (1.0_f32 + self.lightbox_scroll * 0.08).clamp(0.5, 2.0);
            lightbox.zoom = (lightbox.zoom * factor).clamp(0.1, 10.0);
        }
        let zoom_changed = (lightbox.zoom - old_zoom).abs() > f32::EPSILON;

        // 4. Image — GPU texture scaling, no re-rasterization
        let padding = 40.0;
        let area_rect = screen_rect.shrink(padding);
        let area_size = area_rect.size();
        let zoom = lightbox.zoom;
        let base_size = lightbox.base_size;
        let display_size = base_size * zoom;
        let tex_id = lightbox.texture.id();
        let tex_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

        // Use fixed_pos instead of anchor to avoid position jitter when content
        // size changes (anchor recalculates position based on laid-out size,
        // causing a one-frame shift when scrollbars appear/disappear).
        let area_pos = egui::pos2(
            screen_rect.center().x - area_size.x / 2.0,
            screen_rect.center().y - area_size.y / 2.0,
        );

        // Pre-compute zoom-to-cursor offset BEFORE ScrollArea renders,
        // so it uses the correct offset on the same frame (no one-frame jitter).
        let pre_offset: Option<egui::Vec2> = if zoom_changed {
            ctx.input(|i| i.pointer.latest_pos()).map(|mouse_pos| {
                // area_pos ≈ viewport origin (no scrollbar/frame margins)
                let mouse_in_vp = mouse_pos - area_pos;

                let old_display = base_size * old_zoom;
                let new_display = display_size;

                let old_content = egui::vec2(
                    old_display.x.max(area_size.x),
                    old_display.y.max(area_size.y),
                );
                let new_content = egui::vec2(
                    new_display.x.max(area_size.x),
                    new_display.y.max(area_size.y),
                );

                let old_pad = (old_content - old_display) * 0.5;
                let new_pad = (new_content - new_display) * 0.5;

                let frac = (mouse_in_vp + lightbox.scroll_offset - old_pad) / old_display;

                let new_offset = frac * new_display + new_pad - mouse_in_vp;

                let max_offset = egui::vec2(
                    (new_content.x - area_size.x).max(0.0),
                    (new_content.y - area_size.y).max(0.0),
                );

                egui::vec2(
                    new_offset.x.clamp(0.0, max_offset.x),
                    new_offset.y.clamp(0.0, max_offset.y),
                )
            })
        } else {
            None
        };

        if let Some(offset) = pre_offset {
            lightbox.scroll_offset = offset;
        }

        egui::Area::new(egui::Id::unique("lightbox_image").with(oid))
            .order(egui::Order::Tooltip)
            .movable(false)
            .fixed_pos(area_pos)
            .show(ctx, |ui| {
                ui.set_min_size(area_size);
                ui.set_max_size(area_size);

                // Only enable scroll/drag on axes where image overflows the viewport
                let mut scroll_area = egui::ScrollArea::new([
                    display_size.x > area_size.x,
                    display_size.y > area_size.y,
                ])
                .id_salt(egui::Id::unique("lightbox_scroll").with(oid))
                .max_width(area_size.x)
                .max_height(area_size.y)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .scroll_source(egui::scroll_area::ScrollSource {
                    // Mouse drag pans the zoomed image (not only on touch).
                    drag: egui::scroll_area::DragScroll::Always,
                    ..Default::default()
                });

                // Set the pre-computed offset so ScrollArea renders at the
                // correct position on this frame (avoids one-frame lag).
                if let Some(offset) = pre_offset {
                    scroll_area = scroll_area
                        .horizontal_scroll_offset(offset.x)
                        .vertical_scroll_offset(offset.y);
                }

                let scroll_output = scroll_area.show(ui, |ui| {
                    // Allocate content: at least area_size for centering,
                    // larger when image overflows (for scroll panning)
                    let content_size = egui::vec2(
                        display_size.x.max(area_size.x),
                        display_size.y.max(area_size.y),
                    );
                    let (content_rect, response) =
                        ui.allocate_exact_size(content_size, egui::Sense::click());
                    // Draw image centered within the content rect
                    let image_rect =
                        egui::Rect::from_center_size(content_rect.center(), display_size);
                    if lightbox.load_failed.is_none() && ui.is_rect_visible(image_rect) {
                        let mut mesh = egui::Mesh::with_texture(tex_id);
                        mesh.add_rect_with_uv(image_rect, tex_uv, egui::Color32::WHITE);
                        ui.painter().add(egui::Shape::mesh(mesh));
                    }
                    if response.double_clicked() {
                        lightbox.zoom = 1.0;
                        lightbox.scroll_offset = egui::Vec2::ZERO;
                    }
                    // Click outside image area → close lightbox
                    if response.clicked() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            if !image_rect.contains(pos) {
                                should_close = true;
                            }
                        }
                    }
                });

                // Sync tracking: captures drag-to-scroll changes on non-zoom frames
                if pre_offset.is_none() {
                    lightbox.scroll_offset = scroll_output.state.unclamped_offset();
                }
            });

        // 5. Close button (top-right)
        egui::Area::new(egui::Id::unique("lightbox_close").with(oid))
            .order(egui::Order::Tooltip)
            .movable(false)
            .fixed_pos(egui::pos2(
                screen_rect.right() - 48.0,
                screen_rect.top() + 8.0,
            ))
            .show(ctx, |ui| {
                let btn = ui.add(
                    egui::Button::new(
                        egui::RichText::new("\u{2715}")
                            .size(20.0)
                            .color(egui::Color32::from_gray(200)),
                    )
                    .frame(false),
                );
                if btn.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if btn.clicked() {
                    should_close = true;
                }
            });

        // 6. Previous / next buttons at the side edges, the position at the
        //    top, and a notice for an image that did not load.
        if lightbox.gallery.is_some() {
            for (forward, glyph, x) in [
                (false, "\u{2039}", screen_rect.left() + 8.0),
                (true, "\u{203A}", screen_rect.right() - 40.0),
            ] {
                egui::Area::new(egui::Id::unique("lightbox_step").with((oid, forward)))
                    .order(egui::Order::Tooltip)
                    .movable(false)
                    .fixed_pos(egui::pos2(x, screen_rect.center().y - 24.0))
                    .show(ctx, |ui| {
                        let btn = ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(glyph)
                                        .size(40.0)
                                        .color(egui::Color32::from_gray(200)),
                                )
                                .frame(false),
                            )
                            .on_hover_text(if forward {
                                "Next image (→)"
                            } else {
                                "Previous image (←)"
                            });
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            if forward {
                                "Lightbox: Next"
                            } else {
                                "Lightbox: Previous"
                            },
                            "button",
                            &btn,
                            None,
                        );
                        if btn.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if btn.clicked() {
                            lightbox.step(forward);
                        }
                    });
            }
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("lightbox_counter").with(oid),
            ));
            if let Some(label) = lightbox.counter_label() {
                let label = if lightbox.pending_step.is_some() {
                    format!("{label}  …")
                } else {
                    label
                };
                painter.text(
                    egui::pos2(screen_rect.center().x, screen_rect.top() + 20.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(16.0),
                    egui::Color32::from_gray(180),
                );
            }
            if let Some(name) = &lightbox.load_failed {
                painter.text(
                    screen_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Could not load {name}"),
                    egui::FontId::proportional(18.0),
                    egui::Color32::from_gray(200),
                );
            }
        }

        // 7. Zoom indicator (bottom-center) when zoom ≠ 100%
        let zoom_pct = (lightbox.zoom * 100.0).round() as i32;
        if zoom_pct != 100 {
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("lightbox_zoom_indicator").with(oid),
            ))
            .text(
                egui::pos2(screen_rect.center().x, screen_rect.bottom() - 24.0),
                egui::Align2::CENTER_CENTER,
                format!("{zoom_pct}%"),
                egui::FontId::proportional(16.0),
                egui::Color32::from_gray(180),
            );
        }

        // 8. Escape to close
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                should_close = true;
            }
        });

        if should_close {
            self.lightbox = None;
        }
    }
}

/// Height of the band inside each edge of the edit area where a drag
/// selection starts scrolling (#258). On a touchpad the pointer often cannot
/// leave the window, so scrolling must begin before the edge.
const EDGE_AUTOSCROLL_ZONE: f32 = 24.0;

/// Scroll speed, in points per second (negative is up), for a drag selection
/// whose pointer is at `pointer_y` in an area spanning `top..bottom`. Zero
/// away from the edges; inside the edge band it starts at a crawl and grows
/// with how far the pointer has gone, up to a cap.
fn edge_autoscroll_speed(pointer_y: f32, top: f32, bottom: f32) -> f32 {
    const MIN_SPEED: f32 = 120.0;
    const SPEED_PER_POINT: f32 = 12.0;
    const MAX_SPEED: f32 = 3000.0;
    let zone = EDGE_AUTOSCROLL_ZONE.min((bottom - top) / 4.0).max(0.0);
    let speed = |depth: f32| (MIN_SPEED + depth * SPEED_PER_POINT).min(MAX_SPEED);
    if pointer_y > bottom - zone {
        speed(pointer_y - (bottom - zone))
    } else if pointer_y < top + zone {
        -speed((top + zone) - pointer_y)
    } else {
        0.0
    }
}

/// The editor's focus and selection as of the end of the previous frame.
///
/// A press on the editor's scrollbar is a press outside the TextEdit: egui
/// takes the focus away, and an unfocused TextEdit collapses its selection to
/// the cursor (`TextEdit::show`, when it does not own the IME events), so the
/// selection was gone after a click on the scrollbar track (#258).
#[derive(Default)]
struct EditorFocus {
    had_focus: bool,
    selection: Option<egui::text::CCursorRange>,
}

impl EditorFocus {
    /// Call after the editor's ScrollArea has been shown. If a press in its
    /// scrollbar strip took the focus this frame, restores the selection and
    /// the focus; then records both for the next frame.
    fn keep_through_scrollbar_press(
        &mut self,
        ui: &egui::Ui,
        edit_id: egui::Id,
        inner_rect: egui::Rect,
    ) {
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if self.had_focus && !focused {
            // A press and release in one frame (a quick click) has no
            // press origin any more; the pointer is still where it pressed.
            let press = ui.input(|i| {
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.press_origin().or(i.pointer.latest_pos()))
                    .flatten()
            });
            let strip = edit_scrollbar_strip(inner_rect, &ui.spacing().scroll);
            if press.is_some_and(|pos| strip.contains(pos)) {
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                    state.cursor.set_char_range(self.selection);
                    state.store(ui.ctx(), edit_id);
                }
                ui.memory_mut(|m| m.request_focus(edit_id));
                ui.ctx().request_repaint();
            }
        }
        self.had_focus = ui.memory(|m| m.has_focus(edit_id));
        if self.had_focus {
            self.selection = egui::TextEdit::load_state(ui.ctx(), edit_id)
                .and_then(|state| state.cursor.char_range());
        }
    }
}

/// The strip along the right edge of the editor's ScrollArea where its
/// vertical scrollbar is drawn and takes presses. Depending on the style the
/// bar lies over the content inside `inner_rect` or just outside it, so the
/// strip covers both sides of the edge.
fn edit_scrollbar_strip(inner_rect: egui::Rect, scroll: &egui::style::ScrollStyle) -> egui::Rect {
    let reach = scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin;
    egui::Rect::from_x_y_ranges(
        inner_rect.right() - reach..=inner_rect.right() + reach,
        inner_rect.y_range(),
    )
}

/// Frame milestones for the `MDV_SELFTEST` harness: scroll injection and
/// the scroll-walk start at [`SELFTEST_SETTLE_FRAME`]; the geometry dump
/// begins (and the walk ends) at [`SELFTEST_DUMP_FRAME`]; the app exits at
/// [`SELFTEST_EXIT_FRAME`]. The gaps between them are settle time — enough
/// frames for fonts, panels, and async math textures to land before any
/// scroll state is measured.
const SELFTEST_SETTLE_FRAME: usize = 30;
const SELFTEST_DUMP_FRAME: usize = 120;
const SELFTEST_EXIT_FRAME: usize = 140;

/// Reload every tab of `tabs` that shows `path`; returns the error of a reload
/// that failed. A tab with unsaved Edit-mode edits is left alone
/// (dirty-reload suppression, mirroring the dsh-better-sidebar editor), and
/// identical content, such as our own save echoing back through the watcher,
/// is not reloaded at all (`Tab::reload`). With the find bar open, the active
/// tab's matches follow the text and keep the active one, without the jump
/// `maybe_rebuild_search` makes for a new query (devlog 157). Another tab on
/// the same file is not the find bar's.
/// The green of the dots that mark changed outline headings and tabs, the
/// change bar's (devlogs 169, 170).
fn change_dot_color(visuals: &egui::Visuals) -> egui::Color32 {
    if visuals.dark_mode {
        egui::Color32::from_rgb(70, 160, 90)
    } else {
        egui::Color32::from_rgb(60, 170, 90)
    }
}

fn reload_tabs_showing(
    tabs: &mut [Tab],
    active_tab: usize,
    search: &mut SearchState,
    path: &Path,
) -> Option<String> {
    let mut failed = None;
    for (index, tab) in tabs.iter_mut().enumerate() {
        if tab.path != path {
            continue;
        }
        if tab.is_editing() && tab.content != tab.saved_content {
            log::info!("Skipping reload of dirty edit tab: {:?}", path);
            continue;
        }
        let searched = search.is_open && index == active_tab;
        let active_start = searched
            .then(|| tab.search_matches.get(search.active_match_index))
            .flatten()
            .map(|found| found.byte_start);
        match tab.reload() {
            Err(error) => failed = Some(format!("Unable to reload {}: {error}", path.display())),
            Ok(None) => {}
            Ok(Some(change)) => {
                log::info!("Reloaded tab: {:?}", path);
                if searched {
                    search.active_match_index = tab.rebuild_search_after_reload(
                        &search.query,
                        search.options(),
                        active_start,
                        &change,
                    );
                }
            }
        }
    }
    failed
}

impl eframe::App for MarkdownApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(feature = "mcp")]
        {
            self.mcp_bridge.process_commands();
            self.mcp_bridge.inject_raw_input(raw_input);
        }

        // Alt+C / Alt+W / Alt+R toggle the find bar's options (devlog 187),
        // by each key event's own modifiers (devlog 182). The key and the
        // letter X11 sends with it are taken out here, before the find field,
        // which has the focus, could type the letter.
        if (self.search.is_open || self.folder_search.is_open)
            && self.lightbox.is_none()
            && !self.quick_open.is_open
        {
            let toggled: Vec<egui::Key> = key_presses(&raw_input.events)
                .into_iter()
                .filter(|(_, m)| m.alt && !m.ctrl && !m.command)
                .map(|(key, _)| key)
                .filter(|key| matches!(key, egui::Key::C | egui::Key::W | egui::Key::R))
                .collect();
            for &key in &toggled {
                self.search.toggle_option(key);
            }
            if !toggled.is_empty() {
                raw_input.events.retain(|event| match event {
                    egui::Event::Key { key, modifiers, .. } => {
                        !(modifiers.alt && toggled.contains(key))
                    }
                    egui::Event::Text(text) => !toggled
                        .iter()
                        .any(|key| text.eq_ignore_ascii_case(key.name())),
                    _ => true,
                });
            }
        }

        // When lightbox is open, intercept scroll events before they reach InputState.
        // This prevents the document's ScrollArea from scrolling while letting us
        // use the captured delta for lightbox zoom.
        self.lightbox_scroll = 0.0;
        if self.lightbox.is_some() {
            for event in &raw_input.events {
                if let egui::Event::MouseWheel { delta, .. } = event {
                    self.lightbox_scroll += delta.y;
                }
            }
            raw_input
                .events
                .retain(|e| !matches!(e, egui::Event::MouseWheel { .. }));
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false // Don't persist egui's internal Memory (widget states, panel sizes, etc.)
              // Our PersistedState handles everything we need; egui's blob grows unbounded (~170KB)
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Where each open document is read, for the next session (devlog 192).
        self.remember_tab_places(true);
        // And how each was folded (devlog 200).
        self.sync_tab_folds();
        for tab in &mut self.tabs {
            remember_tab_folds(&mut self.fold_memory, tab);
        }
        let state = PersistedState {
            dark_mode: Some(self.dark_mode),
            zoom_level: Some(self.zoom_level),
            show_outline: Some(self.show_outline),
            show_tab_bar: Some(self.show_tab_bar),
            code_line_numbers: Some(self.code_line_numbers),
            code_theme_dark: self.code_themes.persisted().0,
            code_theme_light: self.code_themes.persisted().1,
            full_width_content: Some(self.full_width_content),
            math_scale: Some(self.math_scale),
            highlight_color: self.highlight_color.map(|c| [c.r(), c.g(), c.b(), c.a()]),
            link_color: self.link_color.map(|c| [c.r(), c.g(), c.b(), c.a()]),
            code_bg_color: self.code_bg_color.map(|c| [c.r(), c.g(), c.b(), c.a()]),
            code_text_color: self.code_text_color.map(|c| [c.r(), c.g(), c.b(), c.a()]),
            selected_font_family: self.selected_font_family.clone(),
            smooth_text_rendering: Some(self.smooth_text_rendering),
            remote_images: Some(self.remote_images),
            font_preset: Some(self.font_preset),
            text_size_class: Some(self.text_size_class),
            open_tabs: Some(self.get_open_tab_paths()),
            // Counted among the saved tabs: a stdin tab or a deleted file is
            // left out, and would otherwise shift the restored selection.
            active_tab: Some(saved_tab_index(
                self.tabs.iter().map(Tab::has_file),
                self.active_tab,
            )),
            show_explorer: Some(self.show_explorer),
            explorer_root: self.file_explorer.root.clone(),
            explorer_closed: Some(self.file_explorer.root.is_none()),
            expanded_dirs: Some(self.file_explorer.expanded_dirs.iter().cloned().collect()),
            explorer_sort_order: Some(self.file_explorer.sort_order),
            explorer_width: Some(self.explorer_width),
            outline_width: Some(self.outline_width),
            split_ratio: Some(self.split_ratio),
            recent_files: Some(self.recent_files.clone()),
            recent_folders: Some(self.recent_folders.clone()),
            search_options: Some(self.search.options()),
            fold_states: Some(self.fold_memory.saved()),
            bookmarks: Some(self.bookmarks.saved()),
        };
        eframe::set_value(storage, APP_KEY, &state);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // eframe 0.37 hands the app the root `Ui`; the ctx-level work below is
        // unchanged and panels are shown in `ui`.
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;
        // Enable AccessKit for MCP bridge
        #[cfg(feature = "mcp")]
        {
            ctx.enable_accesskit();
            self.mcp_bridge.begin_frame();
            self.mcp_bridge.store_in_context(ctx); // Enable McpUiExt methods
                                                   // Poll for MCP commands at reasonable rate (prevents CPU spin on virtual displays)
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        while let Ok(error) = self.launch_errors.1.try_recv() {
            self.error_message = Some(error);
        }

        // The window's close button (and any other close request): with
        // unsaved edits it waits for the reader's answer (devlog 214).
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quit_confirmed
            && self.tabs.iter().any(Tab::has_unsaved_edits)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.unsaved_prompt = Some(AfterPrompt::Quit);
        }

        // Check for file changes and reload affected tabs
        let changed_paths = self.check_file_changes();
        if !changed_paths.is_empty() {
            self.reload_changed_tabs(changed_paths);
        }

        // Poll for asynchronous Explorer root scan completion.
        if self.file_explorer.pending_scan.is_some() {
            if let Some(truncated) = self.file_explorer.poll_pending_scan() {
                log::info!("Explorer directory scan completed");
                if truncated {
                    // The folder or the row budget can be the one that ran out.
                    self.error_message = Some(format!(
                        "Expand All stopped after {} directories. You can expand more individually.",
                        self.file_explorer.expanded_dirs.len()
                    ));
                }
                self.reconcile_explorer_watches();
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Web documents read in the background (devlog 212).
        self.poll_url_fetches(ctx);

        // Poll for an export (devlogs 181, 196).
        if let Some((kind, rx)) = &self.export_rx {
            let kind = *kind;
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.export_rx = None;
                    self.export_done = Some((kind, path, Instant::now()));
                }
                Ok(Err(error)) => {
                    self.export_rx = None;
                    self.error_message = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.export_rx = None;
                    self.error_message = Some(kind.stopped_message().to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if let Some((_, _, at)) = self.export_done {
            let left = EXPORT_NOTICE.saturating_sub(at.elapsed());
            if left.is_zero() {
                self.export_done = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }

        // Poll for the walk of the Explorer's folder for wikilink notes.
        if self.file_explorer.pending_note_walk.is_some() {
            self.file_explorer.poll_note_walk();
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Clean up expired flash effects and request repaints while animating
        if !self.flashing_paths.is_empty() {
            let flash_duration = Duration::from_millis(FLASH_DURATION_MS);
            self.flashing_paths
                .retain(|_, start_time| start_time.elapsed() < flash_duration);

            // Request repaints while there are active flashes
            if !self.flashing_paths.is_empty() {
                ctx.request_repaint_after(Duration::from_millis(16)); // ~60fps for smooth animation
            }
        }

        // Limit frame rate on virtual displays (e.g., Xvfb) which lack vsync
        // request_repaint_after alone doesn't limit actual frame rate, so we sleep
        // This prevents 500%+ CPU usage during E2E testing
        if self.is_virtual_display {
            std::thread::sleep(Duration::from_millis(16)); // ~60 FPS cap
        }

        // Apply theme settings when dark_mode or a color override changes
        if self.last_applied_dark_mode != Some(self.dark_mode)
            || self.last_applied_highlight_color != self.highlight_color
            || self.last_applied_link_color != self.link_color
            || self.last_applied_code_bg_color != self.code_bg_color
        {
            self.last_applied_dark_mode = Some(self.dark_mode);
            self.last_applied_highlight_color = self.highlight_color;
            self.last_applied_link_color = self.link_color;
            self.last_applied_code_bg_color = self.code_bg_color;
            let mut visuals = if self.dark_mode {
                let mut v = egui::Visuals::dark();
                v.panel_fill = egui::Color32::from_rgb(0x12, 0x12, 0x12);
                v.window_fill = egui::Color32::from_rgb(0x12, 0x12, 0x12);
                v.extreme_bg_color = egui::Color32::from_rgb(0x1E, 0x1E, 0x1E);
                v.override_text_color = Some(egui::Color32::from_rgb(0xE0, 0xE0, 0xE0));
                v
            } else {
                let mut v = egui::Visuals::light();
                v.panel_fill = egui::Color32::from_rgb(0xF8, 0xF8, 0xF8);
                v.window_fill = egui::Color32::from_rgb(0xF8, 0xF8, 0xF8);
                v.extreme_bg_color = egui::Color32::from_rgb(0xF0, 0xF0, 0xF0);
                v.override_text_color = Some(egui::Color32::from_rgb(0x33, 0x33, 0x33));
                v
            };
            if let Some(color) = self.highlight_color {
                visuals.selection.bg_fill = color;
            }
            if let Some(color) = self.link_color {
                visuals.hyperlink_color = color;
            }
            if let Some(color) = self.code_bg_color {
                visuals.code_bg_color = color;
            }
            ctx.set_visuals(visuals);
        }

        // Collect the background font-family scan (async phase: poll the
        // channel, never block the UI thread). The list may land while the
        // font dialog is open; repaint so it appears without input.
        if self.font_families.poll() {
            self.egui_ctx.request_repaint();
        }
        // The themes folder's scan (devlog 197): read again when the Code
        // Theme menu opened in the last frame.
        self.code_themes.end_frame();
        if self.code_themes.poll() {
            self.egui_ctx.request_repaint();
        }

        // Install the full font set built after a base-set startup, unless the
        // font config changed meanwhile (that change already installed a
        // full set synchronously below, and this result is stale).
        if let Some(rx) = &self.pending_full_fonts {
            match rx.try_recv() {
                Ok((config, definitions)) => {
                    self.pending_full_fonts = None;
                    if self.last_applied_font_config.as_ref() == Some(&config) {
                        log::info!("Installing the background-built full font set");
                        install_fonts(ctx, definitions, config.2);
                        ctx.request_repaint();
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.pending_full_fonts = None,
            }
        }

        // Reload fonts only when the selected family, preset, or size class
        // actually changes — rescanning the system font collection on every
        // frame would be expensive and is unnecessary (see
        // docs/EGUI_WORKFLOW.md).
        let font_config = (
            self.selected_font_family.clone(),
            self.font_preset,
            self.text_size_class,
        );
        if self.last_applied_font_config.as_ref() != Some(&font_config) {
            self.last_applied_font_config = Some(font_config.clone());
            setup_fonts(
                ctx,
                self.selected_font_family.as_deref(),
                self.font_preset,
                self.text_size_class,
            );
        }

        // Apply display zoom only when it actually changed: set_zoom_factor
        // is not free (it can invalidate glyph caches), and the value only
        // moves on user input or state restore.
        if self.last_applied_zoom_level != Some(self.zoom_level) {
            ctx.set_zoom_factor(self.zoom_level);
            self.last_applied_zoom_level = Some(self.zoom_level);
        }

        // Disabling pixel-snapping lets glyphs render at their exact
        // sub-pixel position instead of each being individually rounded to
        // the physical pixel grid — the rounding is what makes text look
        // unevenly spaced/jagged at the fractional effective pixel ratios
        // this app's zoom levels commonly produce. Trivial cost (one write
        // into egui's own memory), so no last-applied change-gate needed.
        ctx.tessellation_options_mut(|opts| {
            opts.round_text_to_pixels = !self.smooth_text_rendering;
        });

        // Update window title only when dirty
        if self.title_dirty {
            self.title_dirty = false;
            let title = self.window_title();
            if title != self.last_window_title {
                self.last_window_title = title;
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.last_window_title.clone()));
            }
        }

        // Handle keyboard shortcuts (suppressed when lightbox is open)
        let mut open_dialog = false;
        let mut toggle_watch = false;
        // F7 / Shift+F7: the next or previous change (devlog 169).
        let mut change_jump: Option<bool> = None;
        let mut toggle_dark = false;
        let mut toggle_outline = false;
        let mut toggle_explorer = false;
        let mut toggle_full_width = false;
        // Ctrl+E (Edit) or Ctrl+Alt+E (Split, devlog 213): the mode to
        // toggle for the active tab.
        let mut toggle_view_mode: Option<ViewMode> = None;
        let mut quit_app = false;
        let mut zoom_factor_request: Option<f32> = None;
        let mut zoom_reset = false;
        let mut wheel_zoom: Option<f32> = None;
        let mut go_back = false;
        let mut go_forward = false;
        let mut close_tab = false;
        let mut new_tab = false;
        let mut next_tab = false;
        let mut prev_tab = false;
        let mut focus_tab: Option<usize> = None;
        let mut open_search = false;
        let mut next_match = false;
        let mut prev_match = false;
        let mut close_search_kb = false;
        let mut keyboard_scroll_action: Option<KeyboardScrollAction> = None;
        let mut heading_jump: Option<bool> = None;
        // A focused text field (the find bar, the editor) keeps Space,
        // Home, End and Ctrl+↑/↓ for itself (devlog 178).
        let typing = ctx.text_edit_focused();
        let mut save_request = false;
        let mut open_quick_open = false;
        let mut print_request = false;
        let mut add_bookmark = false;
        let mut quick_open_move: i32 = 0;
        let mut quick_open_enter: Option<bool> = None;
        let mut close_quick_open = false;
        let mut open_folder_search = false;
        let mut close_folder_search = false;
        let mut folder_search_move: i32 = 0;
        let mut folder_search_enter: Option<bool> = None;

        // Ctrl+/- zoom: applies to lightbox when open, document otherwise.
        // Steps are multiplicative (×1.25) like browsers and the lightbox.
        ctx.input(|i| {
            let presses = key_presses(&i.events);
            let chord = |key: egui::Key, want: fn(egui::Modifiers) -> bool| {
                presses.iter().any(|&(k, m)| k == key && want(m))
            };
            if chord(egui::Key::Plus, |m| m.ctrl) || chord(egui::Key::Equals, |m| m.ctrl) {
                zoom_factor_request = Some(ZOOM_STEP);
            }
            if chord(egui::Key::Minus, |m| m.ctrl) {
                zoom_factor_request = Some(1.0 / ZOOM_STEP);
            }
            if chord(egui::Key::Num0, |m| m.ctrl) {
                if let Some(lightbox) = &mut self.lightbox {
                    // Reset lightbox zoom only; the document has its own reset.
                    lightbox.zoom = 1.0;
                } else {
                    zoom_reset = true;
                }
            }
        });

        // Apply zoom to lightbox or document
        if let Some(factor) = zoom_factor_request {
            if let Some(lightbox) = &mut self.lightbox {
                lightbox.zoom = (lightbox.zoom * factor).clamp(0.1, 10.0);
            } else {
                self.set_zoom(zoomed(self.zoom_level, factor));
            }
        }
        if zoom_reset && self.lightbox.is_none() {
            self.set_zoom(1.0);
        }

        // Ctrl+Shift+Enter: open the active file in a text editor (devlog
        // 180). Consumed before the find bar, the editor and Quick Open's
        // Enter see it, and matched on the key event's own modifiers.
        if self.lightbox.is_none()
            && !self.quick_open.is_open
            && !self.folder_search.is_open
            && ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Enter,
                )
            })
        {
            if let Some(path) = self.active_file() {
                self.open_in_editor(path, ctx);
            }
        }

        if self.lightbox.is_none() {
            ctx.input(|i| {
                // Every shortcut goes by the modifiers of its own key event: a
                // chord pressed and released within one frame (fast typing,
                // xdotool) leaves `i.modifiers` without them by the frame's
                // end, and would be read as the bare key.
                let presses = key_presses(&i.events);
                let chord = |key: egui::Key, want: fn(egui::Modifiers) -> bool| {
                    presses.iter().any(|&(k, m)| k == key && want(m))
                };
                // The quick-open palette takes the keyboard while it is open:
                // its keys only, no document shortcuts or scrolling (devlog
                // 158).
                // Search in Folder takes the keyboard the same way (devlog 190).
                if self.folder_search.is_open {
                    if i.key_pressed(egui::Key::Escape)
                        || chord(egui::Key::F, |m| m.ctrl && m.shift)
                    {
                        close_folder_search = true;
                    }
                    if i.key_pressed(egui::Key::ArrowDown) {
                        folder_search_move += 1;
                    }
                    if i.key_pressed(egui::Key::ArrowUp) {
                        folder_search_move -= 1;
                    }
                    if let Some(&(_, m)) = presses.iter().find(|(k, _)| *k == egui::Key::Enter) {
                        folder_search_enter = Some(m.ctrl || m.command);
                    }
                    return;
                }
                if self.quick_open.is_open {
                    if i.key_pressed(egui::Key::Escape) || chord(egui::Key::P, |m| m.ctrl) {
                        close_quick_open = true;
                    }
                    if i.key_pressed(egui::Key::ArrowDown) {
                        quick_open_move += 1;
                    }
                    if i.key_pressed(egui::Key::ArrowUp) {
                        quick_open_move -= 1;
                    }
                    if let Some(&(_, m)) = presses.iter().find(|(k, _)| *k == egui::Key::Enter) {
                        quick_open_enter = Some(m.ctrl || m.command);
                    }
                    return;
                }
                // Ctrl+P: quick open
                if chord(egui::Key::P, |m| m.ctrl && !m.shift) {
                    open_quick_open = true;
                }
                // Ctrl+B: bookmark the line at the top (devlog 211)
                if chord(egui::Key::B, |m| m.ctrl && !m.shift) && !typing {
                    add_bookmark = true;
                }
                // Ctrl+Shift+P: print (devlog 196)
                if chord(egui::Key::P, |m| m.ctrl && m.shift) {
                    print_request = true;
                }
                // Ctrl+Shift+F: search in folder
                if chord(egui::Key::F, |m| m.ctrl && m.shift) {
                    open_folder_search = true;
                }
                // Ctrl+O: Open file
                if chord(egui::Key::O, |m| m.ctrl && !m.shift) {
                    open_dialog = true;
                }
                // Ctrl+Shift+O: Toggle outline
                if chord(egui::Key::O, |m| m.ctrl && m.shift) {
                    toggle_outline = true;
                }
                // Ctrl+Shift+E: Toggle file explorer
                if chord(egui::Key::E, |m| m.ctrl && m.shift) {
                    toggle_explorer = true;
                }
                // Ctrl+E: Toggle Preview/Edit for the active tab. Reachable
                // with the tab bar hidden, where the segmented toggle lives.
                if chord(egui::Key::E, |m| m.ctrl && !m.shift && !m.alt) {
                    toggle_view_mode = Some(ViewMode::Edit);
                }
                // Ctrl+Alt+E: Toggle the split editor (devlog 213).
                if chord(egui::Key::E, |m| m.ctrl && !m.shift && m.alt) {
                    toggle_view_mode = Some(ViewMode::Split);
                }
                // Ctrl+Shift+W: Toggle full width
                if chord(egui::Key::W, |m| m.ctrl && m.shift) {
                    toggle_full_width = true;
                }
                // Ctrl+W: Close current tab (not Ctrl+Shift+W, which toggles full width)
                if chord(egui::Key::W, |m| m.ctrl && !m.shift) {
                    close_tab = true;
                }
                // Ctrl+T: Open a file in a new tab
                if chord(egui::Key::T, |m| m.ctrl) {
                    new_tab = true;
                }
                // Ctrl+Tab: Next tab
                if chord(egui::Key::Tab, |m| m.ctrl && !m.shift) {
                    next_tab = true;
                }
                // Ctrl+Shift+Tab: Previous tab
                if chord(egui::Key::Tab, |m| m.ctrl && m.shift) {
                    prev_tab = true;
                }
                // Ctrl+1-9: Focus tab by index
                for (idx, key) in [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                    egui::Key::Num6,
                    egui::Key::Num7,
                    egui::Key::Num8,
                    egui::Key::Num9,
                ]
                .iter()
                .enumerate()
                {
                    if chord(*key, |m| m.ctrl) {
                        focus_tab = Some(idx);
                    }
                }
                // Alt+Left: Go back in history
                if chord(egui::Key::ArrowLeft, |m| m.alt) {
                    go_back = true;
                }
                // Alt+Right: Go forward in history
                if chord(egui::Key::ArrowRight, |m| m.alt) {
                    go_forward = true;
                }
                // Ctrl+D: Toggle dark mode
                if chord(egui::Key::D, |m| m.ctrl) {
                    toggle_dark = true;
                }
                // Ctrl+Q: Quit
                if chord(egui::Key::Q, |m| m.ctrl) {
                    quit_app = true;
                }
                // Ctrl+S: save the active tab's edit buffer to disk
                if chord(egui::Key::S, |m| m.ctrl && !m.shift) {
                    save_request = true;
                }
                // Ctrl + scroll wheel / pinch to zoom (multiplicative, like
                // browsers). The lightbox captures wheel input itself in
                // raw_input_hook, so this only runs for the document.
                let wheel_zoom_factor = i.zoom_delta();
                if wheel_zoom_factor != 1.0 {
                    wheel_zoom = Some(wheel_zoom_factor);
                }
                // F5: Toggle file watching
                if i.key_pressed(egui::Key::F5) {
                    toggle_watch = true;
                }
                if let Some(&(_, m)) = presses
                    .iter()
                    .find(|(k, m)| *k == egui::Key::F7 && !m.ctrl && !m.alt)
                {
                    change_jump = Some(!m.shift);
                }
                // Ctrl+F: Open find bar (or refocus if already open)
                if chord(egui::Key::F, |m| m.ctrl && !m.shift) {
                    open_search = true;
                }
                // While the find bar is open, intercept Enter / Shift+Enter / ↑↓ / Esc.
                // Up/Down are safe to bind even when the singleline TextEdit has focus
                // because it doesn't use vertical arrows for cursor movement.
                if self.search.is_open {
                    if let Some(&(_, m)) = presses.iter().find(|(k, _)| *k == egui::Key::Enter) {
                        if m.shift {
                            prev_match = true;
                        } else {
                            next_match = true;
                        }
                    }
                    if i.key_pressed(egui::Key::ArrowDown) {
                        next_match = true;
                    }
                    if i.key_pressed(egui::Key::ArrowUp) {
                        prev_match = true;
                    }
                    if i.key_pressed(egui::Key::Escape) {
                        close_search_kb = true;
                    }
                }
                // Plain document scroll keys reuse the existing pending-scroll pipeline.
                // Arrow keys stay available for search navigation while the find bar is open.
                let plain = |m: egui::Modifiers| !m.ctrl && !m.alt && !m.command;
                if !self.search.is_open {
                    if chord(egui::Key::ArrowUp, plain) {
                        keyboard_scroll_action = Some(KeyboardScrollAction::LineUp);
                    }
                    if chord(egui::Key::ArrowDown, plain) {
                        keyboard_scroll_action = Some(KeyboardScrollAction::LineDown);
                    }
                }
                if chord(egui::Key::PageUp, plain) {
                    keyboard_scroll_action = Some(KeyboardScrollAction::PageUp);
                }
                if chord(egui::Key::PageDown, plain) {
                    keyboard_scroll_action = Some(KeyboardScrollAction::PageDown);
                }
                // Space, Home, End and Ctrl+↓ / Ctrl+↑ (devlog 178).
                if !typing {
                    for (key, modifiers) in &presses {
                        let ctrl = modifiers.ctrl || modifiers.command;
                        let plain = !ctrl && !modifiers.alt;
                        match key {
                            egui::Key::Space if plain => {
                                keyboard_scroll_action = Some(if modifiers.shift {
                                    KeyboardScrollAction::PageUp
                                } else {
                                    KeyboardScrollAction::PageDown
                                });
                            }
                            egui::Key::Home if plain && !modifiers.shift => {
                                keyboard_scroll_action = Some(KeyboardScrollAction::Top);
                            }
                            egui::Key::End if plain && !modifiers.shift => {
                                keyboard_scroll_action = Some(KeyboardScrollAction::Bottom);
                            }
                            egui::Key::ArrowDown | egui::Key::ArrowUp
                                if ctrl && !modifiers.shift && !modifiers.alt =>
                            {
                                heading_jump = Some(*key == egui::Key::ArrowDown);
                            }
                            _ => {}
                        }
                    }
                }
            });
        } // end lightbox guard

        if let Some(factor) = wheel_zoom {
            self.set_zoom(zoomed(self.zoom_level, factor));
        }

        if add_bookmark {
            self.add_bookmark();
        }
        if open_quick_open {
            self.open_quick_open();
        }
        if close_quick_open {
            self.quick_open.is_open = false;
        }
        if quick_open_move != 0 {
            let rows = self.quick_open.rows();
            if rows > 0 {
                let selected = self.quick_open.selected as i32 + quick_open_move;
                self.quick_open.selected = selected.clamp(0, rows as i32 - 1) as usize;
                self.quick_open.scroll_to_selected = true;
            }
        }
        if let Some(new_tab) = quick_open_enter {
            if let Some(target) = self.quick_open.target(self.quick_open.selected) {
                self.apply_quick_open(QuickOpenAction::Open { target, new_tab });
            }
        }
        if open_folder_search {
            self.open_folder_search();
        }
        if close_folder_search {
            self.folder_search.is_open = false;
        }
        if folder_search_move != 0 {
            self.folder_search.move_selection(folder_search_move);
        }
        if let Some(new_tab) = folder_search_enter {
            if let Some((path, occurrence)) = self.folder_search.selected_hit() {
                self.open_folder_search_hit(path, occurrence, new_tab);
            }
        }

        if open_dialog || new_tab {
            self.open_file_dialog();
        }
        if let Some(forward) = change_jump {
            self.jump_to_change(forward, ctx);
        }
        if toggle_watch {
            if self.watcher.is_some() {
                self.stop_watching();
                self.watch_enabled = false;
            } else {
                self.watch_enabled = true;
                self.start_watching();
            }
        }
        if toggle_dark {
            self.dark_mode = !self.dark_mode;
        }
        if toggle_outline {
            self.show_outline = !self.show_outline;
        }
        if toggle_explorer {
            self.show_explorer = !self.show_explorer;
        }
        if toggle_full_width {
            self.full_width_content = !self.full_width_content;
        }
        if let Some(mode) = toggle_view_mode {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.set_view_mode(toggled_view_mode(tab.view_mode, mode));
            }
        }
        if quit_app {
            self.request_quit();
        }
        // Ctrl+S saves the active tab here, before a Ctrl+W or a Back taken
        // in the same frame can drop its text, and again after the document
        // pass below if the editor took more keys there: the keys typed in
        // this frame reach the text only in that pass (devlog 219).
        let save_tab = if save_request {
            self.tabs.get(self.active_tab).map(|tab| tab.id)
        } else {
            None
        };
        if let Some(id) = save_tab {
            self.save_tab_edits(id, ctx);
        }
        if close_tab {
            self.close_active_tab();
        }
        if next_tab {
            self.next_tab();
        }
        if prev_tab {
            self.prev_tab();
        }
        if let Some(idx) = focus_tab {
            self.focus_tab(idx);
        }
        // Taken, not read: the menu bar's ◀ / ▶ set the same flags, and
        // they are acted on again after it, so a key left set here stepped
        // twice (devlog 218).
        if std::mem::take(&mut go_back) {
            self.navigate_active_history(true);
        }
        if std::mem::take(&mut go_forward) {
            self.navigate_active_history(false);
        }

        // Search bar actions (Ctrl+F open, Enter/Shift+Enter cycle, Esc close)
        if open_search {
            self.search.is_open = true;
            self.search.focus_requested = true;
        }
        if next_match {
            self.jump_match(1);
        }
        if prev_match {
            self.jump_match(-1);
        }
        if close_search_kb {
            self.close_search();
        }
        if let Some(action) = keyboard_scroll_action {
            // In Split mode the arrow and page keys typed in the editor move
            // its cursor, not the preview (devlog 213).
            if let Some(tab) = self
                .tabs
                .get_mut(self.active_tab)
                .filter(|tab| !(typing && tab.view_mode == ViewMode::Split))
            {
                if tab.view_mode == ViewMode::Split {
                    // The preview scrolls: it leads the sync.
                    tab.split_sync.leader = SplitPane::Preview;
                }
                if matches!(action, KeyboardScrollAction::Bottom) && tab.shows_preview() {
                    // End: the document's end at the bottom of the pane, as
                    // a reload at the end keeps it (devlog 178). An offset
                    // would come from `last_content_height`, which is an
                    // estimate until the document is measured; one past
                    // the real end can leave the view at the top.
                    tab.pending_scroll_offset = None;
                    tab.pending_header_jump = None;
                    tab.pending_change_jump = None;
                    tab.reload_anchor = Some(ReloadAnchor::end());
                    ctx.request_repaint();
                } else {
                    let target = keyboard_scroll_target(
                        tab.scroll_offset,
                        tab.last_viewport_height,
                        tab.last_content_height,
                        action,
                    );
                    tab.pending_scroll_offset = Some(target);
                }
            }
        }
        if let Some(forward) = heading_jump {
            self.jump_to_adjacent_header(forward, ctx);
        }

        // Handle drag and drop
        self.is_dragging = false;
        ctx.input(|i| {
            if !i.raw.hovered_files.is_empty() {
                self.is_dragging = true;
            }

            for file in &i.raw.dropped_files {
                // egui 0.37: every dropped file has a path (absolute on native).
                let path = file.path();
                if Self::is_markdown_file(path) {
                    self.open_in_new_tab(path.to_path_buf());
                } else {
                    self.error_message = Some(
                        "Unsupported file type. Please drop a markdown file (.md, .markdown, .txt)"
                            .to_string(),
                    );
                }
            }
        });

        // Get ctrl state for link handling
        let ctrl_held = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);

        // Menu bar
        egui::Panel::top("menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui
                        .add(egui::Button::new("Open File in New Tab...").shortcut_text("Ctrl+T"))
                        .clicked()
                    {
                        self.open_file_dialog();
                        ui.close();
                    }

                    if ui
                        .add(egui::Button::new("Quick Open...").shortcut_text("Ctrl+P"))
                        .clicked()
                    {
                        self.open_quick_open();
                        ui.close();
                    }

                    let open_url = ui.button("Open URL...");
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: File → Open URL",
                        "button",
                        &open_url,
                        None,
                    );
                    if open_url.clicked() {
                        self.open_url_dialog.show();
                        ui.close();
                    }

                    if ui
                        .add(egui::Button::new("Close Tab").shortcut_text("Ctrl+W"))
                        .clicked()
                    {
                        self.close_active_tab();
                        ui.close();
                    }

                    let active_file = self.active_file();
                    if ui
                        .add_enabled(
                            active_file.is_some(),
                            egui::Button::new("Open in Editor").shortcut_text("Ctrl+Shift+Enter"),
                        )
                        .clicked()
                    {
                        if let Some(path) = active_file {
                            self.open_in_editor(path, ctx);
                        }
                        ui.close();
                    }

                    if ui.button("Open Folder...").clicked() {
                        self.open_folder_dialog();
                        ui.close();
                    }

                    if ui
                        .add_enabled(
                            self.file_explorer.root.is_some(),
                            egui::Button::new("Close Folder"),
                        )
                        .clicked()
                    {
                        self.close_folder();
                        ui.close();
                    }

                    if ui
                        .add_enabled(self.can_export(), egui::Button::new("Export as HTML..."))
                        .clicked()
                    {
                        self.export_active_tab_html();
                        ui.close();
                    }

                    if ui
                        .add_enabled(self.can_export(), egui::Button::new("Export as PDF..."))
                        .clicked()
                    {
                        self.export_active_tab_pdf();
                        ui.close();
                    }

                    if ui
                        .add_enabled(
                            self.can_export(),
                            egui::Button::new("Print...").shortcut_text("Ctrl+Shift+P"),
                        )
                        .clicked()
                    {
                        self.print_active_tab();
                        ui.close();
                    }

                    ui.separator();

                    if ui
                        .add(egui::Button::new("Find...").shortcut_text("Ctrl+F"))
                        .clicked()
                    {
                        self.search.is_open = true;
                        self.search.focus_requested = true;
                        ui.close();
                    }

                    if ui
                        .add(egui::Button::new("Search in Folder...").shortcut_text("Ctrl+Shift+F"))
                        .clicked()
                    {
                        self.open_folder_search();
                        ui.close();
                    }

                    ui.separator();

                    let is_watching = self.watcher.is_some();
                    let watch_text = if is_watching {
                        "✓ Watch Files"
                    } else {
                        "Watch Files"
                    };
                    if ui
                        .add(egui::Button::new(watch_text).shortcut_text("F5"))
                        .clicked()
                    {
                        if is_watching {
                            self.stop_watching();
                            self.watch_enabled = false;
                        } else {
                            self.watch_enabled = true;
                            self.start_watching();
                        }
                        ui.close();
                    }

                    ui.separator();

                    if ui
                        .add(egui::Button::new("Quit").shortcut_text("Ctrl+Q"))
                        .clicked()
                    {
                        self.request_quit();
                        ui.close();
                    }
                });

                ui.menu_button("Navigate", |ui| {
                    let can_back = self
                        .tabs
                        .get(self.active_tab)
                        .map(|t| t.can_go_back())
                        .unwrap_or(false);
                    if ui
                        .add_enabled(can_back, egui::Button::new("← Back").shortcut_text("Alt+←"))
                        .clicked()
                    {
                        self.navigate_active_history(true);
                        ui.close();
                    }

                    let can_forward = self
                        .tabs
                        .get(self.active_tab)
                        .map(|t| t.can_go_forward())
                        .unwrap_or(false);
                    if ui
                        .add_enabled(
                            can_forward,
                            egui::Button::new("→ Forward").shortcut_text("Alt+→"),
                        )
                        .clicked()
                    {
                        self.navigate_active_history(false);
                        ui.close();
                    }

                    // The changes the last reload marked (devlog 169).
                    ui.separator();
                    let has_changes = self
                        .tabs
                        .get(self.active_tab)
                        .is_some_and(|tab| !tab.change_marks.is_empty() && tab.shows_preview());
                    let next = ui.add_enabled(
                        has_changes,
                        egui::Button::new("Next Change").shortcut_text("F7"),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: Navigate → Next Change",
                        "button",
                        &next,
                        None,
                    );
                    if next.clicked() {
                        self.jump_to_change(true, ui.ctx());
                        ui.close();
                    }
                    let previous = ui.add_enabled(
                        has_changes,
                        egui::Button::new("Previous Change").shortcut_text("Shift+F7"),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: Navigate → Previous Change",
                        "button",
                        &previous,
                        None,
                    );
                    if previous.clicked() {
                        self.jump_to_change(false, ui.ctx());
                        ui.close();
                    }

                    // The outline's headings, one at a time (devlog 178).
                    ui.separator();
                    let has_headings = self
                        .tabs
                        .get(self.active_tab)
                        .is_some_and(|tab| !tab.outline_headers.is_empty() && tab.shows_preview());
                    let next_heading = ui.add_enabled(
                        has_headings,
                        egui::Button::new("Next Heading").shortcut_text("Ctrl+↓"),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: Navigate → Next Heading",
                        "button",
                        &next_heading,
                        None,
                    );
                    if next_heading.clicked() {
                        self.jump_to_adjacent_header(true, ui.ctx());
                        ui.close();
                    }
                    let previous_heading = ui.add_enabled(
                        has_headings,
                        egui::Button::new("Previous Heading").shortcut_text("Ctrl+↑"),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: Navigate → Previous Heading",
                        "button",
                        &previous_heading,
                        None,
                    );
                    if previous_heading.clicked() {
                        self.jump_to_adjacent_header(false, ui.ctx());
                        ui.close();
                    }
                    ui.separator();
                    // Every heading section at once (devlog 210).
                    for (label, open) in
                        [("Fold All Sections", false), ("Unfold All Sections", true)]
                    {
                        let item = ui.add_enabled(has_headings, egui::Button::new(label));
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            &format!("Menu: Navigate → {label}"),
                            "button",
                            &item,
                            None,
                        );
                        if item.clicked() {
                            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                                tab.fold_all(open);
                            }
                            ui.ctx().request_repaint();
                            ui.close();
                        }
                    }
                    ui.separator();
                    // Bookmarks (devlog 211).
                    let (can_bookmark, labels) = self
                        .tabs
                        .get(self.active_tab)
                        .filter(|tab| !tab.is_virtual() && tab.shows_preview())
                        .map_or((false, Vec::new()), |tab| {
                            let labels: Vec<String> = self
                                .bookmarks
                                .get(&tab.path)
                                .iter()
                                .map(bookmarks::Bookmark::label)
                                .collect();
                            (true, labels)
                        });
                    let add = ui.add_enabled(
                        can_bookmark,
                        egui::Button::new("Add Bookmark").shortcut_text("Ctrl+B"),
                    );
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: Navigate → Add Bookmark",
                        "button",
                        &add,
                        None,
                    );
                    if add.clicked() {
                        self.add_bookmark();
                        ui.close();
                    }
                    ui.add_enabled_ui(!labels.is_empty(), |ui| {
                        ui.menu_button("Bookmarks", |ui| {
                            let mut picked = None;
                            for (index, label) in labels.iter().enumerate() {
                                let row = ui.button(label);
                                #[cfg(feature = "mcp")]
                                self.mcp_bridge.register_widget(
                                    &format!("Menu: Bookmark: {label}"),
                                    "button",
                                    &row,
                                    None,
                                );
                                if row.clicked() {
                                    picked = Some(index);
                                }
                            }
                            if let Some(index) = picked {
                                self.jump_to_bookmark(index);
                                ui.ctx().request_repaint();
                                ui.close();
                            }
                        });
                    });
                });

                #[cfg_attr(not(feature = "mcp"), allow(unused_variables))]
                let view_menu = ui.menu_button("View", |ui| {
                    let theme_text = if self.dark_mode {
                        "☀ Light Mode" // ☀ is text-presentation → monochrome
                    } else {
                        "☾ Dark Mode" // ☾ (U+263E) is a text symbol, not emoji
                    };
                    let theme_btn = ui.add(egui::Button::new(theme_text).shortcut_text("Ctrl+D"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Dark Mode",
                        "button",
                        &theme_btn,
                        Some(if self.dark_mode { "dark" } else { "light" }),
                    );
                    if theme_btn.clicked() {
                        self.dark_mode = !self.dark_mode;
                        ui.close();
                    }

                    let explorer_text = if self.show_explorer {
                        "✓ Show Explorer"
                    } else {
                        "Show Explorer"
                    };
                    let explorer_btn =
                        ui.add(egui::Button::new(explorer_text).shortcut_text("Ctrl+Shift+E"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Show Explorer",
                        "button",
                        &explorer_btn,
                        Some(if self.show_explorer { "on" } else { "off" }),
                    );
                    if explorer_btn.clicked() {
                        self.show_explorer = !self.show_explorer;
                        ui.close();
                    }

                    let outline_text = if self.show_outline {
                        "✓ Show Outline"
                    } else {
                        "Show Outline"
                    };
                    let outline_btn =
                        ui.add(egui::Button::new(outline_text).shortcut_text("Ctrl+Shift+O"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Show Outline",
                        "button",
                        &outline_btn,
                        Some(if self.show_outline { "on" } else { "off" }),
                    );
                    if outline_btn.clicked() {
                        self.show_outline = !self.show_outline;
                        ui.close();
                    }

                    let tab_bar_text = if self.show_tab_bar {
                        "✓ Show Tab Bar"
                    } else {
                        "Show Tab Bar"
                    };
                    let tab_bar_btn = ui.add(egui::Button::new(tab_bar_text));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Show Tab Bar",
                        "button",
                        &tab_bar_btn,
                        Some(if self.show_tab_bar { "on" } else { "off" }),
                    );
                    if tab_bar_btn.clicked() {
                        self.show_tab_bar = !self.show_tab_bar;
                        ui.close();
                    }

                    let line_numbers_text = if self.code_line_numbers {
                        "✓ Code Line Numbers"
                    } else {
                        "Code Line Numbers"
                    };
                    let line_numbers_btn = ui.add(egui::Button::new(line_numbers_text));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Code Line Numbers",
                        "button",
                        &line_numbers_btn,
                        Some(if self.code_line_numbers { "on" } else { "off" }),
                    );
                    if line_numbers_btn.clicked() {
                        self.code_line_numbers = !self.code_line_numbers;
                        ui.close();
                    }

                    // Code colours per light and dark mode (devlog 197).
                    ui.menu_button("Code Theme", |ui| {
                        self.code_themes.menu_shown();
                        self.render_code_theme_menu(ui);
                    });

                    // Edit Mode and Split Editor (devlog 213): each is
                    // checked in its own mode and toggles it on or off.
                    let current_mode = self.tabs.get(self.active_tab).map(|tab| tab.view_mode);
                    let can_edit = self
                        .tabs
                        .get(self.active_tab)
                        .is_some_and(|tab| !tab.is_virtual());
                    for (label, mode, shortcut) in [
                        ("Edit Mode", ViewMode::Edit, "Ctrl+E"),
                        ("Split Editor", ViewMode::Split, "Ctrl+Alt+E"),
                    ] {
                        let on = current_mode == Some(mode);
                        let text = if on {
                            format!("✓ {label}")
                        } else {
                            label.to_owned()
                        };
                        let button = ui
                            .add_enabled(can_edit, egui::Button::new(text).shortcut_text(shortcut));
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            &format!("Menu: View → {label}"),
                            "button",
                            &button,
                            Some(if on { "on" } else { "off" }),
                        );
                        if button.clicked() {
                            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                                tab.set_view_mode(toggled_view_mode(tab.view_mode, mode));
                            }
                            ui.close();
                        }
                    }

                    let full_width_text = if self.full_width_content {
                        "✓ Full Width"
                    } else {
                        "Full Width"
                    };
                    let full_width_btn =
                        ui.add(egui::Button::new(full_width_text).shortcut_text("Ctrl+Shift+W"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Full Width",
                        "button",
                        &full_width_btn,
                        Some(if self.full_width_content { "on" } else { "off" }),
                    );
                    if full_width_btn.clicked() {
                        self.full_width_content = !self.full_width_content;
                        ui.close();
                    }

                    let highlight_btn = ui.add(egui::Button::new("Colors…"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Colors",
                        "button",
                        &highlight_btn,
                        None,
                    );
                    if highlight_btn.clicked() {
                        self.show_color_settings_dialog = true;
                        ui.close();
                    }

                    // Single font entry point: opens the Fonts dialog, which
                    // holds the preset, the text size, and the family picker.
                    let fonts_btn = ui.add(egui::Button::new("Fonts…"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Fonts",
                        "button",
                        &fonts_btn,
                        self.selected_font_family.as_deref(),
                    );
                    if fonts_btn.clicked() {
                        self.show_font_dialog = true;
                        ui.close();
                    }

                    let smooth_text_text = if self.smooth_text_rendering {
                        "✓ Smooth Text Rendering"
                    } else {
                        "Smooth Text Rendering"
                    };
                    let smooth_text_btn = ui.add(egui::Button::new(smooth_text_text));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Smooth Text Rendering",
                        "button",
                        &smooth_text_btn,
                        Some(if self.smooth_text_rendering {
                            "on"
                        } else {
                            "off"
                        }),
                    );
                    if smooth_text_btn.clicked() {
                        self.smooth_text_rendering = !self.smooth_text_rendering;
                        ui.close();
                    }

                    ui.separator();

                    let zoom_in_btn = ui.add(egui::Button::new("Zoom In").shortcut_text("Ctrl++"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Zoom In",
                        "button",
                        &zoom_in_btn,
                        None,
                    );
                    if zoom_in_btn.clicked() {
                        self.set_zoom(zoomed(self.zoom_level, ZOOM_STEP));
                        ui.close();
                    }
                    let zoom_out_btn =
                        ui.add(egui::Button::new("Zoom Out").shortcut_text("Ctrl+-"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Zoom Out",
                        "button",
                        &zoom_out_btn,
                        None,
                    );
                    if zoom_out_btn.clicked() {
                        self.set_zoom(zoomed(self.zoom_level, 1.0 / ZOOM_STEP));
                        ui.close();
                    }
                    let reset_zoom_btn =
                        ui.add(egui::Button::new("Reset Zoom").shortcut_text("Ctrl+0"));
                    #[cfg(feature = "mcp")]
                    self.mcp_bridge.register_widget(
                        "Menu: View → Reset Zoom",
                        "button",
                        &reset_zoom_btn,
                        None,
                    );
                    if reset_zoom_btn.clicked() {
                        self.set_zoom(1.0);
                        ui.close();
                    }

                    ui.separator();
                    // Distinct from zoom: zoom scales the whole UI, leaving
                    // formulas and prose in the same ratio. This changes only
                    // the formulas, relative to the text around them.
                    ui.menu_button("Formula Size", |ui| {
                        for (label, scale) in [
                            ("100%", 1.0f32),
                            ("110%", 1.1),
                            ("125%", 1.25),
                            ("150%", 1.5),
                        ] {
                            let selected = (self.math_scale - scale).abs() < 0.001;
                            let text = if selected {
                                format!("✓ {label}")
                            } else {
                                format!("   {label}")
                            };
                            let btn = ui.add(egui::Button::new(text));
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                &format!("Menu: View → Formula Size → {label}"),
                                "button",
                                &btn,
                                Some(if selected { "selected" } else { "unselected" }),
                            );
                            if btn.clicked() {
                                self.math_scale = scale;
                                ui.close();
                            }
                        }
                    });
                    // Images with an http(s) URI are the only thing a
                    // document can make md-viewer fetch (#289).
                    ui.menu_button("Remote Images", |ui| {
                        for policy in RemoteImages::ALL {
                            let selected = self.remote_images == policy;
                            let text = if selected {
                                format!("✓ {}", policy.label())
                            } else {
                                format!("   {}", policy.label())
                            };
                            let btn = ui.add(egui::Button::new(text));
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                &format!("Menu: View → Remote Images → {}", policy.label()),
                                "button",
                                &btn,
                                Some(if selected { "selected" } else { "unselected" }),
                            );
                            if btn.clicked() {
                                self.remote_images = policy;
                                ui.close();
                            }
                        }
                    });
                });
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Menu: View", "button", &view_menu.response, None);

                // Navigation buttons (visible arrows for back/forward)
                ui.separator();
                let can_back = self
                    .tabs
                    .get(self.active_tab)
                    .map(|t| t.can_go_back())
                    .unwrap_or(false);
                let back_btn = ui.add_enabled(can_back, egui::Button::new("◀").small());
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Navigate Back", "button", &back_btn, None);
                if back_btn.on_hover_text("Back (Alt+←)").clicked() {
                    go_back = true;
                }

                let can_forward = self
                    .tabs
                    .get(self.active_tab)
                    .map(|t| t.can_go_forward())
                    .unwrap_or(false);
                let forward_btn = ui.add_enabled(can_forward, egui::Button::new("▶").small());
                #[cfg(feature = "mcp")]
                self.mcp_bridge
                    .register_widget("Navigate Forward", "button", &forward_btn, None);
                if forward_btn.on_hover_text("Forward (Alt+→)").clicked() {
                    go_forward = true;
                }

                // Show status on the right
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Show zoom level if not at 100%
                    if (self.zoom_level - 1.0).abs() > 0.01 {
                        ui.label(
                            egui::RichText::new(format!(
                                "{}%",
                                (self.zoom_level * 100.0).round() as i32
                            ))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                        );
                        ui.separator();
                    }

                    // A web document being read (devlog 212).
                    if let Some(name) = self.url_fetches.busy_name() {
                        let label = ui.label(
                            egui::RichText::new(format!("Fetching {name}…"))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            "URL Fetch Status",
                            "label",
                            &label,
                            Some(name.as_str()),
                        );
                        #[cfg(not(feature = "mcp"))]
                        let _ = label;
                        ui.separator();
                    }

                    // An export in flight, or the one just finished.
                    if let Some((kind, _)) = &self.export_rx {
                        ui.label(
                            egui::RichText::new(kind.running_label())
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.separator();
                    } else if let Some((kind, path, _)) = &self.export_done {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(
                            egui::RichText::new(kind.done_label(&name))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        )
                        .on_hover_text(path.display().to_string());
                        ui.separator();
                    }

                    // How many places the last reload changed; a click goes
                    // to the next one (devlog 169).
                    let (changes, current) = self
                        .tabs
                        .get(self.active_tab)
                        .filter(|tab| tab.shows_preview())
                        .map_or((0, None), |tab| {
                            (tab.change_marks.len(), tab.current_change())
                        });
                    if changes > 0 {
                        let text = change_count_label(changes, current);
                        let button = ui
                            .add(egui::Button::new(egui::RichText::new(&text).small()).small())
                            .on_hover_text(
                                "Go to the next change (F7), the previous one with Shift+F7",
                            );
                        #[cfg(feature = "mcp")]
                        self.mcp_bridge.register_widget(
                            "Changes: Next",
                            "button",
                            &button,
                            Some(text.as_str()),
                        );
                        if button.clicked() {
                            self.jump_to_change(true, ui.ctx());
                        }
                        ui.separator();
                    }

                    if self.watcher.is_some() {
                        ui.label(
                            egui::RichText::new("● LIVE")
                                .color(egui::Color32::from_rgb(100, 200, 100)),
                        );
                        ui.separator();
                    }

                    // How long the document is (devlog 179).
                    let now = ui.input(|i| i.time);
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(wait) = tab.refresh_word_count(now) {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
                        }
                        if let Some((text, hover)) = word_count_label(tab.word_count) {
                            let label = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&text)
                                            .small()
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                )
                                .on_hover_text(hover);
                            #[cfg(feature = "mcp")]
                            self.mcp_bridge.register_widget(
                                "Word Count",
                                "label",
                                &label,
                                Some(text.as_str()),
                            );
                            #[cfg(not(feature = "mcp"))]
                            let _ = label;
                            ui.separator();
                        }
                    }

                    // Show current file path from active tab
                    if let Some(tab) = self.tabs.get(self.active_tab) {
                        if tab.source_url().is_some() || tab.path.exists() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(tab.location())
                                        .small()
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .truncate(),
                            );
                        }
                    }
                });
            });
        });

        // Handle navigation button clicks (must be after menu bar UI)
        if go_back {
            self.navigate_active_history(true);
        }
        if go_forward {
            self.navigate_active_history(false);
        }

        // Show error message if any
        let mut clear_error = false;
        if let Some(error) = &self.error_message {
            egui::Panel::top("error_bar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("⚠").color(egui::Color32::from_rgb(255, 200, 100)),
                    );
                    ui.label(
                        egui::RichText::new(error).color(egui::Color32::from_rgb(255, 200, 100)),
                    );
                    if ui.small_button("✕").clicked() {
                        clear_error = true;
                    }
                });
            });
        }
        if clear_error {
            self.error_message = None;
        }

        // Find bar (conditional, between error bar and tab bar)
        let search_outcome = self.render_search_bar(ui);
        // Rebuild matches if query or tab changed (TextEdit may have mutated the query)
        self.maybe_rebuild_search();
        if search_outcome.close_requested {
            self.close_search();
        }
        if search_outcome.next_clicked {
            self.jump_match(1);
        }
        if search_outcome.prev_clicked {
            self.jump_match(-1);
        }

        // Tab bar
        let mut tab_to_close: Option<usize> = None;
        if tab_bar_visible(
            self.show_tab_bar,
            self.tabs
                .get(self.active_tab)
                .is_some_and(|tab| tab.is_editing()),
        ) {
            egui::Panel::top("tab_bar").show(ui, |ui| {
                tab_to_close = self.render_tab_bar(ui);
            });
        }

        // Close tab if requested
        if let Some(idx) = tab_to_close {
            self.close_tab(idx);
        }

        // File explorer (left sidebar)
        let explorer_action = self.render_file_explorer(ui);

        // Explorer matches document links: primary click replaces the active
        // document, while Ctrl/Cmd+click opens (or focuses) a separate tab.
        if let Some(path) = explorer_action.file_to_open {
            if ctrl_held {
                self.open_in_new_tab(path);
            } else {
                self.navigate_active_tab_to(&path);
            }
        }

        // Close tab from explorer (middle-click on open file)
        if let Some(path) = explorer_action.file_to_close {
            if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
                self.close_tab(idx);
            }
        }

        // Outline sidebar (right) - at top level for proper layout
        self.render_outline(ui);

        // Main content area
        let mut open_in_new_tab: Option<(PathBuf, Option<String>)> = None;
        // A document loaded since the last frame gets its folds before its
        // first pass (devlog 200).
        self.sync_tab_folds();
        let path_before_render = self.tabs.get(self.active_tab).map(|tab| tab.path.clone());
        let central = egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.global_style()).inner_margin(egui::Margin::ZERO))
            .show(ui, |ui| {
                open_in_new_tab = self.render_tab_content(ui, ctrl_held);
            });
        self.document_rect = central.response.rect;
        if let Some(id) = save_tab {
            // Nothing to write unless the editor changed the text.
            self.save_tab_edits(id, ctx);
        }
        // Ctrl+Shift+P prints the text the editor holds after this frame's
        // keys too.
        if print_request {
            self.print_active_tab();
            ctx.request_repaint();
        }

        // A primary-clicked document link navigates inside Tab while it is
        // rendered. Synchronize the app-level state that depends on tab paths.
        let path_after_render = self.tabs.get(self.active_tab).map(|tab| tab.path.clone());
        self.remember_tab_places(false);
        self.sync_tab_folds();
        if path_after_render != path_before_render {
            if let Some(path) = path_after_render {
                self.record_recent(&path);
            }
            self.title_dirty = true;
            self.refresh_open_tab_paths();
            if self.watch_enabled {
                self.update_watched_paths();
            }
        }

        // Open link in new tab if requested
        if let Some((path, fragment)) = open_in_new_tab {
            self.open_in_new_tab_with_fragment(path, fragment);
        }

        // Check if a mermaid diagram was clicked → open lightbox
        // Texture is pre-rasterized at 2x by background thread — no work on click
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if let Some((texture, base_size)) = tab.cache.take_clicked_mermaid() {
                self.lightbox_open_count += 1;
                self.lightbox = Some(LightboxState::new(
                    LightboxTexture::Owned(texture),
                    base_size,
                    self.lightbox_open_count,
                ));
            }
            // A footnote reference or a definition's number was clicked.
            if let Some(target) = tab.cache.take_footnote_jump() {
                let here = tab.here();
                tab.jump_to_source(target);
                tab.push_history_step(here);
                ctx.request_repaint();
            }
            let gallery = tab.cache.take_clicked_image_gallery();
            if let Some((tex_id, base_size)) = tab.cache.take_clicked_image() {
                self.lightbox_open_count += 1;
                let mut lightbox = LightboxState::new(
                    LightboxTexture::Loaded(tex_id),
                    base_size,
                    self.lightbox_open_count,
                );
                lightbox.gallery = gallery.filter(|gallery| gallery.uris.len() > 1);
                self.lightbox = Some(lightbox);
            }
        }

        // Lightbox overlay for enlarged diagrams or images
        self.render_lightbox(ctx);
        self.render_unsaved_prompt(ctx);

        // Highlight color picker window
        self.render_color_settings(ctx);
        // Document font picker window
        self.render_font_settings(ctx);
        // Quick-open palette (Ctrl+P)
        if let Some(action) = self.render_quick_open(ctx) {
            self.apply_quick_open(action);
        }
        // Search in Folder (Ctrl+Shift+F)
        if let Some(action) = self.render_folder_search(ctx) {
            self.apply_folder_search(action);
        }
        // File → Open URL… (devlog 212): the fetch starts after the dialog.
        if let Some(url) = self.render_open_url_dialog(ctx) {
            let request = url_fetch::FetchRequest::new(&url, url_fetch::FetchTarget::NewTab);
            self.start_url_fetch(request, ctx);
        }

        // Drag and drop overlay
        if self.is_dragging {
            let screen_rect = self.document_rect;
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));

            painter.rect_filled(
                screen_rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(0, 0, 0, 180),
            );

            painter.text(
                screen_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop markdown file here",
                egui::FontId::proportional(24.0),
                egui::Color32::WHITE,
            );
        }

        // Capture AccessKit output for MCP bridge
        #[cfg(feature = "mcp")]
        self.mcp_bridge.capture_output(ctx);

        // Live-app self test harness. `MDV_SELFTEST=1` runs the real app —
        // real fonts, zoom, side panels, async math — for a fixed number of
        // frames (milestones: SELFTEST_SETTLE_FRAME, SELFTEST_DUMP_FRAME,
        // SELFTEST_EXIT_FRAME), then dumps the scroll geometry of the active
        // tab to stderr and exits without saving state.
        // `MDV_SELFTEST_SCROLL=<pts>` injects a pending scroll offset at the
        // settle frame so the dump proves the offset can reach the true
        // document bottom (and reveals any clamp that snaps it back short).
        // `MDV_SELFTEST_SCROLLWALK=<from>:<to>:<steps>` instead walks the
        // pending offset frame by frame from the settle frame to the dump
        // frame, simulating a wheel scroll across the given range — this
        // exposes extent behavior that only appears while the viewport moves.
        if std::env::var("MDV_SELFTEST").is_ok() {
            self.selftest_frames += 1;
            let frame = self.selftest_frames;
            if let Ok(target) = std::env::var("MDV_SELFTEST_SCROLL") {
                if frame == SELFTEST_SETTLE_FRAME {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.pending_scroll_offset = Some(target.parse().unwrap_or(3000.0));
                    }
                }
            }
            if let Ok(walk) = std::env::var("MDV_SELFTEST_SCROLLWALK") {
                if (SELFTEST_SETTLE_FRAME..SELFTEST_DUMP_FRAME).contains(&frame) {
                    let parts: Vec<f32> = walk.split(':').filter_map(|p| p.parse().ok()).collect();
                    if parts.len() == 3 {
                        let (from, to, steps) = (parts[0], parts[1], parts[2].max(1.0));
                        let t = ((frame - SELFTEST_SETTLE_FRAME) as f32 / steps).min(1.0);
                        let offset = from + (to - from) * t;
                        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                            tab.pending_scroll_offset = Some(offset);
                        }
                    }
                }
            }
            if frame >= SELFTEST_DUMP_FRAME {
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    eprintln!(
                        "SELFTEST f={} content={:.1} viewport={:.1} offset={:.1} max_by_content={:.1}",
                        frame,
                        tab.last_content_height,
                        tab.last_viewport_height,
                        tab.scroll_offset,
                        (tab.last_content_height - tab.last_viewport_height).max(0.0)
                    );
                }
            }
            if frame >= SELFTEST_EXIT_FRAME {
                std::process::exit(0);
            }
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outlines with random levels and collapse sets: the forward pass shows
    /// exactly the headings the ancestor walk does (devlog 156).
    #[test]
    fn visible_header_indices_match_the_ancestor_walk() {
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |bound: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % bound
        };
        for _ in 0..500 {
            let count = next(40) as usize;
            let headers: Vec<Header> = (0..count)
                .map(|i| Header {
                    level: 1 + next(6) as u8,
                    title: format!("h{i}"),
                    source_start: i,
                    line_number: i,
                    section: 0..0,
                    anchor: String::new(),
                })
                .collect();
            let collapsed: HashSet<usize> = (0..count).filter(|_| next(3) == 0).collect();
            let walked: Vec<usize> = (0..count)
                .filter(|&i| !header_is_hidden(&headers, i, &collapsed))
                .collect();
            let levels: Vec<u8> = headers.iter().map(|h| h.level).collect();
            assert_eq!(
                visible_header_indices(&headers, &collapsed),
                walked,
                "levels {levels:?}, collapsed {collapsed:?}"
            );
        }
    }

    /// 20,000 sibling headings: the ancestor walk crossed every earlier
    /// sibling for each one, well over a second in a debug build; one pass is
    /// about a millisecond.
    #[test]
    fn visible_header_indices_of_a_long_outline_take_one_pass() {
        let headers: Vec<Header> = std::iter::once(1)
            .chain(std::iter::repeat_n(2, 20_000))
            .enumerate()
            .map(|(i, level)| Header {
                level,
                title: format!("h{i}"),
                source_start: i,
                line_number: i,
                section: 0..0,
                anchor: String::new(),
            })
            .collect();
        let collapsed = HashSet::new();
        let started = std::time::Instant::now();
        let visible = visible_header_indices(&headers, &collapsed);
        let elapsed = started.elapsed();
        assert_eq!(visible.len(), headers.len());
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "the visible outline rows of 20,001 headings took {elapsed:?}"
        );
    }

    /// In-memory stand-in for eframe's key/value storage so persistence
    /// roundtrips run through the same RON encode/decode path as the app.
    struct MemoryStorage(HashMap<String, String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn remote_image_policy_survives_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            remote_images: Some(RemoteImages::Ask),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        assert_eq!(restored.remote_images, Some(RemoteImages::Ask));

        // State written before #289 has no field and keeps loading images.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(
                APP_KEY.to_owned(),
                "(dark_mode: Some(true))".to_owned(),
            )])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert_eq!(legacy.remote_images.unwrap_or_default(), RemoteImages::Load);
    }

    #[test]
    fn inline_code_colours_survive_a_persistence_roundtrip() {
        // #389: a transparent background and a red text, as written.
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            code_bg_color: Some([0, 0, 0, 0]),
            code_text_color: Some([200, 30, 30, 255]),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        assert_eq!(restored.code_bg_color, Some([0, 0, 0, 0]));
        assert_eq!(restored.code_text_color, Some([200, 30, 30, 255]));

        // State written before #389 keeps the theme's colours.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(
                APP_KEY.to_owned(),
                "(dark_mode: Some(true))".to_owned(),
            )])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert_eq!(legacy.code_bg_color, None);
        assert_eq!(legacy.code_text_color, None);
    }

    #[test]
    fn remote_image_policy_decides_per_tab() {
        assert!(RemoteImages::Load.allows(false));
        assert!(!RemoteImages::Ask.allows(false));
        assert!(RemoteImages::Ask.allows(true));
        // Block ignores a tab's earlier "Load images".
        assert!(!RemoteImages::Block.allows(true));
    }

    #[test]
    fn font_preset_survives_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            font_preset: Some(FontPreset::Vscode),
            text_size_class: Some(TextSizeClass::Large),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);

        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");

        assert_eq!(restored.font_preset, Some(FontPreset::Vscode));
        assert_eq!(restored.text_size_class, Some(TextSizeClass::Large));

        // Absent field (older state files) falls back to the default preset.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(
                APP_KEY.to_owned(),
                "(dark_mode: Some(true))".to_owned(),
            )])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert_eq!(legacy.font_preset, None);
        assert_eq!(legacy.font_preset.unwrap_or_default(), FontPreset::Current);
        assert_eq!(legacy.text_size_class, None);
        assert_eq!(
            legacy.text_size_class.unwrap_or_default(),
            TextSizeClass::Normal
        );
    }

    #[test]
    fn document_zoom_steps_are_multiplicative_and_clamped() {
        assert_eq!(zoomed(1.0, ZOOM_STEP), 1.25);
        assert!((zoomed(1.25, 1.0 / ZOOM_STEP) - 1.0).abs() < 1e-6);

        // Same bounds the additive path clamped to before.
        assert_eq!(zoomed(2.9, ZOOM_STEP), ZOOM_MAX);
        assert_eq!(zoomed(0.6, 1.0 / ZOOM_STEP), ZOOM_MIN);

        // Neutral and degenerate factors are no-ops (egui reports 1.0 on
        // frames without a zoom gesture; guards against divide-by-style bugs).
        assert_eq!(zoomed(1.7, 1.0), 1.7);
        assert_eq!(zoomed(1.7, 0.0), 1.7);
        assert_eq!(zoomed(1.7, -2.0), 1.7);
    }

    #[test]
    fn zoom_bounds_match_the_persisted_value_clamp() {
        // PersistedState load clamps with the same constants.
        let persisted_level = 7.5_f32.clamp(ZOOM_MIN, ZOOM_MAX);
        assert_eq!(persisted_level, ZOOM_MAX);
    }

    #[test]
    fn push_recent_dedupes_and_moves_to_front() {
        let mut v = Vec::new();
        push_recent(&mut v, Path::new("/a.md"), 100);
        push_recent(&mut v, Path::new("/b.md"), 200);
        push_recent(&mut v, Path::new("/a.md"), 300); // re-open a → moves to front, no dup
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].path, PathBuf::from("/a.md"));
        assert_eq!(v[0].last_opened, 300);
        assert_eq!(v[1].path, PathBuf::from("/b.md"));
    }

    #[test]
    fn push_recent_caps_length_keeping_newest() {
        let mut v = Vec::new();
        for i in 0..(RECENT_FILES_CAP + 5) {
            push_recent(&mut v, Path::new(&format!("/f{i}.md")), i as u64);
        }
        assert_eq!(v.len(), RECENT_FILES_CAP);
        // The most recently pushed entry is at the front.
        assert_eq!(
            v[0].path,
            PathBuf::from(format!("/f{}.md", RECENT_FILES_CAP + 4))
        );
    }

    #[test]
    fn recent_folders_are_deduplicated_and_bounded() {
        let mut folders = Vec::new();
        for i in 0..=RECENT_FOLDERS_CAP {
            push_recent_folder(&mut folders, Path::new(&format!("folder-{i}")));
        }
        push_recent_folder(&mut folders, Path::new("folder-1"));

        assert_eq!(folders.len(), RECENT_FOLDERS_CAP);
        assert_eq!(folders[0], Path::new("folder-1"));
        assert_eq!(
            folders[1],
            PathBuf::from(format!("folder-{RECENT_FOLDERS_CAP}"))
        );
        assert!(!folders.contains(&PathBuf::from("folder-0")));
    }

    #[test]
    fn recent_folders_move_a_repeated_folder_to_the_front() {
        let mut folders = Vec::new();
        push_recent_folder(&mut folders, Path::new("a"));
        push_recent_folder(&mut folders, Path::new("b"));
        push_recent_folder(&mut folders, Path::new("a"));

        assert_eq!(folders, vec![PathBuf::from("a"), PathBuf::from("b")]);
    }

    #[test]
    fn explicitly_closed_explorer_stays_closed_when_opening_a_document() {
        let mut storage = MemoryStorage(HashMap::new());
        let doc = Path::new("project").join("readme.md");
        eframe::set_value(
            &mut storage,
            APP_KEY,
            &PersistedState {
                explorer_closed: Some(true),
                recent_folders: Some(vec![PathBuf::from("project")]),
                ..Default::default()
            },
        );
        let state: PersistedState = eframe::get_value(&storage, APP_KEY).unwrap();
        assert_eq!(
            initial_explorer_root(
                state.explorer_closed.unwrap_or(false),
                None,
                Some(&doc),
                state.explorer_root,
                Some(&doc),
            ),
            None
        );
        assert_eq!(state.recent_folders, Some(vec![PathBuf::from("project")]));

        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(
                APP_KEY.to_owned(),
                "(explorer_root:None)".to_owned(),
            )])),
            APP_KEY,
        )
        .unwrap();
        assert_eq!(
            initial_explorer_root(
                legacy.explorer_closed.unwrap_or(false),
                None,
                None,
                legacy.explorer_root,
                Some(&doc),
            ),
            Some(PathBuf::from("project"))
        );
    }

    #[test]
    fn closing_explorer_drops_the_tree_and_pending_scan() {
        let root = PathBuf::from("root");
        let child = root.join("docs");
        let (tx, receiver) = mpsc::channel();
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            expanded_dirs: HashSet::from([child]),
            pending_scan: Some(PendingExplorerScan {
                receiver,
                expands_all: false,
                discarded: false,
            }),
            ..Default::default()
        };
        explorer.close_root();

        assert!(explorer.root.is_none());
        assert!(explorer.tree.is_empty());
        assert!(explorer.expanded_dirs.is_empty());
        assert!(explorer.poll_pending_scan().is_none());
        assert!(explorer.watch_directories().0.is_empty());
        assert!(tx
            .send(ExplorerScanResult {
                root,
                sort_order: SortOrder::NameAsc,
                tree: Vec::new(),
                bulk_expansion: None,
            })
            .is_err());
    }

    #[test]
    fn relative_time_buckets() {
        let now = 1_000_000u64;
        assert_eq!(format_relative_time(now, now), "just now");
        assert_eq!(format_relative_time(now - 120, now), "2m ago");
        assert_eq!(format_relative_time(now - 7200, now), "2h ago");
        assert_eq!(format_relative_time(now - 90_000, now), "yesterday");
        assert_eq!(format_relative_time(now - 3 * 86_400, now), "3d ago");
        // Clock skew (future timestamp) must not underflow.
        assert_eq!(format_relative_time(now + 500, now), "just now");
    }

    #[test]
    fn wayland_socket_path_mirrors_libwayland_lookup() {
        assert_eq!(
            wayland_display_socket_path(Some("wayland-0"), OsStr::new("/run/user/1000")),
            Some(PathBuf::from("/run/user/1000/wayland-0"))
        );
        assert_eq!(
            wayland_display_socket_path(Some("/custom/wayland-1"), OsStr::new("/run/user/1000")),
            Some(PathBuf::from("/custom/wayland-1"))
        );
        // Nothing usable to probe when the variables are missing or empty.
        assert_eq!(
            wayland_display_socket_path(None, OsStr::new("/run/user/1000")),
            None
        );
        assert_eq!(
            wayland_display_socket_path(Some(""), OsStr::new("/run/user/1000")),
            None
        );
        assert_eq!(
            wayland_display_socket_path(Some("wayland-0"), OsStr::new("")),
            None
        );
    }

    #[test]
    fn default_terminal_launch_detaches() {
        let args = Args::try_parse_from(["md-viewer", "README.md"]).unwrap();
        assert!(should_detach(&args, true));
    }

    #[test]
    fn non_terminal_launch_does_not_detach() {
        let args = Args::try_parse_from(["md-viewer", "README.md"]).unwrap();
        assert!(!should_detach(&args, false));
    }

    #[test]
    fn foreground_flag_disables_detach() {
        let args = Args::try_parse_from(["md-viewer", "--foreground", "README.md"]).unwrap();
        assert!(!should_detach(&args, true));
    }

    #[test]
    fn hidden_no_detach_marker_disables_detach() {
        let args = Args::try_parse_from(["md-viewer", "--no-detach", "README.md"]).unwrap();
        assert!(!should_detach(&args, true));
    }

    #[test]
    fn child_args_preserve_user_args_and_append_marker() {
        let child_args = child_args_with_no_detach([
            OsString::from("md-viewer"),
            OsString::from("README.md"),
            OsString::from("--no-watch"),
        ]);

        assert_eq!(
            child_args,
            vec![
                OsString::from("README.md"),
                OsString::from("--no-watch"),
                OsString::from("--no-detach"),
            ]
        );
    }

    #[test]
    fn child_args_insert_marker_before_double_dash() {
        let child_args = child_args_with_no_detach([
            OsString::from("md-viewer"),
            OsString::from("--"),
            OsString::from("README.md"),
        ]);

        assert_eq!(
            child_args,
            vec![
                OsString::from("--no-detach"),
                OsString::from("--"),
                OsString::from("README.md"),
            ]
        );
    }

    #[test]
    fn hidden_no_detach_marker_is_not_in_help() {
        use clap::CommandFactory;

        let help = Args::command().render_long_help().to_string();
        assert!(help.contains("--foreground"));
        assert!(!help.contains("--no-detach"));
    }

    #[test]
    fn version_flag_reports_crate_version() {
        use clap::CommandFactory;

        let version = Args::command()
            .get_version()
            .expect("--version should be wired up")
            .to_string();
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }

    fn cli_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-viewer-cli-{name}-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn help_describes_folder_and_stdin_paths() {
        use clap::CommandFactory;

        let help = Args::command().render_long_help().to_string();
        assert!(help.contains("[PATH]"), "{help}");
        assert!(help.contains("folder"), "{help}");
        assert!(
            help.contains("`-` to read Markdown from standard input"),
            "{help}"
        );
    }

    #[test]
    fn dash_is_the_path_argument_and_detaches_like_a_file() {
        for argv in [
            vec!["md-viewer", "-"],
            vec!["md-viewer", "--no-watch", "-"],
            vec!["md-viewer", "--", "-"],
        ] {
            let args = Args::try_parse_from(&argv).unwrap();
            assert_eq!(args.file.as_deref(), Some(Path::new("-")), "{argv:?}");
            assert!(is_stdin_arg(args.file.as_deref().unwrap()));
            // Piped stdin with stdout on the terminal is a terminal launch.
            assert!(should_detach(&args, true), "{argv:?}");
        }
        // `./-` is a file named `-`, the usual escape.
        assert!(!is_stdin_arg(Path::new("./-")));

        // The detached child reads the handed-off text as its own stdin.
        let child_args =
            child_args_with_no_detach([OsString::from("md-viewer"), OsString::from("-")]);
        let child =
            Args::try_parse_from(std::iter::once(OsString::from("md-viewer")).chain(child_args))
                .unwrap();
        assert_eq!(child.file.as_deref(), Some(Path::new("-")));
        assert!(!should_detach(&child, true));
    }

    #[test]
    fn startup_target_classifies_the_command_line_path() {
        let root = cli_test_dir("classify");
        let docs = root.join("docs");
        fs::create_dir_all(&docs).unwrap();
        let file = root.join("notes.md");
        fs::write(&file, "# Notes").unwrap();

        assert_eq!(startup_target(None, None), StartupTarget::Session);
        assert_eq!(
            startup_target(Some(Path::new("-")), Some("# Piped".to_owned())),
            StartupTarget::Stdin("# Piped".to_owned())
        );
        assert_eq!(
            startup_target(Some(Path::new("-")), None),
            StartupTarget::Stdin(String::new())
        );
        // A folder is canonical, however it was written.
        let canonical_docs = docs.canonicalize().unwrap();
        assert_eq!(
            startup_target(Some(&docs), None),
            StartupTarget::Folder(canonical_docs.clone())
        );
        assert_eq!(
            startup_target(Some(&docs.join("..").join("docs")), None),
            StartupTarget::Folder(canonical_docs)
        );
        assert_eq!(
            startup_target(Some(&file), None),
            StartupTarget::File(file.clone())
        );
        // A missing path stays a file and fails to open as before.
        let missing = root.join("missing.md");
        assert_eq!(
            startup_target(Some(&missing), None),
            StartupTarget::File(missing)
        );
        // A web address is read from the web (devlog 212).
        assert_eq!(
            startup_target(Some(Path::new("https://example.com/docs/README.md")), None),
            StartupTarget::Url("https://example.com/docs/README.md".to_owned())
        );
        assert_eq!(
            startup_target(Some(Path::new("http://localhost:8000/a.md#setup")), None),
            StartupTarget::Url("http://localhost:8000/a.md#setup".to_owned())
        );
        // Not a web address: other schemes and host-less spellings stay files.
        assert_eq!(
            startup_target(Some(Path::new("ftp://example.com/a.md")), None),
            StartupTarget::File(PathBuf::from("ftp://example.com/a.md"))
        );
        assert_eq!(
            startup_target(Some(Path::new("https:notes.md")), None),
            StartupTarget::File(PathBuf::from("https:notes.md"))
        );

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn folder_readme_is_found_in_any_case_md_first() {
        let root = cli_test_dir("readme");
        let only_markdown = root.join("only-markdown");
        fs::create_dir_all(&only_markdown).unwrap();
        fs::write(only_markdown.join("notes.md"), "# Notes").unwrap();
        fs::write(only_markdown.join("readme.MARKDOWN"), "# Readme").unwrap();
        assert_eq!(
            folder_readme(&only_markdown),
            Some(only_markdown.join("readme.MARKDOWN"))
        );

        let both = root.join("both");
        fs::create_dir_all(&both).unwrap();
        fs::write(both.join("README.markdown"), "# Long").unwrap();
        fs::write(both.join("readme.md"), "# Short").unwrap();
        assert_eq!(folder_readme(&both), Some(both.join("readme.md")));

        // A directory called README.md is no README; no README is no tab.
        let none = root.join("none");
        fs::create_dir_all(none.join("README.md")).unwrap();
        fs::write(none.join("guide.md"), "# Guide").unwrap();
        assert_eq!(folder_readme(&none), None);
        assert_eq!(folder_readme(&root.join("missing")), None);

        // Names that differ only in case need a case-sensitive file system.
        #[cfg(target_os = "linux")]
        {
            let cases = root.join("cases");
            fs::create_dir_all(&cases).unwrap();
            for name in ["readme.md", "Readme.md", "README.md"] {
                fs::write(cases.join(name), name).unwrap();
            }
            assert_eq!(folder_readme(&cases), Some(cases.join("README.md")));
        }

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn explorer_root_follows_a_cli_folder_even_after_close_folder() {
        let folder = Path::new("project");
        let saved = Some(PathBuf::from("."));
        for closed in [false, true] {
            assert_eq!(
                initial_explorer_root(closed, Some(folder), None, saved.clone(), None),
                Some(folder.to_path_buf())
            );
        }

        // A file roots it at the file's folder, as before.
        assert_eq!(
            initial_explorer_root(
                false,
                None,
                Some(Path::new("docs/a.md")),
                saved.clone(),
                None
            ),
            Some(PathBuf::from("docs"))
        );
        // Standard input leaves the Explorer where a launch without a path
        // would: the saved folder, or none after Close Folder.
        let stdin = StartupTarget::Stdin("# Piped".to_owned());
        let stdin_doc = Path::new("cwd").join(STDIN_DOCUMENT_NAME);
        assert_eq!(
            startup_explorer_root(&stdin, false, saved.clone(), Some(&stdin_doc)),
            saved.clone(),
            "standard input re-rooted the Explorer"
        );
        assert_eq!(
            startup_explorer_root(&stdin, false, saved.clone(), Some(&stdin_doc)),
            startup_explorer_root(&StartupTarget::Session, false, saved.clone(), None)
        );
        assert_eq!(
            startup_explorer_root(&stdin, true, saved.clone(), Some(&stdin_doc)),
            None
        );
        // With no saved folder, the current directory, as for a plain launch,
        // not the stdin tab's pseudo path.
        assert_eq!(
            startup_explorer_root(&stdin, false, None, Some(&stdin_doc)),
            std::env::current_dir().ok()
        );
        // No path on the command line: the saved root, as before.
        assert_eq!(
            initial_explorer_root(false, None, None, saved, None),
            Some(PathBuf::from("."))
        );
    }

    #[test]
    fn url_tab_resolves_against_its_address_and_stays_in_memory() {
        let root = cli_test_dir("url-tab");
        let guide = root.join("guide.md");
        fs::write(&guide, "# Guide").unwrap();
        let url = "https://example.com/docs/README.md";
        let markdown = "# Remote\n\nSee [the guide](guide.md), [setup](#setup) and \
                        [[note]].\n\n![logo](img/logo.png)\n\n## Setup\n";

        let mut tab = Tab::from_url(url, markdown, &root);
        assert!(tab.is_virtual());
        assert!(!tab.is_stdin());
        assert_eq!(tab.source_url(), Some(url));
        assert!(!tab.has_file());
        assert_eq!(tab.title(), "README.md");
        assert_eq!(tab.location(), url);
        assert_eq!(tab.base_uri, "https://example.com/docs/");
        // Only the fragment and the wikilink are hooked: `guide.md` names a
        // web address, not the file next to the pseudo path, and the
        // wikilink a note next to that address, not a local note.
        assert_eq!(tab.local_links, ["#setup", "[[note]]"]);
        // Not even a note of that name next to the pseudo path, in the
        // folder open in the Explorer.
        fs::write(root.join("note.md"), "# Local note").unwrap();
        let mut explorer = FileExplorer::default();
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        explorer.root = Some(root.clone());
        assert!(!tab.resolve_wikilinks(&explorer));
        assert!(tab.wikilink_paths.is_empty());
        assert!(is_url_document(&tab.path));
        assert_eq!(tab.path.parent(), Some(root.as_path()));

        // Read-only: no Edit mode, nothing saved or reloaded from disk.
        tab.set_edit_mode(true);
        assert!(!tab.is_editing());
        assert!(tab.save_to_disk().is_err());
        tab.reload().unwrap();
        assert_eq!(tab.content, markdown);
        assert!(
            fs::read_dir(&root).unwrap().count() == 2,
            "a pseudo file was written"
        );

        // Leaving for a local file and coming back restores the web text.
        assert!(tab.navigate_to_path(&guide).unwrap());
        assert!(!tab.is_virtual());
        assert_eq!(tab.title(), "guide.md");
        assert!(tab.navigate_back().unwrap());
        assert_eq!(tab.source_url(), Some(url));
        assert_eq!(tab.content, markdown);
        assert_eq!(tab.base_uri, "https://example.com/docs/");
        assert_eq!(tab.local_links, ["#setup", "[[note]]"]);

        // A GitHub page's images resolve against its raw folder.
        let github = Tab::from_url(
            "https://github.com/o/r/blob/main/docs/README.md",
            "# Hi",
            &root,
        );
        assert_eq!(
            github.base_uri,
            "https://raw.githubusercontent.com/o/r/main/docs/"
        );
        // Two addresses, two pseudo paths.
        assert_ne!(github.path, tab.path);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn link_opens_in_web_documents_read_markdown_here_and_ctrl_in_a_new_tab() {
        use url_fetch::WebLinkAction::{Fetch, InDocument};
        let open = |url: &str| egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url));
        let urls = |commands: &[egui::OutputCommand]| -> Vec<String> {
            commands
                .iter()
                .filter_map(|command| match command {
                    egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                    _ => None,
                })
                .collect()
        };
        let fetch = |url: &str, new_tab: bool, fragment: Option<&str>| Fetch {
            url: url.to_owned(),
            new_tab,
            fragment: fragment.map(str::to_owned),
        };
        let document = Some("https://example.com/docs/README.md");

        // A plain click: web Markdown files are read into this tab, a link
        // to the document itself jumps in it, the rest go to the browser
        // with their address.
        let mut commands = vec![
            open("guide.md#setup"),
            open("https://other.org/x.html"),
            open("img/logo.png"),
            open("https://other.org/y.markdown"),
            open("README.md#usage"),
        ];
        assert_eq!(
            redirect_link_opens(&mut commands, document, false),
            [
                fetch("https://example.com/docs/guide.md", false, Some("setup")),
                fetch("https://other.org/y.markdown", false, None),
                InDocument(Some("usage".into())),
            ]
        );
        assert_eq!(
            urls(&commands),
            [
                "https://other.org/x.html",
                "https://example.com/docs/img/logo.png"
            ]
        );

        // Ctrl: the same, each in a tab of its own.
        let mut commands = vec![
            open("guide.md"),
            open("https://other.org/x.html"),
            open("https://other.org/y.markdown"),
        ];
        assert_eq!(
            redirect_link_opens(&mut commands, document, true),
            [
                fetch("https://example.com/docs/guide.md", true, None),
                fetch("https://other.org/y.markdown", true, None),
            ]
        );
        assert_eq!(urls(&commands), ["https://other.org/x.html"]);

        // A local document: relative destinations are left as written, a
        // web Markdown file opens in a new tab with Ctrl only.
        let mut commands = vec![open("notes.txt"), open("https://h/a.md#top")];
        assert_eq!(
            redirect_link_opens(&mut commands, None, true),
            [fetch("https://h/a.md", true, Some("top"))]
        );
        assert_eq!(urls(&commands), ["notes.txt"]);
        let mut commands = vec![open("https://h/a.md")];
        assert!(redirect_link_opens(&mut commands, None, false).is_empty());
        assert_eq!(urls(&commands), ["https://h/a.md"]);
    }

    #[test]
    fn wikilinks_in_a_web_document_name_notes_next_to_it() {
        use url_fetch::WebLinkAction::{Fetch, InDocument};
        let root = cli_test_dir("web-wikilinks");
        let url = "https://example.com/docs/README.md";
        let markdown = "# Read me\n\n[[My Notes|the notes]], [[guide#Install steps]], \
                        [[#Usage]] and [[README#Usage]].\n\n## Usage\n";
        let tab = Tab::from_url(url, markdown, &root);
        // The label is the link's text; the hook names the note.
        assert_eq!(
            tab.local_links,
            [
                "[[#Usage]]",
                "[[My Notes]]",
                "[[README#Usage]]",
                "[[guide#Install steps]]"
            ]
        );
        let click = |key: &str, ctrl: bool| web_document_click(url, key, ctrl);
        assert_eq!(
            click("[[My Notes]]", false),
            Some(Fetch {
                url: "https://example.com/docs/My%20Notes.md".into(),
                new_tab: false,
                fragment: None,
            })
        );
        assert_eq!(
            click("[[guide#Install steps]]", true),
            Some(Fetch {
                url: "https://example.com/docs/guide.md".into(),
                new_tab: true,
                fragment: Some("Install steps".into()),
            })
        );
        assert_eq!(
            click("[[#Usage]]", false),
            Some(InDocument(Some("Usage".into())))
        );
        assert_eq!(
            click("[[README#Usage]]", false),
            Some(InDocument(Some("Usage".into())))
        );
        // A `#fragment` hook is a jump too.
        assert_eq!(
            click("#usage", false),
            Some(InDocument(Some("usage".into())))
        );
        // No local note is looked for, and hovering reads nothing.
        assert!(matches!(
            link_preview_target(&tab, "[[My Notes]]"),
            link_preview::LinkTarget::Unpreviewed
        ));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn web_link_reads_into_the_same_tab_and_back_returns() {
        let root = cli_test_dir("web-same-tab");
        let a = "https://example.com/docs/a.md";
        let b = "https://example.com/docs/b.md";
        let text_a = "# A\n\nSee [B](b.md).\n";
        let text_b = "# B\n\nBack to [[a]].\n\n## Setup\n";

        let mut tab = Tab::from_url(a, text_a, &root);
        let first = tab.id;
        tab.open_web_document(b, text_b.to_owned(), &root);
        assert_eq!(tab.source_url(), Some(b));
        assert_eq!(tab.content, text_b);
        assert_eq!(tab.title(), "b.md");
        assert_eq!(tab.base_uri, "https://example.com/docs/");
        assert_eq!(tab.local_links, ["[[a]]"]);
        assert_ne!(tab.id, first);
        assert!(tab.can_go_back());
        assert_eq!(tab.virtual_docs.len(), 2);

        // Back to the first web document, Forward to the second.
        assert!(tab.navigate_back().unwrap());
        assert_eq!(tab.source_url(), Some(a));
        assert_eq!(tab.content, text_a);
        assert_eq!(tab.id, first);
        assert!(tab.navigate_forward().unwrap());
        assert_eq!(tab.source_url(), Some(b));
        assert_eq!(tab.content, text_b);

        // A third document from the first drops the second from Forward,
        // and its text from memory.
        assert!(tab.navigate_back().unwrap());
        let c = "https://example.com/docs/c.md";
        tab.open_web_document(c, "# C\n".to_owned(), &root);
        assert!(!tab.can_go_forward());
        let kept: Vec<_> = tab
            .virtual_docs
            .iter()
            .filter_map(|doc| doc.url.as_deref())
            .collect();
        assert_eq!(kept, [a, c]);
        assert!(tab.navigate_back().unwrap());
        assert_eq!(tab.content, text_a);

        // The same address again takes the new text and adds no step.
        let steps = tab.history_back.len();
        tab.open_web_document(a, "# A again\n".to_owned(), &root);
        assert_eq!(tab.content, "# A again\n");
        assert_eq!(tab.history_back.len(), steps);
        assert!(
            fs::read_dir(&root).unwrap().next().is_none(),
            "a pseudo file was written"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn fetched_web_documents_land_in_the_tab_clicked_in() {
        use url_fetch::{FetchRequest, FetchTarget, WebLinkAction};
        let base = url_fetch::serve_pages(&[
            (
                "/docs/a.md",
                "# A\n\nSee [B](b.md#setup) and [[Other Note]].\n",
            ),
            ("/docs/b.md", "# B\n\n## Setup\n\nText.\n"),
            ("/docs/Other%20Note.md", "# Other\n"),
        ]);
        let root = cli_test_dir("web-landing");
        let ctx = egui::Context::default();
        let mut fetches = url_fetch::UrlFetches::default();
        let a = format!("{base}/docs/a.md");
        fetches
            .start(FetchRequest::new(&a, FetchTarget::NewTab), &ctx)
            .unwrap();
        let done = url_fetch::wait_for_fetches(&mut fetches, 1);
        let mut tabs = vec![
            Tab::from_url(&a, done[0].result.as_ref().unwrap(), &root),
            Tab::from_url("https://example.com/x.md", "# X\n", &root),
        ];
        assert_eq!(landing_tab(&tabs, 0, FetchTarget::NewTab), None);

        // A plain click on `b.md#setup` in a.md: read into the first tab.
        let Some(WebLinkAction::Fetch {
            url,
            new_tab: false,
            fragment,
        }) = web_document_click(&a, "b.md#setup", false)
        else {
            panic!("b.md is not read into this tab");
        };
        let target = FetchTarget::Tab(tabs[0].id);
        fetches
            .start(
                FetchRequest {
                    url,
                    fragment,
                    target,
                },
                &ctx,
            )
            .unwrap();
        let done = url_fetch::wait_for_fetches(&mut fetches, 1);
        assert_eq!(done[0].target, target);
        // Found while another tab is active too.
        assert_eq!(landing_tab(&tabs, 1, done[0].target), Some(0));
        let index = landing_tab(&tabs, 0, done[0].target).unwrap();
        let tab = &mut tabs[index];
        tab.open_web_document(&done[0].url, done[0].result.clone().unwrap(), &root);
        assert!(apply_fragment_navigation(
            tab,
            done[0].fragment.as_deref().unwrap()
        ));
        assert_eq!(tab.source_url(), Some(format!("{base}/docs/b.md").as_str()));
        assert_eq!(tab.document_title.as_deref(), Some("B"));
        assert!(tab.jumped_header.is_some(), "did not land on Setup");

        // The wikilink of a.md, once Back is there again.
        assert!(tab.navigate_back().unwrap());
        assert_eq!(tab.source_url(), Some(a.as_str()));
        let Some(WebLinkAction::Fetch { url, .. }) =
            web_document_click(&a, "[[Other Note]]", false)
        else {
            panic!("the wikilink is not read into this tab");
        };
        fetches
            .start(FetchRequest::new(&url, FetchTarget::Tab(tab.id)), &ctx)
            .unwrap();
        let done = url_fetch::wait_for_fetches(&mut fetches, 1);
        assert_eq!(done[0].result, Ok("# Other\n".to_owned()));
        // The reader went on meanwhile: no tab shows a.md, so a new tab.
        assert!(tabs[0].navigate_forward().unwrap());
        assert_eq!(landing_tab(&tabs, 0, done[0].target), None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn stdin_tab_resolves_against_its_base_dir_and_stays_in_memory() {
        let root = cli_test_dir("stdin-tab");
        let guide = root.join("guide.md");
        fs::write(&guide, "# Guide").unwrap();
        let markdown = "# Piped\n\nSee [the guide](guide.md).\n\n![logo](logo.png)\n";

        let mut tab = Tab::from_stdin(markdown, &root);
        assert!(tab.is_stdin());
        assert!(!tab.has_file());
        assert_eq!(tab.title(), "stdin");
        assert_eq!(tab.content, markdown);
        assert_eq!(tab.document_title.as_deref(), Some("Piped"));
        assert_eq!(tab.base_uri, format!("file://{}/", root.display()));
        assert_eq!(tab.local_links, vec!["guide.md".to_owned()]);
        assert_eq!(
            tab.resolve_link("guide.md").unwrap(),
            Some(guide.canonicalize().unwrap())
        );

        // Read-only: no Edit mode, nothing saved or reloaded from disk.
        tab.set_edit_mode(true);
        assert!(!tab.is_editing());
        assert!(tab.save_to_disk().is_err());
        tab.reload().unwrap();
        assert_eq!(tab.content, markdown);
        assert!(!root.join(STDIN_DOCUMENT_NAME).exists());

        // Following a link and coming back restores the piped text.
        assert!(tab.navigate_to_link("guide.md").unwrap());
        assert!(!tab.is_stdin());
        assert_eq!(tab.title(), "guide.md");
        tab.set_edit_mode(true);
        assert!(tab.navigate_back().unwrap());
        assert!(tab.is_stdin());
        assert!(!tab.is_editing(), "Back from Edit mode must not edit stdin");
        assert_eq!(tab.content, markdown);
        assert_eq!(tab.title(), "stdin");
        assert!(tab.navigate_forward().unwrap());
        assert_eq!(tab.path, guide.canonicalize().unwrap());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn saved_tab_index_counts_only_saved_tabs() {
        // [stdin, a, b]: b is the second saved tab.
        assert_eq!(saved_tab_index([false, true, true].into_iter(), 2), 1);
        // The active stdin tab selects the next saved tab.
        assert_eq!(saved_tab_index([false, true, true].into_iter(), 0), 0);
        assert_eq!(saved_tab_index([true, false, true].into_iter(), 2), 1);
        assert_eq!(saved_tab_index([true, true, true].into_iter(), 2), 2);
    }

    #[test]
    fn stdin_is_read_like_a_file() {
        assert_eq!(read_markdown(&b"# Piped\n"[..]).unwrap(), "# Piped\n");
        assert_eq!(read_markdown(&b""[..]).unwrap(), "");
        assert_eq!(read_markdown(&b"# T\xff\n"[..]).unwrap(), "# T\u{fffd}\n");
    }

    /// The detached child of `md-viewer -` gets the text through its stdin
    /// pipe. More than a pipe buffer (64 KiB on Linux) makes the write wait
    /// for the reader; every byte must still arrive, followed by EOF.
    #[cfg(unix)]
    #[test]
    fn stdin_hand_off_delivers_more_than_a_pipe_buffer() {
        let root = cli_test_dir("hand-off");
        let received = root.join("received.md");
        let markdown: String = (0..20_000).map(|i| format!("- item {i} ü\n")).collect();
        assert!(markdown.len() > 4 * 65_536);

        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&received).unwrap())
            .spawn()
            .unwrap();
        hand_off_markdown(&mut child, &markdown).unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(fs::read_to_string(&received).unwrap(), markdown);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn capped_content_width_uses_optimal_width() {
        assert_eq!(content_default_width(false), Some(600));
    }

    #[test]
    fn full_width_content_uses_available_width() {
        assert_eq!(content_default_width(true), None);
    }

    #[test]
    fn capped_content_applies_the_same_limit_to_tables() {
        assert_eq!(content_width_limit(false, 900.0), 600);
        assert_eq!(content_width_limit(false, 480.0), 480);
    }

    #[test]
    fn full_width_tables_use_the_available_content_width() {
        assert_eq!(content_width_limit(true, 900.0), 900);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn empty_folder_picker_output_means_cancelled() {
        assert_eq!(path_from_picker_output(Vec::new()), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn folder_picker_output_preserves_path_bytes() {
        let bytes = b"/tmp/example folder".to_vec();
        assert_eq!(
            path_from_picker_output(bytes),
            Some(PathBuf::from("/tmp/example folder"))
        );
    }

    #[test]
    fn a_pending_search_jump_reveals_waits_locates_or_stops() {
        let jump = PendingSearchJump {
            source_start: 900,
            line_number: 40,
            located: false,
        };
        let located = PendingSearchJump {
            located: true,
            ..jump
        };
        // Recorded: reveal it, whatever else is known.
        assert_eq!(
            resolve_search_jump(jump, Some(1200.0), Some(500), None),
            SearchJumpStep::Reveal(1200.0)
        );
        assert_eq!(
            resolve_search_jump(located, Some(1200.0), None, Some(1100.0)),
            SearchJumpStep::Reveal(1200.0)
        );
        // Not recorded and not measured that far: keep measuring.
        assert_eq!(
            resolve_search_jump(jump, None, Some(500), None),
            SearchJumpStep::Wait
        );
        assert_eq!(
            resolve_search_jump(jump, None, Some(900), None),
            SearchJumpStep::Wait
        );
        // Measured, but not laid out this frame: go to its block first.
        assert_eq!(
            resolve_search_jump(jump, None, Some(901), Some(1100.0)),
            SearchJumpStep::Locate(1100.0)
        );
        assert_eq!(
            resolve_search_jump(jump, None, None, Some(1100.0)),
            SearchJumpStep::Locate(1100.0)
        );
        // Its block was brought into view and it still has no position: a
        // match with nothing to draw must not leave the jump pending.
        assert_eq!(
            resolve_search_jump(located, None, None, Some(1100.0)),
            SearchJumpStep::Stop
        );
        // No measured layout at all: estimate.
        assert_eq!(
            resolve_search_jump(jump, None, None, None),
            SearchJumpStep::Estimate
        );
    }

    #[test]
    fn a_search_jump_measures_toward_its_match_instead_of_guessing() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-130-search-jump-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("long.md");
        fs::write(&document, "# Title\n\ntext\n\n## Far Away\n\nthe needle\n").unwrap();
        let mut tab = Tab::new(document).unwrap();
        // As after a first frame: a measured height exists, but the match
        // has no recorded position yet.
        tab.last_content_height = 50_000.0;
        tab.last_viewport_height = 800.0;
        tab.rebuild_search("needle", SearchOptions::default());
        let needle = tab.content.find("needle").unwrap();

        tab.start_search_jump(0);
        assert_eq!(
            tab.pending_scroll_offset, None,
            "jumping to a line-ratio estimate first asks for an offset the \
             renderer can only honour by laying out the whole document"
        );
        assert_eq!(
            tab.pending_search_jump,
            Some(PendingSearchJump {
                source_start: needle,
                line_number: 7,
                located: false,
            })
        );

        // An index past the matches arms nothing.
        tab.pending_search_jump = None;
        tab.start_search_jump(1);
        assert_eq!(tab.pending_search_jump, None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn find_matches_skips_details_tags_but_not_their_summary_or_body() {
        let content =
            "<details>\n<summary>Details about details</summary>\n\nThe details body.\n\n</details>\n";
        let (_, _, hidden) = parse_document(content, Path::new("/docs/doc.md"));
        let found: Vec<&str> = find_matches(content, "details", &hidden)
            .iter()
            .map(|m| &content[m.byte_start..m.byte_end])
            .collect();
        // Two in the summary and one in the body; the tags' two are hidden.
        assert_eq!(found, ["Details", "details", "details"]);
        assert!(find_matches(content, "summary", &hidden).is_empty());
        // Without the spans the tags count.
        assert_eq!(find_matches(content, "details", &[]).len(), 5);
    }

    #[test]
    fn find_matches_skips_details_tags_inside_list_items_and_quotes() {
        // Devlog 164: regions inside a list item and a quote.
        let content = "- Step\n  <details>\n  <summary>Details in item</summary>\n\n  Item details body.\n\n  </details>\n\n> <details>\n> <summary>Details in quote</summary>\n>\n> Quote details body.\n>\n> </details>\n";
        let (_, _, hidden) = parse_document(content, Path::new("/docs/doc.md"));
        let found = find_matches(content, "details", &hidden);
        // Summary and body of each; the four `details` tags are hidden.
        assert_eq!(found.len(), 4);
        assert!(find_matches(content, "summary", &hidden).is_empty());
        assert_eq!(find_matches(content, "details", &[]).len(), 8);
    }

    /// The matched texts of `query` in `content` with `options`.
    fn found_texts<'a>(content: &'a str, query: &str, options: SearchOptions) -> Vec<&'a str> {
        find_matches_with(content, query, options, &[])
            .iter()
            .map(|m| &content[m.byte_start..m.byte_end])
            .collect()
    }

    #[test]
    fn match_case_keeps_letters_as_typed() {
        let content = "Rust rust RUST";
        let case = SearchOptions {
            case_sensitive: true,
            ..Default::default()
        };
        assert_eq!(
            found_texts(content, "rust", SearchOptions::default()).len(),
            3
        );
        assert_eq!(found_texts(content, "rust", case), ["rust"]);
        assert_eq!(found_texts(content, "RUST", case), ["RUST"]);
    }

    #[test]
    fn whole_word_needs_no_word_character_either_side() {
        let content = "cat catalog bobcat cat_x (cat) café-cat écat";
        let word = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        let found = find_matches_with(content, "cat", word, &[]);
        let starts: Vec<usize> = found.iter().map(|m| m.byte_start).collect();
        // "cat", "(cat)", "café-cat": a hyphen ends a word; `é` before "cat"
        // is a letter, and `_` joins.
        let expected: Vec<usize> = vec![
            0,
            content.find("(cat)").unwrap() + 1,
            content.find("-cat").unwrap() + 1,
        ];
        assert_eq!(starts, expected);
    }

    #[test]
    fn a_regex_matches_and_folds_case_unless_asked() {
        let content = "error: E42\nError: e7\nwarning: W1";
        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        assert_eq!(found_texts(content, r"e\d+", regex), ["E42", "e7"]);
        let both = SearchOptions {
            regex: true,
            case_sensitive: true,
            ..Default::default()
        };
        assert_eq!(found_texts(content, r"e\d+", both), ["e7"]);
        // Unicode folding in a regex: É finds é.
        assert_eq!(found_texts("café CAFÉ", "café", regex), ["café", "CAFÉ"]);
    }

    #[test]
    fn regex_and_whole_word_combine() {
        let all = SearchOptions {
            regex: true,
            whole_word: true,
            case_sensitive: false,
        };
        assert_eq!(found_texts("v1 v22 xv3 v4x", r"v\d+", all), ["v1", "v22"]);
    }

    #[test]
    fn an_invalid_regex_finds_nothing_and_says_why() {
        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        assert!(find_matches_with("a (b", "(b", regex, &[]).is_empty());
        assert!(matches!(search_regex("(b", regex), Some(Err(_))));
        assert!(matches!(search_regex("b", regex), Some(Ok(_))));
        // A literal query is no pattern: no error, and "(b" is found.
        assert!(search_regex("(b", SearchOptions::default()).is_none());
        assert_eq!(found_texts("a (b", "(b", SearchOptions::default()), ["(b"]);
    }

    #[test]
    fn a_regex_never_reports_an_empty_match_or_one_across_a_line() {
        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        assert!(find_matches_with("abc", "x*", regex, &[]).is_empty());
        // A paragraph wrapped in the source: "two\nwords" is shown on one
        // line but lies across a source line break, which is never a match.
        let content = "Some two\nwords here.";
        assert!(found_texts(content, r"two\swords", regex).is_empty());
        assert_eq!(found_texts(content, "two", regex), ["two"]);
        assert_eq!(found_texts(content, "words", regex), ["words"]);
    }

    #[test]
    fn options_still_skip_link_urls_and_hidden_spans() {
        let content = "[cat](cat.md) cat";
        let all = SearchOptions {
            regex: true,
            whole_word: true,
            case_sensitive: true,
        };
        let found = find_matches_with(content, "cat", all, &[]);
        let starts: Vec<usize> = found.iter().map(|m| m.byte_start).collect();
        assert_eq!(starts, vec![1, 14], "the URL's `cat` is skipped");
        let hidden = std::slice::from_ref(&(14..17));
        assert_eq!(find_matches_with(content, "cat", all, hidden).len(), 1);
    }

    #[test]
    fn alt_letters_toggle_the_find_options() {
        let mut search = SearchState::default();
        assert!(search.toggle_option(egui::Key::C));
        assert!(search.toggle_option(egui::Key::W));
        assert!(search.toggle_option(egui::Key::R));
        assert_eq!(
            search.options(),
            SearchOptions {
                case_sensitive: true,
                whole_word: true,
                regex: true
            }
        );
        assert!(!search.toggle_option(egui::Key::X));
        assert!(search.toggle_option(egui::Key::R));
        assert!(!search.options().regex);
    }

    #[test]
    fn find_matches_empty_query_returns_none() {
        assert_eq!(find_matches("hello world", "", &[]), vec![]);
    }

    #[test]
    fn find_matches_empty_content_returns_none() {
        assert_eq!(find_matches("", "hello", &[]), vec![]);
    }

    #[test]
    fn find_matches_single_ascii() {
        let m = find_matches("hello world", "world", &[]);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].byte_start, 6);
        assert_eq!(m[0].byte_end, 11);
        assert_eq!(m[0].line_number, 1);
    }

    #[test]
    fn find_matches_case_insensitive_ascii() {
        let m = find_matches("Hello WORLD", "world", &[]);
        assert_eq!(m.len(), 1);
        assert_eq!(&"Hello WORLD"[m[0].byte_start..m[0].byte_end], "WORLD");
    }

    #[test]
    fn find_matches_multiple_per_line() {
        // "foo bar foo baz foo" → 3 matches, all on line 1
        let m = find_matches("foo bar foo baz foo", "foo", &[]);
        assert_eq!(m.len(), 3);
        assert!(m.iter().all(|sm| sm.line_number == 1));
        let starts: Vec<_> = m.iter().map(|sm| sm.byte_start).collect();
        assert_eq!(starts, vec![0, 8, 16]);
    }

    #[test]
    fn find_matches_line_numbers_one_based() {
        let content = "first line\nsecond match here\nthird\nmatch on four";
        let m = find_matches(content, "match", &[]);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].line_number, 2);
        assert_eq!(m[1].line_number, 4);
    }

    #[test]
    fn find_matches_preserves_byte_offsets_with_utf8() {
        // "café résumé naïve" — each accented char is 2 bytes in UTF-8
        let content = "café résumé naïve";
        let m = find_matches(content, "café", &[]);
        assert_eq!(m.len(), 1);
        // Confirm byte range slices back to the original substring
        assert_eq!(&content[m[0].byte_start..m[0].byte_end], "café");
    }

    #[test]
    fn find_matches_skips_cross_newline_matches() {
        // Query "oo\nb" theoretically spans two lines — should not be reported
        let content = "foo\nbar";
        let m = find_matches(content, "oo\nb", &[]);
        assert_eq!(m, vec![]);
    }

    #[test]
    fn find_matches_overlapping_uses_match_indices_semantics() {
        // str::match_indices does NOT overlap matches: "aaaa" / "aa" → [0, 2]
        let m = find_matches("aaaa", "aa", &[]);
        let starts: Vec<_> = m.iter().map(|sm| sm.byte_start).collect();
        assert_eq!(starts, vec![0, 2]);
    }

    #[test]
    fn find_matches_skips_image_alt_text() {
        // Image alt text isn't visibly rendered (used only as hover/screen-reader text).
        // A match inside the alt portion of `![alt](url)` would have no visible target
        // for highlighting/scrolling — exclude it.
        let content = "See ![Syntax docs](pic.png) and the syntax guide.";
        let m = find_matches(content, "syntax", &[]);
        let starts: Vec<_> = m.iter().map(|sm| sm.byte_start).collect();
        assert_eq!(m.len(), 1, "got {:?}", m);
        // The surviving match is "syntax" in "the syntax guide", not "Syntax" in alt
        assert_eq!(&content[starts[0]..starts[0] + 6], "syntax");
    }

    #[test]
    fn find_matches_skips_image_url() {
        // Image URL isn't visibly rendered — exclude matches inside.
        let content = "![ok](path/syntax.png) more text";
        let m = find_matches(content, "syntax", &[]);
        assert_eq!(m.len(), 0, "URL match should be filtered: {:?}", m);
    }

    #[test]
    fn find_matches_skips_link_url_keeps_link_text() {
        // Link text IS rendered (visible clickable text). Link URL is not.
        let content = "Click [syntax docs](https://example.com/syntax.html) here";
        let m = find_matches(content, "syntax", &[]);
        // Two raw matches: "syntax" in link text (visible) + "syntax" in URL (invisible)
        assert_eq!(m.len(), 1, "should keep link text, drop URL: {:?}", m);
        let s = m[0].byte_start;
        // The kept match is "syntax" in "[syntax docs]" (visible link text)
        assert_eq!(&content[s..s + 6], "syntax");
        // And it's the FIRST occurrence (inside the brackets), not the URL one
        assert!(s < content.find("https").unwrap());
    }

    #[test]
    fn find_matches_multiple_alt_text_images() {
        let content = "![a one](u.png) one ![two two](w.png) two";
        let m = find_matches(content, "one", &[]);
        let starts: Vec<_> = m.iter().map(|sm| sm.byte_start).collect();
        // Two raw "one" matches in alt + 1 in visible text → only 1 survives
        assert_eq!(m.len(), 1);
        assert_eq!(&content[starts[0]..starts[0] + 3], "one");

        let m2 = find_matches(content, "two", &[]);
        // Two raw "two" matches in alt + 1 in visible text → only 1 survives
        assert_eq!(m2.len(), 1);
    }

    #[test]
    fn shortcode_search_range_uses_raw_source_bytes() {
        let content = "before :pushpin: after";
        let matches = find_matches(content, ":pushpin:", &[]);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].byte_start, 7);
        assert_eq!(matches[0].byte_end, 16);
        assert_eq!(
            &content[matches[0].byte_start..matches[0].byte_end],
            ":pushpin:"
        );
    }

    #[test]
    fn rendered_emoji_does_not_match_shortcode_only_source() {
        assert!(find_matches("before :pushpin: after", "📌", &[]).is_empty());
    }

    #[test]
    fn literal_unicode_emoji_still_matches_raw_source() {
        let matches = find_matches("before 📌 after", "📌", &[]);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].byte_start, 7);
        assert_eq!(matches[0].byte_end, 11);
    }

    /// Characterization table for issue #141: one place that says what a
    /// Markdown destination resolves to.
    ///
    /// #188 landed this as a *baseline*, with rows marked `#141-N` recording
    /// behavior that contradicted the semantics the issue proposes. Those rows
    /// are the ones this change flips, and the markers now name what was
    /// decided rather than what was merely observed.
    #[test]
    #[cfg(unix)]
    fn local_destination_resolution_is_characterized_for_every_uri_shape() {
        let dir = Path::new("/base/doc");
        // (destination, is_local_markdown_link, resolve_local_link_path)
        // Err(()) = reports rather than resolving; Ok(None) = nothing to open.
        // One row: the destination, whether the gate accepts it, and what the
        // resolver answers.
        type Row<'a> = (&'a str, bool, Result<Option<&'a str>, ()>);
        let table: &[Row<'_>] = &[
            // 1. relative destinations resolve against the containing document
            ("guide.md", true, Ok(Some("/base/doc/guide.md"))),
            ("sub/guide.md", true, Ok(Some("/base/doc/sub/guide.md"))),
            ("../up.md", true, Ok(Some("/base/doc/../up.md"))),
            // 2. a fragment selects the document; the anchor is dropped
            ("guide.md#section", true, Ok(Some("/base/doc/guide.md"))),
            // #141-2 DECIDED: a query string is stripped like a fragment, and
            // the gate agrees because it tests the extension of the stripped
            // spelling. Before, the gate rejected `md?v=2` while the resolver
            // put `?v=2` into the file name.
            ("guide.md?v=2", true, Ok(Some("/base/doc/guide.md"))),
            ("guide.md?v=2#s", true, Ok(Some("/base/doc/guide.md"))),
            // 3. percent escapes are decoded exactly once
            ("a%20b.md", true, Ok(Some("/base/doc/a b.md"))),
            ("100%25.md", true, Ok(Some("/base/doc/100%.md"))),
            ("bad%zz.md", true, Ok(Some("/base/doc/bad%zz.md"))),
            // an unencoded `#` delimits a fragment, `%23` is a literal
            // character — a relative destination and a file:// URI agree on
            // both, which RFC 3986 requires
            ("a%23b.md", true, Ok(Some("/base/doc/a#b.md"))),
            (
                "file:///base/doc/a%23b.md",
                true,
                Ok(Some("/base/doc/a#b.md")),
            ),
            // `a#b.md` names the file `a` with fragment `b.md`, so it is
            // correctly not a Markdown link and correctly resolves to `a`
            ("a#b.md", false, Ok(Some("/base/doc/a"))),
            // #141-5 DECIDED: a destination that does not decode to UTF-8 is
            // reported instead of resolving to nothing. It still passes the
            // gate, because passing is what makes the error reachable.
            ("bad%FF.md", true, Err(())),
            // 4. platform paths
            ("/abs/guide.md", true, Ok(Some("/abs/guide.md"))),
            ("file:///tmp/guide.md", true, Ok(Some("/tmp/guide.md"))),
            (
                "file://localhost/tmp/guide.md",
                true,
                Ok(Some("/tmp/guide.md")),
            ),
            ("file://server/share/guide.md", false, Ok(None)),
            ("C:/tmp/guide.md", false, Ok(None)),
            // 8. other schemes stay external and are never reinterpreted
            ("https://example.com/guide.md", false, Ok(None)),
            ("http://example.com/guide.md", false, Ok(None)),
            ("data:text/plain,x", false, Ok(None)),
            ("mailto:a@b.c", false, Ok(None)),
            ("weird+scheme:guide.md", false, Ok(None)),
            // #141-8 DECIDED: a protocol-relative URL is external. It carries
            // no scheme, so it used to be read as an absolute filesystem path
            // and was even classified as a local Markdown link.
            ("//evil.com/guide.md", false, Ok(None)),
            // #141 DECIDED: nothing left to name a file with is external,
            // rather than resolving to the containing directory.
            ("#section", false, Ok(None)),
            ("", false, Ok(None)),
            ("?v=2", false, Ok(None)),
        ];

        for (destination, expect_local, expect_resolved) in table {
            assert_eq!(
                is_local_markdown_link(destination),
                *expect_local,
                "is_local_markdown_link({destination:?})"
            );
            let resolved = resolve_local_link_path(destination, dir)
                .map(|path| path.map(|p| p.display().to_string()))
                .map_err(|_| ());
            assert_eq!(
                resolved,
                expect_resolved.map(|p| p.map(str::to_owned)),
                "resolve_local_link_path({destination:?})"
            );
        }
    }

    /// Windows companion to the table above (#141 point 4). Drive-letter,
    /// UNC and `file://host` destinations only mean something on Windows, so
    /// they are characterized where `Path` and `Url::to_file_path` actually
    /// apply Windows rules. Like #188 this pins current behavior rather than
    /// changing it; every mismatch is reported at once, so one CI run shows
    /// the whole Windows answer.
    #[test]
    #[cfg(windows)]
    fn local_destination_resolution_is_characterized_on_windows() {
        let dir = Path::new(r"C:\base\doc");
        type Row<'a> = (&'a str, bool, Result<Option<&'a str>, ()>);
        let table: &[Row<'_>] = &[
            // relative destinations, either separator, join the document dir
            ("guide.md", true, Ok(Some(r"C:\base\doc\guide.md"))),
            (r"sub\guide.md", true, Ok(Some(r"C:\base\doc\sub\guide.md"))),
            ("sub/guide.md", true, Ok(Some(r"C:\base\doc\sub/guide.md"))),
            // a drive letter is a path, not a one-letter URI scheme
            (r"C:\docs\guide.md", true, Ok(Some(r"C:\docs\guide.md"))),
            ("C:/docs/guide.md", true, Ok(Some("C:/docs/guide.md"))),
            // file:// URIs convert through Url::to_file_path
            (
                "file:///C:/docs/guide.md",
                true,
                Ok(Some(r"C:\docs\guide.md")),
            ),
            (
                "file:///C:/docs/a%20b.md",
                true,
                Ok(Some(r"C:\docs\a b.md")),
            ),
            // UNC: a backslash share path is absolute; a file URI with a host
            // names the same share on Windows (on Unix it is external)
            (
                r"\\server\share\guide.md",
                true,
                Ok(Some(r"\\server\share\guide.md")),
            ),
            (
                "file://server/share/guide.md",
                true,
                Ok(Some(r"\\server\share\guide.md")),
            ),
            // the scheme boundary holds on Windows too
            ("//evil.com/guide.md", false, Ok(None)),
            ("https://example.com/guide.md", false, Ok(None)),
            ("data:text/plain,x.md", false, Ok(None)),
        ];

        let mut mismatches = Vec::new();
        for (destination, expect_local, expect_resolved) in table {
            let local = is_local_markdown_link(destination);
            let resolved = resolve_local_link_path(destination, dir)
                .map(|path| path.map(|p| p.display().to_string()))
                .map_err(|_| ());
            let expected = expect_resolved.map(|p| p.map(str::to_owned));
            if local != *expect_local || resolved != expected {
                mismatches.push(format!(
                    "{destination:?}: local={local} (want {expect_local}), \
                     resolved={resolved:?} (want {expected:?})"
                ));
            }
        }
        assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
    }

    /// The invariant that closes the dead-click class: whatever the gate lets
    /// through must be something the resolver either turns into a path or
    /// complains about. It must never answer "nothing to open", because such a
    /// destination renders as an internal link and then does nothing at all
    /// when clicked — the state #188 pinned for `bad%FF.md`.
    ///
    /// This replaces #188's `…disagree_on_four_shapes`, which asserted the two
    /// functions *did* disagree and told its reader to drop the row once #141
    /// decided. They now share one `classify_destination`, so the disagreement
    /// is unrepresentable rather than merely fixed.
    #[test]
    #[cfg(unix)]
    fn nothing_the_gate_accepts_can_resolve_to_silence() {
        let dir = Path::new("/base/doc");
        for destination in [
            "guide.md",
            "guide.md?v=2",
            "guide.md#section",
            "a%20b.md",
            "100%25.md",
            "bad%zz.md",
            "bad%FF.md",
            "/abs/guide.md",
            "file:///tmp/guide.md",
            "file://localhost/tmp/guide.md",
            "a%23b.md",
            "",
            "#section",
            "//evil.com/guide.md",
        ] {
            if !is_local_markdown_link(destination) {
                continue;
            }
            match resolve_local_link_path(destination, dir) {
                Ok(Some(_)) | Err(_) => {}
                Ok(None) => panic!(
                    "{destination:?} passes the gate but resolves to nothing: it \
                     would render as an internal link and do nothing on click"
                ),
            }
        }
    }

    #[test]
    fn shared_resolver_keeps_absolute_paths_and_literal_percent_names() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-141-edges-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let home = root.join("home.md");
        let abs = root.join("absolute.md");
        // `%` not followed by two hex digits is not an escape and must survive.
        let literal = root.join("100%done.md");
        fs::write(&home, "# Home").unwrap();
        fs::write(&abs, "# Abs").unwrap();
        fs::write(&literal, "# Literal").unwrap();

        let mut tab = Tab::new(home.clone()).unwrap();

        let abs_link = abs.to_string_lossy().to_string();
        assert!(tab.navigate_to_link(&abs_link).unwrap(), "absolute path");
        assert_eq!(tab.path, abs.canonicalize().unwrap());

        assert!(
            tab.navigate_to_link("100%done.md").unwrap(),
            "literal percent"
        );
        assert_eq!(tab.path, literal.canonicalize().unwrap());

        // an anchor-only destination is still not a path
        assert!(!tab.navigate_to_link("#section").unwrap());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn plain_click_and_ctrl_click_resolve_the_same_link_identically() {
        // #141: `resolve_link` (ctrl+click) and `navigate_to_link` (plain click)
        // must resolve a destination identically. #78 taught percent-decoding
        // and `file://` to the former only, so an encoded space opened in a new
        // tab on ctrl+click and silently did nothing on a plain click.
        let root = std::env::temp_dir().join(format!(
            "md-viewer-141-baseline-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let spaced = root.join("docs with spaces");
        fs::create_dir_all(&spaced).unwrap();
        let home = root.join("home.md");
        let guide = spaced.join("guide.md");
        fs::write(&home, "# Home").unwrap();
        fs::write(&guide, "# Guide").unwrap();

        let mut tab = Tab::new(home.clone()).unwrap();
        let encoded = "docs%20with%20spaces/guide.md";

        // ctrl+click path: decodes, resolves
        assert_eq!(
            tab.resolve_link(encoded).unwrap(),
            Some(guide.canonicalize().unwrap()),
            "resolve_link should decode percent escapes"
        );

        // plain-click path must reach the same file
        assert!(
            tab.navigate_to_link(encoded).unwrap(),
            "navigate_to_link must decode percent escapes too"
        );
        assert_eq!(tab.path, guide.canonicalize().unwrap());
        assert!(tab.navigate_to_path(&home).unwrap());

        // same divergence for file:// destinations
        // Build the URI with `Url::from_file_path`, not `format!("file://{}")`:
        // on Windows `canonicalize` returns a verbatim `\\?\C:\…` path and the
        // space stays unencoded, so a pasted string is not a valid file URI
        // there (it failed the first time this test ran on windows-latest).
        let uri = url::Url::from_file_path(guide.canonicalize().unwrap())
            .unwrap()
            .to_string();
        assert_eq!(
            tab.resolve_link(&uri).unwrap(),
            Some(guide.canonicalize().unwrap()),
            "resolve_link should accept file:// URIs"
        );
        assert!(
            tab.navigate_to_link(&uri).unwrap(),
            "navigate_to_link must accept file:// URIs too"
        );
        assert_eq!(tab.path, guide.canonicalize().unwrap());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn slugify_heading_matches_github_anchor_conventions() {
        let cases = [
            ("Hello World", "hello-world"),
            ("Settings & Config", "settings--config"),
            ("C++ & Rust?", "c--rust"),
            ("42. The Meta", "42-the-meta"),
            // Each space becomes its own hyphen; existing hyphens are kept.
            ("A -- B_c", "a----b_c"),
            ("Ünïcode Tïtle", "ünïcode-tïtle"),
        ];
        for (title, expected) in cases {
            assert_eq!(
                heading_slug::heading_slug(title),
                expected,
                "slug of {title:?} must match the GitHub anchor convention"
            );
        }
    }

    #[test]
    fn find_fragment_target_prefers_document_title_then_outline_order() {
        let headers = vec![
            Header {
                level: 2,
                title: "Installation".to_owned(),
                source_start: 10,
                line_number: 4,
                section: 10..90,
                anchor: String::new(),
            },
            Header {
                level: 2,
                title: "Settings & Config".to_owned(),
                source_start: 90,
                line_number: 20,
                section: 90..120,
                anchor: String::new(),
            },
        ];

        // Slug semantics: case, punctuation and spacing differences all
        // collapse to the same anchor.
        assert!(matches!(
            find_fragment_target(Some("My Manual"), &headers, "installation"),
            FragmentTarget::Header(_)
        ));
        assert!(matches!(
            find_fragment_target(Some("My Manual"), &headers, "settings--config"),
            FragmentTarget::Header(_)
        ));

        // The first h1 is excluded from the outline but is still the page's
        // primary anchor; it navigates to the top.
        assert!(matches!(
            find_fragment_target(Some("My Manual"), &headers, "my-manual"),
            FragmentTarget::DocumentTop
        ));

        // An unmatched or empty fragment is a no-op, not an error.
        assert!(matches!(
            find_fragment_target(Some("My Manual"), &headers, "no-such-section"),
            FragmentTarget::Missing
        ));
        assert!(matches!(
            find_fragment_target(Some("My Manual"), &headers, "#"),
            FragmentTarget::Missing
        ));
    }

    /// A document whose headings repeat, carry code, a footnote, an explicit
    /// id and Unicode: the cases where anchors could drift apart.
    const ANCHOR_DOC: &str = "# Guide\n\n## Setup\n\ntext\n\n## Setup\n\n### Setup\n\n\
## The `cfg` file[^n]\n\n## Custom {#own-id}\n\n## Ünïcode Tïtle\n\n## 日本語\n\n\
## C++ & Rust?\n\n[^n]: A note.\n";

    #[test]
    fn outline_anchors_match_the_html_exports_ids() {
        let parsed = parse_headers(ANCHOR_DOC);
        let anchors: Vec<&str> = parsed
            .outline_headers
            .iter()
            .map(|h| h.anchor.as_str())
            .collect();
        let events: Vec<pulldown_cmark::Event> =
            pulldown_cmark::Parser::new_ext(ANCHOR_DOC, pulldown_cmark::Options::all()).collect();
        let exported: Vec<String> = export_html::heading_ids(&events)
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(anchors, exported);
        assert_eq!(
            anchors,
            [
                "guide",
                "setup",
                "setup-1",
                "setup-2",
                "the-cfg-file",
                "own-id",
                "ünïcode-tïtle",
                "日本語",
                "c--rust",
            ]
        );
    }

    #[test]
    fn a_repeated_headings_anchor_reaches_that_heading() {
        let parsed = parse_headers(ANCHOR_DOC);
        let headers = &parsed.outline_headers;
        let target = |fragment| match find_fragment_target(None, headers, fragment) {
            FragmentTarget::Header(header) => Some(header.source_start),
            _ => None,
        };
        // The second and third "Setup", not the first.
        assert_eq!(target("setup-1"), Some(headers[2].source_start));
        assert_eq!(target("setup-2"), Some(headers[3].source_start));
        assert_eq!(target("setup"), Some(headers[1].source_start));
        // An explicit id, and the slug its text would have had.
        assert_eq!(target("own-id"), Some(headers[5].source_start));
        assert_eq!(target("custom"), Some(headers[5].source_start));
        assert_eq!(target("日本語"), Some(headers[7].source_start));
        assert_eq!(target("Ünïcode Tïtle"), Some(headers[6].source_start));
        assert!(target("setup-9").is_none());
    }

    #[test]
    fn a_copied_heading_link_navigates_back_to_its_heading() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-188-heading-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("guide.md");
        fs::write(&document, ANCHOR_DOC).unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        for index in 1..tab.outline_headers.len() {
            let link = tab.heading_link(index, false).unwrap();
            let fragment = link.strip_prefix('#').unwrap();
            assert!(apply_fragment_navigation(&mut tab, fragment), "{link}");
            assert_eq!(
                tab.jumped_header.as_ref().map(|j| j.index),
                Some(index),
                "{link} lands on its own heading"
            );
        }
        let with_file = tab.heading_link(2, true).unwrap();
        assert_eq!(with_file, format!("{}#setup-1", tab.path.display()));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_heading_link_with_a_spaced_path_is_bracketed() {
        assert_eq!(heading_link_text(Path::new("/a/b.md"), "x", false), "#x");
        assert_eq!(
            heading_link_text(Path::new("/a/b.md"), "x", true),
            "/a/b.md#x"
        );
        assert_eq!(
            heading_link_text(Path::new("/my docs/b.md"), "x", true),
            "</my docs/b.md#x>"
        );
    }

    #[test]
    fn same_document_fragment_scrolls_and_is_a_back_step() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-141-same-doc-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("single.md");
        fs::write(&document, "# Title\n\ntext\n\n## A Section\n\ntext\n").unwrap();

        let mut tab = Tab::new(document.clone()).unwrap();
        let original_path = tab.path.clone();

        assert!(
            tab.navigate_to_link("#a-section").unwrap(),
            "a matching same-document fragment must navigate"
        );
        assert_eq!(
            tab.path, original_path,
            "same-document navigation stays put"
        );
        // A jump within the document is a Back step to where it left
        // (devlog 192): here the top.
        assert_eq!(
            tab.history_back,
            [HistoryEntry {
                path: original_path.clone(),
                place: None
            }],
            "Back returns to where the jump left"
        );
        assert!(
            tab.pending_header_jump.is_some() || tab.pending_scroll_offset.is_some(),
            "the click must schedule the scroll"
        );

        // An unmatched fragment does nothing at all — no navigation, and the
        // scroll scheduled by the earlier match is left alone.
        let key_before = tab.pending_header_jump;
        assert!(!tab.navigate_to_link("#no-such-anchor").unwrap());
        assert_eq!(tab.pending_header_jump, key_before);
        assert_eq!(tab.path, original_path);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_pending_heading_jump_waits_scrolls_or_falls_back() {
        // Recorded: scroll 50 pt above it, never above the top.
        assert_eq!(
            resolve_header_jump(Some(1200.0), Some(100), 900),
            HeaderJumpStep::ScrollTo(1150.0)
        );
        assert_eq!(
            resolve_header_jump(Some(20.0), None, 0),
            HeaderJumpStep::ScrollTo(0.0)
        );
        // Not recorded and not measured that far: keep measuring.
        assert_eq!(
            resolve_header_jump(None, Some(500), 900),
            HeaderJumpStep::Wait
        );
        assert_eq!(
            resolve_header_jump(None, Some(900), 900),
            HeaderJumpStep::Wait
        );
        // Measured past it, or completely, without a position: estimate, so
        // a heading that never records cannot leave the jump pending.
        assert_eq!(
            resolve_header_jump(None, Some(901), 900),
            HeaderJumpStep::Estimate
        );
        assert_eq!(
            resolve_header_jump(None, None, 900),
            HeaderJumpStep::Estimate
        );
    }

    /// `active_heading` in a 600 pt pane on a 5000 pt document, with a 60 pt
    /// bottom slack.
    fn active_at(positions: &[Option<f32>], offset: f32) -> ActiveHeading {
        active_heading(
            positions.len(),
            |i| positions[i],
            offset,
            600.0,
            5000.0,
            60.0,
        )
    }

    #[test]
    fn the_active_heading_is_the_last_one_past_the_reading_line() {
        let positions = [Some(300.0), Some(900.0), Some(1500.0), Some(2600.0)];
        // Above the first heading nothing is active.
        assert_eq!(active_at(&positions, 0.0), ActiveHeading::BeforeFirst);
        // A heading exactly on the reading line is active; a little lower
        // it is not.
        let line = OUTLINE_READING_LINE;
        assert_eq!(active_at(&positions, 300.0 - line), ActiveHeading::At(0));
        assert_eq!(
            active_at(&positions, 299.0 - line),
            ActiveHeading::BeforeFirst
        );
        assert_eq!(active_at(&positions, 899.5 - line), ActiveHeading::At(0));
        assert_eq!(active_at(&positions, 900.0 - line), ActiveHeading::At(1));
        // Anywhere inside a section.
        assert_eq!(active_at(&positions, 2000.0), ActiveHeading::At(2));
    }

    #[test]
    fn a_heading_jump_makes_its_heading_active() {
        // A title, a paragraph, then empty sections: headings 45.5 pt apart,
        // the closest two headings get at 16 px text.
        let positions: Vec<Option<f32>> = std::iter::once(Some(24.8))
            .chain((0..40).map(|i| Some(125.4 + i as f32 * 45.5)))
            .collect();
        for (index, y) in positions.iter().enumerate() {
            let HeaderJumpStep::ScrollTo(offset) = resolve_header_jump(*y, None, 0) else {
                panic!("a recorded heading scrolls");
            };
            assert_eq!(active_at(&positions, offset), ActiveHeading::At(index));
            // A viewport slice that starts at a heading block draws the
            // headings after it 10.9 pt lower than measured (devlog 145).
            let drifted: Vec<Option<f32>> = positions.iter().map(|y| y.map(|y| y + 10.9)).collect();
            assert_eq!(active_at(&drifted, offset), ActiveHeading::At(index));
        }
    }

    #[test]
    fn at_the_bottom_the_last_heading_in_view_is_active() {
        // The scroll range of the 5000 pt document ends at 4400.
        let positions = [Some(100.0), Some(4300.0), Some(4700.0), Some(4900.0)];
        // Short of the bottom the reading line decides.
        assert_eq!(active_at(&positions, 4300.0), ActiveHeading::At(1));
        // At the bottom: the last heading whose top is in view, also within
        // the slack, where a jump that stopped at the measured bottom ends.
        assert_eq!(active_at(&positions, 4400.0), ActiveHeading::At(3));
        assert_eq!(active_at(&positions, 4341.0), ActiveHeading::At(3));
        // A document that scrolls less than the slack starts at its top.
        let short = [Some(20.0), Some(300.0)];
        let short_at = |offset| active_heading(2, |i| short[i], offset, 600.0, 640.0, 60.0);
        assert_eq!(short_at(0.0), ActiveHeading::At(0));
        assert_eq!(short_at(40.0), ActiveHeading::At(1));
        // One that does not scroll at all keeps the reading line.
        assert_eq!(
            active_heading(2, |i| short[i], 0.0, 600.0, 500.0, 60.0),
            ActiveHeading::At(0)
        );
    }

    #[test]
    fn unmeasured_headings_are_ignored_and_unknown_positions_keep_the_highlight() {
        let view = |measured, positions: &[Option<f32>], offset| {
            active_heading(measured, |i| positions[i], offset, 600.0, 90_000.0, 60.0)
        };
        // Progressive measurement: only the first two headings are measured.
        let positions = [Some(100.0), Some(800.0), None, None];
        assert_eq!(view(2, &positions, 5000.0), ActiveHeading::At(1));
        // A heading past the measured part is not consulted.
        let stale = [Some(100.0), Some(800.0), Some(900.0)];
        assert_eq!(view(2, &stale, 5000.0), ActiveHeading::At(1));
        // No position recorded at all, as right after a reload: unknown.
        assert_eq!(view(3, &[None, None, None], 500.0), ActiveHeading::Unknown);
        assert_eq!(view(0, &[Some(0.0)], 500.0), ActiveHeading::Unknown);
        // A measured heading the renderer never drew is skipped.
        let holes = [Some(100.0), None, Some(900.0), None, Some(1700.0)];
        assert_eq!(view(5, &holes, 500.0), ActiveHeading::At(0));
        assert_eq!(view(5, &holes, 1200.0), ActiveHeading::At(2));
        assert_eq!(view(5, &holes, 2000.0), ActiveHeading::At(4));
    }

    #[test]
    fn the_active_heading_costs_a_logarithmic_number_of_lookups() {
        use std::cell::Cell;
        let lookups = Cell::new(0);
        let count = 20_000;
        let position = |i: usize| {
            lookups.set(lookups.get() + 1);
            Some(i as f32 * 70.0)
        };
        let content = count as f32 * 70.0;
        for offset in [0.0, 12_345.0, 700_000.0, 1_399_000.0] {
            lookups.set(0);
            let active = active_heading(count, position, offset, 600.0, content, 60.0);
            assert!(matches!(active, ActiveHeading::At(_)));
            assert!(lookups.get() <= 16, "{} lookups at {offset}", lookups.get());
        }
        // A long run of headings without a position gives up instead of
        // scanning it.
        lookups.set(0);
        let mostly_missing = |i: usize| {
            lookups.set(lookups.get() + 1);
            (i == 0).then_some(0.0)
        };
        assert_eq!(
            active_heading(count, mostly_missing, 5000.0, 600.0, content, 60.0),
            ActiveHeading::Unknown
        );
        assert!(lookups.get() <= ACTIVE_HEADING_LOOKUPS);
    }

    #[test]
    fn a_hidden_active_heading_lights_its_collapsed_ancestor() {
        // T, A, A1, A1a, B, B1
        let headers = parse_headers("# T\n## A\n### A1\n#### A1a\n## B\n### B1\n").outline_headers;
        let shown_row = |collapsed: &[usize], index: usize| {
            let collapsed: HashSet<usize> = collapsed.iter().copied().collect();
            let visible = visible_header_indices(&headers, &collapsed);
            outline_row_of(&visible, index).map(|row| visible[row])
        };
        assert_eq!(shown_row(&[], 3), Some(3));
        // A1 collapsed: A1a shows as A1.
        assert_eq!(shown_row(&[2], 3), Some(2));
        // A and A1 collapsed: the outermost collapsed ancestor.
        assert_eq!(shown_row(&[1, 2], 3), Some(1));
        // Collapsing A leaves B's subtree alone.
        assert_eq!(shown_row(&[1], 5), Some(5));
        // Collapse All folds everything into the title.
        assert_eq!(shown_row(&[0, 1, 2, 4], 5), Some(0));
    }

    #[test]
    fn the_outline_scrolls_only_to_bring_the_active_row_into_view() {
        // 100 rows, 20 pt tall and 23 pt apart, in a 230 pt view.
        let reveal = |row, offset| outline_reveal_offset(row, 100, 20.0, 23.0, offset, 230.0);
        // In view: no scroll.
        assert_eq!(reveal(10, 230.0), None);
        assert_eq!(reveal(19, 230.0), None);
        // Below or above the view: in, with one more row beyond it.
        assert_eq!(reveal(30, 230.0), Some(30.0 * 23.0 + 20.0 + 23.0 - 230.0));
        assert_eq!(reveal(5, 230.0), Some(4.0 * 23.0));
        assert_eq!(reveal(0, 230.0), Some(0.0));
        // Never past the end of the rows.
        assert_eq!(reveal(99, 0.0), Some(100.0 * 23.0 - 3.0 - 230.0));
    }

    #[test]
    fn a_collapse_at_the_end_keeps_blank_rows_so_nothing_slides() {
        // Rows 20 pt tall and 23 pt apart: n rows are 23 n - 3 tall. A 400 pt
        // view scrolled to the end of 40 rows sits at 40 * 23 - 3 - 400 = 517.
        let pad = |offset, rows| outline_hold_padding(offset, 400.0, 20.0, 23.0, rows);
        assert_eq!(pad(517.0, 40), 0, "the rows reach the bottom of the view");
        // Collapsing a heading with ten rows under it: ten blank rows keep
        // the content where it was, so egui does not clamp the offset.
        assert_eq!(pad(517.0, 30), 10);
        // Scrolling back up by five rows needs five fewer.
        assert_eq!(pad(517.0 - 5.0 * 23.0, 30), 5);
        // Near the top of a long outline nothing is missing.
        assert_eq!(pad(0.0, 30), 0);
    }

    #[test]
    fn a_heading_jumped_to_near_the_end_stays_active_until_the_reader_scrolls() {
        // A 5000 pt document in a 600 pt view, headings at 100, 4450, 4650
        // and 4850: the jump to the second heading asks for 4400, the end of
        // the scroll range, where the bottom rule picks the last heading.
        let root = std::env::temp_dir().join(format!(
            "md-viewer-145-jump-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("doc.md");
        fs::write(
            &document,
            "# One\n\ntext\n\n## Two\n\ntext\n\n## Three\n\ntext\n\n## Four\n\ntext\n",
        )
        .unwrap();
        let mut tab = Tab::new(document).unwrap();
        tab.last_viewport_height = 600.0;
        tab.last_content_height = 5000.0;
        for (header, y) in tab
            .outline_headers
            .iter()
            .zip([100.0, 4450.0, 4650.0, 4850.0])
        {
            tab.cache
                .record_header_content_y(&header_position_key(header.source_start), y);
        }
        tab.scroll_offset = 4400.0;
        assert!(tab.update_active_header(20.0));
        assert_eq!(
            tab.active_header,
            Some(3),
            "without a jump the bottom rule decides"
        );

        tab.jumped_header = Some(JumpedHeader {
            index: 1,
            landed_at: None,
        });
        assert!(tab.update_active_header(20.0));
        assert_eq!(
            tab.active_header,
            Some(1),
            "the heading jumped to is active"
        );
        assert!(!tab.update_active_header(20.0));
        assert_eq!(tab.active_header, Some(1));

        // Scrolling away hands it back to the reading position.
        tab.scroll_offset = 4300.0;
        assert!(tab.update_active_header(20.0));
        assert_eq!(tab.active_header, Some(0));
        assert_eq!(tab.jumped_header, None);

        // While the jump waits for the heading to be measured, the heading
        // is active already, and the landing offset is taken once it is done.
        tab.jumped_header = Some(JumpedHeader {
            index: 2,
            landed_at: None,
        });
        tab.pending_header_jump = Some(PendingHeaderJump::new(&tab.outline_headers[2]));
        tab.update_active_header(20.0);
        assert_eq!(tab.active_header, Some(2));
        assert_eq!(tab.jumped_header.unwrap().landed_at, None);
        tab.pending_header_jump = None;
        tab.scroll_offset = 4400.0;
        tab.update_active_header(20.0);
        assert_eq!(tab.jumped_header.unwrap().landed_at, Some(4400.0));
        assert_eq!(tab.active_header, Some(2));

        // A `#fragment` link to a heading pins it the same way. A reload
        // keeps the pin while the heading's line is unchanged, and it lands
        // anew (devlog 157).
        assert!(apply_fragment_navigation(&mut tab, "four"));
        assert_eq!(tab.jumped_header.map(|jump| jump.index), Some(3));
        fs::write(&tab.path, format!("{}\nmore\n", tab.content)).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(
            tab.jumped_header,
            Some(JumpedHeader {
                index: 3,
                landed_at: None
            })
        );
    }

    /// A reload of the bytes already shown (an agent rewriting a file
    /// unchanged, our own save echoing back) keeps the layout, the folds and
    /// the version the renderer measured (devlog 157).
    #[test]
    fn a_reload_of_the_same_text_changes_nothing() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-157-same-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("doc.md");
        fs::write(&document, "# Title\n\n## One\n\ntext\n").unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        let key = header_position_key(tab.outline_headers[1].source_start);
        tab.cache.record_header_content_y(&key, 120.0);
        tab.collapsed_headers.insert(0);
        let version = tab.content_version;

        fs::write(&document, "# Title\n\n## One\n\ntext\n").unwrap();
        assert!(tab.reload().unwrap().is_none());
        assert_eq!(tab.content_version, version);
        assert_eq!(tab.cache.get_header_position(&key), Some(120.0));
        assert!(tab.collapsed_headers.contains(&0));

        fs::write(&document, "# Title\n\n## One\n\ntext, edited\n").unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_ne!(tab.content_version, version);
        assert_eq!(tab.cache.get_header_position(&key), None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_reload_keeps_the_active_heading_until_positions_return() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-138-active-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("doc.md");
        fs::write(
            &document,
            "# Title\n\ntext\n\n## One\n\ntext\n\n## Two\n\ntext\n",
        )
        .unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        tab.last_viewport_height = 600.0;
        tab.last_content_height = 5000.0;
        for (header, y) in tab.outline_headers.iter().zip([20.0, 1000.0, 2000.0]) {
            tab.cache
                .record_header_content_y(&header_position_key(header.source_start), y);
        }
        tab.scroll_offset = 1500.0;
        assert!(tab.update_active_header(20.0), "a change repaints");
        assert_eq!(tab.active_header, Some(1));
        assert!(!tab.update_active_header(20.0), "no change, no repaint");

        // A reload resets the layout; until the next pass records positions
        // the heading stays.
        fs::write(
            &document,
            "# Title\n\ntext\n\n## One\n\ntext\n\n## Two\n\ntext, edited\n",
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(!tab.update_active_header(20.0));
        assert_eq!(tab.active_header, Some(1));
        // Unless the reloaded document has no such heading any more.
        fs::write(&document, "# Title\n\ntext\n").unwrap();
        tab.reload().unwrap();
        assert!(tab.update_active_header(20.0));
        assert_eq!(tab.active_header, None);

        // Another document starts with nothing active.
        let other = root.join("other.md");
        fs::write(&other, "# Other\n").unwrap();
        tab.active_header = Some(0);
        tab.load_file(&other).unwrap();
        assert_eq!(tab.active_header, None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_jump_to_an_unmeasured_heading_measures_toward_it_instead_of_guessing() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-115-jump-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("long.md");
        fs::write(&document, "# Title\n\ntext\n\n## Far Away\n\ntext\n").unwrap();
        let mut tab = Tab::new(document).unwrap();
        // As after a first frame: a measured height exists, but this
        // heading has no recorded position yet.
        tab.last_content_height = 50_000.0;
        let heading = tab
            .outline_headers
            .iter()
            .find(|header| header.title == "Far Away")
            .expect("outline lists the heading")
            .source_start;

        assert!(apply_fragment_navigation(&mut tab, "far-away"));
        assert_eq!(
            tab.pending_scroll_offset, None,
            "jumping to a line-ratio estimate first asks for an offset past the \
             measured part, which lays out the whole document in one frame"
        );
        assert_eq!(
            tab.pending_header_jump.map(|jump| jump.source_start),
            Some(heading)
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn cross_document_fragment_opens_and_lands_on_heading() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-141-cross-doc-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let home = root.join("home.md");
        let guide = root.join("guide.md");
        fs::write(&home, "# Home\n\n[Setup](guide.md#setup)\n").unwrap();
        fs::write(&guide, "# Guide\n\nintro\n\n## Setup\n\nsteps\n").unwrap();

        let mut tab = Tab::new(home.clone()).unwrap();
        assert!(tab.navigate_to_link("guide.md#setup").unwrap());
        assert_eq!(tab.path, guide.canonicalize().unwrap());
        assert!(
            tab.pending_header_jump.is_some(),
            "a fresh document has no cached heading positions, so the \
             corrective pass must be armed to land on the heading"
        );

        // ctrl+click carries the fragment through to the new-tab request.
        let (new_tab, error_message) = handle_local_link_click(&mut tab, "guide.md#setup", true);
        assert!(error_message.is_none());
        let (path, fragment) = new_tab.expect("ctrl+click resolves to a path");
        assert_eq!(path, guide.canonicalize().unwrap());
        assert_eq!(fragment.as_deref(), Some("setup"));

        fs::remove_dir_all(&root).ok();
    }

    /// A vault for the wikilink tests (devlog 149), and an Explorer on it
    /// with every folder loaded, as after Expand All.
    fn wikilink_vault(name: &str) -> (PathBuf, FileExplorer) {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-149-{name}-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        for (file, content) in [
            ("home.md", "# Home\n"),
            ("same.md", "# Same\n"),
            ("other.markdown", "# Other\n"),
            ("notes/Alpha.md", "# Alpha\n"),
            (
                "notes/deep/Gamma.md",
                "# Gamma\n\ntext\n\n## Far Away\n\ntext\n",
            ),
            ("a/Dup.md", "# Dup in a\n"),
            ("a/b/Dup.md", "# Dup in a/b\n"),
            ("c/Dup.md", "# Dup in c\n"),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        FileExplorer::expand_children(&mut explorer.tree, explorer.sort_order, &mut HashSet::new());
        (root, explorer)
    }

    #[test]
    fn wikilink_keys_name_a_note_and_a_heading() {
        // (hook key, note and heading)
        type Row<'a> = (&'a str, Option<(&'a str, Option<&'a str>)>);
        let table: &[Row<'_>] = &[
            ("[[name]]", Some(("name", None))),
            ("[[name.md]]", Some(("name.md", None))),
            ("[[folder/My Note]]", Some(("folder/My Note", None))),
            ("[[name#Heading]]", Some(("name", Some("Heading")))),
            // the current document
            ("[[#Heading]]", Some(("", Some("Heading")))),
            // a heading under another: the last one named
            ("[[name#Parent#Child]]", Some(("name", Some("Child")))),
            ("[[name#]]", Some(("name", None))),
            ("[[ spaced # Heading ]]", Some(("spaced", Some("Heading")))),
            // `[[name\|label]]` in a table leaves the backslash on the target
            ("[[name\\]]", Some(("name", None))),
            ("guide.md", None),
            ("#heading", None),
        ];
        for (key, expected) in table {
            assert_eq!(split_wikilink(key), *expected, "{key:?}");
        }
    }

    #[test]
    fn wikilinks_resolve_next_to_the_document_then_in_the_explorer() {
        let (root, explorer) = wikilink_vault("resolve");
        let index = NoteIndex::new(&root, &explorer.tree, None);
        let canonical_root = root.canonicalize().unwrap();
        let found = |note: &str, folder: &str| {
            resolve_wikilink(note, &root.join(folder), Some(&index))
                .map(|path| path.strip_prefix(&canonical_root).unwrap().to_owned())
        };
        let file = |relative: &str| Some(PathBuf::from(relative));

        // Next to the document, with or without an extension.
        assert_eq!(found("same", "."), file("same.md"));
        assert_eq!(found("same.md", "."), file("same.md"));
        assert_eq!(found("other", "."), file("other.markdown"));
        // Anywhere in the open folder, by name, ignoring case.
        assert_eq!(found("Alpha", "."), file("notes/Alpha.md"));
        assert_eq!(found("alpha.md", "."), file("notes/Alpha.md"));
        assert_eq!(found("Gamma", "a"), file("notes/deep/Gamma.md"));
        // A path from the open folder, or the end of one.
        assert_eq!(found("notes/deep/Gamma", "a"), file("notes/deep/Gamma.md"));
        assert_eq!(found("deep/gamma", "."), file("notes/deep/Gamma.md"));
        // Of several, the one next to the document, else the one the fewest
        // folders down, then the first by path.
        assert_eq!(found("Dup", "a/b"), file("a/b/Dup.md"));
        assert_eq!(found("Dup", "."), file("a/Dup.md"));
        assert_eq!(found("Missing", "."), None);
        // Without an open folder only the document's own folder counts.
        assert!(resolve_wikilink("same", &root, None).is_some());
        assert_eq!(resolve_wikilink("Alpha", &root, None), None);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn wikilinks_resolve_again_when_the_explorer_loads_a_folder() {
        let (root, mut explorer) = wikilink_vault("loaded");
        // As right after opening the folder: only its top level is listed.
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        let home = root.join("home.md");
        fs::write(&home, "[[Alpha]] and [[notes/Alpha]]\n").unwrap();
        let alpha = root.join("notes/Alpha.md").canonicalize().unwrap();
        let mut tab = Tab::new(home).unwrap();

        // Until the folder's notes are walked, a name alone is looked for in
        // the folders the Explorer has loaded, and the miss is reported; a
        // path from the open folder is found without them.
        assert!(tab.resolve_wikilinks(&explorer));
        assert_eq!(tab.wikilink_paths.get("[[Alpha]]"), None);
        assert_eq!(tab.wikilink_paths.get("[[notes/Alpha]]"), Some(&alpha));

        explorer.load_children(&root.join("notes"));
        assert!(!tab.resolve_wikilinks(&explorer));
        assert_eq!(tab.wikilink_paths.get("[[Alpha]]"), Some(&alpha));

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn link_previews_resolve_links_as_a_click_does() {
        use link_preview::LinkTarget;
        let (root, explorer) = wikilink_vault("preview");
        let home = root.join("home.md");
        fs::write(
            &home,
            "# Home\n\n[same](same.md) [far](notes/deep/Gamma.md#far-away) [[Alpha]] \
             [[Gamma#Far Away]] [[Missing]] [gone](gone.md) [[#Top]] [top](#home) \
             [src](code.rs)\n",
        )
        .unwrap();
        let mut tab = Tab::new(home.clone()).unwrap();
        tab.resolve_wikilinks(&explorer);
        let home = home.canonicalize().unwrap();
        let file = |rel: &str| root.join(rel).canonicalize().unwrap();
        let note = |path: PathBuf, fragment: Option<&str>| LinkTarget::Note {
            path,
            fragment: fragment.map(str::to_owned),
        };
        // A relative link, with and without a fragment.
        assert_eq!(
            link_preview_target(&tab, "same.md"),
            note(file("same.md"), None)
        );
        assert_eq!(
            link_preview_target(&tab, "notes/deep/Gamma.md#far-away"),
            note(file("notes/deep/Gamma.md"), Some("far-away"))
        );
        // A wikilink, found in the open folder, with its heading.
        assert_eq!(
            link_preview_target(&tab, "[[Alpha]]"),
            note(file("notes/Alpha.md"), None)
        );
        assert_eq!(
            link_preview_target(&tab, "[[Gamma#Far Away]]"),
            note(file("notes/deep/Gamma.md"), Some("Far Away"))
        );
        // Links to nothing, and links into this document.
        assert_eq!(
            link_preview_target(&tab, "[[Missing]]"),
            LinkTarget::Missing {
                name: "Missing.md".to_owned()
            }
        );
        assert_eq!(
            link_preview_target(&tab, "gone.md"),
            LinkTarget::Missing {
                name: "gone.md".to_owned()
            }
        );
        assert_eq!(
            link_preview_target(&tab, "[[#Top]]"),
            note(home.clone(), Some("Top"))
        );
        assert_eq!(link_preview_target(&tab, "#home"), note(home, Some("home")));
        // A source file opens elsewhere: no preview.
        assert_eq!(
            link_preview_target(&tab, "code.rs"),
            LinkTarget::Unpreviewed
        );
        fs::remove_dir_all(&root).ok();
    }

    /// Passes of `tab` with the pointer at `pointer`, until the viewer
    /// reports a hovered hook or `passes` ran (egui hovers from the layout
    /// of the pass before).
    fn hover_passes(
        ctx: &egui::Context,
        tab: &mut Tab,
        pointer: egui::Pos2,
        passes: usize,
    ) -> Option<String> {
        for _ in 0..passes {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 400.0),
                )),
                time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
                events: vec![egui::Event::PointerMoved(pointer)],
                ..Default::default()
            };
            let mut out = ctx.run_pass(input, |ctx| {
                ctx.root_ui(|root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        tab.cache.set_link_preview(None);
                        let (pending, measure_target) = tab.take_scroll_requests();
                        let output = CommonMarkViewer::new()
                            .default_width(Some(600))
                            .progressive_measure(true)
                            .content_version(tab.content_version)
                            .pending_scroll_offset(pending)
                            .measure_to_source(measure_target)
                            .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
                        let body = ui.text_style_height(&egui::TextStyle::Body);
                        tab.record_preview_pass(&output, body);
                    });
                });
            });
            out.textures_delta.clear();
            if let Some(hovered) = tab.cache.take_hovered_link() {
                return Some(hovered);
            }
        }
        None
    }

    #[test]
    fn hovering_a_note_link_reads_its_preview() {
        let dir = std::env::temp_dir().join(format!("md-viewer-194-hover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("target.md"),
            "# Target note\n\nWhat the target says.\n\n## Setup\n\nInstall.\n",
        )
        .unwrap();
        let document = dir.join("doc.md");
        fs::write(&document, "[the target note](target.md#setup)\n").unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);

        // Away from the link nothing is hovered.
        assert_eq!(
            hover_passes(&ctx, &mut tab, egui::pos2(630.0, 390.0), 3),
            None
        );
        // Sweep the first line for the link.
        let mut hovered = None;
        'sweep: for y in [8.0, 14.0, 20.0, 26.0, 32.0] {
            for x in (0..32).map(|i| 4.0 + i as f32 * 8.0) {
                hovered = hover_passes(&ctx, &mut tab, egui::pos2(x, y), 2);
                if hovered.is_some() {
                    break 'sweep;
                }
            }
        }
        assert_eq!(hovered.as_deref(), Some("target.md#setup"));

        // The app resolves it and reads the note's section in the background.
        let mut state = link_preview::LinkPreviewState::default();
        let mut tries = 0;
        while state.shown().is_none() && tries < 400 {
            state.update(
                hovered.clone(),
                &tab.path,
                |destination| link_preview_target(&tab, destination),
                |_| None,
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            tries += 1;
        }
        let (destination, preview) = state.shown().expect("a preview");
        assert_eq!(destination, "target.md#setup");
        assert_eq!(preview.title, "Setup");
        assert_eq!(preview.text, "Install.");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wikilink_clicks_open_notes_in_place_or_in_a_new_tab() {
        let (root, explorer) = wikilink_vault("clicks");
        let home = root.join("home.md");
        fs::write(
            &home,
            "# Home\n\n[[Alpha|the alpha note]], [[Gamma#Far Away]], [[#Tail]], [[Missing]].\n\n\
             ## Tail\n",
        )
        .unwrap();
        let mut tab = Tab::new(home.clone()).unwrap();
        tab.resolve_wikilinks(&explorer);
        let home = home.canonicalize().unwrap();
        let alpha = root.join("notes/Alpha.md").canonicalize().unwrap();
        let gamma = root.join("notes/deep/Gamma.md").canonicalize().unwrap();
        // A label leaves the hook alone: it is the target's.
        assert!(
            tab.local_links.contains(&"[[Alpha]]".to_owned()),
            "{:?}",
            tab.local_links
        );

        // Ctrl+click asks for a new tab, heading included.
        assert_eq!(
            handle_wikilink_click(&mut tab, "[[Gamma#Far Away]]", true),
            (Some((gamma.clone(), Some("Far Away".to_owned()))), None)
        );
        assert_eq!(tab.path, home);

        // A note that is not found is reported, and the tab stays.
        assert_eq!(
            handle_wikilink_click(&mut tab, "[[Missing]]", false),
            (
                None,
                Some(
                    "Unable to open [[Missing]]: Missing.md is not next to this document \
                     or in the folder opened in the Explorer"
                        .to_owned()
                )
            )
        );
        assert_eq!(tab.path, home);

        // A heading in the same document scrolls, and Back returns to
        // where it left (devlog 192).
        assert_eq!(
            handle_wikilink_click(&mut tab, "[[#Tail]]", false),
            (None, None)
        );
        assert_eq!(tab.path, home);
        assert_eq!(tab.history_back.len(), 1);
        assert!(tab.pending_header_jump.is_some() || tab.pending_scroll_offset.is_some());

        // A plain click opens the note in this tab, and Back returns.
        assert_eq!(
            handle_wikilink_click(&mut tab, "[[Alpha]]", false),
            (None, None)
        );
        assert_eq!(tab.path, alpha);
        let back: Vec<&PathBuf> = tab.history_back.iter().map(|entry| &entry.path).collect();
        assert_eq!(back, [&home]);
        assert!(tab.navigate_back().unwrap());
        assert_eq!(tab.path, home);

        // A heading in another note: open it and land there.
        tab.resolve_wikilinks(&explorer);
        assert_eq!(
            handle_wikilink_click(&mut tab, "[[Gamma#Far Away]]", false),
            (None, None)
        );
        assert_eq!(tab.path, gamma);
        assert!(tab.pending_header_jump.is_some());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn wikilinks_are_hooked_by_their_brackets_not_by_prose_words() {
        let document = std::env::temp_dir().join("md-viewer-149-hooks/index.md");
        let content = "[[notes]], [[notes|Notes]], notes, `[[code]]`, ![[pic.png]], \
                       ![[note#Part]]\n\n```\n[[block]]\n```\n";
        // An embed is hooked when the renderer shows it as a link: when it
        // names no image.
        assert_eq!(
            parse_local_links(content, &document),
            ["[[note#Part]]", "[[notes]]"]
        );
        let (_, links, _) = parse_document(content, &document);
        assert_eq!(links, ["[[note#Part]]", "[[notes]]"]);
    }

    /// The wikilinks the renderer leaves as text get no hook, so a document
    /// holding them does not walk the folder for notes it never links (#325
    /// review).
    #[test]
    fn only_the_wikilinks_the_viewer_draws_are_hooked() {
        let document = std::env::temp_dir().join("md-viewer-149-hooks/index.md");
        for content in [
            "The matrix [[1, 2], [3, 4]] is invertible.",
            "A formula \\([[a]]\\) and \\[[[b]]\\].",
            "![[pic.png]] and ![[Photo.JPEG|200]]",
        ] {
            let (_, links, _) = parse_document(content, &document);
            assert!(links.is_empty(), "{content:?}: {links:?}");
        }
        let (_, links, _) = parse_document("[[a.md]] and [[b]]", &document);
        assert_eq!(links, ["[[a.md]]", "[[b]]"]);
    }

    /// A folder holding `files` (paths inside it), for the note walk tests
    /// (devlog 149).
    fn note_walk_folder(name: &str, files: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-149-walk-{name}-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::remove_dir_all(&root).ok();
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "# Note\n").unwrap();
        }
        root
    }

    /// The walked notes' paths inside the walked folder, in their order.
    fn walked_inside(notes: &FolderNotes) -> Vec<PathBuf> {
        notes
            .notes
            .iter()
            .map(|path| path.strip_prefix(&notes.root).unwrap().to_owned())
            .collect()
    }

    /// Poll until the Explorer's note walk lands.
    fn wait_for_note_walk(explorer: &mut FileExplorer) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if explorer.poll_note_walk() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    #[test]
    fn note_walk_lists_notes_by_the_explorer_rules() {
        let deepest: PathBuf = (1..=FileExplorer::MAX_EXPAND_DEPTH)
            .map(|level| format!("d{level}"))
            .collect();
        let deepest_note = deepest.join("deepest.md");
        let too_deep_note = deepest.join("past").join("too-deep.md");
        let root = note_walk_folder(
            "rules",
            &[
                "top.md",
                "readme.txt",
                "Upper.MD",
                "image.png",
                "no-extension",
                ".hidden.md",
                ".git/HEAD.md",
                "a/.obsidian/workspace.md",
                "a/b/c/deep.md",
                "folder.md/inner.md",
                deepest_note.to_str().unwrap(),
                too_deep_note.to_str().unwrap(),
            ],
        );

        let notes = FolderNotes::walk(&root, NOTE_WALK_BUDGET);
        // Nested folders down to the Explorer's depth limit; hidden entries,
        // other files and deeper folders are left out.
        let expected = [
            PathBuf::from("Upper.MD"),
            PathBuf::from("a/b/c/deep.md"),
            deepest_note,
            PathBuf::from("folder.md/inner.md"),
            PathBuf::from("readme.txt"),
            PathBuf::from("top.md"),
        ];
        assert_eq!(walked_inside(&notes), expected);
        assert!(!notes.truncated);
        assert!(!notes.stale);
        assert_eq!(
            notes.named("upper.md").collect::<Vec<_>>(),
            [root.join("Upper.MD").as_path()]
        );
        assert!(notes.lists(&root.join("a/b/c/deep.md")));
        assert!(!notes.lists(&root.join("image.png")));
        assert!(notes.lists_any_in(&root.join("a")));
        assert!(notes.lists_any_in(&root.join("a/b")));
        assert!(!notes.lists_any_in(&root.join("a/.obsidian")));
        assert!(!notes.lists_any_in(&root.join("top.md")));

        // The files Expand All lists, by the same rules.
        fn files(nodes: &[FileTreeNode], found: &mut Vec<PathBuf>) {
            for node in nodes {
                match node {
                    FileTreeNode::File { path, .. } => found.push(path.clone()),
                    FileTreeNode::Directory { children, .. } => {
                        files(children.as_deref().unwrap_or_default(), found)
                    }
                }
            }
        }
        let mut tree = FileExplorer::scan_directory_shallow(&root, SortOrder::NameAsc);
        let cut = FileExplorer::expand_children(&mut tree, SortOrder::NameAsc, &mut HashSet::new());
        assert!(!cut);
        let mut listed = Vec::new();
        files(&tree, &mut listed);
        listed.sort();
        assert_eq!(listed, notes.notes);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn note_walk_stops_at_its_budget_keeping_the_nearest_notes() {
        // Entries: the root holds a.md, b.md and sub; sub holds c.md and
        // deeper; deeper holds d.md.
        let root = note_walk_folder("budget", &["a.md", "b.md", "sub/c.md", "sub/deeper/d.md"]);

        let all = FolderNotes::walk(&root, 6);
        assert!(!all.truncated);
        assert_eq!(all.entries_read, 6);
        assert_eq!(all.notes.len(), 4);

        let cut = FolderNotes::walk(&root, 5);
        assert!(cut.truncated);
        assert_eq!(cut.entries_read, 5);
        assert_eq!(
            walked_inside(&cut),
            ["a.md", "b.md", "sub/c.md"].map(PathBuf::from)
        );

        let top = FolderNotes::walk(&root, 3);
        assert!(top.truncated);
        assert_eq!(walked_inside(&top), ["a.md", "b.md"].map(PathBuf::from));

        fs::remove_dir_all(&root).ok();
    }

    /// Entries for quick-open tests: paths under `/vault`.
    fn quick_open_test_entries(paths: &[&str]) -> Vec<QuickOpenEntry> {
        let root = PathBuf::from("/vault");
        let paths: Vec<PathBuf> = paths.iter().map(|p| root.join(p)).collect();
        quick_open_entries(Some(&root), &[], &paths)
    }

    fn quick_open_names(query: &str, entries: &[QuickOpenEntry]) -> Vec<String> {
        quick_open_rank(query, entries)
            .into_iter()
            .map(|index| {
                entries[index]
                    .path
                    .strip_prefix("/vault")
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    /// The palette's ranking (devlog 158): a subsequence match, the file name
    /// before the path, a contiguous run or a word start before scattered
    /// letters, the shorter name on a tie.
    #[test]
    fn quick_open_ranks_name_matches_tight_matches_and_short_names_first() {
        let entries = quick_open_test_entries(&[
            "guides/install.md",
            "notes/installation-notes.md",
            "install/readme.md",
            "misc/insert-tall.md",
            "archive/old.md",
        ]);
        // The name before the path ("install/readme.md" matches only in its
        // folder), a contiguous run before scattered letters, the shorter name
        // on a tie.
        assert_eq!(
            quick_open_names("install", &entries),
            [
                "guides/install.md",
                "notes/installation-notes.md",
                "misc/insert-tall.md",
                "install/readme.md"
            ]
        );
        // Not a subsequence: left out.
        assert!(quick_open_names("xyz", &entries).is_empty());
        // Case-insensitive; spaces ignored.
        assert_eq!(quick_open_names("OLD", &entries)[0], "archive/old.md");
        assert_eq!(quick_open_names("ar old", &entries)[0], "archive/old.md");
        // An empty query keeps the given order.
        assert_eq!(quick_open_names("  ", &entries).len(), entries.len());
        assert_eq!(quick_open_names("", &entries)[0], "guides/install.md");
    }

    #[test]
    fn quick_open_prefers_word_starts_and_later_tight_matches() {
        let entries = quick_open_test_entries(&["a/rate-design.md", "a/red-dog.md"]);
        // "rd": scattered in "rate-design", a word start then a word start in
        // "red-dog"; the tighter one wins even though both match.
        assert_eq!(
            quick_open_names("rd", &entries),
            ["a/red-dog.md", "a/rate-design.md"]
        );
        // A run that starts a word beats the same run inside a word, though
        // the other name is shorter.
        let entries = quick_open_test_entries(&["a/xdoc.md", "a/x-doc.md"]);
        assert_eq!(
            quick_open_names("doc", &entries),
            ["a/x-doc.md", "a/xdoc.md"]
        );
        // A later contiguous run beats the first, scattered occurrence.
        let entries = quick_open_test_entries(&["a/xaxbxc-abc.md", "a/xaxbxc.md"]);
        assert_eq!(quick_open_names("abc", &entries)[0], "a/xaxbxc-abc.md");
    }

    /// Recent files come first, each path once, and a file outside the
    /// folder shows its whole folder.
    #[test]
    fn quick_open_entries_list_recent_files_first_once() {
        let root = PathBuf::from("/vault");
        let recent = [
            PathBuf::from("/vault/b.md"),
            PathBuf::from("/elsewhere/x.md"),
        ];
        let notes = [PathBuf::from("/vault/a.md"), PathBuf::from("/vault/b.md")];
        let entries = quick_open_entries(Some(&root), &recent, &notes);
        let paths: Vec<&Path> = entries.iter().map(|e| e.path.as_path()).collect();
        assert_eq!(
            paths,
            [
                Path::new("/vault/b.md"),
                Path::new("/elsewhere/x.md"),
                Path::new("/vault/a.md")
            ]
        );
        assert_eq!(entries[0].folder, "");
        assert_eq!(entries[1].folder, "/elsewhere");
        // No folder open: recent files only, with their whole folders.
        let entries = quick_open_entries(None, &recent, &[]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].folder, "/vault");
    }

    /// `fuzzy_score` as devlog 158 wrote it, before it kept positions.
    /// How well `query` matches `text` as a subsequence (both lower-cased), or
    /// `None` if it does not. Each matched character scores 1, more at the start
    /// of `text` or after a separator, more again right after the previous
    /// matched character; a gap between two matched characters costs its length,
    /// at most 10. The best alignment counts, so "rd" in "red-dog" pairs the two
    /// word starts rather than the first `d`.
    fn reference_fuzzy_score(query: &[char], text: &[char]) -> Option<i32> {
        const NONE: i32 = i32::MIN / 2;
        const MAX_GAP: usize = 10;
        let is_separator = |c: char| matches!(c, '/' | '\\' | '-' | '_' | ' ' | '.');
        let bonus = |j: usize| -> i32 {
            if j == 0 || is_separator(text[j - 1]) {
                9
            } else {
                1
            }
        };
        let first = *query.first()?;
        // best[j]: the best score of the query so far with its last character at j.
        let mut best: Vec<i32> = (0..text.len())
            .map(|j| if text[j] == first { bonus(j) } else { NONE })
            .collect();
        for &wanted in &query[1..] {
            let mut next = vec![NONE; text.len()];
            // The best earlier score more than MAX_GAP characters back.
            let mut far = NONE;
            for j in 0..text.len() {
                if j > MAX_GAP {
                    far = far.max(best[j - MAX_GAP - 1]);
                }
                if text[j] != wanted {
                    continue;
                }
                let mut score = if far > NONE {
                    far - MAX_GAP as i32
                } else {
                    NONE
                };
                let near = j.saturating_sub(MAX_GAP);
                for (k, &earlier) in best.iter().enumerate().take(j).skip(near) {
                    if earlier > NONE {
                        let step = if k + 1 == j { 5 } else { -((j - k - 1) as i32) };
                        score = score.max(earlier + step);
                    }
                }
                if score > NONE {
                    next[j] = score + bonus(j);
                }
            }
            best = next;
        }
        best.into_iter().filter(|&score| score > NONE).max()
    }

    /// The matcher that keeps positions scores as the one before it, and
    /// its positions spell the query at that score.
    #[test]
    fn fuzzy_match_scores_as_before_and_its_positions_spell_the_query() {
        let cases = [
            ("install", "guides/install.md"),
            ("install", "notes/installation-notes.md"),
            ("install", "misc/insert-tall.md"),
            ("rd", "a/red-dog.md"),
            ("rd", "a/rate-design.md"),
            ("doc", "a/xdoc.md"),
            ("abc", "a/xaxbxc-abc.md"),
            ("ar old", "archive/old.md"),
            // Gaps past MAX_GAP, so a step comes through `far`.
            ("az", "a-------------------------z"),
            (
                "abz",
                "xab----------------------------z-------------------z",
            ),
            ("xyz", "guides/install.md"),
        ];
        for (query, text) in cases {
            let query = quick_open_query_chars(query);
            let text: Vec<char> = text.chars().collect();
            let found = fuzzy_match(&query, &text);
            assert_eq!(
                found.as_ref().map(|m| m.0),
                reference_fuzzy_score(&query, &text),
                "{query:?} in {text:?}"
            );
            if let Some((_, positions)) = found {
                assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");
                let spelled: Vec<char> = positions.iter().map(|&p| text[p]).collect();
                assert_eq!(spelled, query);
            }
        }
        let chars = |s: &str| s.chars().collect::<Vec<char>>();
        // The two word starts, not the first `d`.
        assert_eq!(
            fuzzy_match(&chars("rd"), &chars("red-dog")).unwrap().1,
            [0, 4]
        );
        // The late run, not the scattered first letters.
        assert_eq!(
            fuzzy_match(&chars("abc"), &chars("xaxbxc-abc")).unwrap().1,
            [7, 8, 9]
        );
        // Through `far`: the `z` 26 characters on.
        assert_eq!(
            fuzzy_match(&chars("az"), &chars("a-------------------------z"))
                .unwrap()
                .1,
            [0, 26]
        );
    }

    /// Marks are byte ranges of the shown text, also where lower-casing
    /// changes the number of characters, and a path match marks the folder
    /// and the name apart.
    #[test]
    fn quick_open_marks_the_matched_letters_of_the_name_or_the_path() {
        let entries = quick_open_test_entries(&["guides/install.md", "İstanbul/Ünits.md"]);
        let query = |q: &str| quick_open_query_chars(q);
        // In the name.
        let marks = entries[0].marks(&query("inst"));
        assert_eq!(marks.title, [0..1, 1..2, 2..3, 3..4]);
        assert!(marks.detail.is_empty());
        // In the path: "g" in the folder, "md" in the name.
        let marks = entries[0].marks(&query("gmd"));
        assert_eq!(marks.detail.first(), Some(&(0..1)));
        assert_eq!(marks.detail.len(), 1);
        assert_eq!(marks.title, [8..9, 9..10]);
        // "İ" lower-cases to two characters; its mark covers its two bytes.
        let marks = entries[1].marks(&query("ist"));
        assert_eq!(marks.detail, [0..2, 2..3, 3..4]);
        assert_eq!(&entries[1].folder[0..2], "İ");
        let marks = entries[1].marks(&query("ün"));
        assert_eq!(marks.title, [0..2, 2..3]);
        // Drawn as runs: each mark in the mark colour, the rest plain.
        let mut job = egui::text::LayoutJob::default();
        let plain = egui::TextFormat::simple(egui::FontId::default(), egui::Color32::WHITE);
        append_marked(
            &mut job,
            "install.md",
            0.0,
            &[0..1, 1..2, 8..9],
            plain,
            egui::Color32::RED,
        );
        let runs: Vec<(&str, bool)> = job
            .sections
            .iter()
            .map(|section| {
                (
                    &job.text[section.byte_range.start.0..section.byte_range.end.0],
                    section.format.color == egui::Color32::RED,
                )
            })
            .collect();
        assert_eq!(
            runs,
            // `LayoutJob::append` joins two runs of one format.
            [("in", true), ("stall.", false), ("m", true), ("d", false)]
        );
    }

    #[test]
    fn a_query_starting_with_a_hash_searches_headings() {
        assert_eq!(heading_query("#install"), Some("install"));
        assert_eq!(heading_query("  # get started"), Some(" get started"));
        assert_eq!(heading_query("#"), Some(""));
        assert_eq!(heading_query("notes#1"), None);
        assert_eq!(heading_query("install"), None);
    }

    fn heading_scan_folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-166-{name}-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(root.join("guides")).unwrap();
        root
    }

    /// The scan lists each file's headings as its outline does; a second
    /// scan keeps a file it read unchanged and reads a rewritten one again.
    #[test]
    fn the_heading_scan_reads_only_files_that_changed() {
        let root = heading_scan_folder("scan");
        let a = root.join("a.md");
        let b = root.join("guides/b.md");
        fs::write(&a, "# Alpha\n\n## Usage\n\ntext\n\n## Usage\n").unwrap();
        fs::write(&b, "# Beta\n\n### Install the tool\n").unwrap();
        let paths = vec![a.clone(), b.clone(), root.join("missing.md")];
        let first = scan_headings(&paths, &HeadingFiles::new());
        assert_eq!(first.len(), 2);
        let titles = |files: &HeadingFiles, path: &Path| -> Vec<(u8, String, usize)> {
            files[path]
                .headings
                .iter()
                .map(|h| (h.level, h.title.clone(), h.index))
                .collect()
        };
        assert_eq!(
            titles(&first, &a),
            [
                (1, "Alpha".to_owned(), 0),
                (2, "Usage".to_owned(), 1),
                (2, "Usage".to_owned(), 2)
            ]
        );
        // Same order and indices as the tab's outline.
        let tab = Tab::new(a.canonicalize().unwrap()).unwrap();
        let outline: Vec<&str> = tab
            .outline_headers
            .iter()
            .map(|h| h.title.as_str())
            .collect();
        assert_eq!(outline, ["Alpha", "Usage", "Usage"]);

        // Rewritten at another length, with the old modification time, as
        // on a file system that keeps whole seconds: the length tells.
        let modified = fs::metadata(&b).unwrap().modified().unwrap();
        fs::write(&b, "# Beta\n\n## Configure it\n").unwrap();
        fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let second = scan_headings(&paths, &first);
        assert!(Arc::ptr_eq(&first[&a], &second[&a]), "unchanged: kept");
        assert!(
            !Arc::ptr_eq(&first[&b], &second[&b]),
            "rewritten: read again"
        );
        assert_eq!(titles(&second, &b)[1].1, "Configure it");
    }

    /// The current document's headings come first; ranking takes the
    /// score, then the shorter title; two headings with one title keep
    /// their own positions.
    #[test]
    fn quick_open_lists_and_ranks_headings() {
        let root = PathBuf::from("/vault");
        let file = |titles: &[&str]| {
            Arc::new(IndexedFile {
                modified: None,
                len: 0,
                headings: titles
                    .iter()
                    .enumerate()
                    .map(|(index, title)| IndexedHeading {
                        level: 2,
                        title: (*title).to_owned(),
                        index,
                    })
                    .collect(),
            })
        };
        let mut files = HeadingFiles::new();
        files.insert(root.join("a.md"), file(&["Usage", "Installation"]));
        files.insert(root.join("guides/z.md"), file(&["Install", "Usage"]));
        files.insert(root.join("empty.md"), file(&[]));
        let current = root.join("guides/z.md");
        let headings = quick_open_headings(Some(&root), Some(&current), &files);
        let listed: Vec<(&str, usize, &str)> = headings
            .iter()
            .map(|h| (h.title.as_str(), h.index, &*h.detail))
            .collect();
        assert_eq!(
            listed,
            [
                ("Install", 0, "z.md \u{b7} guides"),
                ("Usage", 1, "z.md \u{b7} guides"),
                ("Usage", 0, "a.md"),
                ("Installation", 1, "a.md"),
            ]
        );
        let ranked = |query: &str| -> Vec<(&str, usize)> {
            quick_open_heading_rank(query, &headings)
                .into_iter()
                .map(|i| (headings[i].title.as_str(), headings[i].index))
                .collect()
        };
        assert_eq!(ranked("inst"), [("Install", 0), ("Installation", 1)]);
        assert_eq!(ranked("usage"), [("Usage", 1), ("Usage", 0)]);
        assert_eq!(ranked("").len(), 4);
        assert!(ranked("zzz").is_empty());
    }

    /// Choosing a heading row opens its file and jumps to that heading, by
    /// its position, or by its title when the file changed since the scan.
    #[test]
    fn a_heading_row_jumps_to_its_heading_in_the_file_it_opens() {
        let root = heading_scan_folder("jump");
        let a = root.join("a.md");
        let b = root.join("b.md");
        fs::write(&a, "# A\n\ntext\n").unwrap();
        fs::write(
            &b,
            "# B\n\n## Usage\n\none\n\n## Usage\n\ntwo\n\n## Notes\n",
        )
        .unwrap();
        let mut tab = Tab::new(a.canonicalize().unwrap()).unwrap();
        // Another file than the tab shows: nothing.
        assert!(!jump_to_named_heading(&mut tab, &b, 2, "Usage"));
        assert!(tab.jumped_header.is_none());

        assert!(tab.navigate_to_path(&b).unwrap());
        // The second "Usage", by its position.
        assert!(jump_to_named_heading(&mut tab, &b, 2, "Usage"));
        assert_eq!(tab.jumped_header.as_ref().map(|j| j.index), Some(2));
        assert!(tab.pending_header_jump.is_some() || tab.pending_scroll_offset.is_some());
        // The position now holds another heading: found by its title.
        assert!(jump_to_named_heading(&mut tab, &b, 1, "Notes"));
        assert_eq!(tab.jumped_header.as_ref().map(|j| j.index), Some(3));
        // A heading the file no longer has: no jump.
        assert!(!jump_to_named_heading(&mut tab, &b, 1, "Gone"));
        assert_eq!(tab.jumped_header.as_ref().map(|j| j.index), Some(3));
    }

    /// The palette lists the loaded tree's files at once, and every note
    /// under the folder once the walk has landed.
    #[test]
    fn quick_open_paths_add_the_walked_notes_to_the_loaded_tree() {
        let (root, mut explorer) = wikilink_vault("quick-open");
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        let inside = |paths: Vec<PathBuf>| -> Vec<PathBuf> {
            paths
                .into_iter()
                .map(|p| p.strip_prefix(&root).unwrap().to_path_buf())
                .collect()
        };
        let before = inside(explorer.note_paths());
        assert!(before.contains(&PathBuf::from("home.md")));
        assert!(!before.contains(&PathBuf::from("notes/Alpha.md")));

        assert!(explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));
        let after = inside(explorer.note_paths());
        assert!(after.contains(&PathBuf::from("home.md")));
        assert!(after.contains(&PathBuf::from("notes/Alpha.md")));
        assert!(after.contains(&PathBuf::from("notes/deep/Gamma.md")));
        let mut sorted = after.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(after, sorted, "sorted, each path once");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn wikilinks_find_notes_in_folders_the_explorer_has_not_loaded() {
        let (root, mut explorer) = wikilink_vault("walked");
        // As right after opening the folder: only its top level is listed.
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        let home = root.join("home.md");
        fs::write(
            &home,
            "[[Gamma#Far Away]], [[Dup]], [[b/Dup]], [[Missing]]\n",
        )
        .unwrap();
        let canonical = |inside: &str| root.join(inside).canonicalize().unwrap();
        let mut tab = Tab::new(home).unwrap();

        assert!(tab.resolve_wikilinks(&explorer));
        assert!(tab.wikilink_paths.is_empty());
        assert!(explorer.request_folder_notes());
        // One walk at a time.
        assert!(!explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));

        // The walk landed: documents resolve again, through every note.
        assert!(tab.resolve_wikilinks(&explorer));
        assert_eq!(
            tab.wikilink_paths.get("[[Gamma#Far Away]]"),
            Some(&canonical("notes/deep/Gamma.md"))
        );
        // Of several, the one the fewest folders down, then by path.
        assert_eq!(
            tab.wikilink_paths.get("[[Dup]]"),
            Some(&canonical("a/Dup.md"))
        );
        assert_eq!(
            tab.wikilink_paths.get("[[b/Dup]]"),
            Some(&canonical("a/b/Dup.md"))
        );
        assert_eq!(tab.wikilink_paths.get("[[Missing]]"), None);
        // A note that is missing from a fresh walk does not walk again.
        assert!(!explorer.request_folder_notes());
        // The Explorer itself loaded nothing.
        assert!(explorer.get_children(&root.join("notes")).is_none());

        // A walked note deleted since: the next match stands in for it.
        fs::remove_file(root.join("a/Dup.md")).unwrap();
        explorer.tree_version += 1;
        tab.resolve_wikilinks(&explorer);
        assert_eq!(
            tab.wikilink_paths.get("[[Dup]]"),
            Some(&canonical("c/Dup.md"))
        );

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn only_a_note_missing_from_the_open_folder_asks_for_a_walk() {
        let (root, mut explorer) = wikilink_vault("lazy");
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        let outside = note_walk_folder("lazy-outside", &[]);
        fs::create_dir_all(&outside).unwrap();
        for (document, content, asks) in [
            // No wikilinks.
            (
                root.join("plain.md"),
                "# Plain\n\n[a link](same.md)\n",
                false,
            ),
            // Next to the document, a path from the root, this document.
            (
                root.join("direct.md"),
                "[[same]], [[other]], [[notes/Alpha]], [[#Top]]\n",
                false,
            ),
            // A name only a walk finds.
            (root.join("walk.md"), "[[same]] and [[Alpha]]\n", true),
            // A document outside the open folder does not search it.
            (outside.join("elsewhere.md"), "[[Alpha]]\n", false),
        ] {
            fs::write(&document, content).unwrap();
            let mut tab = Tab::new(document.clone()).unwrap();
            assert_eq!(tab.resolve_wikilinks(&explorer), asks, "{document:?}");
            // Until the document or the Explorer's files change, nothing.
            assert!(!tab.resolve_wikilinks(&explorer), "{document:?}");
        }

        fs::remove_dir_all(&root).ok();
        fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn walked_notes_of_another_folder_are_ignored() {
        let (root, mut explorer) = wikilink_vault("another");
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        // Notes walked for a folder opened before, here a subfolder.
        explorer.folder_notes = Some(FolderNotes::walk(&root.join("notes"), NOTE_WALK_BUDGET));
        let home = root.join("home.md");
        fs::write(&home, "[[Alpha]] and [[Dup]]\n").unwrap();
        let mut tab = Tab::new(home).unwrap();

        assert!(explorer.folder_notes().is_none());
        assert!(tab.resolve_wikilinks(&explorer));
        assert_eq!(tab.wikilink_paths.get("[[Alpha]]"), None);
        // They do not count as this folder's notes either.
        assert!(explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));
        assert!(!tab.resolve_wikilinks(&explorer));
        assert_eq!(tab.wikilink_paths.len(), 2);

        // A walk that lands after the root changed is dropped.
        let other = root.join("a");
        let (tx, receiver) = mpsc::channel();
        explorer.pending_note_walk = Some(PendingNoteWalk {
            root: other.clone(),
            receiver,
            stale: false,
            changed: Vec::new(),
        });
        tx.send(FolderNotes::walk(&other, NOTE_WALK_BUDGET))
            .unwrap();
        let version = explorer.tree_version;
        assert!(!explorer.poll_note_walk());
        assert!(explorer.pending_note_walk.is_none());
        assert_eq!(explorer.tree_version, version);
        assert!(explorer.folder_notes().is_some());

        // Closing the folder drops them.
        explorer.close_root();
        assert!(explorer.folder_notes.is_none());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn watched_changes_make_walked_notes_stale_only_when_notes_come_or_go() {
        let root = note_walk_folder(
            "watched",
            &["note.md", "kept.md", "folder/inner.md", "image.png"],
        );
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            folder_notes: Some(FolderNotes::walk(&root, NOTE_WALK_BUDGET)),
            ..Default::default()
        };
        /// Report `path`, and say whether that made the notes stale.
        fn report(explorer: &mut FileExplorer, path: &Path) -> bool {
            explorer.watched_path_changed(path);
            let notes = explorer.folder_notes.as_mut().unwrap();
            std::mem::replace(&mut notes.stale, false)
        }

        // A listed note edited, a file that is no note, a temporary file
        // that came and went.
        fs::write(root.join("note.md"), "# Edited\n").unwrap();
        assert!(!report(&mut explorer, &root.join("note.md")));
        fs::write(root.join("image.png"), "png").unwrap();
        assert!(!report(&mut explorer, &root.join("image.png")));
        assert!(!report(&mut explorer, &root.join("4913")));
        // Hidden, outside the folder, deeper than the walk goes.
        fs::write(root.join(".draft.md"), "# Draft\n").unwrap();
        assert!(!report(&mut explorer, &root.join(".draft.md")));
        assert!(!report(&mut explorer, &std::env::temp_dir().join("x.md")));
        let too_deep: PathBuf = (0..=FileExplorer::MAX_EXPAND_DEPTH)
            .map(|level| format!("d{level}"))
            .collect();
        assert!(!report(&mut explorer, &root.join(too_deep).join("x.md")));

        // A note added or removed, a folder added, a folder of notes removed.
        fs::write(root.join("new.md"), "# New\n").unwrap();
        assert!(report(&mut explorer, &root.join("new.md")));
        fs::remove_file(root.join("note.md")).unwrap();
        assert!(report(&mut explorer, &root.join("note.md")));
        fs::create_dir(root.join("added")).unwrap();
        assert!(report(&mut explorer, &root.join("added")));
        fs::remove_dir_all(root.join("folder")).unwrap();
        assert!(report(&mut explorer, &root.join("folder")));

        // A walk in flight keeps what the watcher reports and judges it
        // against its list when it lands: a note edited meanwhile (an agent
        // rewriting the open document) leaves the list fresh...
        let (tx, receiver) = mpsc::channel();
        explorer.pending_note_walk = Some(PendingNoteWalk {
            root: root.clone(),
            receiver,
            stale: false,
            changed: Vec::new(),
        });
        fs::write(root.join("kept.md"), "# Edited\n").unwrap();
        explorer.watched_path_changed(&root.join("kept.md"));
        explorer.watched_path_changed(&root.join("kept.md"));
        assert_eq!(
            explorer.pending_note_walk.as_ref().unwrap().changed.len(),
            1
        );
        tx.send(FolderNotes::walk(&root, NOTE_WALK_BUDGET)).unwrap();
        assert!(explorer.poll_note_walk());
        assert!(
            !explorer.folder_notes.as_ref().unwrap().stale,
            "an edit during the walk made its list stale, so the next miss walks again"
        );
        // ...a note created after the walk listed its folder does not.
        let (tx, receiver) = mpsc::channel();
        explorer.pending_note_walk = Some(PendingNoteWalk {
            root: root.clone(),
            receiver,
            stale: false,
            changed: Vec::new(),
        });
        let walked = FolderNotes::walk(&root, NOTE_WALK_BUDGET);
        fs::write(root.join("later.md"), "# Later\n").unwrap();
        explorer.watched_path_changed(&root.join("later.md"));
        tx.send(walked).unwrap();
        assert!(explorer.poll_note_walk());
        assert!(explorer.folder_notes.as_ref().unwrap().stale);
        // So many reports mark it stale without keeping them.
        let (_tx, receiver) = mpsc::channel();
        explorer.pending_note_walk = Some(PendingNoteWalk {
            root: root.clone(),
            receiver,
            stale: false,
            changed: Vec::new(),
        });
        for index in 0..=NOTE_WALK_CHANGES_KEPT {
            explorer.watched_path_changed(&root.join(format!("n{index}.md")));
        }
        let walk = explorer.pending_note_walk.as_ref().unwrap();
        assert!(walk.stale && walk.changed.is_empty());
        explorer.pending_note_walk = None;

        // Refresh may bring what the watcher did not report.
        explorer.refresh();
        assert!(explorer.folder_notes.as_ref().unwrap().stale);

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_note_added_under_the_folder_resolves_once_the_watcher_reports_it() {
        let (root, mut explorer) = wikilink_vault("added");
        explorer.tree = FileExplorer::scan_directory_shallow(&root, explorer.sort_order);
        let home = root.join("home.md");
        fs::write(&home, "[[Delta]]\n").unwrap();
        let mut tab = Tab::new(home).unwrap();
        assert!(tab.resolve_wikilinks(&explorer));
        assert!(explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));
        assert!(tab.resolve_wikilinks(&explorer));
        assert!(!explorer.request_folder_notes());

        // A folder with a note appears; the root's watch reports the folder,
        // and `reload_changed_tabs` refreshes the root.
        fs::create_dir(root.join("inbox")).unwrap();
        fs::write(root.join("inbox/Delta.md"), "# Delta\n").unwrap();
        explorer.watched_path_changed(&root.join("inbox"));
        explorer.refresh_directory(&root);
        assert!(tab.resolve_wikilinks(&explorer));
        assert!(explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));
        assert!(!tab.resolve_wikilinks(&explorer));
        assert_eq!(
            tab.wikilink_paths.get("[[Delta]]"),
            Some(&root.join("inbox/Delta.md").canonicalize().unwrap())
        );

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_loading_explorer_tree_defers_the_note_walk() {
        let (root, mut explorer) = wikilink_vault("deferred");
        let (tx, receiver) = mpsc::channel();
        explorer.pending_scan = Some(PendingExplorerScan {
            receiver,
            expands_all: true,
            discarded: false,
        });
        // The tree being loaded may hold the note.
        assert!(!explorer.request_folder_notes());

        // Collapse All drops the Expand All. When it lands anyway, documents
        // resolve again, and may now walk.
        explorer.collapse_all();
        tx.send(ExplorerScanResult {
            root: root.clone(),
            sort_order: SortOrder::NameAsc,
            tree: Vec::new(),
            bulk_expansion: Some((HashSet::new(), false)),
        })
        .unwrap();
        let version = explorer.tree_version;
        assert_eq!(explorer.poll_pending_scan(), None);
        assert!(explorer.tree_version > version);
        assert!(explorer.request_folder_notes());
        assert!(wait_for_note_walk(&mut explorer));

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn tab_history_changes_only_after_successful_loads() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-history-safety-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let first = root.join("first.md");
        let second = root.join("second.md");
        fs::write(&first, "# First").unwrap();
        fs::write(&second, "# Second").unwrap();

        let mut tab = Tab::new(first.clone()).unwrap();
        assert!(tab.navigate_to_link("second.md").unwrap());
        assert_eq!(tab.path, second.canonicalize().unwrap());
        assert!(tab.can_go_back());

        fs::remove_file(&first).unwrap();
        assert!(tab.navigate_back().is_err());
        assert_eq!(tab.path, second.canonicalize().unwrap());
        assert!(tab.can_go_back());
        assert!(!tab.can_go_forward());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unreadable_new_tab_returns_an_error() {
        let missing = std::env::temp_dir().join(format!(
            "md-viewer-missing-{}-{}.md",
            std::process::id(),
            now_epoch_secs()
        ));
        assert!(Tab::new(missing).is_err());
    }

    #[test]
    fn heading_parser_keeps_raw_shortcode_and_source_identity() {
        let markdown = "# Doc\n\n## Pin :pushpin:\n\n## Pin :pushpin:\n";
        let parsed = parse_headers(markdown);

        assert_eq!(parsed.outline_headers.len(), 3);
        assert_eq!(parsed.outline_headers[1].title, "Pin :pushpin:");
        assert_eq!(
            parsed.outline_headers[1].source_start,
            markdown.find("## Pin").unwrap()
        );
        assert_eq!(
            parsed.outline_headers[2].source_start,
            markdown.rfind("## Pin").unwrap()
        );
        assert_eq!(
            header_position_key(parsed.outline_headers[1].source_start),
            "heading-source:7"
        );
    }

    #[test]
    fn unknown_shortcode_heading_stays_raw() {
        let parsed = parse_headers("# Doc\n\n## Pin :not_a_gemoji:\n");
        assert_eq!(parsed.outline_headers[1].title, "Pin :not_a_gemoji:");
    }

    #[test]
    fn fold_all_keeps_the_heading_that_stays_visible() {
        let markdown =
            "# Guide\n\nIntro.\n\n## Install\n\n### Deep\n\ntext\n\n# Next\n\n## Usage\n";
        let headers = parse_headers(markdown).outline_headers;
        let titles: Vec<_> = headers.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, ["Guide", "Install", "Deep", "Next", "Usage"]);
        // Inside Guide's section, at any depth: Guide.
        assert_eq!(outermost_section(&headers, 0), Some(0));
        assert_eq!(outermost_section(&headers, 1), Some(0));
        assert_eq!(outermost_section(&headers, 2), Some(0));
        // The next top heading starts its own.
        assert_eq!(outermost_section(&headers, 3), Some(3));
        assert_eq!(outermost_section(&headers, 4), Some(3));
        assert_eq!(outermost_section(&headers, 5), None);
    }

    #[test]
    fn a_body_dash_block_lists_its_headings() {
        // #390: the block between the second pair of `---` lines is body
        // Markdown, so its heading is in the outline and the words count.
        let markdown = "---\ntitle: repro\n---\n\n---\n## B heading\nBody B\n---\n";
        let parsed = parse_headers(markdown);
        let titles: Vec<_> = parsed
            .outline_headers
            .iter()
            .map(|h| h.title.as_str())
            .collect();
        assert_eq!(titles, ["B heading", "Body B"]);
        assert_eq!(
            parsed.outline_headers[0].source_start,
            markdown.find("## B").unwrap()
        );
        // Front matter is not counted; the body's four words are.
        assert_eq!(count_words(markdown), 4);
    }

    /// A generated document of about `bytes`: headings, paragraphs, lists,
    /// code, a table and links, repeated.
    fn large_document(bytes: usize) -> String {
        let mut doc = String::with_capacity(bytes + 4096);
        let mut i = 0;
        while doc.len() < bytes {
            i += 1;
            doc.push_str(&format!(
                "## Section {i}\n\nParagraph {i} with **bold**, `code`, a [link](other.md) and enough words to wrap across the column more than once in a normal window.\n\n- item one of {i}\n- item two with *emphasis*\n  - nested item\n\n```rust\nfn section_{i}() -> u32 {{\n    {i}\n}}\n```\n\n| Name | Value |\n|------|-------|\n| a{i} | {i} |\n| b{i} | {i} |\n\n> A quote in section {i}.\n\n"
            ));
        }
        doc
    }

    #[test]
    #[ignore = "timing: cargo test --profile release-dev -- --ignored --nocapture split_mode_edit_cost"]
    fn split_mode_edit_cost_on_a_large_document() {
        // Devlog 215: in Split every keystroke gave the preview a new text
        // to parse and lay out, and the outline and word count parsed it
        // again every WORD_RECOUNT_INTERVAL.
        let ms = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
        for bytes in [300_000, 1_000_000, 3_000_000] {
            let path = reload_test_folder(&format!("split-large-{bytes}"));
            fs::write(&path, large_document(bytes)).unwrap();
            let ctx = egui::Context::default();
            let mut tab = Tab::new(path.clone()).unwrap();
            for _ in 0..60 {
                folding_pass(&ctx, &mut tab, vec![]);
            }
            let timed = |tab: &mut Tab| {
                let start = Instant::now();
                folding_pass(&ctx, tab, vec![]);
                ms(start)
            };
            let steady = (0..10).map(|_| timed(&mut tab)).fold(0.0, f64::max);
            let start = Instant::now();
            let _ = parse_document_with_stats(&tab.content, &tab.path);
            let parse = ms(start);
            let start = Instant::now();
            let words = count_words(&tab.content);
            let count = ms(start);
            let start = Instant::now();
            let events = egui_commonmark_extended::parse_with_front_matter(
                &tab.content,
                pulldown_cmark::Options::all(),
            )
            .count();
            let pulldown = ms(start);
            // One character typed near the top, as at the editor's place.
            let at = tab.content.find("Paragraph 3 ").unwrap();
            tab.content.insert(at, 'x');
            tab.split_edited(0.0);
            let first = timed(&mut tab);
            let after = (0..10).map(|_| timed(&mut tab)).fold(0.0, f64::max);
            eprintln!(
                "{bytes} bytes: steady pass {steady:.1} ms, first pass after a keystroke \
                 {first:.1} ms (worst of the next 10 {after:.1} ms); outline/word re-parse \
                 {parse:.1} ms, word count {count:.1} ms ({words} words), pulldown alone \
                 {pulldown:.1} ms ({events} events)"
            );
            let _ = fs::remove_dir_all(path.parent().unwrap());
        }
    }

    #[test]
    fn unsaved_edits_are_asked_about_only_where_an_action_loses_them() {
        // Devlog 214: closing, closing the others, a history step to another
        // document and quitting each name the tabs whose edits they drop.
        let folder = reload_test_folder("unsaved")
            .parent()
            .unwrap()
            .to_path_buf();
        let mut tabs = Vec::new();
        for name in ["a.md", "b.md", "c.md"] {
            let path = folder.join(name);
            fs::write(&path, format!("# {name}\n")).unwrap();
            tabs.push(Tab::new(path).unwrap());
        }
        tabs[1].content.push_str("edited\n");
        tabs[2].content.push_str("edited\n");
        let (a, b, c) = (tabs[0].id, tabs[1].id, tabs[2].id);
        assert!(!tabs[0].has_unsaved_edits() && tabs[1].has_unsaved_edits());
        assert!(unsaved_tabs_for(&tabs, AfterPrompt::CloseTab(a)).is_empty());
        assert_eq!(unsaved_tabs_for(&tabs, AfterPrompt::CloseTab(b)), [1]);
        assert_eq!(unsaved_tabs_for(&tabs, AfterPrompt::CloseOthers(a)), [1, 2]);
        assert_eq!(unsaved_tabs_for(&tabs, AfterPrompt::CloseOthers(c)), [1]);
        assert_eq!(unsaved_tabs_for(&tabs, AfterPrompt::Quit), [1, 2]);

        // Back within the document keeps the text; to another one it does not.
        let history = AfterPrompt::History { tab: b, back: true };
        assert!(unsaved_tabs_for(&tabs, history).is_empty(), "no step back");
        let here = tabs[1].path.clone();
        tabs[1].history_back.push(HistoryEntry {
            path: here,
            place: None,
        });
        assert!(unsaved_tabs_for(&tabs, history).is_empty(), "same document");
        let other = tabs[0].path.clone();
        tabs[1].history_back.push(HistoryEntry {
            path: other,
            place: None,
        });
        assert_eq!(unsaved_tabs_for(&tabs, history), [1]);
        let forward = AfterPrompt::History {
            tab: b,
            back: false,
        };
        assert!(unsaved_tabs_for(&tabs, forward).is_empty());

        // A closed tab's id names nothing.
        let gone = egui::Id::unique("gone");
        assert!(unsaved_tabs_for(&tabs, AfterPrompt::CloseTab(gone)).is_empty());

        // Standard input has nothing to save, so nothing to ask about.
        let mut stdin = Tab::from_stdin("# piped\n", &folder);
        stdin.content.push_str("changed");
        assert!(!stdin.has_unsaved_edits());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn saving_unsaved_tabs_writes_them_or_stops_at_the_first_failure() {
        let folder = reload_test_folder("unsaved-save")
            .parent()
            .unwrap()
            .to_path_buf();
        let path = folder.join("doc.md");
        fs::write(&path, "# Doc\n").unwrap();
        let mut tabs = vec![Tab::new(path.clone()).unwrap()];
        tabs[0].content = "# Doc\n\nNew text.\n".to_owned();
        assert_eq!(save_unsaved_tabs(&mut tabs, &[0]), Ok(()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "# Doc\n\nNew text.\n");
        assert!(!tabs[0].has_unsaved_edits());

        // A file whose folder is gone cannot be written: the error names it
        // and the edits stay unsaved, so the action that asked does not run.
        let lost = folder.join("lost");
        fs::create_dir_all(&lost).unwrap();
        let lost_doc = lost.join("note.md");
        fs::write(&lost_doc, "old\n").unwrap();
        tabs.push(Tab::new(lost_doc.clone()).unwrap());
        tabs[1].content = "new\n".to_owned();
        fs::remove_dir_all(&lost).unwrap();
        let error = save_unsaved_tabs(&mut tabs, &[1]).unwrap_err();
        assert!(error.contains("note.md"), "{error}");
        assert!(tabs[1].has_unsaved_edits());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_unsaved_question_names_the_document_and_what_happens_next() {
        let one = ["notes.md".to_owned()];
        let id = egui::Id::unique("t");
        assert_eq!(
            unsaved_prompt_text(&one, AfterPrompt::CloseTab(id)),
            "Save changes to notes.md before closing?"
        );
        assert_eq!(
            unsaved_prompt_text(
                &one,
                AfterPrompt::History {
                    tab: id,
                    back: true
                }
            ),
            "Save changes to notes.md before leaving it?"
        );
        let two = ["a.md".to_owned(), "b.md".to_owned()];
        assert_eq!(
            unsaved_prompt_text(&two, AfterPrompt::Quit),
            "2 documents have unsaved changes. Save them before quitting?"
        );
    }

    #[test]
    fn heading_parser_uses_commonmark_for_formatting_links_and_setext() {
        let markdown = concat!(
            "# **Bold** and `code` [link](guide.md)\n\n",
            "Setext title\n---\n\n",
            "~~~markdown\n# Hidden heading\n~~~\n",
        );
        let parsed = parse_headers(markdown);

        assert_eq!(parsed.outline_headers.len(), 2);
        assert_eq!(parsed.outline_headers[0].title, "Bold and code link");
        assert_eq!(parsed.outline_headers[0].level, 1);
        assert_eq!(parsed.outline_headers[1].title, "Setext title");
        assert_eq!(parsed.outline_headers[1].level, 2);
        assert_eq!(
            parsed.outline_headers[1].source_start,
            markdown.find("Setext").unwrap()
        );
    }

    #[test]
    fn bare_existing_markdown_path_is_registered_as_local_link() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-auto-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(root.join("docs")).unwrap();
        let document = root.join("index.md");
        fs::write(&document, "See docs/guide.md for details.").unwrap();
        fs::write(root.join("docs/guide.md"), "# Guide").unwrap();

        let links = parse_local_links("See docs/guide.md for details.", &document);
        assert_eq!(links, vec!["docs/guide.md"]);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inline_code_markdown_path_can_touch_chinese_prose_and_punctuation() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-inline-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(root.join("github/research/docs")).unwrap();
        let document = root.join("index.md");
        fs::write(&document, "# Index").unwrap();
        fs::write(root.join("github/research/docs/audit.md"), "# Audit").unwrap();

        let content = "触发文档：`github/research/docs/audit.md`：详细说明";
        assert_eq!(
            parse_local_links(content, &document),
            vec!["github/research/docs/audit.md"]
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nonexistent_bare_markdown_path_is_not_registered() {
        let document = std::env::temp_dir().join("md-viewer-auto-link-missing/index.md");
        assert!(parse_local_links("See missing.md for details.", &document).is_empty());
    }

    #[test]
    fn missing_explicit_link_surfaces_errors_without_changing_tab_or_history() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-missing-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("index.md");
        fs::write(&document, "[Missing](missing.md)").unwrap();

        assert_eq!(
            parse_local_links("[Missing](missing.md)", &document),
            ["missing.md"]
        );

        let mut tab = Tab::new(document.clone()).unwrap();
        let original_path = tab.path.clone();
        let canonicalize_error = root.join("missing.md").canonicalize().unwrap_err();
        let expected_error = format!("Unable to open missing.md: {canonicalize_error}");

        // Ctrl+click resolves before asking the app to create a new tab. This
        // is the same helper whose error result is assigned to the error bar.
        let (new_tab, error_message) = handle_local_link_click(&mut tab, "missing.md", true);
        assert!(new_tab.is_none());
        assert_eq!(error_message, Some(expected_error.clone()));
        assert_eq!(tab.path, original_path);
        assert!(tab.history_back.is_empty());
        assert!(tab.history_forward.is_empty());

        // Plain click goes through the same production result handler and
        // leaves the current tab intact.
        let (new_tab, error_message) = handle_local_link_click(&mut tab, "missing.md", false);
        assert!(new_tab.is_none());
        assert_eq!(error_message, Some(expected_error));
        assert_eq!(tab.path, original_path);
        assert!(tab.history_back.is_empty());
        assert!(tab.history_forward.is_empty());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fenced_and_indented_code_never_register_bare_markdown_paths() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-fenced-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let document = root.join("index.md");
        fs::write(&document, "# Index").unwrap();
        fs::write(root.join("guide.md"), "# Guide").unwrap();

        let code_blocks = concat!(
            "~~~text\nguide.md\n~~~\n\n",
            "````text\nguide.md\n````\n\n",
            "    guide.md\n",
        );
        assert!(parse_local_links(code_blocks, &document).is_empty());
        assert_eq!(parse_local_links("`guide.md`", &document), ["guide.md"]);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_file_uris_are_classified_as_local_links() {
        let document_dir = Path::new("/tmp/docs");
        for destination in [
            "data:text/plain,x.md",
            "javascript:void(0)/x.md",
            "unknownscheme://host/a.md",
            "mailto:guide.md",
        ] {
            assert!(!is_local_markdown_link(destination), "{destination}");
            assert_eq!(
                resolve_local_link_path(destination, document_dir).unwrap(),
                None,
                "{destination}"
            );
        }

        assert!(is_local_markdown_link("guide.md"));
        assert!(is_local_markdown_link("docs%20with%20spaces/guide.md"));
        assert_eq!(
            resolve_local_link_path("100%done.md", document_dir).unwrap(),
            Some(document_dir.join("100%done.md"))
        );

        let file_path = std::env::temp_dir().join("md-viewer-link-scheme-guide.md");
        let file_uri = url::Url::from_file_path(&file_path).unwrap().to_string();
        assert!(is_local_markdown_link(&file_uri));
        assert_eq!(
            resolve_local_link_path(&file_uri, document_dir).unwrap(),
            Some(file_path)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_drive_prefixes_are_not_treated_as_uri_schemes() {
        assert_eq!(explicit_uri_scheme(r"C:\docs\guide.md"), None);
        assert_eq!(explicit_uri_scheme("D:/docs/guide.md"), None);
        assert!(is_local_markdown_link(r"C:\docs\guide.md"));
        assert!(is_local_markdown_link("D:/docs/guide.md"));
    }

    #[test]
    fn explicit_non_file_schemes_are_not_registered_as_link_hooks() {
        let document = Path::new("/tmp/index.md");
        let content = concat!(
            "[data](data:text/plain,x.md) ",
            "[script](javascript:void(0)/x.md) ",
            "[unknown](unknownscheme://host/a.md)",
        );

        assert!(parse_local_links(content, document).is_empty());
    }

    #[test]
    fn absolute_path_and_file_uri_are_registered_as_local_links() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-auto-link-uri-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(root.join("docs with spaces")).unwrap();
        let document = root.join("index.md");
        let absolute_target = root.join("guide.md");
        let uri_target = root.join("docs with spaces/guide.md");
        fs::write(&document, "# Index").unwrap();
        fs::write(&absolute_target, "# Absolute guide").unwrap();
        fs::write(&uri_target, "# URI guide").unwrap();

        let absolute = absolute_target.to_string_lossy();
        let file_uri = url::Url::from_file_path(&uri_target).unwrap().to_string();
        let content = format!("`{absolute}` and `{file_uri}`");
        let links = parse_local_links(&content, &document);

        assert_eq!(links, vec![absolute.to_string(), file_uri]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn commonmark_reference_with_encoded_path_is_registered() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-reference-link-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(root.join("docs with spaces")).unwrap();
        let document = root.join("index.md");
        fs::write(&document, "# Index").unwrap();
        fs::write(root.join("docs with spaces/guide(1).md"), "# Guide").unwrap();

        let content =
            "Read [the guide][guide].\n\n[guide]: docs%20with%20spaces/guide(1).md \"Title\"";
        assert_eq!(
            parse_local_links(content, &document),
            vec!["docs%20with%20spaces/guide(1).md"]
        );
        assert!(
            resolve_local_link_path("docs%20with%20spaces/guide(1).md", &root)
                .unwrap()
                .is_some_and(|path| path.is_file())
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tab_path_navigation_tracks_back_and_forward_history() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-navigation-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        let first = root.join("first.md");
        let second = root.join("second.md");
        fs::write(&first, "# First").unwrap();
        fs::write(&second, "# Second").unwrap();

        let mut tab = Tab::new(first.canonicalize().unwrap()).unwrap();
        assert!(tab.navigate_to_path(&second).unwrap());
        assert_eq!(tab.path, second.canonicalize().unwrap());
        assert!(tab.can_go_back());
        assert!(!tab.can_go_forward());

        tab.navigate_back().unwrap();
        assert_eq!(tab.path, first.canonicalize().unwrap());
        assert!(tab.can_go_forward());

        tab.navigate_forward().unwrap();
        assert_eq!(tab.path, second.canonicalize().unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keyboard_scroll_target_moves_by_line_step() {
        assert_eq!(
            keyboard_scroll_target(100.0, 500.0, 2_000.0, KeyboardScrollAction::LineDown),
            148.0
        );
        assert_eq!(
            keyboard_scroll_target(100.0, 500.0, 2_000.0, KeyboardScrollAction::LineUp),
            52.0
        );
    }

    #[test]
    fn keyboard_scroll_target_moves_by_page_step() {
        assert_eq!(
            keyboard_scroll_target(1_000.0, 500.0, 3_000.0, KeyboardScrollAction::PageDown),
            1_450.0
        );
        assert_eq!(
            keyboard_scroll_target(1_000.0, 500.0, 3_000.0, KeyboardScrollAction::PageUp),
            550.0
        );
    }

    #[test]
    fn keyboard_scroll_target_clamps_to_document_bounds() {
        assert_eq!(
            keyboard_scroll_target(10.0, 500.0, 2_000.0, KeyboardScrollAction::PageUp),
            0.0
        );
        assert_eq!(
            keyboard_scroll_target(1_490.0, 500.0, 2_000.0, KeyboardScrollAction::PageDown),
            1_500.0
        );
    }

    #[test]
    fn keyboard_scroll_target_handles_short_documents() {
        assert_eq!(
            keyboard_scroll_target(25.0, 500.0, 300.0, KeyboardScrollAction::LineDown),
            0.0
        );
    }

    #[test]
    fn home_and_end_go_to_the_top_and_the_bottom() {
        let top = KeyboardScrollAction::Top;
        let bottom = KeyboardScrollAction::Bottom;
        assert_eq!(keyboard_scroll_target(1_234.0, 500.0, 2_000.0, top), 0.0);
        assert_eq!(keyboard_scroll_target(0.0, 500.0, 2_000.0, bottom), 1_500.0);
        assert_eq!(
            keyboard_scroll_target(1_500.0, 500.0, 2_000.0, bottom),
            1_500.0
        );
        // A document shorter than the pane does not scroll.
        assert_eq!(keyboard_scroll_target(0.0, 500.0, 300.0, bottom), 0.0);
        assert_eq!(keyboard_scroll_target(0.0, 500.0, 300.0, top), 0.0);
    }

    #[test]
    fn heading_keys_go_to_the_next_and_previous_heading() {
        // Forward: the next one, the first from above every heading, none
        // past the last.
        assert_eq!(adjacent_heading(None, false, 4, true), Some(0));
        assert_eq!(adjacent_heading(Some(0), true, 4, true), Some(1));
        assert_eq!(adjacent_heading(Some(1), false, 4, true), Some(2));
        assert_eq!(adjacent_heading(Some(3), true, 4, true), None);
        // Backward inside a section: its own heading first.
        assert_eq!(adjacent_heading(Some(2), false, 4, false), Some(2));
        assert_eq!(adjacent_heading(Some(0), false, 4, false), Some(0));
        // Backward at a heading: the one before, none before the first.
        assert_eq!(adjacent_heading(Some(2), true, 4, false), Some(1));
        assert_eq!(adjacent_heading(Some(0), true, 4, false), None);
        assert_eq!(adjacent_heading(None, false, 4, false), None);
        // No headings, or an index past them (the outline shrank).
        assert_eq!(adjacent_heading(None, false, 0, true), None);
        assert_eq!(adjacent_heading(Some(5), false, 4, false), None);
    }

    #[test]
    fn watcher_retry_sequence_stops_at_configured_limit() {
        assert_eq!(next_watcher_retry(0), Some(1));
        assert_eq!(next_watcher_retry(1), Some(2));
        assert_eq!(next_watcher_retry(2), Some(3));
        assert_eq!(next_watcher_retry(3), None);
        assert_eq!(next_watcher_retry(u32::MAX), None);
    }

    #[test]
    fn expand_all_leaves_directories_beyond_the_budget_unloaded() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-wide-explorer-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let limit = FileExplorer::BULK_EXPANSION_LIMIT;
        for i in 0..=limit {
            fs::create_dir_all(root.join(format!("dir-{i:04}"))).unwrap();
        }
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };

        assert!(explorer.expand_all());
        assert!(explorer.expanded_dirs.is_empty());
        let deadline = Instant::now() + Duration::from_secs(5);
        let truncated = loop {
            if let Some(truncated) = explorer.poll_pending_scan() {
                break truncated;
            }
            assert!(
                Instant::now() < deadline,
                "background expansion did not complete"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        let last_path = root.join(format!("dir-{limit:04}"));
        let beyond_budget = explorer.get_children(&last_path).is_none();
        let bulk_count = explorer.expanded_dirs.len();
        explorer.toggle_expanded(&last_path);
        explorer
            .expanded_dirs
            .insert(root.with_extension("old-root"));
        let (watches, _) = explorer.watch_directories();
        fs::remove_dir_all(root).unwrap();

        assert!(truncated);
        assert_eq!(bulk_count, limit);
        assert!(beyond_budget);
        assert!(explorer.is_expanded(&last_path));
        assert!(explorer.get_children(&last_path).is_some());
        assert_eq!(watches.len(), limit + 1);
        assert!(!watches.contains(&last_path));
    }

    #[test]
    fn refresh_keeps_a_pending_expand_all() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-refresh-expand-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        for i in 0..20 {
            fs::create_dir_all(root.join(format!("dir-{i:02}"))).unwrap();
        }
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };

        assert!(explorer.expand_all());
        // Refresh while the Expand All scan may still be running.
        explorer.refresh();
        let deadline = Instant::now() + Duration::from_secs(5);
        while explorer.pending_scan.is_some() {
            explorer.poll_pending_scan();
            assert!(Instant::now() < deadline, "scan did not complete");
            std::thread::sleep(Duration::from_millis(1));
        }
        let expanded = explorer.expanded_dirs.len();
        fs::remove_dir_all(root).unwrap();

        assert_eq!(expanded, 20, "Refresh dropped the pending Expand All");
    }

    #[test]
    fn watch_budget_skips_missing_folders_before_cutting() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-watch-missing-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let limit = FileExplorer::BULK_EXPANSION_LIMIT;
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };
        for i in 0..limit + 4 {
            let dir = root.join(format!("z-dir-{i:04}"));
            fs::create_dir_all(&dir).unwrap();
            explorer.expanded_dirs.insert(dir);
        }
        // Deleted folders that sort before the existing ones.
        for i in 0..limit {
            explorer
                .expanded_dirs
                .insert(root.join(format!("a-gone-{i:04}")));
        }

        let (watches, cut) = explorer.watch_directories();
        let missing = watches.iter().filter(|path| !path.is_dir()).count();
        fs::remove_dir_all(&root).unwrap();

        assert!(cut);
        assert_eq!(missing, 0);
        assert_eq!(watches.len(), limit + 1, "root plus a full budget");
    }

    #[test]
    fn visible_rows_follow_the_expanded_tree_in_display_order() {
        let dir = |path: &str, children: Option<Vec<FileTreeNode>>| FileTreeNode::Directory {
            path: PathBuf::from(path),
            name: path.rsplit('/').next().unwrap().to_owned(),
            modified: None,
            children,
        };
        let file = |path: &str| FileTreeNode::File {
            path: PathBuf::from(path),
            name: path.rsplit('/').next().unwrap().to_owned(),
            modified: None,
        };
        let tree = vec![
            dir(
                "r/a",
                Some(vec![
                    dir("r/a/deep", Some(vec![file("r/a/deep/x.md")])),
                    file("r/a/y.md"),
                ]),
            ),
            // Collapsed: its loaded children are not listed.
            dir("r/b", Some(vec![file("r/b/hidden.md")])),
            // Expanded but not loaded yet: listed, children to load.
            dir("r/c", None),
            file("r/top.md"),
        ];
        let expanded: HashSet<PathBuf> = ["r/a", "r/a/deep", "r/c"]
            .into_iter()
            .map(PathBuf::from)
            .collect();

        let mut rows = Vec::new();
        let mut unloaded = Vec::new();
        FileExplorer::visible_rows(&tree, &expanded, 0, &mut rows, &mut unloaded);
        let listed: Vec<(usize, &str)> = rows
            .iter()
            .map(|(depth, node)| (*depth, node.name()))
            .collect();

        assert_eq!(
            listed,
            [
                (0, "a"),
                (1, "deep"),
                (2, "x.md"),
                (1, "y.md"),
                (0, "b"),
                (0, "c"),
                (0, "top.md")
            ]
        );
        assert_eq!(unloaded, [PathBuf::from("r/c")]);
    }

    #[test]
    fn saved_expansion_is_bounded_and_order_independent() {
        let limit = FileExplorer::BULK_EXPANSION_LIMIT;
        let parent = PathBuf::from("root").join("z-parent");
        let child = parent.join("child");
        let mut paths = (0..limit)
            .map(|i| {
                PathBuf::from("root")
                    .join("a-parent")
                    .join(format!("dir-{i:04}"))
            })
            .collect::<Vec<_>>();
        paths.extend([parent.clone(), child.clone()]);
        let mut explorer = FileExplorer::default();

        assert!(explorer.restore_expansion(paths.clone(), None));
        assert_eq!(explorer.expanded_dirs.len(), limit);
        assert!(explorer.is_expanded(&parent));
        let first = explorer.expanded_dirs.clone();
        paths.reverse();
        assert!(explorer.restore_expansion(paths, None));
        assert_eq!(explorer.expanded_dirs, first);

        assert!(!explorer.restore_expansion(vec![child.clone(), parent.clone()], None));
        assert_eq!(explorer.expanded_dirs, HashSet::from([parent, child]));
    }

    #[test]
    fn saved_expansion_keeps_the_current_root_when_it_is_cut() {
        let limit = FileExplorer::BULK_EXPANSION_LIMIT;
        // A root opened earlier, at the same depth and sorting first: without
        // a preference its paths take every slot.
        let old_root = PathBuf::from("a-old-root");
        let current = PathBuf::from("b-current-root");
        let mut paths: Vec<_> = (0..limit)
            .map(|i| old_root.join(format!("o{i:04}")))
            .collect();
        paths.extend((0..limit).map(|i| current.join(format!("d{i:04}"))));
        let mut explorer = FileExplorer::default();

        assert!(explorer.restore_expansion(paths, Some(&current)));
        assert_eq!(explorer.expanded_dirs.len(), limit);
        let outside: Vec<_> = explorer
            .expanded_dirs
            .iter()
            .filter(|path| !path.starts_with(&current))
            .collect();
        assert!(
            outside.is_empty(),
            "kept paths outside the root: {outside:?}"
        );

        // Under the budget nothing is dropped, so returning to the earlier
        // root still finds its folders open.
        let kept = vec![old_root.join("o0000"), current.join("d0000")];
        assert!(!explorer.restore_expansion(kept.clone(), Some(&current)));
        assert_eq!(explorer.expanded_dirs, HashSet::from_iter(kept));
    }

    #[test]
    fn expand_all_stops_before_the_explorer_lists_too_many_rows() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-rows-explorer-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        // Few enough folders for the directory budget, but each lists 30
        // entries, so expanding them all would list far more rows.
        let (folders, entries) = (100, 30);
        for i in 0..folders {
            for j in 0..entries {
                fs::create_dir_all(root.join(format!("d{i:03}")).join(format!("e{j:02}"))).unwrap();
            }
        }
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };

        assert!(explorer.expand_all());
        let deadline = Instant::now() + Duration::from_secs(5);
        let truncated = loop {
            if let Some(truncated) = explorer.poll_pending_scan() {
                break truncated;
            }
            assert!(
                Instant::now() < deadline,
                "background expansion did not complete"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        let expanded = explorer.expanded_dirs.clone();
        fs::remove_dir_all(&root).unwrap();

        // The top level is always listed; each expanded folder adds its entries.
        let fit = (FileExplorer::BULK_ROW_LIMIT - folders) / entries;
        assert!(truncated);
        assert_eq!(expanded.len(), fit);
        let rows = folders + expanded.len() * entries;
        assert!(rows <= FileExplorer::BULK_ROW_LIMIT, "{rows} rows listed");
        // Still level by level and in order: the first `fit` folders.
        for i in 0..fit {
            assert!(expanded.contains(&root.join(format!("d{i:03}"))));
        }
    }

    #[test]
    fn expand_all_opens_shallow_directories_before_deep_ones() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-deep-explorer-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        // The first directory in name order holds more directories than the
        // budget; its siblings each hold one.
        for i in 0..30 {
            for j in 0..10 {
                fs::create_dir_all(
                    root.join("a")
                        .join(format!("x{i:02}"))
                        .join(format!("y{j:02}")),
                )
                .unwrap();
            }
        }
        let siblings: Vec<PathBuf> = ('b'..='z').map(|c| root.join(c.to_string())).collect();
        for sibling in &siblings {
            fs::create_dir_all(sibling.join("sub")).unwrap();
        }
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            ..Default::default()
        };

        assert!(explorer.expand_all());
        let deadline = Instant::now() + Duration::from_secs(5);
        let truncated = loop {
            if let Some(truncated) = explorer.poll_pending_scan() {
                break truncated;
            }
            assert!(
                Instant::now() < deadline,
                "background expansion did not complete"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        let expanded = explorer.expanded_dirs.clone();
        fs::remove_dir_all(&root).unwrap();

        assert!(truncated);
        assert_eq!(expanded.len(), FileExplorer::BULK_EXPANSION_LIMIT);
        let collapsed: Vec<_> = siblings
            .iter()
            .flat_map(|sibling| [sibling.clone(), sibling.join("sub")])
            .chain((0..30).map(|i| root.join("a").join(format!("x{i:02}"))))
            .filter(|path| !expanded.contains(path))
            .collect();
        assert!(
            collapsed.is_empty(),
            "shallow directories left collapsed: {collapsed:?}"
        );
    }

    #[test]
    fn collapse_all_discards_a_pending_bulk_expansion() {
        let root = PathBuf::from("root");
        let expanded = HashSet::from([root.join("docs")]);
        let (tx, rx) = mpsc::channel();
        tx.send(ExplorerScanResult {
            root: root.clone(),
            sort_order: SortOrder::NameAsc,
            tree: Vec::new(),
            bulk_expansion: Some((expanded.clone(), false)),
        })
        .unwrap();
        let mut explorer = FileExplorer {
            root: Some(root),
            expanded_dirs: expanded,
            pending_scan: Some(PendingExplorerScan {
                receiver: rx,
                expands_all: true,
                discarded: false,
            }),
            ..Default::default()
        };

        explorer.collapse_all();

        assert_eq!(explorer.poll_pending_scan(), None);
        assert!(explorer.pending_scan.is_none());
        assert!(explorer.expanded_dirs.is_empty());
    }

    #[test]
    fn asynchronous_explorer_result_restores_expanded_children() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-explorer-refresh-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let expanded = root.join("docs");
        fs::create_dir_all(&expanded).unwrap();
        fs::write(expanded.join("guide.md"), "# Guide").unwrap();

        let (tx, rx) = mpsc::channel();
        tx.send(ExplorerScanResult {
            root: root.clone(),
            sort_order: SortOrder::NameAsc,
            tree: FileExplorer::scan_directory_shallow(&root, SortOrder::NameAsc),
            bulk_expansion: None,
        })
        .unwrap();
        let mut explorer = FileExplorer {
            root: Some(root.clone()),
            expanded_dirs: HashSet::from([expanded.clone()]),
            pending_scan: Some(PendingExplorerScan {
                receiver: rx,
                expands_all: false,
                discarded: false,
            }),
            ..Default::default()
        };

        assert_eq!(explorer.poll_pending_scan(), Some(false));
        assert!(explorer
            .get_children(&expanded)
            .is_some_and(|children| children.iter().any(|node| node.name() == "guide.md")));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_root_scan_runs_asynchronously_and_restores_expansion() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-local-explorer-scan-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let expanded = root.join("docs");
        fs::create_dir_all(&expanded).unwrap();
        fs::write(expanded.join("guide.md"), "# Guide").unwrap();

        let mut explorer = FileExplorer {
            expanded_dirs: HashSet::from([expanded.clone()]),
            ..Default::default()
        };
        explorer.set_root(root.clone());

        let deadline = Instant::now() + Duration::from_secs(2);
        while explorer.pending_scan.is_some() && Instant::now() < deadline {
            explorer.poll_pending_scan();
            std::thread::sleep(Duration::from_millis(1));
        }

        assert!(explorer.pending_scan.is_none());
        assert!(explorer
            .get_children(&expanded)
            .is_some_and(|children| children.iter().any(|node| node.name() == "guide.md")));

        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn targeted_explorer_refresh_preserves_unrelated_subtrees() {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-targeted-refresh-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        let docs = root.join("docs");
        let notes = root.join("notes");
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(&notes).unwrap();
        fs::write(docs.join("old.md"), "# Old").unwrap();
        fs::write(notes.join("keep.md"), "# Keep").unwrap();

        let mut explorer = FileExplorer::default();
        explorer.set_root(root.clone());
        // set_root scans asynchronously since #84: drain the pending scan
        // before interacting with the tree.
        let deadline = Instant::now() + Duration::from_secs(2);
        while explorer.pending_scan.is_some() && Instant::now() < deadline {
            explorer.poll_pending_scan();
            std::thread::sleep(Duration::from_millis(1));
        }
        explorer.toggle_expanded(&docs);
        explorer.toggle_expanded(&notes);
        fs::write(docs.join("new.md"), "# New").unwrap();

        explorer.refresh_directory(&docs);

        assert!(explorer
            .get_children(&docs)
            .is_some_and(|children| children.iter().any(|node| node.name() == "new.md")));
        assert!(explorer
            .get_children(&notes)
            .is_some_and(|children| children.iter().any(|node| node.name() == "keep.md")));
        assert!(explorer.is_expanded(&docs));
        assert!(explorer.is_expanded(&notes));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tab_bar_shows_unless_hidden_and_always_while_editing() {
        assert!(tab_bar_visible(true, false));
        assert!(tab_bar_visible(true, true));
        assert!(!tab_bar_visible(false, false));
        assert!(tab_bar_visible(false, true));
    }

    #[test]
    fn code_line_numbers_survive_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            code_line_numbers: Some(true),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        assert_eq!(restored.code_line_numbers, Some(true));

        // A state file from before devlog 189 has no field: numbers stay off.
        let mut old_storage = MemoryStorage(HashMap::new());
        eframe::Storage::set_string(&mut old_storage, APP_KEY, "()".to_owned());
        let old: PersistedState =
            eframe::get_value(&old_storage, APP_KEY).expect("old state decodes");
        assert!(!old.code_line_numbers.unwrap_or(false));
    }

    #[test]
    fn code_themes_survive_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            code_theme_dark: Some("Mine".to_owned()),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        let themes =
            code_theme::CodeThemes::new(restored.code_theme_dark, restored.code_theme_light);
        assert_eq!(themes.dark, "Mine");
        assert_eq!(themes.light, code_theme::DEFAULT_CODE_THEME_LIGHT);
    }

    #[test]
    fn hidden_tab_bar_survives_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            show_tab_bar: Some(false),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        assert_eq!(restored.show_tab_bar, Some(false));

        // A state file written before #208 has no field; the bar stays visible.
        let mut old_storage = MemoryStorage(HashMap::new());
        eframe::Storage::set_string(&mut old_storage, APP_KEY, "()".to_owned());
        let old: PersistedState =
            eframe::get_value(&old_storage, APP_KEY).expect("pre-#208 state decodes");
        assert_eq!(old.show_tab_bar, None);
        assert!(old.show_tab_bar.unwrap_or(true));
    }

    #[test]
    fn persisted_sidebar_widths_are_sanitized() {
        assert_eq!(restored_sidebar_width(Some(320.0), 200.0), 320.0);
        assert_eq!(restored_sidebar_width(Some(20.0), 200.0), SIDEBAR_MIN_WIDTH);
        assert_eq!(restored_sidebar_width(Some(f32::NAN), 200.0), 200.0);
        assert_eq!(restored_sidebar_width(Some(f32::INFINITY), 200.0), 200.0);
        assert_eq!(restored_sidebar_width(None, 200.0), 200.0);
    }

    #[test]
    fn sidebars_are_capped_so_the_document_keeps_its_room() {
        // The default widths fit the default window (1040 pt): nothing changes.
        let cap = sidebar_cap(1040.0, 2);
        assert_eq!(cap, 220.0);
        assert!(EXPLORER_DEFAULT_WIDTH.max(OUTLINE_DEFAULT_WIDTH) <= cap);

        // A 1440 px portrait monitor at 122 % zoom: 404/458 pt sidebars left
        // the document about 320 pt. Capped, it keeps 600.
        let window = 1180.0;
        let cap = sidebar_cap(window, 2);
        assert_eq!(cap, 290.0);
        let (explorer, outline) = (404.0_f32.min(cap), 458.0_f32.min(cap));
        assert_eq!(window - explorer - outline, CONTENT_OPTIMAL_WIDTH);

        // A 2560 px monitor at the same zoom leaves the chosen widths alone.
        let cap = sidebar_cap(2098.0, 2);
        assert!(404.0_f32.max(458.0) < cap);

        // One sidebar may use all the room the document leaves.
        assert_eq!(sidebar_cap(window, 1), window - CONTENT_OPTIMAL_WIDTH);
        assert_eq!(sidebar_cap(window, 0), sidebar_cap(window, 1));

        // A window narrower than 1000 pt keeps 60 % for the document, and no
        // sidebar goes below its minimum width.
        assert!((sidebar_cap(800.0, 2) - 160.0).abs() < 1e-3);
        assert!((sidebar_cap(400.0, 1) - 160.0).abs() < 1e-3);
        assert_eq!(sidebar_cap(150.0, 2), SIDEBAR_MIN_WIDTH);

        // A window of unknown width caps nothing.
        for window in [0.0, -5.0, f32::NAN, f32::INFINITY] {
            assert_eq!(sidebar_cap(window, 2), f32::INFINITY, "window {window}");
        }
    }

    #[test]
    fn only_a_resize_by_the_user_changes_a_sidebars_chosen_width() {
        let capped = |resizing| SidebarSizing {
            width: 290.0,
            cap: 290.0,
            resizing,
        };
        // Drawn at the cap, or squeezed by a tiny window: not a choice.
        assert_eq!(capped(false).chosen_after(404.0, 290.0), 404.0);
        assert_eq!(capped(false).chosen_after(404.0, 50.0), 404.0);
        // Dragged against the cap: the wider choice stays for a wider window.
        assert_eq!(capped(true).chosen_after(404.0, 290.0), 404.0);
        assert_eq!(capped(true).chosen_after(404.0, 290.4), 404.0);
        // Dragged narrower: that is the new width.
        assert_eq!(capped(true).chosen_after(404.0, 250.0), 250.0);
        // Never below the minimum, even where egui squeezed the panel.
        assert_eq!(capped(true).chosen_after(404.0, 30.0), SIDEBAR_MIN_WIDTH);
    }

    /// One preview pass of `tab` in a pane `height` points tall, wired like
    /// `render_tab_content`: its scroll requests, the reload anchor, and
    /// `record_preview_pass` after it (devlog 157).
    fn preview_pass(ctx: &egui::Context, tab: &mut Tab, height: f32) {
        preview_pass_sized(ctx, tab, egui::vec2(640.0, height));
    }

    /// `preview_pass` in a window of `size`.
    fn preview_pass_sized(ctx: &egui::Context, tab: &mut Tab, size: egui::Vec2) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            ..Default::default()
        };
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let (pending, measure_target) = tab.take_scroll_requests();
                    let output = CommonMarkViewer::new()
                        .default_width(Some(600))
                        .progressive_measure(true)
                        .content_version(tab.content_version)
                        .pending_scroll_offset(pending)
                        .measure_to_source(measure_target)
                        .scroll_anchor(tab.reload_anchor.as_ref().map(|held| held.anchor))
                        .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
                    let body = ui.text_style_height(&egui::TextStyle::Body);
                    tab.record_preview_pass(&output, body);
                });
            });
        });
        out.textures_delta.clear();
    }

    /// `preview_pass` with md-viewer's folding (`with_folding`) and pointer
    /// `events`. Returns each painted text with its rect, and the centres of
    /// the filled triangles painted: the fold toggles.
    fn folding_pass(
        ctx: &egui::Context,
        tab: &mut Tab,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, egui::Rect)>, Vec<egui::Pos2>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, 400.0),
            )),
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let (pending, measure_target) = tab.take_scroll_requests();
                    let output = with_folding(CommonMarkViewer::new(), &tab.path)
                        .default_width(Some(600))
                        .progressive_measure(true)
                        .content_version(tab.content_version)
                        .pending_scroll_offset(pending)
                        .measure_to_source(measure_target)
                        .scroll_anchor(tab.reload_anchor.as_ref().map(|held| held.anchor))
                        .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
                    let body = ui.text_style_height(&egui::TextStyle::Body);
                    tab.record_preview_pass(&output, body);
                });
            });
        });
        out.textures_delta.clear();
        fn collect(
            shape: &egui::Shape,
            texts: &mut Vec<(String, egui::Rect)>,
            toggles: &mut Vec<egui::Pos2>,
        ) {
            match shape {
                egui::Shape::Text(text) => texts.push((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                egui::Shape::Path(path) if path.points.len() == 3 && path.closed => {
                    let sum = path
                        .points
                        .iter()
                        .fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2());
                    toggles.push((sum / 3.0).to_pos2());
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts, toggles)),
                _ => {}
            }
        }
        let (mut texts, mut toggles) = (Vec::new(), Vec::new());
        for clipped in &out.shapes {
            collect(&clipped.shape, &mut texts, &mut toggles);
        }
        (texts, toggles)
    }

    /// Click the fold toggle beside the heading that says `heading`.
    fn click_fold_toggle(ctx: &egui::Context, tab: &mut Tab, heading: &str) {
        let (texts, toggles) = folding_pass(ctx, tab, vec![]);
        let rect = texts
            .iter()
            .find(|(text, _)| text == heading)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("{heading:?} not painted"));
        let at = *toggles
            .iter()
            .find(|at| at.y >= rect.top() && at.y <= rect.bottom())
            .expect("a toggle beside the heading");
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        folding_pass(ctx, tab, vec![egui::Event::PointerMoved(at)]);
        folding_pass(ctx, tab, vec![button(true)]);
        folding_pass(ctx, tab, vec![button(false)]);
        for _ in 0..4 {
            folding_pass(ctx, tab, vec![]);
        }
    }

    #[test]
    fn jumps_into_a_folded_section_unfold_it() {
        // Devlog 195: the outline, footnote and change jumps (`jump_to_source`)
        // and a Back/Forward place (`go_to_place`) all land inside a folded
        // section by unfolding it.
        let document = reload_test_folder("heading-fold");
        let content = format!(
            "# Guide\n\nIntro.\n\n## Install\n\n{}### Deep\n\nDeep text.\n\n## Usage\n\nUsage text.\n",
            "Install paragraph with a few words.\n\n".repeat(30)
        );
        fs::write(&document, &content).unwrap();
        let ctx = egui::Context::default();
        let mut tab = Tab::new(document.clone()).unwrap();
        for _ in 0..4 {
            folding_pass(&ctx, &mut tab, vec![]);
        }
        let deep = content.find("### Deep").unwrap();
        let deep_text = content.find("Deep text").unwrap();
        let deep_key = header_position_key(deep);
        let deep_index = tab
            .outline_headers
            .iter()
            .position(|header| header.source_start == deep)
            .expect("the outline lists the heading inside the fold");
        let fold = |tab: &mut Tab| {
            tab.pending_scroll_offset = Some(0.0);
            for _ in 0..3 {
                folding_pass(&ctx, tab, vec![]);
            }
            if tab.cache.get_header_position(&deep_key).is_some() {
                click_fold_toggle(&ctx, tab, "Install");
            }
            assert!(
                tab.cache.get_header_position(&deep_key).is_none(),
                "the section did not fold"
            );
            assert_eq!(
                tab.outline_headers.len(),
                4,
                "the outline keeps every heading"
            );
        };
        let lands = |tab: &mut Tab, how: &str| {
            for _ in 0..8 {
                folding_pass(&ctx, tab, vec![]);
            }
            assert!(
                tab.cache.get_header_position(&deep_key).is_some(),
                "{how} did not unfold the section"
            );
            // `render_tab_content` resolves a landed jump after the pass;
            // this pass does not, so let go of it here.
            tab.pending_header_jump = None;
            tab.pending_change_jump = None;
            tab.reload_anchor = None;
        };

        fold(&mut tab);
        tab.jump_to_header(deep_index);
        lands(&mut tab, "an outline click");

        fold(&mut tab);
        tab.jump_to_source(deep_text);
        lands(&mut tab, "a source jump");

        fold(&mut tab);
        tab.go_to_place(Some(ReadingPlace {
            source: deep_text,
            delta: 0.0,
        }));
        lands(&mut tab, "a Back/Forward place");

        // The find bar still finds text inside a fold.
        fold(&mut tab);
        assert_eq!(find_matches(&tab.content, "Deep text", &[]).len(), 1);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    /// `preview_pass`, with the outline's active heading updated inside each
    /// pass as `render_tab_content` does: also in a pass egui discards and
    /// runs again within the same frame.
    fn preview_pass_with_outline(ctx: &egui::Context, tab: &mut Tab, height: f32) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, height),
            )),
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            ..Default::default()
        };
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let (pending, measure_target) = tab.take_scroll_requests();
                    let output = CommonMarkViewer::new()
                        .default_width(Some(600))
                        .progressive_measure(true)
                        .content_version(tab.content_version)
                        .pending_scroll_offset(pending)
                        .measure_to_source(measure_target)
                        .scroll_anchor(tab.reload_anchor.as_ref().map(|held| held.anchor))
                        .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
                    let body = ui.text_style_height(&egui::TextStyle::Body);
                    tab.record_preview_pass(&output, body);
                    tab.update_active_header(body);
                });
            });
        });
        out.textures_delta.clear();
    }

    /// `count` wrapping paragraphs, each with its number.
    fn numbered_paragraphs(word: &str, count: usize) -> String {
        (0..count)
            .map(|i| {
                format!(
                    "{word} {i} has enough words in it to wrap onto a second line \
                     in a pane this narrow, and then some more.\n\n"
                )
            })
            .collect()
    }

    /// A tab on `content` scrolled to `offset`, after enough passes that
    /// nothing moves.
    fn tab_at(ctx: &egui::Context, document: &Path, offset: f32) -> Tab {
        let mut tab = Tab::new(document.to_path_buf()).unwrap();
        for _ in 0..3 {
            preview_pass(ctx, &mut tab, 400.0);
        }
        tab.pending_scroll_offset = Some(offset);
        for _ in 0..4 {
            preview_pass(ctx, &mut tab, 400.0);
        }
        tab
    }

    /// The text of the block at the top of the pane and its distance above it.
    fn top_of_pane(tab: &Tab) -> (String, f32) {
        let block = tab
            .cache
            .measured_blocks(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a block at the top");
        let text = tab.content[block.source.clone()].chars().take(14).collect();
        (text, tab.scroll_offset - block.top)
    }

    /// Where the block holding `text` starts, relative to the top of the pane.
    fn distance_above_pane(tab: &Tab, text: &str) -> f32 {
        let source = tab.content.find(text).expect("in the text");
        let top = tab
            .cache
            .measured_block_top(tab.id, source)
            .expect("measured");
        tab.scroll_offset - top
    }

    #[test]
    fn the_outline_shows_for_headings_or_for_linking_notes() {
        assert!(outline_panel_shown(true, Some(true), false));
        assert!(
            outline_panel_shown(true, Some(false), true),
            "no headings, linked"
        );
        assert!(
            !outline_panel_shown(true, Some(false), false),
            "no headings, no links"
        );
        assert!(
            !outline_panel_shown(false, Some(true), true),
            "the outline is off"
        );
        assert!(!outline_panel_shown(true, None, true), "no tab");
    }

    #[test]
    fn a_deleted_documents_folds_are_forgotten_at_start() {
        let dir = std::env::temp_dir().join(format!("mdv-fold-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("kept.md");
        let gone = dir.join("gone.md");
        fs::write(&kept, "# Kept\n").unwrap();
        fs::write(&gone, "# Gone\n").unwrap();
        let mut memory = fold_memory::FoldMemory::default();
        memory.record(&kept, &[(1, false)]);
        memory.record(&gone, &[(2, true)]);
        // A GVFS path is never checked, so it stays.
        let remote = PathBuf::from("/run/user/1000/gvfs/sftp:host=x/notes.md");
        memory.record(&remote, &[(3, false)]);
        fs::remove_file(&gone).unwrap();

        let restored = restored_fold_memory(memory.saved());
        assert!(
            restored.get(&kept).is_some(),
            "an existing document keeps its folds"
        );
        assert!(
            restored.get(&gone).is_none(),
            "a deleted document's folds are forgotten"
        );
        assert!(
            restored.get(&remote).is_some(),
            "a network path is not checked"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bookmark_jump_opens_the_fold_holding_it_and_bookmarks_persist() {
        // Devlog 211: a bookmark in a folded section is reached, the section
        // opening; the session state carries the bookmarks.
        let document = reload_test_folder("bookmarks");
        fs::write(
            &document,
            "# Guide\n\nIntro.\n\n## Install\n\nInstall text.\n\n## Usage\n\nUsage text.\n",
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut tab = Tab::new(document.clone()).unwrap();
        let mut memory = bookmarks::BookmarkMemory::default();
        let at = tab.content.find("Install text").unwrap();
        assert!(memory.add(&tab.path, &tab.content, at));
        for _ in 0..4 {
            folding_pass(&ctx, &mut tab, vec![]);
        }
        click_fold_toggle(&ctx, &mut tab, "Install");
        let painted = |texts: &[(String, egui::Rect)], needle: &str| {
            texts.iter().any(|(text, _)| text.contains(needle))
        };
        let (texts, _) = folding_pass(&ctx, &mut tab, vec![]);
        assert!(!painted(&texts, "Install text"), "the section did not fold");

        let bookmark = memory.get(&tab.path)[0].clone();
        let source = bookmarks::locate(&tab.content, &bookmark).unwrap();
        assert_eq!(source, at);
        tab.go_to_place(Some(ReadingPlace {
            source,
            delta: -BOOKMARK_INSET,
        }));
        for _ in 0..4 {
            folding_pass(&ctx, &mut tab, vec![]);
        }
        let (texts, _) = folding_pass(&ctx, &mut tab, vec![]);
        assert!(
            painted(&texts, "Install text"),
            "the jump left the fold shut"
        );

        let mut storage = MemoryStorage(HashMap::new());
        let state = PersistedState {
            bookmarks: Some(memory.saved()),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).unwrap();
        let restored = restored_bookmarks(restored.bookmarks.unwrap());
        assert_eq!(restored.get(&tab.path), memory.get(&tab.path));
        // State written before devlog 211 has none.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(APP_KEY.to_owned(), "()".to_owned())])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert!(legacy.bookmarks.is_none());
        // A deleted document's bookmarks are dropped at start.
        let _ = fs::remove_file(&document);
        assert!(restored_bookmarks(memory.saved()).get(&tab.path).is_empty());
    }

    #[test]
    fn folds_are_remembered_per_document_and_survive_a_restart() {
        // Devlog 200: a tab that leaves a document keeps its folds for the
        // app, the session state carries them, and a new run's tab on the
        // same file is folded from its first pass.
        let document = reload_test_folder("fold-memory");
        fs::write(
            &document,
            "# Guide\n\nIntro.\n\n## Install\n\nInstall text.\n\n## Usage\n\nUsage text.\n",
        )
        .unwrap();
        let other = document.with_file_name("other.md");
        fs::write(&other, "# Other\n\n## Install\n\nOther install text.\n").unwrap();
        let painted = |texts: &[(String, egui::Rect)], needle: &str| {
            texts.iter().any(|(text, _)| text.contains(needle))
        };

        let ctx = egui::Context::default();
        let mut memory = fold_memory::FoldMemory::default();
        let mut tabs = vec![Tab::new(document.clone()).unwrap()];
        let path = tabs[0].path.clone();
        sync_folds(&mut memory, &mut tabs);
        for _ in 0..4 {
            folding_pass(&ctx, &mut tabs[0], vec![]);
        }
        click_fold_toggle(&ctx, &mut tabs[0], "Install");
        let (texts, _) = folding_pass(&ctx, &mut tabs[0], vec![]);
        assert!(!painted(&texts, "Install text"), "the section did not fold");

        // Another document in the same tab: the first one's folds are
        // remembered, and the other's heading of the same name is open.
        assert!(tabs[0].navigate_to_path(&other).unwrap());
        sync_folds(&mut memory, &mut tabs);
        let states = memory
            .get(&path)
            .expect("the folds were remembered")
            .to_vec();
        assert_eq!(states.len(), 1);
        assert!(!states[0].1);
        for _ in 0..4 {
            folding_pass(&ctx, &mut tabs[0], vec![]);
        }
        let (texts, _) = folding_pass(&ctx, &mut tabs[0], vec![]);
        assert!(painted(&texts, "Other install text"));

        // The session state carries them.
        let mut storage = MemoryStorage(HashMap::new());
        let state = PersistedState {
            fold_states: Some(memory.saved()),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).unwrap();
        let mut memory = fold_memory::FoldMemory::from_saved(restored.fold_states.unwrap());
        assert_eq!(memory.get(&path), Some(&states[..]));
        // State written before devlog 200 has none.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(APP_KEY.to_owned(), "()".to_owned())])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert!(legacy.fold_states.is_none());

        // A new run: a new context and tab, folded from the first pass.
        let ctx = egui::Context::default();
        let mut tabs = vec![Tab::new(document.clone()).unwrap()];
        sync_folds(&mut memory, &mut tabs);
        let (texts, _) = folding_pass(&ctx, &mut tabs[0], vec![]);
        assert!(painted(&texts, "Install"), "the heading row stays");
        assert!(
            !painted(&texts, "Install text"),
            "the restored document was not folded"
        );
        assert!(painted(&texts, "Usage text"));

        // A reload keeps them in the tab, so saving still finds them.
        fs::write(
            &document,
            "# Guide\n\nIntro, edited.\n\n## Install\n\nInstall text.\n\n## Usage\n\nUsage text.\n",
        )
        .unwrap();
        tabs[0].reload().unwrap();
        assert_eq!(tabs[0].folds_to_remember(), Some(&states[..]));

        // Unfolded again and closed: nothing is kept for the document.
        for _ in 0..4 {
            folding_pass(&ctx, &mut tabs[0], vec![]);
        }
        click_fold_toggle(&ctx, &mut tabs[0], "Install");
        let mut closed = tabs.remove(0);
        remember_tab_folds(&mut memory, &mut closed);
        assert_eq!(memory.get(&path), None);
    }

    fn reload_test_folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "md-viewer-157-{name}-{}-{}",
            std::process::id(),
            now_epoch_secs()
        ));
        fs::create_dir_all(&root).unwrap();
        root.join("doc.md")
    }

    #[test]
    fn the_unit_at_the_middle_of_the_pane_and_how_far_into_it() {
        let unit = |start: usize, top: f32, bottom: f32| egui_commonmark_extended::MeasuredBlock {
            source: start..start + 10,
            top,
            bottom,
        };
        let units = [
            unit(0, 100.0, 140.0),
            unit(20, 140.0, 200.0),
            unit(40, 200.0, 260.0),
        ];
        // The middle at 150 is 10 points into the unit that starts at 140.
        assert_eq!(middle_unit(&units, 150.0), Some((20, 10.0)));
        // On a unit's top edge, that unit.
        assert_eq!(middle_unit(&units, 200.0), Some((40, 0.0)));
        // Nothing spans it: the first unit given, measured from its top.
        assert_eq!(middle_unit(&units[..1], 90.0), Some((0, -10.0)));
        assert_eq!(middle_unit(&[], 150.0), None);
    }

    #[test]
    fn a_zoom_anchor_puts_its_point_at_the_middle_of_the_new_pane() {
        let anchor = ZoomAnchor {
            source: 7,
            into: 30.0,
            zoom: 1.25,
        };
        // A source anchor's delta is how far the pane's top is below the
        // unit's top: the point 30 points into the unit sits 200 points down
        // a 400-point pane when the pane's top is 170 points above the unit.
        assert_eq!(
            zoom_scroll_anchor(anchor, 400.0),
            ScrollAnchor::Source {
                source: 7,
                delta: -170.0
            }
        );
    }

    /// `preview_pass`, with a zoom step's anchor applied as
    /// `render_tab_content` does, in a window of 640 × `height` pixels: as
    /// eframe does, the screen is given in points at the zoom in effect, so
    /// a zoom step narrows and shortens it.
    fn zoomed_preview_pass(ctx: &egui::Context, tab: &mut Tab, height: f32) {
        let zoom = ctx.zoom_factor();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, height) / zoom,
            )),
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            ..Default::default()
        };
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                egui::CentralPanel::default().show(root, |ui| {
                    tab.apply_zoom_anchor(ui.ctx().zoom_factor(), ui.available_height());
                    let (pending, measure_target) = tab.take_scroll_requests();
                    let output = CommonMarkViewer::new()
                        .default_width(Some(600))
                        .progressive_measure(true)
                        .content_version(tab.content_version)
                        .pending_scroll_offset(pending)
                        .measure_to_source(measure_target)
                        .scroll_anchor(tab.reload_anchor.as_ref().map(|held| held.anchor))
                        .show_scrollable(tab.id, ui, &mut tab.cache, &tab.content);
                    let body = ui.text_style_height(&egui::TextStyle::Body);
                    tab.record_preview_pass(&output, body);
                });
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_zoom_step_keeps_the_text_at_the_middle_of_the_pane() {
        let document = reload_test_folder("zoom");
        fs::write(&document, numbered_paragraphs("Paragraph", 120)).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);
        let middle_source = |tab: &Tab| {
            let mid = tab.scroll_offset + tab.last_viewport_height / 2.0;
            let units = tab.cache.measured_units(tab.id, mid..mid + 1.0);
            units
                .into_iter()
                .find(|unit| unit.top <= mid && mid < unit.bottom)
                .map(|unit| unit.source)
        };
        // The byte that starts the row at the middle; a zoom rewraps the
        // paragraph, so afterwards it is inside the middle row, not its start.
        let before = middle_source(&tab).expect("a unit at the middle").start;

        for zoom in [1.5, 2.0, 1.25, 1.0] {
            tab.pending_zoom_anchor = tab.zoom_anchor(zoom);
            assert!(tab.pending_zoom_anchor.is_some());
            ctx.set_zoom_factor(zoom);
            for _ in 0..6 {
                zoomed_preview_pass(&ctx, &mut tab, 400.0);
            }
            assert_eq!(ctx.zoom_factor(), zoom);
            assert_eq!(tab.pending_zoom_anchor, None, "applied at zoom {zoom}");
            // The row holding it is within a line of the middle: each step
            // anchors the row at the middle anew, at a new width.
            let line = 20.0 * zoom.max(1.0);
            let mid = tab.scroll_offset + tab.last_viewport_height / 2.0;
            let near = tab.cache.measured_units(tab.id, mid - line..mid + line);
            assert!(
                near.iter().any(|unit| unit.source.contains(&before)),
                "{:?} is within a line of the middle at zoom {zoom}: {:?}",
                &tab.content[before..before + 14],
                near.iter()
                    .map(|unit| unit.source.clone())
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn a_zoom_step_at_the_top_or_in_edit_mode_has_no_anchor() {
        let document = reload_test_folder("zoom-top");
        fs::write(&document, numbered_paragraphs("Paragraph", 120)).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        assert_eq!(tab.zoom_anchor(1.5), None, "the top stays the top");
        let mut tab_mid = tab_at(&ctx, &document, 1200.0);
        tab_mid.view_mode = ViewMode::Edit;
        assert_eq!(
            tab_mid.zoom_anchor(1.5),
            None,
            "the editor scrolls on its own"
        );
        // A step while one waits keeps the first step's text.
        tab_mid.view_mode = ViewMode::Preview;
        let first = tab_mid.zoom_anchor(1.25).unwrap();
        tab_mid.pending_zoom_anchor = Some(first);
        let second = tab_mid.zoom_anchor(1.5625).unwrap();
        assert_eq!(
            (second.source, second.into, second.zoom),
            (first.source, first.into, 1.5625)
        );
        tab.view_mode = ViewMode::Preview;
    }

    #[test]
    fn a_reading_place_is_kept_inside_a_text_that_changed() {
        let place = |source| ReadingPlace {
            source,
            delta: 12.0,
        };
        assert_eq!(place(3).within("abcdef"), Some(place(3)));
        // Past the end of a text that got shorter: the top.
        assert_eq!(place(6).within("abcdef"), None);
        assert_eq!(place(40).within("abcdef"), None);
        // Inside a character: back to its first byte.
        assert_eq!(place(2).within("aé b"), Some(place(1)));
        let lost = ReadingPlace {
            source: 1,
            delta: f32::NAN,
        };
        assert_eq!(lost.within("abcdef"), None);
    }

    #[test]
    fn recent_files_keep_where_they_were_left() {
        let mut recent = Vec::new();
        push_recent(&mut recent, Path::new("/a.md"), 1);
        push_recent(&mut recent, Path::new("/b.md"), 2);
        let place = ReadingPlace {
            source: 120,
            delta: 4.0,
        };
        remember_place(
            &mut recent,
            HistoryEntry {
                path: PathBuf::from("/a.md"),
                place: Some(place),
            },
        );
        // Opening it again moves it to the front and keeps the place.
        push_recent(&mut recent, Path::new("/a.md"), 3);
        assert_eq!(recent[0].path, Path::new("/a.md"));
        assert_eq!(recent[0].place, Some(place));
        // A file with no entry is not added.
        remember_place(
            &mut recent,
            HistoryEntry {
                path: PathBuf::from("/c.md"),
                place: Some(place),
            },
        );
        assert_eq!(recent.len(), 2);
        // State written before devlog 192 has no place; the place
        // survives a save.
        let legacy: PersistedState = eframe::get_value(
            &MemoryStorage(HashMap::from([(
                APP_KEY.to_owned(),
                r#"(recent_files: Some([(path: "/a.md", last_opened: 5)]))"#.to_owned(),
            )])),
            APP_KEY,
        )
        .expect("legacy state decodes");
        assert_eq!(legacy.recent_files.unwrap()[0].place, None);
        let mut storage = MemoryStorage(HashMap::new());
        let state = PersistedState {
            recent_files: Some(recent.clone()),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).unwrap();
        assert_eq!(restored.recent_files.unwrap()[0].place, Some(place));
    }

    #[test]
    fn back_returns_to_the_place_left_in_another_document() {
        let document = reload_test_folder("history");
        fs::write(&document, numbered_paragraphs("Paragraph", 120)).unwrap();
        let other = document.with_file_name("other.md");
        fs::write(&other, numbered_paragraphs("Other", 60)).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);
        let (text, delta) = top_of_pane(&tab);

        assert!(tab.navigate_to_path(&other).unwrap());
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            tab.scroll_offset < 1.0,
            "the other document opens at its top"
        );

        assert!(tab.navigate_back().unwrap());
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (distance_above_pane(&tab, &text) - delta).abs() <= 1.0,
            "{text:?} is {:.1} above the pane, was {delta:.1}",
            distance_above_pane(&tab, &text)
        );
        // Forward goes back to the other document's top.
        assert!(tab.navigate_forward().unwrap());
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert_eq!(tab.path, other.canonicalize().unwrap());
        assert!(tab.scroll_offset < 1.0);
    }

    #[test]
    fn back_undoes_a_jump_within_the_document() {
        let document = reload_test_folder("history-jump");
        fs::write(
            &document,
            format!(
                "# Top\n\n{}## Far\n\n{}",
                numbered_paragraphs("Paragraph", 50),
                numbered_paragraphs("Later", 30)
            ),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 600.0);
        let far = tab
            .outline_headers
            .iter()
            .position(|header| header.title == "Far")
            .unwrap();

        // Measured as far as Far, so the click scrolls at once; how many
        // passes that takes depends on the machine (progressive measuring
        // has a time budget), and resolving a pending jump is the app's.
        let far_key = header_position_key(tab.outline_headers[far].source_start);
        for _ in 0..200 {
            if tab.cache.get_header_position(&far_key).is_some() {
                break;
            }
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(tab.cache.get_header_position(&far_key).is_some());
        let (text, delta) = top_of_pane(&tab);

        // An outline click, as `render_outline` makes it.
        let here = tab.here();
        tab.jump_to_header(far);
        tab.push_history_step(here);
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let landed = tab.scroll_offset;
        assert!(landed > 1500.0, "the jump went to Far: {landed}");

        assert!(tab.navigate_back().unwrap());
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (distance_above_pane(&tab, &text) - delta).abs() <= 1.0,
            "{text:?} is {:.1} above the pane, was {delta:.1}",
            distance_above_pane(&tab, &text)
        );
        // And Forward goes to Far again.
        assert!(tab.navigate_forward().unwrap());
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (tab.scroll_offset - landed).abs() <= 1.0,
            "{} != {landed}",
            tab.scroll_offset
        );
    }

    #[test]
    fn a_reload_keeps_the_text_at_the_top_of_the_pane() {
        let document = reload_test_folder("keep");
        let old = numbered_paragraphs("Paragraph", 60);
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);
        let (text, delta) = top_of_pane(&tab);

        // An agent writes text above the reader.
        fs::write(
            &document,
            format!("{}{old}", numbered_paragraphs("Inserted", 15)),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(matches!(
            tab.reload_anchor.as_ref().map(|held| held.anchor),
            Some(ScrollAnchor::Source { .. })
        ));
        preview_pass(&ctx, &mut tab, 400.0);
        assert!(
            (distance_above_pane(&tab, &text) - delta).abs() <= 1.0,
            "{text:?} is {:.1} above the pane, was {delta:.1}",
            distance_above_pane(&tab, &text)
        );
        assert!(tab.scroll_offset > 1500.0);

        // Another reload before the view got there maps the same anchor on.
        let older = tab.content.clone();
        fs::write(
            &document,
            format!("{}{older}", numbered_paragraphs("Again", 5)),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        fs::write(
            &document,
            format!("{}{}", numbered_paragraphs("Twice", 5), tab.content),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..2 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!((distance_above_pane(&tab, &text) - delta).abs() <= 1.0);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_changed_top_block_anchors_the_first_unchanged_one() {
        let document = reload_test_folder("changed-top");
        let old = numbered_paragraphs("Paragraph", 60);
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);
        let (top, _) = top_of_pane(&tab);
        // The next block on screen, and where it sits relative to the pane.
        let blocks = tab
            .cache
            .measured_blocks(tab.id, tab.scroll_offset..tab.scroll_offset + 400.0);
        let next = &blocks[1];
        let next_text: String = tab.content[next.source.clone()].chars().take(14).collect();
        let next_delta = tab.scroll_offset - next.top;
        assert!(next_delta < 0.0, "it starts below the top of the pane");

        // The block at the top is rewritten longer, with text inserted above.
        let edited = old.replacen(&top, &format!("{top} rewritten, now a good deal longer"), 1);
        fs::write(
            &document,
            format!("{}{edited}", numbered_paragraphs("Inserted", 4)),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        preview_pass(&ctx, &mut tab, 400.0);
        assert!(
            (distance_above_pane(&tab, &next_text) - next_delta).abs() <= 1.0,
            "{next_text:?} is {:.1} from the pane's top, was {next_delta:.1}",
            distance_above_pane(&tab, &next_text)
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn at_the_top_a_reload_stays_at_the_top_and_at_the_end_follows_it() {
        let document = reload_test_folder("ends");
        let old = numbered_paragraphs("Paragraph", 40);
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        fs::write(
            &document,
            format!("{}{old}", numbered_paragraphs("Inserted", 3)),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(tab.reload_anchor, None, "text inserted at the top shows");
        preview_pass(&ctx, &mut tab, 400.0);
        assert_eq!(tab.scroll_offset, 0.0);

        // At the end, measured to the end: appended text comes into view.
        for _ in 0..20 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let deepest = tab.last_content_height - tab.last_viewport_height;
        tab.pending_scroll_offset = Some(deepest);
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let grown = format!("{}{}", tab.content, numbered_paragraphs("Appended", 6));
        fs::write(&document, grown).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(tab.reload_anchor, Some(ReloadAnchor::end()));
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let new_deepest = tab.last_content_height - tab.last_viewport_height;
        assert!(
            new_deepest > deepest + 200.0,
            "the end moved from {deepest:.1} to {new_deepest:.1}"
        );
        assert!(
            new_deepest - tab.scroll_offset <= 2.0 * tab.last_body_line_height,
            "at {:.1}, the end is at {new_deepest:.1}",
            tab.scroll_offset
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn edit_mode_scrolls_and_jumps_take_over_from_the_reload_anchor() {
        let document = reload_test_folder("takeover");
        let old = format!(
            "{}## Target\n\n{}",
            numbered_paragraphs("Paragraph", 30),
            numbered_paragraphs("After", 30)
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);

        // Edit mode keeps the editor where it is: no anchor.
        tab.set_edit_mode(true);
        fs::write(&document, format!("Top.\n\n{old}")).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(tab.reload_anchor, None);
        tab.set_edit_mode(false);
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }

        // An offset the app asks for drops an armed anchor.
        let text = tab.content.clone();
        fs::write(&document, format!("More.\n\n{text}")).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(tab.reload_anchor.is_some());
        tab.pending_scroll_offset = Some(100.0);
        let (pending, _) = tab.take_scroll_requests();
        assert_eq!(pending, Some(100.0));
        assert_eq!(tab.reload_anchor, None);

        // A heading jump in progress survives when its heading does, and the
        // anchor gives way to it.
        let target = tab
            .outline_headers
            .iter()
            .find(|header| header.title == "Target")
            .unwrap();
        tab.pending_header_jump = Some(PendingHeaderJump::new(target));
        let text = tab.content.clone();
        fs::write(&document, format!("Even more.\n\n{text}")).unwrap();
        assert!(tab.reload().unwrap().is_some());
        let moved = tab
            .outline_headers
            .iter()
            .find(|header| header.title == "Target")
            .unwrap();
        assert_eq!(
            tab.pending_header_jump.map(|jump| jump.source_start),
            Some(moved.source_start)
        );
        assert_eq!(tab.reload_anchor, None);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn the_find_bar_keeps_its_match_across_a_reload() {
        let document = reload_test_folder("find");
        let old = "intro\n\nneedle one\n\nneedle two\n\nneedle three\n";
        fs::write(&document, old).unwrap();
        let mut tabs = vec![Tab::new(document.clone()).unwrap()];
        // The watcher reports the path the tab watches: canonical, which on
        // Windows is not the path the test wrote to.
        let path = tabs[0].path.clone();
        tabs[0].rebuild_search("needle", SearchOptions::default());
        assert_eq!(tabs[0].search_matches.len(), 3);
        let mut search = SearchState {
            is_open: true,
            query: "needle".into(),
            active_match_index: 1,
            ..Default::default()
        };

        // A match is added above the active one, and text in between.
        fs::write(
            &document,
            "needle zero\n\nintro\n\nneedle one\n\nmore text\n\nneedle two\n\nneedle three\n",
        )
        .unwrap();
        assert_eq!(reload_tabs_showing(&mut tabs, 0, &mut search, &path), None);
        let tab = &tabs[0];
        assert_eq!(tab.search_matches.len(), 4);
        assert_eq!(search.active_match_index, 2, "still on \"needle two\"");
        assert!(tab.content[tab.search_matches[2].byte_start..].starts_with("needle two"));

        // The active match deleted: the next one takes its place.
        fs::write(&document, "needle zero\n\nintro\n\nneedle three\n").unwrap();
        assert_eq!(reload_tabs_showing(&mut tabs, 0, &mut search, &path), None);
        let tab = &tabs[0];
        let active = tab.search_matches[search.active_match_index].byte_start;
        assert!(tab.content[active..].starts_with("needle three"));
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_second_tab_on_the_same_file_leaves_the_find_bar_alone() {
        let document = reload_test_folder("two-tabs");
        fs::write(
            &document,
            "intro\n\nneedle one\n\nneedle two\n\nneedle three\n",
        )
        .unwrap();
        // The active tab first or second: the other one's reload must not
        // set the bar's active match from its own matches.
        for active_tab in [0, 1] {
            fs::write(
                &document,
                "intro\n\nneedle one\n\nneedle two\n\nneedle three\n",
            )
            .unwrap();
            let mut tabs = vec![
                Tab::new(document.clone()).unwrap(),
                Tab::new(document.clone()).unwrap(),
            ];
            let path = tabs[0].path.clone();
            tabs[active_tab].rebuild_search("needle", SearchOptions::default());
            let mut search = SearchState {
                is_open: true,
                query: "needle".into(),
                active_match_index: 1,
                ..Default::default()
            };
            fs::write(
                &document,
                "needle zero\n\nintro\n\nneedle one\n\nneedle two\n\nneedle three\n",
            )
            .unwrap();
            assert_eq!(
                reload_tabs_showing(&mut tabs, active_tab, &mut search, &path),
                None
            );
            assert!(tabs
                .iter()
                .all(|tab| tab.content.starts_with("needle zero")));
            assert_eq!(
                search.active_match_index, 2,
                "active tab {active_tab}: still on \"needle two\""
            );
        }
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_file_rewritten_in_stages_brings_the_reader_back() {
        // An agent empties the file before writing it, or writes it in
        // parts: the reader comes back to the text they were reading.
        for (name, part) in [("emptied", 0), ("a quarter first", 4)] {
            let document = reload_test_folder("stages");
            let full = numbered_paragraphs("Paragraph", 60);
            fs::write(&document, &full).unwrap();
            let ctx = egui::Context::default();
            let mut tab = tab_at(&ctx, &document, 1200.0);
            let (text, delta) = top_of_pane(&tab);
            let partial = full
                .len()
                .checked_div(part)
                .map_or_else(String::new, |end| full[..end].to_owned());
            assert!(
                !partial.contains(&text),
                "{name}: the reader's text is gone"
            );
            fs::write(&document, &partial).unwrap();
            assert!(tab.reload().unwrap().is_some());
            for _ in 0..2 {
                preview_pass(&ctx, &mut tab, 400.0);
            }
            fs::write(&document, &full).unwrap();
            assert!(tab.reload().unwrap().is_some());
            for _ in 0..3 {
                preview_pass(&ctx, &mut tab, 400.0);
            }
            assert!(
                (distance_above_pane(&tab, &text) - delta).abs() <= 1.0,
                "{name}: {text:?} is {:.1} above the pane, was {delta:.1}",
                distance_above_pane(&tab, &text)
            );
            // The marks compare with the text the reader was reading: the
            // same text is back, so nothing is marked.
            assert!(
                tab.change_marks.is_empty(),
                "{name}: {} marks",
                tab.change_marks.len()
            );
            fs::remove_dir_all(document.parent().unwrap()).ok();
        }
    }

    /// How far above the top of the pane the unit (a table row, else a block)
    /// whose text starts with `text` starts.
    fn unit_above_pane(tab: &Tab, text: &str) -> f32 {
        let unit = tab
            .cache
            .measured_units(tab.id, 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| tab.content[unit.source.clone()].starts_with(text))
            .expect("measured");
        tab.scroll_offset - unit.top
    }

    #[test]
    fn a_table_edited_while_reading_deep_in_it_keeps_the_row() {
        let document = reload_test_folder("table");
        let rows: String = (0..150)
            .map(|i| format!("| row {i} cell | value {i} |\n"))
            .collect();
        let old = format!(
            "Intro paragraph.\n\n| Name | Value |\n|---|---|\n{rows}\nClosing paragraph.\n"
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 2000.0);
        let unit = tab
            .cache
            .measured_units(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a row at the top");
        let row: String = tab.content[unit.source.clone()].chars().take(14).collect();
        assert!(row.starts_with("| row "), "{row:?}");
        let delta = unit_above_pane(&tab, &row);

        // The header row edited: the rows on screen are unchanged.
        let edited = old.replace("| Name | Value |", "| Name (edited) | Value |");
        fs::write(&document, &edited).unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (unit_above_pane(&tab, &row) - delta).abs() <= 1.0,
            "header edited: {row:?} is {:.1} above the pane, was {delta:.1}",
            unit_above_pane(&tab, &row)
        );

        // 20 rows inserted near the table's top.
        let at = edited.find("| row 4 cell").unwrap();
        let insert: String = (0..20)
            .map(|k| format!("| new row {k} | added {k} |\n"))
            .collect();
        fs::write(
            &document,
            format!("{}{insert}{}", &edited[..at], &edited[at..]),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (unit_above_pane(&tab, &row) - delta).abs() <= 1.0,
            "rows inserted: {row:?} is {:.1} above the pane, was {delta:.1}",
            unit_above_pane(&tab, &row)
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn lines_added_inside_a_code_block_keep_the_line_being_read() {
        // An agent adds lines near the top of a long code block while the
        // reader is deep inside it: the line at the top of the pane stays
        // there (devlog 162).
        let document = reload_test_folder("code-lines");
        let lines: String = (0..200)
            .map(|i| format!("code line {i} = compute({i});\n"))
            .collect();
        let old = format!("Intro paragraph.\n\n```\n{lines}```\n\nAfter the code.\n");
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1500.0);
        let unit = tab
            .cache
            .measured_units(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a line at the top");
        let line: String = tab.content[unit.source.clone()].chars().take(14).collect();
        assert!(line.starts_with("code line "), "{line:?}");
        let delta = unit_above_pane(&tab, &line);

        let at = old.find("code line 4 ").unwrap();
        let insert: String = (0..20).map(|k| format!("new line {k}\n")).collect();
        fs::write(&document, format!("{}{insert}{}", &old[..at], &old[at..])).unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (unit_above_pane(&tab, &line) - delta).abs() <= 1.0,
            "{line:?} is {:.1} above the pane, was {delta:.1}",
            unit_above_pane(&tab, &line)
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn lines_added_inside_a_code_block_in_a_list_item_keep_the_line_being_read() {
        // The same for a code block under a list step, as agents write them
        // (devlog 165): the list item used to be one unit.
        let document = reload_test_folder("nested-code-lines");
        let lines: String = (0..200)
            .map(|i| format!("  code line {i} = compute({i});\n"))
            .collect();
        let old = format!(
            "Intro paragraph.\n\n- Step one runs the build:\n\n  ```\n{lines}  ```\n\n  After the code.\n- Step two.\n"
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1500.0);
        let unit = tab
            .cache
            .measured_units(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a line at the top");
        let line: String = tab.content[unit.source.clone()].chars().take(14).collect();
        assert!(line.starts_with("code line "), "{line:?}");
        let delta = unit_above_pane(&tab, &line);

        let at = old.find("  code line 4 ").unwrap();
        let insert: String = (0..20).map(|k| format!("  new line {k}\n")).collect();
        fs::write(&document, format!("{}{insert}{}", &old[..at], &old[at..])).unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (unit_above_pane(&tab, &line) - delta).abs() <= 1.0,
            "{line:?} is {:.1} above the pane, was {delta:.1}",
            unit_above_pane(&tab, &line)
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    /// The pane-relative distance of the row that holds byte `source`.
    fn row_above_pane(tab: &Tab, source: usize) -> f32 {
        let row = tab
            .cache
            .measured_units(tab.id, 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&source))
            .expect("measured");
        tab.scroll_offset - row.top
    }

    /// Reads deep inside the long paragraph of `old`, adds `insert` at
    /// `at`, reloads, and checks the row holding the word that started the
    /// top row stays where it was (devlog 167).
    fn keeps_the_row_in_a_long_paragraph(name: &str, old: &str, at: usize, insert: &str) {
        let document = reload_test_folder(name);
        fs::write(&document, old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1500.0);
        let row = tab
            .cache
            .measured_units(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a row at the top");
        assert!(
            row.bottom - row.top < 30.0,
            "{name}: the unit at the top is one row, not the paragraph"
        );
        let word = row.source.start;
        let delta = row_above_pane(&tab, word);

        let new = format!("{}{insert}{}", &old[..at], &old[at..]);
        fs::write(&document, &new).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(
            matches!(
                tab.reload_anchor.as_ref().map(|held| held.anchor),
                Some(ScrollAnchor::Source { .. })
            ),
            "{name}: the reader is not at the end"
        );
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let moved = if word >= at {
            word + insert.len()
        } else {
            word
        };
        let now = row_above_pane(&tab, moved);
        assert!(
            (now - delta).abs() <= 1.0,
            "{name}: the row is {now:.1} above the pane, was {delta:.1}"
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_sentence_added_earlier_in_a_long_paragraph_keeps_the_line_being_read() {
        // A paragraph written as one line, as agents write them: the
        // sentence replaces the line in the line diff, which keeps what the
        // line started and ended with (devlog 167).
        let words: Vec<String> = (0..1500).map(|i| format!("w{i:04} alpha beta.")).collect();
        let old = format!(
            "Intro paragraph.\n\n{}\n\nClosing paragraph.\n",
            words.join(" ")
        );
        let at = old.find("w0010 ").unwrap();
        let sentence = "The agent added a sentence here, long enough to wrap the rows below it. ";
        keeps_the_row_in_a_long_paragraph("one-line", &old, at, &sentence.repeat(3));
        // Wrapped in the source, as people write them: new lines of their own.
        let wrapped: String = words
            .chunks(4)
            .map(|chunk| chunk.join(" ") + "\n")
            .collect();
        let old = format!("Intro paragraph.\n\n{wrapped}\nClosing paragraph.\n");
        let at = old.find("w0012 ").unwrap();
        keeps_the_row_in_a_long_paragraph(
            "hard-wrapped",
            &old,
            at,
            "An added line of words,\nand another one the agent wrote.\n",
        );
    }

    #[test]
    fn a_sentence_added_earlier_in_a_long_bullet_keeps_the_line_being_read() {
        // A tight list item has no paragraph: its lead text records its own
        // rows (devlog 168).
        let words: Vec<String> = (0..1500).map(|i| format!("w{i:04} alpha beta.")).collect();
        let old = format!(
            "Intro paragraph.\n\n- Short first step.\n- {}\n- Last step.\n\nClosing paragraph.\n",
            words.join(" ")
        );
        let at = old.find("w0010 ").unwrap();
        let sentence = "The agent added a sentence here, long enough to wrap the rows below it. ";
        keeps_the_row_in_a_long_paragraph("bullet", &old, at, &sentence.repeat(3));
    }

    /// Hebrew words for a long right-to-left text: `מילה0000 אלפא בטא.`.
    fn rtl_words(count: usize) -> Vec<String> {
        (0..count)
            .map(|i| format!("מילה{i:04} אלפא בטא."))
            .collect()
    }

    #[test]
    fn a_sentence_added_earlier_in_a_long_rtl_paragraph_keeps_the_line_being_read() {
        // Right to left, a paragraph is one galley; its rows are mapped back
        // to the source through the pieces of text it was built from (devlog
        // 172).
        let words = rtl_words(1500);
        let sentence = "הסוכן הוסיף כאן משפט, ארוך מספיק כדי לגלוש את השורות שמתחתיו. ";
        let one_line = words.join(" ");
        for (name, old) in [
            (
                "rtl-one-line",
                format!("Intro paragraph.\n\n{one_line}\n\nClosing paragraph.\n"),
            ),
            (
                "rtl-quote",
                format!("Intro paragraph.\n\n> {one_line}\n\nClosing paragraph.\n"),
            ),
            (
                "rtl-after-item-lead",
                format!("Intro paragraph.\n\n- Step one:\n\n  {one_line}\n\nClosing paragraph.\n"),
            ),
            (
                "rtl-bullet",
                format!("Intro paragraph.\n\n- צעד ראשון.\n- {one_line}\n- צעד אחרון.\n\nClosing paragraph.\n"),
            ),
        ] {
            let at = old.find("מילה0010 ").unwrap();
            keeps_the_row_in_a_long_paragraph(name, &old, at, &sentence.repeat(3));
        }
        // Wrapped in the source: the soft breaks are pieces with no source.
        let wrapped: String = words
            .chunks(4)
            .map(|chunk| chunk.join(" ") + "\n")
            .collect();
        let old = format!("Intro paragraph.\n\n{wrapped}\nClosing paragraph.\n");
        let at = old.find("מילה0012 ").unwrap();
        keeps_the_row_in_a_long_paragraph(
            "rtl-hard-wrapped",
            &old,
            at,
            "שורה של מילים שנוספה,\nועוד אחת שהסוכן כתב.\n",
        );
        // Links between the words: their text has no source of its own.
        let linked: Vec<String> = words
            .iter()
            .enumerate()
            .map(|(i, word)| {
                if i % 7 == 3 {
                    format!("[{word}](https://example.com/{i})")
                } else {
                    word.clone()
                }
            })
            .collect();
        let old = format!(
            "Intro paragraph.\n\n{}\n\nClosing paragraph.\n",
            linked.join(" ")
        );
        let at = old.find("מילה0010 ").unwrap();
        keeps_the_row_in_a_long_paragraph("rtl-links", &old, at, &sentence.repeat(3));
    }

    #[test]
    fn a_long_rtl_paragraph_is_measured_row_by_row() {
        // Each row a unit, tiling the paragraph, starting at a word, the
        // sources following one another (devlog 172).
        let document = reload_test_folder("rtl-rows");
        let words = rtl_words(300);
        let old = format!(
            "Intro paragraph.\n\n{}\n\nClosing paragraph.\n",
            words.join(" ")
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let tab = tab_at(&ctx, &document, 0.0);
        let start = old.find("מילה0000").unwrap();
        let end = old.find("מילה0299 אלפא בטא.").unwrap() + "מילה0299 אלפא בטא.".len();
        let units = tab.cache.measured_units(tab.id, 0.0..f32::INFINITY);
        let rows: Vec<_> = units
            .iter()
            .filter(|unit| unit.source.start >= start && unit.source.start < end)
            .collect();
        assert!(rows.len() > 10, "{} rows", rows.len());
        assert_eq!(rows[0].source.start, start);
        for pair in rows.windows(2) {
            assert_eq!(pair[0].source.end, pair[1].source.start, "sources follow");
            assert_eq!(pair[0].bottom, pair[1].top, "rows tile");
            assert!(pair[0].bottom - pair[0].top < 30.0, "one row each");
        }
        for row in &rows {
            let text = &old[row.source.clone()];
            assert!(
                ["מילה", "אלפא", "בטא"]
                    .iter()
                    .any(|word| text.starts_with(word)),
                "a row starts with {:?}",
                text.chars().take(6).collect::<String>()
            );
        }
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn the_next_change_is_after_the_unit_on_the_reading_line_and_wraps() {
        let targets = [10, 50, 90];
        // Forward: the first at or after the unit's end.
        assert_eq!(next_change(&targets, 0..0, true), Some(10));
        assert_eq!(next_change(&targets, 10..30, true), Some(50));
        // A target inside the current unit is the current change.
        assert_eq!(next_change(&targets, 45..60, true), Some(90));
        // Past the last one: around to the first.
        assert_eq!(next_change(&targets, 95..99, true), Some(10));
        // Backward: the last before the unit's start, around to the last.
        assert_eq!(next_change(&targets, 50..60, false), Some(10));
        assert_eq!(next_change(&targets, 45..60, false), Some(10));
        assert_eq!(next_change(&targets, 5..9, false), Some(90));
        assert_eq!(next_change(&[], 0..0, true), None);
    }

    #[test]
    fn a_change_lands_on_its_first_text() {
        let text = "para\n\n    indented code\n- item\n";
        let code = text.find("    indented").unwrap();
        assert_eq!(
            change_target(text, &(code..code + 18)),
            text.find("indented").unwrap()
        );
        // A removal lands where the text went; a blank mark on its start.
        assert_eq!(change_target(text, &(5..5)), 5);
        assert_eq!(change_target(text, &(4..6)), 4);
        // Out of range: clamped.
        assert_eq!(change_target(text, &(500..600)), text.len());
    }

    #[test]
    fn a_change_marks_the_heading_whose_own_text_it_touches() {
        let text = "# Title\n\nintro\n\n## Part\n\npart text\n\n### Sub\n\nsub text\n\n## Next\n\nnext text\n";
        let headers = parse_headers(text).outline_headers;
        let titles: Vec<&str> = headers.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, ["Title", "Part", "Sub", "Next"]);
        let at = |needle: &str| {
            let start = text.find(needle).unwrap();
            start..start + needle.len()
        };
        // In the subsection: the subsection, not its parent.
        assert_eq!(
            changed_headers(&headers, &[at("sub text")], text.len()),
            [false, false, true, false]
        );
        // A removal counts where it lies; text before the first heading
        // belongs to none.
        let removed = text.find("next text").unwrap();
        assert_eq!(
            changed_headers(
                &headers,
                std::slice::from_ref(&(removed..removed)),
                text.len()
            ),
            [false, false, false, true]
        );
        assert_eq!(
            changed_headers(&headers, &[], text.len()),
            [false, false, false, false]
        );
    }

    #[test]
    fn a_change_jump_reveals_waits_or_stops() {
        assert_eq!(
            resolve_change_jump(100, Some(42.0), Some(50)),
            ChangeJumpStep::Reveal(42.0)
        );
        assert_eq!(
            resolve_change_jump(100, None, Some(80)),
            ChangeJumpStep::Wait
        );
        assert_eq!(resolve_change_jump(100, None, None), ChangeJumpStep::Stop);
        assert_eq!(
            resolve_change_jump(100, None, Some(200)),
            ChangeJumpStep::Stop
        );
    }

    /// F7 walks the changes a reload marked: each lands on the reading
    /// line, also one past the measured part, and Shift+F7 goes back
    /// (devlog 169).
    #[test]
    fn bytes_and_characters_map_both_ways() {
        let text = "ab שלום c";
        // 'ש' starts at byte 3 and is two bytes long.
        assert_eq!(byte_to_char_index(text, 0), 0);
        assert_eq!(byte_to_char_index(text, 3), 3);
        assert_eq!(byte_to_char_index(text, 4), 3, "inside a character");
        assert_eq!(byte_to_char_index(text, 5), 4);
        assert_eq!(byte_to_char_index(text, 999), text.chars().count());
        assert_eq!(char_index_to_byte(text, 3), 3);
        assert_eq!(char_index_to_byte(text, 4), 5);
        assert_eq!(char_index_to_byte(text, 999), text.len());
        for (index, (byte, _)) in text.char_indices().enumerate() {
            assert_eq!(
                char_index_to_byte(text, byte_to_char_index(text, byte)),
                byte
            );
            assert_eq!(
                byte_to_char_index(text, char_index_to_byte(text, index)),
                index
            );
        }
    }

    /// ← / → step through the document's images, wrapping at both ends, and
    /// a step taken while the last one still loads goes on from it (devlog
    /// 176).
    #[test]
    fn the_image_viewer_steps_through_the_documents_images() {
        assert_eq!(step_index(3, 0, true), 1);
        assert_eq!(step_index(3, 2, true), 0, "wraps forward");
        assert_eq!(step_index(3, 0, false), 2, "wraps backward");
        assert_eq!(step_index(1, 0, true), 0);
        assert_eq!(step_index(0, 0, false), 0);

        let mut lightbox = LightboxState::new(
            LightboxTexture::Loaded(egui::TextureId::default()),
            egui::vec2(10.0, 10.0),
            1,
        );
        lightbox.step(true);
        assert_eq!(lightbox.pending_step, None, "no gallery, no step");
        assert_eq!(lightbox.counter_label(), None);

        lightbox.gallery = Some(egui_commonmark_extended::ImageGallery {
            uris: ["a", "b", "c", "d"].map(str::to_owned).to_vec(),
            index: 1,
        });
        assert_eq!(lightbox.counter_label().as_deref(), Some("2 / 4"));
        lightbox.step(true);
        lightbox.step(true);
        assert_eq!(lightbox.pending_step, Some(3), "from the image stepped to");
        assert_eq!(lightbox.counter_label().as_deref(), Some("4 / 4"));
        lightbox.step(true);
        assert_eq!(lightbox.pending_step, Some(0));
        lightbox.step(false);
        lightbox.step(false);
        assert_eq!(lightbox.counter_label().as_deref(), Some("3 / 4"));

        assert_eq!(image_uri_name("file:///docs/img/cat.png"), "cat.png");
        assert_eq!(image_uri_name("file:///docs/img/"), "img");
    }

    #[test]
    fn same_named_tabs_show_their_folder() {
        let tab = |title: &str, path: &'static str| (title.to_owned(), Some(Path::new(path)));
        assert_eq!(
            tab_labels(&[
                tab("README.md", "/p/api/README.md"),
                tab("README.md", "/p/web/README.md"),
                tab("notes.md", "/p/notes.md"),
            ]),
            ["README.md — api", "README.md — web", "notes.md"]
        );
        // The parents share a name: one more folder tells them apart.
        assert_eq!(
            tab_labels(&[
                tab("PLAN.md", "/x/a/PLAN.md"),
                tab("PLAN.md", "/y/a/PLAN.md"),
            ]),
            ["PLAN.md — x/a", "PLAN.md — y/a"]
        );
        // One file in two tabs, and standard input, keep their titles.
        assert_eq!(
            tab_labels(&[
                tab("README.md", "/p/README.md"),
                tab("README.md", "/p/README.md"),
                ("stdin".to_owned(), None),
            ]),
            ["README.md", "README.md", "stdin"]
        );
    }

    #[test]
    fn edit_mode_opens_at_the_text_being_read_and_returns_to_it() {
        let document = reload_test_folder("edit-position");
        let old = format!(
            "# Report\n\n{}## Later\n\n{}",
            numbered_paragraphs("Paragraph", 20),
            numbered_paragraphs("Later", 40)
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        let reading = old.find("Paragraph 11 has").unwrap();
        let unit = tab
            .cache
            .measured_units(tab.id, 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&reading))
            .expect("Paragraph 11 is measured");
        tab.pending_scroll_offset = Some(unit.top + 3.0);
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let into = tab.scroll_offset - unit.top;
        assert!((into - 3.0).abs() <= 0.5, "the pane top 3 pt into the row");

        // Preview -> Edit: the editor opens at the unit the pane showed.
        tab.set_edit_mode(true);
        assert_eq!(tab.pending_edit_target, Some((unit.source.start, into)));
        assert_eq!(tab.pending_edit_scroll, None, "no ratio");
        let job = egui::text::LayoutJob::simple(
            tab.content.clone(),
            egui::FontId::monospace(13.0),
            egui::Color32::WHITE,
            500.0,
        );
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        assert!(tab.editor_frame(&galley, 2.0, 0.0), "a placement waits");
        let offset = tab.pending_edit_offset.take().expect("an offset");
        assert!(!tab.editor_frame(&galley, 2.0, offset));
        let (top, delta) = tab.edit_top.expect("the editor's top");
        assert!(
            tab.content[top..].starts_with("Paragraph 11 has"),
            "the editor's top row opens Paragraph 11: {:?}",
            &tab.content[top..top + 16]
        );
        assert!(
            (delta - into).abs() <= 0.5,
            "{delta:.1} into the row, was {into:.1}"
        );

        // A blank line at the editor's top: the text after it is anchored,
        // starting below the pane top, not the paragraph before it.
        let blank = reading - 1;
        assert_eq!(&tab.content[blank - 1..=blank], "\n\n");
        let blank_top = galley
            .pos_from_cursor(egui::text::CCursor::new(byte_to_char_index(
                &tab.content,
                blank,
            )))
            .top();
        tab.editor_frame(&galley, 2.0, 2.0 + blank_top + 1.0);
        let (after_blank, below) = tab.edit_top.expect("the editor's top");
        assert_eq!(after_blank, reading, "the paragraph after the blank line");
        assert!(below < 0.0, "it starts below the pane top: {below:.1}");
        tab.editor_frame(&galley, 2.0, offset);

        // Edit -> Preview: the preview is anchored at that text again.
        tab.set_edit_mode(false);
        assert!(matches!(
            tab.reload_anchor.as_ref().map(|held| held.anchor),
            Some(ScrollAnchor::Source { source, .. }) if source == top
        ));
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let unit = tab
            .cache
            .measured_units(tab.id, tab.scroll_offset..tab.scroll_offset + 1.0)
            .into_iter()
            .next()
            .expect("a unit at the top");
        assert!(unit.source.contains(&reading), "back at Paragraph 11");
        assert!(
            (tab.scroll_offset - unit.top - into).abs() <= 1.0,
            "{:.1} into the row, was {into:.1}",
            tab.scroll_offset - unit.top
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn view_modes_say_what_they_show_and_toggle_back_to_preview() {
        assert!(!ViewMode::Preview.is_editing());
        assert!(ViewMode::Preview.shows_preview());
        assert!(ViewMode::Edit.is_editing());
        assert!(!ViewMode::Edit.shows_preview());
        assert!(ViewMode::Split.is_editing());
        assert!(ViewMode::Split.shows_preview());
        assert_eq!(ViewMode::default(), ViewMode::Preview);

        // Ctrl+E toggles Edit, Ctrl+Alt+E Split; each goes back to Preview
        // from its own mode and switches from the other two.
        use ViewMode::{Edit, Preview, Split};
        assert_eq!(toggled_view_mode(Preview, Edit), Edit);
        assert_eq!(toggled_view_mode(Edit, Edit), Preview);
        assert_eq!(toggled_view_mode(Split, Edit), Edit);
        assert_eq!(toggled_view_mode(Preview, Split), Split);
        assert_eq!(toggled_view_mode(Edit, Split), Split);
        assert_eq!(toggled_view_mode(Split, Split), Preview);
    }

    #[test]
    fn split_sync_moves_the_follower_only_for_the_leaders_own_moves() {
        use SplitPane::{Editor, Preview};
        // The rule.
        assert_eq!(split_sync(Editor, None, Synced::Never), None, "no top yet");
        assert_eq!(split_sync(Editor, Some(0), Synced::Never), Some(Preview));
        assert_eq!(split_sync(Editor, Some(40), Synced::At(40)), None);
        assert_eq!(split_sync(Editor, Some(41), Synced::At(40)), Some(Preview));
        assert_eq!(split_sync(Preview, Some(41), Synced::At(40)), Some(Editor));
        assert_eq!(
            split_sync(Preview, Some(41), Synced::Moving),
            None,
            "where the sync moved it"
        );

        // Entering Split: the editor leads, and its first top moves the
        // preview, once.
        let mut sync = SplitSync::default();
        assert_eq!(sync.leader, Editor);
        assert_eq!(sync.step(None, Some(0)), None, "the editor is placed first");
        assert_eq!(sync.step(Some(100), Some(0)), Some(Preview));
        assert_eq!(sync.step(Some(100), None), None, "the preview moves");
        assert_eq!(sync.step(Some(100), Some(96)), None);
        // The reader scrolls the editor.
        assert_eq!(sync.step(Some(180), Some(96)), Some(Preview));
        assert_eq!(sync.step(Some(180), Some(176)), None);

        // The pointer moves to the preview: what the sync did to it moves
        // nothing back.
        sync.leader = Preview;
        assert_eq!(sync.step(Some(180), Some(176)), None, "no feedback");
        // The reader scrolls the preview; the editor follows, and its
        // placement counts as the sync's once the editor leads again.
        assert_eq!(sync.step(Some(180), Some(300)), Some(Editor));
        assert_eq!(sync.step(None, Some(300)), None, "the editor is placed");
        sync.leader = Editor;
        assert_eq!(sync.step(Some(298), Some(300)), None, "absorbed");
        assert_eq!(sync.step(Some(298), Some(300)), None);

        // An edit syncs the leader's text again, unmoved.
        sync.preview_relaid_out();
        assert_eq!(sync.step(Some(298), Some(300)), Some(Preview));
        assert_eq!(sync.step(Some(298), Some(300)), None);

        // The preview leads when it takes a new text (devlog 215): its new
        // top is the layout's, and only the reader's next scroll moves the
        // editor.
        sync.leader = Preview;
        sync.preview_relaid_out();
        assert_eq!(sync.step(Some(298), Some(240)), None, "the layout moved");
        assert_eq!(sync.step(Some(298), Some(240)), None);
        assert_eq!(sync.step(Some(298), Some(420)), Some(Editor));
    }

    #[test]
    fn split_panes_halve_the_area_and_find_the_pointer() {
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(816.0, 500.0));
        let (editor, preview) = split_pane_rects(area, SPLIT_RATIO_DEFAULT);
        assert_eq!(editor.width(), 400.0);
        assert_eq!(preview.width(), 400.0);
        assert_eq!(editor.left(), area.left());
        assert_eq!(preview.right(), area.right());
        assert_eq!(preview.left() - editor.right(), SPLIT_PANE_GAP);
        assert_eq!((editor.height(), preview.height()), (500.0, 500.0));
        let at = |x| split_pane_at(editor, preview, egui::pos2(x, 100.0));
        assert_eq!(at(20.0), Some(SplitPane::Editor));
        assert_eq!(at(800.0), Some(SplitPane::Preview));
        assert_eq!(at(editor.right() + SPLIT_PANE_GAP / 2.0), None, "the gap");
        // The divider's handle is the gap.
        let divider = split_divider_rect(editor, preview);
        assert_eq!(divider.x_range(), editor.right()..=preview.left());
        assert_eq!(divider.y_range(), area.y_range());
        // A sliver of an area leaves empty panes, never negative ones.
        let (editor, preview) = split_pane_rects(
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(4.0, 10.0)),
            SPLIT_RATIO_DEFAULT,
        );
        assert_eq!((editor.width(), preview.width()), (0.0, 0.0));
    }

    #[test]
    fn split_panes_share_the_area_at_the_dividers_ratio() {
        // 816 points less the 16-point gap leave 800 to share.
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(816.0, 500.0));
        for (ratio, editor_width) in [(0.2, 160.0), (0.5, 400.0), (0.8, 640.0)] {
            let (editor, preview) = split_pane_rects(area, ratio);
            assert_eq!(editor.width(), editor_width, "editor at {ratio}");
            assert_eq!(preview.width(), 800.0 - editor_width, "preview at {ratio}");
            assert_eq!(editor.left(), area.left());
            assert_eq!(preview.right(), area.right());
            assert_eq!(preview.left() - editor.right(), SPLIT_PANE_GAP);
        }
        // Past the stops, and no number at all, draw what the stops allow.
        let editor_width = |ratio| split_pane_rects(area, ratio).0.width();
        assert_eq!(editor_width(0.05), 160.0);
        assert_eq!(editor_width(-3.0), 160.0);
        assert_eq!(editor_width(0.95), 640.0);
        assert_eq!(editor_width(7.0), 640.0);
        assert_eq!(editor_width(f32::NAN), 400.0);
        assert_eq!(editor_width(f32::INFINITY), 400.0);
    }

    #[test]
    fn the_divider_follows_the_pointer_between_its_stops() {
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(816.0, 500.0));
        // The divider's middle under the pointer: the panes either side of it.
        for ratio in [0.2, 0.35, 0.5, 0.8] {
            let (editor, preview) = split_pane_rects(area, ratio);
            let middle = split_divider_rect(editor, preview).center().x;
            assert!(
                (split_ratio_at(area, middle) - ratio).abs() < 1e-6,
                "{ratio}"
            );
        }
        assert_eq!(split_ratio_at(area, 10.0 + 8.0 + 400.0), 0.5);
        // Past the stops, and off the area, the divider stays at a stop.
        assert_eq!(split_ratio_at(area, 30.0), SPLIT_RATIO_MIN);
        assert_eq!(split_ratio_at(area, -500.0), SPLIT_RATIO_MIN);
        assert_eq!(split_ratio_at(area, 820.0), SPLIT_RATIO_MAX);
        assert_eq!(split_ratio_at(area, 5000.0), SPLIT_RATIO_MAX);
        assert_eq!(split_ratio_at(area, f32::NAN), SPLIT_RATIO_DEFAULT);
        // An area too narrow to share keeps the middle.
        let sliver = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(12.0, 10.0));
        assert_eq!(split_ratio_at(sliver, 3.0), SPLIT_RATIO_DEFAULT);
    }

    #[test]
    fn split_ratio_survives_a_persistence_roundtrip() {
        let mut storage = MemoryStorage(HashMap::new());
        let app_state = PersistedState {
            split_ratio: Some(0.3),
            ..PersistedState::default()
        };
        eframe::set_value(&mut storage, APP_KEY, &app_state);
        let restored: PersistedState = eframe::get_value(&storage, APP_KEY).expect("state decodes");
        assert_eq!(restored.split_ratio, Some(0.3));
        assert_eq!(restored_split_ratio(restored.split_ratio), 0.3);

        // A state file from before devlog 216 has no field: the middle.
        let mut old_storage = MemoryStorage(HashMap::new());
        eframe::Storage::set_string(&mut old_storage, APP_KEY, "()".to_owned());
        let old: PersistedState =
            eframe::get_value(&old_storage, APP_KEY).expect("old state decodes");
        assert_eq!(old.split_ratio, None);
        assert_eq!(restored_split_ratio(old.split_ratio), SPLIT_RATIO_DEFAULT);

        // A value no build writes is sanitized like the sidebar widths.
        assert_eq!(restored_split_ratio(Some(f32::NAN)), SPLIT_RATIO_DEFAULT);
        assert_eq!(
            restored_split_ratio(Some(f32::INFINITY)),
            SPLIT_RATIO_DEFAULT
        );
        assert_eq!(restored_split_ratio(Some(0.01)), SPLIT_RATIO_MIN);
        assert_eq!(restored_split_ratio(Some(1.5)), SPLIT_RATIO_MAX);
    }

    #[test]
    fn split_preview_keeps_its_text_while_the_divider_moves() {
        let document = reload_test_folder("split-divider-preview");
        let text = format!("# Report\n\n{}", numbered_paragraphs("Paragraph", 60));
        fs::write(&document, &text).unwrap();
        let reading = text.find("Paragraph 30 has").unwrap();
        // A tab in a window 640 wide, a few points into Paragraph 30. An
        // offset past the end measures the whole document at once; the time
        // budget of a few passes reaches Paragraph 30 only on a fast machine.
        let tab_reading = |ctx: &egui::Context| {
            let mut tab = tab_at(ctx, &document, 1.0e6);
            let unit = tab
                .cache
                .measured_units(tab.id, 0.0..f32::INFINITY)
                .into_iter()
                .find(|unit| unit.source.contains(&reading))
                .expect("Paragraph 30 is measured");
            tab.pending_scroll_offset = Some(unit.top + 3.0);
            for _ in 0..3 {
                preview_pass(ctx, &mut tab, 400.0);
            }
            tab
        };
        let top_text = |tab: &Tab| {
            let (source, _) = tab.preview_top().expect("a unit at the top");
            tab.content[source..].chars().take(16).collect::<String>()
        };
        let narrow = |width| egui::vec2(width, 400.0);

        // Nothing kept, a narrower pane shows other text at the same offset:
        // the paragraphs above wrap into more rows.
        let ctx = egui::Context::default();
        let mut drifted = tab_reading(&ctx);
        assert_eq!(top_text(&drifted), "Paragraph 30 has");
        for _ in 0..4 {
            preview_pass_sized(&ctx, &mut drifted, narrow(300.0));
        }
        assert_ne!(top_text(&drifted), "Paragraph 30 has");

        let ctx = egui::Context::default();
        let mut tab = tab_reading(&ctx);
        assert!(!tab.keep_split_places(300.0, 640.0), "the first widths");
        assert_eq!(tab.reload_anchor, None);
        // The divider moves: the preview anchors the unit at its top.
        assert!(tab.keep_split_places(300.0, 300.0));
        assert!(matches!(
            tab.reload_anchor.as_ref().map(|held| held.anchor),
            Some(ScrollAnchor::Source { source, .. }) if source == reading
        ));
        for _ in 0..4 {
            preview_pass_sized(&ctx, &mut tab, narrow(300.0));
        }
        assert_eq!(top_text(&tab), "Paragraph 30 has");
        // It moves on while the anchor holds: the same text at that width.
        assert!(tab.reload_anchor.is_some(), "placed, not released");
        assert!(tab.keep_split_places(300.0, 260.0));
        for _ in 0..4 {
            preview_pass_sized(&ctx, &mut tab, narrow(260.0));
        }
        assert_eq!(top_text(&tab), "Paragraph 30 has");
        // A frame with the same widths leaves the preview alone.
        let held = tab.reload_anchor.clone();
        assert!(!tab.keep_split_places(300.0, 260.0));
        assert_eq!(tab.reload_anchor, held);

        // At the very top the top stays without an anchor.
        let ctx = egui::Context::default();
        let mut at_top = tab_at(&ctx, &document, 0.0);
        at_top.keep_split_places(300.0, 640.0);
        assert!(at_top.keep_split_places(300.0, 300.0));
        assert_eq!(at_top.reload_anchor, None);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn split_editor_keeps_its_text_while_the_divider_moves() {
        let document = reload_test_folder("split-divider-editor");
        let text = numbered_paragraphs("Paragraph", 30);
        fs::write(&document, &text).unwrap();
        let ctx = egui::Context::default();
        // The fonts exist from the first pass on.
        ctx.run_pass(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut tab = Tab::new(document.clone()).unwrap();
        let job = egui::text::LayoutJob::simple(
            tab.content.clone(),
            egui::FontId::monospace(13.0),
            egui::Color32::WHITE,
            300.0,
        );
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        // The editor shows Paragraph 12 at its top.
        let reading = text.find("Paragraph 12 has").unwrap();
        let row_top = galley
            .pos_from_cursor(egui::text::CCursor::new(byte_to_char_index(
                &tab.content,
                reading,
            )))
            .top();
        assert!(!tab.editor_frame(&galley, 2.0, 2.0 + row_top));
        let top = tab.edit_top.expect("the editor's top");
        assert_eq!(top.0, reading);

        assert!(!tab.keep_split_places(300.0, 300.0), "the first widths");
        assert_eq!(tab.pending_edit_target, None);
        // Only the preview's width changed: the editor stays as it is.
        assert!(tab.keep_split_places(300.0, 280.0));
        assert_eq!(tab.pending_edit_target, None);
        // The divider moves: the editor is placed at its text again.
        assert!(tab.keep_split_places(320.0, 260.0));
        assert_eq!(tab.pending_edit_target, Some(top));
        // The placement runs, and the divider moves on before a frame shows
        // it: the top read meanwhile is not the editor's text, the one
        // being placed is.
        assert!(tab.editor_frame(&galley, 2.0, 0.0), "a placement waits");
        assert_ne!(tab.edit_top, Some(top));
        assert!(tab.keep_split_places(340.0, 240.0));
        assert_eq!(tab.pending_edit_target, Some(top));
        // Placed and shown: its top is the editor's text again.
        assert!(tab.editor_frame(&galley, 2.0, 0.0));
        let offset = tab.pending_edit_offset.take().expect("an offset");
        assert!(!tab.editor_frame(&galley, 2.0, offset));
        assert_eq!(tab.edit_placing, None);
        assert_eq!(tab.edit_top.map(|(source, _)| source), Some(reading));
        assert!(!tab.keep_split_places(340.0, 240.0));
        assert_eq!(tab.pending_edit_target, None);
        // An offset still waiting with no target (a ratio, a drag past the
        // edge): the top read before it is not the reader's.
        tab.pending_edit_offset = Some(50.0);
        assert!(tab.keep_split_places(360.0, 240.0));
        assert_eq!(tab.pending_edit_target, None);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn split_mode_keeps_the_sidebars_from_squeezing_both_panes() {
        let window = 2400.0;
        assert_eq!(sidebar_cap_for(window, 2, false), sidebar_cap(window, 2));
        let split = sidebar_cap_for(window, 2, true);
        assert_eq!(
            window - 2.0 * split,
            2.0 * CONTENT_OPTIMAL_WIDTH + SPLIT_PANE_GAP,
            "two reading columns and the gap"
        );
        // A smaller window still keeps 60 % for the document.
        assert_eq!(sidebar_cap_for(1280.0, 1, true), 1280.0 - 0.6 * 1280.0);
        assert!(sidebar_cap_for(f32::NAN, 1, true).is_infinite());
    }

    #[test]
    fn split_mode_opens_at_the_text_being_read_and_the_preview_follows_the_editor() {
        let document = reload_test_folder("split-position");
        let old = format!(
            "# Report\n\n{}## Later\n\n{}",
            numbered_paragraphs("Paragraph", 20),
            numbered_paragraphs("Later", 40)
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        let reading = old.find("Paragraph 11 has").unwrap();
        let unit = tab
            .cache
            .measured_units(tab.id, 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&reading))
            .expect("Paragraph 11 is measured");
        tab.pending_scroll_offset = Some(unit.top + 3.0);
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        let into = tab.scroll_offset - unit.top;

        // Preview -> Split: the editor opens at the unit the pane showed,
        // as Preview -> Edit does, and the preview stays shown.
        let version = tab.content_version;
        tab.set_view_mode(ViewMode::Split);
        assert_eq!(tab.view_mode, ViewMode::Split);
        assert!(tab.is_editing() && tab.shows_preview());
        assert_eq!(tab.pending_edit_target, Some((unit.source.start, into)));
        assert_eq!(tab.pending_edit_scroll, None, "no ratio");
        assert_eq!(tab.split_sync, SplitSync::default(), "the editor leads");
        assert_ne!(tab.content_version, version, "the preview lays out anew");

        let job = egui::text::LayoutJob::simple(
            tab.content.clone(),
            egui::FontId::monospace(13.0),
            egui::Color32::WHITE,
            300.0,
        );
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        // The editor's first frame places it; nothing syncs meanwhile.
        assert!(tab.editor_frame(&galley, 2.0, 0.0), "a placement waits");
        assert!(!tab.sync_split_panes(false));
        assert_eq!(tab.reload_anchor, None);
        let offset = tab.pending_edit_offset.take().expect("an offset");
        assert!(!tab.editor_frame(&galley, 2.0, offset));
        let (top, _) = tab.edit_top.expect("the editor's top");
        assert!(tab.content[top..].starts_with("Paragraph 11 has"));

        // Placed: the preview is anchored at the editor's top, once.
        assert!(tab.sync_split_panes(true));
        assert!(matches!(
            tab.reload_anchor.as_ref().map(|held| held.anchor),
            Some(ScrollAnchor::Source { source, .. }) if source == top
        ));
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
            assert!(!tab.sync_split_panes(true), "no feedback from the preview");
        }
        let (source, _) = tab.preview_top().expect("a unit at the top");
        assert!(
            tab.content[source..].starts_with("Paragraph 11 has"),
            "the preview shows Paragraph 11"
        );

        // The reader scrolls the editor down: the preview follows.
        let later = old.find("Paragraph 15 has").unwrap();
        let later_top = galley
            .pos_from_cursor(egui::text::CCursor::new(byte_to_char_index(
                &tab.content,
                later,
            )))
            .top();
        tab.editor_frame(&galley, 2.0, 2.0 + later_top);
        assert!(tab.sync_split_panes(true));
        for _ in 0..4 {
            preview_pass(&ctx, &mut tab, 400.0);
            tab.sync_split_panes(true);
        }
        let (source, _) = tab.preview_top().expect("a unit at the top");
        assert!(tab.content[source..].starts_with("Paragraph 15 has"));

        // The reader scrolls the preview: the editor follows.
        tab.split_sync.leader = SplitPane::Preview;
        assert!(!tab.sync_split_panes(true), "the lead alone moves nothing");
        let target = tab
            .cache
            .measured_units(tab.id, 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&old.find("Paragraph 18 has").unwrap()))
            .expect("Paragraph 18 is measured");
        tab.pending_scroll_offset = Some(target.top);
        tab.reload_anchor = None;
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(tab.sync_split_panes(true));
        assert_eq!(
            tab.pending_edit_target.map(|(s, _)| s),
            Some(target.source.start)
        );

        // Split -> Edit: the editor keeps its text; Edit -> Split too.
        tab.editor_frame(&galley, 2.0, 2.0 + later_top);
        tab.set_view_mode(ViewMode::Edit);
        assert_eq!(tab.pending_edit_target.map(|(s, _)| s), Some(later));
        assert!(tab.is_editing() && !tab.shows_preview());
        tab.set_view_mode(ViewMode::Split);
        assert_eq!(tab.pending_edit_target.map(|(s, _)| s), Some(later));

        // Split -> Preview: anchored at the editor's top, as leaving Edit.
        tab.pending_edit_target = None;
        tab.set_view_mode(ViewMode::Preview);
        assert!(matches!(
            tab.reload_anchor.as_ref().map(|held| held.anchor),
            Some(ScrollAnchor::Source { source, .. }) if source == later
        ));
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn split_mode_parses_edits_for_the_outline_and_the_preview() {
        let document = reload_test_folder("split-edits");
        fs::write(&document, "# One\n\nText.\n").unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        // Outside Split mode nothing is parsed again.
        tab.outline_stale = true;
        assert_eq!(tab.refresh_split_parse(10.0), Ok(false));
        tab.outline_stale = false;

        tab.set_view_mode(ViewMode::Split);
        let version = tab.content_version;
        tab.content.push_str("\n## Two\n\nSee [guide](guide.md).\n");
        tab.outline_stale = true;
        tab.words_dirty = true;
        tab.split_edited(10.0);
        assert_ne!(tab.content_version, version, "the preview parses the edit");
        assert!(tab.search_matches.is_empty());
        assert_eq!(tab.split_sync.leader, SplitPane::Editor);

        assert_eq!(tab.refresh_split_parse(10.0), Ok(true));
        let titles: Vec<&str> = tab
            .outline_headers
            .iter()
            .map(|h| h.title.as_str())
            .collect();
        assert_eq!(titles, ["One", "Two"]);
        assert!(!tab.outline_stale && !tab.words_dirty);
        assert!(tab.local_links.contains(&"guide.md".to_owned()));
        assert_eq!(tab.cache.get_link_hook("guide.md"), Some(false), "hooked");

        // Another edit waits out the interval.
        tab.content.push_str("\n## Three\n");
        tab.outline_stale = true;
        let wait = tab.refresh_split_parse(10.1).unwrap_err();
        assert!((wait - (WORD_RECOUNT_INTERVAL - 0.1)).abs() < 1e-9);
        assert_eq!(
            tab.refresh_split_parse(10.0 + WORD_RECOUNT_INTERVAL),
            Ok(true)
        );
        assert_eq!(tab.outline_headers.len(), 3);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_slow_split_preview_keeps_its_text_until_typing_pauses() {
        // Devlog 215: a preview whose pass on a new text is slower than
        // SPLIT_LIVE_BUDGET keeps its text while the reader types.
        assert_eq!(split_pause(0.01), 0.15);
        assert!((split_pause(0.2) - 0.4).abs() < 1e-9);
        assert_eq!(split_pause(3.0), 1.0);

        let document = reload_test_folder("split-pause");
        let shown = "# One\n\nText.\n";
        fs::write(&document, shown).unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        // The load's first pass took 0.2 s; later passes are not timed.
        tab.preview_pass_timed(0.2);
        tab.preview_pass_timed(0.001);
        assert!(tab.split_preview_slow());
        assert!(
            tab.split_preview.is_none(),
            "Preview mode shows the content"
        );
        tab.set_view_mode(ViewMode::Split);
        assert_eq!(tab.split_preview.as_deref(), Some(shown));
        // A mode switch lays the same text out again without parsing it.
        tab.preview_pass_timed(0.001);
        assert!(tab.split_preview.is_some());

        let version = tab.content_version;
        for (typed, now) in [("x", 10.0), ("x", 10.1), ("\n## Two\n", 10.2)] {
            tab.content.push_str(typed);
            tab.outline_stale = true;
            tab.words_dirty = true;
            tab.split_edited(now);
            assert_eq!(tab.content_version, version, "no parse while typing");
            assert_eq!(tab.preview_text(), shown);
        }
        assert_eq!(tab.split_sync.leader, SplitPane::Editor);
        assert!(!tab.sync_split_panes(true), "the panes' bytes differ");
        // The find bar's matches are the preview's text's.
        tab.rebuild_search("Two", SearchOptions::default());
        assert!(tab.search_matches.is_empty());
        // The outline and the word count wait for the pause as well.
        assert_eq!(tab.refresh_word_count(10.3), None);
        assert!(tab.words_dirty);
        let wait = tab.refresh_split_parse(10.3).unwrap_err();
        assert!((wait - 0.3).abs() < 1e-9, "{wait}");
        assert_eq!(tab.outline_headers.len(), 1);

        // Typing paused: the preview takes the text, and so does the outline.
        assert_eq!(tab.refresh_split_parse(10.6), Ok(true));
        assert_ne!(tab.content_version, version);
        assert_eq!(tab.preview_text(), tab.content);
        assert!(tab.split_edited_at.is_none() && tab.time_next_pass);
        assert_eq!(tab.outline_headers.len(), 2);
        assert!(!tab.words_dirty);
        tab.rebuild_search("Two", SearchOptions::default());
        assert_eq!(tab.search_matches.len(), 1);

        // That pass was fast: the preview follows each keystroke again.
        tab.preview_pass_timed(0.01);
        assert!(tab.split_preview.is_none());
        let version = tab.content_version;
        tab.content.push('y');
        tab.split_edited(11.0);
        assert_ne!(
            tab.content_version, version,
            "a live preview parses the edit"
        );
        // A slow pass on it: the preview keeps the text it just showed.
        tab.preview_pass_timed(0.1);
        assert_eq!(tab.split_preview.as_deref(), Some(tab.content.as_str()));

        // An edit, then Preview mode: the preview shows the content again.
        tab.content.push('z');
        tab.split_edited(12.0);
        tab.set_view_mode(ViewMode::Preview);
        assert!(tab.split_preview.is_none() && tab.split_edited_at.is_none());
        assert_eq!(tab.preview_text(), tab.content);
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn standard_input_has_no_split_mode() {
        let root = std::env::temp_dir().join(format!("mdv-split-stdin-{}", std::process::id()));
        let mut tab = Tab::from_stdin("# Piped\n", &root);
        tab.set_view_mode(ViewMode::Split);
        assert_eq!(tab.view_mode, ViewMode::Preview);
        assert!(!tab.is_editing());
        tab.set_view_mode(ViewMode::Edit);
        assert_eq!(tab.view_mode, ViewMode::Preview);
    }

    #[test]
    fn a_link_leaves_the_document_unless_it_names_a_place_in_it() {
        assert!(leaves_document("guide.md"));
        assert!(leaves_document("guide.md#setup"));
        assert!(leaves_document("[[notes]]"));
        assert!(leaves_document("[[notes#Setup]]"));
        assert!(!leaves_document("#setup"));
        assert!(!leaves_document("[[#Setup]]"));
    }

    #[test]
    fn words_are_counted_in_prose_not_in_code_blocks() {
        assert_eq!(count_words("Two words."), 2);
        assert_eq!(count_words("# A heading\n\nAnd a paragraph."), 5);
        let doc = "Before the code.\n\n```rust\nfn main() { let x = 1; }\n```\n\n    indented code here\n\nAfter it.";
        assert_eq!(count_words(doc), 5);
        // Inline code is read as part of the sentence.
        assert_eq!(count_words("Run `cargo build` now."), 4);
    }

    #[test]
    fn inline_markup_does_not_split_or_join_words() {
        assert_eq!(count_words("**bold**er and *it*alic"), 3);
        assert_eq!(
            count_words("A [link text](https://example.com/long/path) here."),
            4
        );
        assert_eq!(count_words("one\ntwo"), 2);
        assert_eq!(count_words("- one\n- two\n- three"), 3);
        assert_eq!(count_words("| a | b |\n|---|---|\n| c | d |"), 4);
        // Punctuation alone is no word; a contraction is one.
        assert_eq!(count_words("Wait — don't go."), 3);
    }

    #[test]
    fn html_math_front_matter_and_image_text_are_not_read() {
        assert_eq!(
            count_words("---\ntitle: A long title\ntags: [a, b]\n---\n\nBody text."),
            2
        );
        assert_eq!(count_words("<div class=\"note\">\n\nInside.\n\n</div>"), 1);
        assert_eq!(count_words("Area $\\pi r^2$ grows."), 2);
        assert_eq!(count_words("See ![a cat on a mat](cat.png) here."), 2);
    }

    #[test]
    fn each_ideograph_is_a_word() {
        assert_eq!(count_words("日本語の文章"), 6);
        assert_eq!(count_words("中文 and English"), 4);
        // Hangul is written with spaces between words.
        assert_eq!(count_words("한국어 문장입니다"), 2);
    }

    #[test]
    fn the_load_counts_the_words_with_the_outline() {
        let (_, _, _, stats) = parse_document_with_stats(
            "# Title\n\nSome text.\n\n```\nnot this\n```",
            Path::new("/docs/doc.md"),
        );
        assert_eq!(stats.words, 3);
    }

    #[test]
    fn the_word_count_label_gives_minutes_rounded_up() {
        assert_eq!(word_count_label(0), None);
        assert_eq!(word_count_label(1).unwrap().0, "1 word · 1 min");
        assert_eq!(word_count_label(230).unwrap().0, "230 words · 1 min");
        assert_eq!(word_count_label(231).unwrap().0, "231 words · 2 min");
        assert_eq!(word_count_label(1234).unwrap().0, "1,234 words · 6 min");
        assert_eq!(
            word_count_label(1234).unwrap().1,
            "1,234 words, about 6 minutes to read at 230 words a minute"
        );
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_000_000), "1,000,000");
    }

    #[test]
    fn edit_mode_counts_again_at_most_every_interval() {
        let mut tab = Tab::with_content(PathBuf::from("/tmp/doc.md"), "one two".to_owned());
        assert_eq!(tab.word_count, 2);
        assert_eq!(tab.refresh_word_count(10.0), None);
        tab.content.push_str(" three");
        tab.words_dirty = true;
        assert_eq!(tab.refresh_word_count(10.0), None);
        assert_eq!(tab.word_count, 3);
        tab.content.push_str(" four");
        tab.words_dirty = true;
        let wait = tab.refresh_word_count(10.1).expect("too soon to count");
        assert!((wait - 0.2).abs() < 1e-9);
        assert_eq!(tab.word_count, 3);
        assert_eq!(tab.refresh_word_count(10.3), None);
        assert_eq!(tab.word_count, 4);
        assert!(!tab.words_dirty);
    }

    #[test]
    fn the_change_count_reads_the_change_on_screen() {
        assert_eq!(change_count_label(1, None), "1 change");
        assert_eq!(change_count_label(3, None), "3 changes");
        assert_eq!(change_count_label(3, Some(1)), "2 of 3");
        assert_eq!(change_count_label(1, Some(0)), "1 of 1");
    }

    #[test]
    fn links_to_files_the_viewer_does_not_show_are_source_links() {
        for link in [
            "src/main.rs",
            "src/main.rs#L42",
            "./Cargo.toml",
            "../scripts/check.sh?x=1",
            "Makefile",
            "shot.png",
            "docs/",
            // A file URL names a local path only in the platform's own form.
            if cfg!(windows) {
                "file:///C:/Windows/win.ini"
            } else {
                "file:///etc/hosts"
            },
        ] {
            assert!(is_local_source_link(link), "{link}");
        }
        for link in [
            "notes.md",
            "notes.md#intro",
            "readme.txt",
            "#heading",
            "https://example.com/a.rs",
            "mailto:a@b.c",
            "//host/a.rs",
            "?only=query",
        ] {
            assert!(!is_local_source_link(link), "{link}");
        }
    }

    #[test]
    fn a_line_fragment_names_its_first_line() {
        assert_eq!(source_line_fragment("L42"), Some(42));
        assert_eq!(source_line_fragment("L42-L50"), Some(42));
        assert_eq!(source_line_fragment("L42-50"), Some(42));
        assert_eq!(source_line_fragment("L7C3"), Some(7));
        assert_eq!(source_line_fragment("l9"), Some(9));
        assert_eq!(source_line_fragment("L0"), None);
        assert_eq!(source_line_fragment("L"), None);
        assert_eq!(source_line_fragment("L4x"), None);
        assert_eq!(source_line_fragment("intro"), None);
        assert_eq!(source_line_fragment("Lines"), None);
    }

    #[test]
    fn a_source_link_resolves_against_the_document_folder() {
        let root = std::env::temp_dir().join(format!("md-viewer-186-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src").join("my main.rs"), "fn main() {}\n").unwrap();
        let docs = root.join("docs");
        assert_eq!(
            source_link_target("../src/my%20main.rs#L42-L50", &docs),
            Ok((docs.join("../src/my main.rs"), Some(42)))
        );
        assert_eq!(
            source_link_target("../src/my%20main.rs#intro", &docs),
            Ok((docs.join("../src/my main.rs"), None))
        );
        let missing = source_link_target("../src/gone.rs", &docs).unwrap_err();
        assert!(missing.contains("does not exist"), "{missing}");
        // The document's links hook them, as they hook Markdown links.
        let links = parse_local_links(
            "[main](../src/my%20main.rs#L42) [notes](notes.md) [web](https://x.y/a.rs)",
            &docs.join("plan.md"),
        );
        assert!(
            links.contains(&"../src/my%20main.rs#L42".to_owned()),
            "{links:?}"
        );
        assert!(links.contains(&"notes.md".to_owned()), "{links:?}");
        assert!(
            !links.iter().any(|link| link.starts_with("https")),
            "{links:?}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// One frame of the whole app in a 1200 × 800 window, as eframe runs it.
    fn app_frame(ctx: &egui::Context, app: &mut MarkdownApp, events: Vec<egui::Event>) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::raw_input_hook(app, ctx, &mut input);
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
    }

    #[test]
    fn ctrl_s_saves_the_keys_typed_in_the_same_frame() {
        let document = reload_test_folder("save-typed-keys");
        fs::write(&document, "# Notes\n\nFirst line.\n").unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = MarkdownApp::new(&cc, StartupTarget::File(document.clone()), false);
        app.tabs[app.active_tab].set_view_mode(ViewMode::Edit);
        for _ in 0..3 {
            app_frame(&ctx, &mut app, vec![]);
        }

        // A click in the editor gives it the keyboard.
        let at = egui::pos2(app.document_rect.center().x, app.document_rect.top() + 60.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        app_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(at), button(true)],
        );
        app_frame(&ctx, &mut app, vec![button(false)]);
        assert!(ctx.text_edit_focused(), "the editor has the keyboard");

        // A busy window takes the typing and Ctrl+S in one frame.
        let key = |pressed| egui::Event::Key {
            key: egui::Key::S,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        app_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Text("typed".to_owned()), key(true), key(false)],
        );
        let saved = fs::read_to_string(&document).unwrap();
        assert!(saved.contains("typed"), "{saved:?}");
        let tab = &app.tabs[app.active_tab];
        assert_eq!(tab.content, saved);
        assert_eq!(tab.saved_content, saved);
        assert!(matches!(tab.save_flash, Some((true, _))));
        let _ = fs::remove_dir_all(document.parent().unwrap());
    }

    #[test]
    fn ctrl_s_then_ctrl_w_in_one_frame_saves_before_closing() {
        let document = reload_test_folder("save-then-close");
        fs::write(&document, "# Notes\n\nFirst line.\n").unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = MarkdownApp::new(&cc, StartupTarget::File(document.clone()), false);
        app.tabs[app.active_tab].set_view_mode(ViewMode::Edit);
        app_frame(&ctx, &mut app, vec![]);
        app.tabs[app.active_tab].content.push_str("Edited.\n");

        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        app_frame(
            &ctx,
            &mut app,
            vec![
                key(egui::Key::S, true),
                key(egui::Key::S, false),
                key(egui::Key::W, true),
                key(egui::Key::W, false),
            ],
        );
        assert!(app.tabs.is_empty(), "Ctrl+W closed the tab");
        let saved = fs::read_to_string(&document).unwrap();
        assert!(saved.ends_with("Edited.\n"), "{saved:?}");
        let _ = fs::remove_dir_all(document.parent().unwrap());
    }

    #[test]
    fn a_key_press_keeps_the_modifiers_it_went_down_with() {
        // Ctrl+E pressed and released within one frame: the frame ends with
        // no modifier held, the key event still carries Ctrl.
        let ctrl = egui::Modifiers::CTRL;
        let key = |key, pressed, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let events = vec![
            key(egui::Key::E, true, ctrl),
            key(egui::Key::E, false, ctrl),
            egui::Event::Text("x".to_owned()),
            key(egui::Key::F7, true, egui::Modifiers::SHIFT),
        ];
        assert_eq!(
            key_presses(&events),
            vec![
                (egui::Key::E, ctrl),
                (egui::Key::F7, egui::Modifiers::SHIFT)
            ]
        );
    }

    #[test]
    fn a_clamped_jump_asks_again_until_the_offset_holds() {
        // Landed.
        assert_eq!(change_jump_landing(100.0, 100.3, None), (true, None));
        // Not yet: ask, and remember where the view was.
        assert_eq!(
            change_jump_landing(500.0, 0.0, None),
            (false, Some((0.0, 1)))
        );
        // The view moved but stopped short: ask again.
        assert_eq!(
            change_jump_landing(500.0, 300.0, Some((0.0, 1))),
            (false, Some((300.0, 2)))
        );
        // It held where the last request left it: the end of the document.
        assert_eq!(
            change_jump_landing(500.0, 300.0, Some((300.0, 2))),
            (true, None)
        );
        // Out of requests.
        assert_eq!(
            change_jump_landing(500.0, 320.0, Some((300.0, CHANGE_JUMP_REVEALS))),
            (true, None)
        );
    }

    #[test]
    fn a_footnote_click_jumps_to_its_note_and_back() {
        let document = reload_test_folder("footnote-jump");
        let text = format!(
            "# Notes\n\n{}Here is the claim.[^src] And more.\n\n{}[^src]: The source, at last.\n",
            numbered_paragraphs("Paragraph", 30),
            numbered_paragraphs("Later", 300)
        );
        fs::write(&document, &text).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        preview_pass(&ctx, &mut tab, 400.0);
        let reference = text.find("[^src]").unwrap();
        let definition = text.find("[^src]:").unwrap();
        assert!(tab
            .cache
            .measured_source_end(tab.id)
            .is_some_and(|end| end <= definition));

        let settle = |tab: &mut Tab| {
            for _ in 0..200 {
                preview_pass(&ctx, tab, 400.0);
                if !tab.settle_change_jump() && tab.pending_scroll_offset.is_none() {
                    break;
                }
            }
            preview_pass(&ctx, tab, 400.0);
        };
        let reading_line = |tab: &Tab, source: usize| {
            tab.cache
                .measured_unit_top(tab.id, source)
                .expect("measured")
                - tab.scroll_offset
        };
        let inset = search_target_inset(tab.last_viewport_height);

        // What a click on the reference asks for.
        tab.cache.follow_footnote_reference("src", reference);
        let target = tab.cache.take_footnote_jump().expect("a jump");
        assert_eq!(target, definition);
        tab.jump_to_source(target);
        let (_, measure_target) = tab.take_scroll_requests();
        assert_eq!(measure_target, Some(definition), "measured toward");
        tab.jump_to_source(target);
        settle(&mut tab);
        // The notes end the document: the view stops at its end, with the
        // note in view.
        let note = reading_line(&tab, definition);
        assert!(
            note >= 0.0 && note + 18.0 <= tab.last_viewport_height,
            "the note in view: {note}"
        );
        assert!(
            (tab.scroll_offset - (tab.last_content_height - tab.last_viewport_height)).abs() <= 0.5,
            "at the very end, not where the first clamp left it"
        );
        assert_eq!(tab.change_cursor, None, "no change jump");

        // And the definition's number back.
        tab.cache.follow_footnote_back("src");
        let back = tab.cache.take_footnote_jump().expect("back");
        tab.jump_to_source(back);
        settle(&mut tab);
        assert!(
            (reading_line(&tab, reference) - inset).abs() <= 1.0,
            "the reference on the reading line"
        );
    }

    #[test]
    fn the_change_jump_walks_the_marked_changes() {
        let document = reload_test_folder("change-jump");
        let old = format!(
            "# Report\n\n{}## Later\n\n{}",
            numbered_paragraphs("Paragraph", 40),
            numbered_paragraphs("Later", 400)
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        let new = old
            .replacen("Paragraph 25 has", "Paragraph 25 now has", 1)
            .replacen("Later 390 has", "Later 390 now has", 1);
        fs::write(&document, &new).unwrap();
        assert!(tab.reload().unwrap().is_some());
        preview_pass(&ctx, &mut tab, 400.0);
        assert_eq!(tab.change_marks.len(), 2);
        assert_eq!(tab.changed_headers, [true, true]);
        let first = new.find("Paragraph 25 now").unwrap();
        let second = new.find("Later 390 now").unwrap();
        // The second change lies past what the first frames measured.
        assert!(tab
            .cache
            .measured_source_end(tab.id)
            .is_some_and(|end| end <= second));

        let settle = |tab: &mut Tab| {
            for _ in 0..200 {
                preview_pass(&ctx, tab, 400.0);
                if !tab.settle_change_jump() && tab.pending_scroll_offset.is_none() {
                    break;
                }
            }
            preview_pass(&ctx, tab, 400.0);
        };
        let reading_line = |tab: &Tab, source: usize| {
            tab.cache
                .measured_unit_top(tab.id, source)
                .expect("measured")
                - tab.scroll_offset
        };
        let inset = search_target_inset(tab.last_viewport_height);
        assert_eq!(tab.current_change(), None, "on no change yet");

        assert!(tab.jump_to_change(true));
        settle(&mut tab);
        assert!(
            (reading_line(&tab, first) - inset).abs() <= 1.0,
            "the first change"
        );
        assert_eq!(tab.current_change(), Some(0));
        assert!(tab.jump_to_change(true));
        // The renderer measures toward it, as toward a heading or a match.
        let (_, measure_target) = tab.take_scroll_requests();
        assert_eq!(measure_target, Some(second));
        settle(&mut tab);
        assert!(
            (reading_line(&tab, second) - inset).abs() <= 1.0,
            "the second change"
        );
        assert_eq!(tab.current_change(), Some(1));
        assert!(tab.jump_to_change(false));
        settle(&mut tab);
        assert!(
            (reading_line(&tab, first) - inset).abs() <= 1.0,
            "back to the first"
        );
        assert_eq!(tab.current_change(), Some(0));

        // Scrolled away from it: on no change any more.
        tab.pending_scroll_offset = Some(0.0);
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert_eq!(tab.current_change(), None, "the change left the view");
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_rewritten_block_the_reader_is_inside_keeps_the_reader_there() {
        // A code block taller than the pane, with the reader deep inside it:
        // no unit on screen is unchanged once its first line changes. The
        // reader stays as far into it as before, as the pixel offset alone
        // would keep them, rather than going to its top.
        let document = reload_test_folder("inside");
        let lines: String = (0..200).map(|i| format!("code line {i}\n")).collect();
        let old = format!("Intro paragraph.\n\n```\n{lines}```\n\nAfter the code.\n");
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1500.0);
        let delta = distance_above_pane(&tab, "code line 0");
        assert!(delta > 1000.0, "deep inside the code block");
        fs::write(&document, old.replacen("```\n", "```text\n", 1)).unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..3 {
            preview_pass(&ctx, &mut tab, 400.0);
        }
        assert!(
            (distance_above_pane(&tab, "code line 0") - delta).abs() <= 1.0,
            "{:.1} into the code block, was {delta:.1}",
            distance_above_pane(&tab, "code line 0")
        );
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn the_outline_pin_survives_the_move_a_reload_anchor_makes() {
        // The reader clicked "Target" in the outline; an agent then adds text
        // above it. The anchor moves the view in a pass it discards, and the
        // pin settles where the view ends up, not where that pass started.
        let document = reload_test_folder("pin-move");
        let old = format!(
            "{}## Target\n\n{}",
            numbered_paragraphs("Paragraph", 30),
            numbered_paragraphs("After", 30)
        );
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 1200.0);
        let index = tab
            .outline_headers
            .iter()
            .position(|header| header.title == "Target")
            .unwrap();
        tab.jumped_header = Some(JumpedHeader {
            index,
            landed_at: Some(tab.scroll_offset),
        });
        let before = tab.scroll_offset;
        fs::write(
            &document,
            format!("{}{old}", numbered_paragraphs("Inserted", 8)),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        for _ in 0..4 {
            preview_pass_with_outline(&ctx, &mut tab, 400.0);
        }
        assert!(
            tab.scroll_offset > before + 100.0,
            "the anchor moved the view"
        );
        assert_eq!(
            tab.jumped_header.map(|jump| jump.index),
            Some(index),
            "still pinned"
        );
        assert_eq!(tab.active_header, Some(index));
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_heading_jump_that_survives_a_reload_keeps_its_outline_highlight() {
        let document = reload_test_folder("pin");
        let old = format!(
            "{}## Target\n\n{}",
            numbered_paragraphs("Paragraph", 30),
            numbered_paragraphs("After", 30)
        );
        fs::write(&document, &old).unwrap();
        let mut tab = Tab::new(document.clone()).unwrap();
        let index = tab
            .outline_headers
            .iter()
            .position(|header| header.title == "Target")
            .unwrap();
        tab.jumped_header = Some(JumpedHeader {
            index,
            landed_at: Some(500.0),
        });
        tab.pending_header_jump = Some(PendingHeaderJump::new(&tab.outline_headers[index]));

        // Headings added above: the pin follows its heading, and where it
        // lands is decided anew.
        fs::write(&document, format!("# New title\n\n## New section\n\n{old}")).unwrap();
        assert!(tab.reload().unwrap().is_some());
        let moved = tab
            .outline_headers
            .iter()
            .position(|header| header.title == "Target")
            .unwrap();
        assert_eq!(moved, index + 2);
        assert_eq!(tab.jumped_header.map(|jump| jump.index), Some(moved));
        assert_eq!(tab.jumped_header.and_then(|jump| jump.landed_at), None);

        // Its line changed: not pinned any more.
        fs::write(
            &document,
            tab.content.replace("## Target", "## Target, renamed"),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(tab.jumped_header.is_none());
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_reload_marks_what_changed_until_a_change_the_reader_saw() {
        let document = reload_test_folder("marks");
        let old = numbered_paragraphs("Paragraph", 30);
        fs::write(&document, &old).unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        let marked = |tab: &Tab| -> Vec<String> {
            tab.change_marks
                .iter()
                .map(|mark| tab.content[mark.clone()].chars().take(12).collect())
                .collect()
        };
        let edit = |text: &str, number: usize| {
            text.replacen(
                &format!("Paragraph {number} has"),
                &format!("Paragraph {number} now has"),
                1,
            )
        };

        fs::write(&document, edit(&old, 3)).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(marked(&tab), ["Paragraph 3 "]);
        assert_eq!(tab.cache.change_marks(), tab.change_marks.as_slice());

        // Not shown in between: the earlier change stays marked.
        fs::write(&document, edit(&tab.content, 10)).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(marked(&tab), ["Paragraph 3 ", "Paragraph 10"]);

        // Shown, then changed again: only the new change is marked.
        preview_pass(&ctx, &mut tab, 400.0);
        fs::write(&document, edit(&tab.content, 20)).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert_eq!(marked(&tab), ["Paragraph 20"]);

        // Edit mode, and another document, clear them.
        tab.set_edit_mode(true);
        assert!(tab.change_marks.is_empty() && tab.cache.change_marks().is_empty());
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    #[test]
    fn a_background_reload_marks_the_tab_until_it_is_shown() {
        let document = reload_test_folder("tab-mark");
        let old = numbered_paragraphs("Paragraph", 10);
        fs::write(&document, &old).unwrap();
        // Opened in the background (session restore, Ctrl+Click), never shown.
        let unshown = Tab::new(document.clone()).unwrap();
        assert!(!unshown.has_unseen_changes(), "a tab no reload changed");
        let ctx = egui::Context::default();
        let mut tab = tab_at(&ctx, &document, 0.0);
        assert!(!tab.has_unseen_changes());

        // The same bytes again: nothing changed.
        assert!(tab.reload().unwrap().is_none());
        assert!(!tab.has_unseen_changes());

        // Changed while another tab was shown: marked until it is shown.
        fs::write(
            &document,
            old.replacen("Paragraph 3 has", "Paragraph 3 now has", 1),
        )
        .unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(tab.has_unseen_changes());
        preview_pass(&ctx, &mut tab, 400.0);
        assert!(!tab.has_unseen_changes(), "shown: the mark goes");
        assert!(!tab.change_marks.is_empty(), "the change bars stay");

        // In Edit mode the reloaded text is not shown as a preview.
        tab.set_edit_mode(true);
        fs::write(&document, &old).unwrap();
        assert!(tab.reload().unwrap().is_some());
        assert!(!tab.has_unseen_changes());
        fs::remove_dir_all(document.parent().unwrap()).ok();
    }

    /// One frame of a window `width` points wide holding a resizable left
    /// sidebar sized like md-viewer's (`SidebarSizing`, `chosen` updated
    /// like `explorer_width`) and a document. Returns the width the sidebar
    /// was drawn at and its panel id.
    fn sidebar_frame(
        ctx: &egui::Context,
        width: f32,
        chosen: &mut f32,
        events: Vec<egui::Event>,
    ) -> (f32, egui::Id) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 600.0),
            )),
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            events,
            ..Default::default()
        };
        let mut shown = None;
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                let panel_id = root.scope_id().with_salt(egui::IdSalt::new("sidebar"));
                let cap = sidebar_cap(ctx.content_rect().width(), 1);
                let sizing = SidebarSizing::begin(ctx, panel_id, *chosen, cap);
                let panel = sizing
                    .size(egui::Panel::left("sidebar").resizable(true))
                    .show(root, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| ui.label("files"));
                    });
                let drawn = panel.response.rect.width();
                *chosen = sizing.chosen_after(*chosen, drawn);
                egui::CentralPanel::default().show(root, |ui| {
                    ui.label("document");
                });
                shown = Some((drawn, panel_id));
            });
        });
        out.textures_delta.clear();
        shown.expect("sidebar shown")
    }

    /// Drag `sidebar_frame`'s divider from x `from` to `to` and let go.
    /// Returns the width drawn on the frame after.
    fn drag_sidebar_divider(
        ctx: &egui::Context,
        width: f32,
        chosen: &mut f32,
        from: f32,
        to: f32,
    ) -> f32 {
        let at = |x| egui::pos2(x, 300.0);
        let button = |x, pressed| egui::Event::PointerButton {
            pos: at(x),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        sidebar_frame(
            ctx,
            width,
            chosen,
            vec![egui::Event::PointerMoved(at(from))],
        );
        sidebar_frame(ctx, width, chosen, vec![button(from, true)]);
        for step in 1..=4 {
            let x = from + (to - from) * step as f32 / 4.0;
            sidebar_frame(ctx, width, chosen, vec![egui::Event::PointerMoved(at(x))]);
        }
        sidebar_frame(ctx, width, chosen, vec![button(to, false)]);
        sidebar_frame(ctx, width, chosen, vec![]).0
    }

    #[test]
    fn a_capped_sidebar_gets_its_chosen_width_back_when_the_window_widens() {
        let ctx = egui::Context::default();
        let mut chosen = 404.0;
        let frames = |ctx: &egui::Context, width, chosen: &mut f32| {
            (0..3)
                .map(|_| sidebar_frame(ctx, width, chosen, vec![]).0)
                .last()
                .expect("frames ran")
        };
        assert!((frames(&ctx, 2098.0, &mut chosen) - 404.0).abs() < 0.5);
        // 900 pt: the document keeps 540, the sidebar gets the other 360.
        assert!((frames(&ctx, 900.0, &mut chosen) - 360.0).abs() < 0.5);
        assert_eq!(chosen, 404.0, "a narrow window is not the user's choice");
        // egui remembers the 360 it drew; the chosen width must win over it.
        let (drawn, _) = sidebar_frame(&ctx, 2098.0, &mut chosen, vec![]);
        assert!((drawn - 404.0).abs() < 0.5, "drawn {drawn}");
    }

    #[test]
    fn a_sidebar_drag_stops_at_the_cap_and_a_narrower_drag_is_the_new_width() {
        let ctx = egui::Context::default();
        let mut chosen = 404.0;
        let narrow = 900.0;
        let cap = sidebar_cap(narrow, 1);
        for _ in 0..3 {
            sidebar_frame(&ctx, narrow, &mut chosen, vec![]);
        }
        // Wider than the cap: the divider stops there, and the wider choice
        // stays for a wider window.
        let drawn = drag_sidebar_divider(&ctx, narrow, &mut chosen, cap, cap + 200.0);
        assert!((drawn - cap).abs() < 0.5, "drawn {drawn}, cap {cap}");
        assert_eq!(chosen, 404.0);
        // Narrower: the new width, kept when the window widens.
        let drawn = drag_sidebar_divider(&ctx, narrow, &mut chosen, cap, 250.0);
        assert!((drawn - 250.0).abs() < 0.5, "drawn {drawn}");
        assert!((chosen - 250.0).abs() < 0.5, "chosen {chosen}");
        let (drawn, _) = sidebar_frame(&ctx, 2098.0, &mut chosen, vec![]);
        assert!((drawn - 250.0).abs() < 0.5, "drawn {drawn}");
    }

    #[test]
    fn a_screen_reader_resize_of_a_sidebar_is_the_new_width() {
        let ctx = egui::Context::default();
        let mut chosen = 200.0;
        let mut panel_id = egui::Id::NULL;
        for _ in 0..3 {
            panel_id = sidebar_frame(&ctx, 2000.0, &mut chosen, vec![]).1;
        }
        let increment = egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
            action: egui::accesskit::Action::Increment,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: panel_id.with("__resize").accesskit_id(),
            data: None,
        });
        let step = ctx.global_style().spacing.interact_size.x;
        let (drawn, _) = sidebar_frame(&ctx, 2000.0, &mut chosen, vec![increment]);
        assert!((drawn - (200.0 + step)).abs() < 0.5, "drawn {drawn}");
        assert!((chosen - drawn).abs() < 0.5, "chosen {chosen}");
        let (drawn, _) = sidebar_frame(&ctx, 2000.0, &mut chosen, vec![]);
        assert!((drawn - (200.0 + step)).abs() < 0.5, "kept: drawn {drawn}");
    }

    #[test]
    fn edge_autoscroll_speed_is_zero_inside_and_signed_at_the_edges() {
        let (top, bottom) = (100.0, 700.0);
        assert_eq!(edge_autoscroll_speed(400.0, top, bottom), 0.0);
        assert_eq!(
            edge_autoscroll_speed(top + EDGE_AUTOSCROLL_ZONE + 1.0, top, bottom),
            0.0
        );
        let near_bottom = edge_autoscroll_speed(bottom - 1.0, top, bottom);
        let past_bottom = edge_autoscroll_speed(bottom + 100.0, top, bottom);
        assert!(near_bottom > 0.0, "inside the bottom band scrolls down");
        assert!(past_bottom > near_bottom, "speed grows past the edge");
        assert!(
            edge_autoscroll_speed(top - 50.0, top, bottom) < 0.0,
            "above scrolls up"
        );
        assert_eq!(
            edge_autoscroll_speed(bottom + 1.0e6, top, bottom),
            3000.0,
            "capped"
        );
        // A very short area keeps a usable middle instead of being all edge.
        assert_eq!(edge_autoscroll_speed(110.0, 100.0, 120.0), 0.0);
    }

    /// Drives one frame of an editor laid out like md-viewer's: a vertical
    /// ScrollArea holding a multiline TextEdit, followed by the focus keeper.
    fn editor_frame(
        ctx: &egui::Context,
        text: &mut String,
        focus: &mut EditorFocus,
        events: Vec<egui::Event>,
    ) -> (egui::Id, egui::Rect) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut ids = None;
        let mut out = ctx.run_pass(input, |ctx| {
            ctx.root_ui(|root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let out = egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| ui.add(egui::TextEdit::multiline(text)));
                    focus.keep_through_scrollbar_press(ui, out.inner.id, out.inner_rect);
                    ids = Some((out.inner.id, out.inner_rect));
                });
            });
        });
        out.textures_delta.clear();
        ids.expect("editor shown")
    }

    #[test]
    fn a_click_on_the_editor_scrollbar_keeps_focus_and_selection() {
        let ctx = egui::Context::default();
        let mut text: String = (0..300).map(|i| format!("line {i:03}\n")).collect();
        let mut focus = EditorFocus::default();
        let (id, inner) = editor_frame(&ctx, &mut text, &mut focus, vec![]);

        let selection = egui::text::CCursorRange::two(
            egui::text::CCursor::new(9),
            egui::text::CCursor::new(45),
        );
        ctx.memory_mut(|m| m.request_focus(id));
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(selection));
        state.store(&ctx, id);
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        assert!(ctx.memory(|m| m.has_focus(id)), "setup: editor focused");

        // A quick click on the scrollbar track: press and release in one frame.
        let pos = egui::pos2(inner.right() - 3.0, inner.bottom() - 40.0);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        editor_frame(
            &ctx,
            &mut text,
            &mut focus,
            vec![egui::Event::PointerMoved(pos), button(true), button(false)],
        );
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        editor_frame(&ctx, &mut text, &mut focus, vec![]);

        assert!(
            ctx.memory(|m| m.has_focus(id)),
            "editor lost focus to its scrollbar"
        );
        let kept = egui::TextEdit::load_state(&ctx, id).and_then(|s| s.cursor.char_range());
        assert_eq!(kept, Some(selection), "selection collapsed");
    }

    #[test]
    fn a_click_outside_the_scrollbar_still_takes_the_focus() {
        let ctx = egui::Context::default();
        let mut text: String = (0..300).map(|i| format!("line {i:03}\n")).collect();
        let mut focus = EditorFocus::default();
        let (id, _inner) = editor_frame(&ctx, &mut text, &mut focus, vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        assert!(ctx.memory(|m| m.has_focus(id)), "setup: editor focused");
        // The editor fills the panel, so press on the panel's margin, outside
        // both the TextEdit and the scrollbar strip.
        let pos = egui::pos2(2.0, 2.0);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        editor_frame(
            &ctx,
            &mut text,
            &mut focus,
            vec![egui::Event::PointerMoved(pos), button(true), button(false)],
        );
        editor_frame(&ctx, &mut text, &mut focus, vec![]);
        assert!(
            !ctx.memory(|m| m.has_focus(id)),
            "a click elsewhere must still unfocus"
        );
    }

    /// #266: on compositors without server-side decorations (GNOME/mutter on
    /// Wayland, weston) winit draws the title bar itself. Without its
    /// `wayland-csd-adwaita` feature that is sctk's fallback frame, which
    /// ignores double-clicks, so the title bar could not maximize the window.
    /// eframe turns the feature on only through its default features, which
    /// md-viewer disables; `Cargo.toml` asks winit for it directly.
    #[test]
    fn wayland_title_bar_uses_the_adwaita_frame() {
        let lock = include_str!("../Cargo.lock");
        assert!(
            lock.lines().any(|l| l.trim() == "name = \"sctk-adwaita\""),
            "sctk-adwaita is not in the dependency graph: winit falls back to a \
             title bar that cannot maximize on double-click (#266)"
        );
    }

    #[test]
    fn the_font_family_scan_does_not_start_at_startup() {
        let list = FontFamilyList::default();
        assert!(!list.requested, "a new app must not have started the scan");
        assert!(!list.scanning());
    }

    #[test]
    fn the_font_family_scan_starts_once_and_delivers() {
        let spawns = std::cell::Cell::new(0);
        let (tx, rx) = mpsc::channel();
        let mut rx = Some(rx);
        let mut list = FontFamilyList::default();
        list.request(|| {
            spawns.set(spawns.get() + 1);
            rx.take()
        });
        assert!(list.scanning());
        assert!(!list.poll(), "nothing sent yet");

        tx.send(vec!["Noto Sans".to_owned(), "DejaVu Serif".to_owned()])
            .unwrap();
        assert!(list.poll(), "the list arrived");
        assert!(!list.scanning());
        assert_eq!(list.names, ["Noto Sans", "DejaVu Serif"]);
        assert_eq!(list.names_lower, ["noto sans", "dejavu serif"]);

        // Reopening the dialog must not scan again.
        list.request(|| {
            spawns.set(spawns.get() + 1);
            None
        });
        assert_eq!(spawns.get(), 1, "the scan ran more than once");
        assert_eq!(list.names.len(), 2);
    }

    #[test]
    fn a_scan_that_ends_without_a_result_stops_scanning() {
        let mut list = FontFamilyList::default();
        list.request(|| {
            let (tx, rx) = mpsc::channel::<Vec<String>>();
            drop(tx);
            Some(rx)
        });
        assert!(!list.poll());
        assert!(!list.scanning(), "a dead scan must not spin forever");
        assert!(list.names.is_empty());
    }

    /// `is_local_markdown_link` skips classification for a destination
    /// without a `.`; that shortcut must never change an answer.
    #[test]
    fn the_dot_shortcut_never_rejects_a_markdown_destination() {
        let mut corpus: Vec<String> = [
            "guide.md",
            "GUIDE.MD",
            "a/b.markdown",
            "notes.txt",
            "file:///tmp/x.md",
            "file:///tmp/%2Emd",
            "bad%FF.md",
            "guide.md?v=2#s",
            "#anchor",
            "md",
            "%2Emd",
            "dir/",
            "",
            "?q=1",
            "a#b.md",
            "https://e.com/x.md",
            "//host/x.md",
            "C:\\docs\\guide.md",
            "readme",
            "\u{212A}.md",
            "x.m\u{212A}d",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for path in ["README.md", "CHANGELOG.md", "docs/LESSONS.md"] {
            if let Ok(text) =
                std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/").to_owned() + path)
            {
                corpus.extend(text.split_whitespace().map(str::to_owned));
            }
        }
        assert!(
            corpus.len() > 1000,
            "the corpus did not load: {}",
            corpus.len()
        );
        for destination in &corpus {
            if classified_as_local_markdown(destination) {
                assert!(
                    destination.contains('.'),
                    "{destination:?} names a Markdown file without a dot"
                );
            }
            assert_eq!(
                is_local_markdown_link(destination),
                classified_as_local_markdown(destination),
                "{destination:?}"
            );
        }
    }

    /// `parse_document` gives exactly what the two separate passes give.
    #[test]
    fn one_document_parse_matches_the_separate_outline_and_link_passes() {
        let dir = std::env::temp_dir().join(format!("mdv-parse-doc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/guide.md"), "# Guide\n").unwrap();
        std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
        let document = dir.join("doc.md");
        let fixture = "# Title\n\nSee docs/guide.md and [notes](notes.md), [x](#title).\n\n\
                       ## Dup\n\n## Dup\n\n```\ndocs/guide.md in code\n```\n\n\
                       ### `code` heading with $x^2$ and a footnote[^1]\n\n[^1]: note\n\n\
                       Inline `notes.md` and https://example.com/a.md\n";
        let readme = include_str!("../README.md");
        for content in [fixture, readme] {
            let (headers, links, _) = parse_document(content, &document);
            let separate = parse_headers(content);
            assert_eq!(headers.document_title, separate.document_title);
            let key = |h: &Header| {
                (
                    h.level,
                    h.title.clone(),
                    h.source_start,
                    h.line_number,
                    h.section.clone(),
                )
            };
            assert_eq!(
                headers.outline_headers.iter().map(key).collect::<Vec<_>>(),
                separate.outline_headers.iter().map(key).collect::<Vec<_>>()
            );
            assert_eq!(links, parse_local_links(content, &document));
        }
        let (headers, links, _) = parse_document(fixture, &document);
        assert_eq!(
            headers.outline_headers.len(),
            4,
            "{:?}",
            headers
                .outline_headers
                .iter()
                .map(|h| &h.title)
                .collect::<Vec<_>>()
        );
        assert!(
            links.contains(&"docs/guide.md".to_owned()) && links.contains(&"notes.md".to_owned()),
            "{links:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every outline row's title and the source "Copy Section as Markdown"
    /// copies for it (devlog 146), in outline order.
    fn assert_sections(content: &str, expected: &[(&str, &str)]) {
        let headers = parse_headers(content).outline_headers;
        let copied: Vec<(&str, &str)> = headers
            .iter()
            .map(|h| (h.title.as_str(), section_markdown(content, h).unwrap()))
            .collect();
        assert_eq!(copied, expected);
    }

    #[test]
    fn a_section_runs_to_the_next_heading_of_its_level_or_higher() {
        let content = "# Doc\n\nintro\n\n## Install\n\nstep\n\n### From source\n\nbuild\n\n\
                       ## Usage\n\nuse it\n\n### Flags\n\nflags\n\n# Appendix\n\nnotes\n";
        // The first h1 is the document title and also the first outline row;
        // its section runs to the later h1.
        assert_eq!(
            parse_headers(content).document_title.as_deref(),
            Some("Doc")
        );
        assert_sections(
            content,
            &[
                (
                    "Doc",
                    "# Doc\n\nintro\n\n## Install\n\nstep\n\n### From source\n\nbuild\n\n\
                     ## Usage\n\nuse it\n\n### Flags\n\nflags\n",
                ),
                (
                    "Install",
                    "## Install\n\nstep\n\n### From source\n\nbuild\n",
                ),
                ("From source", "### From source\n\nbuild\n"),
                ("Usage", "## Usage\n\nuse it\n\n### Flags\n\nflags\n"),
                ("Flags", "### Flags\n\nflags\n"),
                ("Appendix", "# Appendix\n\nnotes\n"),
            ],
        );
    }

    #[test]
    fn hash_lines_in_code_blocks_do_not_end_a_section() {
        let content = "## Real\n\n```sh\n# not a heading\n## nor this\n```\n\n\
                       ~~~\n# also code\n~~~\n\n    # indented code\n\nafter\n\n## Next\n\nx\n";
        assert_sections(
            content,
            &[
                (
                    "Real",
                    "## Real\n\n```sh\n# not a heading\n## nor this\n```\n\n\
                     ~~~\n# also code\n~~~\n\n    # indented code\n\nafter\n",
                ),
                ("Next", "## Next\n\nx\n"),
            ],
        );
    }

    #[test]
    fn setext_headings_have_sections() {
        let content = "Title\n=====\n\nIntro\n\nPart One\n--------\n\none\n\n### Detail\n\nd\n\n\
                       Part Two\n--------\n\ntwo\n";
        assert_sections(
            content,
            &[
                ("Title", content),
                ("Part One", "Part One\n--------\n\none\n\n### Detail\n\nd\n"),
                ("Detail", "### Detail\n\nd\n"),
                ("Part Two", "Part Two\n--------\n\ntwo\n"),
            ],
        );
    }

    #[test]
    fn a_section_drops_only_its_trailing_blank_lines() {
        // The last section runs to the end of the text. Trailing spaces on
        // its last line with content are content.
        assert_sections(
            "## A\n\na\n\n\n## B\n\nb  \n\n \t\n\n",
            &[("A", "## A\n\na\n"), ("B", "## B\n\nb  \n")],
        );
        assert_sections(
            "## A\r\n\r\na\r\n\r\n## B\r\nb\r\n\r\n",
            &[("A", "## A\r\n\r\na\r\n"), ("B", "## B\r\nb\r\n")],
        );
        assert_sections("intro\n\n## C\ntext", &[("C", "## C\ntext")]);
    }

    #[test]
    fn sections_follow_headings_that_have_no_title_or_sit_in_containers() {
        // `##` alone is an empty h2: no outline row, but a heading.
        assert_sections("## A\n\na\n\n##\n\nafter\n", &[("A", "## A\n\na\n")]);
        // Sections start and end at the start of a heading's line, so a
        // quoted heading keeps its `> ` and a listed one its `- `.
        assert_sections(
            "> ## Quoted\n> text\n\n- item\n- ## Listed\n\n## After\n",
            &[
                ("Quoted", "> ## Quoted\n> text\n\n- item\n"),
                ("Listed", "- ## Listed\n"),
                ("After", "## After\n"),
            ],
        );
    }

    /// In Edit mode `content` is the editor's buffer, while the outline keeps
    /// the offsets of the text it was parsed from. A copy reads the edited
    /// text (devlog 146).
    #[test]
    fn a_section_is_copied_from_the_edited_text() {
        let dir = std::env::temp_dir().join(format!("mdv-copy-section-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let document = dir.join("plan.md");
        std::fs::write(
            &document,
            "# Plan\n\n## Notes\n\nold\n\n## Step\n\ns\n\n## Notes\n\nsecond\n",
        )
        .unwrap();
        let mut tab = Tab::new(document).unwrap();
        let titles: Vec<_> = tab.outline_headers.iter().map(|h| &h.title).collect();
        assert_eq!(titles, ["Plan", "Notes", "Step", "Notes"]);
        assert_eq!(tab.section_source(1), Some("## Notes\n\nold\n"));

        // What typing in the editor does.
        tab.content = "# Plan\n\nA new intro.\n\n## Notes\n\nedited\n\n## Inserted\n\ni\n\n\
                       ## Step\n\ns\n\n## Notes\n\nsecond, edited\n"
            .to_owned();
        tab.outline_stale = true;
        assert_eq!(tab.section_source(1), Some("## Notes\n\nedited\n"));
        assert_eq!(tab.section_source(2), Some("## Step\n\ns\n"));
        assert_eq!(
            tab.section_source(3),
            Some("## Notes\n\nsecond, edited\n"),
            "the second row named Notes is the second heading named Notes"
        );

        // A heading renamed in the editor is no longer in the text.
        tab.content = tab.content.replace("## Step", "## Stage");
        assert_eq!(tab.section_source(2), None);

        // A reload parses the outline again.
        tab.reload().unwrap();
        assert!(!tab.outline_stale);
        assert_eq!(tab.section_source(1), Some("## Notes\n\nold\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
