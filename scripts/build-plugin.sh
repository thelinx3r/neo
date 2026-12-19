#!/usr/bin/env sh
# Builds the NeoSet plug-in for PhotoCraft and refreshes the module the CLI and Studio export from
# (plugins/photocraft-neoset/dist/neoset.wasm, which is itself an installable plug-in: the LINXEN
# Signature look).
#
#   scripts/build-plugin.sh           build and refresh dist/neoset.wasm
#   scripts/build-plugin.sh --check   also run it in PhotoCraft's own plug-in host (downloads and
#                                     builds the host crates at the pinned PhotoCraft commit)
set -eu
cd "$(dirname "$0")/.."
cargo build -p photocraft-neoset --target wasm32-unknown-unknown --profile plugin
cp target/wasm32-unknown-unknown/plugin/photocraft_neoset.wasm plugins/photocraft-neoset/dist/neoset.wasm
echo "plugins/photocraft-neoset/dist/neoset.wasm: $(wc -c < plugins/photocraft-neoset/dist/neoset.wasm) bytes"
if [ "${1:-}" = "--check" ]; then
    cargo run --release --manifest-path tools/photocraft-host-check/Cargo.toml -- plugins/photocraft-neoset/dist/neoset.wasm
fi
