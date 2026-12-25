# md-links: open Claude Code's file links in md-viewer

In Claude Code's fullscreen terminal view, a click on a Markdown file in a reply opens a small pane inside the terminal. With this mod it opens [md-viewer](https://github.com/aydiler/md-viewer) instead.

## Install

You need Linux, `md-viewer` on your `PATH`, and Claude Code in fullscreen view (`/tui fullscreen`). In Claude Code, type:

```
/plugin install md-links --marketplace aydiler/md-viewer
```

Sessions that are already open take it after `/reload-plugins`.

## What a click opens

| In the reply | Opens in |
|---|---|
| a Markdown file (`.md`, `.markdown`) | md-viewer |
| a folder with Markdown files, up to five levels down | md-viewer, with the folder in its Explorer |
| a folder without any | your file manager (`xdg-open`) |
| any other file | Claude Code's own pane, as before |

A file is recognized as a link, as inline code or as plain text; a folder only as a link or as inline code with a `/` in it. A relative path is looked up from the session's working directory, and a path that does not exist stays as it is. A line number (`notes.md:12`) or `#heading` is ignored: the file opens at the top, or where you left it.

md-viewer 0.3.22 opens a window for each click.

Links in tool call rows are not covered. On macOS and Windows, and where `md-viewer` is not installed, the mod changes nothing.

It runs on your computer only and sends nothing anywhere.

## Remove

```
/plugin uninstall md-links@md-viewer
```

## Development

`claude plugin validate integrations/claude-code` checks the mod and `claude plugin test integrations/claude-code` runs its tests. `claude --plugin-dir integrations/claude-code` starts a session with it.
