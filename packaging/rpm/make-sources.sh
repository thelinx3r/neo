#!/usr/bin/env bash
# Makes everything rpmbuild needs for NeoSet, from the current git commit:
#
#   packaging/rpm/make-sources.sh VERSION OUTDIR
#
#   OUTDIR/neoset.spec                   the spec, with Version set to VERSION
#   OUTDIR/neoset-VERSION.tar.xz         the repository at HEAD (git archive)
#   OUTDIR/neoset-VERSION-vendor.tar.xz  the crates it builds from, Linux targets only (offline build)
#
# VERSION is an RPM version: 0.2.0, or 0.2.0~rc.1 for a release candidate (sorts before 0.2.0).
# Needs git, cargo and cargo-vendor-filterer (cargo install cargo-vendor-filterer --locked).
set -euo pipefail

version=${1:?usage: make-sources.sh VERSION OUTDIR}
out=${2:?usage: make-sources.sh VERSION OUTDIR}
cd "$(dirname "$0")/../.."
mkdir -p "$out"
out=$(cd "$out" && pwd)

cargo_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
if [ "${version%%~*}" != "$cargo_version" ]; then
    echo "make-sources.sh: version $version does not match the workspace version $cargo_version in Cargo.toml" >&2
    exit 1
fi
if ! grep -q "<release version=\"${version%%~*}\"" packaging/linux/com.linxen.neoset.metainfo.xml; then
    echo "make-sources.sh: add a <release version=\"${version%%~*}\"> entry to packaging/linux/com.linxen.neoset.metainfo.xml" >&2
    exit 1
fi

# The source: exactly what git has at HEAD.
git archive --format=tar --prefix="neoset-$version/" HEAD | xz -T0 -9 > "$out/neoset-$version.tar.xz"

# The crates, without the ones only other platforms use (they become empty stubs, so --locked still works).
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if ! cargo vendor-filterer --versioned-dirs \
    --platform=x86_64-unknown-linux-gnu --platform=aarch64-unknown-linux-gnu \
    "$work/vendor" > "$work/vendor.log" 2>&1; then
    cat "$work/vendor.log" >&2
    exit 1
fi
# Fixed order, owner and times, so the same commit gives the same tarball.
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(git log -1 --format=%ct)" \
    -C "$work" -cf - vendor | xz -T0 -9 > "$out/neoset-$version-vendor.tar.xz"

# The spec, with the version and a changelog entry for it (release notes are on the GitHub release).
date=$(LC_ALL=C date -u -d "@$(git log -1 --format=%ct)" '+%a %b %d %Y')
{
    sed -e "s/^Version:.*/Version:        $version/" -e '/^%changelog/q' packaging/rpm/neoset.spec
    echo "* $date LINXEN - $version-1"
    echo "- NeoSet $version, built from commit $(git rev-parse --short=12 HEAD)"
} > "$out/neoset.spec"

ls -l "$out"
