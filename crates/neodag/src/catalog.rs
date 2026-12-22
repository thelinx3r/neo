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
    /// Paper, ink and the print shop: spot inks, ink spread, paper stock, borders.
    Print,
    /// What a lens does: blur, glow, vignetting, fringing, distortion.
    Optics,
    /// Moves pixels: warps, ripples, glass, facets, polar mapping and symmetry.
    Distort,
    /// Works on the picture's subject: stickers, torn paper, drawn lines, new backgrounds, shadows
    /// and light around it. Whoever renders these finds the subject first.
    Cutout,
    /// Signal damage: channel shifts, sorting, slicing, compression, scan errors.
    Glitch,
    /// Grain, noise, dust and scratches.
    Film,
    /// Pattern and colour sources, meant to be blended over the image.
    Generate,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::Light,
        Category::Color,
        Category::Stylize,
        Category::Print,
        Category::Optics,
        Category::Distort,
        Category::Cutout,
        Category::Glitch,
        Category::Film,
        Category::Generate,
    ];

    /// The label shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Category::Light => "Light",
            Category::Color => "Color",
            Category::Stylize => "Stylize",
            Category::Print => "Print",
            Category::Optics => "Optics",
            Category::Distort => "Distort",
            Category::Cutout => "Cut-out",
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
            Category::Distort => 3,
            Category::Generate => 3,
            // What stands in front of the background is cut out of the finished picture; signal
            // damage, grain and paper then cover the whole collage.
            Category::Cutout => 4,
            Category::Glitch => 5,
            Category::Film => 6,
            // Paper, ink spread and borders belong to the print, so they come last.
            Category::Print => 7,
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
    /// Words the library search matches on.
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
        let mut specs = Vec::with_capacity(100);
        specs.extend(light());
        specs.extend(color());
        specs.extend(stylize());
        specs.extend(print());
        specs.extend(optics());
        specs.extend(distort());
        specs.extend(cutout());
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
        GenesisSpec::new(
            "middle_tone",
            "Middle Tone",
            C,
            "Moves the middle tones of an evenly lit picture to where you want them; black and white stay where they are.",
            "middle tone midtone brightness key low high mood",
            vec![
                P::number("strength", "Strength", 0.0, 1.0, 1.0),
                P::number("middle", "Middle tone", 0.1, 0.9, 0.36).help("Where the middle tone lands: higher is brighter"),
            ],
        ),
        GenesisSpec::new(
            "auto_tone",
            "Auto Balance",
            C,
            "Finds the picture's own darkest, middle and lightest tones and sets them where they belong, so whatever follows works as well on a dim room as on a bright beach.",
            "auto balance normalize exposure level even adaptive brightness correct",
            vec![
                P::number("strength", "Strength", 0.0, 1.0, 1.0),
                P::number("middle", "Middle tone", 0.1, 0.9, 0.46).help("Where the picture's middle tone lands: higher is brighter"),
                P::number("local", "Even out areas", 0.0, 1.0, 0.0).help("Opens dark areas and holds bright ones"),
                P::number("cast", "Neutral color", 0.0, 1.0, 0.0).help("Removes an overall color cast"),
            ],
        )
        .full_frame(),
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
            "Scales colorfulness evenly, measured in a perceptual color space so lightness holds.",
            "saturation colorful vivid muted desaturated washed",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.25).help("-1 removes all color, +1 doubles it")],
        ),
        GenesisSpec::new(
            "vibrance",
            "Vibrance",
            C,
            "Boosts quiet colors more than loud ones, sparing what is already saturated.",
            "vibrance vivid colorful natural",
            vec![P::number("amount", "Amount", -1.0, 1.0, 0.4)],
        ),
        GenesisSpec::new(
            "hue_shift",
            "Hue Shift",
            C,
            "Rotates every hue around the color wheel at constant lightness.",
            "hue shift rotate psychedelic surreal alien",
            vec![deg(P::number("degrees", "Angle", -180.0, 180.0, 30.0))],
        ),
        GenesisSpec::new(
            "hue_band",
            "Hue Band",
            C,
            "Moves the hue, saturation and lightness of one band of colors only.",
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
            "Per-channel color wheels for shadows (lift), midtones (gamma) and highlights (gain).",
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
            "Per-channel black level, white level and gamma: the building block of cross-processed and faded film color.",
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
            "Replaces each tone with a color from a three-stop gradient.",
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
            "Black and white from a custom mix of the color channels.",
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
            "Keeps one band of hues in color and turns everything else gray.",
            "color splash selective accent isolate",
            vec![
                deg(P::number("hue", "Kept hue", 0.0, 360.0, 0.0)),
                deg(P::number("width", "Width", 5.0, 180.0, 30.0)),
                deg(P::number("softness", "Softness", 0.0, 90.0, 15.0)),
            ],
        ),
        GenesisSpec::new(
            "ramp",
            "Color Ramp",
            C,
            "Maps tones onto five colors, smoothly or cut into flat poster bands.",
            "ramp gradient palette poster bands posterize screenprint thermal heatmap",
            vec![
                P::color("c1", "Shadows", [0.04, 0.02, 0.12]),
                P::color("c2", "Dark tones", [0.32, 0.05, 0.42]),
                P::color("c3", "Middle tones", [0.92, 0.22, 0.38]),
                P::color("c4", "Light tones", [1.0, 0.62, 0.22]),
                P::color("c5", "Highlights", [1.0, 0.96, 0.78]),
                P::int("steps", "Bands", 0, 16, 0).help("0 keeps the ramp smooth; 2 to 16 cuts it into flat bands of color"),
                P::number("softness", "Band softness", 0.0, 1.0, 0.08).help("How much of each band blends into the next"),
                P::number("contrast", "Contrast", -1.0, 1.0, 0.0).help("Spreads the middle tones over more of the ramp"),
                P::number("shift", "Shift", -0.5, 0.5, 0.0).help("Moves every tone up or down the ramp"),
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
        GenesisSpec::new(
            "film_response",
            "Film Response",
            C,
            "Answers light the way film does: a soft toe and shoulder, and color made of dye, so rich colors turn deeper instead of brighter.",
            "film response analog curve density dye subtractive rich deep cinematic toe shoulder",
            vec![
                P::number("contrast", "Contrast", 0.0, 1.0, 0.5),
                P::number("toe", "Lifted blacks", 0.0, 0.4, 0.04),
                P::number("shoulder", "Soft highlights", 0.0, 1.0, 0.5),
                P::number("density", "Color density", -1.0, 1.0, 0.35).help("Higher makes colors richer and deeper, lower thins them"),
                P::number("crosstalk", "Layer bleed", 0.0, 1.0, 0.2).help("How much the film's color layers share"),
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
            "threshold black white stencil photocopy",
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
                P::boolean("luma_only", "Brightness only", false).help("Keeps the colors and posterizes only the brightness"),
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
            vec![
                px(P::number("cell", "Cell size", 1.0, 128.0, 12.0)),
                P::choice("shape", "Shape", &["square", "dots"]),
                P::number("gap", "Gap", 0.0, 0.9, 0.0).help("Dark space between cells: a mosaic's grout or the black of an LED wall"),
            ],
        )
        .reach(0.0, &[("cell", 1.0)]),
        GenesisSpec::new(
            "edge_detect",
            "Edges",
            C,
            "Finds edges: as a glow, as ink lines on paper, or as colored neon on black.",
            "edges outline sketch ink neon lines",
            vec![
                P::number("strength", "Strength", 0.0, 4.0, 1.5),
                P::choice("mode", "Mode", &["glow", "ink", "neon"]),
                px(P::number("smooth", "Smoothing", 0.0, 20.0, 0.0))
                    .help("Softens the picture first, so only contours this size and larger are found"),
            ],
        )
        .reach(2.0, &[("smooth", 3.0)]),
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
            "surface_blur",
            "Flatten",
            C,
            "Smooths surfaces into clean areas of color while keeping their edges crisp: the first step of posters, cut paper and paint.",
            "flatten smooth simplify edge-preserving surface denoise cartoon poster",
            vec![
                px(P::number("radius", "Radius", 0.0, 60.0, 8.0)),
                P::number("tolerance", "Edge tolerance", 0.01, 0.5, 0.1).help("Steps in brightness larger than this are kept as edges"),
            ],
        )
        .reach(1.0, &[("radius", 2.0)]),
        GenesisSpec::new(
            "contours",
            "Contour Lines",
            C,
            "Draws lines of equal brightness, like the contours of a map: on paper, over the picture, as bands, or glowing on black.",
            "contour lines topographic map isolines relief engraving",
            vec![
                P::int("levels", "Levels", 2, 64, 14),
                px(P::number("smooth", "Smoothing", 0.0, 40.0, 4.0))
                    .help("Simplifies the picture first, so lines follow forms rather than texture"),
                px(P::number("width", "Line width", 0.2, 12.0, 1.2)),
                P::int("major", "Heavier every", 0, 10, 5).help("Every Nth line is drawn twice as heavy; 0 draws every line alike"),
                P::choice("fill", "Background", &["paper", "picture", "bands", "dark"]),
                P::choice("lines", "Line color", &["ink", "picture"]),
                P::color("ink", "Ink", [0.12, 0.1, 0.09]),
                P::color("paper", "Paper", [0.96, 0.94, 0.88]),
            ],
        )
        .reach(2.0, &[("smooth", 3.0)]),
        GenesisSpec::new(
            "cells",
            "Cell Mosaic",
            C,
            "Rebuilds the picture from irregular cells, each one color: mosaic tiles with grout, leaded glass, or cut crystal facets.",
            "cells mosaic stained glass leaded crystal crystallize facets voronoi shards",
            vec![
                px(P::number("cell", "Cell size", 4.0, 300.0, 36.0)).log(),
                P::choice("style", "Style", &["mosaic", "glass", "facets"]).help(
                    "Mosaic: flat tiles. Glass: glowing panes with dark leading. Facets: each cell catches the light at its own angle",
                ),
                P::number("jitter", "Irregularity", 0.0, 1.0, 0.85),
                px(P::number("line", "Line width", 0.0, 20.0, 2.0)),
                P::color("line_color", "Line color", [0.9, 0.88, 0.84]),
                P::number("bevel", "Relief", 0.0, 1.0, 0.4),
                P::number("vivid", "Vividness", 0.0, 1.0, 0.2).help("Richer color in every cell"),
                seed(),
            ],
        )
        .reach(2.0, &[("cell", 2.0), ("line", 1.0)])
        .seeded(),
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
        GenesisSpec::new(
            "hatching",
            "Pen Hatching",
            C,
            "Pen hatching: layers of parallel strokes at different angles build up the darker tones.",
            "hatching crosshatch pen ink drawing engraving etching illustration",
            vec![
                px(P::number("spacing", "Line spacing", 2.0, 32.0, 6.0)),
                P::int("layers", "Layers", 1, 4, 3).help("Each layer adds strokes at a new angle for darker tones"),
                deg(P::number("angle", "Angle", 0.0, 180.0, 45.0)),
                P::number("weight", "Line weight", 0.05, 1.0, 0.35),
                P::number("wobble", "Hand wobble", 0.0, 1.0, 0.3),
                P::number("color", "Source color", 0.0, 1.0, 0.0)
                    .help("0 draws in ink only; 1 tints the drawing with the picture's colors"),
                P::color("ink", "Ink", [0.08, 0.07, 0.09]),
                P::color("paper", "Paper", [0.97, 0.95, 0.9]),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "stipple",
            "Stipple Dots",
            C,
            "Draws the picture with dots: sparse ink stippling for light tones, dense for dark, or overlapping color dots.",
            "stipple stippling dots pointillism pointillist dotwork engraving",
            vec![
                px(P::number("dot", "Dot size", 1.0, 32.0, 3.0)),
                P::choice("style", "Style", &["ink", "color"])
                    .help("Ink places black dots by tone; color paints every dot in the picture's color"),
                P::number("jitter", "Jitter", 0.0, 1.0, 0.85),
                P::number("contrast", "Contrast", 0.25, 3.0, 1.5),
                P::color("ink", "Ink", [0.07, 0.06, 0.08]),
                P::color("paper", "Paper", [0.97, 0.95, 0.9]),
                seed(),
            ],
        )
        .reach(1.0, &[("dot", 3.5)])
        .seeded(),
        GenesisSpec::new(
            "ascii",
            "Character Mosaic",
            C,
            "Rebuilds the picture from text characters whose density follows the brightness of each cell.",
            "ascii text characters terminal typewriter letters code typed",
            vec![
                px(P::number("cell", "Character width", 4.0, 48.0, 9.0)),
                P::choice("charset", "Characters", &["classic", "blocks", "binary"]),
                P::choice("palette", "Colors", &["source", "mono", "green", "amber", "ink"]),
                P::number("contrast", "Contrast", 0.25, 3.0, 1.3),
                P::boolean("invert", "Invert density", false),
                seed(),
            ],
        )
        .reach(1.0, &[("cell", 1.5)])
        .seeded(),
        GenesisSpec::new(
            "sketch",
            "Pencil Sketch",
            C,
            "A graphite drawing: edges come out as pencil lines and shading as soft directional strokes.",
            "sketch pencil graphite charcoal drawing drawn shading",
            vec![
                px(P::number("radius", "Line width", 1.0, 30.0, 6.0)),
                P::number("strength", "Darkness", 0.0, 2.0, 1.0),
                P::number("strokes", "Shading strokes", 0.0, 1.0, 0.45),
                deg(P::number("angle", "Stroke angle", 0.0, 180.0, 35.0)),
                P::number("color", "Source color", 0.0, 1.0, 0.0),
                seed(),
            ],
        )
        .reach(1.0, &[("radius", 3.0)])
        .seeded(),
        GenesisSpec::new(
            "chrome",
            "Liquid Chrome",
            C,
            "Turns the picture into polished liquid metal: tones fold into bands of reflection over embossed relief.",
            "chrome metal metallic liquid mercury silver steel reflective polished",
            vec![
                P::number("bands", "Reflections", 0.5, 8.0, 2.5),
                P::number("relief", "Relief", 0.0, 1.0, 0.6),
                px(P::number("smooth", "Smoothness", 0.0, 24.0, 3.0)),
                deg(P::number("phase", "Phase", 0.0, 360.0, 0.0)),
                P::color("tint", "Metal tint", [0.84, 0.89, 0.96]),
            ],
        )
        .reach(2.0, &[("smooth", 3.0)]),
        GenesisSpec::new(
            "holo_foil",
            "Holo Foil",
            C,
            "An iridescent foil finish: color cycles through the spectrum with tone, relief and position, like a hologram sticker.",
            "holographic holo iridescent foil rainbow pearlescent oil slick prismatic",
            vec![
                P::number("frequency", "Bands", 0.25, 8.0, 2.0),
                deg(P::number("shift", "Hue shift", 0.0, 360.0, 0.0)),
                deg(P::number("angle", "Sheen angle", 0.0, 360.0, 30.0)),
                P::number("sheen", "Sheen sweep", 0.0, 2.0, 0.6),
                P::number("relief", "Relief", 0.0, 1.0, 0.4),
                px(P::number("smooth", "Smoothness", 0.0, 24.0, 2.0)),
                P::number("strength", "Strength", 0.0, 1.0, 0.85),
            ],
        )
        .reach(2.0, &[("smooth", 3.0)]),
        GenesisSpec::new(
            "line_field",
            "Line Field",
            C,
            "Redraws the picture with lines alone: stacked ridges that rise over light areas, waves that ripple harder in the shadows, or rings and spirals that swell around a center.",
            "lines op art ridges waves rings spiral moire concentric engraved signal plot",
            vec![
                P::choice("style", "Style", &["ridges", "relief", "waves", "rings", "spiral"]).help(
                    "Ridges: a stack of lines lifted by the light, front ones hiding those behind. Relief: engraved parallel lines bowed by the light. Waves: rippling lines. Rings and spiral: around a center",
                ),
                px(P::number("spacing", "Line spacing", 2.0, 80.0, 9.0)).log(),
                P::number("weight", "Line weight", 0.0, 1.0, 0.45),
                P::number("response", "Tone response", 0.0, 1.0, 0.8).help("How much darker areas thicken the lines (1: the lines carry the tones)"),
                px(P::number("lift", "Displacement", 0.0, 300.0, 40.0)).help("How far the picture's tones push the lines"),
                px(P::number("wavelength", "Wavelength", 4.0, 400.0, 36.0)).log().help("Length of one ripple (waves)"),
                P::number("noise", "Signal noise", 0.0, 1.0, 0.0).help("Jagged, signal-like ridges (ridges)"),
                deg(P::number("angle", "Angle", 0.0, 180.0, 0.0)),
                P::int("arms", "Spiral arms", 1, 24, 1),
                P::number("center_x", "Center X", 0.0, 1.0, 0.5),
                P::number("center_y", "Center Y", 0.0, 1.0, 0.5),
                px(P::number("smooth", "Smoothing", 0.0, 30.0, 2.0)).help("Simplifies the picture first, so lines follow forms rather than texture"),
                P::choice("lines", "Line color", &["ink", "picture"]),
                P::color("ink", "Ink", [0.95, 0.95, 0.93]),
                P::color("paper", "Background", [0.03, 0.03, 0.04]),
                seed(),
            ],
        )
        .reach(2.0, &[("lift", 2.0), ("spacing", 3.0), ("smooth", 3.0)])
        .seeded(),
        GenesisSpec::new(
            "flow",
            "Flow Strokes",
            C,
            "Strokes that follow the forms of the picture: engraved lines, woodcut gouges, or swirling paint pulled along every edge.",
            "flow strokes woodcut linocut engraving gouge swirl brush impasto painterly expressive",
            vec![
                P::choice("style", "Style", &["ink", "woodcut", "paint"])
                    .help("Ink: flowing pen strokes. Woodcut: bold gouges in a few cut levels. Paint: color pulled along the forms"),
                px(P::number("length", "Stroke length", 2.0, 60.0, 14.0)),
                px(P::number("spacing", "Stroke width", 0.8, 30.0, 3.0)).log(),
                px(P::number("smooth", "Follow forms", 1.0, 40.0, 6.0)).help("How broad the forms are that strokes follow: low traces every detail, high sweeps around big shapes"),
                P::number("contrast", "Contrast", 0.0, 1.0, 0.45),
                P::number("relief", "Relief", 0.0, 1.0, 0.5),
                deg(P::number("angle", "Calm angle", 0.0, 180.0, 45.0)).help("Stroke direction where the picture is flat"),
                P::color("ink", "Ink", [0.07, 0.06, 0.06]),
                P::color("paper", "Paper", [0.95, 0.93, 0.87]),
                seed(),
            ],
        )
        .reach(2.0, &[("length", 2.0), ("smooth", 3.0), ("spacing", 2.0)])
        .seeded(),
        GenesisSpec::new(
            "textile",
            "Textile",
            C,
            "Turns the picture into fabric: cross-stitch on even-weave cloth, a woven tapestry, a knit, or a canvas weave pressed into it.",
            "textile fabric cross stitch embroidery tapestry woven weave knit knitted yarn thread canvas linen craft",
            vec![
                P::choice("style", "Style", &["cross_stitch", "tapestry", "knit", "canvas"]),
                px(P::number("stitch", "Stitch size", 2.0, 80.0, 10.0)).log(),
                P::int("levels", "Thread shades", 0, 16, 8).help("Shades per color channel (0 keeps every color)"),
                P::number("relief", "Relief", 0.0, 1.0, 0.7),
                P::number("blank", "Leave light areas", 0.0, 1.0, 0.0).help("Cross-stitch: the lightest areas stay bare cloth"),
                P::color("fabric", "Cloth", [0.93, 0.91, 0.85]),
                seed(),
            ],
        )
        .reach(1.0, &[("stitch", 1.5)])
        .seeded(),
        GenesisSpec::new(
            "bleed",
            "Fiber Bleed",
            C,
            "Dark (or light) areas grow hair-fine fibers that creep along a flowing field, like ink soaking into felt or frost spreading over glass.",
            "bleed fibers hairy fuzzy ink soak spread mold frost creeping tendrils",
            vec![
                px(P::number("length", "Reach", 1.0, 120.0, 36.0)),
                P::number("density", "Density", 0.0, 1.0, 0.6),
                px(P::number("fibre", "Fiber size", 0.5, 12.0, 1.4)).log(),
                px(P::number("curl", "Curl", 4.0, 400.0, 60.0)).log().help("Size of the swirls the fibers follow"),
                P::choice("source", "Grows from", &["dark", "light"]),
                P::choice("colour", "Color", &["picture", "ink"]),
                P::color("ink", "Ink", [0.05, 0.12, 0.06]),
                seed(),
            ],
        )
        .reach(2.0, &[("length", 1.1)])
        .seeded(),
        GenesisSpec::new(
            "smooth_paint",
            "Smooth Paint",
            C,
            "Melts texture into clean dabs of paint that hug every form, while contours turn crisp and flowing.",
            "smooth paint painterly gouache anime illustration dabs clean flowing simplified brush soft",
            vec![
                px(P::number("radius", "Dab size", 1.0, 24.0, 7.0)),
                px(P::number("follow", "Follow forms", 0.6, 24.0, 5.0)).help("How broad the forms are that the dabs follow"),
                P::number("crisp", "Crispness", 0.0, 1.0, 0.6),
                P::int("passes", "Coats", 1, 4, 2),
            ],
        )
        .reach(12.0, &[("radius", 8.0), ("follow", 12.0)]),
        GenesisSpec::new(
            "line_art",
            "Line Art",
            C,
            "Draws the picture in ink: smooth, tapering lines along every contour and solid blacks in the shadows.",
            "line art ink drawing lines contour outline comic manga pen brush illustration sketch",
            vec![
                px(P::number("width", "Line width", 0.4, 12.0, 1.6)),
                P::number("detail", "Detail", 0.0, 1.0, 0.45),
                P::number("blacks", "Solid blacks", 0.0, 1.0, 0.45).help("How much of the shadows fills with ink; at 0 only lines remain"),
                P::number("softness", "Softness", 0.0, 1.0, 0.15).help("From hard ink to soft charcoal"),
                px(P::number("flow", "Flow", 0.0, 24.0, 5.0)).help("Joins broken pieces into long lines"),
                P::number("even", "Even light", 0.0, 1.0, 0.5).help("Draws dark areas as fully as bright ones"),
                P::choice("on", "Drawn on", &["paper", "picture"]),
                P::color("ink", "Ink", [0.07, 0.06, 0.08]),
                P::color("paper", "Paper", [0.96, 0.94, 0.89]),
            ],
        )
        .reach(190.0, &[("width", 14.0), ("flow", 2.0)]),
        GenesisSpec::new(
            "brushwork",
            "Brushwork",
            C,
            "Paints the picture stroke by stroke: broad strokes first and finer ones where there is detail, in oil, gouache, pastel, colored pencil, palette knife or embroidery thread.",
            "brushwork painting oil gouache pastel chalk pencil crayon palette knife impasto strokes brush embroidery thread impressionist canvas",
            vec![
                P::choice("medium", "Medium", &["oil", "knife", "gouache", "pastel", "pencil", "thread"]),
                px(P::number("size", "Brush size", 2.0, 120.0, 26.0)).log(),
                P::int("layers", "Layers", 1, 5, 3).help("Each layer uses a brush half as wide, only where there is detail"),
                P::number("length", "Stroke length", 1.0, 20.0, 5.0).help("As a multiple of the brush's width"),
                P::number("detail", "Detail", 0.0, 1.0, 0.6),
                P::number("variation", "Color variation", 0.0, 1.0, 0.35).help("How much each stroke's color wanders, as mixed by hand"),
                P::number("relief", "Paint thickness", 0.0, 1.0, 0.6),
                px(P::number("follow", "Follow forms", 0.8, 40.0, 8.0)).help("Low traces every detail, high sweeps around big shapes"),
                deg(P::number("angle", "Calm angle", 0.0, 180.0, 40.0)).help("Stroke direction where the picture is flat"),
                P::number("bare", "Bare paper", 0.0, 1.0, 0.0).help("Leaves the lightest areas unpainted"),
                P::number("pressure", "Pressure", 0.0, 1.0, 0.5).help("Pastel and pencil: light only marks the paper's tooth, hard fills it"),
                P::color("ground", "Paper or cloth", [0.95, 0.93, 0.88]).help("Shows between strokes of pastel, pencil and thread"),
                seed(),
            ],
        )
        .reach(20.0, &[("size", 16.0), ("follow", 3.0)])
        .seeded(),
        GenesisSpec::new(
            "watercolour",
            "Watercolor",
            C,
            "Paints in transparent washes on white paper: colors pool and dry with dark edges, pigment settles into the grain, wet passages bleed and highlights stay bare.",
            "watercolor watercolor aquarelle wash washes pigment bleed wet paper loose granulation splatter painted",
            vec![
                px(P::number("wash", "Wash size", 1.0, 24.0, 7.0)).help("How far the picture simplifies into pools"),
                P::number("wet", "Wetness", 0.0, 1.0, 0.5).help("How much colors run into each other"),
                P::number("edges", "Dried edges", 0.0, 1.0, 0.6),
                P::number("pigment", "Pigment drift", 0.0, 1.0, 0.45),
                P::number("granulation", "Granulation", 0.0, 1.0, 0.4).help("Pigment settling into the paper's tooth"),
                P::number("light", "Thinness", 0.0, 1.0, 0.45).help("Thinner paint, with more white paper showing"),
                P::number("margin", "Loose margin", 0.0, 0.3, 0.0).unit(Unit::Percent).help("How far the painting stops short of the sheet's edges"),
                P::number("splatter", "Splatter", 0.0, 1.0, 0.0),
                P::number("splatter_size", "Splatter size", 0.3, 4.0, 1.0).log(),
                P::color("paper", "Paper", [0.985, 0.975, 0.945]),
                seed(),
            ],
        )
        .reach(40.0, &[("wash", 30.0)])
        .seeded(),
    ]
}

fn print() -> Vec<GenesisSpec> {
    use Category::Print as C;
    vec![
        GenesisSpec::new(
            "paper_cut",
            "Paper Cut-Out",
            C,
            "Rebuilds the picture from layers of cut paper stacked by brightness, each casting a soft shadow on the layers below.",
            "paper cut cutout layers collage craft shadow depth diorama",
            vec![
                P::int("layers", "Layers", 2, 12, 5),
                px(P::number("smooth", "Simplify", 0.0, 40.0, 6.0)).help("Rounds the shapes off, so each layer is cut in clean curves"),
                px(P::number("depth", "Shadow length", 0.0, 60.0, 10.0)),
                deg(P::number("angle", "Shadow direction", 0.0, 360.0, 45.0)),
                P::number("softness", "Shadow softness", 0.0, 1.0, 0.5),
                P::number("shadow", "Shadow strength", 0.0, 1.0, 0.55),
                P::color("back", "Deepest layer", [0.1, 0.12, 0.24]),
                P::color("front", "Top layer", [0.98, 0.93, 0.8]),
                P::number("tint", "Picture color", 0.0, 1.0, 0.0).help("0 cuts every layer from the two paper colors; 1 takes each layer's color from the picture"),
            ],
        )
        .reach(6.0, &[("smooth", 3.0), ("depth", 2.5)]),
        GenesisSpec::new(
            "spot_inks",
            "Spot Inks",
            C,
            "Separates the picture into two spot inks and prints them slightly out of register, with grainy coverage.",
            "spot ink two-color duplicator zine misregistration fluorescent print",
            vec![
                P::color("ink_a", "First ink", [0.98, 0.27, 0.55]),
                P::color("ink_b", "Second ink", [0.1, 0.36, 0.78]),
                P::number("density", "Ink density", 0.25, 1.5, 1.0),
                px(P::number("offset", "Misregistration", 0.0, 24.0, 3.0)),
                deg(P::number("angle", "Offset angle", 0.0, 360.0, 30.0)),
                P::number("grain", "Grain", 0.0, 1.0, 0.5),
                px(P::number("grain_size", "Grain size", 0.5, 4.0, 1.1)),
                seed(),
            ],
        )
        .reach(1.0, &[("offset", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "ink_spread",
            "Ink Spread",
            C,
            "Ink soaks into the paper: dark strokes swell with feathered, fibrous edges and pool where they end.",
            "ink bleed spread blot soak watercolor wet absorbent paper feather",
            vec![
                px(P::number("spread", "Spread", 0.0, 24.0, 3.0)),
                P::number("roughness", "Fibers", 0.0, 1.0, 0.5),
                P::number("pooling", "Edge pooling", 0.0, 1.0, 0.3),
                seed(),
            ],
        )
        .reach(1.0, &[("spread", 3.0)])
        .seeded(),
        GenesisSpec::new(
            "paper",
            "Paper Stock",
            C,
            "Prints the picture on paper: its color, tooth, fibers and creases, lit from one side.",
            "paper texture print fibers tooth creased crumpled kraft newsprint cardstock",
            vec![
                P::choice("stock", "Stock", &["cold_press", "smooth", "newsprint", "kraft", "rough"]),
                P::color("tone", "Paper color", [0.96, 0.94, 0.89]),
                P::number("texture", "Texture", 0.0, 1.0, 0.5),
                P::number("fibres", "Fibers", 0.0, 3.0, 0.4),
                P::number("creases", "Creases", 0.0, 1.0, 0.0),
                px(P::number("scale", "Scale", 0.5, 8.0, 1.5)).log(),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "border",
            "Print Border",
            C,
            "Frames the picture as a print: an instant-photo mount, a plain margin, rounded corners, a film strip, a torn, deckled or hand-brushed edge, an arched window, a perforated postage stamp, a margin with a fine inner line, a cinema screen's black bars, or cloth stretched in a wooden embroidery hoop.",
            "border frame mount margin instant snapshot torn deckle filmstrip edge emulsion brushed arch window stamp postage perforated keyline letterbox widescreen cinema hoop embroidery oval round",
            vec![
                P::choice("style", "Style", &["instant", "margin", "rounded", "film_strip", "torn", "deckle", "emulsion", "arch", "stamp", "keyline", "letterbox", "hoop"]),
                P::number("size", "Size", 0.0, 0.25, 0.05).unit(Unit::Percent).help("Border width as a share of the picture's shorter side"),
                P::color("color", "Border color", [0.95, 0.94, 0.9]),
                P::number("roughness", "Edge roughness", 0.0, 1.0, 0.5),
                P::number("shadow", "Edge shadow", 0.0, 1.0, 0.35),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "cracks",
            "Cracks & Peeling",
            C,
            "Ages the surface: the fine craquelure of old varnish, a poster peeling off a wall in flakes, or dry earth split into plates.",
            "cracks crackle craquelure aged old varnish peeling peeled flaking weathered worn wall dry earth fresco",
            vec![
                P::choice("style", "Style", &["craquelure", "peeling", "dry_earth"]),
                px(P::number("cell", "Plate size", 4.0, 400.0, 46.0)).log(),
                px(P::number("width", "Crack width", 0.0, 16.0, 1.2)),
                P::number("depth", "Depth", 0.0, 1.0, 0.6),
                P::number("peel", "Peeled", 0.0, 1.0, 0.45).help("Peeling: how much of the surface has come away"),
                P::number("roughness", "Roughness", 0.0, 1.0, 0.6),
                P::color("under", "Beneath", [0.88, 0.86, 0.8]),
                seed(),
            ],
        )
        .reach(1.0, &[("cell", 3.0), ("width", 2.0)])
        .seeded(),
        GenesisSpec::new(
            "print_wall",
            "Wall of Prints",
            C,
            "Pins the picture up as a wall of overlapping instant prints, each showing its own part, a little turned and each developed a little differently.",
            "wall prints collage instant snapshots photos grid pinned board memories scrapbook joiner",
            vec![
                px(P::number("size", "Print size", 60.0, 600.0, 230.0)).log(),
                P::number("turn", "Turn", 0.0, 1.0, 0.45),
                P::number("frame", "Frame", 0.0, 0.3, 0.06).unit(Unit::Percent),
                P::number("variation", "Variation", 0.0, 1.0, 0.5).help("How differently each print was developed"),
                P::number("shadow", "Shadow", 0.0, 1.0, 0.7),
                P::color("card", "Card", [0.96, 0.95, 0.92]),
                P::color("wall", "Wall", [0.30, 0.24, 0.20]),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "torn_strips",
            "Torn Strips",
            C,
            "Tears the picture into strips and lays them back a little out of place, with white torn edges and shadows. Every other strip can be printed another way.",
            "torn strips tear ripped paper collage split layered scrap mixed media",
            vec![
                px(P::number("size", "Strip size", 30.0, 900.0, 260.0)).log(),
                deg(P::number("angle", "Angle", -90.0, 90.0, -12.0)),
                px(P::number("shift", "Shift", 0.0, 200.0, 28.0)),
                px(P::number("tear", "Torn edge", 0.5, 40.0, 9.0)),
                P::number("shadow", "Shadow", 0.0, 1.0, 0.6),
                P::choice("other", "Every other strip", &["same", "mono", "duotone", "negative"]),
                P::color("dark", "Dark ink", [0.10, 0.08, 0.25]).help("For duotone strips"),
                P::color("light", "Light ink", [0.98, 0.86, 0.72]).help("For duotone strips"),
                seed(),
            ],
        )
        .reach(4.0, &[("shift", 1.0)])
        .seeded(),
    ]
}

fn distort() -> Vec<GenesisSpec> {
    use Category::Distort as C;
    let orient = || P::choice("orientation", "Orientation", &["horizontal", "vertical"]);
    let center = || [P::number("center_x", "Center X", 0.0, 1.0, 0.5), P::number("center_y", "Center Y", 0.0, 1.0, 0.5)];
    let [cx, cy] = center();
    let [cx2, cy2] = center();
    let [cx3, cy3] = center();
    let [cx4, cy4] = center();
    vec![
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
            "Folds the frame into mirrored wedges around a center.",
            "kaleidoscope mandala symmetry psychedelic trippy",
            vec![
                P::int("segments", "Segments", 2, 16, 6),
                deg(P::number("angle", "Angle", 0.0, 360.0, 0.0)),
                P::number("center_x", "Center X", 0.0, 1.0, 0.5),
                P::number("center_y", "Center Y", 0.0, 1.0, 0.5),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "water_rings",
            "Water Rings",
            C,
            "Rings of ripples spread from a point, as from a drop falling into water.",
            "ripple water drop rings pond concentric wave liquid",
            vec![
                px(P::number("amplitude", "Amplitude", 0.0, 60.0, 6.0)),
                px(P::number("wavelength", "Wavelength", 4.0, 400.0, 40.0)).log(),
                P::number("damping", "Fade with distance", 0.0, 1.0, 0.5),
                deg(P::number("phase", "Phase", 0.0, 360.0, 0.0)),
                cx,
                cy,
            ],
        )
        .reach(1.0, &[("amplitude", 1.0)]),
        GenesisSpec::new(
            "fluted_glass",
            "Fluted Glass",
            C,
            "Looks through fluted glass: every rib refracts its own narrow, shifted copy of the picture.",
            "reeded fluted ribbed glass shower window refraction lines",
            vec![
                px(P::number("width", "Rib width", 4.0, 160.0, 24.0)).log(),
                px(P::number("strength", "Refraction", 0.0, 80.0, 12.0)),
                deg(P::number("angle", "Angle", 0.0, 180.0, 0.0)),
                px(P::number("blur", "Frosting", 0.0, 16.0, 1.5)),
                P::number("highlight", "Rib highlight", 0.0, 1.0, 0.25),
            ],
        )
        .reach(1.0, &[("strength", 1.0), ("blur", 3.0)]),
        GenesisSpec::new(
            "prism",
            "Crystal Facets",
            C,
            "Breaks the picture into cut-crystal facets, each refracting it a little differently, with rainbow edges.",
            "prism crystal facets refraction rainbow dispersion gem shattered glass",
            vec![
                px(P::number("cell", "Facet size", 8.0, 400.0, 80.0)).log(),
                px(P::number("offset", "Refraction", 0.0, 80.0, 14.0)),
                px(P::number("dispersion", "Dispersion", 0.0, 30.0, 4.0)),
                P::number("shading", "Facet shading", 0.0, 1.0, 0.35),
                seed(),
            ],
        )
        .reach(1.0, &[("offset", 1.0), ("dispersion", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "diffuse",
            "Pixel Diffuse",
            C,
            "Each pixel trades places with a random neighbor within a radius: frosted, diffused, dissolving.",
            "scatter diffuse spread frosted dissolve jitter sand spray",
            vec![
                px(P::number("radius", "Radius", 0.0, 60.0, 6.0)),
                P::choice("direction", "Direction", &["all", "horizontal", "vertical"]),
                seed(),
            ],
        )
        .reach(1.0, &[("radius", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "tiles",
            "Glass Tiles",
            C,
            "Rebuilds the picture as tiles or glass blocks, each lensing its own patch, with bevels and grout.",
            "tiles mosaic glass blocks cubes cubify grid bevel",
            vec![
                px(P::number("cell", "Tile size", 4.0, 200.0, 32.0)).log(),
                P::choice("layout", "Layout", &["square", "brick", "diamond"]),
                P::number("lens", "Lens", -1.0, 1.0, 0.4).help("Positive magnifies each tile's center, negative shrinks it"),
                P::number("bevel", "Bevel", 0.0, 1.0, 0.5),
                px(P::number("grout", "Grout", 0.0, 8.0, 1.0)),
                P::number("jitter", "Jitter", 0.0, 1.0, 0.0),
                seed(),
            ],
        )
        .reach(1.0, &[("cell", 2.0)])
        .seeded(),
        GenesisSpec::new(
            "vortex",
            "Vortex",
            C,
            "Twists the picture around a point, strongest at the center and fading out at the edge of a circle.",
            "swirl twirl twist spiral vortex whirlpool",
            vec![
                deg(P::number("angle", "Angle", -1080.0, 1080.0, 240.0)),
                P::number("radius", "Radius", 0.05, 1.5, 0.6).help("As a share of half the frame's shorter side"),
                cx2,
                cy2,
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "pinch",
            "Pinch & Swell",
            C,
            "Pulls the picture in towards a point, or swells it out like a lens.",
            "pinch bulge spherize bubble fisheye squeeze",
            vec![
                P::number("amount", "Amount", -1.0, 1.0, 0.5).help("Positive pinches, negative bulges"),
                P::number("radius", "Radius", 0.05, 1.5, 0.7).help("As a share of half the frame's shorter side"),
                cx3,
                cy3,
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "polar_wrap",
            "Polar Wrap",
            C,
            "Wraps the picture around a point, so a horizon becomes a little planet, or unwraps a circle into a strip.",
            "polar planet tiny little world tunnel circular wrap",
            vec![
                P::choice("mode", "Mode", &["to_polar", "from_polar"]),
                deg(P::number("rotate", "Rotate", 0.0, 360.0, 90.0)),
                P::boolean("inside_out", "Inside out", false)
                    .help("Puts the top of the picture in the center: a tunnel instead of a planet"),
                P::boolean("seamless", "Seamless", false)
                    .help("Goes round the picture and back, mirrored, so its left and right edges never meet in a seam"),
                cx4,
                cy4,
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "disperse",
            "Dispersion",
            C,
            "The picture breaks into square particles that blow away along a direction, shrinking and fading as they fly, leaving holes and a trail of dust.",
            "dispersion disperse disintegrate particles shatter dust blow away scatter dissolve fragments",
            vec![
                px(P::number("distance", "Flight", 0.0, 600.0, 180.0)),
                deg(P::number("angle", "Direction", 0.0, 360.0, 0.0)),
                P::number("amount", "Amount", 0.0, 1.0, 0.6),
                P::number("start", "Break-up starts", 0.0, 1.0, 0.4).help("Where along the direction the picture starts to come apart"),
                px(P::number("particle", "Particle size", 1.0, 60.0, 6.0)).log(),
                P::number("scatter", "Scatter", 0.0, 1.0, 0.3),
                P::number("dust", "Dust", 0.0, 1.0, 0.5),
                P::choice("fill", "Behind", &["blur", "color", "picture"]).help("What shows where particles left: a blur of the picture, a color, or the picture itself"),
                P::color("color", "Color", [0.06, 0.06, 0.07]),
                seed(),
            ],
        )
        .reach(2.0, &[("distance", 2.0), ("particle", 6.0)])
        .seeded(),
        GenesisSpec::new(
            "wet_ground",
            "Wet Reflection",
            C,
            "Still water or a wet street: below a line, the scene lies mirrored, broken by ripples and fading with distance.",
            "wet reflection water mirror puddle rain street lake ripples flooded",
            vec![
                P::number("line", "Waterline", 0.2, 0.98, 0.68).help("How far down the picture the reflection starts"),
                P::number("strength", "Strength", 0.0, 1.0, 0.9),
                P::number("ripple", "Ripples", 0.0, 1.0, 0.45),
                P::number("smear", "Smear", 0.0, 1.0, 0.35),
                P::color("tint", "Water", [0.72, 0.84, 0.95]),
                seed(),
            ],
        )
        .full_frame()
        .seeded(),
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
            "Lateral color fringing: red and blue images scale apart towards the edges.",
            "chromatic aberration fringe lens cheap toy glitch",
            vec![
                px(P::number("amount", "Amount", -24.0, 24.0, 4.0)),
                P::number("falloff", "Falloff", 0.0, 3.0, 1.0).help("0 shifts evenly everywhere; higher keeps the center clean"),
            ],
        )
        .reach(0.0, &[("amount", 1.0)]),
        GenesisSpec::new(
            "lens_distortion",
            "Lens Distortion",
            C,
            "Barrel or pincushion distortion around the frame's center.",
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
            "Zoom or spin blur around a center point.",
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
        GenesisSpec::new(
            "star_glints",
            "Star Glints",
            C,
            "A star filter: bright points throw thin rays of light, from a two-point streak to an eight-point star.",
            "star glint sparkle streak flare twinkle shine glam",
            vec![
                P::number("threshold", "Threshold", 0.0, 1.0, 0.75),
                px(P::number("length", "Ray length", 2.0, 220.0, 40.0)).log(),
                P::int("points", "Points", 2, 8, 4),
                deg(P::number("angle", "Angle", 0.0, 180.0, 15.0)),
                P::number("intensity", "Intensity", 0.0, 3.0, 1.0),
                P::color("tint", "Tint", [1.0, 0.96, 0.9]),
            ],
        )
        .reach(20.0, &[("length", 1.0)]),
        GenesisSpec::new(
            "light_rays",
            "Light Rays",
            C,
            "Shafts of light streaming from a point: out of the picture's own bright areas, and through haze in the air.",
            "light rays god beams shafts sun volumetric haze streaming heavenly glow divine",
            vec![
                P::number("center_x", "Source X", -0.5, 1.5, 0.75),
                P::number("center_y", "Source Y", -0.5, 1.5, -0.1),
                P::number("length", "Length", 0.0, 1.0, 0.7),
                P::number("threshold", "Threshold", 0.0, 1.0, 0.55).help("How bright a part must be to throw light"),
                P::number("intensity", "Strength", 0.0, 3.0, 0.9),
                P::number("haze", "Haze", 0.0, 2.0, 0.5).help("Light caught by the air itself, whatever the picture"),
                P::number("streaks", "Streaks", 0.0, 1.0, 0.6),
                P::color("tint", "Tint", [1.0, 0.88, 0.68]),
                seed(),
            ],
        )
        .full_frame()
        .seeded(),
        GenesisSpec::new(
            "prism_light",
            "Prism Light",
            C,
            "A band of split white light crossing the picture, as a prism or a glass of water throws it.",
            "prism light rainbow spectrum refraction caustic crystal sunlight iridescent",
            vec![
                P::number("position", "Position", -1.0, 1.0, 0.0),
                deg(P::number("angle", "Angle", 0.0, 180.0, 118.0)),
                P::number("width", "Width", 0.02, 1.0, 0.09),
                P::number("intensity", "Strength", 0.0, 2.0, 0.7),
                P::number("bend", "Bend", 0.0, 1.0, 0.4),
                P::int("bands", "Bands", 1, 6, 2),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "cast_light",
            "Cast Light",
            C,
            "Sunlight shaped on its way in: window panes, blinds, palm fronds, leaves or rippling water, with everything else in soft shade.",
            "window light shadow panes blinds palm leaves foliage gobo sunlight water caustics dappled projected",
            vec![
                P::choice("kind", "Through", &["panes", "blinds", "palm", "leaves", "water"]),
                px(P::number("size", "Size", 60.0, 2000.0, 520.0)).log(),
                deg(P::number("angle", "Angle", -90.0, 90.0, -14.0)),
                P::number("slant", "Slant", -1.0, 1.0, 0.35),
                px(P::number("softness", "Softness", 0.0, 120.0, 12.0)),
                P::number("darkness", "Shade", 0.0, 1.0, 0.55),
                P::number("light", "Light", 0.0, 1.0, 0.45),
                P::number("center_x", "Center X", 0.0, 1.0, 0.5),
                P::number("center_y", "Center Y", 0.0, 1.0, 0.45),
                P::color("tint", "Light color", [1.0, 0.86, 0.62]),
                seed(),
            ],
        )
        .seeded(),
    ]
}

/// How a cut-out effect picks its colours.
fn harmony() -> P {
    P::choice("harmony", "Color match", &["as chosen", "opposite", "matching", "neighbor", "triad"])
        .help("Turns the colors so they suit the subject: opposite stands out most, matching blends in")
}

/// What is left around a cut-out.
fn around() -> P {
    P::choice("around", "Around it", &["picture", "color"]).help("Keep the picture around the cut-out, or put it on a plain color")
}

fn cutout() -> Vec<GenesisSpec> {
    use Category::Cutout as C;
    vec![
        GenesisSpec::new(
            "place_subject",
            "Place the Subject",
            C,
            "Lets the subject fill the frame, or puts it where you like: larger, elsewhere, turned or mirrored. The blocks after it work on it there.",
            "place move position resize scale size enlarge center center fill frame crop zoom turn rotate mirror flip compose layout subject",
            vec![
                P::number("fill", "Fill the frame", 0.0, 1.0, 1.0).help("From where the subject is in the photo to as large as fits, in the middle"),
                px(P::number("room", "Room around", 0.0, 400.0, 70.0)).help("Kept free around the subject when it fills the frame"),
                P::number("size", "Size", 0.25, 4.0, 1.0).log(),
                P::number("x", "Move across", -1.0, 1.0, 0.0),
                P::number("y", "Move down", -1.0, 1.0, 0.0),
                deg(P::number("turn", "Turn", -180.0, 180.0, 0.0)),
                P::boolean("mirror", "Mirror", false),
                P::choice("what", "Move", &["subject", "whole picture"]).help("The subject alone, or the picture with it"),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "backdrop",
            "New Background",
            C,
            "Puts the subject in front of a new background: a studio color, a gradient, a spotlight, sun rays, dots, a grid, stripes or its own blurred surroundings.",
            "background backdrop replace studio color gradient spotlight sunburst rays dots grid stripes cutout isolate portrait poster",
            vec![
                P::choice("style", "Style", &["color", "gradient", "spotlight", "sun rays", "dots", "grid", "stripes", "blurred"]),
                P::color("color", "Color", [0.98, 0.42, 0.3]),
                P::color("color2", "Second color", [1.0, 0.72, 0.35]),
                harmony(),
                px(P::number("size", "Pattern size", 8.0, 600.0, 90.0)).log(),
                deg(P::number("angle", "Angle", 0.0, 360.0, 45.0)),
                P::number("shade", "Depth", 0.0, 1.0, 0.3).help("Darkens towards the corners, so the subject stands in a space instead of on a flat color"),
                P::number("keep", "Old background", 0.0, 1.0, 0.0).help("Lets the original background show through as texture"),
                px(P::number("trim", "Trim edge", 0.0, 12.0, 0.6)).help("Cuts a hair inside the subject's edge, if a rim of the old background shows"),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "shape_behind",
            "Shape Behind",
            C,
            "A big graphic shape behind the subject: a circle, ring, arch, square, diamond, burst, blob or striped retro sun. It finds the subject and sizes itself to it.",
            "shape circle ring arch square diamond burst blob sun retro poster geometric graphic behind collage portrait",
            vec![
                P::choice("shape", "Shape", &["circle", "ring", "arch", "square", "diamond", "burst", "blob", "retro sun"]),
                P::number("size", "Size", 0.2, 2.5, 1.0),
                P::number("x", "Move across", -1.0, 1.0, 0.0),
                P::number("y", "Move down", -1.0, 1.0, -0.12),
                deg(P::number("turn", "Turn", -180.0, 180.0, 0.0)),
                P::choice("fill", "Fill", &["solid", "gradient", "dots", "stripes"]),
                P::color("color", "Color", [1.0, 0.78, 0.18]),
                P::color("color2", "Second color", [0.98, 0.35, 0.36]),
                harmony(),
                px(P::number("pattern", "Pattern size", 4.0, 200.0, 26.0)).log(),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "pop_out",
            "Pop Out of Frame",
            C,
            "Frames the picture in a smaller window and lets the subject step out of it, for a 3D look.",
            "pop out frame 3d window border depth break out card circle arch portrait",
            vec![
                P::choice("shape", "Window", &["rectangle", "circle", "arch"]),
                P::number("width", "Window width", 0.4, 2.0, 1.05).help("Compared with the subject's width"),
                P::number("rise", "Pops out", 0.0, 0.9, 0.32).help("How much of the subject stands above the window"),
                px(P::number("corner", "Round corners", 0.0, 200.0, 18.0)),
                P::color("paper", "Around the window", [0.96, 0.94, 0.9]),
                harmony(),
                px(P::number("border", "Border", 0.0, 80.0, 16.0)),
                P::color("border_color", "Border color", [1.0, 1.0, 1.0]),
                P::number("shadow", "Shadow", 0.0, 1.0, 0.5),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "portrait_blur",
            "Background Blur",
            C,
            "Blurs only what is behind the subject, like a fast portrait lens. The subject's colors never smear into the blur.",
            "portrait bokeh blur background depth of field lens focus isolate",
            vec![
                px(P::number("amount", "Blur", 0.0, 150.0, 26.0)),
                P::number("highlights", "Glowing lights", 0.0, 1.0, 0.4).help("Turns small bright spots into glowing discs"),
                P::number("ground", "Sharp ground", 0.0, 1.0, 0.35).help("Keeps the ground at the subject's feet in focus, fading into the distance"),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "sticker",
            "Sticker Outline",
            C,
            "Cuts the subject out as a die-cut sticker: a smooth white border, an optional second line, a soft shadow and a hint of gloss.",
            "sticker outline border die cut white stroke collage scrapbook cutout shadow gloss",
            vec![
                px(P::number("width", "Border", 0.0, 90.0, 15.0)),
                px(P::number("smooth", "Smoothness", 0.0, 80.0, 14.0)).help("Rounds the border like a real sticker, instead of following every hair"),
                P::color("color", "Border color", [1.0, 1.0, 1.0]),
                px(P::number("line", "Second line", 0.0, 40.0, 0.0)),
                P::color("line_color", "Second line color", [0.08, 0.08, 0.1]),
                P::number("shadow", "Shadow", 0.0, 1.0, 0.45),
                px(P::number("lift", "Lift", 0.0, 80.0, 12.0)).help("How far the sticker stands off the page"),
                P::number("gloss", "Gloss", 0.0, 1.0, 0.0),
                around(),
                P::color("paper", "Page color", [0.95, 0.93, 0.88]),
                harmony(),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "torn_edge",
            "Torn Paper",
            C,
            "Tears the subject out of its photo by hand: a rough white paper edge with fibers, lying on the page with a shadow.",
            "torn paper rip edge collage scrapbook magazine cutout fiber handmade",
            vec![
                px(P::number("margin", "Margin", -10.0, 120.0, 20.0)).help("How far around the subject the paper is torn"),
                px(P::number("rim", "White edge", 0.0, 80.0, 15.0)),
                P::number("roughness", "Roughness", 0.0, 1.0, 0.5),
                px(P::number("detail", "Tear size", 6.0, 300.0, 60.0)).log(),
                P::color("color", "Paper color", [0.98, 0.97, 0.94]),
                P::number("shadow", "Shadow", 0.0, 1.0, 0.5),
                around(),
                P::color("paper", "Page color", [0.86, 0.3, 0.22]),
                harmony(),
                seed(),
            ],
        )
        .full_frame()
        .seeded(),
        GenesisSpec::new(
            "doodle",
            "Doodle Lines",
            C,
            "Hand-drawn lines that follow the subject's outline: loose pen contours, rays, loops, zigzags, dashes or sparkles.",
            "doodle drawn hand line scribble sketch outline rays loops zigzag stars sparkle chalk marker pen notebook",
            vec![
                P::choice("style", "Style", &["outline", "rays", "loops", "zigzag", "dashes", "sparkles"]),
                px(P::number("gap", "Distance", -20.0, 150.0, 16.0)),
                px(P::number("width", "Line width", 0.5, 24.0, 6.0)),
                px(P::number("size", "Mark size", 4.0, 250.0, 38.0)).log(),
                px(P::number("spacing", "Spacing", 6.0, 250.0, 30.0)).log(),
                P::number("wobble", "Hand wobble", 0.0, 1.0, 0.5),
                P::int("lines", "Lines", 1, 6, 2),
                P::color("color", "Color", [1.0, 1.0, 1.0]),
                P::color("color2", "Second color", [1.0, 1.0, 1.0]),
                harmony(),
                P::number("chalk", "Chalk", 0.0, 1.0, 0.15).help("Breaks the line up like chalk or a dry marker"),
                P::boolean("front", "In front of the subject", false),
                seed(),
            ],
        )
        .full_frame()
        .seeded(),
        GenesisSpec::new(
            "glow_behind",
            "Glow Behind",
            C,
            "Light from behind the subject: a soft halo in two colors, an optional neon tube along the outline, and light that wraps around the edges.",
            "glow halo aura backlight neon outline light rim silhouette concert",
            vec![
                px(P::number("size", "Size", 4.0, 500.0, 90.0)).log(),
                P::number("strength", "Strength", 0.0, 2.0, 1.0),
                P::color("color", "Color", [1.0, 0.35, 0.75]),
                P::color("color2", "Outer color", [0.35, 0.3, 1.0]),
                harmony(),
                px(P::number("neon", "Neon line", 0.0, 24.0, 0.0)),
                px(P::number("smooth", "Smoothness", 0.0, 80.0, 10.0)),
                P::number("dim", "Darken around", 0.0, 1.0, 0.45),
                P::number("wrap", "Light on the subject", 0.0, 1.0, 0.4),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "contour_rings",
            "Outline Ripples",
            C,
            "The subject's outline repeats outwards in bands of color, like layered cut paper or a seventies poster.",
            "contour rings ripples echo outline bands rainbow seventies retro layers paper cut poster psychedelic",
            vec![
                P::int("rings", "Bands", 1, 30, 6),
                px(P::number("width", "Band width", 3.0, 200.0, 34.0)).log(),
                P::number("growth", "Widening", 0.7, 1.6, 1.12).help("Each band is this many times as wide as the one inside it"),
                px(P::number("smooth", "Smoothness", 0.0, 120.0, 26.0)),
                P::choice("order", "Colors", &["blend", "alternate"]),
                P::color("color", "Inner color", [1.0, 0.84, 0.36]),
                P::color("color2", "Middle color", [0.96, 0.42, 0.26]),
                P::color("color3", "Outer color", [0.36, 0.13, 0.36]),
                harmony(),
                P::number("shadow", "Paper shadow", 0.0, 1.0, 0.35),
                P::boolean("fill", "Fill the rest", true).help("Covers everything beyond the last band with the outer color"),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "repeats",
            "Repeated Silhouettes",
            C,
            "Copies of the subject line up behind it: flat colors, outlines or the photo itself, stepping away, turning or shrinking.",
            "repeat echo silhouette copies clones trail motion album cover poster duplicate",
            vec![
                P::int("copies", "Copies", 1, 16, 4),
                px(P::number("distance", "Step", 0.0, 500.0, 70.0)),
                deg(P::number("angle", "Direction", 0.0, 360.0, 180.0)),
                P::boolean("both", "Both sides", false),
                P::number("scale", "Size step", 0.7, 1.4, 1.0),
                deg(P::number("turn", "Turn step", -45.0, 45.0, 0.0)),
                P::choice("fill", "Fill", &["color", "photo", "outline"]),
                P::color("color", "Nearest color", [0.98, 0.36, 0.4]),
                P::color("color2", "Farthest color", [0.2, 0.25, 0.75]),
                harmony(),
                px(P::number("line", "Outline width", 0.5, 24.0, 4.0)),
                P::number("fade", "Fade away", 0.0, 1.0, 0.0),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "cast_shadow",
            "Cast Shadow",
            C,
            "A shadow of the subject on what is behind it: a soft shadow on a wall, a long flat poster shadow, or one lying on the floor.",
            "shadow cast drop long floor wall sunlight depth flat design",
            vec![
                P::choice("style", "Style", &["soft", "long", "floor"]),
                deg(P::number("angle", "Direction", 0.0, 360.0, 45.0)),
                px(P::number("distance", "Length", 0.0, 1000.0, 60.0)),
                px(P::number("softness", "Softness", 0.0, 150.0, 22.0)),
                P::number("strength", "Strength", 0.0, 1.0, 0.55),
                P::color("color", "Color", [0.03, 0.02, 0.08]),
            ],
        )
        .full_frame(),
        GenesisSpec::new(
            "rim_light",
            "Rim Light",
            C,
            "Colored light along the subject's edges, from one side or from both, as if lamps stood behind it.",
            "rim light edge gel neon cinematic portrait studio backlight two color",
            vec![
                deg(P::number("angle", "Direction", 0.0, 360.0, 200.0)),
                px(P::number("width", "Width", 2.0, 200.0, 60.0)).log(),
                P::number("strength", "Strength", 0.0, 2.0, 1.3),
                P::color("color", "Color", [1.0, 0.25, 0.45]),
                P::number("strength2", "Other side", 0.0, 2.0, 1.1),
                P::color("color2", "Other color", [0.2, 0.55, 1.0]),
            ],
        )
        .full_frame(),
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
            "Real 8×8 block-transform compression at a very low quality: blocking, ringing and color smear.",
            "jpeg compression artifacts blocky lowquality deepfried rot",
            vec![P::number("quality", "Quality", 1.0, 100.0, 12.0), P::boolean("chroma_subsample", "Subsample color", true)],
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
            "Color smears sideways past the edges while the brightness stays sharp, like tape video.",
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
            "tile_slip",
            "Tile Slip",
            C,
            "Cuts the frame into a grid and slides some of its tiles out of place, sometimes with split color.",
            "grid tile shift split glitch offset cells broken",
            vec![
                px(P::number("cell", "Tile size", 8.0, 400.0, 64.0)).log(),
                P::number("aspect", "Tile height", 0.25, 4.0, 1.0).log().help("Tile height as a multiple of its width"),
                px(P::number("amount", "Shift", 0.0, 200.0, 24.0)),
                P::number("density", "Tiles moved", 0.0, 1.0, 0.4),
                P::choice("axis", "Direction", &["both", "horizontal", "vertical"]),
                px(P::number("split", "Color split", 0.0, 30.0, 0.0)),
                seed(),
            ],
        )
        .reach(1.0, &[("amount", 1.0), ("split", 1.0)])
        .seeded(),
        GenesisSpec::new(
            "echo",
            "Ghost Trails",
            C,
            "Repeats the picture in fading copies along a direction, optionally shifting the hue of each copy.",
            "echo trails ghost repeat afterimage motion rainbow streak duplicate",
            vec![
                P::int("copies", "Copies", 1, 12, 5),
                px(P::number("distance", "Spacing", 0.0, 120.0, 18.0)),
                deg(P::number("angle", "Direction", 0.0, 360.0, 0.0)),
                P::number("decay", "Fade", 0.0, 1.0, 0.65),
                P::choice("mode", "Blend", &["lighten", "screen", "average", "darken"]),
                deg(P::number("hue_step", "Hue per copy", 0.0, 180.0, 0.0)),
            ],
        )
        .reach(1.0, &[("distance", 12.0)]),
        GenesisSpec::new(
            "tone_displace",
            "Tone Displace",
            C,
            "Pushes every pixel along a direction by its own brightness (or color): melting, dragging, datamoshed.",
            "displace displacement melt drag datamosh smear flow tone",
            vec![
                px(P::number("amount", "Amount", -160.0, 160.0, 30.0)),
                deg(P::number("angle", "Direction", 0.0, 360.0, 90.0)),
                P::choice("source", "Driven by", &["luma", "red", "green", "blue", "saturation"]),
                px(P::number("smooth", "Smoothness", 0.0, 24.0, 3.0)),
            ],
        )
        .reach(1.0, &[("amount", 1.0), ("smooth", 3.0)]),
        GenesisSpec::new(
            "interference",
            "Interference",
            C,
            "Tones turned into bands of spectral color, rippled by a carrier wave and grained with signal noise, like a picture caught in radio interference.",
            "interference modulation rainbow spectral signal psychedelic moire fringes iridescent",
            vec![
                P::number("bands", "Bands", 0.2, 16.0, 3.0),
                px(P::number("wavelength", "Carrier", 0.0, 80.0, 5.0)).help("Ripple wavelength; 0 turns the ripple off"),
                P::number("ripple", "Ripple", 0.0, 2.0, 0.6),
                deg(P::number("angle", "Carrier angle", 0.0, 180.0, 90.0)),
                P::number("noise", "Signal noise", 0.0, 1.0, 0.45),
                deg(P::number("shift", "Hue shift", 0.0, 360.0, 0.0)),
                P::number("keep", "Keep shading", 0.0, 1.0, 0.6).help("How much of the picture's light and shade survives under the color"),
                P::number("strength", "Strength", 0.0, 1.0, 0.9),
                px(P::number("smooth", "Smoothing", 0.0, 20.0, 1.5)),
                seed(),
            ],
        )
        .reach(1.0, &[("smooth", 3.0)])
        .seeded(),
    ]
}

fn film() -> Vec<GenesisSpec> {
    use Category::Film as C;
    vec![
        GenesisSpec::new(
            "grain",
            "Film Grain",
            C,
            "Organic, brightness-dependent grain: strongest in the midtones, with size, roughness and color.",
            "grain film analog texture organic gritty",
            vec![
                P::number("amount", "Amount", 0.0, 1.0, 0.35),
                px(P::number("size", "Size", 0.5, 8.0, 1.4)),
                P::number("roughness", "Roughness", 0.0, 1.0, 0.5),
                P::number("chroma", "Color", 0.0, 1.0, 0.15),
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
        GenesisSpec::new(
            "date_stamp",
            "Date Stamp",
            C,
            "The glowing date a compact camera burnt into the corner of a print.",
            "date stamp camera compact nineties digital timestamp memory orange corner",
            vec![
                P::int("year", "Year", 0, 99, 98),
                P::int("month", "Month", 1, 12, 7),
                P::int("day", "Day", 1, 31, 14),
                px(P::number("size", "Size", 10.0, 160.0, 44.0)).log(),
                px(P::number("inset", "Inset", 0.0, 300.0, 60.0)),
                P::choice("corner", "Corner", &["bottom_right", "bottom_left"]),
                P::color("color", "Color", [1.0, 0.45, 0.12]),
                P::number("glow", "Glow", 0.0, 1.0, 0.5),
            ],
        ),
    ]
}

fn generate() -> Vec<GenesisSpec> {
    use Category::Generate as C;
    vec![
        GenesisSpec::new(
            "color_fill",
            "Color Fill",
            C,
            "A flat color, to blend over the image.",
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
            "Soft fractal noise between two colors.",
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
        GenesisSpec::new(
            "tracker",
            "Tracking Overlay",
            C,
            "A computer-vision overlay: boxes locked onto the busiest parts of the picture, with corner brackets, crosshairs, coordinate labels and dashed links, or a survey grid with ticks and a readout.",
            "tracking tracker hud overlay boxes detection surveillance vision interface coordinates labels micrographics grid readout",
            vec![
                P::choice("style", "Style", &["boxes", "survey"]),
                P::int("boxes", "Targets", 1, 80, 14),
                px(P::number("size", "Box size", 10.0, 500.0, 110.0)).log(),
                px(P::number("line", "Line width", 0.5, 8.0, 1.4)),
                P::boolean("labels", "Labels", true),
                P::boolean("links", "Links", true),
                P::number("tint", "Highlight", 0.0, 1.0, 0.35).help("How much the boxed areas light up"),
                P::color("color", "Color", [0.45, 1.0, 0.45]),
                seed(),
            ],
        )
        .full_frame()
        .seeded(),
        GenesisSpec::new(
            "particles",
            "Particles",
            C,
            "Things falling or floating between the camera and the scene: snow, rain, petals, embers, dust, sparkles or soft discs of light, large and blurred up close, small and sharp far off.",
            "particles snow rain petals blossom embers sparks dust sparkles glitter bokeh lights falling floating weather",
            vec![
                P::choice("kind", "Kind", &["snow", "rain", "petals", "embers", "dust", "sparkles", "bokeh"]),
                P::number("amount", "Amount", 0.0, 1.0, 0.4),
                px(P::number("size", "Size", 0.6, 120.0, 12.0)).log(),
                deg(P::number("angle", "Direction", 0.0, 360.0, 100.0)),
                P::number("grow", "Growth", 0.3, 4.0, 1.0).log().help("Makes each one larger where it is, without spreading them out"),
                P::number("depth", "Depth", 0.0, 1.0, 0.6).help("How much larger and softer near ones are"),
                P::number("brightness", "Brightness", 0.0, 2.0, 1.0),
                P::color("color", "Color", [1.0, 1.0, 1.0]),
                P::color("color_2", "Second color", [0.9, 0.95, 1.0]),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "night_sky",
            "Night Sky",
            C,
            "Stars of every brightness, thickest along a glowing band, over drifting clouds of color. Blend it into the dark or light parts of a picture.",
            "night sky stars starry galaxy nebula cosmos cosmic space milky constellation universe",
            vec![
                P::number("stars", "Stars", 0.0, 2.0, 0.5),
                px(P::number("size", "Star size", 0.4, 12.0, 2.4)).log(),
                P::number("shine", "Star glow", 0.3, 4.0, 1.0).log().help("Makes every star larger where it stands"),
                P::number("nebula", "Nebula", 0.0, 3.0, 0.8),
                deg(P::number("angle", "Angle", 0.0, 180.0, 35.0)),
                P::color("sky", "Sky", [0.02, 0.025, 0.09]),
                P::color("cloud_1", "First cloud", [0.55, 0.18, 0.62]),
                P::color("cloud_2", "Second cloud", [0.10, 0.42, 0.75]),
                seed(),
            ],
        )
        .seeded(),
        GenesisSpec::new(
            "aura",
            "Aura",
            C,
            "Soft pools of four colors melting into each other, for washes of colored light.",
            "aura gradient mesh pastel color wash glow dreamy blend soft holographic",
            vec![
                P::color("c1", "First color", [1.0, 0.55, 0.65]),
                P::color("c2", "Second color", [1.0, 0.80, 0.50]),
                P::color("c3", "Third color", [0.55, 0.60, 1.0]),
                P::color("c4", "Fourth color", [0.75, 0.50, 0.95]),
                P::number("scale", "Size", 0.2, 3.0, 1.0),
                P::number("swirl", "Swirl", 0.0, 1.0, 0.5),
                seed(),
            ],
        )
        .seeded(),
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
