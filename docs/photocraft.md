# NeoSet in PhotoCraft

This page explains how NeoSet runs in PhotoCraft today, what was measured in PhotoCraft's own plug-in
host, and the plan for contributing NeoSet to the ArtCraft apps.

All PhotoCraft facts below were checked against [storytold/photocraft](https://github.com/storytold/photocraft)
at commit `41f53122` (v0.24) and its plug-in documentation (`docs/plugins.md`, plug-in ABI v1).

## Today: NeoSet looks as PhotoCraft filter plug-ins

PhotoCraft runs filter plug-ins as sandboxed WebAssembly modules (plug-in ABI v1): no imports, no file
system, no network, pixels handed over as `f32` samples in bands. NeoSet needs nothing more, so any
NeoSet look can be used in PhotoCraft **today, without any change to PhotoCraft**.

```sh
neoset plugin l.cyber_neon -o cyber-neon.wasm      # or File › Export PhotoCraft Plug-in… in the studio
```

In PhotoCraft: **Filter › Plug-ins › Install Plug-in…**, then the look is under **Filter › Plug-ins**,
with a generated dialog and live preview, and it can be recorded as a smart filter.

### How the plug-in is built

`plugins/photocraft-neoset` compiles the NeoSet engine to one WebAssembly module with a reserved
**payload slot** (512 KiB). Exporting a node does not compile anything: it writes the node and every
node it is built from (a NeoDAG bundle) and the precomputed manifest into the slot of a copy of the
module. So the studio and the command line can make a plug-in of any node in a fraction of a second,
without a compiler.

| PhotoCraft asks for | NeoSet gives |
|---|---|
| `pc_abi_version() → 1` | 1 |
| `pc_manifest()` | the manifest stored in the payload (computing it inside the sandbox would cost more than the 50 million instructions PhotoCraft allows for it, for the largest looks) |
| `pc_alloc`, `pc_filter` | a band renderer: the bundled NeoDAG is read, the node rendered on the band with the exact kernels NeoSet uses, and the result written back |
| `params` | the node's macros, in order: numbers, whole numbers, switches and choices (colour macros keep their default, as the ABI has no colour parameter), then **Effect size**, which scales every length in the look |
| `overlap` | the node's reach (how far its blurs, glows and displacements look), up to the ABI's 256 px |
| colour modes | RGB, indexed, grayscale and duotone; alpha is kept |

Because every NeoSet kernel is band-safe, deterministic and scale-true, a plug-in renders a band exactly
as that part of the whole picture would, and PhotoCraft's reduced live preview shows the same lengths as
the final result (lengths are marked `"unit": "px"`, so the host scales them for reduced previews).
Sixteen stock nodes contain operations that need the whole frame (mirror, kaleidoscope, vortex, pinch
and bulge, polar wrap for tiny planets and tunnels, lens distortion, radial blur); they are refused at
export with that reason.

### Checked in PhotoCraft's own host

`tools/photocraft-host-check` builds PhotoCraft's plug-in crates at the pinned commit and, for each
exported module, does what PhotoCraft does: installs it (validation, manifest checks), applies it to a
picture under the default limits with PhotoCraft's own banding and padding, and compares the result with
NeoSet's direct render.

```
scripts/build-plugin.sh --check
…
all 13 modules loaded, ran within PhotoCraft's default limits and matched NeoSet within 2 levels; 4 refused at export
```

“2 levels” is in 8-bit terms (2/255); in practice almost every sample is identical.

### The instruction budget

PhotoCraft meters plug-ins: each call may run 50 million WebAssembly instructions plus 4,000 per sample,
which is 16,000 per RGBA pixel. A look is a chain of many operations, so this is the real limit on what
can be exported. What was measured with the host's interpreter (`wasmi`, the same version and
settings):

- Generic library maths is expensive in an interpreter (a `powf` costs about 700 instructions). NeoSet's
  hot paths now use sRGB lookup tables and fast `pow`/`exp2`/`log2`/`cbrt` accurate to about 1e-6,
  which made looks 2–4× cheaper without changing any picture by more than 1/255.
- **217 of the 272 band-safe stock composites** run within 90% of the allowance, including 197 of the
  207 micro settings and components; LINXEN Signature, the ready-made plug-in, uses 82%.
- The heaviest looks and most signatures do not fit. `export_checked` runs every new plug-in in the same
  interpreter at its default, lowest and highest settings before writing it, and refuses one that would
  run out, with a sentence that says so (“Neon Noir needs about 26 845 instructions per pixel, 168% of
  what PhotoCraft allows a plug-in…”). Nobody installs a filter that fails halfway through a picture.

## Contribution plan

NeoSet is written to PhotoCraft's contribution rules from the start, so contributing it is a sequence
of reviewable steps rather than a rewrite.

### 1. LINXEN plug-in pack (no change to PhotoCraft)

Publish a set of NeoSet looks as ready-made `.wasm` plug-ins, made with `neoset plugin`. People can use
NeoSet in PhotoCraft the day it is announced, and the plug-in system gets a substantial real-world user.

### 2. Small, general proposals for the plug-in ABI

Measured needs that would help every plug-in author, each proposed separately as an RFC:

- **A cost hint in the manifest** (for example `"cost": 2.0`, within a host-set ceiling), or a
  per-plug-in fuel preference, so richer filters can run on large documents. Today 55 stock nodes, mostly
  the richest looks and signatures, are over budget only because they chain many operations.
- **Colour parameters** (`"type": "color"`), which NeoSet macros and many other filters need.

### 3. NeoSet inside PhotoCraft

The NeoSet crates are ready to become PhotoCraft crates:

| PhotoCraft rule | NeoSet |
|---|---|
| Rust only, no `unsafe` | All crates forbid `unsafe` (the plug-in's four exports need `#[unsafe(no_mangle)]`, and only there). |
| No panics outside tests | `unwrap`/`expect`/`panic!`/`todo!` denied by workspace lints. |
| Every action is a command, panels dispatch commands, headless parity | Every NeoDAG change is a serialisable `neodag::Command` (`neoset.node.create`, `neoset.path.connect`, …); the studio's panels only emit them, and `neoset run` runs the same ones headless. They map one-to-one onto PhotoCraft engine commands. |
| Theme tokens, English-keyed translations, accessibility | Studio colours and sizes are tokens; strings go through `tr("English")`; custom widgets report roles and names, and the UI tests find them that way. |
| Licences | Every dependency is MIT and/or Apache-2.0 and already in PhotoCraft's dependency tree (serde, serde_json, thiserror, rayon, image, wasmi, egui/eframe, rfd, egui_kittest). |
| Clean room, provenance | All operations, looks and the sample pictures are original: the sample scene and test chart are generated by code (`neofx::sample`). No trademarked names in nodes, tags or the vocabulary. |
| Tests assert relations | Bands match the whole render; reduced previews match full renders; undo restores the graph; exports pass the host's checks. |
| WebAssembly | `neodag`, `neofx` and `neoagent` build for `wasm32-unknown-unknown` (the plug-in is the proof), so NeoSet works in PhotoCraft's web build too. |

The work upstream would be: register the `neoset.*` commands with the engine (a look applies as one
undoable step, and can be a smart filter natively, without the plug-in budget), port the studio's panels
(library, inspector, stack, graph, NeoAgent) to PhotoCraft's UI facade, and add integration tests in
PhotoCraft's `tests/it` suite. The studio in this repository is the working specification for those
panels.

### Getting credit upstream

PhotoCraft credits every contributor by GitHub username automatically, from the merged history
(`contributors/contributors.json`, shown in Help › About). A contributor can also add their own entry to
`contributors/people.toml`, in a pull request they commit themselves, to choose the name shown there
(for example a display name of “LINXEN”). Inside the product, LINXEN is credited where the work is: the
plug-ins carry `"author": "LINXEN"` in their manifests, and NeoSet's nodes, docs and About window name
the project.

PhotoCraft's own process, which the steps above follow:

- Changes to the rules or the plug-in ABI go through an RFC in storytold/craft-contrib first.
- Before writing code for an issue, claim it with a one-line comment and check no open PR covers it.
- UI changes come with before and after screenshots (the studio's `--screenshot` option makes them).
- Pull requests stay small and focused: each stage above is several pull requests, not one.

## How a reviewer can check all this

```sh
cargo test --workspace                     # every crate, including headless UI tests of the studio
scripts/build-plugin.sh --check            # rebuild the module, run it in PhotoCraft's host
cargo run --release --manifest-path tools/photocraft-host-check/Cargo.toml -- \
    plugins/photocraft-neoset/dist/neoset.wasm --cost --all   # the budget of every stock node
```
