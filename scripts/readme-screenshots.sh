#!/usr/bin/env bash
# Takes the README's pictures of the real app on a virtual display, from the
# notes in screenshots/demo.
#
#   scripts/readme-screenshots.sh target/release-dev/md-viewer [NAME ...]
#
# Needs Xvfb, xdotool, setxkbmap and ImageMagick. Look at every picture
# before committing it.
set -euo pipefail
bin="$(realpath "$1")"
shift
cd "$(dirname "$0")/.."
out="$PWD/screenshots"
# A display nobody uses: this moves windows and types into them.
in_use() { [ -e "/tmp/.X11-unix/X$1" ] || [ -e "/tmp/.X$1-lock" ]; }
number="${MDV_DISPLAY:-}"
if [ -z "$number" ]; then
    number=180
    while in_use "$number"; do number=$((number + 1)); done
elif in_use "$number"; then
    echo "display :$number is in use; leave MDV_DISPLAY out to have a free one" >&2
    exit 2
fi
display=":$number"
home="$(mktemp -d)"
notes="$home/documents/handbook"
mkdir -p "$home/documents" "$home/data/md-viewer"
cp -r screenshots/demo "$notes"
export HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache"
export WINIT_UNIX_BACKEND=x11 DISPLAY="$display" DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus
unset WAYLAND_DISPLAY WAYLAND_SOCKET
Xvfb "$display" -screen 0 1280x800x24 > /dev/null 2>&1 &
server=$!
app=""
stop() { [ -z "$app" ] || kill "$app" 2> /dev/null || true; kill "$server" 2> /dev/null || true; rm -rf "$home"; }
trap stop EXIT
sleep 1
kill -0 "$server" 2> /dev/null || { echo "Xvfb did not start on $display" >&2; exit 2; }
setxkbmap us

key() { for k in "$@"; do xdotool key "$k"; sleep 0.25; done; }
text() { xdotool type --delay 40 -- "$1"; sleep 0.4; }
click() { xdotool mousemove "$1" "$2"; sleep 0.2; xdotool click 1; sleep 0.5; }
away() { xdotool mousemove 1279 799; sleep 0.8; }

# shot NAME FILE LOOK DARK [command ...]: open FILE, run the command, take it.
shot() {
    local name="$1" file="$2" look="$3" dark="$4"
    shift 4
    [ -z "$only" ] || [[ " $only " == *" $name "* ]] || return 0
    echo "  $name"
    cat > "$home/data/md-viewer/app.ron" << RON
{"md-viewer-state": "(dark_mode:Some($dark),follow_system_theme:Some(false),look:Some($look),show_outline:Some(true),show_explorer:Some(true),full_width_content:Some(false),explorer_root:Some(\"$notes\"))"}
RON
    "$bin" "$notes/$file" > /dev/null 2>&1 &
    app=$!
    local window=""
    for _ in $(seq 60); do
        window="$(xdotool search --onlyvisible --name . 2> /dev/null | head -1 || true)"
        [ -z "$window" ] || break
        sleep 0.2
    done
    xdotool windowmove "$window" 0 0 windowsize "$window" 1280 800
    sleep 0.3
    xdotool windowfocus "$window"
    away
    sleep 1.5
    "$@"
    import -window root "$out/$name.png"
    kill "$app"
    wait "$app" 2> /dev/null || true
    app=""
}

search() { key ctrl+f; text tab; key Return; away; }
view_menu() { click 172 28; }
next_heading() { key ctrl+Down ctrl+Down; away; }
split() { key ctrl+alt+e; sleep 0.5; away; }
in_place() { key F2; key Down; key ctrl+End; key Return; text /; away; }
quick_open() { key ctrl+p; text "ar"; away; }

only="$*"
echo "== taking the pictures =="
shot math-rendering oscillator-fit.md Slate true true
shot syntax-highlighting architecture.md Slate true next_heading
shot tables asset-reference.md Slate true true
shot frontmatter release-notes.md Slate true true
shot rtl rtl.md Slate true true
shot search getting-started.md Slate true search
shot view-menu plan.md Slate true view_menu
shot dark-mode architecture.md Slate true true
shot light-mode architecture.md Slate false true
shot edit-in-place plan.md Slate true in_place
shot split plan.md Slate false split
shot look-paper plan.md Paper false true
shot look-forest plan.md Forest true true
shot quick-open plan.md Slate true quick_open
echo "== done: $out =="
