#!/usr/bin/env bash
#
# Typing-lag regression check: keys typed into a large document must reach the
# text, and a save, soon after the last one is pressed.
#
# Why it exists (#414, devlog 221): egui's TextEdit lays its whole text out
# again after every event that changes it, and winit sends each typed key as
# a press, its text and a release. When a frame of a 3 MB document is slow,
# the keys pressed meanwhile arrive together and each cost a layout of the
# whole text, so the editor fell 1.3-3 s behind a typist. md-viewer now joins
# a frame's typed text into one event (`coalesce_typed_text`). Its unit tests
# feed it the event sequence winit sends, but the first version passed tests
# like them and still joined nothing in a real window: around every capital
# winit also sends `ModifiersChanged` and a `ShiftLeft` press, which the tests
# did not have. Only typing into a real window showed it. This script does
# that typing.
#
# What it does, four times (Edit and Split mode, cursor near the top and near
# the end), each in a freshly started app on its own copy of a generated
# document:
#   - types "QWERTYUIOPASDFGHJKLZXCVBNM1234 " 30 ms apart (capitals and
#     digits, so most keys come with Shift and its own events);
#   - presses Ctrl+S every 0.1 s until the file holds the typed text.
#
# What it asserts:
#   - the save that holds the text lands at most MDV_TYPING_LIMIT seconds
#     (default 0.8) after the last key. #414 measured 1.32-3.03 s before the
#     fix and 0.13-0.29 s after it, on a release-dev build. A scenario over the
#     limit runs once more and fails only if it is over again, so one slow
#     moment of the machine does not fail the run;
#   - the saved file is the original with exactly the typed text added, once:
#     no key lost, doubled or out of order.
#
# Check the control before believing a PASS: the same run against a build
# from before #414 (b271d64) must FAIL.
#
# Usage:
#   scripts/typing-regression.sh [binary] [bytes]
#
# Defaults: target/release/md-viewer (what `make install` builds), 3000000.
# The binary must be an optimised build: a debug build lags by itself, so a
# path with /debug/ in it is refused. Exit 0 = pass, 1 = regression found,
# 2 = harness problem.
#
# A passing run takes about a minute, a failing one up to four. A harness that reaps its process group can
# still kill it partway (docs/LESSONS.md, "The Xvfb guards outlive no
# wrapper"); detach it the same way as the other guards:
#
#   systemd-run --user --unit=mdv-typingguard --collect \
#     --working-directory="$PWD" --setenv=MDV_DISPLAY=96 \
#     --property=StandardOutput="file:/tmp/typing-guard.log" \
#     --property=StandardError="append:/tmp/typing-guard.log" \
#     /bin/bash ./scripts/typing-regression.sh
#
# Do NOT start an Xvfb on MDV_DISPLAY first, and do not run two guards at
# once: the script starts its own server on that display and kills it by PID.
#
# Requires: Xvfb, xdpyinfo, xdotool, python3.

set -uo pipefail

BIN="${1:-target/release/md-viewer}"
BYTES="${2:-3000000}"
LIMIT="${MDV_TYPING_LIMIT:-0.8}"
# Override when :99 is occupied or wedged: MDV_DISPLAY=98 scripts/typing-regression.sh
DISPLAY_NUM="${MDV_DISPLAY:-99}"
MARK="QWERTYUIOPASDFGHJKLZXCVBNM1234"
# The longest wait for a save that holds the typed text.
SAVE_TIMEOUT=60

if [ ! -x "$BIN" ]; then
    echo "error: $BIN is not an executable — build it first (cargo build --release)" >&2
    exit 2
fi
case "$BIN" in
    */debug/*)
        echo "error: $BIN is a debug build, which lags by itself — use an optimised one" >&2
        exit 2 ;;
esac
if ! [[ "$BYTES" =~ ^[0-9]+$ ]] || [ "$BYTES" -lt 10000 ]; then
    echo "error: the document size must be a number of bytes, at least 10000" >&2
    exit 2
fi
if ! [[ "$LIMIT" =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
    echo "error: MDV_TYPING_LIMIT must be a number of seconds" >&2
    exit 2
fi
for tool in Xvfb xdpyinfo xdotool python3; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: $tool is not installed" >&2
        exit 2
    fi
done

APP_PID=""
XVFB_PID=""
# Everything this run writes: the document, the app's data and config folders,
# its log. The document's folder is the window's Explorer root, so it holds
# that one file (docs/LESSONS.md, the guards' fourth trap).
FIXTURE_DIR="$(mktemp -d /tmp/mdv-typingreg-XXXXXX)"
ORIG="$FIXTURE_DIR/original.md"
DOC_DIR="$FIXTURE_DIR/doc"
DOC="$DOC_DIR/fixture.md"
LOG="$FIXTURE_DIR/app.log"

# Safe to call mid-run: touches only the application, by its recorded PID
# (`pkill -f` would match this script's own command line).
kill_app() {
    if [ -n "$APP_PID" ]; then
        kill -9 "$APP_PID" 2>/dev/null
        # The app is this script's child (setsid execs in place): reap it.
        wait "$APP_PID" 2>/dev/null
    fi
    APP_PID=""
    true
}

# The number of md-viewer windows on the display.
window_count() {
    xdotool search --name "Markdown Viewer" 2>/dev/null | grep -c .
}

# EXIT trap only — never call this while the run still needs the display.
cleanup() {
    kill_app
    [ -n "$XVFB_PID" ] && kill -9 "$XVFB_PID" 2>/dev/null
    case "$FIXTURE_DIR" in
        /tmp/mdv-typingreg-?*) rm -rf -- "$FIXTURE_DIR" ;;
    esac
    true
}
trap cleanup EXIT
# Bash runs the EXIT trap on a signal only when the signal is trapped.
trap 'exit 130' INT TERM

STARTED=$(date +%s.%N)
elapsed() { python3 -c "import sys; print(f'{float(sys.argv[2]) - float(sys.argv[1]):.2f}')" "$1" "$2"; }

# The shape devlogs 215 and 221 measured on: headings, a paragraph with bold,
# inline code and a link, lists, a code block, a table and a quote per section.
echo "== generating a $BYTES-byte document =="
python3 - "$ORIG" "$BYTES" <<'PY'
import sys
path, size = sys.argv[1], int(sys.argv[2])
out, total, i = [], 0, 0
while total < size:
    i += 1
    s = (f"## Section {i}\n\nParagraph {i} with **bold**, `code`, a [link](other.md) and enough words to wrap across the column more than once in a normal window.\n\n"
         f"- item one of {i}\n- item two with *emphasis*\n  - nested item\n\n```rust\nfn section_{i}() -> u32 {{\n    {i}\n}}\n```\n\n"
         f"| Name | Value |\n|------|-------|\n| a{i} | {i} |\n| b{i} | {i} |\n\n> A quote in section {i}.\n\n")
    out.append(s)
    total += len(s)
with open(path, "w") as f:
    f.write("# Large\n\n" + "".join(out))
PY
mkdir -p "$DOC_DIR"

export DISPLAY=":$DISPLAY_NUM" WINIT_UNIX_BACKEND=x11 WAYLAND_DISPLAY=
export XDG_DATA_HOME="$FIXTURE_DIR/data" XDG_CONFIG_HOME="$FIXTURE_DIR/config"

echo "== starting Xvfb on :$DISPLAY_NUM =="
# Never take over a display that is in use: other programs run on virtual
# displays too, and this one kills its server and types into its windows.
if xdpyinfo -display ":$DISPLAY_NUM" >/dev/null 2>&1; then
    echo "error: display :$DISPLAY_NUM is in use; choose another with MDV_DISPLAY" >&2
    exit 2
fi
rm -f "/tmp/.X${DISPLAY_NUM}-lock" "/tmp/.X11-unix/X${DISPLAY_NUM}"
# Redirected: a background process holding stdout would keep a pipe reading
# this script's output open forever.
Xvfb ":$DISPLAY_NUM" -screen 0 1920x1080x24 >/dev/null 2>&1 &
XVFB_PID=$!
sleep 2
if ! xdpyinfo >/dev/null 2>&1; then
    echo "error: Xvfb is not responding on :$DISPLAY_NUM" >&2
    exit 2
fi

# Start the app on a fresh copy of the document with fresh settings, and wait
# for its one window. Sets APP_PID and WID; returns 2 on a harness problem.
launch() {
    kill_app
    rm -rf "$XDG_DATA_HOME" "$XDG_CONFIG_HOME"
    mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME"
    cp "$ORIG" "$DOC"
    # The X server drops a killed client's window a moment after the process
    # is gone, so the last scenario's window may still be listed.
    for _ in $(seq 1 25); do
        [ "$(window_count)" -eq 0 ] && break
        sleep 0.2
    done
    if [ "$(window_count)" -ne 0 ]; then
        echo "error: a md-viewer window is still open on :$DISPLAY_NUM" >&2
        return 2
    fi
    # A bus that does not exist, not an unset variable: without it zbus
    # connects to the real desktop's bus (docs/LESSONS.md, devlog 183).
    setsid env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
        DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus \
        "$BIN" --foreground "$DOC" </dev/null >>"$LOG" 2>&1 &
    APP_PID=$!
    local windows=""
    # Only a mapped window can take the keyboard focus (X answers BadMatch
    # for one that is not viewable yet).
    for _ in $(seq 1 75); do
        windows=$(xdotool search --onlyvisible --name "Markdown Viewer" 2>/dev/null)
        [ -n "$windows" ] && break
        sleep 0.2
    done
    if [ "$(echo "$windows" | grep -c .)" -ne 1 ]; then
        echo "error: expected exactly 1 window, found $(echo "$windows" | grep -c .)" >&2
        return 2
    fi
    WID=$(echo "$windows" | head -1)
    # Let the document load and lay out before anything is typed.
    sleep 3
    xdotool windowsize --sync "$WID" 1280 900
    xdotool windowmove --sync "$WID" 0 0
    # Keys go to the focused window through XTEST, as a keyboard's would.
    # (`--window` sends them with XSendEvent instead, whose events many
    # programs reject: xdotool's SENDEVENT NOTES.) Without the focus nothing
    # typed would arrive, and the run would look like lag.
    local focused=""
    for _ in $(seq 1 10); do
        xdotool windowfocus --sync "$WID" 2>/dev/null
        focused=$(xdotool getwindowfocus 2>/dev/null)
        [ "$focused" = "$WID" ] && break
        sleep 0.5
    done
    if [ "$focused" != "$WID" ]; then
        echo "error: the window does not take the keyboard focus" >&2
        return 2
    fi
    sleep 1
    return 0
}

# Whether the saved document is the original with "$MARK " added once. Prints
# what was added (or removed) when it is not.
content_ok() {
    python3 - "$ORIG" "$DOC" "$MARK " <<'PY'
import sys
orig = open(sys.argv[1], encoding="utf-8").read()
try:
    new = open(sys.argv[2], encoding="utf-8").read()
except (OSError, UnicodeDecodeError) as error:
    print(f"the saved file cannot be read: {error}")
    sys.exit(1)
typed = sys.argv[3]
if new.count(typed) == 1 and new.replace(typed, "", 1) == orig:
    sys.exit(0)
start = 0
while start < min(len(orig), len(new)) and orig[start] == new[start]:
    start += 1
end = 0
while end < min(len(orig), len(new)) - start and orig[-1 - end] == new[-1 - end]:
    end += 1
print(f"added {new[start:len(new) - end]!r}, removed {orig[start:len(orig) - end]!r}")
sys.exit(1)
PY
}

# Click into the editor and wait until it takes keys, leaving the file as it was.
editor_ready() {
    local changed=0
    for _ in $(seq 1 6); do
        xdotool click 1
        sleep 1
        xdotool key x
        for _ in $(seq 1 20); do
            xdotool key ctrl+s
            sleep 0.25
            cmp -s "$ORIG" "$DOC" || { changed=1; break; }
        done
        [ "$changed" -eq 1 ] && break
    done
    if [ "$changed" -eq 0 ]; then
        echo "error: the editor takes no keys after a click" >&2
        return 2
    fi
    xdotool key ctrl+z
    for _ in $(seq 1 60); do
        xdotool key ctrl+s
        sleep 0.25
        cmp -s "$ORIG" "$DOC" && return 0
    done
    echo "error: undoing the test letter did not restore the file" >&2
    return 2
}

# One scenario: mode key, cursor place. Prints the lag and sets LAG; returns
# 0 within the limit, 1 over it or never saved, 3 when the saved text is
# wrong, 2 on a harness problem.
LAG=""
run_scenario() {
    local mode_key=$1 place=$2
    LAG=""
    launch || return 2
    xdotool key "$mode_key"
    sleep 4
    # Into the editor: the left half of the content in both modes.
    # Keys that reach the app in the same frame as the click are lost, and on
    # a busy machine the first frame of a 3 MB editor takes seconds. So type a
    # letter until a save holds it, take it back, and only then measure.
    xdotool mousemove --sync 420 300
    editor_ready || return 2
    if [ "$place" = top ]; then
        # Down moves by wrapped row: the fifth row is the first paragraph.
        xdotool key ctrl+Home
        sleep 1
        xdotool key Down Down Down Down Home
    else
        # The text ends with a blank line: two rows up is the last quote.
        xdotool key ctrl+End
        sleep 1
        xdotool key Up Up Home
    fi
    sleep 3
    local t0 t1 t2 saved=0
    t0=$(date +%s.%N)
    xdotool type --delay 30 "$MARK "
    t1=$(date +%s.%N)
    for _ in $(seq 1 $((SAVE_TIMEOUT * 10))); do
        xdotool key ctrl+s
        sleep 0.1
        if grep -q "$MARK" "$DOC" 2>/dev/null; then
            saved=1
            break
        fi
    done
    t2=$(date +%s.%N)
    if [ "$saved" -ne 1 ]; then
        echo "    typed in $(elapsed "$t0" "$t1") s; no save held the typed text ${SAVE_TIMEOUT} s after the last key"
        # Told apart: a lost key, or an app that took none.
        content_ok | sed 's/^/    the file: /'
        kill_app
        return 1
    fi
    LAG=$(elapsed "$t1" "$t2")
    # The save that held the text may have come before the trailing space was
    # typed: save until the file is complete, for up to 5 s.
    local complete=1 detail=""
    for _ in $(seq 1 20); do
        if detail=$(content_ok); then
            complete=0
            break
        fi
        xdotool key ctrl+s
        sleep 0.25
    done
    kill_app
    echo "    typed in $(elapsed "$t0" "$t1") s; saved ${LAG} s after the last key (limit ${LIMIT} s)"
    if [ "$complete" -ne 0 ]; then
        echo "    the saved text is wrong: $detail"
        return 3
    fi
    if awk -v lag="$LAG" -v limit="$LIMIT" 'BEGIN { exit !(lag <= limit) }'; then
        return 0
    fi
    return 1
}

SCENARIOS=("edit ctrl+e top" "edit ctrl+e end" "split ctrl+alt+e top" "split ctrl+alt+e end")
echo "== typing in ${#SCENARIOS[@]} scenarios (about 15 s each, a slow one runs twice) =="
FAILED=()
n=0
for scenario in "${SCENARIOS[@]}"; do
    n=$((n + 1))
    read -r mode key place <<<"$scenario"
    name="$mode/$place"
    echo "[$n/${#SCENARIOS[@]}] $name"
    run_scenario "$key" "$place"
    status=$?
    if [ "$status" -eq 1 ]; then
        echo "    over the limit: once more"
        run_scenario "$key" "$place"
        status=$?
    fi
    case "$status" in
        0) ;;
        1) FAILED+=("$name: the save came more than ${LIMIT} s after the last key, twice") ;;
        3) FAILED+=("$name: the saved text is not the original plus the typed keys") ;;
        *) echo "error: harness problem in $name; the end of the app's log:" >&2
           tail -5 "$LOG" >&2
           exit 2 ;;
    esac
done

echo
TOTAL=$(elapsed "$STARTED" "$(date +%s.%N)")
if [ "${#FAILED[@]}" -ne 0 ]; then
    for failure in "${FAILED[@]}"; do
        echo "FAIL: $failure"
    done
    echo "== done in ${TOTAL} s: ${#FAILED[@]} of ${#SCENARIOS[@]} scenarios failed =="
    exit 1
fi
echo "PASS: in all ${#SCENARIOS[@]} scenarios every key reached the saved file within ${LIMIT} s of the last one"
echo "== done in ${TOTAL} s =="
exit 0
