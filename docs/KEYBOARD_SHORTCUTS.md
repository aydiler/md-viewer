# Keyboard Shortcuts

On a Mac, Cmd does what Ctrl does here (Ctrl works too, except where macOS takes it: use Cmd+↑ / ↓ for the headings). Ctrl+Tab stays Ctrl+Tab.

## Tab Management

| Shortcut | Action |
|----------|--------|
| Ctrl+T or + | New tab: pick a file from the list, or Ctrl+O there for the file dialog |
| Ctrl+Click or middle click on a file or link | Open it in a new tab |
| Ctrl+W | Close current tab |
| Ctrl+Tab | Next tab |
| Ctrl+Shift+Tab | Previous tab |
| Ctrl+1-9 | Switch to tab 1-9 |

## File Operations

| Shortcut | Action |
|----------|--------|
| Ctrl+P | Quick open: go to a file in the open folder by name, or a heading with `#` |
| Ctrl+O | Open files, each in a tab of its own (several can be picked) |
| Ctrl+E | Switch between Preview (read only) and Edit |
| Ctrl+S | Save an edit that could not be saved by itself |
| Ctrl+Shift+Enter | Open the active file in a text editor (`$VISUAL`, else the system's) |
| Ctrl+Shift+P | Print: open the document in the browser with its print dialog |
| F5 | Toggle file watching |
| Ctrl+Q | Quit application |

Edit shows the same page as Preview; only there a click changes the text.

## Writing Markdown

With a block open in Edit:

| Shortcut | Action |
|----------|--------|
| Ctrl+B | Bold: the selection or the word at the caret; again to undo it (with no block open, Ctrl+B adds a bookmark) |
| Ctrl+I | Italic |
| Ctrl+` | Inline code |
| Ctrl+K | Link: the address is selected, ready to type or paste over; a selected web address becomes the link's target |
| Enter in a list or quote | Starts the next item (numbers count on, a task starts unticked); on an empty item, ends the list |
| Tab / Shift+Tab in a list | Indents the item, or takes the indent back |
| / at the start of a line | Opens a menu of blocks: headings, lists, checkbox, quote, code, table, divider. Type to filter, ↑ / ↓ and Enter to pick, Esc to close |

In Edit, a click on a checkbox ticks it and saves the file.

## Editing

In Edit, click a paragraph, heading, list or other block to change its Markdown where it stands. The block a click would open has a thin frame. An empty document opens at once.

| Shortcut | Action |
|----------|--------|
| F2 | Edit the first block in view (from Preview too) |
| Esc or a click elsewhere | Close the block and save the file |
| ↑ on the first row / ↓ on the last | Go on to the block above / below |
| Drag over the page | Select text over several blocks, also out of an open one |
| Shift+Click, Shift+↑ / ↓ | Extend the selection (in an open block: from its first or last row on into the next) |
| Ctrl+A | The open block, again: the whole document |
| Delete, Ctrl+X, typing, Ctrl+V | Remove or replace what is selected |
| Ctrl+C | Copy it as Markdown |
| Ctrl+Z / Ctrl+Shift+Z (or Ctrl+Y) | With no block open, or nothing typed in it yet: undo / redo the last edit |
| Ctrl+S | Save an edit that could not be saved by itself |

## Selecting in Preview

| Shortcut | Action |
|----------|--------|
| Drag over the page | Select text, also over more than one screen |
| Double-click / triple-click | Select a word / a paragraph or line of code; dragged on, more of them |
| Shift+Click, Shift+↑ / ↓ | Extend the selection |
| Ctrl+A | The whole document |
| Ctrl+C | Copy the text as shown (in Edit: as Markdown) |
| Esc or a click | Drop the selection |

## Quick Open

| Shortcut | Action |
|----------|--------|
| Ctrl+P | Open the palette |
| ↑ / ↓ or Ctrl+P / Ctrl+N | Move the selection |
| Enter | Open the selected file (or heading) in the current tab |
| Ctrl+Enter | Open the selected file (or heading) in a new tab |
| Esc | Close the palette |

With nothing typed, the palette lists recent files (the one before the current document first), then the folder's files. A query that starts with `#` lists headings instead: the current document's first, then those of every file in the folder. The letters that matched are marked.

## Command Search

| Shortcut | Action |
|----------|--------|
| F1 | Find a command by name, and run it with Enter (again: close) |
| `>` in Quick Open | The same |

↑, ↓ and Esc work as in Quick Open. The command used last comes first.

## Navigation

| Shortcut | Action |
|----------|--------|
| Alt+Left | Back: to the previous document, or to where a jump within this one left, at the same place |
| Alt+Right | Forward |
| F7 | Go to the next change the last live reload marked |
| Shift+F7 | Go to the previous change |
| Ctrl+↓ | Go to the next heading |
| Ctrl+↑ | Go to the previous heading (inside a section: its own heading first) |
| Click link | Navigate in current tab (in a document read from the web, a link to another web `.md` / `.markdown` file or a `[[wikilink]]` too) |
| Ctrl+Click link | Open link in new tab (a link to a web `.md` / `.markdown` file too, read from the web) |
| Click a footnote reference | Go to the note (point at it to read it in place) |
| Click a note's number | Back to the reference |
| Ctrl+B | Bookmark the line at the top of the window (Navigate → Bookmarks and the outline list them) |

Navigate → Fold All Sections folds every heading's section (the top headings stay, the one you were reading under near the top); Navigate → Unfold All Sections opens them again.

Outline clicks, `#heading` links, Quick Open headings and footnote jumps are Back steps. A document you open again (or a tab restored at start) opens where you left it.

After a live reload, the count beside LIVE ("3 changes", or "2 of 3" while a change you went to is on screen) goes to the next change on a click, and a dot marks the outline headings whose text changed.

## Image View

Click an image or a diagram to open it enlarged. It opens as large as the window allows, up to its own size.

| Shortcut | Action |
|----------|--------|
| ← / → | Previous / next image of the document (wraps around) |
| Scroll / Ctrl++ / Ctrl+- | Zoom (a picture that opens taller than the window: scroll it; Ctrl+Scroll zooms) |
| Double-click | 100 % at the pointer, and back to fitted |
| Ctrl+0 | Fit to the window |
| ↑ / ↓, Page Up / Down, Space, Home / End | Scroll a picture that opens taller than the window |
| Drag | Pan a zoomed image |
| Esc or click outside | Close |

## Search

| Shortcut | Action |
|----------|--------|
| Ctrl+F | Open find bar (or refocus the input if already open) |
| Enter or ↓ | Jump to the next match in the current document |
| Shift+Enter or ↑ | Jump to the previous match in the current document |
| Esc | Close the find bar and clear highlights |
| Alt+C | Match case (the bar's **Aa** toggle) |
| Alt+W | Whole word (**ab**) |
| Alt+R | Regular expression (**.\***); an invalid pattern turns the field red |

The find bar also has on-screen `↑` and `↓` buttons next to the match count for mouse navigation.

## Search in Folder

| Shortcut | Action |
|----------|--------|
| Ctrl+Shift+F | Search every note of the open folder (again: close) |
| ↑ / ↓ or Ctrl+P / Ctrl+N | Move the selection |
| Enter | Open the selected match in the current tab, with the find bar on it |
| Ctrl+Enter | Open it in a new tab |
| Alt+C / Alt+W / Alt+R | Match case / whole word / regular expression, shared with the find bar |
| Esc | Close |

## View

| Shortcut | Action |
|----------|--------|
| Ctrl+D | Toggle dark/light mode |
| Ctrl+Shift+E | Toggle file explorer |
| Ctrl+Shift+O | Toggle outline sidebar |
| Ctrl+Shift+W | Page width: Normal, Wide, Full |
| Drag a sidebar's line | Its width (double-click: as wide as its longest entry; to the window's edge: close it) |
| Drag the band in the outline | Scroll the document |
| Click / double-click a heading in the outline | Go there / fold what is under it |
| F9 | Reading mode: only the page (F9 or Esc to leave) |
| Ctrl+, | Settings |
| Ctrl++ / Ctrl+= | Zoom in |
| Ctrl+- | Zoom out |
| Ctrl+0 | Reset zoom to 100% |
| ↑ / ↓ (when find bar is closed) | Scroll document up/down by line |
| Page Up / Page Down | Scroll document up/down by page |
| Space / Shift+Space | Scroll document down/up by page |
| Home / End | Go to the top / bottom of the document |
| Ctrl+Scroll | Zoom in/out with mouse wheel |
| Shift+Scroll over a wide table | Scroll the table horizontally |
