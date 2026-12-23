//! The command search (F1, or `>` in Quick Open; devlog 254): what the menus
//! and the settings do, by name.

use crate::egui;
use crate::{
    quick_open_query_chars, settings, theme::Look, toggled_view_mode, zoomed, AfterPrompt,
    MarkdownApp, PageWidth, ViewMode, ZOOM_STEP,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    NewTab,
    OpenFiles,
    GoToFile,
    GoToHeading,
    OpenUrl,
    OpenFolder,
    CloseFolder,
    CloseTab,
    CloseOtherTabs,
    NextTab,
    PreviousTab,
    Save,
    OpenInEditor,
    RevealInFolder,
    CopyPath,
    ExportHtml,
    ExportPdf,
    Print,
    Find,
    SearchInFolder,
    WatchFiles,
    Quit,
    Back,
    Forward,
    Review,
    NextChange,
    PreviousChange,
    NextHeading,
    PreviousHeading,
    Fold(bool),
    AiMemory,
    AddComment,
    Comments,
    AddBookmark,
    Mode(ViewMode),
    EditTopBlock,
    /// Dark, light, or as the system has it.
    Dark(Option<bool>),
    Look(Look),
    Explorer,
    Outline,
    Reading,
    Width(PageWidth),
    Framed(bool),
    SideNotes,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    TabBar,
    LineNumbers,
    ClickToEdit,
    Settings(settings::Page),
}

/// A command as the list shows it.
#[derive(Clone, Debug)]
pub(crate) struct CommandRow {
    pub(crate) command: Command,
    pub(crate) label: &'static str,
    pub(crate) keys: &'static str,
    /// Other words it is found by.
    words: &'static str,
    /// What the row says after its name: the choice in effect.
    pub(crate) detail: &'static str,
}

/// The command query of a palette query that starts with `>`.
pub(crate) fn command_query(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix('>')
}

/// How well `row` fits the words of `query`: whole beginnings of words in its
/// name first, then those of its other words, then loose letters of the name.
fn rank_of(row: &CommandRow, query: &str) -> Option<(u8, i32)> {
    let label = row.label.to_lowercase();
    let words = row.words.to_lowercase();
    let starts = |text: &str, part: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(part))
    };
    let query = query.to_lowercase();
    let parts: Vec<&str> = query.split_whitespace().collect();
    if parts.iter().all(|part| starts(&label, part)) {
        // The name that starts with it before one that has it further in.
        let first = parts.first().is_none_or(|part| label.starts_with(part));
        return Some((0, i32::from(!first)));
    }
    if parts
        .iter()
        .all(|part| starts(&label, part) || starts(&words, part))
    {
        return Some((1, 0));
    }
    let chars = quick_open_query_chars(&query);
    let label: Vec<char> = label.chars().collect();
    crate::fuzzy_score(&chars, &label).map(|score| (2, -score))
}

/// The rows for `query`, best first; an empty one keeps their order.
pub(crate) fn rank_commands(query: &str, rows: &[CommandRow]) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..rows.len()).collect();
    }
    let mut ranked: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| Some((rank_of(row, query)?, index)))
        .collect();
    ranked.sort();
    // Loose letters are a guess, for when nothing better is there.
    if ranked.first().is_some_and(|((tier, _), _)| *tier < 2) {
        ranked.retain(|((tier, _), _)| *tier < 2);
    }
    ranked.into_iter().map(|(_, index)| index).collect()
}

impl MarkdownApp {
    /// The commands that do something now, the last one used first.
    pub(crate) fn commands(&self) -> Vec<CommandRow> {
        let tab = self.tabs.get(self.active_tab);
        let document = tab.is_some();
        let own_file = tab.is_some_and(|tab| !tab.is_virtual());
        let preview = tab.is_some_and(|tab| tab.shows_preview());
        let headings = preview && tab.is_some_and(|tab| !tab.outline_headers.is_empty());
        let changes = preview && tab.is_some_and(|tab| !tab.change_marks.is_empty());
        let reviewing = tab.is_some_and(|tab| tab.reviews.open);
        let mode = tab.map(|tab| tab.view_mode);
        let folder = self.file_explorer.root.is_some();
        let export = self.can_export();
        let mut rows = Vec::new();
        let mut add = |there: bool, command, label, keys, words| {
            if there {
                rows.push(CommandRow {
                    command,
                    label,
                    keys,
                    words,
                    detail: "",
                });
            }
        };
        let either = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
        use Command as C;

        add(
            true,
            C::GoToFile,
            "Go to File",
            "Ctrl+P",
            "quick open datei",
        );
        add(
            true,
            C::GoToHeading,
            "Go to Heading",
            "",
            "section überschrift",
        );
        add(
            true,
            C::OpenFiles,
            "Open Files...",
            "Ctrl+O",
            "datei öffnen",
        );
        add(true, C::NewTab, "New Tab...", "Ctrl+T", "open neuer tab");
        add(
            true,
            C::OpenFolder,
            "Open Folder...",
            "",
            "directory ordner öffnen",
        );
        add(
            folder,
            C::CloseFolder,
            "Close Folder",
            "",
            "ordner schließen",
        );
        add(
            true,
            C::OpenUrl,
            "Open URL...",
            "",
            "web address link adresse",
        );
        add(
            document,
            C::Find,
            "Find in Document...",
            "Ctrl+F",
            "search text suchen",
        );
        add(
            folder,
            C::SearchInFolder,
            "Search in Folder...",
            "Ctrl+Shift+F",
            "find grep ordner suchen",
        );
        add(
            own_file && mode != Some(ViewMode::Preview),
            C::Mode(ViewMode::Preview),
            "Preview",
            "",
            "read mode view vorschau",
        );
        add(
            own_file && mode != Some(ViewMode::Edit),
            C::Mode(ViewMode::Edit),
            "Edit Mode",
            "Ctrl+E",
            "editor source write bearbeiten",
        );
        add(
            own_file && mode != Some(ViewMode::Split),
            C::Mode(ViewMode::Split),
            "Split Editor",
            "Ctrl+Alt+E",
            "edit side by side geteilt",
        );
        add(
            own_file && mode == Some(ViewMode::Preview),
            C::EditTopBlock,
            "Edit Top Block",
            "F2",
            "paragraph absatz bearbeiten",
        );
        let unsaved = tab.is_some_and(|tab| tab.has_unsaved_edits());
        add(unsaved, C::Save, "Save", "Ctrl+S", "write speichern");
        add(
            tab.is_some_and(|tab| tab.changes_to_review() > 0) || reviewing,
            C::Review,
            either(reviewing, "Close Review", "Review Changes"),
            "F8",
            "diff ai änderungen prüfen",
        );
        add(changes, C::NextChange, "Next Change", "F7", "diff änderung");
        add(
            changes,
            C::PreviousChange,
            "Previous Change",
            "Shift+F7",
            "diff änderung",
        );
        add(
            document,
            C::AddComment,
            "Add Comment",
            "Ctrl+M",
            "note ai kommentar",
        );
        add(
            document,
            C::Comments,
            either(self.comments.open, "Close Comments", "Show Comments"),
            "Ctrl+Shift+M",
            "notes ai kommentare",
        );
        let memory = self.show_explorer && !self.explorer_covered() && self.ai_memory.open;
        add(
            folder,
            C::AiMemory,
            either(memory, "Hide AI Memory", "Show AI Memory"),
            "",
            "claude instructions context gedächtnis",
        );
        add(
            headings,
            C::NextHeading,
            "Next Heading",
            "Ctrl+↓",
            "section",
        );
        add(
            headings,
            C::PreviousHeading,
            "Previous Heading",
            "Ctrl+↑",
            "section",
        );
        add(
            headings,
            C::Fold(false),
            "Fold All Sections",
            "",
            "collapse einklappen",
        );
        add(
            headings,
            C::Fold(true),
            "Unfold All Sections",
            "",
            "expand ausklappen",
        );
        let can_back = tab.is_some_and(|tab| tab.can_go_back());
        let can_forward = tab.is_some_and(|tab| tab.can_go_forward());
        add(can_back, C::Back, "Back", "Alt+←", "history zurück");
        add(can_forward, C::Forward, "Forward", "Alt+→", "history vor");
        add(
            own_file && preview,
            C::AddBookmark,
            "Add Bookmark",
            "Ctrl+B",
            "remember lesezeichen",
        );
        add(
            export,
            C::ExportPdf,
            "Export as PDF...",
            "",
            "save exportieren",
        );
        add(
            export,
            C::ExportHtml,
            "Export as HTML...",
            "",
            "web page save exportieren",
        );
        add(
            export,
            C::Print,
            "Print...",
            "Ctrl+Shift+P",
            "paper drucken",
        );
        let file = self.active_file().is_some();
        add(
            file,
            C::OpenInEditor,
            "Open in Editor",
            "Ctrl+Shift+Enter",
            "external program",
        );
        add(
            file,
            C::RevealInFolder,
            "Reveal in Folder",
            "",
            "file manager show ordner zeigen",
        );
        add(
            file,
            C::CopyPath,
            "Copy Path",
            "",
            "clipboard pfad kopieren",
        );
        add(
            true,
            C::Explorer,
            either(
                self.show_explorer && !self.explorer_covered(),
                "Hide Explorer",
                "Show Explorer",
            ),
            "Ctrl+Shift+E",
            "files sidebar tree dateien seitenleiste",
        );
        add(
            true,
            C::Outline,
            either(
                self.show_outline && !self.outline_covered(),
                "Hide Outline",
                "Show Outline",
            ),
            "Ctrl+Shift+O",
            "headings contents sidebar gliederung seitenleiste",
        );
        add(
            true,
            C::Reading,
            either(self.reading, "Leave Reading Mode", "Reading Mode"),
            "F9",
            "focus zen fullscreen lesemodus",
        );
        let theme = "theme mode appearance design";
        add(
            true,
            C::Dark(Some(true)),
            "Dark Mode",
            "Ctrl+D",
            "theme mode night dunkel",
        );
        add(
            true,
            C::Dark(Some(false)),
            "Light Mode",
            "Ctrl+D",
            "theme mode day hell",
        );
        add(
            true,
            C::Dark(None),
            "Light or Dark like the System",
            "",
            "theme mode auto",
        );
        add(true, C::Look(Look::Slate), "Theme: Slate", "", theme);
        add(true, C::Look(Look::Paper), "Theme: Paper", "", theme);
        add(true, C::Look(Look::Forest), "Theme: Forest", "", theme);
        add(true, C::Look(Look::Folio), "Theme: Folio", "", theme);
        let page = "page frame sheet box border ground rahmen seite";
        add(true, C::Framed(false), "Page: Open", "", page);
        add(true, C::Framed(true), "Page: Framed", "", page);
        add(
            true,
            C::SideNotes,
            either(
                self.side_notes,
                "Footnotes at the End Only",
                "Footnotes beside the Text",
            ),
            "",
            "notes sources margin sidenotes fußnoten quellen",
        );
        let width = "column text line breite";
        add(
            true,
            C::Width(PageWidth::Normal),
            "Page Width: Normal",
            "Ctrl+Shift+W",
            width,
        );
        add(
            true,
            C::Width(PageWidth::Wide),
            "Page Width: Wide",
            "Ctrl+Shift+W",
            width,
        );
        add(
            true,
            C::Width(PageWidth::Full),
            "Page Width: Full",
            "Ctrl+Shift+W",
            width,
        );
        add(true, C::ZoomIn, "Zoom In", "Ctrl++", "larger bigger größer");
        add(true, C::ZoomOut, "Zoom Out", "Ctrl+-", "smaller kleiner");
        add(
            true,
            C::ResetZoom,
            "Reset Zoom",
            "Ctrl+0",
            "100 normal size",
        );
        add(
            true,
            C::LineNumbers,
            either(
                self.code_line_numbers,
                "Hide Line Numbers in Code",
                "Show Line Numbers in Code",
            ),
            "",
            "zeilennummern",
        );
        add(
            true,
            C::TabBar,
            either(self.show_tab_bar, "Hide Tab Bar", "Show Tab Bar"),
            "",
            "tabs",
        );
        add(
            true,
            C::ClickToEdit,
            either(
                self.click_to_edit,
                "Turn Off Click to Edit",
                "Turn On Click to Edit",
            ),
            "",
            "bearbeiten",
        );
        add(
            true,
            C::WatchFiles,
            either(self.watcher.is_some(), "Stop Watching Files", "Watch Files"),
            "F5",
            "live reload aktualisieren",
        );
        use settings::Page;
        add(
            true,
            C::Settings(Page::Appearance),
            "Settings: Appearance",
            "Ctrl+,",
            "options preferences theme dark light mode colors farben einstellungen",
        );
        add(
            true,
            C::Settings(Page::Text),
            "Settings: Text",
            "",
            "options preferences font size formulas schrift einstellungen",
        );
        add(
            true,
            C::Settings(Page::Code),
            "Settings: Code",
            "",
            "options preferences syntax colors einstellungen",
        );
        add(
            true,
            C::Settings(Page::General),
            "Settings: General",
            "",
            "options preferences web pictures images window einstellungen",
        );
        let tabs = self.tabs.len() > 1;
        add(tabs, C::NextTab, "Next Tab", "Ctrl+Tab", "switch");
        add(
            tabs,
            C::PreviousTab,
            "Previous Tab",
            "Ctrl+Shift+Tab",
            "switch",
        );
        add(document, C::CloseTab, "Close Tab", "Ctrl+W", "schließen");
        add(tabs, C::CloseOtherTabs, "Close Other Tabs", "", "schließen");
        add(true, C::Quit, "Quit", "Ctrl+Q", "exit close beenden");

        let mode = (!self.follow_system_theme).then_some(self.dark_mode);
        for row in &mut rows {
            let now = match row.command {
                C::Dark(dark) => dark == mode,
                C::Look(look) => look == self.look,
                C::Framed(framed) => framed == self.framed_page,
                C::Width(width) => width == self.page_width,
                _ => false,
            };
            if now {
                row.detail = "in use";
            }
            // These keys go to the other mode, and to the next width.
            let reached = match row.command {
                C::Dark(dark) => dark == Some(!self.dark_mode),
                C::Width(width) => width == self.page_width.next(),
                _ => true,
            };
            if !reached {
                row.keys = "";
            }
        }
        if let Some(last) = self.last_command {
            if let Some(at) = rows.iter().position(|row| row.command == last) {
                rows[..=at].rotate_right(1);
            }
        }
        rows
    }

    pub(crate) fn run_command(&mut self, command: Command, ctx: &egui::Context) {
        use Command as C;
        self.last_command = Some(command);
        match command {
            C::NewTab => self.open_new_tab_palette(),
            C::OpenFiles => self.open_file_dialog(),
            C::GoToFile => self.open_quick_open(),
            C::GoToHeading => self.open_palette_with("#"),
            C::OpenUrl => self.open_url_dialog.show(),
            C::OpenFolder => self.open_folder_dialog(),
            C::CloseFolder => self.close_folder(),
            C::CloseTab => self.close_active_tab(),
            C::CloseOtherTabs => {
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    self.request_unsaved_action(AfterPrompt::CloseOthers(tab.id));
                }
            }
            C::NextTab => self.next_tab(),
            C::PreviousTab => self.prev_tab(),
            C::Save => {
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    self.save_tab_edits(tab.id, ctx);
                }
            }
            C::OpenInEditor => {
                if let Some(path) = self.active_file() {
                    self.open_in_editor(path, ctx);
                }
            }
            C::RevealInFolder => {
                if let Some(path) = self.active_file() {
                    self.reveal_in_folder(path, ctx);
                }
            }
            C::CopyPath => {
                if let Some(path) = self.active_file() {
                    ctx.copy_text(path.display().to_string());
                }
            }
            C::ExportHtml => self.export_active_tab_html(),
            C::ExportPdf => self.export_active_tab_pdf(),
            C::Print => self.print_active_tab(),
            C::Find => {
                self.search.is_open = true;
                self.search.focus_requested = true;
            }
            C::SearchInFolder => self.open_folder_search(),
            C::WatchFiles => self.toggle_watching(),
            C::Quit => self.request_quit(),
            C::Back => self.navigate_active_history(true),
            C::Forward => self.navigate_active_history(false),
            C::Review => self.toggle_review(ctx),
            C::NextChange => self.jump_to_change(true, ctx),
            C::PreviousChange => self.jump_to_change(false, ctx),
            C::NextHeading => self.jump_to_adjacent_header(true, ctx),
            C::PreviousHeading => self.jump_to_adjacent_header(false, ctx),
            C::Fold(open) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.fold_all(open);
                }
            }
            C::AiMemory => self.toggle_ai_memory(),
            C::AddComment => self.add_comment(ctx),
            C::Comments => self.toggle_comments(ctx),
            C::AddBookmark => self.add_bookmark(),
            C::Mode(mode) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if tab.view_mode != mode {
                        tab.set_view_mode(toggled_view_mode(tab.view_mode, mode));
                    }
                }
            }
            C::EditTopBlock => self.edit_top_block(),
            C::Dark(dark) => {
                self.follow_system_theme = dark.is_none();
                self.dark_mode = dark.unwrap_or(self.dark_mode);
            }
            C::Look(look) => self.look = look,
            C::Framed(framed) => self.framed_page = framed,
            C::SideNotes => self.side_notes = !self.side_notes,
            C::Explorer => self.toggle_explorer(),
            C::Outline => self.toggle_outline(),
            C::Reading => self.toggle_reading(ctx),
            C::Width(width) => self.page_width = width,
            C::ZoomIn => self.set_zoom(zoomed(self.zoom_level, ZOOM_STEP)),
            C::ZoomOut => self.set_zoom(zoomed(self.zoom_level, 1.0 / ZOOM_STEP)),
            C::ResetZoom => self.set_zoom(1.0),
            C::TabBar => self.show_tab_bar = !self.show_tab_bar,
            C::LineNumbers => self.code_line_numbers = !self.code_line_numbers,
            C::ClickToEdit => self.click_to_edit = !self.click_to_edit,
            C::Settings(page) => {
                self.settings_page = page;
                self.settings_open = true;
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(command: Command, label: &'static str, words: &'static str) -> CommandRow {
        CommandRow {
            command,
            label,
            keys: "",
            words,
            detail: "",
        }
    }

    #[test]
    fn commands_are_found_by_name_then_other_words_then_loose_letters() {
        let rows = [
            row(Command::ExportHtml, "Export as HTML", "web page"),
            row(Command::ExportPdf, "Export as PDF", "save"),
            row(Command::Dark(Some(true)), "Dark", "theme night dunkel"),
            row(Command::Print, "Print", "paper"),
            row(Command::Save, "Save", "write"),
        ];
        let found = |query: &str| -> Vec<&str> {
            let ranked = rank_commands(query, &rows);
            ranked.into_iter().map(|index| rows[index].label).collect()
        };
        assert_eq!(found("").len(), rows.len());
        assert_eq!(found("pdf"), ["Export as PDF"]);
        assert_eq!(found("exp pd"), ["Export as PDF"]);
        assert_eq!(found("dunkel"), ["Dark"]);
        // The name before another word for something else.
        assert_eq!(found("save"), ["Save", "Export as PDF"]);
        // Letters left out only when nothing begins with them.
        assert_eq!(found("prnt"), ["Print"]);
        assert!(found("qqq").is_empty());
        assert_eq!(command_query(" > pdf"), Some(" pdf"));
        assert_eq!(command_query("a > b"), None);
    }
}
