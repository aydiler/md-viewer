// SPDX-License-Identifier: GPL-3.0-or-later
//! The states the window is checked in.

use super::{key, keyboard_walk, picture::Painter, Kind, Problem, Window};
use crate::{
    egui::{self, vec2, Key, Modifiers, Pos2, Rect, Vec2},
    theme::Look,
    AfterPrompt, MarkdownApp, RemoteImages, StartupTarget, Tab, ViewMode,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

const WIDE: Vec2 = vec2(1440.0, 900.0);
/// A full-HD laptop at 150 %.
const LAPTOP: Vec2 = vec2(1280.0, 650.0);
const NARROW: Vec2 = vec2(760.0, 560.0);
const SMALLEST: Vec2 = vec2(420.0, 420.0);

const LONG: &str = "a_very_long_name_in_one_piece_that_nobody_would_want_to_type_twice_2026_12";

fn notes() -> String {
    format!(
        "# Spring launch\n\nWe open the **new shop** on Monday. The [checklist](list.md) has \
everything that is *still open*, ~~not this~~, and `make deploy` puts the site live.[^1]\n\n\
![A red square](dot.png)\n\n## What is left\n\n- [ ] Photos for the front page\n- [x] Prices\n- Ask Ana\n  - and its size\n\n\
1. First\n2. Second\n\n> Keep the old shop running for one more week.\n\n> [!WARNING]\n> Not on a \
Friday.\n\n| Item | Owner |\n| --- | --- |\n| Banner | Ana |\n| {LONG} | Ben |\n\n```rust\n// opens \
the shop\nfn main() {{\n    println!(\"open\"); // {LONG}{LONG}{LONG}\n}}\n```\n\n---\n\n## \
{LONG}\n\nA name in one piece: {LONG}{LONG}, and [{LONG}{LONG}](x.md).\n\n### שלום עולם\n\nזה טקסט \
**מודגש** עם `code` ועוד מילים.\n\nInline $a^2 + b^2 = c^2$ here.\n\n> [!NOTE]\n> a\n\n> [!TIP]\n> b\n\n\
> [!IMPORTANT]\n> c\n\n> [!CAUTION]\n> d\n\n[^1]: The note at the end.\n"
    )
}

const WIDE_BLOCKS: &str = "# A week in the hills above the lake\n\nWe walked for six days with \
light bags and slept in five huts, and the weather held until the last evening.\n\n\
| Day | From | To | Hours | Where we slept | What we would do differently |\n\
|---|---|---|---|---|---|\n\
| 1 | Valley station | Lower hut | 4 | Lower hut, room of six | Start an hour earlier, the path \
lies in the sun |\n\
| 2 | Lower hut | Saddle | 6 | Saddle hut, dormitory | Take more water |\n\n\
![The ridge](wide.png)\n\nA plain paragraph below.\n\n\
```mermaid\nflowchart LR\n  A[Look at the forecast] --> B{Rain before noon?} --> C[Stay in the \
hut] --> D[Ask the keeper]\n```\n\nThe end.\n";

/// The app in a window of its own, with a folder of notes.
struct Bench {
    ctx: egui::Context,
    app: MarkdownApp,
    size: Vec2,
    root: PathBuf,
    painter: Painter,
    draws: bool,
    picture: Option<image::RgbaImage>,
}

impl Bench {
    fn new(name: &str, draws: bool) -> Self {
        // Pictures of two runs are compared, so nothing in them may differ;
        // the script keeps other runs away meanwhile.
        let run = if draws { 0 } else { std::process::id() };
        let root = std::env::temp_dir().join(format!("md-viewer-ui-{run}-{name}"));
        let _ = fs::remove_dir_all(&root);
        // The top bar shows the path's end: the same in every run.
        let folder = root.join("documents/spring-launch/notes");
        fs::create_dir_all(folder.join("archive")).unwrap();
        fs::write(folder.join("plan.md"), notes()).unwrap();
        image::RgbaImage::from_pixel(24, 24, image::Rgba([200, 60, 60, 255]))
            .save(folder.join("dot.png"))
            .unwrap();
        fs::write(folder.join("list.md"), "# Checklist\n\nSee [[plan]].\n").unwrap();
        fs::write(folder.join(format!("{LONG}.md")), "# Long\n\nopen\n").unwrap();
        fs::write(
            folder.join("archive/old.md"),
            "# Old\n\nAfter the spring launch, open. Spring launch!\n",
        )
        .unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let target = StartupTarget::File(folder.join("plan.md"));
        let mut app = MarkdownApp::new(&cc, target, false);
        app.follow_system_theme = false;
        app.look = Look::default();
        app.dark_mode = true;
        app.show_outline = true;
        app.show_explorer = true;
        app.open_in_new_tab(folder.join(format!("{LONG}.md")));
        app.active_tab = 0;
        let mut bench = Self {
            ctx,
            app,
            size: LAPTOP,
            root,
            painter: Painter::default(),
            draws,
            picture: None,
        };
        bench.settle();
        bench
    }

    fn frame_drawn(&mut self, events: Vec<egui::Event>, draw: bool) -> Window {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            // As a graphics card has it; a wide diagram needs it.
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let mut frame = eframe::Frame::_new_kittest();
        let (ctx, app) = (&self.ctx, &mut self.app);
        eframe::App::raw_input_hook(app, ctx, &mut input);
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        if self.draws {
            self.painter.update(&out.textures_delta);
        }
        if draw && self.draws {
            self.picture = Some(self.painter.draw(&self.ctx, &out));
        }
        let mut window = Window::read(&self.ctx, &out);
        out.textures_delta.clear();
        // Code and wide tables scroll sideways, and so does the tab bar.
        window.scrolls = vec![self.app.document_rect];
        window
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Window {
        self.frame_drawn(events, false)
    }

    /// Past animations and the threads that list the folder.
    fn settle(&mut self) -> Window {
        for _ in 0..25 {
            self.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        self.frame(vec![])
    }

    fn point_at_note(&mut self, name: &str) {
        let window = self.frame(vec![]);
        let note = window.controls.iter().find(|c| c.name.starts_with(name));
        // The small windows have no room for it.
        assert!(note.is_some() || self.size.x < 1000.0, "no note beside");
        if let Some(note) = note {
            self.frame(vec![egui::Event::PointerMoved(note.seen.center())]);
            self.frame(vec![]);
        }
    }

    fn click_at(&mut self, at: Pos2, button: egui::PointerButton) {
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ];
            self.frame(events);
        }
        self.settle();
    }

    fn click(&mut self, name: &str) {
        let at = self.spot(name);
        self.click_at(at, egui::PointerButton::Primary);
    }

    fn spot(&mut self, name: &str) -> Pos2 {
        let window = self.frame(vec![]);
        window
            .find(name)
            .unwrap_or_else(|| panic!("no control named {name}"))
            .center()
    }

    fn press(&mut self, pressed: Key, modifiers: Modifiers) {
        self.frame(key(pressed, modifiers));
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.frame(vec![egui::Event::Text(text.to_owned())]);
        self.settle();
    }

    fn tab(&mut self) -> &mut Tab {
        &mut self.app.tabs[0]
    }

    fn tab_path(&mut self) -> PathBuf {
        self.tab().path.clone()
    }

    /// Another program writes `text` to a file, a while ago.
    fn write_and_rest(&mut self, path: &Path, text: &str) {
        fs::write(path, text).unwrap();
        let file = fs::File::options().append(true).open(path).unwrap();
        let before = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        file.set_modified(before).unwrap();
    }

    /// Another program changes the document shown.
    fn agent_writes(&mut self, change: impl Fn(&str) -> String) {
        let path = self.tab().path.clone();
        let text = change(&self.tab().content);
        fs::write(&path, text).unwrap();
        self.tab().reload().unwrap();
        self.settle();
    }

    /// Open the block that holds `text` for editing.
    fn edit_block(&mut self, text: &str) {
        self.tab().set_view_mode(ViewMode::Edit);
        let at = self.tab().content.find(text).unwrap();
        self.tab().jump_to_source(at);
        self.settle();
        let tab = self.tab();
        let view = tab.scroll_offset..tab.scroll_offset + tab.last_viewport_height;
        let top = tab
            .cache
            .measured_units(tab.id, view)
            .into_iter()
            .find(|unit| unit.source.contains(&at))
            .expect("the text is on screen")
            .top
            - tab.scroll_offset;
        let page = self.app.document_rect;
        let column = self.app.text_column.expect("a document").x;
        self.click_at(
            Pos2::new(column.min + 40.0, page.top() + top + 10.0),
            egui::PointerButton::Primary,
        );
        assert!(self.tab().edits_block(), "{text}");
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

type Setup = fn(&mut Bench);

/// The document's first diagram, enlarged.
fn open_diagram(b: &mut Bench) {
    if !b.tab().content.contains("mermaid") {
        b.agent_writes(|_| {
            let start = WIDE_BLOCKS.find("```mermaid").unwrap();
            WIDE_BLOCKS[start..].to_owned()
        });
    }
    // Drawn on a thread.
    let mut found = None;
    for _ in 0..200 {
        let window = b.settle();
        found = window.controls.into_iter().find(|c| c.name == "Diagram");
        if found.is_some() {
            break;
        }
    }
    let at = found.expect("a diagram").seen.center();
    b.click_at(at, egui::PointerButton::Primary);
    assert!(b.app.lightbox.is_some(), "no diagram opened");
    // Its sharp drawing follows from a thread.
    for _ in 0..4 {
        b.settle();
    }
}

/// A name, whether Tab is walked through it, and how to get there.
const SCREENS: &[(&str, bool, Setup)] = &[
    ("preview", true, |_| {}),
    ("reading mode", true, |b| {
        b.press(Key::F9, Modifiers::NONE);
        b.spot("Reading mode: F9 or Esc to leave");
    }),
    ("framed page", true, |b| b.app.framed_page = true),
    ("footnotes at the end", false, |b| {
        b.app.side_notes = false;
    }),
    // `point_at_note`, in each window anew.
    ("footnote pointed at", false, |_| {}),
    ("wide blocks", false, |b| {
        let path = b.tab_path();
        image::RgbaImage::from_fn(1600, 500, |x, y| {
            image::Rgba([60, (x / 10) as u8, (y / 3) as u8, 255])
        })
        .save(path.with_file_name("wide.png"))
        .unwrap();
        b.agent_writes(|_| WIDE_BLOCKS.to_owned());
        for _ in 0..200 {
            b.settle();
            if b.tab().last_content_height > 1000.0 {
                break;
            }
        }
    }),
    ("image view", false, |b| {
        open_diagram(b);
    }),
    ("image view tall", false, |b| {
        let flow = (1..25).map(|n| format!("  S{n}[Step {n}] --> S{}\n", n + 1));
        let text: String = flow.collect();
        b.agent_writes(|_| format!("```mermaid\nflowchart TD\n{text}```\n"));
        open_diagram(b);
    }),
    ("sidebar dragged", false, |b| {
        if b.size.x < 700.0 {
            return;
        }
        b.app.outline_in_front = false;
        b.app.show_explorer = true;
        b.settle();
        let edge = b.app.document_rect.left_center();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        b.frame(vec![egui::Event::PointerMoved(edge)]);
        b.frame(vec![button(edge, true)]);
        b.frame(vec![egui::Event::PointerMoved(edge - vec2(30.0, 0.0))]);
        b.settle();
        assert!(b.app.document_rect.left() < edge.x, "it follows");
    }),
    ("preview end", false, |b| {
        b.press(Key::End, Modifiers::NONE);
    }),
    ("explorer in front", false, |b| {
        b.app.outline_in_front = false;
        b.app.sidebar_asked = true;
    }),
    ("mentions", false, |b| b.click("Unlinked mentions (1)")),
    ("sidebars closed", false, |b| {
        b.app.show_explorer = false;
        b.app.show_outline = false;
    }),
    ("edit", true, |b| b.tab().set_view_mode(ViewMode::Edit)),
    ("block paragraph", true, |b| b.edit_block("We open")),
    ("block heading", false, |b| b.edit_block("What is left")),
    ("block list", false, |b| b.edit_block("Photos for")),
    ("block quote", false, |b| b.edit_block("Keep the old")),
    ("block table", false, |b| b.edit_block("| Banner")),
    ("block code", false, |b| b.edit_block("println")),
    ("block rtl", false, |b| b.edit_block("זה")),
    ("slash menu", false, |b| {
        b.edit_block("We open");
        b.press(Key::End, Modifiers::CTRL);
        b.press(Key::Enter, Modifiers::NONE);
        b.type_text("/");
    }),
    ("wide table open", false, |b| {
        b.agent_writes(|text| {
            let row = format!("| {} |\n", ["a few words in a cell"; 9].join(" | "));
            let rule = format!("|{}\n", " --- |".repeat(9));
            text.replacen("## What", &format!("{row}{rule}{row}{row}\n## What"), 1)
        });
        b.edit_block("a few words");
    }),
    ("text selected", false, |b| {
        b.tab().set_view_mode(ViewMode::Edit);
        b.settle();
        b.press(Key::A, Modifiers::COMMAND | Modifiers::CTRL);
        assert!(b.tab().page_selection().is_some());
    }),
    ("changed", false, |b| {
        b.agent_writes(|text| text.replacen("We open", "We will open", 1));
        b.spot("1 change");
    }),
    ("find", true, |b| {
        b.press(Key::F, Modifiers::CTRL);
        b.type_text("open");
    }),
    ("find bad pattern", false, |b| {
        b.press(Key::F, Modifiers::CTRL);
        b.app.search.regex = true;
        b.type_text("open(");
    }),
    // Tab stays in the field of a palette; the arrows choose.
    ("quick open", false, |b| {
        b.press(Key::P, Modifiers::CTRL);
        b.type_text("l");
    }),
    ("new tab", false, |b| {
        b.click("New tab");
        b.spot("Browse Files… Ctrl+O");
        let tabs = b.app.tabs.len();
        b.type_text("list");
        b.press(Key::Enter, Modifiers::NONE);
        assert_eq!(b.app.tabs.len(), tabs + 1);
        b.press(Key::T, Modifiers::CTRL);
    }),
    ("new tab nothing", false, |b| {
        b.press(Key::T, Modifiers::CTRL);
        b.type_text("qqqqq");
        b.spot("Browse Files… Ctrl+O");
    }),
    ("explorer file menu", false, |b| {
        b.app.outline_in_front = false;
        b.app.sidebar_asked = true;
        b.settle();
        let at = b.spot("list.md");
        let tabs = b.app.tabs.len();
        b.click_at(at, egui::PointerButton::Middle);
        assert_eq!(b.app.tabs.len(), tabs + 1);
        b.click_at(at, egui::PointerButton::Secondary);
        b.spot("Open in New Tab Ctrl+Click");
    }),
    ("quick open nothing", false, |b| {
        b.press(Key::P, Modifiers::CTRL);
        b.type_text("qqqqq");
    }),
    ("commands", false, |b| b.press(Key::F1, Modifiers::NONE)),
    ("commands typed", false, |b| {
        b.press(Key::F1, Modifiers::NONE);
        b.type_text("theme");
        b.press(Key::ArrowDown, Modifiers::NONE);
    }),
    ("commands nothing", false, |b| {
        b.press(Key::F1, Modifiers::NONE);
        b.type_text("qqqqq");
    }),
    ("search in folder", false, |b| {
        b.press(Key::F, Modifiers::CTRL | Modifiers::SHIFT);
        b.type_text("open");
        std::thread::sleep(std::time::Duration::from_millis(400));
        b.settle();
    }),
    ("menu file", true, |b| b.click("File")),
    ("menu navigate", false, |b| b.click("Navigate")),
    ("menu view", false, |b| b.click("View")),
    ("sort menu", false, |b| b.click("Sort order")),
    ("tab menu", false, |b| {
        let at = b.spot("plan.md");
        b.click_at(at, egui::PointerButton::Secondary);
    }),
    ("settings", true, |b| {
        b.press(Key::Comma, Modifiers::CTRL);
        b.spot("Close Settings");
    }),
    ("settings text", true, |b| {
        b.press(Key::Comma, Modifiers::CTRL);
        b.click("Text");
        b.spot("Search fonts");
    }),
    ("settings code", true, |b| {
        b.press(Key::Comma, Modifiers::CTRL);
        b.click("Code");
        b.spot("Line numbers");
    }),
    ("settings general", true, |b| {
        b.press(Key::Comma, Modifiers::CTRL);
        b.click("General");
        b.spot(RemoteImages::ALL[0].label());
        // Windows has no such switch.
        if cfg!(unix) {
            b.spot("Open files in this window");
        }
    }),
    ("open url", true, |b| b.app.open_url_dialog.open = true),
    ("unsaved question", true, |b| {
        b.tab().content.push_str("more\n");
        let id = b.tab().id;
        b.app.request_unsaved_action(AfterPrompt::CloseTab(id));
    }),
    ("changed on disk question", true, |b| {
        b.edit_block("We open");
        b.press(Key::Home, Modifiers::NONE);
        b.type_text("Soon: ");
        let path = b.tab_path();
        let text = fs::read_to_string(&path).unwrap();
        let text = text.replace("We open the **new shop**", "Ana opens the **big shop**");
        b.write_and_rest(&path, &text.replace("- Ask Ana", "- Ask Ben"));
        b.press(Key::S, Modifiers::CTRL);
        b.spot("Keep File's Version");
    }),
    ("changed on disk closing", false, |b| {
        // Both a whole document, longer than there is room for.
        let tab = &mut b.app.tabs[1];
        tab.content = "One of my own sentences.\n\n".repeat(60);
        let (path, id) = (tab.path.clone(), tab.id);
        b.write_and_rest(&path, &"By someone else.\n\n".repeat(60));
        b.app.request_unsaved_action(AfterPrompt::CloseTab(id));
        b.settle();
        b.spot("Keep File's Version");
    }),
    ("error", true, |b| {
        b.edit_block("We open");
        b.app.error_message = Some(format!(
            "Unable to save /home/someone/{LONG}/{LONG}/plan.md: Permission denied (os error 13)"
        ));
    }),
    ("welcome", true, |b| {
        b.app.tabs.clear();
        b.app.active_tab = 0;
    }),
    ("no folder", false, |b| b.app.close_folder()),
    ("hovered tab", false, |b| {
        let at = b.spot(&format!("{LONG}.md"));
        b.frame(vec![egui::Event::PointerMoved(at)]);
    }),
];

/// What is accepted: the kind, the text and the screen (both in part), and
/// why.
const ACCEPTED: &[(Kind, &str, &str, &str)] = &[
    (
        Kind::Unreachable,
        "Footnote ",
        "",
        "the same note at the end of the document is the keyboard's",
    ),
    (
        Kind::TextContrast,
        "// ",
        "",
        "the colours of the code theme, which the reader chooses",
    ),
    (
        Kind::TextContrast,
        "",
        "block code",
        "the same colours, in the code being edited",
    ),
    (
        Kind::CutOff,
        "a_very_long_name_in_one_p",
        "420x420",
        "the tabs scroll sideways",
    ),
    (
        Kind::PartContrast,
        "Go to a file by name",
        "quick open",
        "the whole palette is the field, and it always has the caret",
    ),
    (
        Kind::PartContrast,
        "Go to a file by name",
        "commands",
        "the whole palette is the field, and it always has the caret",
    ),
    (
        Kind::PartContrast,
        "New tab: a file's name",
        "new tab",
        "the whole palette is the field, and it always has the caret",
    ),
    (
        Kind::FocusBehind,
        "",
        "menu ",
        "Esc closes a menu; the arrows and Tab reach its rows too",
    ),
    (
        Kind::FocusBehind,
        "",
        "settings",
        "stays open beside the document, over the outline",
    ),
];

fn accepted(problem: &Problem, place: &str) -> bool {
    ACCEPTED.iter().any(|(kind, what, screen, _)| {
        *kind == problem.kind && problem.what.contains(what) && place.contains(screen)
    })
}

/// The windows one screen is checked in: every size, and every look. A plain
/// `cargo test` takes three of them, as every look loads its fonts again.
fn windows(all: bool) -> Vec<(Vec2, Look, bool)> {
    if !all {
        return vec![
            (LAPTOP, Look::default(), true),
            // The smallest last, as below.
            (LAPTOP, Look::Paper, false),
            (SMALLEST, Look::default(), true),
        ];
    }
    // The looks first: a block edited in place closes once a smaller window
    // scrolls it out of view.
    let mut all = vec![(LAPTOP, Look::default(), true)];
    for look in Look::ALL {
        for dark in [false, true] {
            if (look, dark) != (Look::default(), true) {
                all.push((LAPTOP, look, dark));
            }
        }
    }
    all.extend([WIDE, NARROW, SMALLEST].map(|size| (size, Look::default(), true)));
    all
}

/// Check one screen in every window: the problems and where they are.
fn check(screen: usize, pictures: Option<&Path>) -> Vec<(String, Problem)> {
    let (name, walk, setup) = SCREENS[screen];
    let mut found = Vec::new();
    let mut bench = Bench::new(name, pictures.is_some());
    setup(&mut bench);
    let edits = bench.app.tabs.first().is_some_and(Tab::edits_block);
    for (size, look, dark) in windows(pictures.is_some()) {
        bench.size = size;
        bench.app.look = look;
        bench.app.dark_mode = dark;
        for _ in 0..12 {
            bench.frame(vec![]);
        }
        if name == "footnote pointed at" {
            bench.point_at_note("Footnote 1");
        }
        let window = bench.frame_drawn(vec![], true);
        if edits && size == LAPTOP {
            assert!(bench.tab().edits_block(), "{name}: the block closed");
        }
        if name == "menu view" && size == LAPTOP {
            // Rows a menu scrolls out of view are no fault, but here they fit.
            let last = window.find("Settings… Ctrl+,");
            assert!(
                last.is_some_and(|row| row.height() > 10.0),
                "{name}: {last:?}"
            );
        }
        let problems = window.problems();
        let shade = if dark { "dark" } else { "light" };
        let place = format!("{name} {}x{} {} {shade}", size.x, size.y, look.label());
        if let (Some(folder), Some(mut picture)) = (pictures, bench.picture.take()) {
            let stem = place.replace(' ', "-");
            picture.save(folder.join(format!("{stem}.png"))).unwrap();
            if !problems.is_empty() {
                for problem in &problems {
                    frame_of(&mut picture, problem.at.expand(3.0));
                }
                let marked = folder.join("marked");
                fs::create_dir_all(&marked).unwrap();
                picture.save(marked.join(format!("{stem}.png"))).unwrap();
            }
        }
        found.extend(problems.into_iter().map(|p| (place.clone(), p)));
    }
    // It leaves the focus somewhere else, so it comes last, on a fresh app.
    if walk {
        let mut bench = Bench::new(name, false);
        setup(&mut bench);
        let ctx = bench.ctx.clone();
        let problems = keyboard_walk(&ctx, |events| bench.frame(events));
        found.extend(
            problems
                .into_iter()
                .map(|p| (format!("{name} by keyboard"), p)),
        );
    }
    found
}

/// The pictures in `now` that differ from the one of the same name in
/// `before`, and how much of each. A copy with the area marked goes to
/// `now/changed`.
fn changed_pictures(before: &Path, now: &Path) -> Vec<(String, f32)> {
    let mut changed = Vec::new();
    let mut names: Vec<_> = fs::read_dir(now)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".png"))
        .collect();
    names.sort();
    for name in names {
        let Ok(old) = image::open(before.join(&name)) else {
            continue;
        };
        let old = old.to_rgba8();
        let mut new = image::open(now.join(&name)).unwrap().to_rgba8();
        let mut area = Rect::NOTHING;
        let mut count = 0_u32;
        for (x, y, pixel) in new.enumerate_pixels() {
            let same = old
                .get_pixel_checked(x, y)
                .is_some_and(|other| (0..3).all(|i| pixel[i].abs_diff(other[i]) <= 12));
            if !same {
                count += 1;
                area.extend_with(Pos2::new(x as f32, y as f32));
            }
        }
        if count > 0 {
            let share = 100.0 * count as f32 / (new.width() * new.height()) as f32;
            frame_of(&mut new, area.expand(3.0));
            fs::create_dir_all(now.join("changed")).unwrap();
            new.save(now.join("changed").join(&name)).unwrap();
            changed.push((name, share));
        }
    }
    changed
}

/// A red frame around `rect`.
fn frame_of(picture: &mut image::RgbaImage, rect: Rect) {
    let red = image::Rgba([255, 0, 60, 255]);
    let (width, height) = (picture.width() as i64, picture.height() as i64);
    let mut dot = |x: i64, y: i64| {
        if (0..width).contains(&x) && (0..height).contains(&y) {
            picture.put_pixel(x as u32, y as u32, red);
        }
    };
    let (left, right) = (rect.left() as i64, rect.right() as i64);
    let (top, bottom) = (rect.top() as i64, rect.bottom() as i64);
    for x in left..=right {
        dot(x, top);
        dot(x, bottom);
    }
    for y in top..=bottom {
        dot(left, y);
        dot(right, y);
    }
}

#[test]
fn an_enlarged_picture_opens_fitted_and_zooms_in_place() {
    let mut b = Bench::new("enlarged", false);
    let size = vec2(3000.0, 1200.0);
    b.app.lightbox = Some(crate::LightboxState::new(
        crate::LightboxTexture::Loaded(egui::TextureId::default()),
        size,
        1,
    ));
    let zoom = |b: &Bench| b.app.lightbox.as_ref().unwrap().zoom;
    let room = |b: &Bench| {
        let window = Rect::from_min_size(Pos2::ZERO, b.size);
        b.app.lightbox.as_ref().unwrap().picture_area(window)
    };
    // The place of the picture under a point of the window, from 0 to 1.
    let under = |b: &Bench, at: Pos2| {
        let area = room(b);
        let shown = size * zoom(b);
        let pad = (area.size() - shown).max(Vec2::ZERO) / 2.0;
        (at - area.min + b.app.lightbox.as_ref().unwrap().scroll_offset - pad) / shown
    };
    let near = |a: Vec2, b: Vec2| (a - b).length() < 0.002;
    let fits = |b: &Bench| {
        let area = room(b).size();
        (zoom(b) - (area / size).min_elem()).abs() < 1e-4
    };
    b.settle();
    assert!(fits(&b));
    b.size = WIDE;
    b.settle();
    assert!(fits(&b), "in a larger window too");

    let middle = room(&b).center();
    b.press(Key::Plus, Modifiers::CTRL);
    b.settle();
    assert!(!fits(&b));
    assert!(
        near(under(&b, middle), Vec2::splat(0.5)),
        "a key keeps the middle"
    );
    b.press(Key::Num0, Modifiers::CTRL);
    b.settle();
    assert!(fits(&b));

    let at = middle + vec2(200.0, 40.0);
    let place = under(&b, at);
    let double_click = |b: &mut Bench| {
        for pressed in [true, false, true, false] {
            b.frame(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        b.settle();
    };
    b.click_at(at, egui::PointerButton::Primary);
    assert!(fits(&b), "one click does nothing");
    double_click(&mut b);
    assert_eq!(zoom(&b), 1.0, "a double-click shows it in its own size");
    assert!(
        near(under(&b, at), place),
        "what was under the pointer stays"
    );
    double_click(&mut b);
    assert!(fits(&b), "and another the whole picture");
}

#[test]
fn the_wheel_scrolls_a_tall_picture_and_zooms_the_others() {
    let mut b = Bench::new("wheel", false);
    let open = |b: &mut Bench, size: Vec2| {
        let texture = crate::LightboxTexture::Loaded(egui::TextureId::default());
        b.app.lightbox = Some(crate::LightboxState::new(texture, size, size.y as u64));
        let at = b.app.document_rect.center();
        b.frame(vec![egui::Event::PointerMoved(at)]);
        b.settle();
    };
    let wheel = |b: &mut Bench, lines: f32, modifiers: Modifiers| {
        b.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            source: egui::MouseWheelSource::Wheel,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            modifiers,
        }]);
        b.settle();
        let lightbox = b.app.lightbox.as_ref().unwrap();
        (lightbox.zoom, lightbox.scroll_offset.y)
    };
    let page = b.tab().scroll_offset;

    open(&mut b, vec2(600.0, 4000.0));
    let (zoom, down) = wheel(&mut b, -3.0, Modifiers::NONE);
    assert_eq!(zoom, 1.0);
    assert!(down > 50.0, "scrolled down: {down}");
    let (zoom, _) = wheel(&mut b, -3.0, Modifiers::CTRL);
    assert!(zoom < 1.0, "Ctrl zooms: {zoom}");
    b.press(Key::End, Modifiers::NONE);
    b.settle();
    let end = b.app.lightbox.as_ref().unwrap().scroll_offset.y;
    b.press(Key::PageUp, Modifiers::NONE);
    b.settle();
    let up = b.app.lightbox.as_ref().unwrap().scroll_offset.y;
    assert!(end > down && up < end, "keys: {end}, then {up}");
    for _ in 0..12 {
        wheel(&mut b, -3.0, Modifiers::CTRL);
    }
    let (small, _) = wheel(&mut b, 0.0, Modifiers::NONE);
    let (larger, _) = wheel(&mut b, 3.0, Modifiers::NONE);
    assert!(
        larger > small,
        "small enough to show whole, the wheel zooms"
    );

    open(&mut b, vec2(1000.0, 500.0));
    let (zoom, _) = wheel(&mut b, 3.0, Modifiers::NONE);
    assert!(zoom > 1.0, "one that opened whole is zoomed: {zoom}");
    let (closer, _) = wheel(&mut b, 3.0, Modifiers::NONE);
    assert!(closer > zoom, "also once it is taller than the window");
    assert_eq!(b.tab().scroll_offset, page, "the page behind stays");
}

/// Each problem once, with every window it was found in.
type Findings = BTreeMap<(Kind, String), (Problem, Vec<String>)>;

/// `MDV_UI_CHECK=<folder>` saves the pictures and the report there;
/// `MDV_UI_SCREEN=<name>` checks the screens whose name holds it;
/// `MDV_UI_BEFORE=<folder>` names the pictures that differ from an earlier
/// run's.
#[test]
fn the_window_has_no_faults() {
    let folder = std::env::var_os("MDV_UI_CHECK").map(PathBuf::from);
    if let Some(folder) = &folder {
        fs::create_dir_all(folder).unwrap();
    }
    let only = std::env::var("MDV_UI_SCREEN").unwrap_or_default();
    let screens: Vec<usize> = (0..SCREENS.len())
        .filter(|screen| SCREENS[*screen].0.contains(&only))
        .collect();
    let total = screens.len() * windows(folder.is_some()).len();
    let queue = Mutex::new(screens);
    let found: Mutex<Findings> = Mutex::default();
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 6));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let Some(screen) = queue.lock().unwrap().pop() else {
                    break;
                };
                for (place, problem) in check(screen, folder.as_deref()) {
                    if accepted(&problem, &place) {
                        continue;
                    }
                    let same = (problem.kind, problem.what.clone());
                    let mut found = found.lock().unwrap();
                    let entry = found.entry(same).or_insert((problem, Vec::new()));
                    if entry.1.last() != Some(&place) {
                        entry.1.push(place);
                    }
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    let mut report = String::new();
    for ((kind, what), (problem, places)) in &found {
        let short: String = what.chars().take(60).collect();
        report += &format!(
            "{kind:?}: \"{short}\" {} at {:.0?}\n    {} of {total}: {}\n",
            problem.detail,
            problem.at,
            places.len(),
            places[..places.len().min(3)].join(", "),
        );
    }
    if let Some(folder) = &folder {
        fs::write(folder.join("report.txt"), &report).unwrap();
    }
    if let (Some(folder), Some(before)) = (&folder, std::env::var_os("MDV_UI_BEFORE")) {
        let changed = changed_pictures(Path::new(&before), folder);
        println!("{} pictures differ from before:", changed.len());
        for (name, share) in changed {
            println!("  {name}: {share:.1} % of the window");
        }
    }
    assert!(found.is_empty(), "{} findings\n{report}", found.len());
}
