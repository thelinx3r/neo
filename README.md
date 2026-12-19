# LINXEN NeoSet

**LINXENCraft plug-in set · #1** — agentic looks for [PhotoCraft](https://github.com/storytold/photocraft), the ArtCraft photo editor.

![NeoSet Studio: the stock library, a live before/after preview of the LINXEN Signature look turning a photo of a cat into glowing neon contours with a holographic sheen, its lego-style stack, and every value of every path in the inspector](docs/images/studio.jpg)

NeoSet builds looks the way a graphic artist thinks about them: small, precise adjustments combined into
components, components into looks, looks into signature styles. That hierarchy is **NeoDAG**, a directed
acyclic graph of configurations that starts at 90 *genesis* operations and goes up as far as you like.
Every node is made of nodes below it, through *paths* that carry their own values, so one node can be
used by many others, at different strengths, blend modes and masks, and any two looks can be blended into
a new one. The stock library goes well past colour grades: neon contours, holographic chrome, pencil and
charcoal drawings, oil paint, halftone and two-ink prints, photocopies, stained glass, tiny planets,
vortices, light leaks and every kind of signal damage, each one a stack you can open and change.

**NeoAgent** turns a description (“warm faded film with heavy grain”) or a reference picture into a new
stack of your own nodes, ready to edit like any other. It runs entirely on your computer: a classifier and
composer over an interpretable *Look Space*, with no language model, no downloaded weights, no account and
no cloud.

Every node, including the ones you make, can be exported as a **PhotoCraft filter plug-in** (one `.wasm`
file for macOS, Windows, Linux and the web build) that is tested in PhotoCraft's own plug-in host before
it is written.

## What is in the box

| | |
|---|---|
| **NeoDAG** (`crates/neodag`) | The graph: nodes, paths, macros and macro links, blend modes, masks, 15 commands (every change is one), validation, the file format, stacks. |
| **Effects engine** (`crates/neofx`) | 90 genesis operations in 9 families (light, colour, stylize, print, optics, distort, glitch, film, generate), 18 blend modes, masks by brightness, colourfulness or distance. Every kernel is deterministic, band-safe and scale-true: the live preview, a full render and PhotoCraft's banded processing agree. |
| **Stock NeoDAG** (`crates/neodag/stock`) | 288 nodes on five levels: 158 micro settings, 66 components, 45 looks, 17 signatures, and LINXEN Odyssey and LINXEN Atlas on top. [Full list](docs/stock.md). |
| **NeoAgent** (`crates/neoagent`) | Prompt or reference picture → proposals (balanced, fine-grained, alternative; matched, closest look, from your library), each explained block by block. [Design and research](docs/neoagent.md). |
| **PhotoCraft plug-in** (`plugins/photocraft-neoset`) | Any band-safe node as a PhotoCraft filter (plug-in ABI v1), with its macros as the filter's dialog and an *Effect size* control. [Integration](docs/photocraft.md). |
| **NeoSet Studio** (`apps/neoset-studio`) | The editor: library with live thumbnails, inspector, graph view, lego stack view, live before/after preview, NeoAgent panel, undo, command palette. |
| **`neoset`** (`apps/neoset-cli`) | The same without a window: render, inspect, ask NeoAgent, run command scripts, export plug-ins, generate the reference docs. |

![Sixteen pictures: a photo of a cat, and the same photo through fifteen stock looks, among them LINXEN Signature, Cyber Neon, Holo Chrome, a pencil notebook page, Detective Noir, a photocopied flyer, Oil on Canvas, a tiny planet, a hologram sticker, Vapor Dream, a pop-art print, Film Burn, a pointillist garden, a charcoal study and liquid mercury](docs/images/looks.jpg)

<sub>Every picture above is one stock node at its default settings, rendered by `neoset render`. Photo: “Chelsea” by Stefan van der Walt, from the scikit-image sample data, released under CC0.</sub>

## Install on Linux

Fedora, RHEL, AlmaLinux and Rocky Linux, on x86_64 or ARM:

```sh
sudo curl -fsSL -o /etc/yum.repos.d/neoset.repo https://thelinx3r.github.io/neo/rpm/neoset.repo
sudo dnf install neoset-studio
```

openSUSE Tumbleweed and Leap:

```sh
sudo rpm --import https://thelinx3r.github.io/neo/rpm/RPM-GPG-KEY-neoset
sudo zypper addrepo --refresh https://thelinx3r.github.io/neo/rpm/neoset.repo
sudo zypper install neoset-studio
```

NeoSet Studio then appears with your other applications, and the `neoset` command comes with it
(install `neoset` alone for the command line only). Updates arrive with your system updates. Every
package is signed; the key's fingerprint is `57FC FA8A 4A1A E568 8FF2 3587 AD49 2904 1FF6 9592`.
The packages and source packages are also attached to each [release](https://github.com/thelinx3r/neo/releases),
and [packaging/rpm](packaging/rpm/README.md) explains how they are built.

## Quick start

You need [Rust](https://rustup.rs) 1.95 or newer.

```sh
# The studio
cargo run --release -p neoset-studio

# A look on your own picture (16-bit PNG out)
cargo run --release -p neoset-cli -- render l.cyber_neon --in photo.jpg -o photo-neon.png

# Ask NeoAgent, then add its first proposal to a copy of the NeoDAG
cargo run --release -p neoset-cli -- agent moody teal and orange cinema
cargo run --release -p neoset-cli -- agent moody teal and orange cinema --add 1 --out my.neodag.json

# A PhotoCraft plug-in of any node
cargo run --release -p neoset-cli -- plugin s.linxen_signature -o linxen-signature.wasm
```

In PhotoCraft, choose **Filter › Plug-ins › Install Plug-in…** and pick the `.wasm` file; the look then
appears under **Filter › Plug-ins** with its own dialog and live preview, and works as a smart filter.
`plugins/photocraft-neoset/dist/neoset.wasm` is a ready-made one (the LINXEN Signature look).

On Linux the studio needs the usual desktop libraries (X11 or Wayland, `libxkbcommon`, OpenGL).

## Working in the studio

![NeoAgent's proposal for “pencil sketch on rough paper with a torn edge”: a pencil study, a torn edge and rough paper, previewed on the photo with its stack](docs/images/studio-agent.jpg)

- **Library** (left): every node by level, searchable by name, tag, family or description, with
  thumbnails rendered on your picture. Click to select, Ctrl-click to mark nodes for blending,
  double-click to pin the preview, right-click for *Use in…*, duplicate and delete.
- **Inspector** (right): the node's name, family, tags and description; its **macros** (the node's own
  knobs); and its **paths**, in order, each with opacity, blend mode, mask, on/off and every setting of
  the node it uses. Any number setting can follow a macro (⇄), with a range and a response curve.
- **Preview** (centre): renders in the background as you drag; *Before / After* splits it; *Draft*,
  *Fine* or *Full size*; your own picture, the sample scene or a test chart.
- **Stack** (below): the selected node as lego blocks, genesis bricks on the ground and each block
  resting on what it is built from. A path that skips levels shows as a pillar. Click a block to edit
  that use of it, double-click to open it.
- **Graph** (below): the node with everything it is built from and what uses it, or the whole NeoDAG.
  Drag nodes to arrange them; drag a node's ● onto another node to use it there.
- **NeoAgent** (left tab): describe a look or choose a reference picture, preview any proposal (with its
  stack) on your picture, and add the one you like. It becomes an ordinary node, linked to the nodes it
  uses, with one *Intensity* macro.
- **Ctrl+K** finds any action or node. Every change can be undone; a slider drag is one step.

![The graph around Cyber Neon: the genesis operations it is built from on the left, the signatures that use it on the right](docs/images/studio-graph.jpg)

## Documentation

- [Architecture](docs/architecture.md): the crates, the rules every kernel follows, how the studio is built.
- [NeoDAG](docs/neodag.md): nodes, levels, paths, macros, blending, masks, stacks and the file format.
- [NeoAgent](docs/neoagent.md): the options considered (cloud APIs, CLIP-family models, LLMs) and why NeoAgent is a local classifier.
- [PhotoCraft integration](docs/photocraft.md): the plug-in, what was measured in PhotoCraft's host, and the contribution plan.
- Reference, generated from the code: [genesis operations](docs/genesis.md), [stock NeoDAG](docs/stock.md), [commands](docs/commands.md).

## Developing

```sh
cargo test --workspace            # engine, graph, agent, plug-in, CLI and studio (UI tests run headless)
cargo clippy --workspace --all-targets
cargo fmt --all
scripts/build-plugin.sh --check   # rebuild the plug-in template and run it in PhotoCraft's host
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the rules the code follows.

## Licence

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, like PhotoCraft.
NeoSet, NeoDAG, NeoAgent and LINXEN are names of the LINXEN project.
PhotoCraft and ArtCraft are the names of their own authors' projects; NeoSet is an independent project,
not affiliated with or endorsed by them.
