# Third-party material

NeoSet's code is its own (MIT or Apache-2.0). These files in the repository come from others and keep
their own licences.

## Fonts (`apps/neoset-studio/assets/fonts`)

The studio uses the same typefaces as PhotoCraft, so the two look alike side by side.

| Font | Files | Author | Licence |
| --- | --- | --- | --- |
| Inter 4.001 | `Inter-Regular.ttf`, `Inter-SemiBold.ttf` | The Inter Project Authors | SIL Open Font License 1.1, [`OFL-Inter.txt`](apps/neoset-studio/assets/fonts/OFL-Inter.txt) |
| JetBrains Mono 2.305 | `JetBrainsMono-Regular.ttf` | The JetBrains Mono Project Authors | SIL Open Font License 1.1, [`OFL-JetBrainsMono.txt`](apps/neoset-studio/assets/fonts/OFL-JetBrainsMono.txt) |

The fonts are embedded unmodified; the Open Font License allows bundling them with software.

## Photos to try looks on (`apps/neoset-studio/assets/pictures`)

Four photos from [Smithsonian Open Access](https://www.si.edu/openaccess), taken at the Smithsonian's National Zoo and
Conservation Biology Institute and released under CC0. They are cropped and made smaller, and otherwise unchanged.

| File | Title | Record |
| --- | --- | --- |
| `cheetah.jpg` | Cheetah | [NZP-20140817-6940RG](https://nationalzoo.si.edu/object/nzp_NZP-20140817-6940RG) |
| `hornbill.jpg` | Von der Decken's Hornbill | [NZP-20160214-517CN](https://nationalzoo.si.edu/object/nzp_NZP-20160214-517CN) |
| `flamingos.jpg` | American Flamingo | [NZP-20090127-0422MM-000002](https://nationalzoo.si.edu/object/nzp_NZP-20090127-0422MM-000002) |
| `peacock.jpg` | Indian Peafowl | [NZP-20130417-044CPM](https://nationalzoo.si.edu/object/nzp_NZP-20130417-044CPM) |

The Smithsonian does not endorse NeoSet. The outlines beside them (`*-subject.png`), which say what is
subject and what is background, were made for NeoSet.

## Finding the subject (`crates/neosubject`)

The instant finder in `crates/neosubject/src/classic` is adapted from PhotoCraft's Select Subject
([`crates/algo/src/segment`](https://github.com/storytold/photocraft), commit d0bea90), Copyright (c) 2026
ArtCraft Team and the PhotoCraft contributors, MIT OR Apache-2.0
([`LICENSE-MIT`](crates/neosubject/src/classic/LICENSE-MIT)). Each file says what was changed.

### Models a person can download

NeoSet does not contain these files. Someone who wants the precise finders downloads them in the app, from
their author's own release page, and NeoSet checks that they arrived unchanged.

| Finder | Model | Author | Licence |
| --- | --- | --- | --- |
| Precise | [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) general, Swin-T (`BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx`, release v1) | Peng Zheng and others | MIT |
| Finest | [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) general (`BiRefNet-general-epoch_244.onnx`, release v1) | Peng Zheng and others | MIT |

The author releases the code and the trained models under the MIT licence and states that the models may be
used commercially, "even though some of [the training datasets] are non-commercial / research-only"
([their reasons](https://github.com/ZhengPeng7/BiRefNet#commercial-use-of-the-released-weights)).

P. Zheng, D. Gao, D.-P. Fan, L. Liu, J. Laaksonen, W. Ouyang, N. Sebe: Bilateral Reference for
High-Resolution Dichotomous Image Segmentation. CAAI Artificial Intelligence Research 3, 9150038 (2024).

## Sample photos (`docs/images`)

The pictures of the studio show the hornbill above. The others are the stock looks applied to photos
from the [scikit-image](https://scikit-image.org) sample data:

- “Chelsea” the cat, by Stefan van der Walt, released under CC0.
- Astronaut Eileen Collins, NASA, in the public domain.

No other product's names, presets, settings, text, artwork or code are used.
