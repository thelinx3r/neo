# NeoDAG

NeoDAG is the network of configurations NeoSet is built on: a directed acyclic graph whose nodes are
image adjustments and whose edges, called **paths**, say how one node uses another and with which
values.

## Nodes and levels

There are two kinds of node.

- **Genesis nodes** (`g.*`) are the foundation: one image operation each, such as Exposure, Split Tone,
  Film Grain or Slice Shift, with its own typed settings. They come in ten families, listed in
  the [genesis reference](genesis.md). They are always present and cannot be changed or deleted.
- **Composite nodes** are built from other nodes through paths. Every node of the stock library and every
  node you make is a composite.

A node's **level** is 0 for a genesis node, and otherwise one more than the highest level among the
nodes it uses. The stock library names its levels:

| Level | Name | In the studio | What it holds |
|---|---|---|---|
| 0 | Genesis | Basics | single operations |
| 1 | Micro | Effects | one or a few operations with carefully chosen values (*Even Light*, *Soft Grain*) |
| 2 | Component | Blocks | several of them working together (*Neon City Night*, *Painter's Colours*) |
| 3 and up | Look | Presets | a complete aesthetic (*Detective Noir*, *Silk Embroidery*), looks combined and tuned (*Neon Noir*, *LINXEN Signature*), and those blended again (*LINXEN Odyssey*) |

What makes a stock node a preset is its family: the name of one of the **genres** the library's shelves
are named after (`neodag::stock::GENRES`), such as *Fine Art* or *Dark & Surreal*. A block can stand on
as many levels as it needs and is still a block.

The [stock NeoDAG](stock.md) lists all of them, with how many there are of each.

Levels are a consequence, not a rule: a node may use a node from any level below it, not only the
next one (LINXEN Signature, at level 5, uses the micro settings *Holo Foil* and *Slice Tear* directly), and there is no
top level.

The only structural rule is that the graph stays acyclic: a node can never use itself, directly or
through others. Every command that would close a cycle is refused.

## Paths

A path is one use of a node inside another. It carries:

| Field | Meaning |
|---|---|
| `source` | the node used |
| `values` | values for the source's settings (a genesis node's parameters, or a composite's macros); a setting left out takes its default |
| `opacity` | how strongly the result applies, 0–1 |
| `blend` | how the result is composited over what is below: one of 18 modes (Normal, Multiply, Screen, Overlay, Soft Light, Hard Light, Color Dodge, Color Burn, Darken, Lighten, Difference, Exclusion, Add, Subtract, Hue, Saturation, Color, Luminosity) |
| `mask` | optionally, where it applies: by brightness, colourfulness or distance from the centre, between two values with soft edges, optionally inverted |
| `enabled` | on or off |
| `label` | an optional note |

Because values live on the path, not on the node, one node serves many uses: *Soft Grain* is used by
dozens of nodes, each with its own amount and size. Changing a node changes every node that uses it,
which is how a library stays consistent; duplicate a node to change it for one use only.

## Combining paths

A composite node combines its paths in one of two **modes**:

- **Chain**: the first path works on the node's input, each following path on the result of the one
  before. This is a stack of adjustments.
- **Mix**: every path works on the node's input, and the results are composited over one another in
  order. This is how looks are blended.

In both modes each path's result is composited over the result so far with its blend mode, opacity
and mask (the mask is measured on what the path was applied to). A path with opacity 0 or switched off
costs nothing.

## Macros and links

A composite node can declare **macros**: its own settings (numbers, whole numbers, switches, choices or
colours), which is what a path into it sets. Inside the node, any number a path carries, opacity
included, can be a **link** to a macro instead of a fixed value:

```json
"neon": { "macro": "energy", "from": 0.3, "to": 0.9, "curve": "smooth" }
```

As the macro goes from its lowest to its highest value, the setting goes from `from` to `to` along the
curve (`linear`, `smooth`, `easeIn`, `easeOut`). With `direct` it takes the macro's value as it is. One macro can drive many settings in many paths, so a
whole look gets a few meaningful knobs (LINXEN Signature has *Energy*, *Holographic sheen* and *Torn signal*), and a
node above it sets those knobs on its own path: configurations all the way up.

## The look being worked on

A picture is edited with a **look**: a private copy of a preset, kept in the same graph as
`project.look` and the nodes under it. Every block in it is its own, so changing one changes nothing else,
in the look or in the library. The copy remembers where each part came from, which is how a block or the
whole look can be put back, and how a preset saved from it says what it was made from. Blocks put aside
while building are kept under `project.loose`.

The look's macros are its **controls**. Opening a preset adds suggested ones to those it has, exact at their
defaults; any setting of any block can be given one, however deep it is.

## Stacks

A **stack** is the block-stack view of how one node is built: the node as the top block, resting on the
blocks of the nodes it uses, in path order, down to the genesis bricks. Block widths count the genesis
bricks underneath, so every brick has the same width and every block sits centred on what it is made
of. A block used by other nodes too is marked as shared. `neoset stack NODE` prints one:

```
[L5] LINXEN Signature · chain
├─[L4] Cyber Neon · chain
│  ├─[L3] Neon Scene · mix
│  │  ├─[L2] Neon City Night · chain
│  │  │  ├─[L1] Even Light · chain
│  │  │  │  └─[L0] Auto Balance
│  │  │  ├─[L0] Contrast
│  │  │  ├─[L0] Monochrome  55%
│  │  │  ├─[L0] Colour Ramp  86%
│  │  │  └─[L0] Aura  75%  Soft Light
│  │  └─[L1] Neon Tubing · chain  85%  Screen
│  │     ├─[L0] Edges
│  │     ├─[L0] Monochrome
│  │     ├─[L0] Levels
│  │     ├─[L0] Aura  Multiply
│  │     └─[L0] Bloom
│  ├─[L0] Color Fringing
│  ├─[L0] Scanlines
│  └─[L1] Dark Corners · chain
│     └─[L0] Vignette
├─[L1] Holo Foil · chain  28%  Color
│  └─[L0] Holo Foil
└─[L1] Slice Tear · chain
   └─[L0] Slice Shift
```

## Commands

Every change to a NeoDAG is a command, serialised as JSON: `neoset.look.*`, `neoset.block.*` and
`neoset.control.*` change the look being worked on, `neoset.node.*`, `neoset.path.*` and
`neoset.macro.*` the library. The studio runs them for every edit, and `neoset run script.json` runs a
file of them. See the
[command reference](commands.md) for each one with an example.

## Files

A NeoDAG file (`.neodag.json`) holds the composite nodes; genesis nodes are never stored.

```json
{
  "format": "neodag",
  "version": 1,
  "meta": { "name": "My looks", "author": "…" },
  "nodes": [
    {
      "id": "user.warm-matte",
      "name": "Warm Matte",
      "kind": "composite",
      "mode": "chain",
      "family": "Film",
      "tags": ["warm", "matte"],
      "description": "Lifted blacks and a gentle warm cast.",
      "inputs": [
        { "source": "g.fade", "values": { "lift": 0.1 } },
        { "source": "g.white_balance", "values": { "temperature": { "macro": "warmth", "from": 0, "to": 0.4 } }, "opacity": 0.9 }
      ],
      "macros": [ { "key": "warmth", "name": "Warmth", "type": "number", "min": 0, "max": 1, "default": 0.5 } ]
    }
  ]
}
```

A file can use genesis nodes, stock nodes and the nodes it contains. Nodes may appear in any order. Reading a file checks
everything: the format and version, unknown
settings, values outside their domain (brought inside), links to missing macros, missing nodes and
cycles. A file is merged all or nothing. *Share this Look…* in the studio (or `neodag::io::bundle`) writes a
node with everything it is built from, the smallest file that reproduces it.

Ids are short, stable and readable: `g.` genesis, `m.` micro, `c.` component, `l.` look, `s.` signature,
`x.` opus, `user.` yours, `project.` the look being worked on.
