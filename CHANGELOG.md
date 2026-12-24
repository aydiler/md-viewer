# Changelog

All notable changes to markdown-viewer will be documented in this file.

## [Unreleased]

### Changed
- **Review what an AI agent or another program changed.** When an open file changes on disk, Review in the top bar (or F8) shows each change with its old and new text. Keep it, or put the old text back: the file is written, and Ctrl+Z reverses it. Several saves in a row become one review, and your own edits are left out.
- **Comment on a document for your AI.** Select text in the preview and press Ctrl+M (or the Comment button beside it), and write what should be different; with nothing selected the comment is on the whole document. Copy for AI puts all comments on the clipboard as one message with the file, the lines and the quoted text, ready to paste into a chat. The comments stay out of the file, follow the text while it changes and are kept when md-viewer closes. Once the AI has changed a line you commented on, that comment is marked and not sent again. Ctrl+Shift+M shows the list.
- **See what your AI remembers.** AI Memory, at the bottom of the file explorer, gathers the files an AI reads before it works in the open folder: the instructions for the project and for all projects (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, rules, Copilot instructions and the files they import) and the notes Claude Code wrote for itself. Most of them lie in hidden folders. Click one to read and correct it like any document. An empty file, and a notes index too long to be read whole, are pointed out.
- **Send comments to Claude Code (trial).** With md-viewer added to Claude Code (`claude mcp add md-viewer -- md-viewer --agent-link`), the comments panel has a Send to AI button. Tell Claude Code "read my comments": it changes the file, and its answer appears at each comment.
- **Settings in one window** (View → Settings…, Ctrl+,): theme and colors, page width, fonts and formulas, code blocks, and how files open. The View menu keeps what changes from day to day. The Colors and Fonts dialogs are part of it.
- "Linked from" shows only when a note links to the document, and leaves the outline its room otherwise.
- **A new look, Folio** (View → Theme): the page is a sheet with round corners in a warm frame, set in the book face Literata, with blue links. In light and dark. A font you picked yourself stays.
- **Find any command by typing (F1).** A few letters ("pdf", "dark", "fold") find what the menus and settings do, with its shortcut beside it, and Enter runs it. In Quick Open, `>` leads there too. Only what works right now is listed.
- Quick Open takes the file for what you typed when Enter follows very quickly; it took the one found before.
- **Comments stand beside the text.** In a window with room for it, each comment and its AI answer is in the margin next to the text it is about, instead of in the list below the document. Notes make room for each other; click one to bring it to its text. The list stays for narrow windows, Edit and Split mode, and for more comments than fit.
- **Commented text that changed stays marked.** What stands there now is green and underlined, like the comment's "Changed" badge. Before, its colour went away just when there was something to compare.
- **Diagrams in the theme's colours, every kind.** Pie charts, git graphs, timelines, mind maps, kanban boards, bar, radar, Sankey and Gantt charts and tree maps use one row of colours that colour-blind readers can tell apart, starting near the theme's accent. Git graphs show their branch names and connections and kanban boards their text, which were black on black, and block diagrams are no longer black boxes. Class diagrams show the lines and arrowheads between their classes, which were missing. The same holds for exported pages, where requirement diagrams had no text. A diagram with its own `themeVariables` keeps them.
- Windows below 900 points show one sidebar, below 600 none until you open one. Split counts both panes: one sidebar below 1200, none below 900.
- A comment beside the text is edited where it stands, and one marked Changed says what the text was. With the comments closed, their count in the top bar is a button. The bars beside commented text stand left of it, where those of changes are.
- Table cells that wrap and hold a link follow their column's alignment. Links in them, and in right-to-left text, can be reached with Tab.
- **The page is as wide as its text.** Drag its left or right edge and both move; a double-click brings the normal width back, and dragged all the way out it fills the room. In Folio the sheet stands in the middle with the same margin on both sides instead of filling what the sidebars leave, and comments stand beside it.
- **A new comment is written beside the text**, where it will stand, instead of in a box over it. The other comments make room, and the box stays in view while you scroll. In a narrow window and in Edit and Split it is still a box over the text.
- **A page without a box.** The text, the side lists and the bars share one ground, the lists are quieter and mark the current row in bold. The title is larger, and pictures, diagrams and tables that need more room than the text reach past it on both sides. Settings → Appearance → Page → Framed brings the former page back.
- **Footnotes stand beside the text**, next to the line that refers to them, in a window with room for it. Point at one to see where it belongs; its links work there. Wide tables and diagrams keep their room, and the notes make way. They stay at the end of the document too, and Settings → Text has a switch for it.
- **Sharp diagrams.** A diagram is drawn at the size it has on the page, and again for each zoom step in the enlarged view, instead of being shrunk from a larger picture. Its small letters are clear, and thin lines no longer go missing.
- **The enlarged view shows the whole picture.** A wide diagram or image opens fitted to the window instead of cut off at the sides, and the view takes the whole window. A double-click shows it in its own size where you point, another the whole again; Ctrl+0 does too. A diagram taller than the window opens at a readable size, and the wheel and the arrow and page keys scroll it; Ctrl+wheel zooms.
- The words after a link in a heading stand on its line, and rows with a link are as high as the others.
- Headings of the second to fourth level are a little larger, so each level can be told from the next.
- **Comments stand at their lines**, also several close together: each starts with what it says, and Edit and Delete appear when you point at it. Before, a row with the line number pushed the next ones down.
- A short line sets the footnotes a text ends with apart from it. Tables that need more room than the text end where wide pictures do, and the scroll bar fades while you read.
- A table keeps filling its width after a change of theme or font.
- Words in Markdown tables are no longer cut in two while the columns have room for them.
- Fractions in running text are 20 % larger, in the HTML and PDF export too. Those in a formula of their own stay as they are.
- The description of a picture, or any other tooltip, closes when Quick Open, the folder search or the question about unsaved edits opens over it.
- **Tables and italics in Folio.** Tables have a fine line under each row instead of a frame around every cell, and italic text is set in Literata's own italic instead of slanted letters.
- Table cells that wrap follow their column's `:---:` or `---:` alignment in every row; they stayed at the left. The heads of HTML tables are bold like those of Markdown tables.
- **A calmer page.** The page is a surface of its own, lighter than the bars and panels around it, in every look. Quotes, notes, formulas and code in lists keep the same distance from the text as everything else, and the smallest heading is quieter.
- **Page width: Normal, Wide or Full** (View → Page Width; Ctrl+Shift+W goes through them). Wide is for large screens, where full lines are too long to read. It replaces Full Width; who had that on keeps Full.
- **Reading mode (F9)** hides everything but the page. F9 or Esc brings it back.
- Mermaid diagrams take the look's own colour instead of purple and yellow. Colours a diagram names itself stay.
- **One window for your files (Linux and macOS).** A file opened from the file manager or the terminal gets a tab in the window that is open already, and the window comes to the front. `--new-window` or View → Open Files in This Window (off) gives it a window of its own again. Several files can be given at once. The desktop entry changed for this (`%F`, `StartupNotify=true`).
- **New tabs are easy to open.** The + button and Ctrl+T list the folder's files, and the one you pick gets a tab of its own. The file dialog takes several files at once. In the file explorer, a middle click opens a file in a new tab (it closed the file's tab before), and so does the new entry in the right-click menu.
- **Tidier text.** `<kbd>`, `<mark>`, `<br>`, `<sub>`, `<sup>`, `<b>` and similar tags inside a line are shown as what they mean. Tables follow their `:---:` and `---:` alignment and have a bold header. Links and inline code stand on the line of the text around them, inline code no longer covers the spaces beside it, a row never ends with an opening bracket, and rows are filled up to the edge. Arrows and similar signs come from a plain font (Noto Sans Math, where it is installed). Nested lists are indented evenly.
- **Ctrl+wheel zooms gently.** A notch is 10 to 20 %; it jumped from 100 % to 223 %. The zoom moves in steps of 5 %, so it does not stay at 98 %.
- Folder trees in code blocks (`├──`, `│`) have unbroken lines. "Linked from" shows a line as it reads, without Markdown signs. The open tab stays in view when the window gets narrower.
- **Easier to read and to use without a mouse.** Every link, image, button and fold arrow shows a frame when it has the keyboard, and Tab reaches the divider in Split mode, which ← and → then move. The titles of alerts (Note, Tip, Warning …) and the search match you are at stand out more. A long error message wraps instead of running out of the window, and long names in the side panels, tabs and recent files end in "…" with the whole name on hover.
- **Tidier menus and dialogs.** Colors, Fonts and Open URL open in the middle of the window and return there when it changes size. Save and Open are the coloured button, and Don't Save stands apart from Save and Cancel. A menu higher than the window scrolls instead of being cut off, and ticks no longer shift the words. In the file list only the document you are reading is highlighted; files open in other tabs have a dot. The start page is calmer.
- **Exported pages are easier to read.** In a browser set to dark, code in an exported page mixed the light and the dark theme's colours, and some words were almost invisible. Each now has its own. Links are underlined, checkboxes no longer have a bullet beside them, and wide code blocks and formulas can be scrolled with the keyboard.
- **Unsaved changes say so.** The amber dot in the top bar now reads "Unsaved", and the file list no longer flashes when md-viewer itself saves.
- **Edit right in the preview.** Click a paragraph, heading, list, quote, table or code block and it opens as Markdown where it stands, while the rest of the document stays as it is. Esc or a click elsewhere closes it and saves the file; only that block's part of the file changes. ↑ on its first row and ↓ on its last go on to the block above or below, F2 opens the first block in view, and Ctrl+Z / Ctrl+Shift+Z in Preview undo and redo such edits. Selecting text and clicking links work as before. View → Click to Edit turns it off. A file that changed on disk in the meantime is not overwritten: your edit stays unsaved until you press Ctrl+S. A code block keeps its colours and its place while you edit it.
- **The editor shows Markdown's structure.** Headings are larger, bold and italic text look it, links and code stand out, and the signs around them step back; every character of the file stays visible. Typing in a very large document got faster too: in a 3 MB file a key takes about half the time it did.
- **The editor opens at the top of a document with front matter.** Its first `---` was scrolled out of view.
- **Write Markdown faster.** In Edit and Split mode Ctrl+B, Ctrl+I and `` Ctrl+` `` make the selection or the word at the caret bold, italic or code (again to undo it), and Ctrl+K makes it a link. Enter continues a list, a checklist or a quote and ends it on an empty item; Tab and Shift+Tab indent list items. A `/` at the start of a line opens a menu of headings, lists, checkbox, quote, code block, table and divider. In Preview, Ctrl+B still adds a bookmark.
- **Tick checkboxes in the preview.** A click on a task's checkbox changes the file: at once in Preview, and as an unsaved edit in Split mode. A file that changed on disk in the meantime is left alone.
- **A click below a short text puts the caret in the editor.** The empty space under the last lines took no click.
- **Saving keeps symbolic links and permissions.** Saving a document opened through a symbolic link replaced the link with a file, and a saved file got default permissions.
- **A new look.** md-viewer now has one top bar, with the menus, the tabs, the document's folder and the Preview / Edit / Split switch in one row, calm colours in light and dark, and its own icons in place of symbols and emoji. View → Theme offers three looks, each in light and dark: Slate, the default, with cool greys, teal and bold headings; Paper, with warm greys, blue and serif headings; and Forest, with green panels and plain headings. Documents read better: tables with thin lines and a tinted header, checkboxes in place of the bullet beside them, rounded inline code and more air around the text. The find bar is a small card in the corner of the document, and the side panels stay where they are when it opens. A new install shows documents in a centred reading column; an existing one keeps the full width, and Ctrl+Shift+W switches. The default light code theme is now InspiredGitHub, which is easier to read; the old one, base16-ocean.light, is still under View → Code Theme.

### Fixed
- Several prices on a line keep their dollar signs ("$50 vs $60" lost them or became a formula), and formulas such as `$a+b$` are drawn. The outline, the word count and the exports read `\(…\)` as the page does.
- A quote inside a quote is indented and has a bar of its own, and the outer quote goes on after it. A quote in a list item stands below the item's text.
- Formulas in running text and in table cells stand on the line of the text; they were a little above it.
- Inline code in a table cell keeps the space before it.
- A picture that cannot be loaded says which one is missing.
- The review of changes has its Keep All and Restore All buttons in narrow windows too, and Edit and Delete of a comment no longer cover the next one.
- **Punctuation stays with its word.** A comma or full stop after bold, crossed-out or code text, a link or a web address could land at the start of the next line.
- **The Link button beside an unlinked mention is readable.** Its text broke into "Lin" and "k".
- **Esc closes the Fonts and Colors windows.**
- **A PDF gets the paper of your region.** With English menus and German formats, Export as PDF made US Letter pages; it is A4 now.
- **A link over several lines is one Tab stop**, not one for each line.
- **A narrow window has room for the text.** With both side panels open in a window under 600 points wide, each was too narrow to read. The one you opened last now shows alone; a wider window shows both again. In a very small window neither shows until you open it.
- **Lines in wide diagrams no longer vanish.** Straight lines of a flowchart shrunk to the column could disappear.
- **The copy button on a code block is readable.** Long lines ran through it.
- **Alerts and quotes are more compact.** The blank line under an alert's title is a small gap, and the bar beside a quote is as long as its text.
- **A file changed by another program is not missed.** When it changed while you had unsaved edits and you took those back, md-viewer went on showing the older text.
- **GIF and WebP images show (#430, contributed by [@zvgelo](https://github.com/zvgelo)).** A GIF, animated or not, showed a warning sign and "No such file or directory": md-viewer's SVG loader is asked first and read egui's animation frame address (`picture.gif#0`) as a file name. WebP had no decoder at all. Both formats now show, animated ones playing.
- **Emoji in bold text show.** `**Done ✅**` drew a box where the emoji belongs, in paragraphs and table cells, while the same emoji in regular or italic text showed. The bold font was set up before the emoji fonts were added and never got them; it now has the same emoji and symbol fallbacks as regular text.
- **A table in a quote shows as a table, and the document goes on after it.** A table written inside a blockquote (`> | a | b |`), a GitHub alert (`> [!NOTE]`) or a quote in a list showed its cells run together on one line, and the document after it came apart: a later table pulled the text before it into a garbled table of its own, and after the last one nothing was shown at all. The rest of the document was missing and the scrollbar ended there, while every frame still read all of it. The table is now drawn with its rows and columns, as outside a quote, and the rest of the document follows it.
- **Unsaved edits are no longer thrown away without asking.** Closing a tab with changes you had not saved (Ctrl+W, its ×, a middle-click, Close Others), going Back or Forward to another document in it, or quitting md-viewer (Ctrl+Q, File → Quit or the window's close button) dropped the changes silently. md-viewer now asks first: Save, Don't Save or Cancel. Opening another note in such a tab, from the Explorer, Quick Open, a search result, a backlink or a link, opens it in a new tab instead, so the edits stay where they are.
- **Alt+← and Alt+→ go one step.** The keys went back or forward two steps at once, so after following two links Alt+← skipped the page in between; the ◀ and ▶ buttons were right. Each key press is now one step.
- **Ctrl+S saves everything you typed.** Pressing Ctrl+S right after typing could leave the last few characters out of the file, most often in a large document, where the editor falls behind the keyboard: the save ran before the editor had taken the keys that arrived with it. The dot for unsaved changes stayed lit, but nothing else said the file lacked them. The save now runs after the editor, so the file holds what the editor shows. Print (Ctrl+Shift+P) likewise prints the last keys typed.
- **Zooming at the end of a long document keeps you at the end.** After End, zooming in or out (Ctrl++, Ctrl+-, Ctrl+0 or Ctrl+wheel) froze the window and then showed text far before the end: on a 3 MB file the window froze for 1.7 s and landed 435 sections back. The end now stays in view at the new zoom, shown after 0.2 s.

### Added
- **Ctrl+N and Ctrl+P move through Quick Open and Search in Folder (#426, #427).** They go down and up the list like ↓ and ↑, so your hands stay on the letters. Ctrl+P pressed again in Quick Open therefore no longer closes it; Esc or a click outside does. A line under both lists now names the keys that open the selected row: Enter in the current tab, Ctrl+Enter in a new one.
- **.deb, .rpm and AppImage downloads (#430, contributed by [@zvgelo](https://github.com/zvgelo)).** A release now also carries Linux packages for Debian and Ubuntu, for Fedora and other RPM systems, and an AppImage that runs without installing, each with a SHA-256 checksum. They need glibc 2.39 or newer.
- **Pictures written as HTML show (#430, contributed by [@zvgelo](https://github.com/zvgelo)).** READMEs often write banners, badges and icon tables with `<img>`, which md-viewer showed as raw markup or, inside an HTML `<table>`, dropped. They are now drawn, with their `width` and `height`, centred for `align="center"`, and clickable inside `<a>`. HTML tables also keep their links and bold text. Link targets such as `<a name="top"></a>` show nothing.
- **Follow the system's light or dark theme (#431, contributed by [@roschaefer](https://github.com/roschaefer)).** md-viewer had a light or dark setting of its own only, so on a desktop that switches between light and dark it stayed in the other one until you pressed Ctrl+D. View → Theme now has Light, Dark and System; System follows the desktop's setting, also when it changes while md-viewer is open. Ctrl+D still switches to the other theme, and stops following the desktop. A new install follows the system; an existing one keeps the theme you chose.
- **Follow links from one web document to the next.** In a document read from the web, a click on a link to another Markdown file opened its raw text in the browser, only Ctrl+Click read it into md-viewer (in a new tab), and a `[[wikilink]]` did nothing. A plain click now reads the linked file into the same tab, so a set of notes on a web server or in a GitHub repository can be read page by page, and Back returns to the previous one where you left it, Forward goes on again. `[[Note]]`, `[[Note|label]]` and `[[Note#Heading]]` lead to `Note.md` next to the document, the same way. Ctrl+Click still opens a new tab, a `#heading` on the link lands on it, and links to web pages, images and other files still go to the browser.
- **Drag the divider between the editor and the preview.** Split mode gave each pane half of the window, whether you were writing prose or checking a wide table. The line between them is now a divider: drag it to give either pane more room, from a fifth of the width to four fifths, or double-click it to put it back in the middle. Both panes keep the text you were reading at their top while they rewrap, and the position is remembered the next time you split a document.
- **Open a web address as a document.** A README on GitHub, a gist or any Markdown file on a web server had to be downloaded first. File → Open URL… now takes an address, `md-viewer https://…` opens one from the command line, and Ctrl+Click on a link to a web `.md` or `.markdown` file opens it in a new tab instead of the browser (a plain click still goes to the browser). GitHub file pages and gists are read from their raw text, and the document's relative images and links resolve against its address. The tab is read-only, like a document piped in with `-`, and is not kept in the session or the recent files; opening the same address again reads it again. A failure (an HTTP error, a timeout, a document that is not UTF-8 text or is larger than 10 MB) shows in the error bar.
- **Edit with the preview beside you.** Edit mode replaced the rendered document with its Markdown, so checking how a change looked meant switching back and forth. A third mode, Split (the Split button beside Preview and Edit, View → Split Editor or Ctrl+Alt+E), shows the editor on the left and the live preview on the right, which follows each edit. The two scroll together: the pane you scroll or point at leads, and the other keeps the same text at its top. The outline, the word count and the find bar follow the edited text too, and with unsaved changes a link in the preview to another document opens in a new tab, so your edits stay. On a long document, where laying the preview out again takes longer than a frame (a few hundred milliseconds for a 3 MB file), the preview waits until you pause typing and then catches up, so keys never queue up behind it.
- **Bookmarks.** Navigate → Add Bookmark (Ctrl+B) marks the line at the top of the window. The document's bookmarks are listed under Navigate → Bookmarks and at the top of the outline, where a click goes back to the line, opening a folded section around it, and a right-click removes one. A bookmark finds its line by its text, so it survives edits to the file, made in md-viewer or anywhere else. Bookmarks are remembered for the 200 documents you used last; a line that is gone is reported.

### Performance
- **A live reload no longer freezes the window on a long document.** When the file you were reading changed on disk, md-viewer laid the document out again from the top down to where you were before it showed the next frame, so the deeper you read, the longer the freeze. On a 3 MB file the first frame after a change took 1.3–1.4 s for a reader in the middle and 2.8 s for one following the end of a growing log. md-viewer now keeps the layout of the text above the first change and lays out only from there: 70–140 ms, most of it reading the new text (measured on a busy machine). Typing in Split mode far down a long document gets the same.
- **Switching back to Preview, or into Split again, no longer freezes the window on a long document.** Each switch between Preview, Edit and Split made the preview lay the whole document out again, even when its column kept its width: at the end of a 3 MB file, going back to Preview from Edit or Split froze the window for about 3 s, and a second switch into Split for 4.4 s. The preview now keeps its layout across a switch, one for the Preview column and one for Split's narrower pane: going back to Preview takes under 0.1 s, and Split again 1.3 s, most of it the editor laying out the text. Text you edited meanwhile is laid out again from the first change only. The first switch into Split still lays the narrower pane out (measured on a busy machine).
- **Your place in a long document shows at once.** Pressing End in a long document you had just opened, or switching to Split for the first time, showed other text, often the document's top, until md-viewer had laid out everything above the place you were going to: on a 3 MB file the end appeared after 1.8 s, and the first switch into Split showed the preview's top for 3.9 s. md-viewer now lays out the text you are going to first, at an estimated position, and the rest in the background. When the background work reaches it, the text stays where it is and only the scrollbar moves. End now shows the end after 0.05 s, and Split shows your place after 0.7 s, most of it the editor laying out the text. The same holds wherever md-viewer takes you to a place it has not laid out yet: a document reopened or restored where you left it, Back and Forward to another document, a bookmark, a zoom step and Unfold All (measured on Xvfb).

## [0.3.22] - 2026-12-05

### Fixed
- **A section between two `---` lines shows as Markdown (#400, from #390).** After front matter, a `---` rule followed by text and a later `---` was taken as a second front matter block: its heading and paragraphs showed as one raw grey box and its heading was missing from the outline. Only a block at the very start of a document is front matter now; anything later reads as GitHub shows it, a rule followed by ordinary Markdown, in the viewer, the outline, search, the word count and exported pages.
- **Notes without headings show what links to them (#399).** "Linked from" and "Unlinked mentions" sit in the outline, which only appeared for a document with headings, so a scratch list or a log never showed the notes pointing at it. Such a note now gets the panel with that list alone when other notes link to it or name it.
- **A deleted document's folds are forgotten (#398).** The viewer kept the folds of a deleted file in its settings until 200 newer documents pushed them out. It now drops them the next time it starts.
- **"Linked from" stays inside a narrow outline (#397).** With the outline dragged narrow, the "Linked from" and "Unlinked mentions" lists ran past the panel and their Link buttons ended up out of sight. The headers now end in "…", and a row shows only the buttons it has room for, "All N" first to go.
- **Long note names no longer run under the Link buttons (#396).** Under "Unlinked mentions", a note with a long file name ran under its "Link" and "All N" buttons. The name now ends in "…" before them; the full path shows on hover.
- **Code blocks tagged with a language's full name are highlighted properly (#385).** A block fenced as ```` ```rust ````, ```` ```python ```` or ```` ```javascript ```` got only a rough highlighting, while ```` ```rs ```` or ```` ```py ```` got the full one. Both now get the full one, in the chosen code theme.
- **Zooming keeps your place (#381, from #375).** Zooming in or out with Ctrl++ / Ctrl+-, Ctrl+wheel or the View menu rewraps the document, and the view landed on other text: a few steps could move you thirty sections back. The text at the middle of the pane now stays there while you zoom.

### Added
- **Fold or unfold every section at once (#402).** Navigate → Fold All Sections folds every heading's section, leaving the top headings as a table of contents, with the one you were reading under near the top of the window; Navigate → Unfold All Sections opens them all again and keeps the text you were reading in place. `<details>` blocks keep their state, and the folds are remembered like ones made by hand.
- **Choose the colours of inline code (#401, from #389).** Inline code (`` `like this` ``) always sat on the theme's grey swatch, loud in notes full of backticked paths and placeholders. View → Colors… now has Code Background and Code Text: the background can be any colour or, with the picker's opacity at zero, transparent, so inline code keeps only its monospace font. Each has Reset, both are remembered, and nothing changes until you pick one. Code blocks keep the code theme's colours.
- **Link every mention in a note at once (#395).** The Link button under "Unlinked mentions" linked only a note's first mention. A note that names the document more than once now also shows "All 3" (its count), which turns every mention in it into a `[[wikilink]]` in one write; mentions in code are left alone.
- **Exported code blocks sit on the code theme's background (#394).** Exported, printed and PDF pages coloured code in the chosen theme but drew every block on the page's grey, so a dark theme gave light text on a light box. A block now takes the theme's own background and text colour, as in the viewer; inline code keeps the page's grey.
- **Folds are still there after a restart (#393).** Folding a long report's sections, or opening a `<details>` block, lasted only until md-viewer closed: the next time, every section was open again. md-viewer now remembers how each document was folded, for the 200 documents you read last, and a file you open again, from the command line, a link or a restored tab, comes back folded the same way. A section whose heading you have since renamed simply opens.
- **Turn a mention into a link with one click (#392).** Each row under "Unlinked mentions" has a Link button that rewrites the name in that note as a `[[wikilink]]` to the current document, keeping its text (`[[link-preview|link preview]]`). The note moves to "Linked from". A note that changed on disk since it was searched is left as it is.
- **Exported, printed and PDF pages use your code theme (#391).** The colours chosen under View → Code Theme, your own `.tmTheme` files included, now also colour code in File → Export as HTML…, Export as PDF… and Print…, the light theme on paper.
- **Fold a section under its heading (#387).** A long agent report or design document could only be scrolled through. A ▸/▾ toggle beside each heading now hides the section under it, up to the next heading of the same or a higher level, and a second click shows it again. Folding is remembered while the document is open and through live reloads. The outline still lists every heading, Ctrl+F still finds text inside a folded section, and a jump into one (an outline click, a `#link`, a footnote, F7, the find bar, Back) unfolds it.
- **See which notes mention the one you read without linking to it (#386).** Below "Linked from", a collapsible "Unlinked mentions" list shows the notes of the open folder that name the current document in their text, by its title or its file name, but have no link to it, each at its first mention. A click opens the note there.
- **Print a document, or save it as a PDF (#388).** To get an agent's report on paper or into a PDF you exported it as HTML and printed that from a browser by hand. File → Print… (Ctrl+Shift+P) opens the document in your browser with its print dialog, and File → Export as PDF… saves a PDF directly, made by a Chromium-based browser (Chromium, Google Chrome, Microsoft Edge or Brave) running in the background; without one, md-viewer says so. The PDF has no page header or footer. Both print light colours on the full page width and keep code blocks, tables, images and formulas from splitting across pages.
- **Choose the colours of code blocks (#385).** Code was always drawn in one colour scheme. View → Code Theme picks one for dark mode and one for light mode, from the bundled themes (GitHub-like InspiredGitHub, Solarized, base16) or your own `.tmTheme` files (the format of TextMate, Sublime Text and bat), which go in the folder Open Themes Folder opens. The choice is remembered.
- **Point at a link to read the note it leads to (#384).** To see what a linked note says you had to follow the link and come back. Pointing at a link to another Markdown note, or at a `[[wikilink]]`, now shows the note's title and the start of its text, like a footnote's preview; a link to a heading (`guide.md#setup`, `[[Guide#Setup]]`) shows that heading's section, and a link that leads nowhere says "Not found". Links to websites still show their address.
- **See which notes link to the one you read (#383).** Following links only went forward: to find the notes that point at a plan or a decision record you searched for its name by hand. The outline now ends in a collapsible "Linked from" list of the notes in the open folder that link to the current document, with Markdown links and `[[wikilinks]]` both counted, each with its line and an excerpt; a click opens the note at the link (Ctrl+click in a new tab).
- **Back returns to where you were, and files reopen where you left them (#382).** Jumping to a heading from the outline, a `#link`, Quick Open or a footnote could not be undone: Back left the document or did nothing. Now each such jump is a step Back returns from, to the same line. A file you open again, from the Explorer, Quick Open or the welcome page, or a tab restored when md-viewer starts, opens where you last read it instead of at the top.
- **Search every note of the open folder (#379).** Ctrl+F searched one document and Ctrl+P only file names and headings: to find where a word is used across an agent's notes you opened them one by one. Search in Folder (Ctrl+Shift+F, or File → Search in Folder…) lists every match in the folder, grouped by file with its line, and opens the one you pick with the find bar on it. Match case, whole word and regular expressions work as in the find bar.
- **Line numbers beside code blocks (#378).** When an agent's report pointed at "line 40" of a snippet, the only way to find it was to count. View → Code Line Numbers numbers the lines of every code block in a gutter on its left; selecting or copying the code leaves the numbers out. Off by default, and remembered.
- **Copy a link to a heading (#377).** Right-click a heading in the outline for Copy Link to Heading (`#setup-1`) or Copy Link with File (the document's path and the heading). The link is the one GitHub and md-viewer's HTML export give the heading, so it works there too; a link to the second of two headings with the same name (`#setup-1`) now reaches it in md-viewer as well.

## [0.3.21] - 2026-12-03

Text after a line break inside a paragraph no longer drops below the line with tall system fonts (#369), and md-viewer can now export a document as one HTML file, open the source files an agent's report links to, find with match case, whole words or a regular expression, and lead from a footnote to its note and back.

### Fixed
- **Text after a line break inside a paragraph no longer drops below the line (#374, fixes #369).** In a paragraph written with line breaks, as agents and many editors wrap them, the words after each break sat about half a line lower than the words before them, with some system fonts and the Default font preset. They now share the line.
- **Quick keyboard shortcuts no longer get lost (#368).** A shortcut pressed and released very fast, as automation tools and remote desktops send them and quick typists sometimes do, reached md-viewer as the bare key, so Ctrl+E, for example, did nothing instead of opening the editor. Every shortcut now checks the keys held when its own key went down.
- **Ctrl+E opens the editor at the text you were reading, and back (#361).** Switching between Preview and Edit kept the same fraction of the document, so with images, diagrams or formulas above (one line in the source, tall on screen) the editor opened far from where you were: reading paragraph 11 below eight screenshots, it showed paragraph 32. Now the text at the top of the window stays there both ways.

### Added
- **Find can match case, whole words or a regular expression (#373).** Ctrl+F always ignored case and found the text inside longer words, so searching an agent's log for `Error` or `id` also stopped at `error` and `valid`. Three toggles beside the find field (Aa, ab, .*), also Alt+C, Alt+W and Alt+R, match case, keep whole words only, or read the query as a regular expression; they combine and stay on. An invalid pattern turns the field red.
- **Links to source files open them (#372).** An agent's report that links `[main.rs](src/main.rs#L42)` led nowhere: md-viewer only followed links to Markdown files. Now a link to any local file opens it: text in your editor, at line 42 when the link says `#L42` and the editor is one md-viewer knows (VS Code and its forks, Zed, Sublime Text, Kate, gedit, Emacs, JetBrains IDEs), and images, PDFs and folders with their usual program.
- **Footnotes in an exported page lead back to the text (#371).** In md-viewer a note's number takes you back to where it was cited, but in a page from File → Export as HTML… a note was a dead end. Each cited note there now ends in a ↩ that goes back to its reference.
- **Export a document as one HTML file (#367).** To send a rendered plan or report to someone without md-viewer, you had to copy the Markdown and render it elsewhere, which lost the diagrams and formulas. File → Export as HTML… now writes a single `.html` file, next to the document by default: code highlighted as in the viewer, mermaid diagrams and formulas as sharp vector graphics, local images embedded, and a light and a dark look that follows the reader's system. It needs no other files and runs no scripts.
- **A tab's menu copies its path and opens the file in an editor or its folder (#366).** Right-clicking a tab offered only Close and Close Others, so changing the file an agent wrote, or finding it, meant going elsewhere. Now it also has Copy Path, Copy File URI, Open in Editor and Reveal in Folder, and File → Open in Editor (Ctrl+Shift+Enter) opens the current file. The editor is `$VISUAL` when it names a windowed editor, else the system's text editor, never md-viewer itself. Copy File URI, in the Explorer too, now encodes spaces and other characters a URI cannot hold.
- **The top bar shows how long a document is (#365).** It reads "6,455 words · 29 min" beside the file path, with the details on hover. Code blocks, HTML, front matter and math are not counted, and Chinese and Japanese text counts each character as a word. In Edit mode it follows your typing.
- **Home, End, Space and Ctrl+↑ / Ctrl+↓ for reading (#363).** Only ↑ / ↓ and Page Up / Page Down scrolled the document. Now Home and End go to its top and bottom (End stays at the bottom while an agent appends, until you scroll), Space and Shift+Space page down and up, and Ctrl+↓ / Ctrl+↑ go to the next and previous heading (also in Navigate), with the outline following; Ctrl+↑ inside a section goes to its own heading first. A text field that has the keyboard, such as the find bar or the editor, keeps these keys.
- **Footnotes lead to their notes and back (#364).** A footnote reference was only a raised label: to read the note you scrolled to the end of the document and back by hand. Now it shows the note's text when you point at it, a click goes to the note, and the note's number takes you back to where you were reading.
- **← and → move between the images of a document in the image view (#362).** Opening an image enlarged showed only that one; to see the next you closed it and clicked the next. Now ← / → and the arrows at the sides go to the previous and next image of the document, wrapping around, with "3 / 8" at the top. Images further down load as you reach them.
- **Tabs of files with the same name show their folder (#361).** Two `README.md` tabs from different folders read `README.md — api` and `README.md — web`, with the full path on hover.
- **A live reload keeps the line you are reading in right-to-left text too (#357).** Hebrew, Arabic and other right-to-left paragraphs and bullet points were one piece for the reload: when an agent added a sentence early in a long one, the line you were on moved. Each wrapped line is now kept on its own, as for left-to-right text since 0.3.20.
- **The change count says which change you are on (#356).** After F7 the count beside LIVE read "3 changes" whichever change you were on. It now reads "2 of 3" while that change is on screen, and "3 changes" again once you scroll away.
- **A dot marks the tabs a live reload changed while you were in another tab (#355).** When an agent edits several open files, a tab that changed in the background looked like the others until you switched to it. Now it shows a green dot after its name until you look at it; the change bars and F7 then take you to what changed.
- **F7 goes to the next change a live reload made, and the outline shows where they are (#354).** When an agent rewrites a long document, the changed blocks were marked only where you happened to look. Now F7 goes to the next change and Shift+F7 to the previous one (also in Navigate), each placed a third of the way down the window, also when the change lies further down than md-viewer has measured. A count beside LIVE ("3 changes") does the same on a click, and a dot in the outline marks every heading whose text changed, or its collapsed parent.
- **A live reload keeps the line you are reading inside a long bullet point too (#353).** A list item without blank lines around it (most of an agent's plans and logs) was one piece for the reload, as a paragraph was before 0.3.20: text added early in a long bullet moved the line you were on. Each wrapped line of an item's text is now kept on its own, also when a nested list follows it.

## [0.3.20] - 2026-11-30

Ctrl+P goes to headings across the open folder and marks the letters that matched, and a live reload keeps the line you are reading inside a long paragraph.

### Added
- **A live reload keeps the line you are reading inside a long paragraph (#351).** A paragraph was one piece for the reload: when an agent added or rewrote a sentence in it above where you read, the text you were on moved down, by as much as was added. Each wrapped line of a paragraph is now kept on its own, also for a paragraph written as one long line, as agents write them: the text before and after the edit counts as unchanged. Words can still slide along the line as the paragraph rewraps, but the line stays where it was.
- **Ctrl+P goes to headings too, and marks the letters that matched (#350).** Type `#` and a few letters of a heading to list the matching headings of every file in the open folder, the current document's first; Enter opens the file at that heading, Ctrl+Enter in a new tab. The letters that matched are now marked in each row, in the file name, its folder or the heading, so it shows why a row is there. The headings are read in the background when you first type `#`, and again only for files that changed since.

## [0.3.19] - 2026-11-30

Agent output with nested blocks reads better: `<details>` blocks inside list items and quotes open and close, and a live reload keeps the code line or table row you are reading inside them.

### Added
- **A live reload keeps the code line or table row you are reading inside list items and quotes too (#348).** A code block or table nested in a list item or a blockquote, such as a build log under a step of an agent's plan, counted as one piece with the whole item: lines added inside it above where you read pushed what you were reading down. The reload now keeps that line or row in place, as it does for a code block or table on its own.
- **`<details>` blocks inside list items and quotes open and close too (#347).** A `<details>` block nested in a list item or a blockquote, as in an agent's step-by-step log with its output folded under a step, used to show its tags as text. It now shows the same summary row as a top-level block: a click opens or closes it, the find bar, outline headings and `#links` inside a closed one open it, and it stays as you left it across a reload. `<details>` in a table cell, a footnote or a definition still shows as HTML.

## [0.3.18] - 2026-11-30

Body text keeps its normal width on systems whose font families hold condensed faces, such as Noto Sans on Fedora 45.

### Fixed
- **Body text no longer comes out narrow when a font family holds condensed faces (#339, #345).** Some distributions ship a font's Condensed faces under the same family name as its normal ones: Fedora 45 does with Noto Sans, the default body font there. md-viewer picked a face by weight alone, so it could load the condensed one for body text, while bold text kept its normal width and looked too wide beside it. It now prefers the normal-width face, for the default font, the presets and a family picked in View → Fonts.

## [0.3.17] - 2026-11-30

A live reload keeps your place: when an agent rewrites the open document, the text you are reading stays where it is, down to the table row or code line, and the changed blocks are marked. Ctrl+P opens a file in the folder by name, and `<details>` blocks open and close as on GitHub. Tables further down fill the column, large tables of short values open faster, and words beside a tall inline image stay on one line.

### Added
- **Ctrl+P opens a file in the open folder by name (#334).** Type a few letters of a file's name and pick it from the list: Enter opens it in the current tab, Ctrl+Enter in a new one. Letters may be spread out (`instnot` finds `installation-notes.md`), and matches at word starts come first. With nothing typed the list starts with recent files, the one before the current document at the top, so Ctrl+P then Enter switches back. Also in File → Quick Open….
- **A live reload keeps your reading position and marks what changed (#335).** When an agent (or anything else) rewrites the open document, the text at the top of the window stays where it was, also when text is added or removed above it; until now the view kept its pixel offset, so whatever was inserted above pushed the text you were reading out of view. At the very end of a document the view follows appended text, like a terminal, and at the very top it stays at the top. A thin green bar left of the text marks every block the change touched, and a small red wedge where text was removed, until the next change you see; changes made while a tab is in the background stay marked until you look at it. The view stays put while formulas, diagrams and images settle after the reload, and lets go as soon as you scroll. Inside a long table it keeps the row you were reading, and a file rewritten in stages (emptied first, or written in parts) brings you back to where you were. With the find bar open, a reload keeps the current match instead of jumping to the first one. A reload of the same text (an agent rewriting a file unchanged, or your own save) no longer measures the document again or folds the outline open.
- **A live reload also keeps the code line you are reading (#343).** Lines added inside a long code block above where you read no longer move it; the reload keeps the line, as it does a table's row.
- **`<details>` blocks open and close, as on GitHub (#338).** A `<details>` block with a `<summary>`, common in AI-agent output, pull request bodies and READMEs, used to show as raw HTML. It now shows its summary with a triangle, and a click opens or closes the Markdown inside, which stays closed unless the tag says `open`. Find-bar matches, outline headings and `#links` inside a closed block open it, the find bar no longer counts the tags themselves, and a block's state survives a reload of the file. Blocks inside lists, quotes and tables still show as HTML.

### Fixed
- **A large table of short values opens faster (#340).** Opening a table measured each of its cells by laying the text out, even where a cell plainly fits its column: a 1 MB table of ids, dates and amounts took about 0.6 s before the first frame showed. md-viewer now estimates a text's width from its letters and lays out only the cells whose estimate leaves the answer open: that table opens in about 0.4 s. Tables of up to a few thousand cells look exactly as before; in a larger one a column can come out about a point wider or narrower, which may move a line break. A large table whose cells wrap onto several lines still opens at about the old speed.
- **Words beside an inline image taller than the line stay on one line (#336).** In a line with an image taller than the text, the words after the image dropped to its middle, below the words before it, while a link stayed at the top, so links next to such an image looked raised. egui builds a line one piece at a time and only makes it taller downward, so the words before the image never move; the words after it now sit at the top of the line with them, along the image's top edge, in paragraphs, lists, quotes and table cells. Lines without such an image, and lines with formulas, look as before.
- **A table further down a document fills the column like the tables above it (#342).** A table below the first screen could come up narrower than the column while the tables above it filled it: its column widths were fitted while the window was still settling into its size and zoom at startup, and then kept. A table now fits its columns again to the width it is shown at, until it is first painted; after that, columns you arranged stay as before.

## [0.3.16] - 2026-11-29

The outline follows the section you are reading and can copy a section as Markdown, `[[wikilinks]]` link notes, and `md-viewer` opens a folder or Markdown piped to it. Large documents scroll smoothly: long lists, list items, blockquotes and tables lay out only what is near the view, the find bar no longer freezes on large files, and a 1 MB table opens in half the time. Hebrew and Arabic text keeps its right-to-left layout with images, formulas in tables and links, and later paragraphs of list items.

### Added
- **The outline highlights the section you are reading (#315).** As you scroll, the outline marks the heading whose section is at the top of the window, and when that heading changes it scrolls the outline to show it; otherwise the outline stays where you scrolled it. Clicking a heading in the outline highlights it, also a short last section that cannot scroll to the top. Above the first heading nothing is marked, a heading inside a collapsed section marks the collapsed heading, and Edit mode marks nothing. Clicking − or + in the outline never moves the list, also when it is scrolled to its end: there, blank space stays below the last heading until you scroll back up.
- **A section of a document can be copied as Markdown (#317).** Right-click a heading in the outline and choose Copy Section as Markdown: the heading and everything under it, up to the next heading of the same or a higher level, goes to the clipboard as Markdown source, ready to paste into a chat with an agent. An h2 section takes its h3s along and stops at the next h2 or h1; the last one runs to the end of the file. `#` lines in code blocks don't end a section, and underlined headings (`Title` over `=====`) work like `#` headings. In Edit mode the copy is the text as it stands in the editor, unsaved changes included.
- **`md-viewer <folder>` opens the folder in the Explorer (#318).** Passing a folder used to fail with "Unable to open". Now it becomes the Explorer root as with File → Open Folder…, also after Close Folder: the Explorer is shown and the folder is added to Recent Folders. Its README (`README.md` or `README.markdown`, in any letter case) opens as the only tab; without one, the welcome page shows. The previous session's tabs are not reopened over it. `md-viewer .` opens the current folder.
- **`md-viewer -` shows Markdown read from standard input (#318).** `cat notes.md | md-viewer -`, `md-viewer - < notes.md` or `some-command | md-viewer -` open the text in a tab named "stdin", with its outline, find bar and zoom; relative links and images resolve against the current directory, and the Explorer keeps the folder it had. The terminal prompt comes back as when opening a file. The tab is read-only and not watched for changes, and it is neither added to Recent Files nor reopened at the next start. Empty input opens an empty tab; typed at the terminal, the text ends with Ctrl+D.
- **`[[wikilinks]]` link notes, as in Obsidian vaults, Foam and Claude Code memory folders (#325).** They used to show as literal brackets. `[[name]]` now shows `name` as a link to `name.md`, `[[name|label]]` shows `label`, `[[name#Heading]]` opens the note at that heading and `[[#Heading]]` jumps within the document; `[[name.md]]` and `[[folder/name]]` work too. md-viewer looks for the note next to the document, then anywhere in the folder opened in the Explorer, collapsed subfolders included, by name and ignoring case; of several notes with the name, the one nearest the top of the open folder wins. The first link that needs it has the folder searched once in the background, up to 50,000 files and folders (a whole home folder is searched only in part); a note added later inside a collapsed folder is found after the Explorer's Refresh. Click to open the note in the same tab, Ctrl+Click for a new tab, Back to return; a note that is not found is reported like a broken link. `![[image.png]]` shows an image that sits next to the document, and `![[note]]` shows a link to the note, since notes are not embedded. Text such as `[[1, 2], [3, 4]]`, and `[[…]]` in code, stays as written.

### Fixed
- **The find bar no longer freezes the window on a large document (#307).** Opening the find bar, every typed character, Enter and Shift+Enter laid out the whole document in one frame, even when the match had been laid out already: 0.36 s for 1 MB of prose, 1.9 s for 5 MB. md-viewer now lays out toward the match over the next frames while the window keeps responding, and jumps once the match is reached: on 5 MB, after 0.7–0.8 s for a match far down, and at once for one already laid out. The match lands where it did before, about a third of the way down the pane.
- **Scrolling through a large table no longer stutters (#308).** While a table was on screen, every frame measured every one of its rows again, although only the rows in view are drawn: 49 ms per frame for a 200 KB table, 265 ms for 1 MB, against 0.4 ms for prose of the same size. A table now keeps its row heights and column widths until its text, the font or the column widths change; on a busy machine scrolling went from 92 to 7 ms per frame for 200 KB and from 470 to 37 ms for 1 MB. A column dragged narrower, a live edit that makes a row taller, and an edit elsewhere in the file look exactly as before.
- **Long lists scroll smoothly and open faster (#309).** A list was laid out as one block, so every frame with any part of a long list on screen laid out all of its items again: 54 ms per frame for a 1 MB list and 10 ms for 200 KB, against 0.5 ms for prose of the same size, and opening a document that starts with a 1 MB list took 0.5 s. md-viewer now lays out only the items near the view and measures the rest a few at a time: 0.4 ms per frame, and 43 ms to open. Lists look exactly as before, including numbered lists, task lists, nested items and right-to-left items. One very long item with thousands of nested items is still laid out whole.
- **A list item's second paragraph starts below the first (#310).** In a list item with more than one paragraph, the second paragraph was drawn on the same row as the first, right after it; a paragraph after a nested list sat beside the nested items. Each paragraph now starts on its own row, as far below the previous one as two paragraphs outside a list. Lists whose items hold one paragraph look exactly as before.
- **Large tables scroll as smoothly as prose (#311).** While a table was on screen, every frame still copied all of its text into rows, although only the rows in view are drawn: 28–30 ms per frame for a 1 MB table and 6 ms for 200 KB on a busy machine, against 0.7 ms for prose. A table now keeps its rows until the file changes: 0.7–0.9 ms per frame for 1 MB and 0.6 ms for 200 KB, and opening a 1 MB table is a little faster as well. Tables look exactly as before, including after dragging a column narrower and after a live edit.
- **The find bar jumps to a match deep inside a large table (#312).** In a long table, Enter showed the match count but left the view at the table's top, because rows that are not on screen are never laid out, so the match had no position to scroll to. The table now works out where the matching row is, and the jump puts it about a third of the way down the pane, as it does for a match in a paragraph.
- **Long blockquotes scroll smoothly and open faster (#313).** A blockquote was laid out as one piece, so every frame with any part of a long quote on screen laid out all of it again: 20 ms per frame for a 1 MB quote. md-viewer now lays out only the paragraphs near the view and measures the rest a few at a time. Quotes look exactly as before, including alerts, nested quotes and quotes inside list items. A document with a list inside a quote no longer ends with extra blank space, and the rest of such a document no longer counts as one block.
- **Right-to-left paragraphs inside list items sit at the right edge (#314).** Only an item's first paragraph was laid out right to left; a second paragraph of a Hebrew or Arabic item, and a Hebrew or Arabic paragraph inside an English item, sat at the left edge in left-to-right order. They now end where the item's text ends, left of its marker, or at the column's edge in an English item.
- **A footnote with more than one paragraph lays them out one below the other (#316).** Only a footnote's first paragraph belongs on the note number's row, but every later paragraph, and each line of a quote inside the footnote, ran on in that same row. Depending on where the view started, a long footnote also showed up differently while scrolling. Each later block now starts on its own row, and a long footnote looks the same at every scroll position. Footnotes of one paragraph look exactly as before.
- **After a restart, the tab that was active is selected again when a tab before it was not saved (#318).** A tab whose file had been deleted is left out of the saved session, and the tabs after it moved up one place while the saved selection did not, so the tab to its right was selected. A stdin tab is left out the same way.
- **The sidebars leave the document room in a narrow window (#319).** The Explorer and the outline kept the widths they were dragged to whatever the window's size, so on a narrow or portrait monitor they could squeeze the document: at 122 % zoom on a 1440 px wide monitor, sidebars of 404 and 458 pt left it about 400 px. The document now keeps 600 pt, or 60 % of a window narrower than 1000 pt, and the open sidebars share the rest; one open sidebar may use all of it. A sidebar is drawn narrower only while the window is too narrow for it and has its width back when the window is wide again; dragging a divider still sets the width, up to that limit. In a narrow sidebar the Explorer's sort menu and the outline's Collapse All button move to a second row instead of being cut off.
- **A document shorter than the window has no scrollbar (#319).** Hovering a short document showed a scrollbar beside it with nothing to scroll. The bar now appears only when the document is taller than the window, and the text keeps its width either way.
- **Text after a long table no longer moves by a few pixels while scrolling (#320).** The table took 3 px more room whenever its last row was off screen, so whatever followed it sat a little lower until the end of the table came into view.
- **Formulas in tables no longer sit on dark boxes, and right-to-left table cells can hold formulas (#321).** Every formula was drawn on an opaque patch of the page colour, which showed as a dark box on the shaded rows of a table. Formulas now have a transparent background. A Hebrew or Arabic table cell with a formula used to be laid out left to right with its text drawn over itself; it now sits at the cell's right edge with the formula in place among its words.
- **Right-to-left text with an inline image sits at the right edge (#322).** A Hebrew or Arabic paragraph, heading or list item with a local image in it fell back to the left-to-right layout: left-aligned, with its words in typed order. The image now takes its place among the words, at its own size, and still opens the image viewer when clicked and shows its alt text on hover. Remote images, images inside links and images in table cells keep the old layout.
- **A large table opens in half the time (#323).** A new table measured every row up to three times while it settled: the reserved and the drawn row heights separately, though at the same column widths, and all of them again when egui_extras handed the column widths back a rounding error off. Opening a 1 MB table took 1.3 s before scrolling was smooth, with a half-second stall after the first frame; it now takes 0.6 s and measures each row once.
- **A table after a Hebrew or Arabic heading stays inside the reading column (#324).** Such a table was laid out up to 14 px wider than the column, reaching past its right edge, and a long right-to-left heading wrapped about two letters' width narrower than an English one. The spacing configured above and below headings moved the layout sideways instead of down; it no longer does.
- **A formula inside a link no longer pushes Hebrew or Arabic text back to the left-to-right layout (#326).** A paragraph, heading or list item with something like `[see $x^2$](page.md)` was drawn left-aligned with its words in typed order. It now sits at the right edge, and clicking the formula follows the link, as clicking the link's words does.
- **A list item with many nested items scrolls smoothly (#327).** A top-level item was laid out as one piece, so a single item holding thousands of nested items laid out all of them on every frame that showed any part of it: 90–100 ms per frame for 12,500 nested items (1 MB), 18 ms for 2,500. md-viewer now lays out only the nested items near the view, as it does for the items of a long list: under 1 ms per frame, and the document opens in under 0.1 s instead of 0.6–1.1 s.
- **Outline jumps land on the heading, and text no longer shifts when the view starts at a heading (#329).** When the part of a document in view began with a heading, that part was laid out about a line lower than the rest of the document, and the heading positions it recorded sent outline clicks up to 15 pt off.
- **Back and Forward update the Explorer, the window title and file watching (#330).** After ◀ Back the Explorer kept highlighting the file you came from, the title kept its name, and that file stayed watched while the one shown was not.
- **The outline no longer slows the window down on documents with thousands of headings (#331).** Working out which outline rows a collapsed heading hides took time that grew with the square of the number of headings: 95 ms per frame for 16,654 headings. It now takes one pass.
- **Images inside links no longer push Hebrew or Arabic text back to the left-to-right layout (#332).** A paragraph with something like `[see ![map](map.png) here](notes.md)` now sits at the right edge with the image among the link's words. Clicking the image opens it, as in left-to-right text.

## [0.3.15] - 2026-11-27

Right-to-left paragraphs with inline formulas and right-to-left task lists lay out from the right, `cases` separates its columns, and Recent Folders dims folders that no longer exist.

### Added
- **Inline formulas in right-to-left text (#305).** A Hebrew or Arabic paragraph, heading or list item with `$…$` in it used to fall back to the left-to-right layout: left-aligned, with its words in typed order. It now sits at the right edge with the formula in its place among the words, on the same baseline as in left-to-right text. Two things differ from left-to-right paragraphs: copying such a paragraph gives a placeholder character (U+FFFC) per piece of formula, and the selection highlight leaves the formula out. Formulas in table cells and inside links still use the left-to-right layout.
- **Right-to-left task-list items sit at the right edge like other right-to-left items (#304).** `- [ ] مهمة` used to sit at the left edge, with its text drawn over its own checkbox. Now the marker is at the right edge, the checkbox just left of it and the text left of that, mirroring a left-to-right task item; in an editable view a click still toggles the box. Paragraphs with an inline image or HTML in right-to-left text still lay out left to right.

### Changed
- **Recent Folders dims a folder that no longer exists, as the welcome page does for files (#303).** Clicking such a folder used to show "Folder is unavailable"; now its entry is greyed out and can't be clicked, and hovering it says "Folder not found" with the path. ✕ still removes it. On the welcome page, a missing file's tooltip now says "File not found" with its path; it showed nothing before.

### Fixed
- **The columns of a `cases` environment are a quad apart, as in LaTeX (#302).** In `\begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}` the value and its condition touched, because the formula engine takes `&` as an alignment point only. `rcases` had the same problem.

## [0.3.14] - 2026-11-27

Folders can be closed and reopened from a history list, formulas that use less common LaTeX commands render, and table columns no longer narrow after a table appears.

### Added
- **File → Close Folder, and a Recent Folders list (#297, contributed by [@RichardCao](https://github.com/RichardCao)).** The Explorer always showed some folder: if none was opened, the one md-viewer was started from. Close Folder empties it and stops watching its folders; open documents stay open and keep reloading. The Explorer stays empty across restarts, even when a file is opened from the command line, until a folder is opened again. The empty Explorer lists the folders you opened before; click one to reopen it, ✕ to remove it, or Clear History to empty the list. The welcome page's recent files have the same ✕ and Clear History controls.

### Fixed
- **Formulas that use less common LaTeX commands render instead of showing an error box (#299).** 124 of the commands that md-viewer's LaTeX converter (MiTeX) knows compiled to names nothing defined, so a formula using any of them showed `unknown variable` in place of the whole formula. The `\big` delimiter sizes had the same cause and were fixed in #298, contributed by [@RichardCao](https://github.com/RichardCao). The rest are fixed now, among them `\pmod`, `\middle`, `\phantom`, `\cfrac`, `\dbinom`, `\underset`, `\substack`, `\bra`/`\ket`, `\set`, `\xcancel`, `\hspace`, `\mathrel`, `\texttt`, `\varGamma`, `\argmax`, the other `\x…arrow` commands and the `array`, `matrix`, `smallmatrix`, `rcases` and `alignedat` environments. `\begin{Vmatrix}` and the dashed arrows failed too, and `\brace` drew a stray brace. Extensible arrows such as `\xrightarrow` now stretch to fit their label. Colour commands keep their content but not the colour, because formulas are drawn in the theme's text colour.
- **Table columns no longer narrow slightly a moment after a table appears (#296).** Every column of a table that fills the window lost 2 px on the table's third frame, so the table stopped short of the edge and a cell whose text just fit could wrap onto a second line. Whether that happened depended on timing, so the same table could look different from one launch to the next.

## [0.3.13] - 2026-11-25

Remote images can be loaded automatically, asked for per document or blocked, Expand All no longer freezes the window on large folder trees, the Explorer stays light on large trees, and jumping to a heading near the end of a large document shows it.

### Added
- **View → Remote Images controls whether images are fetched from the network (#289, requested by [@zHd4](https://github.com/zHd4), #292).** Opening a document loads every `http://` and `https://` image in it, which tells the image servers your IP address and when you opened the document. *Load automatically* keeps that behavior and stays the default, so README badges keep showing. *Ask per document* shows a placeholder for each remote image and a bar to load them for that document (or always); *Block* shows placeholders only. Local and embedded images always load.

### Fixed
- **Jumping to a heading near the end of a large document shows the heading (#294).** After an outline click or a `#heading` link, the view landed at the heading and then slid a few hundred pixels back up, leaving the heading below the window: the jump asked for a position past the end of the scroll range, and the scroll area kept moving after it was pulled back. Jumps now stop at the end of the document.
- **Heading positions stay exact far down very large documents (#294).** md-viewer measured a document by laying it out where it sits on the page, millions of pixels down, where the numbers lose precision; with fractional display scaling a heading 2.5 million pixels down could be recorded about 175 pixels off. Measuring now happens near the top of the screen, in pieces, so positions stay exact at any depth.
- **Expand All on a large folder tree no longer freezes the window (#287, reported and fixed by [@RichardCao](https://github.com/RichardCao) in #288).** Expand All read and watched every folder below the root on the UI thread, and the expanded folders were saved and restored at every start: on a tree of 21,500 folders the window stopped responding for nearly two minutes and then used a full CPU core while idle, again after each restart. Expand All now runs in the background and stops at 256 folders, or before the Explorer would list more than 2,048 rows, with a notice; a restart restores at most 256 saved folders, and only those are watched. Expand All opens folders level by level, so the top folders open first, and when a saved list is cut, folders under the current root are kept before those of roots opened earlier.

### Performance
- **The Explorer draws only the rows in view (#293).** It used to lay out every listed file and folder on every frame, so moving the pointer over a large tree cost CPU for the whole tree: about a quarter of a core for 1,024 folders, three quarters for a restored tree of 6,400 rows. It now costs 13–18 % in both cases.

### Internal
- **The vendored renderer moves to 0.32.0**, a minor bump because `MeasureFrontier::row_top` and `min_rect_bottom` are now `f64` (#294). It also carries `CommonMarkViewer::load_remote_images`, `CommonMarkCache::blocked_remote_image_count` and `take_remote_images_request` (#292).
- **The release workflow starts the snap before uploading it.** It runs the built snap in its core22 base on a virtual display, with fonts and without, and stops the upload if md-viewer exits, panics or draws nothing. The two snap regressions that reached users so far (#272, #279) built cleanly and failed only when started.

## [0.3.12] - 2026-11-24

md-viewer starts on systems without fonts, jumping to a heading far down a large document no longer freezes the window, the snap shows up in the app launcher, and the AUR `md-viewer-bin` package upgrades cleanly.

### Fixed
- **md-viewer starts on a system where fontconfig finds no fonts (#279).** It used to abort before the first frame with a panic inside the font discovery library (fontique 0.11.1 unwrapped fontconfig's "no match" answer). fontique moves to 0.13.0, which treats that answer as "no fonts", and md-viewer falls back to the fonts it bundles.
- **Clicking an outline heading far down a large document no longer freezes the window (#280).** When the heading had not been laid out yet, md-viewer laid out the whole document in one frame: 1.2 s for 1 MB of prose, 3.6 s for 5 MB. It now lays out toward the heading over the next frames while the window keeps responding, and jumps once the heading is reached, after 0.3 s and 1.9 s respectively. `#heading` links take the same path.
- **The AUR `md-viewer-bin` package builds again when upgrading (#282, reported by [@nyakze](https://github.com/nyakze)).** Upgrading through an AUR helper failed with `THIRD_PARTY_NOTICES ... FAILED`. The package saved its downloaded files without a version in their names, so makepkg reused a copy from an older release still in the helper's build directory instead of fetching the new one; the license notice changed in 0.3.9, so its checksum no longer matched. Every downloaded file now carries the version in its name. Released to the AUR as 0.3.11-2.
- **The snap shows up in the desktop's app launcher (#281, contributed by [@graycatrl](https://github.com/graycatrl)).** The snap had never registered a launcher: it installed from the Snap Store or Ubuntu App Center but did not appear in GNOME's app grid or other menus, so it could only be started from a terminal. It now ships md-viewer's desktop entry and icon, and the snap build fails if the entry is missing.

### Internal
- **The vendored renderer moves to 0.31.2**, carrying #280 (`CommonMarkViewer::measure_to_source` and `CommonMarkCache::measured_source_end`).

## [0.3.11] - 2026-11-22

The snap starts again in X11 sessions, text in SVG images renders when the system's default font is missing, and the code-block copy button sits back in its corner.

### Fixed
- **The snap starts again in X11 sessions (#272, reported by [@The9Cat](https://github.com/The9Cat), with the missing packages named by [@GuiOli91](https://github.com/GuiOli91)).** Since 0.3.9 the snap aborted at startup on X11 with `libXcursor.so.1: cannot open shared object file`; Wayland sessions were unaffected. 0.3.9 removed GTK from the snap as unused, but GTK had been bringing along X11 libraries that the windowing library loads at runtime. They are now bundled explicitly, and the snap build fails if any of them is missing.
- **Text in `.svg` images renders when the system's default font is not installed (#274, contributed by [@peterwilli](https://github.com/peterwilli)).** SVG text set in `sans-serif` or `serif` vanished when fontconfig named an uninstalled family for it (FreeSans and FreeSerif on some Arch setups): images loaded from `.svg` files went through a loader that took that name as is. They now go through md-viewer's own SVG loader, which substitutes an installed family for both generic names.
- **The code-block copy button sits in the block's corner again in Full Width.** Since the document leaves a gap for the scrollbar (0.3.10), the button kept its own room for the scrollbar as well and stood 10 px further from the corner than intended. Inside md-viewer's document it now sits one button padding from the edge; other uses of the renderer, which own their scroll area, keep the inset.

### Internal
- **The vendored renderer moves to 0.31.1**, carrying #274 and #275.

## [0.3.10] - 2026-11-22

Full Width content stays clear of the scrollbar, the title bar maximizes on a double-click on GNOME, and large documents open sooner.

### Performance
- **Large documents open sooner and use less memory.** Opening a document parsed its full text four times: twice in the renderer, which also kept two copies of the result, and once each for the outline and for the clickable file links. It is now parsed once for the renderer and once for the outline and links together, and the link scan no longer classifies every word of plain text. Time to first content on the 6 MB GitLab changelog went from 624 to 421 ms (median of 9, interleaved), and from 276 to 210 ms on 5 MB of prose; peak memory on the changelog fell by 34 MB.
- **Less work at startup.** md-viewer used to scan every installed font family at each launch to fill the font picker, about a quarter of the CPU time of a launch. The scan now runs the first time View → Fonts is opened; the dialog shows "Scanning installed fonts…" for a moment, as it already did when opened early. Startup CPU went from 1.13 s to 0.82 s (median of 15 launches with a README on Xvfb).

### Fixed
- **Full Width content no longer runs under the scrollbar (#271).** The scrollbar is drawn on top of the document, and in Full Width mode code-block backgrounds, tables and the ends of long lines extended to the pane's edge, beneath it. The document now leaves a gap on the right as wide as the scrollbar. The reading-column layout is unchanged.
- **Double-clicking the title bar maximizes and restores the window on GNOME (#266).** On Wayland compositors that leave window decorations to the app (GNOME, weston), md-viewer drew a minimal fallback title bar that only moved the window; a double-click did nothing. It now draws the Adwaita-style title bar that eframe apps get by default, which shows the window title and maximizes or restores on a double-click. KDE, Hyprland, Sway and X11 sessions, where the compositor or window manager draws the title bar, are unchanged.

### Internal
- **The vendored renderer moves to 0.31.0**, carrying the scrollbar gutter (#271) and the single shared parse (#270), which changes the type of `ScrollableCache::events`.

## [0.3.9] - 2026-11-21

Large documents open much faster, and four interface bugs are fixed: missing symbol glyphs, Mermaid in dark mode, the code-block copy button, and drag-selection in Edit mode.

### Performance
- **Faster startup for documents that need no fallback fonts.** The script fallbacks (CJK, Arabic, Hebrew, Devanagari, Thai), the symbol face and the color emoji font are now loaded on a background thread after the first frame when the opened document does not use them. Font setup at startup takes about half as long: 60–110 ms → 35–70 ms, and 137 → 55 ms with a cold page cache. Documents that do use other scripts or emoji still get every font before the first frame, as before.
- **Code-heavy documents open several times faster.** The first frame lays out the whole document, and every code block in it was syntax-highlighted even when it was far below the window. Code blocks off screen are now laid out without colors (which does not change their size) and highlighted when they scroll into view. A 2.7 MB document with 3,000 code blocks showed its first screen after 3 s instead of 19 s (median).
- **Table-heavy documents open several times faster.** To fit table columns, the renderer measures every cell at many candidate widths, and each measurement laid the cell's text out in full. It now counts the rows by replaying the layout's line breaking over glyphs that are already shaped, which gives the same answer without a layout. A 1 MB document of about 3,000 tables showed its first screen after 3.5 s instead of 16 s (median).
- **Large documents show their first screen at once.** The first frame used to lay out the entire document to learn its height and where each block sits, so a 5 MB document took several seconds to appear. Now the first frame lays out only the first two screens; the rest is measured a few milliseconds per frame afterwards while the document is already readable, and the scrollbar shows an estimate until then. Scrolling or jumping ahead of the measured part measures up to where you land. When measurement finishes, every block position is the same as before.

### Fixed
- **Interface symbols no longer show as boxes (#255).** The explorer's Refresh, Expand all and Collapse all buttons, the Dark Mode menu entry, the find bar's arrows and close button and the menu check marks used symbols that no bundled font covered since the egui 0.37 upgrade, so on systems without DejaVu Sans or Noto Sans Symbols they painted as missing-glyph boxes. md-viewer now bundles a 4.7 KB subset of DejaVu Sans with those symbols as a last-resort fallback.
- **Mermaid diagrams follow the dark theme (#257).** In dark mode diagrams were white cards with dark text. They are now recoloured for the dark page: white becomes the code-block background, text turns light, and coloured boxes keep their hue. Toggling the theme renders them again; light mode is unchanged.
- **The code-block copy button's frame fits the icon, and every part of it copies (#256).** Its hover frame was twice as tall as the icon because the label wrapped onto two rows. With Full Width, the right half of the button also lay under the document's scrollbar, so clicks there scrolled instead of copying. The button now sits inside the block's corner, clear of the scrollbar.
- **Selecting text in Edit mode scrolls, and the scrollbar keeps the selection (#258).** Dragging a selection to the top or bottom of the editor now scrolls the text, faster the further the pointer goes, so a selection can extend past what is on screen; before, the view stayed put. A click on the editor's scrollbar track no longer clears the selection and moves the keyboard focus away, so the selection can still be copied or typed over.

### Internal
- **The vendored renderer moves to 0.30.0**, carrying the performance work (with the new opt-in `CommonMarkViewer::progressive_measure`), #256 and #257.

## [0.3.8] - 2026-11-16

No change to the app: this release carries the refreshed package descriptions to the stores.

### Documentation
- **Store descriptions refreshed (#251).** The crates.io, AUR and Snap Store descriptions and the software-center (AppStream) description now list LaTeX math, Mermaid diagrams, right-to-left text, frontmatter, Edit mode, Open Folder and the welcome page, and drop claims that no longer held (resizable table columns, "60 FPS", Full Width as an opt-in toggle).

## [0.3.7] - 2026-11-16

The copy button on code blocks shows its icon again, and tables with inline math or short code lay out tighter.

### Bug Fixes
- **The code-block copy button is visible again (#245).** Since 0.3.6 it painted as an empty box on every system: egui 0.37 no longer loads the font that held its glyph (🗐) by default. It now uses 📋︎ in text presentation, which the bundled emoji font covers, so no system font is needed.
- **Table rows that mix text and inline math are one row tall (#247).** A cell such as `rate $\gamma = 0.32$` reserved the height of the text plus every formula stacked below it, about three lines, and left a gap under the row. When the text and the rendered formulas fit side by side in the column, the row is now as tall as its tallest formula. Cells that wrap, contain display math or images, or whose formulas have not rendered yet keep the old, safe reservation.
- **Short inline code stays whole in narrow table columns (#248).** Column minimums came only from the header's words, so a narrow column could split `lod_bias` or `budget_mb` mid-word. Inline code of up to 20 characters, in the header or the body, now sets the column's minimum width; longer code still wraps.

### Documentation
- **README and screenshots refreshed (#246, #249).** Stale claims corrected (binary and snap sizes, platforms, build dependencies, shortcuts), Edit mode, right-to-left text and the tab-bar toggle added, and every screenshot retaken against a neutral demo folder.

### Internal
- **The vendored renderer moves to 0.29.1**, carrying #245, #247 and #248.

## [0.3.6] - 2026-11-15

Arabic and Hebrew documents read from the right, and Arabic letters join.

### Features
- **Right-to-left documents (#108).** Three steps, each on its own:
  - **Mixed-direction lines are in reading order (#241).** A line like `English العربية 123 עברית end` used to keep its words in typed order, so Arabic and Hebrew runs read left to right. Lines are now laid out with the Unicode bidirectional algorithm, and selecting and copying across such a line copies what is highlighted.
  - **Arabic and Hebrew paragraphs and headings are right-aligned (#242).** A block whose text starts with a right-to-left letter sits at the right edge of the reading column; links inside it keep their look and open on click.
  - **Lists and table cells too (#243).** A right-to-left list item has its bullet or number on the right, and nested items step in from the right. A right-to-left table cell is right-aligned in its column; column order is unchanged.
  - Still left-aligned: task-list items, and blocks that contain an inline image, inline math or inline HTML.
- **Arabic letters join, Devanagari conjuncts form (#240).** Text is now shaped by egui 0.37's shaper instead of drawn one isolated letter at a time.

### Notes
- **`cargo install md-viewer`** builds against the stock text-layout crate (epaint), which has no bidi support yet. In that build, Arabic and Hebrew blocks are right-aligned, but their text is still laid out in typed order as in 0.3.5, and a click on a link inside right-to-left text can miss. The snap, AUR packages and release binaries are not affected.
- **Scrolling** moves the same distance per wheel click as before; the old scroll-while-selecting workaround is gone because egui keeps the selection itself now.

### Internal
- **egui, eframe and egui_extras move from 0.33 to 0.37** (#240). Minimum Rust version is 1.95.
- **The vendored epaint is now 0.37** with the emoji/text presentation patch and the bidi layout from the open upstream PR emilk/egui#8822 (`crates/epaint/PATCH.md`).
- **The vendored renderer moves to 0.29.0**: its egui dependency and its list API changed.

## [0.3.5] - 2026-11-13

Thai and Hebrew text get proper fonts, and display formulas stop widening the reading column.

### Bug Fixes
- **Thai renders, and Hebrew is no longer set in a monospace face (#237).** The system font lookup can answer a script with a single fallback font that is useless for prose: on a stock Arch system Thai resolved to `Misc Fixed`, a bitmap font that cannot be loaded, so Thai showed as empty boxes even with Noto Sans Thai installed, and Hebrew resolved to `Liberation Mono`. Script fallbacks now skip monospace faces, then try fonts named after the script (`Noto Sans Thai`, `Noto Sans Hebrew`) and the generic sans-serif fonts, and keep a monospace answer only as a last resort. Arabic joining and right-to-left order are unchanged; they remain #108.
- **Text after a display formula wraps at the reading column again (#236, #238).** With Full Width off, every paragraph after a `$$…$$` formula wrapped 8 px past the column for the rest of the document. The formula was surrounded by spacing calls that, in the renderer's horizontal row layout, added width rather than height; they are gone, and the formula is also centered exactly on the column now. Vertical layout is unchanged.

### Internal
- **The vendored renderer moves to 0.28.8**, carrying #238.

## [0.3.4] - 2026-11-13

Long math-heavy documents scroll all the way to the end, and the reading column is centered.

### Bug Fixes
- **Long documents scroll to their real end, and the reading column stays put (#207, contributed by [@PhillipChaffee](https://github.com/PhillipChaffee)).** On math-heavy documents the scroll range stopped short of the end: the scroll clamp used the document height measured before formula images finished loading, so the last paragraphs could not be reached at all. The clamp now uses the size the current frame reports, the document ends with two lines of padding, and the scroll range no longer grows when scrolling past the end. With Full Width off, the reading column is centered and lists and headings wrap at its edge. The scrollbar is always shown, so it can no longer appear and disappear at the scroll edges, changing the column width each time.

### Internal
- **The test suite runs on Windows (#233).** CI previously only compiled the tests there. A Windows companion to the link-resolution table now pins drive-letter, `file:///C:/…` and UNC behaviour (#141), and the first run found one Unix-only test fixture, now fixed.
- **The vendored renderer moves to 0.28.7**, carrying #207.

## [0.3.3] - 2026-11-13

The tab bar can be hidden, email addresses and links in headings work, and text-style emoji stay monochrome.

### Features
- **Email addresses are clickable (#228).** A plain `name@example.com` in prose becomes a `mailto:` link, as on GitHub; addresses in code stay literal.
- **Links in headings render inline, and bare URLs in headings are clickable (#229).** A `[link](…)` inside a heading used to be drawn in body size on top of the words after it; it now flows with the heading text at heading size. Bare URLs in headings become links like they do in prose.
- **Hide the tab bar (#208, #226).** **View → Show Tab Bar** turns it off for single-document reading, and the choice is remembered. While the active document is in Edit mode the bar stays visible, because it holds the Preview | Edit toggle and the unsaved-changes marker. Edit mode is also reachable without the bar, from **View → Edit Mode** or **Ctrl+E**.

### Bug Fixes
- **Text-style emoji stay monochrome (#230).** An emoji followed by U+FE0E (text presentation), such as `🚀︎`, is drawn from a monochrome face instead of in color, the counterpart of 0.3.2's `❤️` fix.

### Internal
- **The vendored renderer moves to 0.28.6 (#231)**, carrying the email and heading-link changes.
- **The renderer's macro compile-fail tests run on stable only (#227)**, so `cargo test` in the renderer workspace no longer fails on nightly over reworded compiler messages.

## [0.3.2] - 2026-11-12

Bare URLs become links, ❤️ is red again, and the release pipeline now builds every channel before a tag is pushed.

### Features

- **Bare URLs are clickable, as on GitHub (#220, issue #209).** A URL written without link syntax, such as `https://github.com/aydiler/md-viewer/issues` in the middle of a sentence, now renders as a link and opens on click. It follows GitHub's extended-autolink rules: `https://`, `http://` and `www.` addresses are recognized, trailing punctuation such as `.`, `,` or `!` stays outside the link, a closing parenthesis is kept only when it balances one inside the URL (so `https://en.wikipedia.org/wiki/Foo_(bar)` links whole), and `www.` addresses open as `http://`. URLs inside existing links, inline code and code blocks are left alone, and search highlights and right-click copy work on them like on any other link. Not yet covered: email addresses, URLs inside headings, and URLs that contain a backslash escape.

### Bug Fixes

- **❤️ renders in color (#218).** Since 0.3.1 the color emoji font only claims characters that are emoji by default, so UI symbols keep their text glyphs. `❤️` is U+2764 followed by the emoji presentation selector U+FE0F, and U+2764 alone is not a default emoji, so it — and the `:heart:` shortcode — fell back to a white text heart. The selector now picks the color face for the character before it. A bare `❤` without the selector stays a text glyph, as intended.

### Internal

- **The release workflow has a dry run (#219, #221).** `gh workflow run release.yml --ref main` builds Linux, macOS, Windows and the snap on the release's own runner images and publishes nothing. It also builds the exact package `cargo publish` uploads, against epaint from crates.io, so a crates.io-only compile error like the one fixed in 0.3.1 (#215) now fails before a tag instead of after it.
- **The vendored renderer moves to 0.28.5**, carrying #220's link detection.

## [0.3.1] - 2026-11-12

Color emoji, a simple editor, tables that fill the pane, and three fixes for problems that only showed up on users' machines, never on the build machine.

### Features

- **Color emoji in documents (#204).** Emoji now render in full color from the system's `NotoColorEmoji.ttf`. Stock egui cannot draw color glyphs, so md-viewer ships a vendored epaint 0.33.3 that rasterizes color-bitmap glyphs through swash. The color face only claims characters that are emoji by default, so UI symbols such as ▶ ⚠ ✔ keep their text glyphs. A bundled monochrome Noto Emoji face covers anything the color font lacks. The app chrome no longer uses emoji at all: the explorer draws vector file and folder icons.

- **Preview / Edit toggle with Ctrl+S save (#205).** A segmented **Preview | Edit** switch in the tab bar turns the active tab into a plain Markdown text editor. **Ctrl+S** saves atomically (a temporary file, then a rename), a dot marks unsaved changes, and the file watcher never overwrites a buffer with unsaved edits. The scroll position carries across the switch in both directions.

- **Tables fill the pane, and Full Width is the default (#211, contributed by [@nsrshishir](https://github.com/nsrshishir)).** Tables narrower than the pane stretch their columns proportionally to fill it, and re-fit whenever the pane width changes: window resize, the Full Width toggle, or a sidebar drag. This replaces the sticky column widths from 0.3.0 (#201). **Full Width** is now on unless you turned it off before, and **Ctrl+Shift+W** toggles it. Two bugs were fixed before merge: after the right sidebar snapped back to its minimum, a table could stay short of the pane until the next resize, and Ctrl+Shift+W also closed the current tab.

### Bug Fixes

- **A window on a hidden workspace no longer freezes when its file changes (#210, contributed by [@Emkai](https://github.com/Emkai)).** On Wayland, a reload while md-viewer sat on a non-visible workspace blocked the UI thread inside `eglSwapBuffers`. The driver waits there for a frame callback, and compositors do not send frame callbacks to hidden windows, so the compositor eventually reported the app as not responding. Driver vsync is now off on Wayland, where the compositor already prevents tearing and winit paces redraws on frame callbacks without blocking. X11 keeps vsync. It was found on Hyprland with Mesa and reproduced and verified on KWin with the NVIDIA driver.

- **The snap opens the native file picker (#206, #213).** Inside the snap, File → Open fell back to a basic Tk dialog, because the check for the desktop file-chooser portal ran the `gdbus` command, which the snap does not contain. The check now queries the portal directly over D-Bus from inside the app.

- **The bundled emoji font actually loads (#214).** The monochrome emoji font from #204 was read at runtime from a path that only existed on the machine that built the binary, so every distributed build silently lacked it. It is now embedded in the binary. Debian and Ubuntu's location for `NotoColorEmoji.ttf` was added to the search list.

- **`cargo install md-viewer` builds again (#215).** The color-emoji code used a field that only exists in the vendored epaint. `cargo publish` ignores that patch, so the crates.io package could not compile. Color emoji is now the `color-emoji` cargo feature: on by default in every source build, and off in the published crate, which uses the bundled monochrome emoji instead.

### Internal

- **CI is pinned to `ubuntu-24.04` (#212).** `ubuntu-latest` had moved to 26.04, which would also have raised the glibc requirement of the Linux release binary. Package installs now retry and time out instead of hanging for 30 minutes when the Ubuntu mirrors are unreachable.
- **The vendored renderer moves to 0.28.4**, carrying #211's table changes.

## [0.3.0] - 2026-09-13

Fonts got a real settings surface, and wide tables stopped escaping the reading pane.

### Features

- **One Fonts menu with presets, text sizes, and a family picker that always works (#200, #202).** The two old font entries — a family picker plus a preset submenu — are now a single **View → Fonts…** dialog holding all three choices: a **Preset** row (Default / GitHub / VS Code, emulating each viewer's font stacks), a **Text Size** row (14–24 px, shared by every preset), and a searchable **Family** list. Every family that appears in the list is guaranteed to take effect: fontique's raw enumeration reports 742 names for 317 actual families on a stock Linux system — localized and weight-instance aliases ("Noto Sans Black") resolve to the base family's regular face, and script-only families (emoji, symbol, Indic) cannot cover Latin text at all, so picking them silently fell back to the default. The picker now offers one canonical name per family, filtered by the same Latin-coverage gate the installer applies, computed off the UI thread (≈0.5 s, with a scanning note in the dialog until it lands). Presets drive the code font and line heights; a picked family leads the body chain, and the dialog says so inline.

- **Font stacks resolve through fontique (#200).** The preset and fallback resolution moved from hardcoded path lists to fontique's platform collection, which delegates to fontconfig on Linux, DirectWrite on Windows, and CoreText on macOS — so the emulated stacks pick up each platform's real substitutions (Segoe UI → Adwaita Sans on modern GNOME, for instance) instead of a Linux-only guess.

### Bug Fixes

- **Wide tables no longer slide under the sidebar, and column widths survive sidebar resizes (#201).** Two defects, one investigation: tables could be dragged over the right sidebar while code blocks went above it, and every sidebar nudge reset hand-resized table columns. The overlap traced to a width policy, not the clip — table columns persisted user-resized widths and never re-shrunk, so *any* pane shrink overflowed and reset *every* time. Widths now rescale proportionally when a shrink still fits (floored at per-column minimums), while deliberate column drags — which egui satisfies by growing the dragged column rather than redistributing — are never punished. Sidebar-drag verification drove the pane-clip regression suite in the vendored renderer.

### Internal

- **The vendored renderer moves to 0.28.3** with the pane-clip width caps above.
- **The AUR `md-viewer-git` PKGBUILD disables makepkg LTO**, which broke with recent rustc on this package's profile.

## [0.2.2] - 2026-09-12

Two rendering fixes that took opposite roads to confidence — one reproduced only after the right instrument was built, the other verified in both directions — plus the first fragment navigation.

### Features

- **Choose the document font (PR #119, contributed by [@Pat9496](https://github.com/Pat9496)).** **View → Font** opens a searchable picker of every installed system font family, with a pinned System Default row; the choice persists across restarts, and an unknown family falls back to auto-detection with a logged warning instead of failing. A scanned-fonts cache and a precomputed lowercase copy keep the filter allocation-free while it is open. The same PR adds **View → Smooth Text Rendering**, which turns off egui's text pixel-rounding for readers who prefer smoother glyph edges over crisp ones.

- **Fragment links land on the heading they name (#141).** `guide.md#section` opened the document and dropped the anchor; same-document `#section` links did nothing at all. Both now navigate: the fragment is matched against the document's headings using the GitHub anchor convention (`#settings--config` matches a `Settings & Config` heading, and the first `h1` anchors to the top of the page), and the tab lands on it through the same cached-position-plus-corrective flow outline clicks use — so image-heavy documents land just as accurately. Ctrl+click carries the fragment into the new tab, and opening an already-open document at a fragment focuses the tab *and* scrolls instead of silently dropping the anchor. Unmatched fragments stay no-ops rather than errors, and classification is untouched: `guide.md?v=2#s` still names `guide.md`, and `%23` remains a literal hash.

### Bug Fixes

- **A scroll offset that outruns the content extent no longer paints a blank frame (#140).** The candidate path survived every previous attempt at evidence: fixtures built to shrink the document under a deep scroll never stranded the offset, the runtime probes reported zero `OFFSET>EXTENT` frames across thousands of instrumented frames, and the screenshot guards sample settled states — a one-frame artifact was outside their reach by construction. An in-process regression test now drives single frames and sees it directly: store an offset past the measured extent, render one frame, and the document clip paints nothing. The mechanism is the render ordering: egui's `show_viewport` computes the viewport window from the stored offset unclamped, the slice is selected for that window, and the scroll clamp only ran after `show_viewport` returned — correcting the *next* frame. The fix clamps a persisted or requested offset that starts beyond the content end *before* viewport selection, snapping it to the deepest scrollable position; near-bottom offsets are untouched, so normal scrolling at the end of a document never fights the scrollbar allowance, and egui's own post-layout clamp remains in place. With the fix the same frame paints 49 text shapes where it previously painted none.

- **List markers sit on the optical centre of their item text (#196).** Text after a bullet or a number hung a little low: measured in the renderer harness, the dot's centre sat 6.18 px above the text baseline where the lowercase optical centre is 4.50 px up — about 1.7 px high. The cause was not the one the code assumed. The marker box resolved its line-height multiplier against `text_style_height` (the font's natural ≈1.2× height, so a 27.6 px box where the text's line box is 24 px), and the marker centred itself at `box bottom − raw/2`, a compensation tuned for a box offset rather than derived from text metrics — the boxes were 6 px apart at every edge, so nothing bottom-aligned. The direct fix made both markers worse, because shortening the box destroys the compensation while leaving the offset in place. egui anchors a wrapping label's galley at the cursor's top edge and sizes its first row from the cursor's height at label time, so a marker position computed before the item text exists is wrong by construction. The renderer now reserves the marker's slot in `start_item` and paints it immediately before the item's first text is laid out, reading the baseline from a reference galley laid out exactly as the label will be: the dot centres on `baseline − x-height/2` from the `x` glyph's own metrics, the ordered number keeps its baseline alignment through its own glyph metrics, and task checkboxes, inline images and wrapped first lines are handled because the position is computed after everything sharing the line has been allocated. Items whose first content is not text fall back to flushes at item start and item end. The vendored renderer moves to 0.28.2 with the same fix, and a painted-geometry test pins the marker to within a pixel of the optical centre across body sizes, pixel and multiplier line heights, checkboxes and wrapped items.

### Internal

- **The vendored renderer is at 0.28.2.** Carries the list-marker alignment fix above plus the scroll-overshoot pre-selection clamp, both landed on main before this tag so `check-fork-publishable` passes and the release's `publish-crates` job can publish the fork before md-viewer — which also restores crates.io parity after 0.2.1 shipped to the other channels without a crates.io upload.

## [0.2.1] - 2026-09-10

A short follow-up to 0.2.0: one link-handling feature, one silent failure made visible, and the viewport slicer's range selection made permanently observable.

### Features

- **Copy a link's address from its context menu (#169, PR #175).** A link's URL could not be obtained without following it, and following it hands the URL to `open_url` — on the reporter's desktop that opens a browser instance without their login session, which makes the link useless for a site they are authenticated to. Hover showed the URL but offered no way to take it, and the label is `.selectable(false)`, so Ctrl+C had nothing to act on either. Right-click now offers **Copy Link Address** on both link kinds, copying the destination as the document spells it: for an external link that is the URL, and for one this viewer resolves itself the source spelling is the honest answer, because the resolved path depends on which document is open and would mean nothing pasted elsewhere. Ctrl+C is deliberately not included — it needs "the link under the pointer" as tracked state plus a document-level key handler that does not steal Ctrl+C from text selection. Verified end to end on Xvfb by reading the X CLIPBOARD selection before and after; there is no automated test, because the crate's harness inspects painted shapes and drives no input, so an opening context menu is out of its reach.

### Rendering and layout

- **The divider and its neighbouring scrollbar stop flickering under a stationary pointer (#139, PR #194, hypothesis and fix by [@RichardCao](https://github.com/RichardCao)).** egui's floating scrollbar animates its width between 2 px and 10 px on hover, and a dormant floating bar is hidden by opacity rather than by being thin — so that width governed the bar's *interact* rect and nothing visible. Beside a panel divider the growing and shrinking rect claimed and released the pointer on alternating frames, and at the one pixel just outside the resize handle the two never settled. Pinning the width to a constant removes it. Measured on a virtual display with the pointer held still: on the previous build exactly one x position cycles through four states in both the painted pixels and the cursor shape, with its neighbours stable across twenty frames; with the fix, none. `scripts/hover-stability.sh` is that measurement, checked in as a third manual guard — it covers what the two screenshot guards cannot, because they sample settled states and an oscillation never settles.

- **Dense tables trade a little horizontal overflow for much less height (#118 Phase 2, PR #182, contributed by [@RichardCao](https://github.com/RichardCao)).** When a table's header-word floors already exceed the visible column budget — so sideways scrolling is unavoidable regardless — the renderer now scores a small bounded set of wider layouts and picks the narrowest one that captures 90 % of the available row-height reduction. The added width is capped at `min(160 px, 30 % of the floor total, natural total − floor total)`, and the horizontal viewport is unchanged, so the extra width is scrollable overflow rather than a wider reading column. Below that threshold nothing changes. Every candidate in the set is scored with no early exit, because the height curve is not monotonic: a fixture whose curve dips and recovers is checked in, so a later reader who assumes otherwise gets a failing test rather than a plausible-looking result.

### Bug Fixes

- **A link whose destination cannot be decoded is reported instead of doing nothing (#141, PR #191).** A destination whose percent escapes are not valid UTF-8 — `bad%FF.md` — passed the check that decides which links are local, so it rendered as an internal link, and clicking it produced no navigation and no error whatsoever. It now reports through the same error bar as a missing file. Two neighbouring inconsistencies went with it: a protocol-relative destination such as `//host/path` was read as an absolute filesystem path and treated as a local Markdown link, and is now external; and a query string was kept in the file name by the resolver while the link check rejected it, so `guide.md?v=2` is now stripped like a fragment and both agree. The check and the resolver share one classification, so they can no longer disagree — which is what made the first defect possible.
- **A missing link target is reported instead of ignored (part of #141, PR #181, contributed by [@RichardCao](https://github.com/RichardCao)).** Clicking a Markdown link whose file does not exist did nothing at all: the shared resolver turned the canonicalization failure into a silent no-op. It now returns the error, and plain click and Ctrl/Cmd+click both route through one result handler that feeds the existing error bar — `Unable to open missing.md: No such file or directory (os error 2)`. The current document, tab set and navigation history are left untouched. Bare-filename discovery stays existence-gated, so only an explicit Markdown link can report a broken target.

### Internal

- **The viewport slicer reports how it chose its event range (#140, PR #176).** `MDV_DIAG_SLICE` reports where a slice is *placed*, which on #167 correctly excluded the placement hypothesis and could say nothing about what was actually wrong — the cause was in how the event *range* had been chosen, where the `partition_point` that bounds the range from above had collapsed to 1, so the range ended at event 11 of 63. `MDV_DIAG_SPLIT` now prints both `partition_point` results and the viewport against `page_size.y`, marks an offset past the extent, and dumps the split-point table only when the selection is degenerate. It reports on every frame, so silence from it is evidence rather than an absence of it.
- **A plain `cargo test` works in the renderer workspace again (PR #185).** `commonmark!` and `commonmark_str!` exist only under the `macros` feature, but no `[[example]]` section declared `required-features`, so Cargo built `examples/macros.rs` and `examples/mixing.rs` in every configuration and the command aborted with 16 `cannot find macro` errors before running a single test — a failure that reads like a broken checkout rather than a missing flag, and the cost issue #122 attributed to the two-workspace split. The renderer suite now runs with no feature list at all: 0 tests to 148. The same defect in a crate-level doctest is gated on the feature rather than marked `ignore`, because rustdoc compiles a doctest with the crate's own cfgs, so the check survives where the macro exists.
- **The vendored renderer is at 0.28.1 (PR #180).** 0.28.0 published with the v0.2.0 release, so the fork's workspace version was bumped for the changes that have landed since.

## [0.2.0] - 2026-09-07

The largest release so far: 74 merged pull requests, 38 of them from [@RichardCao](https://github.com/RichardCao) — just over half of the release — plus the colour customization from [@Pat9496](https://github.com/Pat9496). Viewport-clipped rendering is back on for long documents, tables were rebuilt around content-driven column widths, and font fallback now asks the platform instead of guessing family names.

### Features

- **Local Markdown references open in the viewer (PR #78, contributed by [@RichardCao](https://github.com/RichardCao)).** Links are discovered from CommonMark events rather than a regex, so bare paths, inline-code file references, absolute paths and `file://` URLs all navigate; percent-encoded relative paths such as `docs%20with%20spaces/guide.md` are decoded. Code blocks stay excluded. Regular click navigates in place, Ctrl+click opens a new tab.
- **Selection highlight and link colors are customizable (PR #120, contributed by [@Pat9496](https://github.com/Pat9496)).** A **View → Colors…** dialog sets the highlight color used for tabs, list entries and text selection, plus the link text color. Both persist across restarts, and "Reset to Default" returns to the theme's stock color.
- **YAML frontmatter renders as a key/value table (PR #128).** A leading `---` block was previously shown as a raw fenced blob or dropped entirely. It now renders the way VS Code does, as a flat two-column table. Deliberately not a YAML parser: anything that is not a top-level `key: value` line — nested mappings, sequence items, folded scalars — is appended to the preceding value verbatim, so no source text is lost. A value longer than its column wraps inside the content width rather than being clipped (PR #171); the column is derived from the reading-width bound, so a long value cannot widen the content column and clip the prose of the blocks below it either.
- **Formula size follows typography, not UI zoom (PR #130).** **View → Formula Size** (100 / 110 / 125 / 150 %) scales rendered math independently of Ctrl+±, so formulas can be enlarged to match surrounding prose without magnifying the whole interface. The setting persists, and the math raster cache is keyed by the quantized size so switching back and forth reuses existing rasters.
- **Tables follow the Full Width setting (PR #114, contributed by [@RichardCao](https://github.com/RichardCao)).** Previously prose obeyed the reading-width cap and tables always spanned the pane. Both now respect the setting in both directions, with the visible frame kept inside the bound by deriving its padding and stroke budget from `Frame::total_margin()`. Cached resizable column widths reset when the bound changes, so tables reflow; a stable bound still preserves manual resizing.
- **Side panels show full labels and resize freely (PR #79, contributed by [@RichardCao](https://github.com/RichardCao)).** Explorer and Outline entries scroll horizontally instead of truncating, the upper width limit is gone, and each panel's width is persisted and restored — with invalid stored values (NaN, infinite, undersized) sanitized on load.
- **`--version` prints the version (PR #127).** The flag was declared but never wired to anything.

### Rendering and layout

- **Viewport clipping restored for long documents (#93, PR #96, contributed by [@RichardCao](https://github.com/RichardCao)).** Rendering resumes only after complete top-level blocks, split coordinates are stored relative to the document origin, and the visible slice is placed in an absolute child rectangle following egui's `show_rows`, so skipped height cannot inflate the document extent. The bootstrap `ScrollArea` content size is the canonical document height. Cached geometry is invalidated when image sizes change or async math and Mermaid rendering completes.
- **Viewport slices reproduce the bootstrap's layout (PR #113, contributed by [@RichardCao](https://github.com/RichardCao)).** After #96, a document with a long table stopped scrolling at the end of the table, painted everything below it blank, and shifted the table to the right. Three separate divergences between the measuring pass and the painting pass: the slice recomputed its own content column, was bounded to a fixed-height rect that inflated the reported extent, and never reset line state because it keyed the reset off event 0. Markdown table identity is now derived from document and source position so column state stays stable, and search correction is consumed as a one-frame full-render request.
- **A table reserves its own height, not everything below the cursor (PR #131).** `egui_extras` reserves the height of skipped rows only once it reaches the first *visible* row, so a table lying entirely above the viewport reserved nothing and collapsed to zero height — everything below it laid out too high, and an outline click landed about a third of the way to its target. Each table now reserves its computed height directly.
- **Fitted table columns follow content demand, and header words stay whole (#112, PR #115, contributed by [@RichardCao](https://github.com/RichardCao)).** When columns have to be squeezed into the available width, the old policy found one common cap and applied `min(desired, cap)` to every column — so `[200, 400, 300]` in 600 px all became 200, and a column with twice the content demand of its neighbour gained nothing from it. Allocation now blends max-min fairness with proportional unmet demand, distributing only the width above each column's floor by exact sorted water-filling. The floor is the widest word in that column's header, so a short label like `Required` is no longer split mid-word into `Require` / `d`. Hard minimums, natural-width bounds, compact-table behavior and horizontal overflow are unchanged, and Markdown and HTML tables get the same treatment.
- **Fitted table columns are optimized for wrapped height (#118, PR #157, contributed by [@RichardCao](https://github.com/RichardCao)).** The allocator was fair but height-blind: it never asked whether another few pixels for a column would remove a wrapped line. A bounded deterministic search now refines the initial widths above the existing word floors, measuring real row heights — capped at 4096 cells and eight passes, cached by content, bound, typography, pixel scale and math scale. On a six-column prose table the table shrank from 647 px to 573 px, with the first row going from five lines to four. Header word floors are untouched, so `Required` still cannot break mid-word, and dense tables where every column already sits at its floor are deliberately left for a separate policy decision.
- **Mixed table cell content is measured, not guessed, and cell boundaries stop taking up space (PR #116, contributed by [@RichardCao](https://github.com/RichardCao)).** Row height came from a heuristic — count the chunks a long inline-code token would wrap into, take the maximum — which saw nothing of the text, inline HTML and footnote references beside it. Cells are now laid out for real with egui galleys, accumulating across the wrapped row. Separately, `parse_row` was keeping each `End(TableCell)` marker as the first event of the next cell, and the renderer painted that structural event as a two-space label: roughly 6 px of first-line indent that the height measurement never saw, which near a wrap boundary added a line and clipped the last one. Documents get slightly shorter, because rows are no longer over-allocated.
- **Long table cell text wraps instead of scrolling away (#71, PR #98, contributed by [@RichardCao](https://github.com/RichardCao)).** Columns are sized from their natural content widths, then wide columns are fitted into the available viewport while narrow ones are preserved. Labels wrap at their actual resizable column width and heterogeneous row heights are recomputed from the current widths. Horizontal scrolling remains when minimum widths cannot fit.
- **Images reserve their height in table rows (PR #129).** A row containing an image was sized as if it held only text, so the image overlapped the rows beneath it. Row height now takes the observed image size when it is known and a bounded estimate before the image has loaded — and the observed-size cache marks layout dirty on the *first* write, which it previously skipped because `HashMap::insert` returns `None` for a new key.
- **The outline uses CommonMark heading positions (PR #83, contributed by [@RichardCao](https://github.com/RichardCao)).** Entries are built from pulldown-cmark heading events instead of a line regex, so formatted headings, inline code, links, Setext headings and every code-block form are handled. Positions are keyed by original source byte offset, which keeps duplicate and emoji-shortcode headings distinct without depending on rendered title text.
- **Table formulas keep their absolute bars (PR #75, contributed by [@RichardCao](https://github.com/RichardCao)).** Bare vertical bars inside math pairs were read as table cell delimiters, so `\(\operatorname{EW}[|\Delta OI|]\)` split into extra cells. They are protected before CommonMark table parsing and decoded before reaching the math backend, with source ranges preserved.
- **Tall formulas no longer clip in table cells (PR #76, contributed by [@RichardCao](https://github.com/RichardCao)).** Typst vector frames are expanded before rasterization so glyph ink outside the nominal layout bounds is kept, the measured inline height is cached, and rows reserve the actual formula height. Fixes fractions, integrals and bold symbols being cut off.
- **Font fallback asks the platform (#106, PR #107, contributed by [@RichardCao](https://github.com/RichardCao)).** The hardcoded list of installed family names is replaced by Fontique discovery against CoreText, fontconfig and DirectWrite, using generic and ISO 15924 script fallbacks for the system locale. Glyph coverage is verified per face — including families that split Latin, Thai or Devanagari across separate faces — collection face indices are preserved, and true bold faces are paired with each selected regular fallback. No family names are hardcoded any more.
- **CJK text inside math renders real glyphs (PR #77, contributed by [@RichardCao](https://github.com/RichardCao)).** Fontconfig is asked for a sans-serif face covering Simplified Chinese, added to the Typst font collection as a fallback only, without hardcoding distribution-specific names.

### Robustness

- **Non-`file:` URI schemes are no longer treated as filesystem paths (#141, PR #154, contributed by [@RichardCao](https://github.com/RichardCao)).** The classifier was a denylist — `http`, `https`, `mailto`, `tel`, `ftp` — so anything else ending in `.md`, `.markdown` or `.txt` fell through to path handling: `data:text/plain,x.md`, `javascript:void(0)/x.md` and `unknownscheme://host/a.md` were all registered as local links. Nothing was ever executed; resolution simply failed, so such a link was **swallowed** — neither navigated nor handed to the browser. Schemes are now recognized by the RFC 3986 grammar and only scheme-less paths and `file:` URIs are treated as local, with Windows drive letters kept as paths.
- **A link resolves the same way with and without Ctrl (PR #147).** Plain click and Ctrl+click went through two different resolvers: the Ctrl path percent-decoded and understood `file://` after #78, the plain path still did a raw join. So `docs%20with%20spaces/guide.md` opened in a new tab on Ctrl+click and, on a plain click, looked for a directory literally named `docs%20with%20spaces`, found nothing, and did nothing — no navigation, no error, no feedback. Both paths now share one resolver.

- **A failed read no longer destroys the open document (PR #86, contributed by [@RichardCao](https://github.com/RichardCao)).** Read failures were swallowed and an empty document opened in place of the real one, taking the navigation history with it. Content is applied only after a successful read, history is mutated only after navigation succeeds, and startup, open, reload and navigation errors all surface in the existing error bar.
- **Watcher recovery is bounded for real (PR #85, contributed by [@RichardCao](https://github.com/RichardCao)).** The retry counter reset whenever watcher *construction* succeeded, so repeated disconnects before the first event restarted forever. User-requested starts are now separated from automatic recovery, the limit is enforced, and a bridge thread that fails to start is reported instead of panicking.
- **File dialogs fall back to Tkinter on minimal Linux installs (PR #80, contributed by [@RichardCao](https://github.com/RichardCao)).** Availability of an XDG desktop portal is checked before taking the native path; where neither the portal nor Zenity can serve the desktop, a Python Tkinter dialog handles both file and folder selection, preserving non-UTF-8 path bytes. Configured desktops are unaffected. Dependencies are documented per distribution (PR #105).
- **A saturated math queue retries instead of dropping the formula (PR #103, contributed by [@RichardCao](https://github.com/RichardCao)).** Enqueue failures were silent; they are now reported and a prompt repaint is requested so the job is retried as workers drain.
- **`commonmark_str!` resolves paths from the invoking manifest (PR #102, contributed by [@RichardCao](https://github.com/RichardCao)).** The macro tried rustc's raw working directory first and baked the proc-macro crate's own manifest path into every build, which could select a same-named file from the dependency source tree.

### Performance

- **Explorer scans run off the UI thread (PR #84) and refresh only what changed (PR #87)** — both contributed by [@RichardCao](https://github.com/RichardCao). Local and GVFS root scans no longer block the UI, expansion state is restored when an async result lands, stale results whose root has changed are ignored, and there is a synchronous fallback if thread creation fails. Watcher events rescan only the affected parent directories, leaving unrelated loaded subtrees intact.
- **Math rendering uses one shared worker pool (PR #92, contributed by [@RichardCao](https://github.com/RichardCao)).** One OS thread per formula is replaced by a process-wide pool sized from the existing `math_concurrency()` policy, with queued jobs bounded at 64 and retried on a later repaint. Texture cache keys now include exact foreground and background colors.
- **SVG and data-URL caches are bounded (PRs #88, #89, #100, #101, contributed by [@RichardCao](https://github.com/RichardCao)).** MIME-detected SVG rasters are capped at 64 MiB with LRU eviction, and the trim loop — previously quadratic in cache size because it recomputed the total and rescanned for the LRU entry per eviction — now computes and sorts once. Encoded data URLs above 16 MiB are rejected before parsing, the decoded cache is bounded at 64 MiB including key memory, one-thread-per-URL decoding is replaced by two reusable workers behind a four-job queue, and cache keys and jobs share one `Arc<str>` instead of duplicating a 16 MiB string. SVG options and system-font scanning are deferred until the first MIME SVG is actually rendered.

### Build, packaging and CI

- **MSRV raised to Rust 1.89 (PR #90, contributed by [@RichardCao](https://github.com/RichardCao)).** The enabled Typst 0.14.2 dependency graph requires it, so the previous 1.80/1.76 declarations were not buildable contracts.
- **CI covers the vendored renderer workspace (PR #91, contributed by [@RichardCao](https://github.com/RichardCao)).** Root cargo commands compile the path-patched renderer as a dependency but never ran its own unit, integration, doctest, example or proc-macro tests. A dedicated job now lints and tests all three fork crates with the feature sets md-viewer uses — which immediately exposed stale example and doctest imports left over from the `*_extended` rename.
- **`rustls-webpki` bumped in the vendored lockfile (PR #97)** for GHSA-82j2-j2ch-gfr8.
- **A deep-scroll regression guard (PR #126).** `scripts/scroll-regression.sh` walks a generated table-heavy fixture in 150 steps of 3 wheel clicks and fails on an empty document pane or on scrolling that stops advancing before the bottom. It needs Xvfb, xdotool and ImageMagick, so it does not run in CI — and it found three defects that all three CI jobs passed, including #125.
- **The cross-platform check builds test targets too (PR #155).** `cargo check --locked` compiles only the default targets, so a test behind `#[cfg(target_os = "windows")]` was not merely unexecuted on Windows — it was never compiled anywhere. #154's drive-letter assertion guards the one branch Linux cannot exercise and had nothing building it. `--all-targets` closes that; still `check` rather than `test`, since running the suite on three platforms is a separate decision.
- **macOS and Windows are checked on every pull request (PR #138, contributed by [@RichardCao](https://github.com/RichardCao)).** All three CI jobs ran on `ubuntu-latest`, so the first Windows compile error surfaced at tag time: v0.1.16 needed three release runs because `Build (windows-x86_64)` failed with ``error[E0433]: cannot find `unix` in `os` ``, fixed afterwards by #70. A `cargo check --locked` on `macos-latest` and `windows-latest` now runs in the PR that would introduce it.
- **The two workspaces are checked for drift (PR #137, contributed by [@RichardCao](https://github.com/RichardCao)).** `scripts/check-workspace-sync.sh` fails when the renderer workspace version, the root dependency, and the `[patch.crates-io]` entries disagree, when either lockfile is stale under `--locked`, or when Cargo reports an unused patch. A fork version bump touches five places by hand; missing one produces a failure that looks like something else entirely. Deliberately a guard for the current two-workspace layout, not a decision on #122.
- **The backend builds without default features again (PR #136, contributed by [@RichardCao](https://github.com/RichardCao)).** Two `math_cache_hash` tests were not gated behind the `math` feature that compiles the function they exercise, so `--no-default-features` failed with `E0425` even though the library supports that configuration. The renderer CI job now exercises it.
- **Compiler warnings cleared (PRs #104, #109, contributed by [@RichardCao](https://github.com/RichardCao)),** including cross-platform ones.
- **The crates.io token is validated before anything is built (PR #135).** `md-viewer` had been stuck at 0.1.15 on crates.io since 2026-07-23, and the fork crates at 0.25.0, because the release token expired: the v0.1.16 and v0.1.17 runs both failed with `403 Forbidden: authentication failed`. It went unnoticed because `publish-crates` runs last — by the time it fails, the snap, both AUR packages and the GitHub Release have already published, so the release looks delivered. A read-only `GET /api/v1/me` in the `validate` job now fails in a second, before anything is built, and names the fix. **The expired token itself still needs replacing.**
- **The release runbook no longer tells you to destroy the changelog (PR #132).** It instructed `git-cliff -o CHANGELOG.md`, which this project's non-conventional commit history turns into a sparse file with whole versions missing.

### Wording

- **The plus button says "Open File in New Tab" (PR #81, contributed by [@RichardCao](https://github.com/RichardCao)),** consistently across the File menu, MCP widget metadata, shortcut tables and README. md-viewer has no empty-tab state, so "New Tab" described something the app cannot do.

## [0.1.17] - 2026-08-22

### Features

- **LaTeX `\(...\)` and `\[...\]` math delimiters now render (#60, PR #73).** Markdown written in LaTeX/Pandoc style previously stayed literal; paired delimiters are converted on an in-memory copy before parsing and every event range is mapped back to the original text, so search highlighting stays exact. Inline code, fenced and indented code blocks, and raw HTML are never converted; escaped (`\\(`) and unmatched delimiters stay literal.

### Bug Fixes

- **GNOME dock icon matches the running window (#62, PR #72).** The window never reported a Wayland `app_id`, so GNOME could not associate it with the pinned `.desktop` entry and showed a second generic icon. The app now sets `app_id: md-viewer`, matching the shipped desktop file's `StartupWMClass`.

## [0.1.16] - 2026-08-22

### Features

- **Tables use the full content pane (#64, PR #67).** In reading mode the whole document is laid out at the prose width (~600 px), and wide tables were clipped at that column with their right side unreachable. Markdown and HTML tables now escape the reading column and span the entire content pane, horizontally scrolling within it when still wider; prose keeps the reading width and small tables continue to hug their columns.
- **LaTeX `\operatorname` / `\operatorname*` render (PR #58, contributed by [@RichardCao](https://github.com/RichardCao)).** amsmath named operators emitted by mitex map to Typst `math.op`, so formulas like `r_{\text{dir}}=\operatorname{sign}(x)` no longer fail.

### Bug Fixes

- **App starts on Ubuntu 26.04 Wayland sessions where the snap cannot reach the compositor (#65, PR #66).** winit commits to exactly one backend from the environment and never falls back, so an unusable `WAYLAND_DISPLAY` aborted startup even with working Xwayland. md-viewer now probes the Wayland socket before creating the event loop and falls back to X11 when it cannot be connected.
- **Linked SVG badges render completely (PR #63, contributed by [@RichardCao](https://github.com/RichardCao)).** Three compounding issues in badge rendering fixed: image-only links no longer reset the wrapped-row cursor (badges overlapped), SVGs served with `image/svg+xml` but without a `.svg` URL extension are decoded via a MIME-aware loader, and the `sans-serif` alias resolves through Fontconfig when fontdb maps it to an uninstalled face.
- **Fonts are discovered from the system instead of hard-coded paths (#59, PR #61, contributed by [@RichardCao](https://github.com/RichardCao)).** A paired regular/bold sans family plus CJK/script fallbacks are selected via fontdb with locale-aware SC/TC/JP/KR priority and glyph-coverage checks; TTC face indices are preserved.

## [0.1.15] - 2026-07-23

### Bug Fixes

- **Snap no longer crashes on X11 sessions (#55, diagnosed and fix verified by [@HartmutLeister](https://github.com/HartmutLeister)).** The strictly-confined snap aborted at startup on X11 (`Library libxkbcommon-x11.so could not be loaded`; Wayland was unaffected). Three gaps compounded, all on the X11-only code path: winit `dlopen`s its X11 stack at runtime so snapcraft's link-time dependency staging never included `libxkbcommon-x11.so.0` and the `libxcb-xkb`/`libX11` chain; XKB keymap data (`/usr/share/X11/xkb`) was absent from both the snap and the core22 base; and Mesa's loader searched its compiled-in absolute DRI path, which resolves to the empty base inside the mount namespace, so GLX context creation failed (`GLXBadFBConfig`) even though the drivers were staged. The snap now stages `libxkbcommon-x11-0`, `libx11-6`, `libx11-data`, and `xkb-data`, and sets `XKB_CONFIG_ROOT` and `LIBGL_DRIVERS_PATH` to the staged copies.

## [0.1.14] - 2026-07-15

### Features

- **GitHub emoji shortcodes (#38, PR #49, contributed by [@aki1ro](https://github.com/aki1ro)).** Recognized gemoji shortcodes in visible Markdown text now render as Unicode emoji (`:pushpin:` → 📌). Expansion happens on `Event::Text` only, after pulldown-cmark has parsed the document, so Markdown syntax, source offsets, search ranges, and heading identity stay authoritative (code, links, image alt-text, and URLs are left literal).

### Bug Fixes

- **`**bold**` now renders with visible weight (#39, PRs #42 + #51).** md-viewer registers a `MarkdownStrong` font family backed by a real bold face and makes **Noto Sans** the primary body face, so bold shares the body baseline instead of falling back to egui's Ubuntu-Light (which had no matching bold).
- **List markers are vertically centred on their item text (PR #50).** The `•` bullet, hollow `◦` nested bullet, and `N.` number sat above the optical centre of the item text on every bullet/ordered list; they now align to the text's line box.
- **Fenced code blocks inside list items no longer overlap adjacent text (#44, PR #48, contributed by [@aki1ro](https://github.com/aki1ro)).** The renderer ends the active wrapped list row immediately before and after each fenced code block; top-level code blocks are unaffected.
- **Inline `code` sits on the shared text baseline at body size (#46, PR #52).** It previously rendered smaller than and raised above the surrounding body text.
- **Narrow tables hug their columns (#47, PR #53).** A table narrower than the content area no longer stretches its bordered frame to full width with an empty gap after the last column; wide-table horizontal scrolling is unchanged.
- **Chinese/Japanese/Korean text renders on Windows (#40, PR #43, contributed by [@aki1ro](https://github.com/aki1ro)).** Added common Windows CJK font files (MicrosoftYaHei, SimSun, DengXian, MicrosoftJhengHei) to the automatic fallback list.
- **Mermaid diagram text with special characters renders correctly (PR #41, contributed by [@MCXCC303](https://github.com/MCXCC303)).** Handles the five double-escaped XML characters produced by the Mermaid→HTML→SVG path.

### Performance

- **Startup no longer hangs ~6 s on a large explorer root.** `start_watching()` registered the explorer root with `notify`'s recursive mode, which synchronously walks the entire subtree on the UI-blocking startup path (~455k inotify watches on `/home/ahmet`). The watcher now covers the root plus each expanded directory non-recursively, mirroring the lazy tree — time-to-window dropped from ~6 s to ~0.11 s and inotify watches from ~455k to ~10.

### Documentation

- Refreshed README notes on recent UI changes (#37).

## [0.1.13] - 2026-06-09

### Packaging

- **`cargo install` (crates.io) now ships the math-rendering fixes.** The vendored `egui_commonmark` fork had been pinned at `0.23.0` while its source changed across releases, so `cargo publish` resolved the fork from the registry and `cargo install md-viewer` built against the *older* fork code. (Source builds — snap, AUR, the GitHub binaries — use the local fork via `[patch.crates-io]` and were always current.) Bumped the fork to `0.24.0` and the root pin to match, so the publish job uploads the new fork version instead of skipping it as "already published." No functional changes versus 0.1.12.
- **Guard against this recurring (#36).** `scripts/check-fork-publishable.sh` runs in the release `validate` job: for each vendored fork crate it diffs the local source against the published crate at the pinned version and fails the release (before any build) if they drift, so a stale crates.io build can't ship silently again.

## [0.1.12] - 2026-06-09

### Features

- **LaTeX math rendering — correct, fast, and baseline-aligned (#35).** Inline `$…$` and display `$$…$$` equations render through typst + mitex. This release overhauls them across three axes:
  - *Correctness:* added `\tfrac`, `\dfrac`, `\boxed`, `\!`, and `\xrightarrow`/`\xleftarrow` to the typst preamble (mitex emits these as calls typst didn't define → red error boxes), and loosened the currency heuristic so real formulas (`$w(z)$`, `$-1.38$`, `$D>0$`, `$8.5$`) render instead of being downgraded to literal `$text`. A 405-formula physics paper now renders 405/405.
  - *Speed:* load only typst's embedded fonts (New Computer Modern) instead of scanning every system font per formula — removing a ~13 s first-formula stall — render formulas in parallel, repaint on completion instead of on a fixed tick, and composite via a 256-entry alpha LUT. A math-heavy document settles in ~3 s instead of ~30 s.
  - *Typography:* inline `$…$` now renders at inline (textstyle) size; display `$$…$$` breaks onto its own centered line even mid-paragraph; short symbols no longer carry doubled horizontal spacing; and each formula's baseline is aligned to the text baseline using egui's actual font metrics (`line_height − font_ascent`) rather than a tuned constant. Devlogs `038`–`040`.
- **Welcome / idle page with recent files (#28, PR #34).** Closing the last tab — or launching with no file — now shows a welcome page with Open File / Open Folder buttons and a recent-files list (deduped, capped, persisted). The old built-in sample document was removed.
- **File → Open Folder… to re-point the file explorer (#28, PR #33).** Repoint the explorer at any directory at runtime without restarting.
- **Keyboard document scrolling (#29, PR #32, contributed by [@aki1ro](https://github.com/aki1ro)).** Up/Down scroll by line and Page Up/Page Down by page, deferred through the renderer-owned scroll pipeline. Arrow keys stay reserved for search-result navigation while the find bar is open, and Ctrl/Alt/Command-modified keys are ignored so existing shortcuts keep priority.
- **Detached terminal launches by default (#30, PR #31, contributed by [@aki1ro](https://github.com/aki1ro)).** `md-viewer file.md` now returns the shell prompt immediately while the window stays open; pass `--foreground` to keep the blocking behavior for logs/scripts.

## [0.1.11] - 2026-05-24

### Bug Fixes

- Wide tables no longer get nudged sideways by ordinary page scrolling (#22, PR #23, contributed by [@aki1ro](https://github.com/aki1ro)). The post-render `forward_wheel_to_horizontal_scroll` helper introduced for #4 redirected any hovered-table `smooth_scroll_delta.y` into the inner `ScrollArea::horizontal` X offset. The intent was that wheel-over-table would scroll the table sideways without users having to grab the bottom scrollbar; the cost was that whenever the cursor merely crossed a wide table during normal document scrolling, the table jumped left/right. Edge pass-through reduced but did not remove the surprise. Fix: remove the helper and both call sites entirely; plain wheel input stays with the outer document scroller.

### Features

- Shift+wheel over a wide table now scrolls it horizontally (PR #24). Restores the #4 ergonomic that PR #23 had to drop, but gated on the Shift modifier so it can't collide with normal page scrolling. New helper `forward_shift_wheel_to_horizontal_scroll` in `crates/egui_commonmark/.../pulldown.rs` mirrors the prior helper's edge-passthrough logic and only acts when `ui.ctx().input(|i| i.modifiers.shift)` is true. Shift+wheel for horizontal scroll matches the browser convention; Ctrl was already taken by zoom. Documented in `docs/devlog/033-table-shift-wheel.md`.

## [0.1.10] - 2026-05-24

### Bug Fixes

- Search-active scroll lock (#19, PR #21). With the find bar open, wheel-scrolling away from the active match snapped the view back every frame, leaving the user "locked" near the result; Esc to dismiss the bar was the only workaround. Root cause: the post-render corrective scroll in `render_tab_content` was designed as stage 2 of a two-stage scroll (line-ratio estimate → snap to renderer-recorded `active_search_y`). After the disable-virtualization change in this release, the renderer started walking the full event stream every paint, and `record_active_search_y_viewport` fires unconditionally per Active highlight segment (egui's clip rect culls painting but not widget layout). So `active_search_y` became perpetually fresh, and the corrective block — which had no guard for "user just scrolled" — re-fired every frame the match was off-screen. Fix: one-shot `correct_active_search_pending: bool` on `Tab`, set by `scroll_to_active_match` and cleared after the corrective block runs once. Two-stage scroll still converges in 1–2 frames; subsequent wheel input is no longer overridden. Detail in `docs/devlog/031-search-scroll-lock.md`.
- Nested-list rendering crash + scroll lag (4b13e25). Long docs with deeply nested lists could panic in `delayed_events_list_item` because that helper stopped at the first `TagEnd::Item` regardless of nesting depth, leaking inner-list events into the outer `show()` loop where they were registered as split-points. Fix: depth-track nested items/lists, return only when the outer item closes. Also addressed a math-feature parser-options mismatch between `show()` and `show_scrollable()` that produced inconsistent event streams whenever the doc contained `$…$` (currency, env vars, regex).
- Outline-click scroll precision regression (#1, #2; 6eb8001). Click-on-far-heading landed each header progressively further below the viewport top on layout-changed builds. Root cause: `record_header_content_y_if_absent` pinned the first paint's value, which was computed before async font fallbacks settled. Fix: drop the `_if_absent` semantic so every paint refreshes the recorded y.
- Scroll jitter on slow CPUs (9f02fdc). On T470-class machines, scrolling image-heavy 3 800-line docs felt extremely janky for ~30 s before settling. Root cause: `compute_layout_signature` hashed raw `f32.to_bits()` of widths and font heights; sub-pixel jitter from async image/font loading flipped the hash every frame and forced ~32 full re-bootstraps. Fix: quantize the float inputs (pixel for width, 0.1 px for font heights). Bootstraps during a 30 s scroll: 32 → 1.
- Async-load content shift staleness (d356cc9, 809b761). When images finished loading mid-session, stored split-point y-coords went stale and viewport-skip painted wrong content. First attempt (bucket the previous content_h into layout_signature) entered a perpetual bootstrap loop because the two paint paths report content_h differing by ~44 px. Final fix: absolute-drift hysteresis with a 1 024 px threshold — only invalidate when content height shifts by more than the egui-internal oscillation amplitude.
- Deep-scroll rendering regression revert (5fb3b71). The content-y conversion attempted in 4b13e25 fixed outline-click precision but broke deep-scroll rendering in `full_width_content=true` mode on docs with mixed tables/code blocks. Reverted to screen-y storage; outline-click instead uses the `pending_scroll_offset` non-clear pattern (see entry above).

### Performance / Stability

- Disabled `show_scrollable` virtualization in favor of always-bootstrap (21d43c5). The skip-paint virtualization had three independent unfixable-in-band bugs (orphan `Start` events, `content_size.y` inflation, container-state mid-slice). Symptoms were flicker, blank patches, wrong code-block indentation during scroll. Trade-off: docs ≤ ~3 k events stay smooth, ≤ ~10 k borderline, ≥ ~20 k laggy. Acceptable for typical personal use. A re-virtualization design is tracked in `docs/devlog/030-skip-paint-investigation.md`.

### Internal / CI

- Release pipeline hardened (044d872). `validate` job runs upfront so syntax/typo errors fail fast instead of after the long matrix build. Step-level secret gating for the optional `publish-aur` / `publish-aur-bin` / `publish-snap` / `publish-crates` jobs (GitHub Actions blocks `secrets.*` in job-level `if:`, so the pattern is a first step that writes `proceed=true|false` to `$GITHUB_OUTPUT` and every subsequent step gates on it). MCP-strip transform anchors at start-of-line so it doesn't rewrite commented lines and trigger `cargo publish`'s dirty-tree check (9b59101 adds `--allow-dirty` as belt-and-suspenders for local-MCP testers who forget to re-comment).

## [0.1.9] - 2026-05-16

### Internal / CI

- Restored crates.io auto-publish that was removed in PR #11. Fork crates publish under `_extended` renamed identifiers (no upstream conflict) with feature parity vs the registry; publish order is backend → macros → extended → md-viewer with a 45 s sparse-index settle delay between hops. "Already uploaded" treated as success → idempotent on re-tags.

## [0.1.8] - 2026-05-16

### Packaging

- New `md-viewer-bin` AUR package ships the prebuilt linux-x86_64 binary from GitHub Releases instead of compiling from source. `yay -S md-viewer-bin` is a ~5 s install (vs ~2-3 min compile via `md-viewer-git`), no Rust toolchain required. The two packages `conflict` with each other; pacman picks one. PKGBUILD pulls the `.desktop`, icon, and `LICENSE` from raw GitHub URLs pinned to the tagged commit since the release tarball is binary-only. CI: new `publish-aur-bin` job in `release.yml` mirrors `publish-aur` but rewrites both `pkgver=` *and* the four-element `sha256sums=( ... )` array on every tag. Same `AUR_SSH_PRIVATE_KEY` secret powers both publish jobs.

## [0.1.7] - 2026-05-16

### Bug Fixes

- Outline-click on duplicate-titled headers (#17). Two `## Installation` sections used to both resolve to the same y because `CommonMarkCache::header_positions` is keyed by lowercased title; the second occurrence's `insert()` clobbered the first. Fix: composite key `(normalized_title, nth_with_same_text)` rendered as `"installation"` for the 0th occurrence and `"installation#N"` for the Nth duplicate. Parser assigns the index, renderer mirrors it under the same scheme. Includes a corrective two-stage scroll (`pending_header_click_key`) modeled on the existing search-jump corrective so the bootstrap full paint's precise y wins over the line-ratio first-frame estimate.
- Bootstrap branch in `show_scrollable` corrupted recorded positions when triggered by a non-zero `pending_scroll_offset` (search-jump, outline-click landing deep in doc). Root cause: `cache.set_scroll_offset(0.0)` was unconditional, but the inner `.show()` runs inside a ScrollArea that has already been scrolled to the pending offset, so `ui.cursor().top()` is viewport-relative. Every `record_header_position` / `record_active_search_y_viewport` got shifted by the negative scroll offset, then the corrective scroll snapped to those wrong values. Fix: pass `pending_scroll_offset.unwrap_or(0.0)` instead. This is the missing piece that makes the duplicate-headers disambiguation work end-to-end.

### Features

- Click-to-enlarge lightbox now works for regular markdown images too, not just mermaid diagrams (#17). `![alt](url)` images get `Sense::click()` + a `cache.clicked_image` slot that the main app consumes alongside `take_clicked_mermaid` to open the existing lightbox overlay. Pointer cursor on hover, X close button, escape closes.

## [0.1.6] - 2026-05-16

### Features

- Full-width content toggle (#16, contributed by [@aki1ro](https://github.com/aki1ro)). New `View → Full Width` menu item flips between the default 600 px reading-cap (optimal line length per Dyson & Haselgrove 2001) and using the full available content pane. Persisted to `~/.local/share/md-viewer/app.ron` as `full_width_content: bool` so the choice survives restarts. Default remains capped.

### Bug Fixes

- Wide table horizontal scroll now responds to mouse wheel over the table body (#15, closes the second half of #4). egui 0.33's `ScrollArea::horizontal()` only consumes the X delta of `smooth_scroll_delta` and plain wheel only emits Y, so without intervention the page scrolled instead of the table — users had to drag the bottom scrollbar. The vendored fork now calls a post-render `forward_wheel_to_horizontal_scroll` that redirects Y delta into the inner area's X offset when the cursor is hovered, with edge pass-through (at left/right boundary the delta falls back through to the outer vertical area so the page can still scroll past the table).

### Documentation

- README + all 7 screenshots refreshed for v0.1.5 visuals (new `screenshots/search.png` and `screenshots/resizable-tables.png`, plus refreshed `dark-mode.png` / `light-mode.png` / `syntax-highlighting*.png` / `tables.png`). Features section now mentions search (Ctrl+F), resizable table columns, and viewport virtualization; new Search keyboard-shortcuts table.
- New `docs/devlog/022-table-wheel-scroll.md` and `docs/devlog/023-full-width-toggle.md`.

### Internal

- All View menu items now register with the MCP bridge under `Menu: View → …` names with state-value tags (`"on"`/`"off"`, `"dark"`/`"light"`). The View menu button itself is registered as `Menu: View`. This closes the previously-documented "menus aren't in AccessKit" coverage gap — future E2E tests can drive theme/sidebar/zoom/full-width toggles through `egui_click` instead of state-file injection.

## [0.1.5] - 2026-05-16

### Features

- Resizable table columns (closes the column-width side of issue #4). Both markdown `|...|` tables and HTML `<table>` blocks now render via `egui_extras::TableBuilder` instead of `egui::Grid`. Drag the divider between any two columns to resize; cells re-wrap their content to fit. Striping and the outer border are preserved. Wide tables exceeding the panel width get a horizontal scrollbar instead of clipping. Long inline-code paths inside cells wrap to multiple visual lines per row (per-row height auto-computed). See `docs/devlog/021-table-columns-resizable.md` for the verification matrix and the known edge case (tables with many narrow columns at ≤800 px windows can drop right-side columns).

### Performance

- End-to-end virtualization of the markdown renderer. Scroll frame time at 100 k lines drops from ~101 ms to below the 1-tick measurement floor (effectively 60+ FPS); first-paint settle on a 100 k-line / 6 MB doc drops from ~15 s to ~7 s. Achieved via the vendored `egui_commonmark` fork: dense `split_points` at every block-level event end (root cause of the upstream "buggy in scenarios more complex than the example" warning on `show_scrollable`), binary-search viewport range over split_points, parsed-events cache keyed by a per-`Tab` `content_version`, `layout_signature` invalidation that includes zoom and theme (not just width). The app's `render_tab_content` switches to the renderer-owned `ScrollArea` via the new `CommonMarkViewer::show_scrollable` builder that returns `ScrollAreaOutput<()>` so the selection-preserving wheel hack still works.
- Lazy syntect highlighting. `CodeBlock::end` now hits a `(content, lang, theme, font_size)`-keyed `LayoutJob` cache before running syntect, so only visible code blocks pay the highlight cost on first paint and re-highlight is a hash-lookup after that.
- Outline panel virtualized via `egui::ScrollArea::show_rows`. On a 100 k-line doc with ~15 k headers the outline cost drops from O(headers) to O(visible_rows).

### Bug Fixes

- Search-jump and outline-click on off-viewport targets no longer leave the viewport at the line-ratio estimate. When `pending_scroll_offset` is set, the renderer forces a one-frame full paint so `cache.active_search_y` / `header_position` get recorded; the two-stage corrective scroll then snaps precisely. Cost: one ~100 ms frame per jump action (steady-state scroll is unaffected).

### Documentation

- New `docs/devlog/020-virtualize-large-docs.md` with the implementation walk, perf measurements, and the full MCP test pass (T-A through T-J: outline click, wheel scroll, search, zoom, theme, multi-tab isolation, file-explorer click, live reload, outline fold, selection-during-scroll).
- New `docs/devlog/021-table-columns-resizable.md` for the TableBuilder refactor and verification matrix.
- New `docs/LESSONS.md` entries covering virtualization gotchas (sparse split_points, layout_signature scope, selection-preserving wheel hack needs `ScrollAreaOutput`, lazy-syntect cache key) and TableBuilder gotchas (fixed row heights clip multi-line cells, outer `ScrollArea::horizontal` required, header/body Y alignment needs `ui.vertical()`).

## [0.1.4] - 2026-05-15

### Features

- Search (Ctrl+F) with inline highlights and precise scroll-to-match (#14, closes #4). Find bar above the tab bar; case-insensitive matches in the active tab get an inline yellow highlight, the active match gets a brighter orange. Enter / Shift+Enter / ↑ / ↓ cycle matches; Esc closes the bar. Matches inside image alt-text and image/link URLs are skipped so cycling only lands on visibly-rendered text. Two-stage scroll lands the active match in viewport even in image-heavy documents.

### Bug Fixes

- Wide inline-code tokens (long file paths, fully-qualified identifiers) overflowed the content column at narrow widths and overlapped adjacent text at wide widths. Long tokens are now split into fixed-size chunks separated by row breaks (#5).

### Documentation

- Document snap `--destructive-mode` glibc trap (Ubuntu 22.04 compatibility), inline-code wrap segmentation choice, and the open feature-request priority order in LESSONS.md and TARGET_METRICS.md.

### Miscellaneous

- Replace placeholder app icon with a generated document icon.
- Tighten Flatpak `finish-args` for Flathub linter; prep Flatpak manifest for Flathub submission.

## [0.1.3] - 2026-05-15

### Bug Fixes

- Resolve clippy warnings for CI
- Prevent dollar amounts from rendering as math formulas

### Features

- Add LaTeX math rendering via typst + mitex

### Performance

- Eliminate per-frame allocations, syscalls, and re-parsing

### Styling

- Apply rustfmt formatting
## [0.1.2] - 2026-03-04

### Bug Fixes

- File watcher recovery when watcher fails to start
- Properly apply underline and color to markdown links
- Bring link underline closer to text by removing extra line height
- Enable HTTP image loading and add DejaVu Sans font fallback
- Directory expansion now works with single click
- Canonicalize tab paths for consistent file watcher matching
- Re-check expansion state after click for immediate child rendering
- Toggle directory expansion after row render for immediate children
- Load children for expanded directories on session restore
- Use floor_char_boundary for outline header truncation
- Resolve relative image paths against markdown file directory
- Improve HTML table readability with vertical separators and cell padding
- Use unique IDs for code block horizontal ScrollAreas
- Truncate long file paths in menu bar to prevent overlap with buttons
- Re-enable content zoom (disabled during MCP testing)

### Documentation

- Update README screenshots with nav arrows
- Update README with latest features and refresh screenshots
- Document SVG text rendering requirements and limitations
- Update README with new features and refresh screenshots

### Features

- Add context menu to copy file contents from explorer
- Increase link visibility with underline and hyperlink color
- Add system font fallbacks for Unicode support
- Add navigation buttons and virtual display CPU fix
- Lazy load file explorer directories on expand
- Enable SVG text rendering for shields.io badges
- Enable file watching by default
- Add middle-click to close tabs from file explorer
- Add file explorer sorting options
- Render HTML tables as grids instead of raw text
- Add mermaid diagram rendering support
- Switch mermaid renderer from mermaid-rs-renderer to merman
- Add mermaid diagram click-to-enlarge lightbox
- Async mermaid rendering + lightbox zoom-to-cursor

### Miscellaneous

- Add snap artifacts to gitignore, update deps
- Upgrade merman from 0.1 to 0.3
- Bump version to 0.1.2

### Performance

- Fix file explorer O(n×m) scan and lazy-load session restore
- Eliminate idle CPU usage with event-driven file watcher repaints
- Disable egui memory persistence and clear stale data on startup

### Styling

- Apply rustfmt to font fallback tuples
## [0.1.1] - 2026-01-30

### Bug Fixes

- **ci:** Correct rust-toolchain action name
- **ci:** Correct Ubuntu package names for libxcb
- **ci:** Remove local-only MCP dependency before build
- **ci:** Fix clippy warnings and MCP feature handling
- **ci:** Fix sed order to preserve mcp feature
- **ci:** Use cargo test instead of cargo test --lib
- **release:** Use rust plugin for snap, allow-dirty for crates.io

### Miscellaneous

- Release v0.1.1

### Styling

- Apply cargo fmt

### Ci

- Add GitHub Actions for CI and releases

