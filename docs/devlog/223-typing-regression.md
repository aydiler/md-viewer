# Test: a guard for typing lag in large documents

**Status:** ✅ Complete
**Branch:** `test/typing-regression`
**Date:** 2026-12-06
**Lines Changed:** `scripts/typing-regression.sh` (new, 367 lines), `.claude/rules/release-workflow.md` (+7), this devlog

## Summary

#414 (devlog 221) made typing in a 3 MB document keep up: the keys a slow frame takes together are joined into one `Text` event, so egui's `TextEdit` lays the text out once per frame instead of once per key. Its unit tests check the joiner on the event sequence winit sends, but the first version of the joiner passed tests like them and still joined nothing in a real window: winit sends `ModifiersChanged` and a `ShiftLeft` press around every capital, which the tests did not have. Only typing into a real window found that.

`scripts/typing-regression.sh` does that typing: it opens a generated 3 MB document in a release build on its own Xvfb, types 30 capitals and digits into the editor in Edit and in Split mode, at the top and at the end, and saves with Ctrl+S every 0.1 s until the file holds them. It fails when the save lands more than 0.8 s after the last key, or when the saved file is not the original with exactly the typed text added.

## Features

- [x] `scripts/typing-regression.sh [binary] [bytes]`, with the conventions of `scroll-regression.sh`:
  - its own Xvfb on `MDV_DISPLAY`;
  - the app and Xvfb killed by PID;
  - exit 0 pass / 1 regression / 2 harness problem.
- [x] The generated fixture lives in a `mktemp -d` folder (`/tmp/mdv-typingreg-…`) with the app's data and config folders and its log.
  - The EXIT trap removes it.
  - `INT` and `TERM` are trapped, so Ctrl+C or a stop cleans up too.
  - The document sits in a folder of its own, the Explorer's root (devlog 220).
- [x] Four scenarios, each a freshly started app on a fresh copy: Edit and Split, the cursor at the first paragraph and at the last quote.
- [x] Two checks:
  - the save that holds the typed text lands within `MDV_TYPING_LIMIT` (0.8 s) of the last key;
  - the saved file is the original with exactly `QWERTYUIOPASDFGHJKLZXCVBNM1234 ` added once.
- [x] A scenario over the limit runs once more and fails only if it is over again.
- [x] Refused with exit 2: a debug build, a missing binary, a bad size or limit, a missing tool, a window that never maps or never takes the focus.
- [x] `.claude/rules/release-workflow.md` lists the guard with the other two.

## Key Discoveries

### A window that is found is not yet a window that can be typed into

The first control run lost its first scenario to the harness. `xdotool search --name` lists the window as soon as it exists, before it is mapped. `windowfocus` on it fails with `BadMatch (X_SetInputFocus)`, so the keys went nowhere. The run waited 60 s for a save and called it lag.

The script now:
- waits for the window with `--onlyvisible`;
- sets the focus in a loop until `xdotool getwindowfocus` names the window, and reports a harness problem (exit 2) if it never does;
- types at the focused window (XTEST) instead of naming the window with `--window`, which goes through `XSendEvent` (xdotool's SENDEVENT NOTES: many programs reject those events).

Lag can then only mean lag.

### A killed app's window outlives it for a moment

After `kill -9`, the X server drops the client's window a moment after the process is gone. The second launch found the old window still listed and stopped with "a window is already open". `kill_app` now reaps the app (`wait`; it is the script's child, since `setsid` execs in place). `launch` waits up to 5 s for the old window to go.

### Testing Ctrl+C needs a shell that does not ignore it

The first interrupt test sent `SIGINT` to the script started with `&` from another script, and the run went on to PASS as if nothing had happened. Bash starts the asynchronous commands of a non-interactive shell with `SIGINT` ignored, and a signal ignored on entry cannot be trapped. A terminal's Ctrl+C reaches a foreground script with `SIGINT` at its default, so the test now starts the script that way, from Python with `preexec_fn` resetting `SIGINT`. Both `SIGINT` and `SIGTERM` then end it with exit 130 14 s in (Xvfb and the app running, the fixture written), and nothing of it is left: no folder, no Xvfb, no app.

## Testing Notes

Each run: 3 MB document, Xvfb 1920x1080, window 1280x900, `MDV_DISPLAY=103`. Lag is from the last key to the first save holding the text, polled every 0.1 s, so 0.13 s is the floor.

| Build | edit/top | edit/end | split/top | split/end | Verdict |
|---|---|---|---|---|---|
| main 11b288c, release-dev, run 1 | 0.13 s | 0.13 s | 0.13 s | 0.27 s | PASS (61 s) |
| run 2 | 0.13 s | 0.27 s | 0.14 s | 0.27 s | PASS |
| run 3 | 0.13 s | 0.13 s | 0.13 s | 0.27 s | PASS |
| main 11b288c, `--release` (opt-level z, the default binary) | 0.32 s | 0.26 s | 0.26 s | 0.26 s | PASS (65 s) |
| b271d64 (before #414), release-dev, both tries | 1.58, 1.18 s | 1.58, 1.98 s | 2.25, 1.18 s | 2.36, 2.10 s | FAIL, exit 1 (134 s) |

The size-optimised release build is a little slower than release-dev and still far under the limit.

The control's lags (1.18–2.36 s) are about what #414 measured by hand before its fix (1.32–3.03 s), and main's (0.13–0.27 s) what it measured after (0.13–0.29 s). The 0.8 s limit sits clear of both.

## Future Improvements

- [ ] Typing with the find bar open, or with the outline's or Explorer's work running (a folder of many notes), is not covered: the fixture's folder holds one file.
- [ ] The guard types at one speed (30 ms a key). A faster burst would join more keys a frame and press the per-frame layout cost (`TextEdit` lays the whole text out once per changed frame) instead of the per-key one.
