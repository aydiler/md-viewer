# Feature: `md-viewer <folder>` and `md-viewer -` (standard input)

**Status:** ✅ Complete
**Branch:** `feature/cli-folder-stdin` (PR #318)
**Date:** 2026-11-28
**Lines Changed:** `src/main.rs` +299 / -25 outside tests, +255 in tests; docs

## Summary

The command line took one optional file. A folder failed: `MarkdownApp::new`
handed it to `Tab::new`, which showed "Unable to open …", and
`initial_explorer_root` rooted the Explorer at the folder's *parent*. There
was no way to pipe Markdown in, which glow and Reader.md (`reader -`) both
support.

Now the argument is a `PATH`:

- **A folder** (`md-viewer .`, `md-viewer docs/`) becomes the Explorer root
  the way File → Open Folder… does: canonical path, Explorer shown, added to
  Recent Folders, and it wins over a closed folder (`explorer_closed`). Its
  README opens as the only tab; without one the welcome page shows. The
  previous session's tabs are not restored over it.
- **`-`** reads Markdown from standard input until EOF and shows it in a tab
  titled "stdin". Relative links and images resolve against the current
  directory. The tab is read-only, not watched, not added to Recent Files and
  not saved in the session. A terminal launch still detaches and gives the
  prompt back; the parent reads stdin and hands the text to the detached
  child through a pipe.
- A path that does not exist keeps today's error.

## Features

- [x] `StartupTarget` (`Session`, `File`, `Folder`, `Stdin`) replaces the
  `Option<PathBuf>` that `MarkdownApp::new` took; `startup_target` classifies
  the argument
- [x] Folder: Explorer root even after Close Folder, Explorer shown, Recent
  Folders, README (`folder_readme`) as the only tab and in Recent Files
- [x] `-`: `read_stdin_markdown` in `main` before the detach decision,
  `hand_off_markdown` to the detached child, `Tab::from_stdin`
- [x] Stdin tab: title "stdin", links and images against the cwd, Back
  returns to it after a link was followed, no Edit mode, no save, no reload,
  not watched, not in the session or Recent Files
- [x] The session's `active_tab` is counted among the saved tabs
  (`saved_tab_index`), so a stdin tab before it no longer shifts the
  selection after a restart
- [x] `--help`, README usage, CHANGELOG, ARCHITECTURE, LESSONS
- [x] Unit tests; E2E on Xvfb, including the terminal release under `script`

## Decisions

### Backing a tab with in-memory text: a pseudo path plus the text

`Tab` is keyed by `path` everywhere: link classification (`LinkCollector`)
and resolution (`resolve_link`) take the document's folder from it, images
from `base_uri`, and history, watching, the session, Recent Files, the
Explorer highlight and tab dedupe all compare it. Making it an
`Option<PathBuf>` would touch all of them, in a file three other branches
are editing.

Instead the stdin tab gets the pseudo path `<cwd>/<stdin>`. Its parent is the
current directory, so links and images work unchanged, and
it never exists on disk (`<` and `>` are not allowed in Windows file names,
and nobody names a file `<stdin>` elsewhere). The text itself is kept in
`Tab::stdin_markdown`:

- `Tab::new` is split into the file read and `Tab::with_content(path,
  content)`; `Tab::from_stdin(markdown, base_dir)` uses the latter.
- `is_stdin()` = the tab came from stdin *and* shows the pseudo path, so
  after a link click the tab is an ordinary file tab, and `load_file` puts
  the text back when Back or Forward returns to the pseudo path. Without the
  kept text, Back after following a link would fail with "No such file".
- The places that must not touch the disk check it explicitly instead of
  relying on the file not existing: `reload` (nothing to reload),
  `save_to_disk` (refuses, so no stray `<stdin>` file can appear),
  `set_edit_mode(true)` (no Edit mode), `get_open_tab_paths` via `has_file()`
  (not watched, not saved in the session), `title()` ("stdin").
- Edit mode is off for the stdin tab: the Preview|Edit toggle is not drawn,
  View → Edit Mode is disabled and Ctrl+E does nothing. Ctrl+S could only
  "save" to `<cwd>/<stdin>`, and the unsaved-changes marker would promise a
  save that cannot happen. Back from a file in Edit mode to the stdin text
  leaves Edit mode (`load_file` clears `is_editing`).

### Detaching with stdin: read in the parent, hand over through a pipe

`launched_from_terminal()` is true if *any* of stdin, stdout or stderr is a
terminal. For `cat x.md | md-viewer -` and `md-viewer - < x.md`, stdin is a
pipe or a file but stdout and stderr are the terminal, so this is a terminal
launch and md-viewer detaches, as for a file. That is kept on purpose (the
comment on `launched_from_terminal` says so, and
`dash_is_the_path_argument_and_detaches_like_a_file` pins it). But the
detached child was spawned with `Stdio::null()`, so it would have read an
empty document.

`main` therefore reads all of stdin first (`read_stdin_markdown`), then
decides about detaching. `spawn_detached_child` gives the child a piped stdin
and writes the text into it (`hand_off_markdown`); the child is started with
the same arguments (`- --no-detach`) and reads its stdin like any `-` launch.

The task suggested a private temp file (0600, deleted after reading). The
pipe does the same job with less: nothing is written to disk, there is
nothing to clean up if the child dies before reading, no hidden argument, no
permission code behind `cfg(unix)`. The cost is that `write_all` returns only
once the child has read all but what the pipe buffers (64 KiB on Linux); the
child reads stdin first thing in `main`, so the parent waits a few
milliseconds. Measured under `script`: 28 ms for the small document, 39 ms
for 964 KB. If the hand-off fails, the child is killed and reaped and the
parent runs in the foreground with the text it already has.

Reading in the parent also keeps the terminal case right: `md-viewer -` at a
prompt reads what is typed until Ctrl+D (a hint on stderr says so, with
Ctrl+Z, Enter on Windows), and only then detaches. A detached child must not
read a terminal the shell has taken back. Ctrl+C while the parent reads, or
while an upstream command still runs, ends md-viewer without a window, and a
read error is printed to the terminal (exit status 1).

### Smaller decisions

- **Empty stdin** opens an empty "stdin" tab, like an empty file. The welcome
  page would look as if `-` had been ignored.
- **The Explorer for stdin** stays as a launch without a path leaves it: on
  the saved folder, or empty after Close Folder (`startup_explorer_root`).
  The first version rooted it at the current directory, like a file there;
  piped from `~`, that scanned the home folder ten levels deep and saved it
  as the folder. The user chose to keep the saved folder (0.3.16 review).
  Relative links and images still resolve against the current directory.
- **The README** is `README.md` or `README.markdown` in any letter case,
  `.md` first; among names that differ only in case, byte order picks
  `README.md`, then `Readme.md`, then `readme.md`. A directory named
  `README.md` does not count. It is recorded in Recent Files, as a click on
  it in the Explorer would be; a failure to open it is shown in the error
  bar.
- **The folder** is recorded in Recent Folders (`push_recent_folder`), as
  File → Open Folder… does. `open_folder` itself is not called from `new`:
  `new` already sets the initial root, and a second `set_root` would start a
  second background scan.
- **Session**: `md-viewer -` saves an empty tab list when no other tab was
  opened, as `md-viewer file.md` replaces the session with that file. The
  stdin tab cannot be restored.

## Key Discoveries

### A detached child does not get the user's stdin

The detach code (devlog 034, #30) spawns the child with null stdio, which was
right while nothing read stdin. The child inherits the arguments, environment
and working directory, but anything it needs from stdin has to be read in the
parent and passed on before `spawn_detached_child`. Recorded in LESSONS.

### A stdin tab alone made the watcher "fail"

With the folder closed, `md-viewer -` has nothing to watch: no file tab, no
Explorer root. `start_watching_attempt` returns without a watcher, and
`check_file_changes`, which counted *any* open tab as something to watch,
retried three times and then showed "File watcher failed after 3 retries".
Found on Xvfb; the check now skips stdin tabs. A tab whose file was deleted,
with the folder closed, still triggers it, as before this branch.

### `-` needs no clap configuration

clap 4 takes a lone `-` as a positional value, also after `--` and among
flags; `child_args_with_no_detach` keeps it, so the child parses `- --no-detach`.
`./-` still names a file called `-`.

## Architecture

### New/Modified Structs

```rust
enum StartupTarget { Session, File(PathBuf), Folder(PathBuf), Stdin(String) }

struct Tab {
    // ...
    /// The Markdown of a tab opened from standard input, kept for Back.
    stdin_markdown: Option<String>,
}
```

### New Functions

| Function | Purpose |
|----------|---------|
| `startup_target()` | Classify the argument: none, `-`, a folder (canonical), anything else a file |
| `folder_readme()` | A folder's README, any case, `.md` before `.markdown` |
| `stdin_base_dir()` | The canonical current directory for the stdin document |
| `read_stdin_markdown()` / `read_markdown()` | Read stdin to EOF as lossy UTF-8, like a file |
| `hand_off_markdown()` | Write the text into the detached child's stdin pipe |
| `saved_tab_index()` | The active tab's index among the tabs the session saves |
| `Tab::with_content()` | `Tab::new` without the file read |
| `Tab::from_stdin()` | A read-only tab for stdin with the pseudo path `<base_dir>/<stdin>` |
| `Tab::is_stdin()` / `Tab::has_file()` | Whether the shown document is stdin / a file that exists |

Changed: `initial_explorer_root` takes `cli_folder` first, which wins over
`closed`; `spawn_detached_child(stdin_markdown)`;
`run_native_once(args, stdin_markdown)`; `MarkdownApp::new(cc, target,
watch)`; `get_open_tab_paths` filters with `Tab::has_file`;
`check_file_changes` does not count stdin tabs as watchable; the tab bar's
Preview|Edit toggle and View → Edit Mode are off for a stdin tab.

## Testing Notes

Unit tests (all in `src/main.rs`): `help_describes_folder_and_stdin_paths`,
`dash_is_the_path_argument_and_detaches_like_a_file`,
`startup_target_classifies_the_command_line_path`,
`folder_readme_is_found_in_any_case_md_first` (the case tie-break only on
Linux, where the file system is case sensitive),
`explorer_root_follows_a_cli_folder_even_after_close_folder`,
`stdin_tab_resolves_against_its_base_dir_and_stays_in_memory` (links, base
URI, read-only, Back and Forward), `saved_tab_index_counts_only_saved_tabs`,
`stdin_is_read_like_a_file`, and `stdin_hand_off_delivers_more_than_a_pipe_buffer`
(Unix: 280 KB through `hand_off_markdown` into `cat`).

E2E on Xvfb with isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME`, debug build:

| Launch | Seen |
|---|---|
| `md-viewer proj-readme` (relative), session held `a.md` | Explorer at the canonical folder, README the only tab; saved: Recent Folders and Recent Files updated |
| `md-viewer proj-noreadme/`, state with the folder closed and the Explorer hidden | Explorer shown at the folder, welcome page, `explorer_closed` false afterwards |
| `cat piped.md \| md-viewer --foreground -` in a folder with `docs/guide.md`, `img/logo.png` | Tab "stdin", image shown, outline; the link opens `docs/guide.md`; Back restores the piped text; find and zoom work; Ctrl+E does nothing, Edit Mode greyed out; saved session has no stdin tab and no stdin in Recent Files |
| `cat piped.md \| md-viewer -` under `script` | `script` returns after 28 ms; the detached child (own session, no tty) shows the document |
| `md-viewer - < big.md` (964 KB) under `script` | returns after 39 ms; find finds the last line and jumps to it |
| typed at the pty, then Ctrl+D | hint printed, the typed Markdown shown after Ctrl+D |
| `md-viewer --foreground - < /dev/null` | empty "stdin" tab |
| `md-viewer --foreground nope.md` | "Unable to open nope.md: No such file or directory", as before |
| `md-viewer proj-readme` under `script` | returns after 28 ms, README shown |
| `md-viewer -` with the folder closed in the saved state | Explorer stays closed; before the `check_file_changes` fix, "File watcher failed after 3 retries" after a few seconds, now no error |
| tabs `[stdin, big.md*, piped.md]`, quit | saved `[big.md, piped.md]`, active 0 (was 1, which restored `piped.md`) |

Seen on the way, the same when the document is opened as a file: the short
test document with an image shows a vertical scrollbar although it fits the
pane.

## Future Improvements

- [ ] Restore the session's tabs next to a stdin tab instead of replacing
  them, if `md-viewer -` turns out to be used mostly for quick looks.
- [ ] Accept several paths (`md-viewer a.md b.md docs/`).
- [ ] A "Save As…" for the stdin tab, which would also allow Edit mode.
- [ ] On Windows, `canonicalize` gives `\\?\C:\…` paths, so a folder opened
  from the command line appears in Recent Folders in that form, like every
  canonical tab path does today.
