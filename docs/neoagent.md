# NeoAgent

NeoAgent turns a description (“warm faded film with heavy grain”, “less contrast, slightly cooler”,
“broken VHS tape”) or a reference picture into **stacks built from your own NeoDAG**. Each proposal is
an ordinary composite node, connected to the nodes it uses, with one *Intensity* macro; you can preview
it, add it, and then edit every value of every path like any other node.

It is a **classifier and composer, not a language model**. It runs on your computer, in a background
thread of the studio or the command line, needs no downloaded weights and no account, gives the same
answer every time, and explains each block it chooses.

## Choosing the approach

What NeoAgent needs to be, to belong inside PhotoCraft:

- **Local and private.** PhotoCraft is a desktop and web editor; a look tool should not send people's
  pictures to a server or stop working offline.
- **Small and portable.** PhotoCraft is Rust only and also ships as WebAssembly in the browser.
  Gigabytes of weights, a Python runtime or native inference libraries do not fit.
- **Licensable.** Everything shipped must be compatible with MIT OR Apache-2.0.
- **Grounded in the library.** The answer must be made of nodes that exist, with values in range, so a
  designer can open it and keep working. Inventing node ids or settings is worse than useless.
- **Sensitive to the look, not the subject.** “Faded”, “crushed blacks”, “heavy grain” are about tone,
  colour and texture, which general image models largely discard.

The options considered:

| Option | What it is | Verdict |
|---|---|---|
| **Jev** (TypeSafe) | A hosted *decision* model: typed questions about an input, answered with probabilities and confidences, with image input in beta. Reached through [Cloudflare Workers AI](https://developers.cloudflare.com/ai/models/typesafe/jev-1.14.0/), [Vercel's AI Gateway](https://vercel.com/changelog/typesafe-ais-jev-1-14-is-now-available-on-ai-gateway) or TypeSafe's own API. | Closest in spirit to “a classifier rather than an LLM”, but it is a cloud API: pictures leave the machine, every call needs a key and costs money, nothing works offline or in the web build without a server, and answers can change when the hosted model does. A possible optional adapter later, not the core. |
| **MobileCLIP** (Apple) | Fast image–text embedding models designed for phones ([ml-mobileclip](https://github.com/apple/ml-mobileclip)). | Technically attractive, but the weights are published under Apple's own research licence (AMLR), not a permissive one, so they cannot ship in an MIT/Apache project. |
| **TinyCLIP** (Microsoft) | Distilled CLIP models from 8M parameters up, MIT-licensed ([paper](https://openaccess.thecvf.com/content/ICCV2023/papers/Wu_TinyCLIP_CLIP_Distillation_via_Affinity_Mimicking_and_Weight_Inheritance_ICCV_2023_paper.pdf), [weights](https://huggingface.co/wkcn/TinyCLIP-ViT-8M-16-Text-3M-YFCC15M)). | Licensable, but still tens of megabytes plus an inference runtime, and CLIP-style embeddings describe *what* is in a picture far better than *how it looks*: they barely see a lifted black point or a grain size. Kept in mind as an optional encoder for “find looks like this picture” searches. |
| **A language model** (local or hosted) | Generate a stack as text or JSON from the prompt. | Gigabytes for a local one, a cloud dependency for a hosted one, non-deterministic, and prone to inventing nodes and values. Mapping words to adjustments is a small, well-defined problem; an LLM is the wrong tool for it. |
| **Look Space classifier + composer** | Purpose-built: an interpretable description of how pictures look, a vocabulary of look concepts, the library measured in that space, and a solver that composes stacks and checks them against real renders. | **Chosen.** Zero weights (the whole vocabulary is about 50 KB of source), runs anywhere Rust runs including WebAssembly, deterministic, grounded in the actual library, and every choice can be explained. |

## How it works

### Look Space

Every picture can be placed in **Look Space**: 32 measurements a retoucher would name.

| Group | Dimensions |
|---|---|
| Tone | brightness, contrast, black point, white point, midtones |
| Colour | saturation, saturation spread, warmth, tint, monochrome |
| Split colour | warmth and tint of the shadows, warmth and tint of the highlights |
| Hue mix | red, orange, yellow, green, cyan, blue, purple, magenta |
| Texture | detail, noise, sharpness, vignette, colour fringing |
| Artefacts | scanlines, compression blocks, posterisation, pixelation, streaks |

Tone and colour come from a reduced copy of the whole picture; texture comes from a full-resolution crop
of its centre, because reducing a picture erases grain, blocks and scanlines.

### The library

Each composite node is rendered once on a probe picture and the change it makes is kept as its
**profile**. Profiles are keyed by the node's structure hash, so after an edit only the changed nodes
(and those built on them) are measured again. Every dimension is normalised to *typical units*: one unit
is half of what the library's 90th-percentile node changes it by, so “a clear, ordinary change” means
the same thing for contrast as for grain. Measuring the 288 stock nodes takes a few seconds, once, in
the background.

### From words to a target

The vocabulary has 162 concepts that graphic artists use: attributes (“warm”, “crushed blacks”,
“grainy”, “soft”), whole aesthetics (“vaporwave”, “noir”, “cyberpunk”) and media and materials
(“pencil”, “halftone”, “photocopy”, “chrome”, “stained glass”, “torn edge”). Each concept has the words
and phrases that name it, a direction in Look Space and the tags it points at. The prompt reader
handles intensity (“heavy grain” is grain ×1.6, “slightly cooler” is half a step), negation (“less
contrast”, “no grain”), multi-word phrases and small typos. The vocabulary is generic on purpose: no
film stocks, cameras, products or other trademarked names.

### Composing a stack

1. **Choose.** Nodes the prompt names strongly (a look whose tags answer it well) become *anchors* and
   are used for what they are. A prompt can name several things (“pencil sketch on rough paper with a
   torn edge” names a drawing, a paper and an edge), so after each anchor the words it answers count
   for less and the search runs again: every thing named gets a block of its own. An anchor is only
   turned down when the prompt turned its own concept around (“less contrast” and a contrast boost).
   Other candidates are scored by how much of the remaining target they cover at their best strength,
   how well their names and tags answer the prompt, and how little they overlap with what is already
   chosen; a block that answers none of the prompt's words may only adjust light, colour, the lens or
   grain, so a stack is never “balanced” with blinds or a melt.
2. **Solve** every strength together by bounded least squares.
3. **Order** the blocks the way a retoucher would: whole looks first, then adjustments in pipeline order
   (tone, colour, stylise, optics, glitch, film).
4. **Refine** by analysis-by-synthesis: render the real stack, measure it, and adjust strengths until
   the measured result is closest to the target. The linear model is only a starting point; the
   proposal is judged on real pixels.

Several variants come back: **Balanced**, **Fine-grained** (only micro and component nodes, for the
most control), and an **Alternative** built around a different main ingredient (the block the stack
opens with, not a finishing touch). A variant far weaker than the best is dropped. Each carries a
confidence, the concepts it understood, and a reason for every block.

### From a reference picture

The reference and your picture are both placed in Look Space. Tone and colour are **fitted** with
genesis operations, each setting found by measuring real renders (levels from the luminance
percentiles, then saturation, white balance and split toning), and texture is matched where the
reference clearly has more of it. Only dimensions that describe a look are matched: which hues a
picture contains and how much detail it has belong to its subject, not its style. Alongside the fit,
the reference is **classified** (which concepts explain the difference) and compared with the library's
looks. Variants: **Matched** (the fit), **Closest look** (the nearest library look, then fitted) and
**From your library** (library nodes only).

## Examples

From the stock library, with no picture of your own (`neoset agent …`; in the studio NeoAgent also looks at your picture, so strengths can differ):

| Prompt | Proposal | Blocks |
|---|---|---|
| warm faded film with heavy grain | Balanced, 79% | Expired Film 76% → Warm 50% |
| | Alternative, 89% | Matte Fade 54% → Warm 81% → Fine Grain 39% |
| cyberpunk night city | Balanced, 81% | Neon Grade 100% → Neon Night 100% |
| | Alternative, 78% | Neon Night 100% |
| pencil sketch on rough paper with a torn edge | Balanced, 92% | Pencil Study 100% → Torn Edge 50% → Rough Paper 50% |
| | Alternative, 92% | Graphite 50% → Torn Edge 50% → Rough Paper 50% |
| comic book halftone with bold ink | Balanced, 85% | Comic Ink 100% |

## Limits and next steps

- Look Space describes the whole picture. “Make the sky pink” needs to know where the sky is; NeoSet's
  masks work by brightness, colourfulness and distance from the centre, not by subject.
- The vocabulary is English. Concept words are data, so other languages can be added the same way the
  interface is translated.
- An optional TinyCLIP encoder could add searches by picture content (“looks like this photo of a
  street at night”); an optional Jev adapter could add hosted classification for people who want it.
  Neither would replace the local agent.
