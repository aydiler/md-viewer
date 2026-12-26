//! Opening a document in another program: a text editor (Open in Editor)
//! or the file manager (Reveal in Folder), devlog 180.
//!
//! The commands are built by pure functions from an [`EditorEnv`] and a
//! [`DesktopPlatform`], so tests check them without starting anything;
//! [`launch`] runs them in order until one starts.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Which desktop the commands are built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopPlatform {
    Linux,
    MacOs,
    Windows,
}

impl DesktopPlatform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// What [`editor_launches`] reads from the environment: gathered by
/// [`EditorEnv::from_system`], filled by hand in tests.
#[derive(Clone, Debug, Default)]
pub struct EditorEnv {
    /// `$VISUAL`.
    pub visual: Option<String>,
    /// The desktop entry that opens `text/plain`
    /// (`xdg-mime query default text/plain`), on Linux.
    pub text_handler: Option<String>,
}

impl EditorEnv {
    /// Read `$VISUAL` and, on Linux, ask `xdg-mime` for the text editor.
    /// Starts a process, so it runs off the UI thread.
    pub fn from_system(platform: DesktopPlatform) -> Self {
        let visual = std::env::var("VISUAL")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let text_handler = if platform == DesktopPlatform::Linux {
            Command::new("xdg-mime")
                .args(["query", "default", "text/plain"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .filter(|handler| !handler.is_empty())
        } else {
            None
        };
        Self {
            visual,
            text_handler,
        }
    }
}

/// One way to open the document. A launcher (`gtk-launch`, `xdg-open`,
/// `open`) exits at once and says by its status whether it worked; an
/// editor started directly runs until it is closed, so only whether it
/// started counts.
#[derive(Debug)]
pub struct Launch {
    pub command: Command,
    pub launcher: bool,
}

impl Launch {
    fn editor(command: Command) -> Self {
        Self {
            command,
            launcher: false,
        }
    }

    fn launcher(command: Command) -> Self {
        Self {
            command,
            launcher: true,
        }
    }
}

/// Editors that need a terminal: started from a window with no terminal
/// they quit at once, so a `$VISUAL` naming one is passed over.
const TERMINAL_EDITORS: &[&str] = &[
    "vi",
    "vim",
    "nvim",
    "view",
    "nano",
    "pico",
    "micro",
    "hx",
    "helix",
    "kak",
    "ne",
    "joe",
    "mg",
    "ed",
    "ex",
    "emacs-nox",
];

/// Whether a desktop entry is md-viewer's own (the `.desktop` file, the
/// snap's `md-viewer_md-viewer.desktop`, the Flatpak's
/// `io.github.aydiler.md-viewer.desktop`): opening the document there would
/// open another viewer, not an editor.
fn is_own_desktop_entry(entry: &str) -> bool {
    entry.to_ascii_lowercase().contains("md-viewer")
}

/// The ways to open `path` in a text editor, in the order to try them:
/// `$VISUAL` unless it is a terminal editor, then the system's text editor
/// (`open -t` on macOS, Notepad on Windows, the `text/plain` handler through
/// `gtk-launch` on Linux unless that is md-viewer, then `xdg-open`).
pub fn editor_launches(path: &Path, env: &EditorEnv, platform: DesktopPlatform) -> Vec<Launch> {
    editor_launches_at(path, None, env, platform)
}

/// [`editor_launches`] at a line (devlog 186): `$VISUAL`, and on Linux the
/// `text/plain` handler started as its own program, are given the line in
/// their editor's syntax ([`line_arguments`]) when they are an editor this
/// knows; any other way opens the file without one.
pub fn editor_launches_at(
    path: &Path,
    line: Option<u32>,
    env: &EditorEnv,
    platform: DesktopPlatform,
) -> Vec<Launch> {
    let mut launches = Vec::new();
    if let Some(words) = env.visual.as_deref().and_then(split_command_words) {
        let program = program_stem(&words[0]);
        if !TERMINAL_EDITORS.contains(&program.as_str()) {
            let mut command = Command::new(&words[0]);
            command.args(&words[1..]);
            match line.and_then(|line| line_arguments(&program, path, line)) {
                Some(arguments) => command.args(arguments),
                None => command.arg(path),
            };
            launches.push(Launch::editor(command));
        }
    }
    if let (DesktopPlatform::Linux, Some(line)) = (platform, line) {
        // A desktop entry takes no line, so the handler's own program is
        // tried first; a missing program falls through to `gtk-launch`.
        if let Some((program, arguments)) = env
            .text_handler
            .as_deref()
            .and_then(desktop_entry_program)
            .and_then(|program| Some((program, line_arguments(program, path, line)?)))
        {
            let mut command = Command::new(program);
            command.args(arguments);
            launches.push(Launch::editor(command));
        }
    }
    match platform {
        DesktopPlatform::MacOs => {
            let mut command = Command::new("open");
            command.arg("-t").arg(path);
            launches.push(Launch::launcher(command));
        }
        DesktopPlatform::Windows => {
            let mut command = Command::new("notepad");
            command.arg(path);
            launches.push(Launch::editor(command));
        }
        DesktopPlatform::Linux => {
            if let Some(handler) = env
                .text_handler
                .as_deref()
                .filter(|handler| !is_own_desktop_entry(handler))
            {
                let mut command = Command::new("gtk-launch");
                command.arg(handler).arg(path);
                launches.push(Launch::launcher(command));
            }
            let mut command = Command::new("xdg-open");
            command.arg(path);
            launches.push(Launch::launcher(command));
        }
    }
    launches
}

/// The lower-case file stem of a program path: `/usr/bin/code` → `code`.
fn program_stem(program: &str) -> String {
    Path::new(program)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// The arguments that open `path` at `line` in the editor `program` (a file
/// stem), or `None` for an editor whose syntax this does not know.
pub fn line_arguments(program: &str, path: &Path, line: u32) -> Option<Vec<OsString>> {
    let at = |path: &Path| {
        let mut text = path.as_os_str().to_owned();
        text.push(format!(":{line}"));
        text
    };
    let plus = format!("+{line}");
    Some(match program {
        "code" | "code-insiders" | "codium" | "vscodium" | "code-oss" | "cursor" | "windsurf" => {
            vec!["-g".into(), at(path)]
        }
        "zed" | "zeditor" | "zedit" | "subl" | "sublime_text" => vec![at(path)],
        "kate" | "kwrite" => vec!["-l".into(), line.to_string().into(), path.into()],
        "gedit" | "gvim" | "emacs" | "emacsclient" => vec![plus.into(), path.into()],
        "idea" | "pycharm" | "clion" | "goland" | "webstorm" | "rustrover" | "phpstorm" => {
            vec!["--line".into(), line.to_string().into(), path.into()]
        }
        _ => return None,
    })
}

/// The program behind a known editor's desktop entry
/// (`org.kde.kate.desktop` → `kate`), for starting it at a line.
fn desktop_entry_program(entry: &str) -> Option<&'static str> {
    let entry = entry.to_ascii_lowercase();
    let name = entry.strip_suffix(".desktop").unwrap_or(&entry);
    let last = name.rsplit('.').next().unwrap_or(name);
    Some(match last {
        "kate" => "kate",
        "kwrite" => "kwrite",
        "gedit" => "gedit",
        "code" | "code-url-handler" => "code",
        "codium" | "vscodium" => "codium",
        "sublime_text" | "sublime-text" => "subl",
        "zed" => "zed",
        _ => return None,
    })
}

/// How to open `path` with the system's default program for it: an image,
/// a PDF, a folder (devlog 186).
pub fn default_app_launch(path: &Path, platform: DesktopPlatform) -> Launch {
    match platform {
        DesktopPlatform::MacOs => {
            let mut command = Command::new("open");
            command.arg(path);
            Launch::launcher(command)
        }
        // Explorer's exit status does not say whether it opened the file.
        DesktopPlatform::Windows => {
            let mut command = Command::new("explorer");
            command.arg(path);
            Launch::editor(command)
        }
        DesktopPlatform::Linux => {
            let mut command = Command::new("xdg-open");
            command.arg(path);
            Launch::launcher(command)
        }
    }
}

/// Extensions of files a text editor is the wrong program for.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif", "heic", "svg", "pdf",
    "zip", "gz", "tgz", "xz", "bz2", "zst", "7z", "rar", "tar", "jar", "exe", "dll", "so", "dylib",
    "bin", "o", "a", "class", "wasm", "mp3", "mp4", "m4a", "wav", "ogg", "flac", "mkv", "mov",
    "avi", "webm", "ttf", "otf", "woff", "woff2", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
    "odt", "ods", "odp", "sqlite", "db",
];

/// Whether a file of this name opens with its default program, not an
/// editor: a folder's name is judged by the caller.
pub fn has_binary_extension(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|ext| BINARY_EXTENSIONS.contains(&ext.as_str()))
}

/// Whether the start of a file reads as text: no NUL byte in its first
/// 8 KiB. A file that cannot be read counts as text, so the editor reports
/// the error.
pub fn looks_like_text(path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return true;
    };
    let mut head = Vec::with_capacity(8192);
    if file.take(8192).read_to_end(&mut head).is_err() {
        return true;
    }
    !head.contains(&0)
}

/// How to show `path` in the file manager: Finder selects it on macOS;
/// elsewhere the folder that holds it opens.
pub fn reveal_launch(path: &Path, platform: DesktopPlatform) -> Launch {
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    match platform {
        DesktopPlatform::MacOs => {
            let mut command = Command::new("open");
            command.arg("-R").arg(path);
            Launch::launcher(command)
        }
        // Explorer exits with status 1 even when it opened the folder.
        DesktopPlatform::Windows => {
            let mut command = Command::new("explorer");
            command.arg(folder);
            Launch::editor(command)
        }
        DesktopPlatform::Linux => {
            let mut command = Command::new("xdg-open");
            command.arg(folder);
            Launch::launcher(command)
        }
    }
}

/// Split a command line the way a POSIX shell splits words: blanks separate
/// them, single quotes keep everything, double quotes keep all but `\"` and
/// `\\`, and a backslash outside quotes keeps the next character. `None` for
/// no words or an unclosed quote.
pub fn split_command_words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\') => word.push(c),
                            c => {
                                word.push('\\');
                                word.push(c);
                            }
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(c) = chars.next() {
                    word.push(c);
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

/// Try `launches` in order, each detached (its own session on Unix, no
/// standard streams), until one starts: a launcher must also exit with
/// success. Blocks until then, and on an editor until it closes, so it runs
/// on a thread of its own. The error is the last one's.
pub fn launch(launches: Vec<Launch>) -> io::Result<()> {
    let mut last_error = io::Error::other("nothing to start");
    for Launch {
        mut command,
        launcher,
    } in launches
    {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        detach(&mut command);
        let program = command.get_program().to_string_lossy().into_owned();
        match command.spawn() {
            Ok(mut child) => match child.wait() {
                Ok(status) if launcher && !status.success() => {
                    last_error = io::Error::other(format!("{program} failed ({status})"));
                }
                _ => return Ok(()),
            },
            Err(error) => {
                last_error = io::Error::new(error.kind(), format!("{program}: {error}"));
            }
        }
    }
    Err(last_error)
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe; nothing else runs between fork
    // and exec.
    unsafe {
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
}

#[cfg(not(unix))]
fn detach(_command: &mut Command) {}

/// A `file://` URI for `path`: bytes other than letters, digits, `-._~/`
/// percent-encoded, and on Windows `\` turned to `/` with a `/` before the
/// drive letter.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.replace('\\', "/");
    // Windows' long form, for a path that has no other (devlog 286).
    let text = match text.strip_prefix("//?/") {
        Some(path) => path.replacen("UNC/", "//", 1),
        None => text,
    };
    // A share's server is the URI's host: `file://server/share`.
    let mut uri = String::from(match (text.starts_with("//"), text.starts_with('/')) {
        (true, _) => "file:",
        (_, true) => "file://",
        _ => "file:///",
    });
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(byte as char)
            }
            // The drive letter's colon stays readable: `file:///C:/x`.
            b':' if uri.len() == "file:///x".len() => uri.push(':'),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(launch: &Launch) -> Vec<String> {
        std::iter::once(launch.command.get_program())
            .chain(launch.command.get_args())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    fn all(launches: &[Launch]) -> Vec<Vec<String>> {
        launches.iter().map(argv).collect()
    }

    const DOC: &str = "/notes/my plan.md";

    #[test]
    fn visual_comes_first_with_its_arguments() {
        let env = EditorEnv {
            visual: Some("code --new-window --goto".into()),
            text_handler: Some("org.kde.kate.desktop".into()),
        };
        let launches = editor_launches(Path::new(DOC), &env, DesktopPlatform::Linux);
        assert_eq!(
            all(&launches),
            [
                vec!["code", "--new-window", "--goto", DOC],
                vec!["gtk-launch", "org.kde.kate.desktop", DOC],
                vec!["xdg-open", DOC],
            ]
        );
        assert!(!launches[0].launcher);
        assert!(launches[1].launcher && launches[2].launcher);
    }

    #[test]
    fn a_quoted_visual_keeps_its_spaces() {
        let env = EditorEnv {
            visual: Some(r#"'/opt/My Editor/bin/edit' -w"#.into()),
            text_handler: None,
        };
        let launches = editor_launches(Path::new(DOC), &env, DesktopPlatform::Linux);
        assert_eq!(argv(&launches[0]), ["/opt/My Editor/bin/edit", "-w", DOC]);
    }

    #[test]
    fn a_terminal_visual_is_passed_over() {
        for visual in ["vim", "/usr/bin/nvim -p", "nano"] {
            let env = EditorEnv {
                visual: Some(visual.into()),
                text_handler: None,
            };
            let launches = editor_launches(Path::new(DOC), &env, DesktopPlatform::Linux);
            assert_eq!(all(&launches), [vec!["xdg-open", DOC]], "{visual}");
        }
    }

    #[test]
    fn md_viewers_own_entry_is_skipped() {
        for handler in [
            "md-viewer.desktop",
            "md-viewer_md-viewer.desktop",
            "io.github.aydiler.md-viewer.desktop",
        ] {
            let env = EditorEnv {
                visual: None,
                text_handler: Some(handler.into()),
            };
            let launches = editor_launches(Path::new(DOC), &env, DesktopPlatform::Linux);
            assert_eq!(all(&launches), [vec!["xdg-open", DOC]], "{handler}");
        }
    }

    #[test]
    fn each_platform_has_its_text_editor() {
        let env = EditorEnv::default();
        assert_eq!(
            all(&editor_launches(
                Path::new(DOC),
                &env,
                DesktopPlatform::MacOs
            )),
            [vec!["open", "-t", DOC]]
        );
        let windows = editor_launches(Path::new(DOC), &env, DesktopPlatform::Windows);
        assert_eq!(all(&windows), [vec!["notepad", DOC]]);
        assert!(!windows[0].launcher, "Notepad runs until it is closed");
    }

    #[test]
    fn reveal_opens_the_folder_or_selects_the_file() {
        assert_eq!(
            argv(&reveal_launch(Path::new(DOC), DesktopPlatform::Linux)),
            ["xdg-open", "/notes"]
        );
        assert_eq!(
            argv(&reveal_launch(Path::new(DOC), DesktopPlatform::MacOs)),
            ["open", "-R", DOC]
        );
        assert_eq!(
            argv(&reveal_launch(Path::new("plan.md"), DesktopPlatform::Linux)),
            ["xdg-open", "."]
        );
    }

    #[test]
    fn a_line_goes_to_editors_that_take_one() {
        let file = Path::new("/src/main.rs");
        let cases: &[(&str, &[&str])] = &[
            ("code", &["code", "-g", "/src/main.rs:42"]),
            (
                "/opt/cursor/cursor --reuse-window",
                &[
                    "/opt/cursor/cursor",
                    "--reuse-window",
                    "-g",
                    "/src/main.rs:42",
                ],
            ),
            ("zed", &["zed", "/src/main.rs:42"]),
            ("subl -w", &["subl", "-w", "/src/main.rs:42"]),
            ("kate", &["kate", "-l", "42", "/src/main.rs"]),
            ("gedit", &["gedit", "+42", "/src/main.rs"]),
            ("idea", &["idea", "--line", "42", "/src/main.rs"]),
            // An editor whose syntax is not known opens the file, no line.
            ("mousepad", &["mousepad", "/src/main.rs"]),
        ];
        for (visual, want) in cases {
            let env = EditorEnv {
                visual: Some((*visual).into()),
                text_handler: None,
            };
            let launches = editor_launches_at(file, Some(42), &env, DesktopPlatform::Linux);
            assert_eq!(argv(&launches[0]), *want, "{visual}");
        }
        // No line: the plain launches, as Open in Editor makes them.
        let env = EditorEnv {
            visual: Some("code".into()),
            text_handler: None,
        };
        let launches = editor_launches_at(file, None, &env, DesktopPlatform::Linux);
        assert_eq!(argv(&launches[0]), ["code", "/src/main.rs"]);
    }

    #[test]
    fn a_known_text_handler_is_started_at_the_line_before_gtk_launch() {
        let file = Path::new("/src/main.rs");
        let env = EditorEnv {
            visual: None,
            text_handler: Some("org.kde.kate.desktop".into()),
        };
        assert_eq!(
            all(&editor_launches_at(
                file,
                Some(7),
                &env,
                DesktopPlatform::Linux
            )),
            [
                vec!["kate", "-l", "7", "/src/main.rs"],
                vec!["gtk-launch", "org.kde.kate.desktop", "/src/main.rs"],
                vec!["xdg-open", "/src/main.rs"],
            ]
        );
        // Without a line, or with a handler it does not know, gtk-launch first.
        assert_eq!(
            argv(&editor_launches_at(file, None, &env, DesktopPlatform::Linux)[0]),
            ["gtk-launch", "org.kde.kate.desktop", "/src/main.rs"]
        );
        let unknown = EditorEnv {
            visual: None,
            text_handler: Some("org.example.Pad.desktop".into()),
        };
        assert_eq!(
            argv(&editor_launches_at(file, Some(7), &unknown, DesktopPlatform::Linux)[0]),
            ["gtk-launch", "org.example.Pad.desktop", "/src/main.rs"]
        );
    }

    #[test]
    fn a_binary_file_opens_with_its_default_program() {
        assert!(has_binary_extension(Path::new("shot.PNG")));
        assert!(has_binary_extension(Path::new("a/report.pdf")));
        assert!(!has_binary_extension(Path::new("src/main.rs")));
        assert!(!has_binary_extension(Path::new("Makefile")));
        assert_eq!(
            argv(&default_app_launch(
                Path::new("/a/b.png"),
                DesktopPlatform::Linux
            )),
            ["xdg-open", "/a/b.png"]
        );
        assert_eq!(
            argv(&default_app_launch(
                Path::new("/a/b.png"),
                DesktopPlatform::MacOs
            )),
            ["open", "/a/b.png"]
        );
        let dir = std::env::temp_dir().join(format!("md-viewer-sniff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = dir.join("notes");
        let blob = dir.join("blob");
        std::fs::write(&text, "fn main() {}\n").unwrap();
        std::fs::write(&blob, [0x7f, b'E', b'L', b'F', 0, 0, 1]).unwrap();
        assert!(looks_like_text(&text));
        assert!(!looks_like_text(&blob));
        assert!(looks_like_text(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn command_words_split_like_a_shell() {
        assert_eq!(
            split_command_words("a  b\tc"),
            Some(vec!["a".into(), "b".into(), "c".into()])
        );
        assert_eq!(
            split_command_words(r#"x "a \"b\" c" 'd e' f\ g"#),
            Some(vec![
                "x".into(),
                r#"a "b" c"#.into(),
                "d e".into(),
                "f g".into()
            ])
        );
        assert_eq!(split_command_words(r#""""#), Some(vec![String::new()]));
        assert_eq!(split_command_words("  "), None);
        assert_eq!(split_command_words("'open"), None);
    }

    #[test]
    fn file_uris_are_percent_encoded() {
        assert_eq!(
            file_uri(Path::new("/a b/ü#1.md")),
            "file:///a%20b/%C3%BC%231.md"
        );
        assert_eq!(
            file_uri(Path::new(r"C:\Notes\x.md")),
            "file:///C:/Notes/x.md"
        );
        // Long names keep the long form; a link must not show it.
        assert_eq!(
            file_uri(Path::new(r"\\?\C:\My Notes\x.md")),
            "file:///C:/My%20Notes/x.md"
        );
        for share in [r"\\nas\notes\x.md", r"\\?\UNC\nas\notes\x.md"] {
            assert_eq!(file_uri(Path::new(share)), "file://nas/notes/x.md");
        }
    }

    /// `launch` goes on past a program that does not exist and a launcher
    /// that fails, and stops at the first that works.
    #[cfg(unix)]
    #[test]
    fn launch_tries_the_next_way_until_one_starts() {
        let missing = Launch::editor(Command::new("md-viewer-test-no-such-program"));
        let failing = Launch::launcher(Command::new("false"));
        assert!(launch(vec![missing, failing]).is_err());

        let missing = Launch::editor(Command::new("md-viewer-test-no-such-program"));
        let failing = Launch::launcher(Command::new("false"));
        let working = Launch::launcher(Command::new("true"));
        assert!(launch(vec![missing, failing, working]).is_ok());

        // An editor's exit status does not count: it ran.
        assert!(launch(vec![Launch::editor(Command::new("false"))]).is_ok());
    }
}
