// SPDX-License-Identifier: GPL-3.0-or-later
//! Code block colour themes (devlog 197): syntect's bundled themes and the
//! `.tmTheme` files in md-viewer's themes folder, chosen per light and dark
//! mode under Settings → Code.
//!
//! The folder is read on a `code-theme-scan` thread, at startup and each time
//! the menu opens; each file is parsed there once, and a tab's cache gets a
//! copy of a chosen custom theme the first time it draws with it
//! (`CodeThemes::prepare`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::export_html::{CodeColours, ThemeSource};
use egui_commonmark_extended::{
    bundled_syntax_themes, parse_syntax_theme, CommonMarkCache, SyntaxTheme,
};

/// The theme code is drawn in by default, and whenever the chosen one is
/// not available.
pub(crate) const DEFAULT_CODE_THEME_DARK: &str = "base16-ocean.dark";
pub(crate) const DEFAULT_CODE_THEME_LIGHT: &str = "InspiredGitHub";

/// The file extension syntect's theme files use.
const THEME_EXTENSION: &str = "tmTheme";

/// Where md-viewer looks for `.tmTheme` files: `themes` in its data folder
/// (`~/.local/share/md-viewer/themes` on Linux).
pub(crate) fn themes_dir() -> Option<PathBuf> {
    eframe::storage_dir("md-viewer").map(|dir| dir.join("themes"))
}

/// What one scan of the folder found.
#[derive(Default)]
pub(crate) struct ThemeScan {
    pub bundled: Vec<String>,
    /// Custom themes by name (the file stem), sorted, none named like a
    /// bundled theme.
    pub custom: Vec<(String, SyntaxTheme)>,
    /// Theme files that could not be read or parsed, with the reason.
    pub skipped: Vec<(String, String)>,
}

/// Read every `*.tmTheme` in `dir` (not its subfolders). A missing folder
/// gives no custom themes. A file named like a bundled theme is skipped, so
/// a name always means the same theme in every tab.
pub(crate) fn scan_themes(dir: Option<&Path>, bundled: Vec<String>) -> ThemeScan {
    let mut scan = ThemeScan {
        bundled,
        ..ThemeScan::default()
    };
    let Some(entries) = dir.and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return scan;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(THEME_EXTENSION))
                && path.is_file()
        })
        .collect();
    files.sort();
    for path in files {
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if scan.bundled.contains(&name) {
            scan.skipped
                .push((name, "has the name of a bundled theme".to_owned()));
            continue;
        }
        if scan.custom.iter().any(|(known, _)| *known == name) {
            continue;
        }
        match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| parse_syntax_theme(&bytes))
        {
            Ok(theme) => scan.custom.push((name, theme)),
            Err(error) => scan.skipped.push((name, error)),
        }
    }
    scan.custom.sort_by(|a, b| a.0.cmp(&b.0));
    scan
}

fn spawn_scan() -> Option<Receiver<ThemeScan>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("code-theme-scan".to_owned())
        .spawn(move || {
            let dir = themes_dir();
            let _ = tx.send(scan_themes(dir.as_deref(), bundled_syntax_themes()));
        })
        .ok()
        .map(|_| rx)
}

/// The chosen themes and the themes there are to choose from.
pub(crate) struct CodeThemes {
    pub dark: String,
    pub light: String,
    bundled: Vec<String>,
    custom: HashMap<String, SyntaxTheme>,
    custom_names: Vec<String>,
    skipped: Vec<(String, String)>,
    pending: Option<Receiver<ThemeScan>>,
    /// Whether the menu was open in the last frame, so opening it rescans.
    menu_open: bool,
    menu_open_now: bool,
}

impl CodeThemes {
    /// The persisted choice; `None` is the default theme.
    pub(crate) fn new(dark: Option<String>, light: Option<String>) -> Self {
        Self {
            dark: dark.unwrap_or_else(|| DEFAULT_CODE_THEME_DARK.to_owned()),
            light: light.unwrap_or_else(|| DEFAULT_CODE_THEME_LIGHT.to_owned()),
            bundled: Vec::new(),
            custom: HashMap::new(),
            custom_names: Vec::new(),
            skipped: Vec::new(),
            pending: None,
            menu_open: false,
            menu_open_now: false,
        }
    }

    /// Start reading the themes folder unless a scan is running.
    pub(crate) fn rescan(&mut self) {
        if self.pending.is_none() {
            self.pending = spawn_scan();
        }
    }

    /// Take a finished scan. True when one landed.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(scan) => {
                self.pending = None;
                self.apply(scan);
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                false
            }
        }
    }

    pub(crate) fn apply(&mut self, scan: ThemeScan) {
        self.bundled = scan.bundled;
        self.custom_names = scan.custom.iter().map(|(name, _)| name.clone()).collect();
        self.custom = scan.custom.into_iter().collect();
        self.skipped = scan.skipped;
    }

    /// Call each frame the Code Theme menu is drawn.
    pub(crate) fn menu_shown(&mut self) {
        self.menu_open_now = true;
    }

    /// Call once per frame, before or after the menus: a menu that opened reads
    /// the folder again, so a theme file added meanwhile shows up.
    pub(crate) fn end_frame(&mut self) {
        if self.menu_open_now && !self.menu_open {
            self.rescan();
        }
        self.menu_open = std::mem::take(&mut self.menu_open_now);
    }

    pub(crate) fn bundled(&self) -> &[String] {
        &self.bundled
    }

    pub(crate) fn custom_names(&self) -> &[String] {
        &self.custom_names
    }

    pub(crate) fn skipped(&self) -> &[(String, String)] {
        &self.skipped
    }

    /// Give `cache` the chosen custom themes it lacks, and return the names
    /// to draw with, dark then light. A name the cache does not have (a
    /// custom theme not read yet, or a file that is gone) gives the default
    /// instead of the renderer's silent fallback: the renderer keys its
    /// highlighted code on the name, so colours drawn under the chosen name
    /// with the fallback would stay once the theme arrived.
    pub(crate) fn prepare<'a>(&'a self, cache: &mut CommonMarkCache) -> (&'a str, &'a str) {
        let mut effective = |name: &'a str, default: &'a str| -> &'a str {
            if !cache.has_syntax_theme(name) {
                if let Some(theme) = self.custom.get(name) {
                    cache.add_syntax_theme(name, theme.clone());
                }
            }
            if cache.has_syntax_theme(name) {
                name
            } else {
                default
            }
        };
        let dark = effective(&self.dark, DEFAULT_CODE_THEME_DARK);
        let light = effective(&self.light, DEFAULT_CODE_THEME_LIGHT);
        (dark, light)
    }

    /// The chosen themes for an exported or printed page (devlog 201): a
    /// custom theme as already read, a bundled one by name, resolved on the
    /// export's thread.
    pub(crate) fn export_colours(&self) -> CodeColours {
        let source = |name: &str| match self.custom.get(name) {
            Some(theme) => ThemeSource::Custom(Box::new(theme.clone())),
            None => ThemeSource::Bundled(name.to_owned()),
        };
        CodeColours {
            light: source(&self.light),
            dark: source(&self.dark),
        }
    }

    /// The choice to persist: `None` for the default.
    pub(crate) fn persisted(&self) -> (Option<String>, Option<String>) {
        let keep = |name: &str, default: &str| (name != default).then(|| name.to_owned());
        (
            keep(&self.dark, DEFAULT_CODE_THEME_DARK),
            keep(&self.light, DEFAULT_CODE_THEME_LIGHT),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>name</key><string>Mine</string>
  <key>settings</key><array><dict><key>settings</key><dict>
    <key>background</key><string>#101010</string>
    <key>foreground</key><string>#E0E0E0</string>
  </dict></dict></array>
</dict></plist>
"#;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mdv-code-theme-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_folder_gives_its_valid_themes_and_skips_the_rest() {
        let dir = temp_dir("scan");
        std::fs::write(dir.join("Zeta.tmTheme"), THEME).unwrap();
        std::fs::write(dir.join("Alpha.tmTheme"), THEME).unwrap();
        std::fs::write(dir.join("Broken.tmTheme"), "not a plist").unwrap();
        std::fs::write(dir.join("base16-ocean.dark.tmTheme"), THEME).unwrap();
        std::fs::write(dir.join("notes.txt"), THEME).unwrap();
        std::fs::create_dir(dir.join("Sub.tmTheme")).unwrap();

        let scan = scan_themes(Some(&dir), bundled_syntax_themes());
        let names: Vec<&str> = scan.custom.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Alpha", "Zeta"]);
        let skipped: Vec<&str> = scan.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(skipped, ["Broken", "base16-ocean.dark"]);
        assert!(scan.bundled.iter().any(|n| n == "InspiredGitHub"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_gives_only_the_bundled_themes() {
        let scan = scan_themes(
            Some(Path::new("/nonexistent/md-viewer-themes")),
            vec!["a".into()],
        );
        assert!(scan.custom.is_empty() && scan.skipped.is_empty());
        assert_eq!(scan.bundled, ["a"]);
    }

    #[test]
    fn a_chosen_custom_theme_reaches_the_cache_and_an_unknown_one_falls_back() {
        let mut themes = CodeThemes::new(Some("Mine".into()), Some("Gone".into()));
        let mut cache = CommonMarkCache::default();
        // Not scanned yet: the default, so nothing is cached under "Mine"
        // in the fallback's colours.
        assert_eq!(
            themes.prepare(&mut cache),
            (DEFAULT_CODE_THEME_DARK, DEFAULT_CODE_THEME_LIGHT)
        );
        themes.apply(ThemeScan {
            bundled: bundled_syntax_themes(),
            custom: vec![("Mine".into(), parse_syntax_theme(THEME.as_bytes()).unwrap())],
            skipped: Vec::new(),
        });
        assert_eq!(
            themes.prepare(&mut cache),
            ("Mine", DEFAULT_CODE_THEME_LIGHT)
        );
        assert!(cache.has_syntax_theme("Mine"));

        themes.light = "InspiredGitHub".into();
        assert_eq!(themes.prepare(&mut cache).1, "InspiredGitHub");
    }

    /// An exported page's stylesheet with the given chosen themes.
    fn exported_css(themes: &CodeThemes) -> String {
        let input = crate::export_html::ExportInput {
            markdown: "```rust\nfn main() {}\n```\n".to_owned(),
            document_path: std::env::temp_dir().join("doc.md"),
            title: "Doc".to_owned(),
            wikilinks: HashMap::new(),
            code_colours: Some(themes.export_colours()),
        };
        let page = crate::export_html::export_page(&input, crate::export_html::PageTarget::Pdf);
        let css = &page[page.find("<style>").unwrap()..page.find("</style>").unwrap()];
        css.to_ascii_lowercase()
    }

    #[test]
    fn the_export_writes_the_chosen_code_themes() {
        let mut themes = CodeThemes::new(None, Some("Mine".into()));
        themes.apply(ThemeScan {
            bundled: bundled_syntax_themes(),
            custom: vec![("Mine".into(), parse_syntax_theme(THEME.as_bytes()).unwrap())],
            skipped: Vec::new(),
        });
        let css = exported_css(&themes);
        // The page's own dark rules come first; the code's are the last ones.
        let dark_at = css
            .rfind("@media screen and (prefers-color-scheme: dark)")
            .unwrap();
        let code_at = css.find(".hl-code").unwrap();
        let light_rules = &css[code_at..dark_at];
        assert!(
            light_rules.contains("#101010") && light_rules.contains("#e0e0e0"),
            "the custom light theme's colours come before the dark rules"
        );

        // The defaults write what an export without a choice writes.
        let default = CodeThemes::new(None, None);
        let input = crate::export_html::ExportInput {
            markdown: "```rust\nfn main() {}\n```\n".to_owned(),
            document_path: std::env::temp_dir().join("doc.md"),
            title: "Doc".to_owned(),
            wikilinks: HashMap::new(),
            code_colours: None,
        };
        let page = crate::export_html::export_page(&input, crate::export_html::PageTarget::Pdf);
        let none_css = page[page.find("<style>").unwrap()..page.find("</style>").unwrap()]
            .to_ascii_lowercase();
        assert_eq!(exported_css(&default), none_css);

        // A bundled choice changes the dark rules; a name that is gone falls
        // back to the default.
        let dark = CodeThemes::new(Some("Solarized (dark)".into()), None);
        assert_ne!(exported_css(&dark), none_css);
        let gone = CodeThemes::new(Some("Gone".into()), Some("Gone too".into()));
        assert_eq!(exported_css(&gone), none_css);
    }

    #[test]
    fn only_a_changed_choice_is_persisted() {
        let themes = CodeThemes::new(None, None);
        assert_eq!(themes.persisted(), (None, None));
        let themes = CodeThemes::new(Some("InspiredGitHub".into()), None);
        assert_eq!(themes.persisted(), (Some("InspiredGitHub".into()), None));
    }

    #[test]
    fn opening_the_menu_rescans_once() {
        let mut themes = CodeThemes::new(None, None);
        themes.end_frame();
        assert!(themes.pending.is_none(), "closed menu: no scan");
        themes.menu_shown();
        themes.end_frame();
        assert!(themes.pending.is_some(), "the menu opened: a scan");
        // Let it land, then keep the menu open: no second scan.
        let rx = themes.pending.take().unwrap();
        let _ = rx.recv();
        themes.menu_shown();
        themes.end_frame();
        assert!(themes.pending.is_none(), "still open: no new scan");
    }
}
