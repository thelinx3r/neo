#!/usr/bin/env bash
# Makes the metadata of the NeoSet package repository from signed packages laid out the way GitHub
# serves release files: one folder per release tag.
#
#   packaging/rpm/build-repo.sh PACKAGES OUT [--first]
#
#   PACKAGES/vX.Y.Z/*.rpm    the packages of each NeoSet release
#   PACKAGES/repodata/*.rpm  the model packages, which live on the release with the tag repodata
#   OUT/repodata/            the metadata (not signed yet), naming each package as TAG/FILE
#
# Users point dnf and zypper at https://github.com/OWNER/REPO/releases/download/, so that
# repodata/repomd.xml is a file of the repodata release and TAG/FILE is a file of release TAG: the
# packages are downloaded straight from the releases, and a model package that is already
# installed is never downloaded again.
#
# With --first, the first repository, on GitHub Pages, which carries the packages themselves (in
# OUT/TAG/, copied there too) and has room for few: no neoset-studio-ai (0.2.0 only), and only the
# model packages that its NeoSet packages require.
set -euo pipefail

in=${1:?usage: build-repo.sh PACKAGES OUT [--first]}
out=${2:?usage: build-repo.sh PACKAGES OUT [--first]}
first=${3:-}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

needed=
if [ "$first" = --first ]; then
    # The exact model packages (neoset-model-KEY = V-R) that the NeoSet packages require.
    needed=$(find "$in" -name 'neoset-*.rpm' ! -name 'neoset-model-*' ! -name '*.src.rpm' -print0 |
        xargs -0 -r rpm -qp --requires 2> /dev/null |
        sed -n 's/^\(neoset-model-[a-z0-9_-]*\) = \(.*\)$/\1-\2.noarch.rpm/p' | sort -u)
fi

parts=()
for dir in "$in"/*/; do
    tag=$(basename "$dir")
    mkdir -p "$work/$tag"
    for p in "$dir"*.rpm; do
        [ -e "$p" ] || continue
        name=$(basename "$p")
        case "$name" in *.src.rpm) continue ;; esac
        if [ "$first" = --first ]; then
            case "$name" in
                neoset-studio-ai-*) continue ;;
                neoset-model-*) printf '%s\n' "$needed" | grep -qxF "$name" || continue ;;
            esac
        fi
        ln -s "$(cd "$dir" && pwd)/$name" "$work/$tag/$name"
    done
    if [ -n "$(ls -A "$work/$tag")" ]; then
        createrepo_c --quiet --no-database --general-compress-type=gz --location-prefix "$tag/" "$work/$tag"
        parts+=(--repo "$work/$tag")
    fi
done
if [ ${#parts[@]} -eq 0 ]; then
    echo "build-repo.sh: no packages in $in" >&2
    exit 1
fi

rm -rf "$out/repodata"
mkdir -p "$out"
if [ ${#parts[@]} -eq 2 ]; then
    # One release only: its metadata is the repository's.
    cp -r "${parts[1]}/repodata" "$out/repodata"
else
    # Every version of every package (so `dnf downgrade` has somewhere to go), each named by the
    # release it is on.
    mergerepo_c --all --no-database --omit-baseurl --compress-type=gz "${parts[@]}" -o "$out" > "$work/merge.log"
fi
zcat "$out"/repodata/*-primary.xml.gz | grep -o '<location [^>]*>' | sed 's/^/  /'
if [ "$first" = --first ]; then
    # This repository serves the packages itself, at the same TAG/FILE places.
    for dir in "$work"/*/; do
        tag=$(basename "$dir")
        mkdir -p "$out/$tag"
        find "$dir" -maxdepth 1 -name '*.rpm' -exec cp -L {} "$out/$tag/" \;
    done
fi
