# md-viewer

[![Crates.io](https://img.shields.io/crates/v/md-viewer.svg)](https://crates.io/crates/md-viewer)
[![AUR](https://img.shields.io/aur/version/md-viewer-git)](https://aur.archlinux.org/packages/md-viewer-git)
[![Snap](https://img.shields.io/badge/snap-md--viewer-blue?logo=snapcraft)](https://snapcraft.io/md-viewer)
[![License: GPL v3 or later](https://img.shields.io/badge/License-GPLv3%2B-blue.svg)](LICENSE)
[![GitHub stars](https://img.shields.io/github/stars/aydiler/md-viewer)](https://github.com/aydiler/md-viewer/stargazers)

A fast Markdown viewer and editor for Linux, Windows and macOS. It shows a file the way it is meant to be read, with diagrams, formulas and highlighted code, and lets you change it right there on the page. A native program, written in Rust with egui.

![md-viewer showing a plan with a diagram and a table, the folder's files on the left and the outline on the right](screenshots/dark-mode.png)

**Install** on Linux or a Mac with Apple Silicon: `curl -fsSL https://raw.githubusercontent.com/aydiler/md-viewer/main/scripts/install.sh | sh`

[Windows, Snap, AUR, Cargo and more](#installation)

## Features

### Edit on the page
- **Preview and Edit** - One page for both. In Preview you only read. In Edit (Ctrl+E) a click opens a paragraph, heading, list, quote, table or code block as Markdown where it stands. Esc or a click elsewhere closes it and saves the file
- **Quick formatting** - Ctrl+B, Ctrl+I and Ctrl+K for bold, italic and links; lists and quotes continue on Enter; `/` at the start of a line opens a menu of headings, lists, tables and more
- **More than one paragraph** - Select over several paragraphs, lists or tables to delete, cut, copy or replace them; Ctrl+Z undoes
- **Checkboxes** - A click on a task ticks it in the file

*A click opens a paragraph for editing where it stands; `/` offers what to insert*

![A paragraph being edited in the page, with the insert menu](screenshots/edit-in-place.png)

### Follow a file while it changes
- **Live reload** - When another program saves the file, the page updates and the text you are reading stays where it is
- **Changes marked** - A bar stands beside what changed, dots show it in the outline and on tabs in the background, and F7 goes from change to change
- **Merged with other programs** - A paragraph you edit while another program changes the file is merged with its version when you leave it; md-viewer asks only when both changed the same sentence

*Another program saved the file: green bars mark what changed, green dots the headings above it, and a click on "3 changes" goes from one to the next*

![Three changes marked after a live reload](screenshots/changes.png)

### Everything Markdown can hold
- **GitHub Flavored Markdown** - Tables, task lists, alerts, emoji shortcodes such as `:pushpin:`, and the HTML that READMEs use
- **Footnotes beside the text** - Next to the line that refers to them where the window has room, else at the end
- **LaTeX math** - Inline `$…$` and display `$$…$$` formulas, set on the line of the text around them
- **Mermaid diagrams** - Flowcharts, sequence diagrams and more, drawn without a browser in the colours of the theme; a click enlarges them
- **Syntax highlighting** - More than 150 languages and file types, among them Python, Rust, TypeScript, Go, Java, C++, SQL, TOML and Dockerfile, with code themes of your choice and line numbers if you want them
- **Tables** - Columns share the width and wrap their text; drag a divider to change them, and a table that needs more room scrolls sideways
- **Images** - PNG, JPEG, GIF, WebP and SVG, from disk or the web; pictures from the web can be set to ask first or be blocked
- **Front matter** - A leading `---` block shows as a table
- **Right-to-left text** - Arabic, Hebrew and other right-to-left scripts are right-aligned, and lines that mix directions read in the correct order
- **Other scripts** - Your system's fonts are used for Chinese, Japanese, Korean and other non-Latin text; an emoji font is included

*Formulas, highlighted code and tables on one page*

![A page with formulas, a highlighted Python function and a table](screenshots/math-rendering.png)

*Footnotes a document has (`[^1]` in Markdown) stand beside the line they belong to*

![A text with two numbered footnotes beside it](screenshots/footnotes.png)

*Arabic and Hebrew blocks are right-aligned, list markers move to the right, and Latin words inside them keep their place*

![Right-to-left headings, paragraphs and lists](screenshots/rtl.png)

### Find your way
- **Outline** - The headings on the right show which part is on screen; drag the marked band to scroll, click a heading to go there, double-click to fold it
- **File explorer** - The Markdown files of a folder on the left, sorted by name or date
- **Tabs** - Several documents in one window, each with its own Back and Forward (Alt+Left / Alt+Right)
- **Quick Open (Ctrl+P)** - Go to a file by a few letters of its name, or type `#` to go to a heading in any file of the folder
- **Command search (F1)** - Run anything the menus do by typing a few letters of its name
- **Search** - In the document (Ctrl+F) or in the whole folder (Ctrl+Shift+F), with match case, whole word and regular expressions
- **Linked notes** - `[[note]]`, `[[note|label]]` and `[[note#Heading]]` work as in Obsidian and Foam. Point at a link to preview the note; the outline lists the notes that link to this one
- **Folds and bookmarks** - Fold sections under their heading, and bookmark a line (Ctrl+B while nothing is open for editing)

*F1 finds a command by its name*

![The command search with the two commands that match "export"](screenshots/commands.png)

### Make it yours
- **Four looks** - Folio (set in a book face, the one you start with), Slate (bold headings), Paper (serif headings) and Forest (green), each in light and dark; light or dark can follow the system
- **Page width** - Normal, Wide or Full (Ctrl+Shift+W)
- **Reading mode (F9)** - Hides everything but the page
- **Settings (Ctrl+,)** - Fonts, text and formula size, your own colours, code themes and more, in one window
- **Zoom** - 50% to 300% (Ctrl++ / Ctrl+- or Ctrl+Scroll)

*The four looks: Folio, Slate, Paper and Forest, here two in dark and two in light; each has both*

![The same document in the four looks](screenshots/looks.png)

### In and out
- **Export and print** - As HTML or PDF, or straight to the print dialog (PDF needs a Chromium-based browser on the computer)
- **From the web** - File → Open URL… opens a README on GitHub, a gist or any Markdown file by its address
- **From other programs** - `some-command | md-viewer -` shows Markdown piped in; files dropped onto the window open (not in a Wayland session yet)
- **Claude Code links** - Click a Markdown file in a Claude Code reply to open it here ([how to set it up](#use-with-claude-code), Linux)
- **Picks up where you left off** - Open tabs, your place in each document, folds and settings are kept

## Keyboard Shortcuts

The ones to know; [all of them are here](docs/KEYBOARD_SHORTCUTS.md).

| Shortcut | Action |
|----------|--------|
| F1 | Find a command by its name |
| Ctrl+P | Go to a file, or with `#` to a heading |
| Ctrl+T | New tab: pick a file from the list |
| Ctrl+O | Open files with the file dialog |
| Ctrl+Click on a link or file | Open it in a new tab |
| Ctrl+W / Ctrl+Tab | Close the tab / next tab |
| Ctrl+E | Switch between Preview and Edit |
| F2 | Edit the first block in view |
| Ctrl+F / Ctrl+Shift+F | Search the document / the folder |
| Alt+Left / Alt+Right | Back / Forward |
| Ctrl+↑ / Ctrl+↓ | Previous / next heading |
| F7 | Next change after a live reload |
| Ctrl+Shift+E / Ctrl+Shift+O | Show or hide the explorer / the outline |
| F9 | Reading mode |
| Ctrl+D | Light or dark |
| Ctrl+, | Settings |

## Installation

### Quick Install (Linux / macOS) — recommended

Downloads the prebuilt binary for your platform, verifies its SHA256, and installs the binary to `~/.local/bin` plus bundled third-party notices under `~/.local/share/licenses/md-viewer`. No compilation, takes seconds.

```bash
curl -fsSL https://raw.githubusercontent.com/aydiler/md-viewer/main/scripts/install.sh | sh
```

Supports Linux x86_64 and macOS arm64 (Apple Silicon). Set `INSTALL_DIR=/usr/local/bin` to install elsewhere. Intel Macs need to build from source via `cargo install md-viewer`.

On Linux, **Open File** and **Open Folder** need either a working XDG Desktop
Portal FileChooser (plus the `gdbus` command used to detect it), or Python 3
with Tkinter for the fallback dialog. You can check the fallback with
`python3 -c 'import tkinter'`. Common Tkinter package names are `python3-tk` on
Debian/Ubuntu, `python3-tkinter` on Fedora/RHEL, and `python` plus `tk` on Arch.

> **macOS Gatekeeper note:** binaries are not yet signed/notarized. If macOS refuses to run the app, run:
> `xattr -d com.apple.quarantine ~/.local/bin/md-viewer`

### Snap Store

```bash
sudo snap install md-viewer
```

Auto-updates via snapd.

### Arch Linux (AUR)

```bash
yay -S md-viewer-bin    # prebuilt release binary
yay -S md-viewer-git    # builds from the latest main commit
```

`md-viewer-bin` installs the binary from the latest GitHub release. `md-viewer-git` builds the latest `main` commit (rolling). Both update with your normal system update.

### .deb, .rpm and AppImage

Releases after 0.3.22 also carry a `.deb` for Debian and Ubuntu, an `.rpm` for Fedora and other RPM systems, and an AppImage that runs without installing. Download them from the [latest release](https://github.com/aydiler/md-viewer/releases/latest).

### Windows

Download `md-viewer-<version>-windows-x86_64.zip` from the [latest release](https://github.com/aydiler/md-viewer/releases/latest), extract `md-viewer.exe`, and run it. Verify the included `.sha256` if you'd like.

### Cargo (crates.io) — slower, builds from source

```bash
cargo install md-viewer
```

Compiles on your computer. Update with `cargo install --force md-viewer`. Requires the system dependencies listed below.

This build has no right-to-left layout: right-to-left blocks are still right-aligned, but their text appears in typed order, and clicks on links inside them can miss. The layout fix lives in a patched copy of epaint (from the not-yet-merged emilk/egui#8822), and `cargo install` builds against the stock epaint from crates.io. Every other channel includes it.

### From Source

```bash
git clone https://github.com/aydiler/md-viewer
cd md-viewer
cargo build --release
make install     # installs to ~/.local/bin (optional)
make uninstall   # removes the local installation
```

### System Dependencies (Arch Linux)

Only needed for `cargo install` / building from source:

```bash
sudo pacman -S --needed \
    base-devel clang pkg-config \
    libxcb libxkbcommon fontconfig zenity \
    xdg-desktop-portal xdg-desktop-portal-gtk \
    python tk
```

## Usage

```bash
# Open a file and return the terminal prompt (live reload is enabled by default)
md-viewer README.md

# Keep the viewer attached to the terminal for debugging/logs
md-viewer --foreground README.md

# Disable live reload
md-viewer README.md --no-watch

# Open several files; they go to the window that is open already, if any
md-viewer notes.md plan.md

# Open a window of its own
md-viewer --new-window notes.md

# Open a folder in the file explorer, with its README if it has one
md-viewer docs/

# Open a Markdown file from the web
md-viewer https://github.com/aydiler/md-viewer/blob/main/README.md

# Show Markdown from standard input; links and images resolve against the current directory
git show HEAD:README.md | md-viewer -
md-viewer - < notes.md
```

Run `md-viewer` with no path to start where the last session left off, or on the welcome page, then choose Open File, Open Folder, or a recent document. The `+` button and Ctrl+T list the folder's files, and Ctrl+O opens the file dialog; each file gets a tab of its own. File → Open Folder… chooses the folder the explorer shows.

A folder on the command line becomes the file explorer's root, like File → Open Folder…, and its `README.md` (or `README.markdown`, any letter case) opens as the only tab. `-` reads Markdown until the end of standard input and shows it in a read-only tab named "stdin"; it is not watched, not added to the recent files and not reopened at the next start.

When launched from a terminal, `md-viewer` detaches by default so the shell prompt is available while the window stays open; with `-`, it reads standard input first. Use `--foreground` when you want terminal logs or blocking process behavior.

### Use with Claude Code

On Linux, a click on a Markdown file or a folder in a [Claude Code](https://code.claude.com) reply can open md-viewer instead of the pane inside the terminal. In Claude Code, type:

```
/plugin install md-links --marketplace aydiler/md-viewer
```

It needs `md-viewer` on your `PATH` and Claude Code's fullscreen view. [What a click opens, and the limits](https://github.com/aydiler/md-viewer/blob/main/integrations/claude-code/README.md)

## Technical Details

- **Binary size**: ~53 MB on Linux (~25 MB as the release `.tar.gz`); includes syntax highlighting, the mermaid renderer, math rendering, image support, X11 and Wayland. The snap is a ~90 MB download.
- **Rendering**: only the visible part of the document is painted each frame
- **Memory**: Uses mimalloc for improved allocation performance
- **Platform**: Linux (X11 and Wayland, glow/OpenGL backend), Windows x86_64, macOS arm64

### Built With

- [eframe/egui](https://github.com/emilk/egui) - Immediate mode GUI framework
- [egui_commonmark](https://github.com/lampsitter/egui_commonmark) - Markdown rendering (vendored fork with typography, math, and alignment improvements)
- [emojis](https://crates.io/crates/emojis) - GitHub/gemoji shortcode lookup data (`(MIT OR Apache-2.0) AND Unicode-3.0`; see `THIRD_PARTY_NOTICES`)
- [typst](https://github.com/typst/typst) + [mitex](https://github.com/mitex-rs/mitex) - LaTeX math rendering (LaTeX → typst → rasterized inline)
- [merman](https://github.com/Latias94/merman) - Mermaid diagram rendering
- [syntect](https://github.com/trishume/syntect) + [two-face](https://codeberg.org/CosmicHarper/two-face) - Syntax highlighting, with the language definitions of [bat](https://github.com/sharkdp/bat) (see `THIRD_PARTY_NOTICES`)
- [notify](https://github.com/notify-rs/notify) - File watching
- [rfd](https://github.com/PolyMeilex/rfd) - Native file dialogs

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Contributions need the short [contributor agreement](CLA.md).

## License

Copyright (C) 2024-2026 Ahmet Diler and contributors

md-viewer is free software under the [GNU General Public License](LICENSE), version 3 or (at your option) any later version. It comes without any warranty.

Versions up to 0.3.22, and the code published before this change, stay available under the MIT license. The libraries in `crates/` keep their own licenses (MIT or Apache-2.0). `THIRD_PARTY_NOTICES` has the notices of the earlier code and of the parts made by others.
