# LINXEN NeoSet

**LINXENCraft plug-in set · #1** — looks made of parts you can open, for [PhotoCraft](https://github.com/storytold/photocraft), the ArtCraft photo editor.

![NeoSet Studio: a library of presets, each shown on the photo that is open, the photo of a hornbill cut out in front of a big striped sun, and the sliders of the look beside it](docs/images/studio.jpg)

NeoSet builds looks the way a graphic artist thinks about them: small, precise adjustments combined into
components, components into looks, looks into signature styles. That hierarchy is **NeoDAG**, a directed
acyclic graph of configurations that starts at single *genesis* operations and goes up as far as you like.
Every node is made of nodes below it, through *paths* that carry their own values, so one node can be
used by many others, at different strengths, blend modes and masks, and any two looks can be blended into
a new one. A hundred presets come in ten genres: film and memory, cinematic, dreamy, fine art, poster and
print, cut-out and collage, retro digital, dark and surreal, clean editorial, and the signature pieces. They
paint, draw, embroider, print, tear, cut out and light a picture rather than tint it, and each one is a stack
you can open and change.

**NeoSet Studio** is where you use it. Click a preset and it is on your picture; move its sliders and you
have made it yours; open it up and every part of it, down to the last value, can be seen, switched off,
moved, swapped and changed on its own. Everything runs on your own computer.

**NeoAgent**, if you want it, is an assistant that thinks with an AI service of your choice, through your own
key. Say “make it feel like late summer” and you get controls made for those words; ask for three directions
and three finished looks for your photo stand side by side. It builds with the same blocks as you do, so
everything it makes can be opened, changed and taken back. [How it works, and what is sent where](docs/neoagent.md).

Every node, including the ones you make, can be exported as a **PhotoCraft filter plug-in** (one `.wasm`
file for macOS, Windows, Linux and the web build) that is tested in PhotoCraft's own plug-in host before
it is written. Its PhotoCraft dialog holds the look's own settings and the dials of every building
block inside it, three levels deep; a whole **plug-in pack** installs in one step.

## What is in the box

| | |
|---|---|
| **NeoDAG** (`crates/neodag`) | The graph: nodes, paths, macros and macro links, blend modes, masks, 40 commands (every change is one), looks as private copies with ready-made controls, validation, the file format, stacks. |
| **Effects engine** (`crates/neofx`) | [Genesis operations](docs/genesis.md) in 10 families (light, color, stylize, cut-out, print, optics, distort, glitch, film, generate), 18 blend modes, masks by brightness, colorfulness, distance or subject. Every kernel is deterministic, band-safe and scale-true: the live preview, a full render and PhotoCraft's banded processing agree. |
| **Stock NeoDAG** (`crates/neodag/stock`) | The presets, in genres, and the blocks and effects they are built from, all of them open to change. [Full list](docs/stock.md). |
| **PhotoCraft plug-in** (`plugins/photocraft-neoset`) | Any band-safe node as a PhotoCraft filter (plug-in ABI v1): its macros, an *Effect Size* control and the dials of its building blocks in the filter's dialog; packs of every look for one-step install. [Integration](docs/photocraft.md). |
| **NeoAgent** (`crates/neoagent`) | The assistant: wishes in, looks, controls and changes out, with Claude, Gemini or another service through your own key. [How it works](docs/neoagent.md). |
| **NeoSet Studio** (`apps/neoset-studio`) | The editor: presets shown on your own picture, ready-made controls, steps, blocks and nodes side by side, a map of the whole library, a timeline of every version, in a window you arrange yourself. |
| **`neoset`** (`apps/neoset-cli`) | The same without a window: render, inspect, run command scripts, export plug-ins, generate the reference docs. |

![Sixteen pictures: a photo of a hornbill, and the same photo through fifteen presets: Neon Noir, Watercolor Journal, Gallery Screen Print, Golden Seams, Silk Embroidery in its hoop, Swirling Night, Window Light, Torn Collage, Phoenix, Cosmic Veil, Halftone Pop, By Firelight, Darkroom Print, Pixel Quest and Liquid Metal](docs/images/looks.jpg)

![Three photos, each with four presets: a cheetah as Galaxy Watercolor, Electric Duotone, Aura Portrait and Phoenix; flamingos as Watercolor Journal, Sunken Lagoon, Postage Stamp and Snapshot Wall; a peacock as Oil Masterpiece, Stained Glass, Mirror World and Expired Roll](docs/images/genres.jpg)

<sub>Every picture is one preset at its default settings, rendered by `neoset render`. The photos come with the studio: Smithsonian's National Zoo and Conservation Biology Institute, released under CC0.</sub>

## Install on Linux

Fedora, RHEL, AlmaLinux and Rocky Linux, on x86_64 or ARM:

```sh
sudo curl -fsSL -o /etc/yum.repos.d/neoset.repo https://thelinx3r.github.io/neo/neoset.repo
sudo dnf install neoset-studio      # or neoset-studio-ai
```

openSUSE Tumbleweed and Leap:

```sh
sudo rpm --import https://thelinx3r.github.io/neo/RPM-GPG-KEY-neoset
sudo zypper addrepo --refresh https://thelinx3r.github.io/neo/neoset.repo
sudo zypper install neoset-studio   # or neoset-studio-ai
```

There are two versions. `neoset-studio` downloads an AI model for finding the subject only if you ask
for one in the app. `neoset-studio-ai` has every AI model built in (about 42 MB more), so nothing is
downloaded from inside the app; its models come in packages of their own, so updating NeoSet does not
download them again unless they change. NeoSet Studio then appears with your other applications, and
the `neoset` command comes with it (install `neoset` alone for the command line only). Updates arrive
with your system updates. Every package is signed; the key's fingerprint is
`57FC FA8A 4A1A E568 8FF2 3587 AD49 2904 1FF6 9592`. The packages and source packages are also on each
[release](https://github.com/thelinx3r/neo/releases), and [packaging/rpm](packaging/rpm/README.md)
explains how they are built.

## Quick start

You need [Rust](https://rustup.rs) 1.95 or newer.

```sh
# The studio
cargo run --release -p neoset-studio

# A look on your own picture (16-bit PNG out)
cargo run --release -p neoset-cli -- render l.cyber_neon --in photo.jpg -o photo-neon.png

# A PhotoCraft plug-in of any node, or a pack of every look
cargo run --release -p neoset-cli -- plugin s.linxen_signature -o linxen-signature.wasm
cargo run --release -p neoset-cli -- pack ~/NeoSet-Pack
```

In PhotoCraft, choose **Filter › Plug-ins › Install Plug-in…** and pick the `.wasm` file; the look then
appears under **Filter › Plug-ins** with its own dialog and live preview, and works as a smart filter.
`plugins/photocraft-neoset/dist/neoset.wasm` is a ready-made one (the LINXEN Signature look). For a
pack, point **Edit › Preferences › Plug-ins › Use Additional Plug-ins Folder** at its folder.

On Linux the studio needs the usual desktop libraries (X11 or Wayland, `libxkbcommon`, OpenGL).

## Working in the studio

![The start screen: “What will your picture become?”, with ten looks shown on a photo of a hornbill and four photos to choose from](docs/images/studio-start.jpg)

**Start** with one of the photos that come with it or drop your own on the window, and pick a look. Or start
from scratch and build one. The first time, a short tour shows you around the window; *Help > Show Me
Around* brings it back.

**Your look is yours.** Opening a preset makes a copy of it for your picture. Nothing you do changes the
preset, and *Save as Preset…* keeps your version in the library under *Yours*, with the preset it came
from written under it.

The window is made of views. Drag a tab to move its view, **+** to bring another one there, and *Reset This
Workspace* when you want the original order back. Six workspaces come ready:

| Workspace | For | Views |
|---|---|---|
| **Simple** | picking a look and adjusting it | Library, Picture, Controls, Inspector, Steps, Timeline |
| **Explore** | finding a look by picking pictures | Explore, Picture, Controls, Inspector, Timeline |
| **Blend** | mixing two looks | Library, Picture, Blend, Controls, Inspector, Timeline |
| **Build** | taking a look apart, or making one | the same as Simple with Nodes and Blocks |
| **Watch** | seeing how a look comes together | Watch, Picture, Inspector, Controls, Steps, Timeline |
| **Overview** | seeing everything there is, and what it is made of | Map, Picture, Inspector, Controls |

Three of them need no knowledge of effects at all:

- **Explore** shows nine versions of your picture. Click the best one, and eight more grow around it: other
  settings, colors or effects, or a mix with another preset, each with a few words about what is different.
  One slider says how far they may go. The strip below leads back to every grid before.
- **Blend** mixes two looks on a pad. The pad is your own picture, and every point of it is mixed the way the
  look will be when you drag the dot there: from the first look at the left to the second at the right, with
  their colors swapped towards the top and the bottom. It starts at the best mix it finds.
- **Watch** plays the look like a film. Block by block sweeps over the picture, with a plain sentence about
  what it does and how much it changes. Stop anywhere, and that block is selected, ready to be changed.

![The Explore workspace: nine variations of a photo of a hornbill in a grid, with the current look, violet neon light through a blind, in the middle](docs/images/studio-explore.jpg)

![The Blend workspace: a diamond-shaped pad painted with a photo that changes from one look to the other, and the mix on the large picture](docs/images/studio-blend.jpg)

![The Watch workspace: a look half built: “Striped Sun: a violet sky and a big striped sun behind the subject” stands on the picture, and every step is in a strip below](docs/images/studio-watch.jpg)

**The subject** of the picture, a person, an animal or a thing, is found by itself as soon as a look needs it,
and a brush puts the outline right where it is off. The cut-out presets lift the subject out: a sticker, torn
paper, a neon tube bent around it, another world behind it. Drag it on the picture to move it, a corner to size
it, the knob to turn it. Any block can work on the subject or on the background alone. A sharper finder, which
also sees hair, fur and thin parts, is a free download of 42 MB; like the built-in one, it works on your own
computer. Finding the subject by itself can be turned off.

![Four photos, each with four cut-out presets: a hornbill as a sticker, in front of a striped sun, in bands of warm paper and inside a neon outline; a cheetah made of stars, torn from newsprint, repeated in color and drawn around by hand; flamingos as a two-ink flyer, stepping out of a frame, as a comic splash page and in front of a painted world; a peacock in a studio, with a golden halo, in color in a gray world and caught seven times by a flash](docs/images/cutouts.jpg)

![The subject on the picture inside a frame with a grip at each corner and a knob above it, and the settings of the block that places it beside the picture](docs/images/studio-subject.jpg)

The other views:

- **Library**: presets, blocks, effects and basics. Point at one to try it on your picture, click a preset
  to open it, click anything else to add it to your look, or drag it exactly where you want it.
- **Controls**: the sliders that matter most for the look, by name. Every preset comes with a set. Any
  setting of any block becomes a control with a click on its diamond ◇, and a control can move several
  settings, each as far as you like.
- **Steps**, **Blocks** and **Nodes**: the same look as a list, as nested blocks and as a diagram with
  wires. Drag to change the order, to group and to connect. What you select in one is selected in all.
- **Inspector**: the one block you selected and nothing else: how strong it is, how it blends, where it
  applies, and every setting it has.
- **Map**: everything there is, in about forty named groups: presets, the blocks they are made of, the effects
  in those, and the basics behind it all. Click a group to open it. Point at a preset to see which groups its
  parts come from, and click it to see all of them in order, down to the basics, and where it is used itself.
  Search it, filter it by kind, family or use, and sort it; or see all of it at once, as tiles you can arrange
  yourself or as a wall of pictures.
- **Timeline**: every version of your look, with its picture. Click one to go back to it; going another
  way from there keeps the way you left. Name or star the ones you like.

Blocks explain themselves:

- a preset, and a block made of several effects, is a **small preview** of your own picture; a single effect is
  a **colored tile with its own icon**, one color for each kind: gold for light, pink for color, violet for
  stylize. It is the same everywhere, so you know a block again wherever you meet it;
- the **eye** shows the picture without the block for as long as you point at it; click it to switch the block off or on;
- the **light** shows which parts of the picture the block changes;
- the **bar** says how much the look depends on it.

**NeoAgent** (Ctrl+J) works in its own view and at every block: the star beside a block offers *Softer*, *Bolder*
and *Three Alternatives* for that block alone. It needs a key for Claude, Gemini or another service, and asks
before it is shown a photo. Everything else in the studio works without it.

Double-click a slider to put it back, or click the dot beside a changed value. **Ctrl+K** finds any action or
preset by name, **Ctrl+Z** takes back anything, and *Save Project* keeps the picture's look with its whole
timeline.

![The Build workspace: the look as a diagram joined by wires, small previews for its blocks and colored tiles with icons for single effects, with the selected block's settings beside it](docs/images/studio-build.jpg)

![The Overview workspace: the whole library as four columns of colored, named groups; one is open, the pointer is on a preset in it, and wires lead to the groups its parts come from](docs/images/studio-map.jpg)

![The Map after a click on a preset: its picture, its parts in order, each with what it is made of, down to the basics](docs/images/studio-parts.jpg)

<sub>Photo in the studio's pictures: “Von der Decken's Hornbill”, Smithsonian's National Zoo and Conservation Biology Institute, released under CC0.</sub>

## Documentation

- [Architecture](docs/architecture.md): the crates, the rules every kernel follows, how the studio is built.
- [NeoDAG](docs/neodag.md): nodes, levels, paths, macros, blending, masks, stacks and the file format.
- [NeoAgent](docs/neoagent.md): connecting it, what to do with it, what it sees and where that goes, how it is made.
- [PhotoCraft integration](docs/photocraft.md): the plug-in, what was measured in PhotoCraft's host, and the contribution plan.
- Reference, generated from the code: [genesis operations](docs/genesis.md), [stock NeoDAG](docs/stock.md), [commands](docs/commands.md).

## Developing

```sh
cargo test --workspace            # engine, graph, plug-in, CLI and studio (UI tests run headless)
cargo clippy --workspace --all-targets
cargo fmt --all
scripts/build-plugin.sh --check   # rebuild the plug-in template and run it in PhotoCraft's host
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the rules the code follows.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, like PhotoCraft.
NeoSet, NeoDAG and LINXEN are names of the LINXEN project. The fonts and sample photos come
from others under their own licenses: see [ATTRIBUTION.md](ATTRIBUTION.md). PhotoCraft and ArtCraft are
the names of their own authors' projects; NeoSet is an independent project, not affiliated with or
endorsed by them.
