# Feature: Claude Code links open in md-viewer

**Status:** ✅ Complete
**Branch:** `feature/claude-code-links`
**Date:** 2026-12-25
**Lines Changed:** new `integrations/claude-code/`, `.claude-plugin/marketplace.json`; no app code

Number 280 because the visual-redesign branch already uses up to 279.

## Summary

Claude Code's fullscreen terminal view opens a clicked file in a pane of its own, and has no setting for another program (checked in 2.1.358). The click never leaves Claude Code, so md-viewer cannot take it; a Claude Code mod can. It ships from this repository, which doubles as its plugin marketplace.

## Features

- [x] Markdown files (link, inline code, plain text) open in md-viewer
- [x] Folders (link, inline code) open in md-viewer's Explorer, or in the file manager when they hold no Markdown
- [x] Any other file, and any system without md-viewer or not Linux, keeps Claude Code's pane
- [x] Tests (`claude plugin test integrations/claude-code`)

## Key Discoveries

### Only links the mod draws itself can be answered

Claude Code turns a path in a reply into a click target without a link, and no event reports that click. The mod draws the reply again with `Markdown` and `onLinkPress`, after rewriting each path that exists to a `file://` link. `pressableLinks` limits it to those, so other files keep the pane. A tree of its own loses the reply's bullet and indent, so the mod draws them. Tool call rows offer no such way in.

### The viewer has to be detached with its output closed

`$.process.run` reads the whole output, so a program that keeps it open holds the call until its timeout. `setsid -f` with all three streams on `/dev/null` returns at once.

### One window per click in 0.3.22

Handing a file to the open window is on the visual-redesign branch only (a socket in the data folder, its path under 100 bytes). Remove the note in the integration's README when that is released.

### Never start Claude Code with another `XDG_DATA_HOME`

Its updater then installs itself there and points `~/.local/bin/claude` at that copy; deleting the test folder leaves the `claude` command broken. Set the variable for md-viewer alone (a wrapper on the test's `PATH`), and start Claude Code with `DISABLE_AUTOUPDATER=1`.

## Architecture

| File | Purpose |
|----------|---------|
| `.claude-plugin/marketplace.json` | Lists the mod, so `--marketplace aydiler/md-viewer` finds it |
| `integrations/claude-code/hooks/register.tsx` | The mod: finds paths, draws links, launches |
| `integrations/claude-code/hooks/register.test.ts` | Its tests |

Both folders are excluded from the crates.io package. The mod has its own version in `plugin.json`: raise it with every change, or installed copies do not update.

## Testing Notes

Real clicks in kitty on a private Xvfb display with Claude Code 2.1.358 and the released md-viewer 0.3.22: a folder with Markdown, one without (a stand-in took the place of `xdg-open`) and a file, after `/reload-plugins` in an open session. A clean install through `marketplace.json` from the local folder worked; from GitHub it can only be tried once this is on `main`.

## Future Improvements

- [ ] macOS (`open`, no `setsid`) once it can be tested there
- [ ] Open at the line of `notes.md:12`; md-viewer has no such argument yet
