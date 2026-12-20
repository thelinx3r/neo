# NeoDAG

NeoDAG is the network of configurations NeoSet is built on: a directed acyclic graph whose nodes are
image adjustments and whose edges, called **paths**, say how one node uses another and with which
values.

## Nodes and levels

There are two kinds of node.

- **Genesis nodes** (`g.*`) are the foundation: one image operation each, such as Exposure, Split Tone,
  Film Grain or Slice Shift, with its own typed settings. There are 90, in nine families, listed in
  the [genesis reference](genesis.md). They are always present and cannot be changed or deleted.
- **Composite nodes** are built from other nodes through paths. Every node of the stock library, every
  node you make and every node NeoAgent proposes is a composite.

A node's **level** is 0 for a genesis node, and otherwise one more than the highest level among the
nodes it uses. The stock library names its levels:

| Level | Name | What it holds | Stock |
|---|---|---|---|
| 0 | Genesis | single operations | 90 |
| 1 | Micro | one operation with carefully chosen values (*Matte Fade*, *Fine Grain*) | 158 |
| 2 | Component | a few micro settings working together (*Teal & Orange*, *Neon Tubes*) | 66 |
| 3 | Look | a complete aesthetic (*Cyber Neon*, *Detective Noir*) | 45 |
| 4 | Signature | looks combined and tuned (*LINXEN Signature*, *Neon Noir*) | 17 |
| 5 | Opus | signatures blended (*LINXEN Odyssey*, *LINXEN Atlas*) | 2 |

Levels are a consequence, not a rule: a node may use a node from any level below it, not only the
next one (LINXEN Signature, at level 4, uses the micro settings *Holo Foil* and *Slice Tear* directly), and there is no
top level. Blend two signatures and you have level 6.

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

Because values live on the path, not on the node, one node serves many uses: *Film Grain* is used by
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
curve (`linear`, `smooth`, `easeIn`, `easeOut`). One macro can drive many settings in many paths, so a
whole look gets a few meaningful knobs (LINXEN Signature has *Energy*, *Holo* and *Glitch*), and a
node above it sets those knobs on its own path: configurations all the way up.

## Stacks

A **stack** is the block-stack view of how one node is built: the node as the top block, resting on the
blocks of the nodes it uses, in path order, down to the genesis bricks. Block widths count the genesis
bricks underneath, so every brick has the same width and every block sits centred on what it is made
of. A block used by other nodes too is marked as shared. `neoset stack NODE` prints one:

```
[L4] LINXEN Signature · chain
├─[L3] Cyber Neon · mix
│  ├─[L2] Neon Night · chain
│  │  ├─[L0] Gradient Map  88%
│  │  └─[L1] Fine Scanlines · chain
│  │     └─[L0] Scanlines
│  └─[L2] Neon Tubes · chain  85%  Screen
│     ├─[L1] Neon Edges · chain
│     │  └─[L0] Edges
│     ├─[L0] Gradient Map
│     └─[L0] Bloom
├─[L1] Holo Foil · chain  54%  Color
│  └─[L0] Holo Foil
└─[L1] Slice Tear · chain
   └─[L0] Slice Shift
```

## Commands

Every change to a NeoDAG is one of 15 commands (`neoset.node.create`, `neoset.path.connect`,
`neoset.path.value`, `neoset.macro.add`, …), serialised as JSON. The studio runs them for every edit,
NeoAgent adds its proposals with them, and `neoset run script.json` runs a file of them. See the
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

A file can use genesis nodes and the nodes it contains; the studio saves the whole NeoDAG (stock nodes
included), so its files always stand alone. Nodes may appear in any order. Reading a file checks
everything: the format and version, unknown
settings, values outside their domain (brought inside), links to missing macros, missing nodes and
cycles. A file is merged all or nothing. *Share Node…* in the studio (or `neodag::io::bundle`) writes a
node with everything it is built from, the smallest file that reproduces it.

Ids are short, stable and readable: `g.` genesis, `m.` micro, `c.` component, `l.` look, `s.` signature,
`x.` opus, `user.` yours, `agent.` NeoAgent's.
