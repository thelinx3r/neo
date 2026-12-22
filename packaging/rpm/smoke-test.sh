#!/bin/sh
# Installs the NeoSet RPMs on the distribution this runs on, the way a user would (the package
# manager pulls the dependencies from the distribution's own repositories), then checks both
# versions of NeoSet:
#
# - the plain one (neoset, neoset-studio): the neoset command renders a look, NeoSet Studio opens a
#   window and renders itself on a virtual X display, and the AI models are a download it offers;
# - then the AI-bundled one (neoset-studio-ai and the model packages): the models are found where
#   the packages put them, the precise finder runs, and they cannot be deleted from the app.
#
# Used by .github/workflows/rpm.yml in Fedora, AlmaLinux and openSUSE containers, as root.
#
#   smoke-test.sh RPM_DIR MODEL_RPM_DIR OUT_DIR [finest]
#
#   OUT_DIR/render.png      a look rendered by `neoset render`
#   OUT_DIR/studio.png      NeoSet Studio's window, from its --screenshot option
#   OUT_DIR/cutout.png      a cut-out look, its subject found by the bundled Precise model
#   finest                  also run the Finest model (slow: about 40 s and 5 GB of memory)
set -eu

rpms=$1
models=$2
out=$3
finest=${4:-}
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

# The plain version first (not the source package, not the AI-bundled one), and what the test needs
# besides it: a virtual X server and Mesa's software OpenGL.
set --
for p in "$rpms"/*.rpm; do
    case "$p" in *.src.rpm | */neoset-studio-ai-*) ;; *) set -- "$@" "$p" ;; esac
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
if rpm -q neoset-studio-ai > /dev/null 2>&1; then
    echo "the AI-bundled version should not be installed yet" >&2
    exit 1
fi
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
# The plain version has no model: it offers the download.
neoset finders | tee "$out/finders-plain.txt"
grep -q '^precise .*free download' "$out/finders-plain.txt"
test ! -e /usr/share/neoset/models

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
else
    # Reported, not hidden: the window test then runs on the other distributions only.
    echo "::warning::$PRETTY_NAME offers no virtual X server (Xvfb), so NeoSet Studio's window was not opened here"
fi

echo "== neoset-studio-ai"
add "$rpms"/neoset-studio-ai-*.noarch.rpm "$models"/neoset-model-*.noarch.rpm
rpm -q neoset-studio-ai
rpm -qa 'neoset-model-*' | sort
neoset finders | tee "$out/finders-ai.txt"
grep -q '^precise .*built in' "$out/finders-ai.txt"
grep -q '^finest .*built in' "$out/finders-ai.txt"
test -s /usr/share/licenses/neoset-model-precise/LICENSE
timeout 600 neoset render l.sticker_pop -o "$out/cutout.png" --size 640x400 --subject precise 2> "$out/precise.txt"
cat "$out/precise.txt"
grep -q 'subject found (precise)' "$out/precise.txt"
test -s "$out/cutout.png"
if [ -n "$finest" ]; then
    timeout 900 neoset render l.sticker_pop -o "$out/cutout-finest.png" --size 640x400 --subject finest 2> "$out/finest.txt"
    cat "$out/finest.txt"
    grep -q 'subject found (finest)' "$out/finest.txt"
fi
# A model that came with a package stays when the app is asked to delete it.
if neoset finders remove precise; then
    echo "neoset finders remove deleted a model that a package installed" >&2
    exit 1
fi
test -f /usr/share/neoset/models/subject-precise.onnx

if [ -n "$window" ]; then
    echo "== all good on $PRETTY_NAME"
else
    echo "== packages and neoset good on $PRETTY_NAME (no window test)"
fi
