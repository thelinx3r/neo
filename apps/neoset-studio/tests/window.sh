#!/bin/sh
# Opens the real NeoSet Studio on an X display and uses the system's clipboard with real key
# presses: pastes a word into the "Find anything" box, selects it, copies it, and looks at what
# other programs then get.
#
# The other tests drive the studio without a window, so they cannot tell whether it was built with
# the clipboard (0.2.0 was not: a feature of eframe was missing, and nothing could be pasted).
#
#   xvfb-run -a -s "-screen 0 1700x1100x24" apps/neoset-studio/tests/window.sh target/debug/neoset-studio
#
# Needs xdotool and xclip.
set -eu

studio=$1
in="pasted-$$"
log=$(mktemp)

xclip -version >/dev/null 2>&1 && command -v xdotool >/dev/null || { echo "window.sh needs xdotool and xclip" >&2; exit 2; }

# What another program finds on the clipboard.
clipboard() { timeout 5 xclip -selection clipboard -o 2>/dev/null || true; }
# What another program puts there.
put() { printf %s "$1" | xclip -selection clipboard -i >/dev/null 2>&1; }

LIBGL_ALWAYS_SOFTWARE=1 NEOSET_NO_PREFS=1 WAYLAND_DISPLAY='' "$studio" --open l.cyber_neon --size 1400x900 >"$log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; rm -f "$log"' EXIT

window=
for _ in $(seq 120); do
    window=$(xdotool search --all --onlyvisible --pid "$pid" --name "NeoSet Studio" 2>/dev/null | tail -n 1) || true
    [ -n "$window" ] && break
    kill -0 "$pid" 2>/dev/null || { echo "NeoSet Studio ended:" >&2; cat "$log" >&2; exit 1; }
    sleep 0.5
done
[ -n "$window" ] || { echo "NeoSet Studio opened no window:" >&2; cat "$log" >&2; exit 1; }

press() {
    xdotool windowfocus --sync "$window"
    for keys in "$@"; do
        xdotool key --clearmodifiers "$keys"
        sleep 0.7
    done
}

# A slow machine may still be drawing the first frame when the first keys arrive.
for try in 1 2 3 4 5; do
    put "$in"
    press ctrl+k ctrl+a ctrl+v ctrl+a
    put "something else"
    press ctrl+c
    got=$(clipboard)
    if [ "$got" = "$in" ]; then
        echo "Pasted and copied with the system's clipboard."
        exit 0
    fi
    echo "Try $try: pasted '$in', then copied '$got'" >&2
    press Escape
    sleep 2
done
echo "The clipboard does not work in $studio." >&2
cat "$log" >&2
exit 1
