//! How many instructions a plug-in spends, counted the way PhotoCraft counts them.
//!
//! PhotoCraft runs plug-ins in the wasmi interpreter with instruction metering ("fuel"): each
//! `pc_filter` call may use 50 M instructions plus 4,000 per sample of its band (16,000 per pixel
//! of an RGBA document, 8,000 for grayscale with alpha). A filter that needs more fails with
//! "instruction budget" on every run. [`measure`] runs a module in the same interpreter, with the
//! same metering, on test bands, so an export can be checked before anyone installs it.

use serde_json::{Value as Json, json};
use wasmi::{Config, Engine, Instance, Linker, Module, Store, TypedFunc};

use crate::Error;

/// PhotoCraft's instruction allowance per sample (`Limits::fuel_per_sample`).
pub const FUEL_PER_SAMPLE: f64 = 4000.0;
/// PhotoCraft's allowance per call on top of that (`Limits::fuel_base`).
pub const FUEL_BASE: f64 = 50_000_000.0;

/// What a plug-in costs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    /// Instructions per pixel of an RGBA band, at the most expensive of the settings tried.
    pub per_pixel: f64,
    /// Instructions per band regardless of its size (reading the payload, setting up).
    pub per_band: f64,
}

impl Cost {
    /// The share of PhotoCraft's allowance a large RGBA band uses (1.0 = all of it).
    pub fn budget_share(&self) -> f64 {
        self.per_pixel / (4.0 * FUEL_PER_SAMPLE)
    }

    /// Whether an RGBA band of `pixels` pixels fits the allowance.
    pub fn fits(&self, pixels: f64, samples_per_pixel: f64) -> bool {
        self.per_band + self.per_pixel * pixels <= FUEL_BASE + FUEL_PER_SAMPLE * samples_per_pixel * pixels
    }
}

const PLENTY: u64 = 1 << 52;

fn err(e: impl std::fmt::Display) -> Error {
    Error::Export(format!("measuring the plug-in: {e}"))
}

struct Runner {
    engine: Engine,
    module: Module,
}

impl Runner {
    fn new(bytes: &[u8]) -> Result<Self, Error> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(err)?;
        Ok(Self { engine, module })
    }

    fn instance(&self) -> Result<(Store<()>, Instance), Error> {
        let mut store = Store::new(&self.engine, ());
        store.set_fuel(PLENTY).map_err(err)?;
        let instance = Linker::<()>::new(&self.engine).instantiate_and_start(&mut store, &self.module).map_err(err)?;
        Ok((store, instance))
    }

    /// Instructions `pc_filter` spends on a `w × h` RGBA test band with `user` parameters.
    fn band(&self, w: usize, h: usize, user: &Json) -> Result<u64, Error> {
        let (mut store, inst) = self.instance()?;
        let alloc: TypedFunc<i32, i32> = inst.get_typed_func(&store, "pc_alloc").map_err(err)?;
        type Args = (i32, i32, i32, i32, i32, i32, i32, i32);
        let filter: TypedFunc<Args, i32> = inst.get_typed_func(&store, "pc_filter").map_err(err)?;
        let memory = inst.get_memory(&store, "memory").ok_or_else(|| err("no memory export"))?;
        let mut params = user.clone();
        // The band is a corner of the largest canvas the overlap is made for, where lengths, and
        // with them the cost of far-reaching operations, are greatest.
        let side = neofx::LOOK_SIDE * crate::manifest::OVERLAP_ROOM;
        params["_image"] = json!({"x": 0, "y": 0, "width": w, "height": h, "overlap": 0, "canvasWidth": side * 1.5, "canvasHeight": side,
            "mode": "rgb", "depth": 8, "alpha": true, "channels": 4});
        let params = params.to_string();
        let bytes = w * h * 16;
        let as_i32 = |v: usize| i32::try_from(v).map_err(err);
        let ptr = alloc.call(&mut store, as_i32(bytes)?).map_err(err)?;
        let pptr = alloc.call(&mut store, as_i32(params.len())?).map_err(err)?;
        let (ptr_u, pptr_u) = (ptr as u32 as usize, pptr as u32 as usize);
        {
            let mem = memory.data_mut(&mut store);
            let pixels = mem.get_mut(ptr_u..ptr_u + bytes).ok_or_else(|| err("pixel block outside memory"))?;
            for (i, px) in pixels.as_chunks_mut::<16>().0.iter_mut().enumerate() {
                let v = test_pixel(i % w, i / w, w, h);
                for (c, s) in v.iter().enumerate() {
                    px[c * 4..c * 4 + 4].copy_from_slice(&s.to_le_bytes());
                }
            }
            mem.get_mut(pptr_u..pptr_u + params.len())
                .ok_or_else(|| err("parameter block outside memory"))?
                .copy_from_slice(params.as_bytes());
        }
        let before = store.get_fuel().map_err(err)?;
        let format = 8 | (1 << 8) | (3 << 16);
        let args = (ptr, as_i32(bytes)?, as_i32(w)?, as_i32(h)?, 4, format, pptr, as_i32(params.len())?);
        let rc = filter.call(&mut store, args).map_err(err)?;
        if rc != 0 {
            return Err(err(format!("pc_filter returned error code {rc}")));
        }
        Ok(before - store.get_fuel().map_err(err)?)
    }
}

/// A varied test picture: a graded sky, a bright sun, saturated blocks, fine stripes, a dark
/// corner (data-dependent work, such as gamut mapping or sorting, gets exercised).
fn test_pixel(x: usize, y: usize, w: usize, h: usize) -> [f32; 4] {
    let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
    let sun = ((u - 0.68).powi(2) + (v - 0.3).powi(2)).sqrt() < 0.12;
    let block = (0.1..0.4).contains(&u) && (0.55..0.95).contains(&v);
    let stripes = (0.45..0.62).contains(&u) && (x / 2).is_multiple_of(2);
    let c = if sun {
        [1.0, 0.93, 0.7]
    } else if block {
        [0.85, 0.2 + 0.4 * u, 0.1]
    } else if stripes {
        [0.05, 0.06, 0.1]
    } else {
        [0.15 + 0.6 * v, 0.3 + 0.35 * (1.0 - v), 0.9 - 0.6 * v]
    };
    let shade = 1.0 - 0.7 * (u * v).powi(2);
    [c[0] * shade, c[1] * shade, c[2] * shade, 1.0]
}

/// Measures `module` with each set of `settings` (host parameter objects; `{}` = defaults) and
/// keeps the most expensive.
pub fn measure(module: &[u8], settings: &[Json]) -> Result<Cost, Error> {
    let r = Runner::new(module)?;
    let (small, large) = ((24usize, 16usize), (72usize, 48usize));
    let extra = (large.0 * large.1 - small.0 * small.1) as f64;
    let mut worst = Cost { per_pixel: 0.0, per_band: 0.0 };
    let defaults = [json!({})];
    for user in if settings.is_empty() { &defaults[..] } else { settings } {
        let a = r.band(small.0, small.1, user)? as f64;
        let b = r.band(large.0, large.1, user)? as f64;
        let per_pixel = ((b - a) / extra).max(0.0);
        let per_band = (a - per_pixel * (small.0 * small.1) as f64).max(0.0);
        worst.per_pixel = worst.per_pixel.max(per_pixel);
        worst.per_band = worst.per_band.max(per_band);
    }
    Ok(worst)
}
