//! The files an AI agent reads before it works in the open folder (devlog
//! 246): instructions for the project and for all projects, and what Claude
//! Code wrote down for itself. They lie in hidden and faraway folders the
//! Explorer does not list; the section under its tree gathers them. A click
//! opens one like any other document.

use std::{
    collections::HashSet,
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use crate::{
    backlinks::header_text,
    egui,
    icons::{self, Icon, SideRow},
    menu_rows,
};

/// How often the list looks for new files while it is open.
const RESCAN: Duration = Duration::from_secs(5);
/// How far imports of imports are followed (Claude Code's own limit).
const IMPORT_DEPTH: usize = 4;
/// Files taken from one folder of rules or notes, and its deepest level.
const FOLDER_FILES: usize = 300;
const FOLDER_DEPTH: usize = 5;
/// What Claude Code reads of its notes' index at the start.
const INDEX_LINES: usize = 200;
const INDEX_BYTES: usize = 25 * 1024;
/// The largest file looked into for its length and imports.
const MOST_BYTES: u64 = 1024 * 1024;

const CLAUDE: &str = "Read by Claude Code";
const AGENTS: &str =
    "Read by Codex, GitHub Copilot and others, and by Claude Code where there is no CLAUDE.md";
const GEMINI: &str = "Read by Gemini CLI";
const COPILOT: &str = "Read by GitHub Copilot";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Project,
    Everywhere,
    Learned,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Project => "This project",
            Self::Everywhere => "All projects",
            Self::Learned => "Learned by Claude",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct MemoryFile {
    path: PathBuf,
    group: Group,
    /// The file's name, and its folder where the name alone is not enough.
    label: String,
    /// Which program reads it.
    reader: String,
    /// Levels of imports down from a file the program finds itself.
    depth: usize,
    /// Something is wrong with it, in a few words.
    warning: Option<String>,
}

/// The folders of the user's AI programs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Homes {
    pub(crate) home: Option<PathBuf>,
    pub(crate) claude: Option<PathBuf>,
    pub(crate) codex: Option<PathBuf>,
}

impl Homes {
    /// Tests must not list the files of whoever runs them.
    fn of_user() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        let set = |name: &str| {
            let value = std::env::var_os(name).filter(|value| !value.is_empty())?;
            Some(PathBuf::from(value))
        };
        let home = std::env::home_dir().filter(|home| !home.as_os_str().is_empty());
        let under = |name: &str| home.as_ref().map(|home| home.join(name));
        Self {
            claude: set("CLAUDE_CONFIG_DIR").or_else(|| under(".claude")),
            codex: set("CODEX_HOME").or_else(|| under(".codex")),
            home,
        }
    }
}

/// The Git repository around `folder`: its working folder, and the folder its
/// worktrees share.
fn repository(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let top = folder.ancestors().find(|dir| dir.join(".git").exists())?;
    let own = || (top.to_owned(), top.to_owned());
    let Ok(link) = fs::read_to_string(top.join(".git")) else {
        return Some(own());
    };
    let shared = || {
        let git = top.join(link.trim().strip_prefix("gitdir:")?.trim());
        let common = fs::read_to_string(git.join("commondir")).ok()?;
        let common = git.join(common.trim()).canonicalize().ok()?;
        Some(common.parent()?.to_owned())
    };
    Some(shared().map_or_else(own, |shared| (top.to_owned(), shared)))
}

/// The name of `folder`'s folder under Claude Code's `projects`.
fn project_name(folder: &Path) -> String {
    let folder = folder.to_string_lossy();
    // How Windows begins a canonical path; Claude Code names `C:\Users\…`.
    let folder = folder.strip_prefix(r"\\?\").unwrap_or(&folder);
    let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    folder.chars().map(plain).collect()
}

fn has_ending(path: &Path, ending: &str) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy());
    name.is_some_and(|name| name.to_lowercase().ends_with(ending))
}

/// The files under `folder` whose name ends with `ending`, by path.
fn files_under(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(folder.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < FOLDER_DEPTH {
                    folders.push((path, depth + 1));
                }
            } else if has_ending(&path, ending) && found.len() < FOLDER_FILES {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The files `text` imports with `@path`, outside code: `@docs/plan.md`.
fn imports(text: &str) -> Vec<String> {
    use pulldown_cmark::{Event, Tag};
    let code: Vec<Range<usize>> = pulldown_cmark::Parser::new(text)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, range)| range)
        .collect();
    let mut found = Vec::new();
    for (at, _) in text.match_indices('@') {
        let begins = text[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !begins || code.iter().any(|range| range.contains(&at)) {
            continue;
        }
        let mut path = String::new();
        let mut rest = text[at + 1..].chars().peekable();
        while let Some(c) = rest.next() {
            match c {
                '\\' if rest.peek() == Some(&' ') => path.extend(rest.next()),
                c if c.is_whitespace() => break,
                c => path.push(c),
            }
        }
        if !path.is_empty() {
            found.push(path);
        }
    }
    found
}

/// Collects the files, each once.
struct Scan<'a> {
    homes: &'a Homes,
    root: &'a Path,
    seen: HashSet<PathBuf>,
    files: Vec<MemoryFile>,
}

impl Scan<'_> {
    fn add(&mut self, path: PathBuf, group: Group, reader: &str) {
        self.add_at(path, group, reader, 0);
    }

    fn add_at(&mut self, path: PathBuf, group: Group, reader: &str, depth: usize) {
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !meta.is_file() || !self.seen.insert(real) {
            return;
        }
        let text = if meta.len() <= MOST_BYTES {
            fs::read_to_string(&path).unwrap_or_default()
        } else {
            String::new()
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let index = group == Group::Learned && name == "MEMORY.md";
        let warning = if text.trim().is_empty() && meta.len() <= MOST_BYTES {
            Some("Empty: tells the AI nothing".to_owned())
        } else if index && text.lines().count() > INDEX_LINES {
            Some(format!(
                "Too long: only the first {INDEX_LINES} lines are read"
            ))
        } else if index && text.len() > INDEX_BYTES {
            Some("Too long: only the first 25 KB are read".to_owned())
        } else {
            None
        };
        let label = name.into_owned();
        self.files.push(MemoryFile {
            path: path.clone(),
            group,
            label,
            reader: reader.to_owned(),
            depth,
            warning,
        });
        if !matches!(reader, CLAUDE | GEMINI) || depth >= IMPORT_DEPTH || group == Group::Learned {
            return;
        }
        for import in imports(&text) {
            let target = match (import.strip_prefix("~/"), &self.homes.home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => path.parent().unwrap_or(self.root).join(&import),
            };
            // `@name` in prose is no import.
            if crate::FileExplorer::is_markdown_file(&target) {
                self.add_at(target, group, reader, depth + 1);
            }
        }
    }
}

/// Add the folder to names that a group has more than once, but not to the
/// file in `root` itself.
fn tell_apart(files: &mut [MemoryFile], root: &Path) {
    let names: Vec<_> = files
        .iter()
        .map(|file| (file.group, file.label.clone()))
        .collect();
    for (at, file) in files.iter_mut().enumerate() {
        let twice = names.iter().filter(|name| **name == names[at]).count() > 1;
        let folder = file.path.parent().filter(|folder| *folder != root);
        if let (true, Some(folder)) = (twice, folder.and_then(Path::file_name)) {
            file.label = format!("{} — {}", file.label, folder.to_string_lossy());
        }
    }
}

/// Every file AI programs read for work in `root`, the nearest first.
fn find_files(root: &Path, homes: &Homes) -> Vec<MemoryFile> {
    let repository = repository(root);
    let top = repository.as_ref().map_or(root, |(top, _)| top.as_path());
    let mut scan = Scan {
        homes,
        root,
        seen: HashSet::new(),
        files: Vec::new(),
    };
    // First, so a project folder above it does not claim the user's file.
    if let Some(claude) = &homes.claude {
        scan.add(claude.join("CLAUDE.md"), Group::Everywhere, CLAUDE);
        for rule in files_under(&claude.join("rules"), ".md") {
            scan.add(rule, Group::Everywhere, CLAUDE);
        }
    }
    if let Some(codex) = &homes.codex {
        for name in ["AGENTS.override.md", "AGENTS.md"] {
            scan.add(codex.join(name), Group::Everywhere, "Read by Codex");
        }
    }
    if let Some(home) = &homes.home {
        scan.add(home.join(".gemini/GEMINI.md"), Group::Everywhere, GEMINI);
    }
    for folder in root.ancestors().filter(|folder| folder.parent().is_some()) {
        for name in ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"] {
            scan.add(folder.join(name), Group::Project, CLAUDE);
        }
        // The other programs stop at the repository.
        if !folder.starts_with(top) {
            continue;
        }
        for rule in files_under(&folder.join(".claude/rules"), ".md") {
            scan.add(rule, Group::Project, CLAUDE);
        }
        for name in ["AGENTS.override.md", "AGENTS.md"] {
            scan.add(folder.join(name), Group::Project, AGENTS);
        }
        scan.add(folder.join("GEMINI.md"), Group::Project, GEMINI);
        scan.add(
            folder.join(".github/copilot-instructions.md"),
            Group::Project,
            COPILOT,
        );
        for file in files_under(&folder.join(".github/instructions"), ".instructions.md") {
            scan.add(file, Group::Project, COPILOT);
        }
    }
    if let Some(claude) = &homes.claude {
        let folders = repository
            .iter()
            .flat_map(|(top, shared)| [shared.as_path(), top.as_path()])
            .chain([root]);
        let notes = folders
            .map(|folder| claude.join("projects").join(project_name(folder)))
            .map(|project| files_under(&project.join("memory"), ".md"))
            .find(|notes| !notes.is_empty());
        let mut notes = notes.unwrap_or_default();
        // The index first: Claude finds the others through it.
        notes.sort_by_key(|note| !has_ending(note, "memory.md"));
        for note in notes {
            scan.add(note, Group::Learned, "Written and read by Claude Code");
        }
    }
    let mut files = scan.files;
    tell_apart(&mut files, root);
    files.sort_by_key(|file| match file.group {
        Group::Project => 0,
        Group::Everywhere => 1,
        Group::Learned => 2,
    });
    files
}

pub(crate) struct AiMemory {
    /// The section is unfolded.
    pub(crate) open: bool,
    pub(crate) homes: Homes,
    /// The group whose files are listed: one at a time, so the names of all
    /// groups stay in sight.
    group: Option<Group>,
    files: Vec<MemoryFile>,
    /// The folder and the Explorer's version `files` were looked for with.
    key: Option<(PathBuf, u64)>,
    scan: Option<Receiver<Vec<MemoryFile>>>,
    scanned_at: Option<Instant>,
    height: f32,
}

impl AiMemory {
    pub(crate) fn new(open: bool) -> Self {
        Self {
            open,
            homes: Homes::of_user(),
            group: Some(Group::Project),
            files: Vec::new(),
            key: None,
            scan: None,
            scanned_at: None,
            height: 0.0,
        }
    }

    /// Look for the files on a thread, when the folder changed or, while the
    /// list is open, from time to time.
    pub(crate) fn refresh(&mut self, ctx: &egui::Context, root: &Path, tree_version: u64) {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(files) => {
                    self.files = files;
                    self.scan = None;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.scan = None,
            }
        }
        let same_root = self.key.as_ref().is_some_and(|(known, _)| known == root);
        if !same_root {
            self.files.clear();
        }
        let same = same_root && self.key.as_ref().is_some_and(|(_, at)| *at == tree_version);
        let old = self.scanned_at.is_none_or(|at| at.elapsed() >= RESCAN);
        if same && !(self.open && old) {
            return;
        }
        self.key = Some((root.to_owned(), tree_version));
        self.scanned_at = Some(Instant::now());
        let (sender, receiver) = std::sync::mpsc::channel();
        let (root, homes, ctx) = (root.to_owned(), self.homes.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("ai-memory".to_owned())
            .spawn(move || {
                let _ = sender.send(find_files(&root, &homes));
                ctx.request_repaint();
            });
        self.scan = spawned.is_ok().then_some(receiver);
    }

    /// Nothing to show for a folder without such files, unless asked for.
    pub(crate) fn visible(&self) -> bool {
        self.open || !self.files.is_empty()
    }

    pub(crate) fn panel_height(&self) -> f32 {
        self.height
    }

    /// The section, its list at most `most` high. Returns the file clicked.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        most: f32,
        active: Option<&Path>,
        row_height: f32,
    ) -> Option<PathBuf> {
        let shown = ui.vertical(|ui| self.show_section(ui, most, active, row_height));
        let height = shown.response.rect.height();
        if (height - self.height).abs() > 0.5 {
            self.height = height;
            ui.ctx().request_repaint();
        }
        shown.inner
    }

    fn show_section(
        &mut self,
        ui: &mut egui::Ui,
        most: f32,
        active: Option<&Path>,
        row_height: f32,
    ) -> Option<PathBuf> {
        let problems = self.files.iter().filter(|file| file.warning.is_some());
        let title = match (self.files.len(), problems.count()) {
            (count, problems) if problems > 0 && !self.open => {
                format!("AI Memory ({count}, {problems} to check)")
            }
            (count, _) => format!("AI Memory ({count})"),
        };
        let mut clicked = None;
        let section = egui::CollapsingHeader::new(header_text(ui, title))
            .id_salt("ai_memory")
            .icon(icons::disclosure)
            .open(Some(self.open))
            .show_unindented(ui, |ui| {
                if self.files.is_empty() {
                    let text = if self.scan.is_some() {
                        "Searching…"
                    } else {
                        "No instructions for an AI, such as CLAUDE.md or AGENTS.md, for this folder"
                    };
                    let text = egui::RichText::new(text).text_style(egui::TextStyle::Button);
                    ui.add(egui::Label::new(text.weak()).wrap());
                    return;
                }
                clicked = show_groups(ui, &self.files, &mut self.group, most, active, row_height);
            });
        if section.header_response.clicked() {
            self.open = !self.open;
            ui.ctx().request_repaint();
        }
        section
            .header_response
            .on_hover_text("What an AI reads before it works in this folder");
        clicked
    }
}

fn show_groups(
    ui: &mut egui::Ui,
    files: &[MemoryFile],
    open: &mut Option<Group>,
    most: f32,
    active: Option<&Path>,
    row_height: f32,
) -> Option<PathBuf> {
    let mut clicked = None;
    let mut toggled = None;
    let groups = [Group::Project, Group::Everywhere, Group::Learned].map(|group| {
        let files: Vec<_> = files.iter().filter(|file| file.group == group).collect();
        (group, files)
    });
    let count = groups.iter().filter(|(_, files)| !files.is_empty()).count();
    // The headings' share, then whole rows.
    let step = row_height + 1.0;
    let most = most - count as f32 * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y);
    let most = (most / step).floor().max(2.0) * step;
    for (group, files) in groups {
        if files.is_empty() {
            continue;
        }
        let is_open = *open == Some(group);
        ui.horizontal_top(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                let mut title = format!("{} ({})", group.title(), files.len());
                // In front, where a narrow Explorer does not cut it off.
                if !is_open && files.iter().any(|file| file.warning.is_some()) {
                    title.insert_str(0, "⚠ ");
                }
                let section = egui::CollapsingHeader::new(header_text(ui, title))
                    .id_salt(group.title())
                    .icon(icons::disclosure)
                    .open(Some(is_open))
                    .show_unindented(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(group.title())
                            .max_height(most)
                            .min_scrolled_height(most)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                for file in files {
                                    if show_file(ui, file, active, row_height) {
                                        clicked = Some(file.path.clone());
                                    }
                                }
                            });
                    });
                if section.header_response.clicked() {
                    toggled = Some((!is_open).then_some(group));
                }
            });
        });
    }
    if let Some(group) = toggled {
        *open = group;
        ui.ctx().request_repaint();
    }
    clicked
}

/// Returns whether the file was clicked.
fn show_file(ui: &mut egui::Ui, file: &MemoryFile, active: Option<&Path>, row_height: f32) -> bool {
    let row = SideRow {
        text: &file.label,
        indent: 12.0 + file.depth as f32 * 12.0,
        height: row_height,
        selected: active == Some(file.path.as_path()),
        chevron: None,
        icon: Some(Icon::File),
        dot: None,
        names_itself: false,
    }
    .show(ui)
    .row;
    let clicked = row.clicked();
    row.context_menu(|ui| {
        menu_rows(ui);
        if ui.button("Copy Path").clicked() {
            ui.ctx().copy_text(file.path.display().to_string());
            ui.close();
        }
    });
    row.on_hover_ui(|ui| {
        ui.label(file.path.display().to_string());
        ui.weak(&file.reader);
    });
    if let Some(warning) = &file.warning {
        ui.horizontal(|ui| {
            ui.add_space(38.0 + file.depth as f32 * 12.0);
            let text = egui::RichText::new(warning).small();
            ui.add(egui::Label::new(text.color(ui.visuals().warn_fg_color)).wrap());
        });
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir()
                .join(format!("md-viewer-memory-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder.canonicalize().unwrap())
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn homes(&self) -> Homes {
            Homes {
                home: Some(self.0.clone()),
                claude: Some(self.0.join(".claude")),
                codex: Some(self.0.join(".codex")),
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn labels(files: &[MemoryFile], group: Group) -> Vec<(&str, usize)> {
        let files = files.iter().filter(|file| file.group == group);
        files
            .map(|file| (file.label.as_str(), file.depth))
            .collect()
    }

    #[test]
    fn imports_are_paths_after_an_at_sign_outside_code() {
        let text = "See @docs/a.md and mail@b.md.\n@~/c.md @My\\ Notes/d.md\n\n\
                    `@e.md`\n\n```\n@f.md\n```\n";
        assert_eq!(imports(text), ["docs/a.md", "~/c.md", "My Notes/d.md"]);
    }

    #[test]
    fn a_windows_folder_has_the_name_claude_gives_it() {
        for folder in [r"C:\work\my_app", r"\\?\C:\work\my_app"] {
            assert_eq!(project_name(Path::new(folder)), "C--work-my-app");
        }
    }

    #[test]
    fn every_file_is_listed_once_in_its_group() {
        let home = Folder::new("groups");
        home.write(".claude/CLAUDE.md", "Be brief.");
        home.write(".claude/rules/style.md", "Style.");
        home.write(".codex/AGENTS.md", "Codex.");
        home.write("CLAUDE.md", "All my work.");
        home.write("AGENTS.md", "Outside the repository.");
        home.write("work/shop/.git/HEAD", "ref: x");
        home.write(
            "work/shop/CLAUDE.md",
            "@docs/plan.md @someone\n@AGENTS.md\n",
        );
        home.write("work/shop/AGENTS.md", "Agents.");
        home.write("work/shop/docs/plan.md", "@../CLAUDE.md @deep.md");
        home.write("work/shop/docs/deep.md", "Deep.");
        home.write("work/shop/.claude/rules/ui/buttons.md", "Buttons.");
        home.write("work/shop/.github/copilot-instructions.md", " \n");
        let files = find_files(&home.0.join("work/shop"), &home.homes());
        let own = home.0.file_name().unwrap().to_string_lossy();
        assert_eq!(
            labels(&files, Group::Project),
            [
                ("CLAUDE.md", 0),
                ("plan.md", 1),
                ("deep.md", 2),
                ("AGENTS.md", 1),
                ("buttons.md", 0),
                ("copilot-instructions.md", 0),
                (format!("CLAUDE.md — {own}").as_str(), 0),
            ]
        );
        assert_eq!(
            labels(&files, Group::Everywhere),
            [("CLAUDE.md", 0), ("style.md", 0), ("AGENTS.md", 0),]
        );
        let empty: Vec<_> = files.iter().filter(|file| file.warning.is_some()).collect();
        assert_eq!(empty.len(), 1);
        assert_eq!(
            empty[0].warning.as_deref(),
            Some("Empty: tells the AI nothing")
        );
    }

    #[test]
    fn a_worktree_shows_what_claude_learned_in_its_repository() {
        let home = Folder::new("worktree");
        home.write("my_app/.bare/worktrees/new/commondir", "../..\n");
        home.write(
            "my_app/new/.git",
            &format!(
                "gitdir: {}\n",
                home.0.join("my_app/.bare/worktrees/new").display()
            ),
        );
        let name = project_name(&home.0.join("my_app"));
        assert!(name.ends_with("-my-app"), "{name}");
        home.write(&format!(".claude/projects/{name}/memory/a.md"), "A.");
        home.write(
            &format!(".claude/projects/{name}/memory/MEMORY.md"),
            &"- a line\n".repeat(INDEX_LINES + 1),
        );
        let root = home.0.join("my_app/new");
        let files = find_files(&root, &home.homes());
        assert_eq!(
            labels(&files, Group::Learned),
            [("MEMORY.md", 0), ("a.md", 0)]
        );
        assert!(files[0].warning.is_some() && files[1].warning.is_none());
    }
}
