#!/usr/bin/env bash
# Checks the window the way people use it (devlog 242): contrast, cut-off and
# overlapping text, crowded, small or nameless controls, and a walk with Tab,
# for every screen in src/ui_check/screens.rs, in four window sizes and all
# looks. Needs no display: the pictures are drawn by the test itself.
#
#   scripts/ui-check.sh                         all screens
#   scripts/ui-check.sh --out before            keep the pictures under a name
#   scripts/ui-check.sh --compare before        also mark what differs from them
#   scripts/ui-check.sh --screen "block table"  only screens with this in the name
#
# The folder it prints holds a picture per window, the ones with findings
# marked in red (marked/), what changed (changed/) and report.txt.
# Exit code: 0 = nothing found, 1 = findings or a failed build.
set -euo pipefail
cd "$(dirname "$0")/.."

ROOT="${XDG_CACHE_HOME:-$HOME/.cache}/md-viewer-ui-check"
out=now before="" screen=""
while [ $# -gt 0 ]; do
    case "$1" in
        --out | --compare | --screen)
            [ $# -gt 1 ] || { echo "$1 needs a value" >&2; exit 2; }
            case "$1" in
                --out) out="$2" ;;
                --compare) before="$2" ;;
                --screen) screen="$2" ;;
            esac
            shift 2
            ;;
        *)
            sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//'
            exit 2
            ;;
    esac
done
for name in "$out" ${before:+"$before"}; do
    case "$name" in
        "" | .* | *[!A-Za-z0-9._-]*) echo "a name is letters, digits, . _ and -" >&2; exit 2 ;;
    esac
done
if [ -n "$before" ]; then
    [ -d "$ROOT/$before" ] || { echo "no pictures under $ROOT/$before" >&2; exit 2; }
    [ "$before" != "$out" ] || { echo "--out and --compare name the same folder" >&2; exit 2; }
    export MDV_UI_BEFORE="$ROOT/$before"
fi
mkdir -p "$ROOT"
exec 9> "$ROOT/.lock"
flock 9 # one run at a time
rm -rf "${ROOT:?}/$out"
mkdir -p "$ROOT/$out"
export MDV_UI_CHECK="$ROOT/$out" MDV_UI_SCREEN="$screen"
echo "== checking (about a minute after the build) =="
status=0
cargo test --bin md-viewer the_window_has_no_faults -- --nocapture > "$ROOT/$out/log.txt" 2>&1 || status=1
grep ' pictures differ from before\|% of the window' "$ROOT/$out/log.txt" || true
if [ -s "$ROOT/$out/report.txt" ]; then
    cat "$ROOT/$out/report.txt"
elif [ "$status" -ne 0 ]; then
    tail -30 "$ROOT/$out/log.txt"
else
    echo "nothing found"
fi
echo "== $(find "$ROOT/$out" -maxdepth 1 -name '*.png' | wc -l) pictures in $ROOT/$out, look at them too =="
exit "$status"
