#!/bin/sh
# Installs the NeoSet RPMs on the distribution this runs on, the way a user would (the package
# manager pulls the dependencies from the distribution's own repositories), then checks that the
# neoset command renders a look, that NeoSet Studio opens a window and renders itself on a virtual X
# display, and that the AI model came with them: the app finds it where its package put it, the
# precise finder runs with it, and it cannot be deleted from the app. If window.sh (the studio's own
# window test, apps/neoset-studio/tests/window.sh) is beside this script, it runs on the installed
# studio too: it types into the real window, pasting and copying with the system's clipboard.
#
# Used by .github/workflows/rpm.yml in Fedora, AlmaLinux and openSUSE containers, as root.
#
#   smoke-test.sh RPM_DIR MODEL_RPM_DIR OUT_DIR
#
#   OUT_DIR/render.png      a look rendered by `neoset render`
#   OUT_DIR/studio.png      NeoSet Studio's window, from its --screenshot option
#   OUT_DIR/cutout.png      a cut-out look, its subject found by the bundled Precise model
set -eu

rpms=$1
models=$2
out=$3
here=$(dirname "$0")
mkdir -p "$out"

# shellcheck source=/dev/null
. /etc/os-release
echo "== $PRETTY_NAME ($(uname -m))"

case " $ID ${ID_LIKE:-} " in
    *" suse "* | *" opensuse "* | *opensuse*) suse=1 ;;
    *) suse= ;;
esac

# Installs RPM files (or package names) with the distribution's package manager.
add() {
    if [ -n "$suse" ]; then
        zypper --non-interactive install --allow-unsigned-rpm "$@"
    else
        dnf -y install "$@"
    fi
}

# NeoSet and its model package (not the source package), and what the test needs besides them: a
# virtual X server and Mesa's software OpenGL.
set --
for p in "$rpms"/*.rpm "$models"/neoset-model-*.noarch.rpm; do
    case "$p" in *.src.rpm) ;; *) set -- "$@" "$p" ;; esac
done
if [ -n "$suse" ]; then
    # openSUSE's mirrors are sometimes caught halfway through publishing new metadata: try again.
    for attempt in 1 2 3 4; do
        zypper --non-interactive refresh && break
        [ "$attempt" = 4 ] && exit 1
        sleep 60
    done
fi
add "$@"
case "$suse" in
    1)
        zypper --non-interactive install --no-recommends xorg-x11-server-Xvfb Mesa-dri
        ;;
    *)
        dnf -y install --setopt=install_weak_deps=False mesa-dri-drivers
        # Enterprise Linux 10 has no X server in its main repositories: look in CRB, then EPEL.
        dnf -y install --setopt=install_weak_deps=False xorg-x11-server-Xvfb ||
            dnf -y install --setopt=install_weak_deps=False --enablerepo=crb xorg-x11-server-Xvfb ||
            { dnf -y install epel-release && dnf -y install --setopt=install_weak_deps=False xorg-x11-server-Xvfb; } ||
            true
        ;;
esac

echo "== installed"
rpm -q neoset neoset-studio
rpm -qa 'neoset-model-*' | sort
test -x /usr/bin/neoset
test -x /usr/bin/neoset-studio
test -f /usr/share/applications/com.linxen.neoset.desktop
test -f /usr/share/metainfo/com.linxen.neoset.metainfo.xml
test -f /usr/share/icons/hicolor/scalable/apps/com.linxen.neoset.svg
test -f /usr/share/licenses/neoset/LICENSE.dependencies
test -f /usr/share/licenses/neoset-studio/OFL-Inter.txt

echo "== neoset"
neoset --help | head -n 3
neoset check
neoset list --level 5
neoset render l.cyber_neon -o "$out/render.png" --size 480x320
test -s "$out/render.png"
neoset plugin l.cyber_neon -o "$out/cyber-neon.wasm"
test -s "$out/cyber-neon.wasm"
# The AI model came with NeoSet: nothing is left to download.
neoset finders | tee "$out/finders.txt"
grep -q '^precise .*built in' "$out/finders.txt"
if grep 'free download' "$out/finders.txt"; then
    echo "NeoSet left a model to download" >&2
    exit 1
fi
test -s /usr/share/licenses/neoset-model-precise/LICENSE
timeout 600 neoset render l.sticker_pop -o "$out/cutout.png" --size 640x400 --subject precise 2> "$out/precise.txt"
cat "$out/precise.txt"
grep -q 'subject found (precise)' "$out/precise.txt"
test -s "$out/cutout.png"
# A model that came with a package stays when the app is asked to delete it.
before=$(rpm -ql neoset-model-precise | grep '^/usr/share/neoset/models/')
if neoset finders remove precise; then
    echo "neoset finders remove deleted a model that a package installed" >&2
    exit 1
fi
test -f "$before"

echo "== neoset-studio"
neoset-studio --help | head -n 1
window=
if command -v Xvfb > /dev/null; then
    Xvfb :99 -screen 0 1600x1000x24 -nolisten tcp > "$out/xvfb.log" 2>&1 &
    xvfb=$!
    trap 'kill $xvfb 2>/dev/null || true' EXIT
    sleep 2
    DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1 timeout 300 neoset-studio --size 1400x900 --screenshot "$out/studio.png"
    test -s "$out/studio.png"
    window=1
    if [ -f "$here/window.sh" ]; then
        if [ -n "$suse" ]; then
            zypper --non-interactive install --no-recommends xdotool xclip || true
        else
            dnf -y install --setopt=install_weak_deps=False xdotool xclip || true
        fi
        if command -v xdotool > /dev/null && command -v xclip > /dev/null; then
            DISPLAY=:99 sh "$here/window.sh" /usr/bin/neoset-studio
        else
            echo "::warning::$PRETTY_NAME offers no xdotool or xclip, so the clipboard test did not run here"
        fi
    fi
else
    # Reported, not hidden: the window test then runs on the other distributions only.
    echo "::warning::$PRETTY_NAME offers no virtual X server (Xvfb), so NeoSet Studio's window was not opened here"
fi

if [ -n "$window" ]; then
    echo "== all good on $PRETTY_NAME"
else
    echo "== packages and neoset good on $PRETTY_NAME (no window test)"
fi
