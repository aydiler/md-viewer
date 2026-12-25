#!/usr/bin/env bash
#
# Visual regression check for viewport-slice rendering.
#
# The renderer paints the first frame of a document in full (the "bootstrap"
# pass) and every later frame as a viewport slice. A slice that lays out at a
# different column, or that overflows its rect, produces content shifted
# sideways or a blank page below a large block — see docs/LESSONS.md,
# "Viewport slices must reproduce the bootstrap's layout".
#
# This lives here rather than in `cargo test` on purpose: the failure does not
# reproduce in the crate's headless tests. It was chased through five headless
# formulations — a forced-bootstrap reference frame, stored ScrollArea state,
# leftmost-text-on-screen, wheel-driven table-cell comparison, and finally the
# math feature plus md-viewer's own table_max_width/default_width options — and
# every one of them passed on a build that was visibly broken on screen. The
# slice path *is* exercised there (1 bootstrap + 14 slice frames), so the
# harness is not bypassing the code; the shift appears to need md-viewer's real
# font stack, which the crate's test build does not load.
#
#
# Running it from an agent or CI-like harness: the walk takes 10-40 minutes,
# and any wrapper that reaps its process group on exit will kill it partway —
# `&`, `setsid`, and a foreground call with a timeout were all killed at 24,
# 56, 76 and 98 of 151 frames in one session, each leaving no verdict. Detach
# it from the caller entirely instead:
#
#   systemd-run --user --unit=mdv-visualguard --collect \
#     --working-directory="$PWD" --setenv=MDV_DISPLAY=96 \
#     --property=StandardOutput="file:/tmp/guard.log" \
#     --property=StandardError="append:/tmp/guard.log" \
#     /bin/bash ./scripts/visual-regression.sh
#
#   systemctl --user is-active mdv-visualguard.service   # active until done
#   systemctl --user show mdv-visualguard.service -p ExecMainStatus --value
#
# Do NOT start an Xvfb on MDV_DISPLAY first — the script starts its own and
# kills it by PID on exit; a pre-existing server on the same number collides
# and the run dies with "Killed" and no verdict.
# Usage:
#   scripts/visual-regression.sh [path/to/binary] [path/to/document.md]
#
# Requires: Xvfb, xdotool, ImageMagick (import), python3 with Pillow.

set -uo pipefail

BIN="${1:-target/debug/md-viewer}"
DOC="${2:-}"
# Set only when this run generates its fixture; cleanup() removes it.
FIXTURE_DIR=""
TAG="visreg"
# Override when :99 is occupied or wedged: MDV_DISPLAY=98 scripts/visual-regression.sh
# (scroll-regression.sh honours the same variable.)
DISPLAY_NUM="${MDV_DISPLAY:-99}"

if [ ! -x "$BIN" ]; then
    echo "error: $BIN is not an executable — build it first (cargo build)" >&2
    exit 2
fi

# A document whose table is taller than the viewport: the shape that leaves the
# viewport with no split point nearby, so the slice must resume from a block far
# above it. That is the case the layout bugs showed up on.
if [ -z "$DOC" ]; then
    # In a folder of its own, removed on exit: the app takes the document's
    # folder as the Explorer root, and with the fixture straight in /tmp it
    # scanned all of /tmp (and walked its notes for backlinks) while the frames
    # were captured, and every run left its fixture behind (devlog 220).
    FIXTURE_DIR="$(mktemp -d /tmp/mdv-visreg-XXXXXX)"
    DOC="$FIXTURE_DIR/fixture.md"
    {
        echo "# Visual regression fixture"
        echo
        echo "Intro paragraph before the table."
        echo
        echo "| Signal | Type | Result | Notes |"
        echo "|---|---|---|---|"
        for i in $(seq 0 79); do
            echo "| signal_$i | type_$i | \$\\frac{$i}{2}\$ | a fairly long table-cell note for row $i that should wrap |"
        done
        echo
        echo "## After the table"
        echo
        echo "Paragraph that must be reachable by scrolling."
        echo
        echo '```rust'
        echo 'fn main() { println!("syntax highlighting"); }'
        echo '```'
        echo
        echo "## Unicode"
        echo
        echo "中文测试 — Thai: สวัสดี"
    } > "$DOC"
    echo "using generated fixture: $DOC"
fi

export DISPLAY=":$DISPLAY_NUM" WINIT_UNIX_BACKEND=x11 WAYLAND_DISPLAY=
# md-viewer persists scroll position and open tabs; isolate so every run starts
# at the top of the document.
export XDG_DATA_HOME="/tmp/mdv-$TAG-data" XDG_CONFIG_HOME="/tmp/mdv-$TAG-config"

APP_PID=""
XVFB_PID=""
# Safe to call mid-run: touches only the application.
kill_app() {
    # Kill by recorded PID, matching scroll-regression.sh. Name matching is not
    # reliable: Linux truncates a process's comm to 15 characters, so a binary
    # copied to a longer name is missed, and `pkill -f` would match this
    # script's own command line and kill the run itself.
    [ -n "$APP_PID" ] && kill -9 "$APP_PID" 2>/dev/null
    true
}

# EXIT trap only — never call this while the run still needs the display.
cleanup() {
    kill_app
    # Kill the Xvfb this run started. Leaving it behind means the next run's
    # blunt `pkill -9 Xvfb` has to clean up after us — which also kills any
    # unrelated Xvfb on the machine, and races with a concurrent guard run.
    [ -n "$XVFB_PID" ] && kill -9 "$XVFB_PID" 2>/dev/null
    # The generated fixture's folder, never a document given as an argument.
    case "$FIXTURE_DIR" in
        /tmp/mdv-visreg-?*) rm -rf -- "$FIXTURE_DIR" ;;
    esac
    true
}
trap cleanup EXIT

echo "== starting Xvfb on :$DISPLAY_NUM =="
# Never take over a display that is in use: other programs run on virtual
# displays too, and this one kills its server and types into its windows.
if xdpyinfo -display ":$DISPLAY_NUM" >/dev/null 2>&1; then
    echo "error: display :$DISPLAY_NUM is in use; choose another with MDV_DISPLAY" >&2
    exit 2
fi
rm -f "/tmp/.X${DISPLAY_NUM}-lock" "/tmp/.X11-unix/X${DISPLAY_NUM}"
# Redirect: a backgrounded process that inherits stdout holds the pipe open,
# so `scripts/visual-regression.sh | tail` would hang forever waiting for EOF.
Xvfb ":$DISPLAY_NUM" -screen 0 1920x1080x24 >/dev/null 2>&1 &
XVFB_PID=$!
sleep 2
if ! xdpyinfo >/dev/null 2>&1; then
    echo "error: Xvfb is not responding on :$DISPLAY_NUM" >&2
    exit 2
fi

kill_app
rm -rf "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "/tmp/shot-$TAG-"*.png
mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME"

# Screenshots of an obscured X11 window return the *overlapping* window's
# pixels, so a leftover instance silently corrupts the comparison. Insist on
# exactly one window.
STALE=$(xdotool search --name "Markdown Viewer" 2>/dev/null | wc -l)
if [ "$STALE" -ne 0 ]; then
    echo "error: $STALE stale md-viewer windows remain on :$DISPLAY_NUM" >&2
    exit 2
fi

echo "== launching $BIN =="
# A bus that does not exist, not an unset variable: without
# DBUS_SESSION_BUS_ADDRESS, zbus (the file picker's portal probe) connects to
# $XDG_RUNTIME_DIR/bus, the real desktop's bus, and a file dialog the run opens
# appears on the real desktop (docs/LESSONS.md, devlog 183). env's -u options
# come before the assignment.
setsid env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
    DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus \
    "$BIN" --foreground "$DOC" </dev/null >"/tmp/mdv-$TAG.log" 2>&1 &
APP_PID=$!
sleep 5

WINDOWS=$(xdotool search --name "Markdown Viewer" 2>/dev/null)
COUNT=$(echo "$WINDOWS" | grep -c .)
if [ "$COUNT" -ne 1 ]; then
    echo "error: expected exactly 1 window, found $COUNT" >&2
    exit 2
fi
WID=$(echo "$WINDOWS" | head -1)
xdotool windowsize "$WID" 1200 800
sleep 2
xdotool mousemove 600 400
sleep 0.5

for step in 0 1 2 3 4 5 6; do
    if [ "$step" -gt 0 ]; then
        for _ in $(seq 1 10); do xdotool click 5; sleep 0.04; done
        sleep 0.7
    fi
    import -window "$WID" "/tmp/shot-$TAG-$step.png" 2>/dev/null
done

echo "== analysing =="
python3 - "$TAG" <<'PY'
import sys, glob
from PIL import Image

tag = sys.argv[1]
shots = sorted(glob.glob(f"/tmp/shot-{tag}-*.png"))
if not shots:
    print("error: no screenshots captured"); sys.exit(2)

def analyse(path):
    im = Image.open(path).convert("RGB")
    w, h = im.size
    px = im.load()
    def differs(x, y):
        return sum(abs(a - b) for a, b in zip(px[x, y], bg)) > 30
    # Document pane only: right of the file explorer, left of the outline.
    left, right = 230, w - 220
    # Its background: the colour most of it has. A fixed spot can lie on a
    # letter, as the rows' height depends on the look.
    bg = max(im.crop((left, 50, right, h - 20)).getcolors(w * h))[1]
    content = sum(1 for y in range(50, h - 20, 4) for x in range(left, right, 4)
                  if differs(x, y))
    edges = [next((x for x in range(left, right) if differs(x, y)), None)
             for y in range(60, 220, 10)]
    edges = sorted(e for e in edges if e is not None)
    # The leftmost of one row alone is a heading's fold arrow, left of the
    # text (devlog 261); content that shifted does so in many rows.
    if len(edges) > 1 and edges[1] - edges[0] > 4:
        edges = edges[1:]
    return content, (edges[0] if edges else None)

results = [analyse(p) for p in shots]
baseline_edge = results[0][1]
failures = []

for path, (content, edge) in zip(shots, results):
    print(f"  {path.split('/')[-1]}: content_px={content:6d} left_edge={edge}")
    # A frame that paints almost nothing means the slice was anchored outside
    # the viewport — the "blank page below the table" failure.
    if content < 500:
        failures.append(f"{path}: only {content} content pixels — frame is effectively blank")
    # Content must stay in the same column at every scroll position.
    # Tolerance, deliberately loose. The defect this guard exists for moved
    # content by 38 px (docs/LESSONS.md, "Viewport slices must reproduce the
    # bootstrap's layout"). A 2 px bound was far tighter than that needs and
    # flagged legitimate layout instead: #164 gives Markdown table cells 4 px
    # of inset per side, so any frame showing a table reports a 4-6 px "shift"
    # against a baseline frame that shows flush-left prose. The metric compares
    # the leftmost pixel of *whatever content a frame happens to show*, not the
    # same content across frames, so a bound near the noise floor is a false
    # alarm generator. 12 px still catches the 38 px class by a factor of three.
    if edge is not None and baseline_edge is not None and abs(edge - baseline_edge) > 12:
        failures.append(
            f"{path}: content starts at x={edge}, baseline is x={baseline_edge} "
            f"({abs(edge - baseline_edge)}px shift)")

if failures:
    print("\nFAIL")
    for f in failures:
        print("  " + f)
    sys.exit(1)
print("\nPASS: no blank frames, no horizontal drift across scroll positions")
PY
STATUS=$?

echo "== done (screenshots left in /tmp/shot-$TAG-*.png) =="
exit $STATUS
