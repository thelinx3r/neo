//! Writes the sRGB transfer tables (computed in double precision), so decoding and encoding cost
//! a table lookup instead of a `powf` per sample, also in the WebAssembly plug-in.

use std::fmt::Write as _;

/// Intervals per table (the tables hold one more entry).
const STEPS: usize = 4096;

fn decode(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn encode(l: f64) -> f64 {
    if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

fn table(name: &str, f: fn(f64) -> f64) -> String {
    let mut s = format!("pub(crate) static {name}: [f32; {}] = [", STEPS + 1);
    for i in 0..=STEPS {
        let _ = write!(s, "{:e},", f(i as f64 / STEPS as f64) as f32);
    }
    s.push_str("];\n");
    s
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into())).join("srgb_tables.rs");
    let text = format!("pub(crate) const TABLE_STEPS: usize = {STEPS};\n{}{}", table("DECODE", decode), table("ENCODE", encode));
    if let Err(e) = std::fs::write(&out, text) {
        println!("cargo::error=writing {}: {e}", out.display());
    }
}
