# Architecture

NeoSet is a Rust workspace of small crates with one direction of dependency:

```
neodag ──► neofx ──► neolab
   │          │         │
   └──────────┴──► photocraft-neoset (WebAssembly plug-in, and its exporter)
              │         │
              ├──► neoagent
              │         │
              ├─────────┴──► neoset-studio (egui / eframe)
              └──► neoset (command line)
```

| Crate | Depends on | Role |
|---|---|---|
| `neodag` | serde | The graph model. No pixels: nodes, paths, settings, commands, files, stacks, and the look being worked on with its controls. |
| `neofx` | neodag (rayon optional, image optional) | The kernels and the renderer. |
| `neolab` | neodag, neofx (rayon optional) | Finding a look by eye: variations, blends of two looks, and a look taken apart step by step. No interface. |
| `photocraft-neoset` | neodag, neofx (wasmi on native) | The PhotoCraft plug-in module and the exporter that makes and checks one for any node. |
| `neoagent` | neodag, neofx; to connect: anthropic, reqwest, tokio, keyring | The assistant: conversations with a language model the person connects, turned into looks, controls and changes ([NeoAgent](neoagent.md)). |
| `neoset-studio` | all of the above, eframe 0.37, egui_dock 0.22 | The editor. |
| `neoset-cli` | all of the above | The command line. |
| `tools/photocraft-host-check` | PhotoCraft's own plug-in host crates, pinned | Runs exported plug-ins exactly as PhotoCraft does (outside the workspace so normal builds do not fetch PhotoCraft). |

## Rules the code keeps

These follow PhotoCraft's contribution rules, so the code can move upstream without being rewritten.

- **Rust only, no `unsafe`.** Every crate is `#![forbid(unsafe_code)]`, except the plug-in's ABI module,
  which needs `#[unsafe(no_mangle)]` on its four exports and nothing else.
- **No panics outside tests.** `unwrap`, `expect`, `panic!`, `todo!` and `unimplemented!` are denied by
  the workspace lints. Bad input becomes an error with a sentence a person can act on.
- **Every change is a command.** The studio's panels never touch the graph: they report what the person
  did, and the app runs a `neodag::Command`. The command line and scripts use the same
  commands, so anything done by hand can be scripted and anything scripted can be undone.
- **Every action is registered.** The studio's menus, shortcuts and command palette read one table
  (`apps/neoset-studio/src/actions.rs`) with stable ids (`neoset.studio.*`).
- **Theme tokens and translations.** Colors and sizes come from `theme.rs`; every visible string goes
  through `tr("English text")`, the English-keyed convention PhotoCraft's catalogs use.
- **Accessible.** Custom-drawn widgets (library cards, steps, blocks, nodes, sliders) report their role and
  name to the screen reader; the UI tests find widgets by those names.
- **Tests assert relations, not magic numbers.** “A band matches the whole render”, “undo restores the
  graph”, “a reduced preview shows the same sizes”, not a hash of today's output.
- **Clean room, no trademarks.** Every operation and look is described in generic terms; no film stock,
  camera, product or other trademarked names appear in nodes, tags or the vocabulary.

## The engine (`neofx`)

Pixels are straight-alpha RGBA `f32`, display-encoded, which is what PhotoCraft hands its plug-ins.
Color work happens in linear light or OKLab/OKLCh as each operation needs.

Every kernel is a pure function `(input, settings, context) -> output` and is:

- **band-safe**: an output pixel depends only on input pixels within the operation's declared *reach*
  and on its absolute position, never on the buffer's size, so a band of a large image renders exactly
  as that part of the whole would. Operations that cannot be (a distortion around the frame's center)
  are flagged `full_frame` and kept out of plug-ins;
- **deterministic**: grain, glitches and every other “random” pattern is a hash of absolute position and
  a seed, so a look is identical on every render;
- **scale-true**: lengths are in document pixels and go through the render context's scale, so the
  reduced live preview matches the full render;
- **total**: any finite settings give finite pixels.

The renderer caches every intermediate result under a key made of the node's *structure hash* (its
paths, values and everything below it), the values it was given, the input's identity and the
context. Changing one value in a stack re-renders only what depends on it.

**Never do parallel work while holding a lock**, nor inside `OnceLock::get_or_init`. Pictures are rendered side by
side, and each spreads its rows over the same threads. A thread that waits for its part to be done takes up other
work meanwhile. If that needs the same lock, the thread waits for itself, and soon every other one for it. Compute
first, then store (`Matte::distance` is the example).

Hot paths avoid generic library maths: sRGB transfer uses 4096-entry tables, `pow`, `exp2`, `log2` and
`cbrt` have fast versions accurate to about 1e-6, and the OKLab gamut mapping bisects chroma. This made
the PhotoCraft plug-in 2–4× cheaper inside the WebAssembly interpreter (see
[PhotoCraft integration](photocraft.md)) and changes no picture by more than 1/255.

## Finding a look by eye (`neolab`)

Everything here works on whole looks (a project taken out of its library, `neodag::project::extract`) and on
renders of the person's own picture. Nothing is learned or downloaded.

- `sight.rs` describes a picture in a few numbers (tones, colors, texture, where things are), so two can be
  compared. One unit is what two presets of the library usually differ by. `likeness` says whether the photo can
  still be recognized, `palette` reads the color a look gives to each tone.
- `explore.rs` makes the grids. A `Survey` tries every preset on the photo once; the first grid is nine that suit
  it and differ from each other. A grid around a look plans several times as many changes as it needs (settings
  that were measured to matter, colors, blocks added, taken out or replaced, crossings with a preset), renders
  them small, and keeps the clear ones that are as far from the look as asked and far from one another. A
  `Trail` holds the grids so far and leans towards the kinds of change that were picked before. Whoever waits
  can follow the work through a `Watch`: how far it is, and the pictures being tried.
- `blend.rs` mixes two looks without fading one picture over another: the two are worked in sequence, and what a
  look does to form travels apart from what it does to color. The four ends of the pad are exact. A blend is an
  ordinary look with the controls *Style* and *Colors*, so it can be moved at any time.
- `playback.rs` takes a look apart. Each step is the look cut off after one block, so steps share what came
  before in the renderer's cache. `words.rs` says what each does, `Impact` how much it changed.

## The studio (`apps/neoset-studio`)

```
           ┌───────────── frame ─────────────┐
 views ──► │ View (read-only)  ─►  Intent[]  │ ──► app ──► Document.run(Command) ──► a version on the timeline
           └─────────────────────────────────┘        │
                                                      ├──► Previewer   (thread, newest job wins)
                                                      ├──► Thumbnailer (thread, what is in view first)
                                                      ├──► Meter       (thread, how much each block changes)
                                                      ├──► Bench       (one per view that needs its own work)
                                                      └──► Task        (exports)
```

**The look is a private copy.** Opening a preset copies it, with every block that is not a genesis operation,
into nodes of its own in the graph (`project.look` and below, `neodag::project`). So a change to a look
never reaches the library, and one use of a block never changes another. A block is addressed by its *path*:
the edge ids that lead to it from the look. The views share one selection, which is such a path, so a click
selects exactly one block everywhere.

**Controls** (`neodag::controls`) are the look's macros. A preset that is opened gets its own macros and a
set of suggested ones: the strength of its blocks, their most telling settings, their colors. They are
exact at their defaults, so opening a preset gives the preset. A control deep inside is handed down through
the groups on the way (`via_*` macros). Changing a setting that follows a control changes only that
setting: its link is given a new range, and nothing else moves.

- `doc.rs`, `history.rs`: the library, the look and its timeline. Every step of the look is a version that
  shares its unchanged nodes with the others; versions form a tree, so going back and doing something else
  loses nothing. Changes to the same setting in quick succession are one step. Library changes have an undo
  list of their own, and undo takes the two in the order they happened.
- `workspace.rs`: the views, the six workspaces and moving views about (`egui_dock`). Layouts are kept
  per workspace; a layout that cannot be read is replaced by the original one.
- `panels/`: one file per view. Each draws from a `View` and returns `Intent`s; none of them owns the graph.
  `block_tools` draws the eye, the light and the strength bar wherever a block appears.
  `face.rs` decides how a thing is shown everywhere: things made of several effects by their picture, single
  effects and basics by their sign, and pictures too small to tell apart by their sign too. `map/` holds the
  Map's ways of showing the library: groups, the parts of one thing, all at once, and pictures.
- `glyphs/`: the signs, drawn by our own code from lines and shapes (`cargo run -p neoset-studio --example signs`
  makes a sheet of them). Every basic has its own; its colors are the effect's own colors.
- `shelves.rs`: the library's four kinds (presets, blocks, effects, basics: levels 3 and up, 2, 1 and 0),
  their shelves, and the presets of the start screen.
- `jobs.rs`, `app/render.rs`: the workers and what they are asked for. The interface never waits; a worker
  keeps only the newest request, so dragging a slider renders the latest value, not a queue of old ones.
  Things pointed at are rendered after a short rest and kept, so looking again is immediate.
- `agent/`, `app/agent.rs`: NeoAgent's view, the choices shown large on the picture, the window at a block, and
  how its changes go into the look and out of it again.
- `bench.rs`: background work of a single view, such as the grids of Explore, the pad of Blend and the film of
  Watch. Results come one by one, and a newer request stops the one before. Everything but the large picture
  renders on processors of its own (`background`), so the picture under a slider never waits in line. A request
  says how far it is, whether it crashed and whether it has gone silent, and each view shows that and offers to
  try again. An empty tile without a word is a bug.
- `samples.rs`: the pictures that come with the studio.
- `actions.rs`, `theme.rs`, `icons.rs`, `i18n.rs`: the registry, the tokens, the icons (drawn as shapes) and
  the translations described above. `theme.rs` holds PhotoCraft's two Pro palettes (Dark, and Medium Gray)
  with the same fonts (Inter, JetBrains Mono).
- `prefs.rs`: the settings (`neoset/studio.json` in the configuration folder), the person's own presets
  and the last look (`neoset/library.neodag.json` and `neoset/last-session.neoset` in the data folder), all
  saved by themselves. Files are written whole or not at all, and a library that cannot be read is set
  aside, never written over. `NEOSET_NO_PREFS=1` reads and writes none of them.
- Drag and drop uses egui's typed payloads: `Dragged::Item` (from the library) and `Dragged::Block` (from
  any view of the look). `drop_into` turns either into a command, wherever it lands.
- `tests/studio.rs`: the studio driven through its widgets (with `egui_kittest`), as a person would:
  opening, selecting, the eye and the light, controls, dragging, wiring, the timeline, workspaces, saving
  and opening again. `tests/find.rs` does the same for Explore, Blend and Watch.

A `.neoset` project is the look with its timeline and the picture's place, as JSON; a `.neodag.json` file
holds presets.

`neoset-studio --screenshot out.png [--picture FILE] [--open PRESET] [--blend PRESET] [--select BLOCK] [--workspace build]
[--show timeline] [--compare] [--start-screen] [--brightness medium] [--size 1600x1000]` renders the window
once everything has settled and quits; the pictures in this documentation are made that way.
