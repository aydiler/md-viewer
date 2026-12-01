# Feature: Copy Path, Open in Editor and Reveal in Folder on a tab

**Status:** ✅ Complete
**Branch:** `feature/tab-path-actions`
**Date:** 2026-12-01

## Summary

One of the 2026-12-01 gap review's findings. md-viewer shows an agent's file,
but to change it or find it you went elsewhere: the tab's menu had only Close
and Close Others, and only the Explorer's rows could copy a path. A tab's
right-click menu now has Copy Path, Copy File URI, Open in Editor and Reveal in
Folder. File → Open in Editor (Ctrl+Shift+Enter) does the same for the active
tab. Standard input has no file, so its tab shows none of these, and the
menu entry is disabled for it.

## Key Discoveries

- **The system's "default app" for a `.md` file may be md-viewer itself.**
  `xdg-open` on the document would then open another viewer. On Linux the
  editor is the `text/plain` handler (`xdg-mime query default text/plain`),
  started with `gtk-launch`, and passed over when it is md-viewer's own
  desktop entry (`md-viewer.desktop`, the snap's `md-viewer_md-viewer.desktop`,
  the Flatpak's `io.github.aydiler.md-viewer.desktop`). `xdg-open` comes last.
  On macOS it is `open -t`, which always means the text editor; on Windows,
  Notepad.
- **`$VISUAL` often names a terminal editor.** Started from a window, with no
  terminal, `vim` or `nano` quits at once and nothing shows. A `$VISUAL`
  whose program is a known terminal editor (`TERMINAL_EDITORS`) is passed
  over; any other comes first, split into words as a shell would
  (`split_command_words`), so `code --wait` or a quoted path with spaces
  works.
- **A launcher's exit status is the only sign it failed.** `gtk-launch` with
  an unknown entry and `xdg-open` with no handler start fine and exit
  non-zero. `launch` waits for a launcher (`Launch::launcher`) and goes on to
  the next way when it fails; an editor started directly (`$VISUAL`,
  Notepad) counts once it has started, since it runs until it is closed.
  Explorer on Windows exits with 1 even when it worked, so it counts as an
  editor too.
- **The key event's own modifiers.** Ctrl+Shift+Enter is taken with
  `consume_key` before the shortcut block, which matches each event's
  modifiers (a chord xdotool releases within one frame still counts), and
  removes it, so the find bar's Shift+Enter, the editor's newline and Quick
  Open's Ctrl+Enter never see it.
- **Copy File URI percent-encodes now.** The Explorer's copy built
  `file://` + the path as is: a space or `#` made a broken URI, and a Windows
  path gave `file://C:\…`. Both menus use `desktop_launch::file_uri`.

## Architecture

- `src/desktop_launch.rs` (new): `DesktopPlatform`, `EditorEnv` (`$VISUAL`
  and the Linux `text/plain` handler; `from_system` reads them), `Launch`
  (a `Command` and whether it is a launcher), `editor_launches` and
  `reveal_launch` (pure, tested on every platform's commands without
  starting anything), `launch` (tries them in order, detached: `setsid` on
  Unix, no standard streams), `split_command_words`, `file_uri`.
- `MarkdownApp::launch_errors`: an mpsc channel; `open_in_editor` and
  `reveal_in_folder` run on a `desktop-launch` thread (`xdg-mime` is a
  process, and a launcher is waited for) and send a failure, which `ui()`
  shows in the error bar.
- `render_tab_bar`: `files` (each tab's path, none for stdin), the four
  entries after a separator, built only while the menu is open, so the file
  is checked (`exists`) then and not every frame; `TabPathAction` carries a
  click out of the closure.
- `MarkdownApp::active_file`: the active tab's file for the File menu and the
  shortcut.

## Testing

- `desktop_launch` tests: `$VISUAL` first with its arguments, a quoted
  program with spaces, terminal editors passed over, md-viewer's own entries
  skipped, each platform's editor and reveal command, shell word splitting,
  URI encoding, and `launch` going on past a missing program and a failing
  launcher (`false`, `true`; Unix only).
- Xvfb: the tab menu, Copy Path read back with `xclip`, Open in Editor with
  `VISUAL` set to a stub script that records its arguments, Reveal in Folder
  with `xdg-open` replaced on `PATH` by a stub.

## Future Improvements

- Reveal in Folder on Linux opens the folder without selecting the file;
  `org.freedesktop.FileManager1.ShowItems` over D-Bus would select it.
- Open in Editor could pass the line being read to editors that take one
  (`code --goto file:line`, `kate --line`).
