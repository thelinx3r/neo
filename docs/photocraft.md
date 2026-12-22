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
neoset pack ~/NeoSet-Pack                          # or File › Export PhotoCraft Plug-in Pack…
```

In PhotoCraft: **Filter › Plug-ins › Install Plug-in…**, then the look is under **Filter › Plug-ins**,
with a generated dialog and live preview, and it can be recorded as a smart filter.

A **plug-in pack** is every preset of a NeoDAG as its own plug-in, in one
folder, with a `READ ME.txt`. Pointing PhotoCraft's **Edit › Preferences › Plug-ins › Use
Additional Plug-ins Folder** at that folder installs the whole set at once, and making the pack
again in the same folder updates it. From the stock library, 27 of the 101 presets become plug-ins;
the READ ME lists the others with the reason (below).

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
| `params` | the node's macros, in order: numbers, whole numbers, switches and choices (colour macros keep their default, as the ABI has no colour parameter); then **Effect Size**, which scales every length in the look; then the **dials of its building blocks** (below) |
| `overlap` | the node's reach (how far its blurs, glows and displacements look), up to the ABI's 256 px |
| colour modes | RGB, indexed, grayscale and duotone; alpha is kept |

Because every NeoSet kernel is band-safe, deterministic and scale-true, a plug-in renders a band exactly
as that part of the whole picture would. Lengths in NeoSet are measured on the picture (a thousandth
of its shorter side per unit), so a look reads the same on a 600-pixel preview and a 6000-pixel print,
and PhotoCraft's reduced live preview, whose canvas is reduced too, shows the same proportions as the
final render without any host-side length scaling. 23 stock nodes contain operations that need the
whole frame (mirror, kaleidoscope, vortex, pinch & swell, polar wrap for tiny planets and tunnels, lens
distortion, radial blur, the tracking overlay); they are refused at export with that reason.

The setting names PhotoCraft shows are the settings' own labels: PhotoCraft's dialog reads a
camelCase parameter name as words, so each is named after its English label (`filmGrainSize` shows as
“Film Grain Size”), kept unique and clear of the four names the host reserves.

### Every dial of every block

A look's own macros are the few big dials its author chose. In NeoSet Studio a designer can open any
building block and tune it; in PhotoCraft the plug-in dialog is the only place for that, so an exported
look also carries, after Effect Size, each building block's **Opacity** and every number the look
leaves fixed on that block, three levels deep (“Neon Tubes Bloom Radius”), as many as PhotoCraft's
64-setting dialog holds. In the stock pack a look offers a median of 27 such dials (up to 55).

- They are ordinary NeoDAG macros, linked one-to-one to the values the paths carried, so at their
  defaults the plug-in renders exactly the look as designed, and every check an export runs (reach,
  instruction budget at the lowest and highest settings, colour-run fusion) sees them like any other
  setting.
- A setting the look already drives from one of its own macros stays with that macro; switches,
  choices and colours stay as designed (a link carries numbers, and the ABI has no colour field).
- A dial whose blur or shift could reach further than half again the look's own reach (the band
  overlap every render pays for) is narrowed to a round number that keeps within it.
- If, with every dial at its extreme, a look would exceed the instruction allowance, the export keeps
  only its own blocks' dials, then only its own settings, and says so.

### Checked in PhotoCraft's own host

`tools/photocraft-host-check` builds PhotoCraft's plug-in crates at the pinned commit and, for each
exported module, does what PhotoCraft does: installs it (validation, manifest checks), applies it to a
picture under the default limits with PhotoCraft's own banding and padding, and compares the result with
NeoSet's direct render.

```
scripts/build-plugin.sh --check
…
all 14 modules loaded, ran within PhotoCraft's default limits and matched NeoSet within 2 levels; 3 refused at export
```

“2 levels” is in 8-bit terms (2/255); in practice almost every sample is identical.

### The instruction budget

PhotoCraft meters plug-ins: each call may run 50 million WebAssembly instructions plus 4,000 per sample,
which is 16,000 per RGBA pixel. A look is a chain of many operations, so this is the real limit on what
can be exported. What was measured with the host's interpreter (`wasmi`, the same version and
settings):

- Generic library maths is expensive in an interpreter (a `powf` costs about 700 instructions). NeoSet's
  hot paths use sRGB lookup tables, fast `pow`/`exp2`/`log2`/`cbrt` accurate to about 1e-6, per-kernel
  tables of anything that does not change per pixel, and noise with the seed's share of its hash
  worked out once; together that made looks 2–4× cheaper without changing any picture by more than
  1/255 (the noise and the tables are bit for bit the same).
- **Fused colour runs.** When a look is over the allowance, a run of two or more colour-only steps in
  its chain can be baked into one 33-point lookup table per run. This is used only when the result
  matches the exact render within one 8-bit level on every pixel of two test pictures (a sunlit scene
  and a sweep of every hue, shade and saturation), at the look's default, lowest and highest settings;
  hue-selective steps are never fused, since a table cannot hold their sharp turn near grey.
- **372 of the 464 band-safe stock composites** run within 90% of the allowance at their designed
  settings, including 342 of the 390 micro settings and components; LINXEN Signature uses 78%.
- The richest presets, most signatures, and nine operations do not fit: brushwork, smooth paint,
  watercolour, fibre bleed, print wall, star glints, night sky, flow strokes and cracks, which paint
  stroke by stroke or follow each pixel along long paths. `export_checked` runs every new plug-in
  in the same interpreter at its default, lowest and highest settings before writing it, and refuses
  one that would run out, with a sentence that says so (“Neon Noir needs about 23 258 instructions per
  pixel, 145% of what PhotoCraft allows a plug-in…”). Nobody installs a filter that fails halfway
  through a picture, and no look is thinned out to fit: those looks run at full quality in NeoSet
  Studio, and the contribution plan below is how they reach PhotoCraft.

## Contribution plan

NeoSet is written to PhotoCraft's contribution rules from the start, so contributing it is a sequence
of reviewable steps rather than a rewrite.

### 1. LINXEN plug-in pack (no change to PhotoCraft)

Publish a set of NeoSet looks as ready-made `.wasm` plug-ins, made with `neoset plugin`. People can use
NeoSet in PhotoCraft the day it is announced, and the plug-in system gets a substantial real-world user.

### 2. Small, general proposals for the plug-in ABI

Measured needs that would help every plug-in author, each proposed separately as an RFC:

- **A cost hint in the manifest** (for example `"cost": 2.0`, within a host-set ceiling), or a
  per-plug-in fuel preference, so richer filters can run on large documents. Today 75 band-safe stock
  nodes, mostly the richest looks and signatures, are over budget only because they chain many
  operations.
- **Colour parameters** (`"type": "color"`), which NeoSet macros and many other filters need.
- **Parameter groups and labels** (a `"group"` and a `"label"` per parameter), so a dialog with many
  settings can fold each building block's dials under its name.

### 3. NeoSet inside PhotoCraft

The NeoSet crates are ready to become PhotoCraft crates:

| PhotoCraft rule | NeoSet |
|---|---|
| Rust only, no `unsafe` | All crates forbid `unsafe` (the plug-in's four exports need `#[unsafe(no_mangle)]`, and only there). |
| No panics outside tests | `unwrap`/`expect`/`panic!`/`todo!` denied by workspace lints. |
| Every action is a command, panels dispatch commands, headless parity | Every NeoDAG change is a serialisable `neodag::Command` (`neoset.node.create`, `neoset.path.connect`, …); the studio's panels only emit them, and `neoset run` runs the same ones headless. They map one-to-one onto PhotoCraft engine commands. |
| Theme tokens, English-keyed translations, accessibility | Studio colours and sizes are tokens, with the values of PhotoCraft's own Medium Gray and Dark palettes, type and spacing; strings go through `tr("English")`; custom widgets report roles and names, and the UI tests find them that way. |
| Licences | Every dependency is MIT and/or Apache-2.0 and already in PhotoCraft's dependency tree (serde, serde_json, thiserror, rayon, image, wasmi, egui/eframe, rfd, egui_kittest). |
| Clean room, provenance | All operations, looks and the sample pictures are original: the sample scene and test chart are generated by code (`neofx::sample`). No trademarked names in nodes, tags or the vocabulary. |
| Tests assert relations | Bands match the whole render; reduced previews match full renders; undo restores the graph; exports pass the host's checks. |
| WebAssembly | `neodag` and `neofx` build for `wasm32-unknown-unknown` (the plug-in is the proof), so NeoSet works in PhotoCraft's web build too. |

The work upstream would be: register the `neoset.*` commands with the engine (a look applies as one
undoable step, and can be a smart filter natively, without the plug-in budget), port the studio's panels
(library, controls, inspector, steps, blocks, nodes) to PhotoCraft's UI facade, and add integration tests in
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
