// SPDX-License-Identifier: GPL-3.0-or-later
//! File → Export as PDF… and File → Print… (devlog 196), both built on the
//! HTML export: the page is written to the system's temp folder, then a
//! headless Chromium-family browser prints it to PDF, or the default browser
//! opens it with its print dialog.
//!
//! Finding the browser and building its command line are pure functions, so
//! tests check them without starting anything.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::desktop_launch::{file_uri, DesktopPlatform};
use crate::export_html::{export_page, ExportInput, PageTarget};

/// What the error bar says when no browser can print the PDF.
pub const NO_BROWSER_MESSAGE: &str = "Export as PDF needs a Chromium-based browser \
     (Chromium, Google Chrome, Microsoft Edge or Brave), and none was found";

/// How long the headless browser may take before it is stopped.
pub const PDF_TIMEOUT: Duration = Duration::from_secs(90);

/// The prefix of every file and folder this module puts in the temp folder.
const TEMP_PREFIX: &str = "md-viewer-";

/// Print pages older than this are removed when the next one is written: the
/// browser reads the page after md-viewer has handed it over, so it cannot
/// be removed at once.
const PRINT_PAGE_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// One place a browser may be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserCandidate {
    /// A program name looked up on `PATH`.
    OnPath(&'static str),
    /// A full path.
    At(PathBuf),
}

/// Program names of Chromium-family browsers on Linux, in the order tried.
const LINUX_BROWSERS: &[&str] = &[
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "microsoft-edge",
    "microsoft-edge-stable",
    "brave",
    "brave-browser",
];

/// Application bundles on macOS, and the program inside each.
const MACOS_BROWSERS: &[&str] = &[
    "Google Chrome.app/Contents/MacOS/Google Chrome",
    "Chromium.app/Contents/MacOS/Chromium",
    "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "Brave Browser.app/Contents/MacOS/Brave Browser",
];

/// Installations on Windows, below Program Files or the user's local
/// application data.
const WINDOWS_BROWSERS: &[&str] = &[
    r"Google\Chrome\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
    r"BraveSoftware\Brave-Browser\Application\brave.exe",
    r"Chromium\Application\chrome.exe",
];

/// Where to look for a browser on `platform`, in order. `env` reads an
/// environment variable (`HOME`, `ProgramFiles`, `ProgramFiles(x86)`,
/// `LOCALAPPDATA`).
pub fn browser_candidates(
    platform: DesktopPlatform,
    env: impl Fn(&str) -> Option<OsString>,
) -> Vec<BrowserCandidate> {
    match platform {
        DesktopPlatform::Linux => LINUX_BROWSERS
            .iter()
            .map(|name| BrowserCandidate::OnPath(name))
            .collect(),
        DesktopPlatform::MacOs => {
            let mut roots = vec![PathBuf::from("/Applications")];
            if let Some(home) = env("HOME").filter(|home| !home.is_empty()) {
                roots.push(PathBuf::from(home).join("Applications"));
            }
            roots
                .iter()
                .flat_map(|root| {
                    MACOS_BROWSERS
                        .iter()
                        .map(move |app| BrowserCandidate::At(root.join(app)))
                })
                .collect()
        }
        DesktopPlatform::Windows => {
            let mut roots: Vec<PathBuf> = Vec::new();
            for (var, fallback) in [
                ("ProgramFiles", Some(r"C:\Program Files")),
                ("ProgramFiles(x86)", Some(r"C:\Program Files (x86)")),
                ("LOCALAPPDATA", None),
            ] {
                let root = env(var)
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| fallback.map(PathBuf::from));
                if let Some(root) = root {
                    if !roots.contains(&root) {
                        roots.push(root);
                    }
                }
            }
            WINDOWS_BROWSERS
                .iter()
                .flat_map(|install| {
                    roots
                        .iter()
                        .map(move |root| BrowserCandidate::At(root.join(install)))
                })
                .collect()
        }
    }
}

/// The first candidate that exists: a name in one of `path_var`'s folders,
/// or a full path.
pub fn find_browser(candidates: &[BrowserCandidate], path_var: Option<&OsStr>) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = path_var
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    candidates.iter().find_map(|candidate| match candidate {
        BrowserCandidate::OnPath(name) => dirs
            .iter()
            .map(|dir| dir.join(name))
            .find(|path| is_executable(path)),
        BrowserCandidate::At(path) => is_executable(path).then(|| path.clone()),
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The browser on this system, if any.
pub fn system_browser() -> Option<PathBuf> {
    let candidates = browser_candidates(DesktopPlatform::current(), |var| std::env::var_os(var));
    find_browser(&candidates, std::env::var_os("PATH").as_deref())
}

/// The browser's arguments to print `page_url` to `pdf`, with a profile of
/// its own in `profile`, so a browser the user has open is not disturbed.
/// `--headless=new` is the headless mode of Chrome 112 and later (and the
/// only one since 132); earlier versions read any `--headless` value as
/// headless. The header and footer (date, title, URL, page numbers) are
/// left out with `--no-pdf-header-footer`, spelled
/// `--print-to-pdf-no-header` before Chrome 111; a browser ignores the
/// switch it does not know.
pub fn pdf_arguments(page_url: &str, pdf: &Path, profile: &Path) -> Vec<OsString> {
    let mut print_to = OsString::from("--print-to-pdf=");
    print_to.push(pdf);
    let mut user_data = OsString::from("--user-data-dir=");
    user_data.push(profile);
    vec![
        "--headless=new".into(),
        "--disable-gpu".into(),
        "--no-pdf-header-footer".into(),
        "--print-to-pdf-no-header".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        // No keyring prompt for a throwaway profile.
        "--password-store=basic".into(),
        user_data,
        print_to,
        page_url.into(),
    ]
}

/// A file or folder in the temp folder, removed when dropped.
struct TempPath(PathBuf);

impl Drop for TempPath {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = fs::remove_dir_all(&self.0);
        } else {
            let _ = fs::remove_file(&self.0);
        }
    }
}

/// A name in `dir` (the system's temp folder) no other export uses:
/// `md-viewer-<kind>-<pid>-<nanos><suffix>`.
fn temp_path(dir: &Path, kind: &str, suffix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();
    dir.join(format!(
        "{TEMP_PREFIX}{kind}-{}-{nanos}{suffix}",
        std::process::id()
    ))
}

/// Write the active document as a PDF at `out`, printed by `browser`; the
/// error names what went wrong, `NO_BROWSER_MESSAGE` without a browser.
/// The page, the browser's profile and its PDF live in the temp folder and
/// are removed afterwards; the PDF is copied to `out` only when the browser
/// made one, so a failed run leaves an earlier file there as it was.
pub fn export_pdf(
    input: &ExportInput,
    out: &Path,
    browser: Option<&Path>,
    timeout: Duration,
) -> Result<PathBuf, String> {
    export_pdf_via(input, out, browser, timeout, &std::env::temp_dir())
}

/// The regions whose standard paper is US Letter, as in glibc's locales.
const LETTER_REGIONS: [&str; 16] = [
    "US", "CA", "MX", "PH", "PR", "CL", "CO", "CR", "DO", "GT", "HN", "NI", "PA", "SV", "VE", "BZ",
];

/// The paper of the user's region as a CSS page size, from the locale
/// variables `var` reads. Headless Chromium goes by the language alone, so an
/// English desktop in Germany got US Letter: the settings that say where
/// someone is come before `LANG`. `None` where no variable names a region
/// (Windows, macOS): the browser's choice stays.
fn paper_size(var: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    let names = [
        "LC_ALL",
        "LC_PAPER",
        "LC_MEASUREMENT",
        "LC_MONETARY",
        "LC_TIME",
        "LANG",
    ];
    names.iter().find_map(|name| {
        let locale = var(name)?;
        let (_, region) = locale.split(['.', '@']).next()?.split_once('_')?;
        Some(if LETTER_REGIONS.contains(&region) {
            "letter"
        } else {
            "A4"
        })
    })
}

/// `page` with its paper size set.
fn on_paper(page: String, paper: Option<&str>) -> String {
    match paper {
        Some(paper) => page.replacen(
            "</style>",
            &format!("@page {{ size: {paper}; }}\n</style>"),
            1,
        ),
        None => page,
    }
}

/// `export_pdf` with its temp files in `temp_dir`.
fn export_pdf_via(
    input: &ExportInput,
    out: &Path,
    browser: Option<&Path>,
    timeout: Duration,
    temp_dir: &Path,
) -> Result<PathBuf, String> {
    let browser = browser.ok_or_else(|| NO_BROWSER_MESSAGE.to_owned())?;
    let page = TempPath(temp_path(temp_dir, "pdf", ".html"));
    let paper = paper_size(|name| std::env::var(name).ok());
    fs::write(
        &page.0,
        on_paper(export_page(input, PageTarget::Pdf), paper),
    )
    .map_err(|error| format!("Could not write {}: {error}", page.0.display()))?;
    let profile = TempPath(temp_path(temp_dir, "pdf-profile", ""));
    let pdf = TempPath(temp_path(temp_dir, "pdf", ".pdf"));
    run_browser(
        browser,
        &pdf_arguments(&file_uri(&page.0), &pdf.0, &profile.0),
        timeout,
    )?;
    let made = fs::metadata(&pdf.0).is_ok_and(|meta| meta.len() > 0);
    if !made {
        return Err(format!(
            "{} made no PDF",
            browser
                .file_name()
                .unwrap_or(browser.as_os_str())
                .to_string_lossy()
        ));
    }
    fs::copy(&pdf.0, out).map_err(|error| format!("Could not write {}: {error}", out.display()))?;
    Ok(out.to_path_buf())
}

/// Run `browser` with `args` until it exits, or stop it after `timeout`.
fn run_browser(browser: &Path, args: &[OsString], timeout: Duration) -> Result<(), String> {
    let name = browser
        .file_name()
        .unwrap_or(browser.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut child = Command::new(browser)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start {name}: {error}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{name} could not print the PDF ({status})")),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{name} did not finish the PDF within {} seconds",
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(format!("{name}: {error}")),
        }
    }
}

/// Write the Print page to the temp folder and return its path; print pages
/// an earlier Print left there more than an hour ago are removed first.
pub fn write_print_page(input: &ExportInput) -> Result<PathBuf, String> {
    let temp_dir = std::env::temp_dir();
    remove_old_print_pages(&temp_dir, PRINT_PAGE_LIFETIME);
    let page = temp_path(&temp_dir, "print", ".html");
    fs::write(&page, export_page(input, PageTarget::Print))
        .map_err(|error| format!("Could not write {}: {error}", page.display()))?;
    Ok(page)
}

/// Remove the print pages in `dir` older than `age`.
fn remove_old_print_pages(dir: &Path, age: Duration) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{TEMP_PREFIX}print-");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(&prefix) || !name.ends_with(".html") {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|elapsed| elapsed > age);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// `notes.md` → `notes.pdf`.
pub fn default_pdf_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    format!("{stem}.pdf")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A fresh folder for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("md-viewer-pdf-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn input(markdown: &str, dir: &Path) -> ExportInput {
        ExportInput {
            markdown: markdown.to_owned(),
            document_path: dir.join("doc.md"),
            title: "Doc".to_owned(),
            wikilinks: HashMap::new(),
            code_colours: None,
        }
    }

    #[cfg(unix)]
    fn make_executable(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// What is left in a test's temp folder.
    fn left_in(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect()
    }

    #[test]
    fn linux_looks_for_chromium_family_names_on_the_path() {
        let candidates = browser_candidates(DesktopPlatform::Linux, |_| None);
        let names: Vec<&str> = candidates
            .iter()
            .map(|candidate| match candidate {
                BrowserCandidate::OnPath(name) => *name,
                BrowserCandidate::At(path) => panic!("full path on Linux: {path:?}"),
            })
            .collect();
        for name in [
            "chromium",
            "chromium-browser",
            "google-chrome",
            "google-chrome-stable",
            "microsoft-edge",
            "brave",
            "brave-browser",
        ] {
            assert!(names.contains(&name), "{name} missing from {names:?}");
        }
        assert_eq!(names[0], "chromium");
    }

    #[test]
    fn macos_looks_in_both_applications_folders() {
        let candidates = browser_candidates(DesktopPlatform::MacOs, |var| {
            (var == "HOME").then(|| OsString::from("/Users/ada"))
        });
        assert_eq!(
            candidates[0],
            BrowserCandidate::At(PathBuf::from(
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
            ))
        );
        for expected in [
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Users/ada/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ] {
            assert!(
                candidates.contains(&BrowserCandidate::At(PathBuf::from(expected))),
                "{expected} missing from {candidates:?}"
            );
        }
        // Without HOME only /Applications.
        let candidates = browser_candidates(DesktopPlatform::MacOs, |_| None);
        assert_eq!(candidates.len(), MACOS_BROWSERS.len());
    }

    #[test]
    fn windows_looks_in_program_files_and_local_app_data() {
        let env = |var: &str| match var {
            "ProgramFiles" => Some(OsString::from(r"D:\Apps")),
            "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\ada\AppData\Local")),
            _ => None,
        };
        let candidates = browser_candidates(DesktopPlatform::Windows, env);
        let at =
            |root: &str, install: &str| BrowserCandidate::At(PathBuf::from(root).join(install));
        // Chrome before Edge, each in every root.
        assert_eq!(
            candidates[0],
            at(r"D:\Apps", r"Google\Chrome\Application\chrome.exe")
        );
        for expected in [
            at(
                r"C:\Program Files (x86)",
                r"Google\Chrome\Application\chrome.exe",
            ),
            at(
                r"C:\Users\ada\AppData\Local",
                r"Google\Chrome\Application\chrome.exe",
            ),
            at(r"D:\Apps", r"Microsoft\Edge\Application\msedge.exe"),
            at(
                r"C:\Program Files (x86)",
                r"Microsoft\Edge\Application\msedge.exe",
            ),
        ] {
            assert!(candidates.contains(&expected), "{expected:?} missing");
        }
        // Without the variables the usual folders.
        let candidates = browser_candidates(DesktopPlatform::Windows, |_| None);
        assert_eq!(
            candidates[0],
            at(r"C:\Program Files", r"Google\Chrome\Application\chrome.exe")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_browser_is_found_on_the_path_in_order() {
        let dir = test_dir("found");
        let (first, second) = (dir.join("a"), dir.join("b"));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        make_executable(&second.join("google-chrome-stable"), "#!/bin/sh\n");
        make_executable(&first.join("brave"), "#!/bin/sh\n");
        // Not executable: passed over.
        fs::write(first.join("chromium"), "").unwrap();
        let path = std::env::join_paths([&first, &second]).unwrap();
        let candidates = browser_candidates(DesktopPlatform::Linux, |_| None);
        assert_eq!(
            find_browser(&candidates, Some(&path)),
            Some(second.join("google-chrome-stable"))
        );
    }

    #[test]
    fn pdf_arguments_print_headless_without_header_and_footer() {
        let args = pdf_arguments(
            "file:///tmp/md-viewer-pdf-1.html",
            Path::new("/tmp/out dir/a.pdf"),
            Path::new("/tmp/profile"),
        );
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        for expected in [
            "--headless=new",
            "--disable-gpu",
            "--no-pdf-header-footer",
            "--print-to-pdf-no-header",
            "--password-store=basic",
            "--user-data-dir=/tmp/profile",
            "--print-to-pdf=/tmp/out dir/a.pdf",
        ] {
            assert!(
                args.iter().any(|arg| arg == expected),
                "{expected} missing from {args:?}"
            );
        }
        // The page comes last, after every switch.
        assert_eq!(args.last().unwrap(), "file:///tmp/md-viewer-pdf-1.html");
    }

    #[cfg(unix)]
    #[test]
    fn without_a_browser_the_export_says_one_is_needed() {
        let dir = test_dir("nobrowser");
        let empty = dir.join("bin");
        fs::create_dir_all(&empty).unwrap();
        // A PATH with nothing on it finds no browser.
        let candidates = browser_candidates(DesktopPlatform::Linux, |_| None);
        let browser = find_browser(&candidates, Some(empty.as_os_str()));
        assert_eq!(browser, None);
        let out = dir.join("doc.pdf");
        let temp = dir.join("temp");
        fs::create_dir_all(&temp).unwrap();
        let error = export_pdf_via(
            &input("# T\n", &dir),
            &out,
            browser.as_deref(),
            PDF_TIMEOUT,
            &temp,
        )
        .unwrap_err();
        assert_eq!(error, NO_BROWSER_MESSAGE);
        assert!(error.contains("Chromium-based browser"));
        assert!(!out.exists());
        assert!(left_in(&temp).is_empty());
    }

    /// A fake browser that writes the page it was given, with the arguments,
    /// as its "PDF"; the export copies that to the output and removes its
    /// temp files.
    #[cfg(unix)]
    #[test]
    fn the_browser_prints_the_page_and_the_temp_files_go() {
        let dir = test_dir("fake");
        let browser = dir.join("chromium");
        make_executable(
            &browser,
            "#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in --print-to-pdf=*) out=\"${a#--print-to-pdf=}\";; file://*) page=\"${a#file://}\";; esac; done\n{ echo \"$@\"; cat \"$page\"; } > \"$out\"\n",
        );
        let out = dir.join("doc.pdf");
        let temp = dir.join("temp");
        fs::create_dir_all(&temp).unwrap();
        let doc = input("# Title\n\nSee [the guide](guide.md#setup).\n", &dir);
        let written = export_pdf_via(&doc, &out, Some(&browser), PDF_TIMEOUT, &temp).unwrap();
        assert_eq!(written, out);
        let printed = fs::read_to_string(&out).unwrap();
        assert!(printed.contains("--headless=new"), "{printed}");
        assert!(printed.contains("<h1 id=\"title\">"), "{printed}");
        // No print dialog in a PDF.
        assert!(!printed.contains("window.print()"), "{printed}");
        // The link leads to the document's folder, not the temp folder.
        assert!(
            printed.contains(&format!(
                "href=\"{}#setup\"",
                file_uri(&dir.join("guide.md"))
            )),
            "{printed}"
        );
        assert!(left_in(&temp).is_empty(), "{:?}", left_in(&temp));
    }

    #[cfg(unix)]
    #[test]
    fn a_browser_that_fails_or_hangs_leaves_the_output_alone() {
        let dir = test_dir("fails");
        let out = dir.join("doc.pdf");
        fs::write(&out, "earlier").unwrap();
        let temp = dir.join("temp");
        fs::create_dir_all(&temp).unwrap();
        let export = |browser: &Path, timeout| {
            export_pdf_via(&input("x\n", &dir), &out, Some(browser), timeout, &temp)
        };
        let failing = dir.join("failing");
        make_executable(&failing, "#!/bin/sh\nexit 3\n");
        let error = export(&failing, PDF_TIMEOUT).unwrap_err();
        assert!(error.contains("could not print"), "{error}");
        let silent = dir.join("silent");
        make_executable(&silent, "#!/bin/sh\nexit 0\n");
        let error = export(&silent, PDF_TIMEOUT).unwrap_err();
        assert!(error.contains("made no PDF"), "{error}");
        let hanging = dir.join("hanging");
        make_executable(&hanging, "#!/bin/sh\nexec sleep 30\n");
        let started = Instant::now();
        let error = export(&hanging, Duration::from_millis(300)).unwrap_err();
        assert!(error.contains("did not finish"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(fs::read_to_string(&out).unwrap(), "earlier");
        assert!(left_in(&temp).is_empty(), "{:?}", left_in(&temp));
    }

    #[test]
    fn the_print_page_opens_the_print_dialog() {
        let dir = test_dir("print");
        let page = write_print_page(&input("# T\n", &dir)).unwrap();
        assert!(page.starts_with(std::env::temp_dir()));
        let html = fs::read_to_string(&page).unwrap();
        assert!(html.contains("window.print()"), "{html}");
        fs::remove_file(page).unwrap();
    }

    #[test]
    fn old_print_pages_are_removed() {
        let dir = test_dir("old-pages");
        let old = dir.join(format!("{TEMP_PREFIX}print-1-2.html"));
        let other = dir.join("unrelated.html");
        fs::write(&old, "").unwrap();
        fs::write(&other, "").unwrap();
        remove_old_print_pages(&dir, Duration::from_secs(3600));
        assert!(old.exists(), "a fresh page stays");
        remove_old_print_pages(&dir, Duration::ZERO);
        assert!(!old.exists());
        assert!(other.exists());
    }

    #[test]
    fn the_paper_is_the_one_of_the_region() {
        let paper = |vars: &[(&str, &str)]| {
            paper_size(|name| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(paper(&[("LANG", "en_US.UTF-8")]), Some("letter"));
        assert_eq!(paper(&[("LANG", "de_DE.UTF-8")]), Some("A4"));
        assert_eq!(paper(&[("LANG", "de_DE@euro")]), Some("A4"));
        // English menus, German formats.
        let mixed = [("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8")];
        assert_eq!(paper(&mixed), Some("A4"));
        let chosen = [("LC_PAPER", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8")];
        assert_eq!(paper(&chosen), Some("letter"));
        // No region: the next setting decides, or the browser.
        let plain = [("LC_ALL", "C.UTF-8"), ("LANG", "fr_FR.UTF-8")];
        assert_eq!(paper(&plain), Some("A4"));
        assert_eq!(paper(&[("LANG", "C")]), None);
        assert_eq!(paper(&[]), None);

        let page = "<style>\n</style><p></style>".to_owned();
        assert_eq!(on_paper(page.clone(), None), page);
        assert_eq!(
            on_paper(page, Some("A4")),
            "<style>\n@page { size: A4; }\n</style><p></style>"
        );
    }

    #[test]
    fn the_pdf_is_named_after_the_document() {
        assert_eq!(default_pdf_name(Path::new("/a/notes.md")), "notes.pdf");
        assert_eq!(default_pdf_name(Path::new("")), "document.pdf");
    }

    /// A real browser: `MDV_PDF_SAMPLE=<file.md> MDV_PDF_OUT=<file.pdf>
    /// cargo test real_browser -- --ignored`, with `MDV_PDF_CODE_THEME` to
    /// print code in a bundled theme.
    #[test]
    #[ignore]
    fn real_browser_prints_a_pdf() {
        let sample = PathBuf::from(std::env::var_os("MDV_PDF_SAMPLE").expect("MDV_PDF_SAMPLE"));
        let out = PathBuf::from(std::env::var_os("MDV_PDF_OUT").expect("MDV_PDF_OUT"));
        let doc = ExportInput {
            markdown: fs::read_to_string(&sample).unwrap(),
            document_path: sample.canonicalize().unwrap(),
            title: "Sample".to_owned(),
            wikilinks: HashMap::new(),
            // `MDV_PDF_CODE_THEME` names a bundled theme to print code in.
            code_colours: std::env::var("MDV_PDF_CODE_THEME").ok().map(|name| {
                crate::export_html::CodeColours {
                    light: crate::export_html::ThemeSource::Bundled(name.clone()),
                    dark: crate::export_html::ThemeSource::Bundled(name),
                }
            }),
        };
        let browser = system_browser().expect("no browser");
        eprintln!("browser: {}", browser.display());
        let started = Instant::now();
        export_pdf(&doc, &out, Some(&browser), PDF_TIMEOUT).unwrap();
        eprintln!("printed in {:.1}s", started.elapsed().as_secs_f32());
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }
}
