# Architecture

NeoSet is a Rust workspace of small crates with one direction of dependency:

```
neodag ──► neofx ──► neoagent
   │          │          │
   └──────────┴──────────┴──► photocraft-neoset (WebAssembly plug-in, and its exporter)
                         │
                         ├──► neoset-studio (egui / eframe)
                         └──► neoset (command line)
```

| Crate | Depends on | Role |
|---|---|---|
| `neodag` | serde | The graph model. No pixels: nodes, paths, settings, commands, files, stacks. |
| `neofx` | neodag (rayon optional, image optional) | The kernels and the renderer. |
| `neoagent` | neodag, neofx | NeoAgent: Look Space, vocabulary, library measurement, composer. |
| `photocraft-neoset` | neodag, neofx (wasmi on native) | The PhotoCraft plug-in module and the exporter that makes and checks one for any node. |
| `neoset-studio` | all of the above, eframe 0.37 | The editor. |
| `neoset-cli` | all of the above | The command line. |
| `tools/photocraft-host-check` | PhotoCraft's own plug-in host crates, pinned | Runs exported plug-ins exactly as PhotoCraft does (outside the workspace so normal builds do not fetch PhotoCraft). |

## Rules the code keeps

These follow PhotoCraft's contribution rules, so the code can move upstream without being rewritten.

- **Rust only, no `unsafe`.** Every crate is `#![forbid(unsafe_code)]`, except the plug-in's ABI module,
  which needs `#[unsafe(no_mangle)]` on its four exports and nothing else.
- **No panics outside tests.** `unwrap`, `expect`, `panic!`, `todo!` and `unimplemented!` are denied by
  the workspace lints. Bad input becomes an error with a sentence a person can act on.
- **Every change is a command.** The studio's panels never touch the graph: they report what the person
  did, and the app runs a `neodag::Command`. The command line, scripts and NeoAgent use the same
  commands, so anything done by hand can be scripted and anything scripted can be undone.
- **Every action is registered.** The studio's menus, shortcuts and command palette read one table
  (`apps/neoset-studio/src/actions.rs`) with stable ids (`neoset.studio.*`).
- **Theme tokens and translations.** Colours and sizes come from `theme.rs`; every visible string goes
  through `tr("English text")`, the English-keyed convention PhotoCraft's catalogs use.
- **Accessible.** Custom-drawn widgets (library rows, graph nodes, stack blocks) report their role and
  name to the screen reader; the UI tests find widgets by those names.
- **Tests assert relations, not magic numbers.** “A band matches the whole render”, “undo restores the
  graph”, “a reduced preview shows the same sizes”, not a hash of today's output.
- **Clean room, no trademarks.** Every operation and look is described in generic terms; no film stock,
  camera, product or other trademarked names appear in nodes, tags or the vocabulary.

## The engine (`neofx`)

Pixels are straight-alpha RGBA `f32`, display-encoded, which is what PhotoCraft hands its plug-ins.
Colour work happens in linear light or OKLab/OKLCh as each operation needs.

Every kernel is a pure function `(input, settings, context) -> output` and is:

- **band-safe**: an output pixel depends only on input pixels within the operation's declared *reach*
  and on its absolute position, never on the buffer's size, so a band of a large image renders exactly
  as that part of the whole would. Operations that cannot be (a distortion around the frame's centre)
  are flagged `full_frame` and kept out of plug-ins;
- **deterministic**: grain, glitches and every other “random” pattern is a hash of absolute position and
  a seed, so a look is identical on every render;
- **scale-true**: lengths are in document pixels and go through the render context's scale, so the
  reduced live preview matches the full render;
- **total**: any finite settings give finite pixels.

The renderer caches every intermediate result under a key made of the node's *structure hash* (its
paths, values and everything below it), the values it was given, the input's identity and the
context. Changing one value in a stack re-renders only what depends on it.

Hot paths avoid generic library maths: sRGB transfer uses 4096-entry tables, `pow`, `exp2`, `log2` and
`cbrt` have fast versions accurate to about 1e-6, and the OKLab gamut mapping bisects chroma. This made
the PhotoCraft plug-in 2–4× cheaper inside the WebAssembly interpreter (see
[PhotoCraft integration](photocraft.md)) and changes no picture by more than 1/255.

## The studio (`apps/neoset-studio`)

```
            ┌───────────── frame ─────────────┐
 panels ──► │ View (read-only)  ─►  Intent[]  │ ──► app ──► Document.run(Command)
            └─────────────────────────────────┘        │        (snapshot undo, merge window)
                                                       ├──► Previewer   (thread, newest job wins)
                                                       ├──► Thumbnailer (thread, visible rows first)
                                                       ├──► AgentWorker (thread, measures the library)
                                                       └──► Task        (exports)
```

- `doc.rs`: the open NeoDAG and its history. Undo keeps whole snapshots (`Arc<Graph>`), so commands
  need no inverse; changes to the same setting within 0.9 s merge into one step. A separate *content
  revision* changes only when the picture can change, so moving a node in the graph re-renders nothing.
- `panels/`: library, inspector, graph, stack, preview, agent. Each draws from a `View` and returns
  `Intent`s; none of them owns the graph.
- `jobs.rs`: the background workers. The interface never waits; a worker keeps only the newest request,
  so dragging a slider renders the latest value, not a queue of old ones.
- `actions.rs`, `theme.rs`, `i18n.rs`: the registry, the tokens and the translations described above.
  `theme.rs` holds PhotoCraft's two Pro palettes (Medium Gray, the suite's default, and Dark) and
  applies them the way PhotoCraft's `ui-egui` theme does, with the same fonts (Inter, JetBrains Mono).
  The choice is kept in `neoset/studio.json` in the user's configuration folder (`prefs.rs`;
  `NEOSET_NO_PREFS=1` ignores it, as the tests do).
- `widgets.rs`: PhotoCraft's building blocks: the dock tab strip with its ≡ menu, pill buttons, the
  slider with its number field (double-click resets it), and their accessibility roles.
- Drag and drop uses egui's typed payloads: `DragNode` (a node from the library or the stack) and
  `DragPath` (a path's grip, to reorder). Each drop target takes only the payload type it is hovered by.
- `tests/studio.rs`: the studio driven through its widgets (with `egui_kittest`): selecting from the
  library, adding a path from the inspector's menu, undo, the command palette, shortcut precedence,
  dragging a library row onto the paths and reordering paths by their grips.

`neoset-studio --screenshot out.png [--select NODE] [--agent "prompt"] [--graph] [--compare] [--brightness dark]` renders
the window once everything has settled and quits; the pictures in this documentation are made that way.
