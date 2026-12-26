# 249: Files opened from outside go to the open window

**Status:** Complete on Linux; macOS builds the same socket code but was not tried
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

Each file opened in the file manager or the terminal started another window.
Now it gets a tab in the window that is open, which comes to the front.

## Key discoveries

- A Wayland window cannot raise itself, and winit cannot use a token that was
  given to another process. The raw display and surface handles are enough to
  send `xdg_activation_v1.activate` over winit's connection, with an event
  queue of its own.
- KDE passes such a token only for a desktop entry with `StartupNotify=true`.
- `%f` in the desktop entry starts the program once per file; `%F` once.
- A Unix socket's path has to fit in about 100 bytes. With a longer data folder
  each file gets its own window, as before.
- To try it without touching the real desktop: `kwin_wayland --virtual` on a
  private runtime folder and a bare D-Bus (`--config-file` without service
  folders, or it starts and crashes the real portals), with
  `LIBGL_ALWAYS_SOFTWARE=1` for the clients, and a small GTK program that
  launches the desktop entry like a file manager. `WAYLAND_DEBUG=client` shows
  `activate` and the `wl_keyboard.enter` after it.

## Limits

- Windows: each file still gets its own window. That build was not compiled here.
- Starting from a terminal gives no token; KDE then marks the window in the
  task bar instead of raising it.
- With two windows open, files go to the one that opened first.
- A start without a file, with a folder or with `-` opens its own window.
