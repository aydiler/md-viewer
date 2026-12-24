# 247: A direct line to Claude Code (trial)

**Status:** Trial. Works with "read my comments"; starting by itself is untested
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

Comments (devlog 245) went to the agent by copy and paste. With
`claude mcp add md-viewer -- md-viewer --agent-link` they go to a running
session, and each answer appears at its comment.

## Tried with the real program

Claude Code 2.1.357 and a document with two comments, one asking for a change
and one a question. After "Read my comments from md-viewer and deal with them"
it changed the line, left the other alone and answered both. The change showed
up in the review.

## Key discoveries

- Claude Code can take messages from an MCP server unasked ("channels", a
  research preview): capability `experimental["claude/channel"]`, notification
  `notifications/claude/channel`. A server that is not on the approved list
  needs `--dangerously-load-development-channels server:<name>` at the start.
- An organisation's policy can block channels. The test account's did, until an
  administrator sets `channelsEnabled`, so the push could not be tried.
- A dropped message gives no error. The window therefore says "Sent, no answer
  yet" and what to type. `read_comments` is an ordinary tool and needs no
  channel.
- The agent's folder and the document's are compared as canonical paths. On Windows
  the current folder is not one (`C:\…`, not `\\?\C:\…`), so no session was the obvious
  choice there and Send to AI always opened the menu. Linux shows it with `TMPDIR`
  pointing at a symlink.
- Channels do not work with protocol revision 2026-07-28; the server answers
  with 2025-11-25 at most.

## Design

- Files in a private folder instead of a socket: no port, and an answer written
  while the window is closed is not lost.
- A session that works in a folder above the document is taken at once. With
  none or several of those the button opens a menu.

## Limits

- An answer cannot be answered in a thread: edit the comment or write a new one.
- A snap or Flatpak keeps its data elsewhere, so the server has to be the same
  install as the window. Not tried.
- Other agents that speak MCP should be able to use both tools. Not tried.
