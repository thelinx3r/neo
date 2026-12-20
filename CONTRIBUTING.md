# Contributing to NeoSet

NeoSet is written to the same rules as PhotoCraft, so that any part of it can be offered upstream
without being rewritten. This page lists those rules and the commands that check them.

## Before you push

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/build-plugin.sh --check     # only when the plug-in, the renderer or a kernel changed
```

CI runs the same commands on every push and pull request (`.github/workflows/ci.yml`). The studio's UI
tests run headless; they need no display.

## Code rules

1. **Rust only.** No JavaScript, TypeScript or web views. The studio is egui; the plug-in is plain
   WebAssembly with no imports.
2. **No `unsafe`.** Every crate inherits `unsafe_code = "forbid"` from the workspace. The one exception
   is the plug-in's `src/abi.rs`: Rust counts an unmangled WebAssembly export as unsafe, so that module
   alone allows the four `#[unsafe(no_mangle)]` exports, with no unsafe blocks or raw pointers.
3. **No panics outside tests.** `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` and `dbg!` are
   denied by the workspace lints. Return a `Result` with a message a person can act on.
4. **Every change to a NeoDAG is a `Command`.** The studio, the CLI (`neoset run`) and the agent all edit
   graphs through `neodag::Command`, so anything a panel can do can be scripted and undone. A new kind of
   edit means a new command, with a test, before any UI for it.
5. **Every studio action is registered.** Menu items, shortcuts and the command palette come from
   `apps/neoset-studio/src/actions.rs`; panels emit intents, they do not change the document themselves.
6. **Colours and sizes come from the theme.** Use `theme::tokens()`, not literal colours in panels, and
   the shared widgets in `widgets.rs` (tab strips, pills, sliders) so the studio stays in PhotoCraft's style.
7. **Text a person reads goes through `i18n::tr`,** keyed by its English wording.
8. **Accessible widgets.** Custom rows and bricks report a role and a label (`WidgetInfo`), so screen
   readers and the UI tests can find them by name.
9. **Kernels are pure.** A genesis operation takes an image and its settings and returns an image. Same
   input, same output, on every platform, in native and WebAssembly builds. Randomness is seeded from
   the settings.
10. **Tests assert relations, not magic numbers.** "Warmer moves red up and blue down", "a blend at 0 %
    leaves the picture unchanged", not "pixel 12 is 0.4371".
11. **Clean room.** Effects are written from first principles and public maths. Do not read or copy the
    code, presets or assets of other products, and do not read GPL code for this project.
12. **No trademarks in features.** Node names describe the look ("Expired Film", "Neon Grade"), never a
    product, film stock, brand or franchise.
13. **Dependencies** must have a licence on the ArtCraft contribution standards' list
    (`standards/licences.md` in storytold/craft-contrib), and should already be in PhotoCraft's
    `Cargo.lock` when possible. Every dependency NeoSet uses today is.

## Changing the stock NeoDAG

The stock library lives in `crates/neodag/stock/*.neodag.json` and is the source of truth.

- Ids follow the level: `g.` genesis, `m.` micro, `c.` component, `l.` look, `s.` signature, `x.` opus.
- Every node has a description, a family and tags that the agent and search can use.
- Run `cargo run -p neoset-cli -- check` to validate the files, then
  `cargo run -p neoset-cli -- docs stock > docs/stock.md` to refresh the reference.
- A new look should come with a reason to exist: something the library could not already express.

## Changing the agent

NeoAgent is deterministic and has no downloaded weights. When you change the vocabulary, the Look Space
or the composer, run the examples and compare before and after:

```sh
cargo run --release -p neoagent --example agent -- "warm faded film with heavy grain"
cargo run --release -p neoset-cli -- agent "cyberpunk night city"
```

## Commits

Write commit messages that say what changed for the person using NeoSet, in the present tense.
Keep generated files (`docs/genesis.md`, `docs/stock.md`, `docs/commands.md`,
`plugins/photocraft-neoset/dist/neoset.wasm`) in the same commit as the change that produced them.
