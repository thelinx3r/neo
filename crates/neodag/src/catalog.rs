//! The genesis catalog: the atomic operations every NeoDAG is built from.
//!
//! A *genesis node* is the foundation of everything: one image operation with a typed set of
//! settings. This module holds their **schema** only (names, domains, defaults, how far each one
//! reaches), so the graph can be validated, edited and saved without any pixel code; the kernels
//! live in `neofx`, which checks that it implements every entry here.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::param::{ParamSpec as P, Unit};

/// Families of genesis operations, in the order a photographic pipeline usually runs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    /// Exposure, contrast and the tone curve.
    Light,
    /// White balance, hue, saturation and colour grading.
    Color,
    /// Graphic treatments: posterising, halftones, dithering, edges, painterly filters.
    Stylize,
    /// What a lens does: blur, glow, vignetting, fringing, distortion.
    Optics,
    /// Signal damage: channel shifts, sorting, slicing, compression, scan errors.
    Glitch,
    /// Grain, noise, dust and scratches.
    Film,
    /// Pattern and colour sources, meant to be blended over the image.
    Generate,
}

impl Category {
    pub const ALL: [Category; 7] =
        [Category::Light, Category::Color, Category::Stylize, Category::Optics, Category::Glitch, Category::Film, Category::Generate];

    /// The label shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Category::Light => "Light",
            Category::Color => "Color",
            Category::Stylize => "Stylize",
            Category::Optics => "Optics",
            Category::Glitch => "Glitch",
            Category::Film => "Film",
            Category::Generate => "Generate",
        }
    }

    /// Where this family sits in a pipeline (lower runs first).
    pub fn stage(self) -> u8 {
        match self {
            Category::Light => 0,
            Category::Color => 1,
            Category::Stylize => 2,
            Category::Optics => 3,
            Category::Generate => 3,
            Category::Glitch => 4,
            Category::Film => 5,
        }
    }
}

/// How far (in document pixels) an operation's output depends on its input: `fixed` plus, for
/// every `(key, factor)`, `factor × |value of key|`. Point operations reach 0.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    pub fixed: f64,
    pub terms: Vec<(String, f64)>,
}

/// One genesis operation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenesisSpec {
    /// Stable id (`hue_shift`); the genesis node of this op is `g.<op>`.
    pub op: String,
    pub name: String,
    pub category: Category,
    pub description: String,
    pub params: Vec<P>,
    /// Words the agent and the library search match on.
    pub tags: Vec<String>,
    pub reach: Reach,
    /// Needs the whole frame at once (a distortion around the centre, a mirror): it cannot run
    /// band by band, so it is left out of exported PhotoCraft plug-ins.
    pub full_frame: bool,
    /// Draws random-looking detail from a seed (grain, glitches).
    pub seeded: bool,
}

impl GenesisSpec {
    fn new(op: &str, name: &str, category: Category, description: &str, tags: &str, params: Vec<P>) -> Self {
        Self {
            op: op.to_owned(),
            name: name.to_owned(),
            category,
            description: description.to_owned(),
            params,
            tags: tags.split_whitespace().map(str::to_owned).collect(),
            reach: Reach::default(),
            full_frame: false,
            seeded: false,
        }
    }

    fn reach(mut self, fixed: f64, terms: &[(&str, f64)]) -> Self {
        self.reach = Reach { fixed, terms: terms.iter().map(|(k, f)| ((*k).to_owned(), *f)).collect() };
        self
    }

    fn full_frame(mut self) -> Self {
        self.full_frame = true;
        self
    }

    fn seeded(mut self) -> Self {
        self.seeded = true;
        self
    }

    /// The node id of this operation in a graph.
    pub fn node_id(&self) -> String {
        format!("g.{}", self.op)
    }

    /// A setting by key.
    pub fn param(&self, key: &str) -> Option<&P> {
        self.params.iter().find(|p| p.key == key)
    }
}

/// The catalog.
#[derive(Debug)]
pub struct Catalog {
    specs: Vec<GenesisSpec>,
}

impl Catalog {
    /// Every operation, grouped by category.
    pub fn all(&self) -> &[GenesisSpec] {
        &self.specs
    }

    /// An operation by id.
    pub fn get(&self, op: &str) -> Option<&GenesisSpec> {
        self.specs.iter().find(|s| s.op == op)
    }
}

/// The process-wide catalog.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut specs = Vec::with_capacity(72);
        specs.extend(light());
        specs.extend(color());
        specs.extend(stylize());
        specs.extend(optics());
        specs.extend(glitch());
        specs.extend(film());
        specs.extend(generate());
        Catalog { specs }
    })
}

fn px(p: P) -> P {
    p.unit(Unit::Px)
}

fn deg(p: P) -> P {
    p.unit(Unit::Degrees)
}

fn seed() -> P {
    P::int("seed", "Seed", 0, 9999, 1).help("Picks a different, repeatable random pattern")
}

fn light() -> Vec<GenesisSpec> {
    use Category::Light as C;
    vec![
        GenesisSpec::new(
            "exposure",
            "Exposure",
            C,
            "Brightens or darkens in linear light, like opening or closing the aperture.",
            "exposure bright dark light stops overexposed underexposed",
            vec![P::number("ev", "Exposure", -5.0, 5.0, 0.5).unit(Unit::Ev).help("Stops of light: +1 doubles it")],
        ),
        GenesisSpec::new(
            "contrast",
            "Contrast",
            C,
            "Spreads or squeezes tones around a pivot with a smooth, clip-free curve.",
            "contrast punchy flat dramatic harsh soft",
            vec![
                P::number("amount", "Amount", -1.0, 1.0, 0.25),
                P::number("pivot", "Pivot", 0.05, 0.95, 0.5).help("The tone that stays put"),
            ],
        ),
        GenesisSpec::new(
            "levels",
            "Levels",
            C,
            "Sets the input and output black and white points and the midtone gamma.",
            "levels black white point gamma crush clip",
            vec![
                P::number("in_black", "Input black", 0.0, 1.0, 0.04),
                P::number("in_white", "Input white", 0.0, 1.0, 0.96),
                P::number("gamma", "Gamma", 0.1, 10.0, 1.0).log().help("Above 1 brightens the midtones"),
                P::number("out_black", "Output black", 0.0, 1.0, 0.0),
                P::number("out_white", "Output white", 0.0, 1.0, 1.0),
            ],
        ),
        GenesisSpec::new(
            "tone_curve",
            "Tone Curve",
            C,
            "A smooth four-zone curve: shadows, darks, lights and highlights move independently.",
            "curve tone shadows highlights matte",
            vec![
                P::number("shadows", "Shadows", -1.0, 1.0, 0.0),
                P::number("darks", "Darks", -1.0, 1.0, -0.1),
                P::number("lights", "Lights", -1.0, 1.0, 0.1),
                P::number("highlights", "Highlights", -1.0, 1.0, 0.0),
            ],
        ),
        GenesisSpec::new(
            "shadows_highlights",
            "Shadows & Highlights",
            C,
            "Opens shadows and recovers highlights using the brightness of each area, not of each pixel.",
            "shadows highlights recover hdr dynamic range",
            vec![
                P::number("shadows", "Shadows", -1.0, 1.0, 0.35),
                P::number("highlights", "Highlights", -1.0, 1.0, -0.3),
                px(P::number("radius", "Radius", 1.0, 80.0, 24.0)),
            ],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "fade",
            "Fade",
            C,
            "Lifts the blacks and lowers the whites for a matte, printed look.",
            "fade matte faded washed vintage retro lifted",
            vec![P::number("lift", "Lift blacks", 0.0, 0.5, 0.12), P::number("cut", "Lower whites", 0.0, 0.5, 0.04)],
        ),
        GenesisSpec::new(
            "clarity",
            "Clarity",
            C,
            "Local contrast: midtone texture gains or loses punch without moving the overall tones.",
            "clarity texture detail structure punchy crisp dreamy soft",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.35), px(P::number("radius", "Radius", 2.0, 80.0, 18.0))],
        )
        .reach(0.0, &[("radius", 3.0)]),
    ]
}

fn color() -> Vec<GenesisSpec> {
    use Category::Color as C;
    vec![
        GenesisSpec::new(
            "white_balance",
            "White Balance",
            C,
            "Warms or cools (blue–amber) and tints (green–magenta) the whole image.",
            "warm cool temperature tint white balance golden cold",
            vec![
                P::number("temperature", "Temperature", -1.0, 1.0, 0.2).help("Negative is cooler (blue), positive warmer (amber)"),
                P::number("tint", "Tint", -1.0, 1.0, 0.0).help("Negative is greener, positive more magenta"),
            ],
        ),
        GenesisSpec::new(
            "saturation",
            "Saturation",
            C,
            "Scales colourfulness evenly, measured in a perceptual colour space so lightness holds.",
            "saturation colorful vivid muted desaturated washed",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.25).help("-1 removes all colour, +1 doubles it")],
        ),
        GenesisSpec::new(
            "vibrance",
            "Vibrance",
            C,
            "Boosts quiet colours more than loud ones, sparing what is already saturated.",
            "vibrance vivid colorful natural",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.4)],
        ),
        GenesisSpec::new(
            "hue_shift",
            "Hue Shift",
            C,
            "Rotates every hue around the colour wheel at constant lightness.",
            "hue shift rotate psychedelic surreal alien",
            vec![deg(P::number("degrees", "Angle", -180.0, 180.0, 30.0))],
        ),
        GenesisSpec::new(
            "hue_band",
            "Hue Band",
            C,
            "Moves the hue, saturation and lightness of one band of colours only.",
            "hue band selective color skin sky foliage",
            vec![
                deg(P::number("center", "Band center", 0.0, 360.0, 30.0)),
                deg(P::number("width", "Band width", 5.0, 180.0, 45.0)),
                deg(P::number("hue", "Hue", -180.0, 180.0, 0.0)),
                P::number("saturation", "Saturation", -1.0, 1.0, 0.3),
                P::number("lightness", "Lightness", -1.0, 1.0, 0.0),
            ],
        ),
        GenesisSpec::new(
            "split_tone",
            "Split Tone",
            C,
            "Tints the shadows and the highlights with two different hues.",
            "split tone teal orange cinematic grade shadows highlights",
            vec![
                deg(P::number("shadow_hue", "Shadow hue", 0.0, 360.0, 195.0)),
                P::number("shadow_amount", "Shadow amount", 0.0, 1.0, 0.35),
                deg(P::number("highlight_hue", "Highlight hue", 0.0, 360.0, 35.0)),
                P::number("highlight_amount", "Highlight amount", 0.0, 1.0, 0.3),
                P::number("balance", "Balance", -1.0, 1.0, 0.0).help("Moves the split towards the shadows (-) or highlights (+)"),
            ],
        ),
        GenesisSpec::new(
            "lift_gamma_gain",
            "Lift · Gamma · Gain",
            C,
            "Per-channel colour wheels for shadows (lift), midtones (gamma) and highlights (gain).",
            "grade wheels lift gamma gain color correction cinematic",
            vec![
                P::number("lift_r", "Lift red", -0.5, 0.5, 0.0),
                P::number("lift_g", "Lift green", -0.5, 0.5, 0.0),
                P::number("lift_b", "Lift blue", -0.5, 0.5, 0.04),
                P::number("gamma_r", "Gamma red", 0.25, 4.0, 1.0).log(),
                P::number("gamma_g", "Gamma green", 0.25, 4.0, 1.0).log(),
                P::number("gamma_b", "Gamma blue", 0.25, 4.0, 1.0).log(),
                P::number("gain_r", "Gain red", 0.0, 2.0, 1.05),
                P::number("gain_g", "Gain green", 0.0, 2.0, 1.0),
                P::number("gain_b", "Gain blue", 0.0, 2.0, 0.95),
            ],
        ),
        GenesisSpec::new(
            "channel_mixer",
            "Channel Mixer",
            C,
            "Rebuilds each output channel from a weighted mix of the red, green and blue inputs.",
            "channel mixer infrared false color swap",
            vec![
                P::number("rr", "Red from red", -2.0, 2.0, 1.0),
                P::number("rg", "Red from green", -2.0, 2.0, 0.0),
                P::number("rb", "Red from blue", -2.0, 2.0, 0.0),
                P::number("gr", "Green from red", -2.0, 2.0, 0.0),
                P::number("gg", "Green from green", -2.0, 2.0, 1.0),
                P::number("gb", "Green from blue", -2.0, 2.0, 0.0),
                P::number("br", "Blue from red", -2.0, 2.0, 0.0),
                P::number("bg", "Blue from green", -2.0, 2.0, 0.2),
                P::number("bb", "Blue from blue", -2.0, 2.0, 0.8),
            ],
        ),
        GenesisSpec::new(
            "channel_curves",
            "Channel Curves",
            C,
            "Per-channel black level, white level and gamma: the building block of cross-processed and faded film colour.",
            "curves cross process film color channel",
            vec![
                P::number("r_black", "Red black", 0.0, 1.0, 0.0),
                P::number("r_white", "Red white", 0.0, 1.0, 1.0),
                P::number("r_gamma", "Red gamma", 0.25, 4.0, 1.1).log(),
                P::number("g_black", "Green black", 0.0, 1.0, 0.0),
                P::number("g_white", "Green white", 0.0, 1.0, 1.0),
                P::number("g_gamma", "Green gamma", 0.25, 4.0, 1.0).log(),
                P::number("b_black", "Blue black", 0.0, 1.0, 0.08),
                P::number("b_white", "Blue white", 0.0, 1.0, 0.92),
                P::number("b_gamma", "Blue gamma", 0.25, 4.0, 0.9).log(),
            ],
        ),
        GenesisSpec::new(
            "gradient_map",
            "Gradient Map",
            C,
            "Replaces each tone with a colour from a three-stop gradient.",
            "gradient map false color thermal neon duotone tritone",
            vec![
                P::color("shadow", "Shadow color", [0.06, 0.02, 0.18]),
                P::color("mid", "Midtone color", [0.85, 0.25, 0.45]),
                P::color("highlight", "Highlight color", [1.0, 0.92, 0.65]),
                P::number("midpoint", "Midpoint", 0.05, 0.95, 0.5),
            ],
        ),
        GenesisSpec::new(
            "duotone",
            "Duotone",
            C,
            "Two-ink print: dark ink for the shadows, light ink for the highlights.",
            "duotone print poster two tone",
            vec![
                P::color("dark", "Dark ink", [0.1, 0.05, 0.3]),
                P::color("light", "Light ink", [1.0, 0.78, 0.45]),
                P::number("contrast", "Contrast", -1.0, 1.0, 0.1),
            ],
        ),
        GenesisSpec::new(
            "monochrome",
            "Monochrome",
            C,
            "Black and white from a custom mix of the colour channels.",
            "monochrome black white bw grayscale noir",
            vec![
                P::number("red", "Red", -2.0, 3.0, 0.4),
                P::number("green", "Green", -2.0, 3.0, 0.45),
                P::number("blue", "Blue", -2.0, 3.0, 0.15),
            ],
        ),
        GenesisSpec::new(
            "colorize",
            "Colorize",
            C,
            "Paints the image in one hue, keeping its lightness.",
            "colorize tint sepia cyanotype monotone",
            vec![
                deg(P::number("hue", "Hue", 0.0, 360.0, 32.0)),
                P::number("saturation", "Saturation", 0.0, 1.0, 0.35),
                P::number("lightness", "Lightness", -1.0, 1.0, 0.0),
            ],
        ),
        GenesisSpec::new(
            "channel_swap",
            "Channel Swap",
            C,
            "Reorders the red, green and blue channels.",
            "channel swap false color surreal glitch",
            vec![P::choice("order", "Order", &["rbg", "grb", "gbr", "brg", "bgr", "rgb"])],
        ),
        GenesisSpec::new(
            "color_splash",
            "Color Splash",
            C,
            "Keeps one band of hues in colour and turns everything else grey.",
            "color splash selective accent isolate",
            vec![
                deg(P::number("hue", "Kept hue", 0.0, 360.0, 0.0)),
                deg(P::number("width", "Width", 5.0, 180.0, 30.0)),
                deg(P::number("softness", "Softness", 0.0, 90.0, 15.0)),
            ],
        ),
        GenesisSpec::new(
            "palette_map",
            "Palette Map",
            C,
            "Snaps every pixel to a fixed retro palette, with optional ordered dithering.",
            "palette retro 8bit pixel art console limited colors",
            vec![
                P::choice(
                    "palette",
                    "Palette",
                    &[
                        "handheld_green",
                        "cga_cyan",
                        "cga_warm",
                        "ega16",
                        "teletext8",
                        "sepia4",
                        "neon6",
                        "pastel6",
                        "mono2",
                        "noir3",
                        "sunset5",
                        "vapor6",
                    ],
                ),
                P::number("dither", "Dither", 0.0, 1.0, 0.5),
            ],
        ),
    ]
}

fn stylize() -> Vec<GenesisSpec> {
    use Category::Stylize as C;
    vec![
        GenesisSpec::new(
            "invert",
            "Invert",
            C,
            "Turns the image into its negative.",
            "invert negative",
            vec![P::choice("channel", "Channels", &["rgb", "luma", "red", "green", "blue"])],
        ),
        GenesisSpec::new(
            "solarize",
            "Solarize",
            C,
            "Inverts the tones above a threshold, like a print exposed to light mid-development.",
            "solarize sabattier surreal psychedelic",
            vec![P::number("threshold", "Threshold", 0.0, 1.0, 0.5), P::number("softness", "Softness", 0.0, 0.5, 0.06)],
        ),
        GenesisSpec::new(
            "threshold",
            "Threshold",
            C,
            "Pure black and white at a cut-off brightness.",
            "threshold black white stencil xerox",
            vec![P::number("level", "Level", 0.0, 1.0, 0.5), P::number("softness", "Softness", 0.0, 0.5, 0.02)],
        ),
        GenesisSpec::new(
            "posterize",
            "Posterize",
            C,
            "Reduces each channel to a few flat levels.",
            "posterize poster flat levels pop art comic",
            vec![
                P::int("levels", "Levels", 2, 64, 6),
                P::boolean("luma_only", "Brightness only", false).help("Keeps the colours and posterises only the brightness"),
            ],
        ),
        GenesisSpec::new(
            "dither",
            "Dither",
            C,
            "Ordered or noise dithering to a few levels per channel.",
            "dither retro 1bit print newspaper pixel",
            vec![
                P::int("levels", "Levels", 2, 16, 4),
                P::choice("pattern", "Pattern", &["bayer4", "bayer2", "bayer8", "noise"]),
                P::number("spread", "Spread", 0.0, 2.0, 1.0),
            ],
        ),
        GenesisSpec::new(
            "halftone",
            "Halftone",
            C,
            "A printed dot (or line) screen at an angle, in black ink or four process inks.",
            "halftone print comic newspaper dots screen",
            vec![
                px(P::number("cell", "Cell size", 3.0, 64.0, 8.0)),
                deg(P::number("angle", "Angle", 0.0, 90.0, 45.0)),
                P::choice("shape", "Shape", &["dot", "line", "square"]),
                P::choice("color", "Inks", &["mono", "cmyk"]),
            ],
        )
        .reach(0.0, &[("cell", 1.5)]),
        GenesisSpec::new(
            "pixelate",
            "Pixelate",
            C,
            "Averages the image into large cells, drawn as squares or round dots.",
            "pixelate mosaic pixel 8bit censor blocks",
            vec![px(P::number("cell", "Cell size", 1.0, 128.0, 12.0)), P::choice("shape", "Shape", &["square", "dots"])],
        )
        .reach(0.0, &[("cell", 1.0)]),
        GenesisSpec::new(
            "edge_detect",
            "Edges",
            C,
            "Finds edges: as a glow, as ink lines on paper, or as coloured neon on black.",
            "edges outline sketch ink neon lines",
            vec![P::number("strength", "Strength", 0.0, 4.0, 1.5), P::choice("mode", "Mode", &["glow", "ink", "neon"])],
        )
        .reach(2.0, &[]),
        GenesisSpec::new(
            "emboss",
            "Emboss",
            C,
            "Relief lighting from one direction, as if the image were stamped into metal.",
            "emboss relief metal stamp",
            vec![deg(P::number("angle", "Light angle", 0.0, 360.0, 135.0)), P::number("strength", "Strength", 0.0, 4.0, 1.0)],
        )
        .reach(2.0, &[]),
        GenesisSpec::new(
            "kuwahara",
            "Painterly",
            C,
            "Smooths flat areas into brush-like patches while keeping edges sharp.",
            "painterly oil paint brush watercolor smooth",
            vec![px(P::number("radius", "Radius", 1.0, 12.0, 4.0))],
        )
        .reach(0.0, &[("radius", 1.0)]),
        GenesisSpec::new(
            "crt_mask",
            "Phosphor Mask",
            C,
            "The red-green-blue phosphor pattern of a tube screen.",
            "crt tube screen monitor arcade retro phosphor",
            vec![
                px(P::number("pitch", "Pitch", 2.0, 12.0, 3.0)),
                P::choice("mask", "Mask", &["aperture", "slot", "shadow"]),
                P::number("strength", "Strength", 0.0, 1.0, 0.55),
            ],
        ),
    ]
}

fn optics() -> Vec<GenesisSpec> {
    use Category::Optics as C;
    vec![
        GenesisSpec::new(
            "blur",
            "Blur",
            C,
            "A smooth Gaussian blur.",
            "blur soft dreamy out of focus haze",
            vec![px(P::number("radius", "Radius", 0.0, 80.0, 4.0))],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "sharpen",
            "Sharpen",
            C,
            "Unsharp masking: edges gain contrast, flat areas below the threshold stay clean.",
            "sharpen crisp detail sharp",
            vec![
                P::number("amount", "Amount", 0.0, 3.0, 0.6),
                px(P::number("radius", "Radius", 0.3, 10.0, 1.2)),
                P::number("threshold", "Threshold", 0.0, 0.2, 0.0),
            ],
        )
        .reach(1.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "vignette",
            "Vignette",
            C,
            "Darkens (or lightens) towards the frame's edges.",
            "vignette edges dark corners toy moody",
            vec![
                P::number("amount", "Amount", -1.0, 1.0, -0.4).help("Negative darkens the edges, positive lightens them"),
                P::number("midpoint", "Midpoint", 0.0, 1.0, 0.45),
                P::number("roundness", "Roundness", -1.0, 1.0, 0.0),
                P::number("feather", "Feather", 0.0, 1.0, 0.6),
            ],
        ),
        GenesisSpec::new(
            "chromatic_aberration",
            "Color Fringing",
            C,
            "Lateral colour fringing: red and blue images scale apart towards the edges.",
            "chromatic aberration fringe lens cheap toy glitch",
            vec![
                px(P::number("amount", "Amount", -24.0, 24.0, 4.0)),
                P::number("falloff", "Falloff", 0.0, 3.0, 1.0).help("0 shifts evenly everywhere; higher keeps the centre clean"),
            ],
        )
        .reach(0.0, &[("amount", 1.0)]),
        GenesisSpec::new(
            "lens_distortion",
            "Lens Distortion",
            C,
            "Barrel or pincushion distortion around the frame's centre.",
            "lens distortion fisheye barrel pincushion",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.2), P::number("zoom", "Zoom", 0.5, 2.0, 1.0).log()],
        )
        .full_frame(),
        GenesisSpec::new(
            "bloom",
            "Bloom",
            C,
            "Bright areas spill light into their surroundings.",
            "bloom glow light dreamy ethereal shine",
            vec![
                P::number("threshold", "Threshold", 0.0, 1.0, 0.65),
                P::number("intensity", "Intensity", 0.0, 3.0, 0.8),
                px(P::number("radius", "Radius", 1.0, 80.0, 18.0)),
                P::number("warmth", "Warmth", -1.0, 1.0, 0.1),
            ],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "halation",
            "Halation",
            C,
            "The red-orange halo film draws around bright edges.",
            "halation film glow red halo cinematic analog",
            vec![
                P::number("threshold", "Threshold", 0.0, 1.0, 0.6),
                P::number("intensity", "Intensity", 0.0, 3.0, 0.9),
                px(P::number("radius", "Radius", 1.0, 60.0, 8.0)),
                deg(P::number("hue", "Hue", 0.0, 60.0, 8.0)),
            ],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "diffusion",
            "Diffusion",
            C,
            "A soft mist filter: a blurred copy lifts and softens the highlights.",
            "diffusion mist dreamy soft glow haze romantic",
            vec![
                P::number("amount", "Amount", 0.0, 1.0, 0.45),
                px(P::number("radius", "Radius", 1.0, 60.0, 12.0)),
                P::number("highlights", "Highlight bias", 0.0, 1.0, 0.5),
            ],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "tilt_shift",
            "Tilt-Shift",
            C,
            "A sharp band across the frame with blur growing away from it: the miniature look.",
            "tilt shift miniature toy focus",
            vec![
                P::number("center", "Focus position", 0.0, 1.0, 0.55),
                P::number("width", "Focus width", 0.0, 1.0, 0.15),
                P::number("falloff", "Falloff", 0.01, 1.0, 0.25),
                px(P::number("radius", "Blur radius", 0.0, 40.0, 10.0)),
                deg(P::number("angle", "Angle", -90.0, 90.0, 0.0)),
            ],
        )
        .reach(0.0, &[("radius", 3.0)]),
        GenesisSpec::new(
            "motion_blur",
            "Motion Blur",
            C,
            "Streaks along one direction, like a moving camera.",
            "motion blur speed streak movement",
            vec![deg(P::number("angle", "Angle", -180.0, 180.0, 0.0)), px(P::number("distance", "Distance", 0.0, 120.0, 16.0))],
        )
        .reach(0.0, &[("distance", 0.5)]),
        GenesisSpec::new(
            "radial_blur",
            "Radial Blur",
            C,
            "Zoom or spin blur around a centre point.",
            "radial zoom spin blur speed vortex",
            vec![
                P::choice("mode", "Mode", &["zoom", "spin"]),
                P::number("amount", "Amount", 0.0, 1.0, 0.2),
                P::number("center_x", "Center X", 0.0, 1.0, 0.5),
                P::number("center_y", "Center Y", 0.0, 1.0, 0.5),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "light_leak",
            "Light Leak",
            C,
            "A warm wash of stray light entering the frame from one side.",
            "light leak flare analog film warm vintage toy",
            vec![
                deg(P::number("hue", "Hue", 0.0, 360.0, 22.0)),
                P::number("x", "Position X", -0.5, 1.5, 0.95),
                P::number("y", "Position Y", -0.5, 1.5, 0.15),
                P::number("size", "Size", 0.05, 1.5, 0.6),
                P::number("intensity", "Intensity", 0.0, 2.0, 0.8),
                seed(),
            ],
        )
        .seeded(),
    ]
}

fn glitch() -> Vec<GenesisSpec> {
    use Category::Glitch as C;
    let orient = || P::choice("orientation", "Orientation", &["horizontal", "vertical"]);
    vec![
        GenesisSpec::new(
            "rgb_shift",
            "RGB Shift",
            C,
            "Moves the red, green and blue channels apart.",
            "rgb shift split channel offset glitch anaglyph",
            vec![
                px(P::number("red_x", "Red X", -80.0, 80.0, 6.0)),
                px(P::number("red_y", "Red Y", -80.0, 80.0, 0.0)),
                px(P::number("green_x", "Green X", -80.0, 80.0, 0.0)),
                px(P::number("green_y", "Green Y", -80.0, 80.0, 0.0)),
                px(P::number("blue_x", "Blue X", -80.0, 80.0, -6.0)),
                px(P::number("blue_y", "Blue Y", -80.0, 80.0, 0.0)),
            ],
        )
        .reach(0.0, &[("red_x", 1.0), ("red_y", 1.0), ("green_x", 1.0), ("green_y", 1.0), ("blue_x", 1.0), ("blue_y", 1.0)]),
        GenesisSpec::new(
            "pixel_sort",
            "Pixel Sort",
            C,
            "Sorts runs of pixels whose brightness falls between two thresholds.",
            "pixel sort sorting streak glitch melt drip",
            vec![
                P::number("low", "Low threshold", 0.0, 1.0, 0.25),
                P::number("high", "High threshold", 0.0, 1.0, 0.8),
                P::choice("key", "Sort by", &["luma", "hue", "saturation", "red", "green", "blue"]),
                P::choice("direction", "Direction", &["horizontal", "vertical"]),
                P::boolean("reverse", "Reverse", false),
                px(P::number("span", "Longest run", 4.0, 256.0, 120.0)),
            ],
        )
        .reach(0.0, &[("span", 1.0)]),
        GenesisSpec::new(
            "scanlines",
            "Scanlines",
            C,
            "Dark lines across the image, like a raster display.",
            "scanlines crt tv monitor lines retro",
            vec![
                px(P::number("spacing", "Spacing", 1.0, 32.0, 3.0)),
                P::number("thickness", "Thickness", 0.0, 1.0, 0.5),
                P::number("intensity", "Intensity", 0.0, 1.0, 0.35),
                orient(),
            ],
        ),
        GenesisSpec::new(
            "slice_shift",
            "Slice Shift",
            C,
            "Cuts the image into thin slices and slides some of them sideways.",
            "slice shift displace glitch tear broken",
            vec![
                px(P::number("slice", "Slice height", 1.0, 120.0, 12.0)),
                P::number("density", "Density", 0.0, 1.0, 0.3),
                px(P::number("shift", "Shift", 0.0, 250.0, 40.0)),
                orient(),
                seed(),
            ],
        )
        .reach(0.0, &[("shift", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "block_glitch",
            "Block Glitch",
            C,
            "Displaces and corrupts square blocks, like a damaged video stream.",
            "block glitch datamosh corrupt macroblock digital",
            vec![
                px(P::number("block", "Block size", 4.0, 128.0, 24.0)),
                P::number("density", "Density", 0.0, 1.0, 0.2),
                px(P::number("shift", "Shift", 0.0, 250.0, 48.0)),
                P::choice("channels", "Channels", &["all", "red", "green", "blue", "swap"]),
                seed(),
            ],
        )
        .reach(0.0, &[("shift", 1.0), ("block", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "wave_warp",
            "Wave Warp",
            C,
            "Bends the image along a sine wave.",
            "wave warp ripple wobble liquid distort",
            vec![
                px(P::number("amplitude", "Amplitude", 0.0, 120.0, 10.0)),
                px(P::number("wavelength", "Wavelength", 4.0, 800.0, 120.0)).log(),
                deg(P::number("phase", "Phase", 0.0, 360.0, 0.0)),
                orient(),
            ],
        )
        .reach(0.0, &[("amplitude", 1.0)]),
        GenesisSpec::new(
            "noise_warp",
            "Noise Warp",
            C,
            "Pushes pixels around along a smooth random field: liquid, heat-haze, melting.",
            "noise warp liquid melt heat haze turbulence distort",
            vec![
                px(P::number("amplitude", "Amplitude", 0.0, 120.0, 12.0)),
                px(P::number("scale", "Scale", 4.0, 800.0, 90.0)).log(),
                P::int("octaves", "Octaves", 1, 6, 3),
                seed(),
            ],
        )
        .reach(0.0, &[("amplitude", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "bit_crush",
            "Bit Crush",
            C,
            "Keeps only the top bits of each channel: hard banding and digital rawness.",
            "bit crush banding 8bit digital lofi",
            vec![P::int("bits", "Bits", 1, 8, 3)],
        ),
        GenesisSpec::new(
            "data_bend",
            "Data Bend",
            C,
            "Bitwise operations on the 8-bit channel values, like editing a raw file in a hex editor.",
            "data bend databend hex corrupt bitwise glitch",
            vec![
                P::choice("operation", "Operation", &["xor", "and", "or", "rotate", "add"]),
                P::int("pattern", "Pattern", 0, 255, 85),
                P::choice("channel", "Channel", &["all", "red", "green", "blue"]),
            ],
        ),
        GenesisSpec::new(
            "jpeg_rot",
            "Compression Rot",
            C,
            "Real 8×8 block-transform compression at a very low quality: blocking, ringing and colour smear.",
            "jpeg compression artifacts blocky lowquality deepfried rot",
            vec![P::number("quality", "Quality", 1.0, 100.0, 12.0), P::boolean("chroma_subsample", "Subsample colour", true)],
        )
        .reach(16.0, &[]),
        GenesisSpec::new(
            "interlace",
            "Interlace",
            C,
            "Shifts and dims every other line, like a field-split video frame.",
            "interlace video lines field tv",
            vec![
                P::int("spacing", "Line pairs", 1, 8, 1),
                px(P::number("shift", "Shift", -60.0, 60.0, 6.0)),
                P::number("dim", "Dim", 0.0, 1.0, 0.15),
            ],
        )
        .reach(0.0, &[("shift", 1.0)]),
        GenesisSpec::new(
            "chroma_bleed",
            "Chroma Bleed",
            C,
            "Colour smears sideways past the edges while the brightness stays sharp, like tape video.",
            "chroma bleed vhs tape video smear",
            vec![px(P::number("amount", "Smear", 0.0, 40.0, 6.0)), px(P::number("offset", "Offset", -20.0, 20.0, 2.0))],
        )
        .reach(0.0, &[("amount", 3.0), ("offset", 1.0)]),
        GenesisSpec::new(
            "tracking_noise",
            "Tracking Noise",
            C,
            "Horizontal bands of jitter and static, like a tape with tracking errors.",
            "tracking vhs tape noise static jitter analog video",
            vec![
                P::number("bands", "Bands", 0.0, 1.0, 0.3),
                px(P::number("jitter", "Jitter", 0.0, 80.0, 14.0)),
                P::number("noise", "Static", 0.0, 1.0, 0.5),
                seed(),
            ],
        )
        .reach(0.0, &[("jitter", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "mirror",
            "Mirror",
            C,
            "Reflects one half of the frame onto the other.",
            "mirror symmetry reflect",
            vec![P::choice("axis", "Axis", &["left_to_right", "right_to_left", "top_to_bottom", "bottom_to_top", "quad"])],
        )
        .full_frame(),
        GenesisSpec::new(
            "kaleidoscope",
            "Kaleidoscope",
            C,
            "Folds the frame into mirrored wedges around a centre.",
            "kaleidoscope mandala symmetry psychedelic trippy",
            vec![
                P::int("segments", "Segments", 2, 16, 6),
                deg(P::number("angle", "Angle", 0.0, 360.0, 0.0)),
                P::number("center_x", "Center X", 0.0, 1.0, 0.5),
                P::number("center_y", "Center Y", 0.0, 1.0, 0.5),
            ],
        )
        .full_frame(),
    ]
}

fn film() -> Vec<GenesisSpec> {
    use Category::Film as C;
    vec![
        GenesisSpec::new(
            "grain",
            "Film Grain",
            C,
            "Organic, brightness-dependent grain: strongest in the midtones, with size, roughness and colour.",
            "grain film analog texture organic gritty",
            vec![
                P::number("amount", "Amount", 0.0, 1.0, 0.35),
                px(P::number("size", "Size", 0.5, 8.0, 1.4)),
                P::number("roughness", "Roughness", 0.0, 1.0, 0.5),
                P::number("chroma", "Colour", 0.0, 1.0, 0.15),
                seed(),
            ],
        )
        .reach(0.0, &[("size", 2.0)])
        .seeded(),
        GenesisSpec::new(
            "noise",
            "Noise",
            C,
            "Even digital noise: Gaussian, uniform, or salt-and-pepper.",
            "noise digital sensor static grit",
            vec![
                P::number("amount", "Amount", 0.0, 1.0, 0.15),
                P::choice("kind", "Kind", &["gaussian", "uniform", "salt_pepper"]),
                P::boolean("mono", "Monochrome", true),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "dust",
            "Dust & Scratches",
            C,
            "Specks of dust and fine vertical scratches, as on an old print or projected reel.",
            "dust scratches old damaged vintage film reel",
            vec![
                P::number("density", "Dust", 0.0, 1.0, 0.3),
                P::number("scratches", "Scratches", 0.0, 1.0, 0.3),
                px(P::number("size", "Size", 0.5, 6.0, 1.5)),
                seed(),
            ],
        )
        .reach(0.0, &[("size", 3.0)])
        .seeded(),
    ]
}

fn generate() -> Vec<GenesisSpec> {
    use Category::Generate as C;
    vec![
        GenesisSpec::new(
            "color_fill",
            "Color Fill",
            C,
            "A flat colour, to blend over the image.",
            "fill color wash tint overlay",
            vec![P::color("color", "Color", [0.95, 0.45, 0.2])],
        ),
        GenesisSpec::new(
            "gradient_fill",
            "Gradient Fill",
            C,
            "A linear gradient across the frame, to blend over the image.",
            "gradient overlay sky sunset wash",
            vec![
                P::color("start", "Start color", [0.12, 0.0, 0.35]),
                P::color("end", "End color", [1.0, 0.5, 0.2]),
                deg(P::number("angle", "Angle", 0.0, 360.0, 90.0)),
            ],
        ),
        GenesisSpec::new(
            "clouds",
            "Clouds",
            C,
            "Soft fractal noise between two colours.",
            "clouds noise fog smoke texture fractal",
            vec![
                px(P::number("scale", "Scale", 4.0, 2000.0, 220.0)).log(),
                P::int("octaves", "Detail", 1, 8, 5),
                P::number("contrast", "Contrast", 0.0, 3.0, 1.0),
                P::color("dark", "Dark color", [0.0, 0.0, 0.0]),
                P::color("light", "Light color", [1.0, 1.0, 1.0]),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "stripes",
            "Stripes",
            C,
            "Parallel bands at any angle, for overlays and screen patterns.",
            "stripes lines pattern bands",
            vec![
                px(P::number("period", "Period", 2.0, 400.0, 24.0)).log(),
                deg(P::number("angle", "Angle", 0.0, 180.0, 0.0)),
                P::number("duty", "Width", 0.0, 1.0, 0.5),
                P::number("softness", "Softness", 0.0, 1.0, 0.1),
                P::color("color", "Color", [1.0, 1.0, 1.0]),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::{ParamKind, valid_key};

    #[test]
    fn every_spec_is_well_formed() {
        let mut seen = std::collections::BTreeSet::new();
        for s in catalog().all() {
            assert!(seen.insert(s.op.clone()), "duplicate op {}", s.op);
            assert!(valid_key(&s.op), "bad op id {}", s.op);
            let mut keys = std::collections::BTreeSet::new();
            for p in &s.params {
                assert!(valid_key(&p.key), "{}: bad key {}", s.op, p.key);
                assert!(keys.insert(p.key.clone()), "{}: duplicate key {}", s.op, p.key);
                match &p.kind {
                    ParamKind::Number { min, max, default, .. } => assert!(min <= default && default <= max, "{}.{}", s.op, p.key),
                    ParamKind::Int { min, max, default, .. } => assert!(min <= default && default <= max, "{}.{}", s.op, p.key),
                    ParamKind::Choice { options, default } => assert!(options.contains(default)),
                    _ => {}
                }
            }
            for (k, _) in &s.reach.terms {
                assert!(s.param(k).is_some(), "{}: reach names unknown key {k}", s.op);
            }
        }
        assert!(catalog().all().len() >= 60, "the foundation stays rich");
    }
}
