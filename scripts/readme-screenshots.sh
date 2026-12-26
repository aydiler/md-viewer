#!/usr/bin/env bash
# Takes the README's pictures of the real app on a virtual display, from the
# notes in screenshots/demo.
#
#   scripts/readme-screenshots.sh target/release-dev/md-viewer [NAME ...]
#
# Needs Xvfb, xdotool, setxkbmap and ImageMagick; pngquant makes them smaller. Look at every picture
# before committing it. The pictures have twice the window's size, so they stay
# sharp. The software stores show some of them too (data/*.metainfo.xml): keep
# the names. NAMEs can be split over several calls, which may run side by side.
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
notes="$home/documents/hut-tour"
mkdir -p "$home/documents" "$home/data/md-viewer"
cp -r screenshots/demo "$notes"
export HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache"
export WINIT_UNIX_BACKEND=x11 WINIT_X11_SCALE_FACTOR=2 DISPLAY="$display" DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus
unset WAYLAND_DISPLAY WAYLAND_SOCKET
Xvfb "$display" -screen 0 2800x1800x24 > /dev/null 2>&1 &
server=$!
app=""
stop() { [ -z "$app" ] || kill "$app" 2> /dev/null || true; kill "$server" 2> /dev/null || true; rm -rf "$home"; }
trap stop EXIT
sleep 1
kill -0 "$server" 2> /dev/null || { echo "Xvfb did not start on $display" >&2; exit 2; }
setxkbmap us

key() { for k in "$@"; do xdotool key "$k"; sleep 0.25; done; }
text() { xdotool type --delay 40 -- "$1"; sleep 0.4; }
# The window's last corner: outside of it, it would keep the pointer where it was.
away() { xdotool mousemove $((${size%x*} * 2 - 1)) $((${size#*x} * 2 - 1)); sleep 0.8; }

size=1280x800 # of the window, in points
sides=true    # the outline and, with it, a wider window

# At most 256 colours, which the window hardly has more of.
small() { ! command -v pngquant > /dev/null || pngquant --force --skip-if-larger --quality 90-100 --output "$1" -- "$1" || true; }

# shot NAME FILES LOOK DARK [command ...]: open FILES in tabs, the last in
# front, run the command, take it.
shot() {
    local name="$1" files="$2" file look="$3" dark="$4"
    shift 4
    [ -z "$only" ] || [[ " $only " == *" $name "* ]] || return 0
    echo "  $name"
    rm -rf "$notes" && cp -r screenshots/demo "$notes"
    local width=$((${size%x*} * 2)) height=$((${size#*x} * 2))
    cat > "$home/data/md-viewer/app.ron" << RON
{"md-viewer-state": "(dark_mode:Some($dark),follow_system_theme:Some(false),look:Some($look),show_outline:Some($sides),show_explorer:Some(true),explorer_width:Some(190.0),outline_width:Some(190.0),explorer_root:Some(\"$notes\"))"}
RON
    local paths=()
    for file in $files; do paths+=("$notes/$file"); done
    "$bin" "${paths[@]}" > /dev/null 2>&1 &
    app=$!
    local window=""
    for _ in $(seq 60); do
        window="$(xdotool search --onlyvisible --name . 2> /dev/null | head -1 || true)"
        [ -z "$window" ] || break
        sleep 0.2
    done
    xdotool windowmove "$window" 0 0 windowsize "$window" "$width" "$height"
    sleep 0.3
    xdotool windowfocus "$window"
    away
    sleep 1.5
    "$@"
    import -window "$window" -strip "$out/$name.png"
    small "$out/$name.png"
    kill "$app"
    wait "$app" 2> /dev/null || true
    app=""
}

search() { key ctrl+f; text hut; key Return; away; }
in_place() { key F2; key Down; key ctrl+End; key Return; text /; away; }
# Reading mode, once its hint has gone.
reading() { key F9; away; sleep 5; }
commands() { key F1; text "export"; away; }
# Another program saves the file while it is open.
saved_elsewhere() {
    sed -i -e 's/for six people/for eight people/' \
        -e 's/| 11 km | 700 m | 4 h 55 |/| 13 km | 700 m | 5 h 10 |/' \
        -e 's/leave out the breaks/count one break a day/' "$notes/tour.md"
    sleep 1.5
}

only="$*"
echo "== taking the pictures =="
tabs="walking-times.md packing.md tour.md"
size=1400x875
shot dark-mode "$tabs" Folio true true
shot light-mode "$tabs" Folio false true
shot changes tour.md Folio false saved_elsewhere
size=1280x800
shot edit-in-place "$tabs" Folio true in_place
shot math-rendering "tour.md walking-times.md" Folio true true
shot commands "$tabs" Folio true commands
size=1280x680
shot rtl greetings.md Folio false true
size=1280x800
shot search "$tabs" Folio true search
# Only the page: notes beside a text, which the others leave out.
size=1000x332 sides=false
shot footnotes huts/larch-hut.md Folio true reading
# The four looks in one picture, large enough to read on the page.
if [ -z "$only" ] || [[ " $only " == *" looks "* ]]; then
    size=660x382 sides=false only=""
    out="$home"
    shot 1 tour.md Folio true reading
    shot 2 tour.md Slate false reading
    shot 3 tour.md Paper false reading
    shot 4 tour.md Forest true reading
    out="$PWD/screenshots"
    magick montage "$home"/[1-4].png -tile 2x2 -geometry +12+12 -background '#808080' "$out/looks.png"
    small "$out/looks.png"
fi
echo "== done: $out =="
