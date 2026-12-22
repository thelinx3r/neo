//! Native tests: the same code the module runs, driven the way PhotoCraft drives it.

use neodag::{Graph, Params, catalog};
use serde_json::{Value as Json, json};

use super::*;

/// RGBA, 8-bit document, as the host encodes it.
const RGBA: u32 = 8 | (1 << 8) | (3 << 16);
/// Grayscale with alpha.
const GRAY_A: u32 = 8 | (1 << 8) | (1 << 16);
/// CMYK (not processed).
const CMYK: u32 = 8 | (4 << 16);

fn stock() -> Graph {
    neodag::stock::graph().unwrap_or_else(|_| Graph::new())
}

/// A picture with flat areas, gradients, hard edges and some transparency (interleaved RGBA).
fn picture(w: usize, h: usize) -> Vec<f32> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, t) = (x as f32 / w as f32, y as f32 / h as f32);
            let check = ((x / 7 + y / 5) % 2) as f32;
            let disc = ((u - 0.6).powi(2) + (t - 0.4).powi(2)).sqrt() < 0.22;
            let r = if disc { 0.9 } else { 0.15 + 0.7 * u };
            let g = 0.2 + 0.5 * t + 0.1 * check;
            let b = if disc { 0.2 } else { 0.8 - 0.6 * u * t };
            let a = if x < w / 10 { 0.5 } else { 1.0 };
            v.extend_from_slice(&[r, g, b, a]);
        }
    }
    v
}

/// The `params` JSON the host sends for a buffer at `(x, y)` on a `cw × ch` canvas.
fn params(user: &Json, x: i64, y: i64, w: usize, h: usize, cw: usize, ch: usize) -> Vec<u8> {
    params_ov(user, x, y, w, h, cw, ch, 0)
}

/// `params` for a buffer padded by `overlap` on every side.
fn params_ov(user: &Json, x: i64, y: i64, w: usize, h: usize, cw: usize, ch: usize, overlap: usize) -> Vec<u8> {
    let mut p = user.as_object().cloned().unwrap_or_default();
    p.insert(
        "_image".into(),
        json!({"x": x, "y": y, "width": w, "height": h, "overlap": overlap, "canvasWidth": cw, "canvasHeight": ch,
               "mode": "rgb", "depth": 8, "alpha": true, "channels": 4}),
    );
    serde_json::to_vec(&Json::Object(p)).unwrap_or_default()
}

/// A stand-in for a compiled module: some bytes, the payload slot, more bytes.
fn template() -> Vec<u8> {
    let doc = embedded_document().map(<[u8]>::to_vec).unwrap_or_default();
    let mut t = b"\0asm\x01\0\0\0 code before the slot".to_vec();
    t.extend(payload::encode_block(&doc, b"{}").unwrap_or_default());
    t.extend_from_slice(b" code after the slot");
    t
}

fn meta(id: &str, name: &str) -> PluginMeta {
    PluginMeta { id: id.into(), name: name.into(), version: "1.0.0".into(), author: "LINXEN".into(), description: String::new() }
}

fn look_of(g: &Graph, root: &str) -> Look {
    let out = export(&template(), g, root, meta("test.look", "Test"));
    match out.and_then(|e| read_payload(&e.module)) {
        Ok(l) => l,
        Err(e) => {
            panic!("{root}: {e}")
        }
    }
}

/// Runs the host's banding on a `w × h` RGBA picture: bands `band` rows tall, each padded by the
/// manifest's overlap with repeated edge pixels, keeping only the inner rows.
fn run_in_bands(look: &Look, img: &[f32], w: usize, h: usize, band: usize, user: &Json) -> Vec<f32> {
    let ov = look.overlap() as usize;
    let mut out = img.to_vec();
    for y0 in (0..h).step_by(band) {
        let y1 = (y0 + band).min(h);
        let top = y0 as i64 - ov as i64;
        let (bw, rows) = (w + 2 * ov, (y1 + ov) as i64 - top);
        let rows = rows as usize;
        let mut buf = Vec::with_capacity(bw * rows * 4);
        for r in 0..rows {
            let sy = (top + r as i64).clamp(0, h as i64 - 1) as usize;
            for c in 0..bw {
                let sx = (c as i64 - ov as i64).clamp(0, w as i64 - 1) as usize;
                buf.extend_from_slice(&img[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4]);
            }
        }
        let p = params_ov(user, -(ov as i64), top, bw, rows, w, h, ov);
        let r = look.run(&mut buf, bw, rows, 4, RGBA, &p);
        assert_eq!(r, Ok(()));
        for y in y0..y1 {
            let r = (y as i64 - top) as usize;
            for x in 0..w {
                let src = (r * bw + x + ov) * 4;
                out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&buf[src..src + 4]);
            }
        }
    }
    out
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn mean_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32
}

/// The manifest rules PhotoCraft checks at install (`docs/plugins.md`, ABI v1).
fn check_manifest(m: &Json) -> Result<(), String> {
    let s = |k: &str| m.get(k).and_then(Json::as_str).unwrap_or_default().to_owned();
    let id = s("id");
    if !(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)) {
        return Err(format!("id {id:?}"));
    }
    let name = s("name");
    if name.trim().is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(format!("name {name:?}"));
    }
    if s("kind") != "filter" || s("version").chars().count() > 32 || s("description").chars().count() > 1024 {
        return Err("kind, version or description".into());
    }
    let overlap = m.get("overlap").and_then(Json::as_u64).unwrap_or(999);
    if overlap > 256 {
        return Err(format!("overlap {overlap}"));
    }
    let params = m.get("params").and_then(Json::as_object).ok_or("params")?;
    if params.len() > 64 {
        return Err(format!("{} params", params.len()));
    }
    for (k, p) in params {
        if k.is_empty() || k.starts_with('_') || k == "id" || k == "layer" || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("param name {k:?}"));
        }
        let num = |f: &str| p.get(f).and_then(Json::as_f64);
        match p.get("type").and_then(Json::as_str) {
            Some("number" | "int") => {
                let (Some(lo), Some(hi), Some(d)) = (num("min"), num("max"), num("default")) else {
                    return Err(format!("{k}: min, max and default"));
                };
                if !(lo <= d && d <= hi) {
                    return Err(format!("{k}: default {d} outside {lo}..{hi}"));
                }
            }
            Some("bool") => {
                if !p.get("default").is_some_and(Json::is_boolean) {
                    return Err(format!("{k}: default"));
                }
            }
            Some("choice") => {
                let opts: Vec<&str> =
                    p.get("options").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).collect()).unwrap_or_default();
                let d = p.get("default").and_then(Json::as_str).unwrap_or_default();
                if opts.is_empty() || opts.iter().any(|o| o.contains('|') || o.contains('"')) || !opts.contains(&d) {
                    return Err(format!("{k}: options"));
                }
            }
            t => return Err(format!("{k}: type {t:?}")),
        }
    }
    if m.to_string().len() > 64 * 1024 {
        return Err("over 64 KiB".into());
    }
    Ok(())
}

#[test]
fn the_built_module_carries_a_working_look() {
    let look = Look::embedded();
    assert!(look.is_ok(), "{:?}", look.err());
    let Ok(look) = look else { return };
    assert_eq!(look.root, "s.linxen_signature");
    let m = look.manifest();
    assert_eq!(check_manifest(&m), Ok(()));
    // The manifest stored for `pc_manifest` is the one the payload produces.
    assert_eq!(embedded().map(|s| s.manifest.to_vec()), Some(m.to_string().into_bytes()));
    // Every setting of the look is offered, in order, then the effect size.
    let keys: Vec<&String> = m["params"].as_object().map(|o| o.keys().collect()).unwrap_or_default();
    assert_eq!(keys.last().map(|k| k.as_str()), Some(SIZE_KEY));
    let settings: Vec<String> = look.graph.node(&look.root).map(|n| host_keys(n.settings())).unwrap_or_default();
    assert_eq!(
        keys[..keys.len() - 1].iter().map(|k| k.as_str()).collect::<Vec<_>>(),
        settings.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert!(m["name"].as_str().is_some_and(|n| n.contains("LINXEN")));

    // It changes a picture, keeps alpha, and stays finite.
    let (w, h) = (96, 64);
    let img = picture(w, h);
    let mut buf = img.clone();
    assert_eq!(look.run(&mut buf, w, h, 4, RGBA, &params(&json!({}), 0, 0, w, h, w, h)), Ok(()));
    assert!(mean_diff(&img, &buf) > 0.01);
    assert!(buf.iter().all(|v| v.is_finite()));
    // Its torn strips take their transparency with them, so alpha stays within what was there.
    let alpha = |v: &[f32]| v.iter().skip(3).step_by(4).fold((1.0f32, 0.0f32), |(lo, hi), a| (lo.min(*a), hi.max(*a)));
    let ((lo, hi), (was_lo, was_hi)) = (alpha(&buf), alpha(&img));
    assert!(lo >= was_lo - 1e-6 && hi <= was_hi + 1e-6, "alpha {lo}..{hi}");
}

/// Cutting the picture into bands, as PhotoCraft does, gives exactly the picture NeoSet renders
/// whole: for every stock node that runs in bands, the house look and single operations alike.
#[test]
fn bands_join_without_seams_and_match_the_whole_render() {
    let g = stock();
    let ids: Vec<String> = g
        .nodes()
        .filter(|n| !n.is_genesis() || n.id == "g.blur")
        .filter(|n| !g.unmeasured(&n.id).as_ref().unwrap_or(&g).needs_full_frame(&n.id))
        .map(|n| n.id.clone())
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let worst = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            s.spawn(|| {
                while let Some(root) = ids.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    if let Some(e) = band_seam(&g, root) {
                        worst.lock().expect("no other thread failed").push(e);
                    }
                }
            });
        }
    });
    let worst = worst.into_inner().expect("no thread failed");
    assert!(worst.is_empty(), "bands differ from the whole render:\n{}", worst.join("\n"));
}

/// What is wrong with `root` rendered in bands, if anything.
fn band_seam(g: &Graph, root: &str) -> Option<String> {
    // Tall enough that inner bands get real pixels as padding, even at the largest overlap.
    let (w, h) = (40, 600);
    let img = picture(w, h);
    // Lengths follow the canvas; this small one is shown at 25× so lengths are about as many
    // pixels as on a 1000-pixel picture.
    let user = json!({ SIZE_KEY: 2500.0 });
    let input = Arc::new(Image::from_pixels(w, h, img.as_chunks::<4>().0.to_vec()));
    let look = look_of(g, root);
    // The reference: NeoSet's own renderer on the whole picture.
    let defaults = Params::defaults(look.graph.node(root).map(|n| n.settings()).unwrap_or(&[]));
    let ctx = Ctx { scale: look.scale(25.0, [w as f64, h as f64]) as f32, ..Ctx::full(&input) };
    let Ok(whole) = Renderer::new(0).render(&look.graph, root, &defaults, &input, &ctx) else {
        return Some(format!("{root}: render failed"));
    };
    let whole: Vec<f32> = whole.data.iter().flatten().copied().collect();
    let d = max_diff(&whole, &run_in_bands(&look, &img, w, h, 48, &user));
    // A look that reaches further than the host's padding says so when it is exported: its longest
    // strokes may stop a little early at a band's edge.
    let allowed = if look.reach() > MAX_OVERLAP { 0.2 } else { 2e-3 };
    (d > allowed).then(|| format!("{root}: {d:.4} (reach {:.0}, overlap {})", look.reach(), look.overlap()))
}

#[test]
fn every_band_safe_stock_node_exports_as_a_valid_plugin() {
    let g = stock();
    let t = template();
    let mut exported = 0;
    let mut refused = Vec::new();
    for id in g.nodes().map(|n| n.id.clone()).collect::<Vec<_>>() {
        let out = export(&t, &g, &id, meta(&format!("com.linxen.neoset.{}", id.replace('.', "-")), "NeoSet Test"));
        let banded = g.unmeasured(&id);
        if banded.as_ref().unwrap_or(&g).needs_full_frame(&id) {
            assert!(out.is_err(), "{id} needs the whole frame but exported");
            refused.push(id);
            continue;
        }
        let out = out.and_then(|e| {
            assert_eq!(e.module.len(), t.len(), "an export never changes the module size");
            assert_eq!(&e.module[..20], &t[..20]);
            let look = read_payload(&e.module)?;
            let warned = usize::from(look.reach() > MAX_OVERLAP) + usize::from(banded.is_some());
            assert_eq!(e.warnings.len(), warned, "{id}: {:?}", e.warnings);
            Ok(look)
        });
        assert!(out.is_ok(), "{id}: {:?}", out.err());
        let Ok(look) = out else { continue };
        assert_eq!(look.root, id);
        assert_eq!(check_manifest(&look.manifest()), Ok(()), "{id}");
        exported += 1;
    }
    assert!(exported > 150, "{exported} exported");
    assert!(!refused.is_empty() && refused.len() < exported / 4, "{} refused", refused.len());
}

#[test]
fn whole_frame_operations_are_refused_by_name() {
    let g = stock();
    let Some(op) = catalog().all().iter().find(|s| s.full_frame) else { return };
    let id = format!("g.{}", op.op);
    let r = export(&template(), &g, &id, meta("t.t", "T"));
    match r {
        Err(Error::Export(msg)) => assert!(msg.contains(&op.name), "{msg}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn export_checks_what_photocraft_checks() {
    let g = stock();
    let t = template();
    assert!(matches!(export(&t, &g, "s.linxen_signature", meta("bad id!", "Name")), Err(Error::Export(_))));
    assert!(matches!(export(&t, &g, "s.linxen_signature", meta("ok.id", "  ")), Err(Error::Export(_))));
    assert!(matches!(export(&t, &g, "no.such.node", meta("ok.id", "Name")), Err(Error::Export(_))));
    assert!(matches!(export(b"not a module", &g, "s.linxen_signature", meta("ok.id", "Name")), Err(Error::Export(_))));
    // Two slots would be ambiguous.
    let mut twice = t.clone();
    twice.extend_from_slice(&t);
    assert!(find_slot(&twice).is_err());
    // A long name is clipped in the manifest, never rejected by the host.
    let long = "N".repeat(64);
    let out = export(&t, &g, "s.linxen_signature", PluginMeta { description: "d".repeat(5000), ..meta("ok.id", &long) });
    let look = out.and_then(|e| read_payload(&e.module));
    assert!(look.as_ref().is_ok_and(|l| check_manifest(&l.manifest()).is_ok()), "{:?}", look.err());
}

#[test]
fn settings_are_named_after_their_labels_and_clear_of_reserved_names() {
    use neodag::ParamSpec;
    let specs = [
        ParamSpec::number("amount", "Film Grain · Size", 0.0, 1.0, 0.5),
        ParamSpec::number("id", "Id", 0.0, 1.0, 0.5),
        ParamSpec::number("layer", "", 0.0, 1.0, 0.5),
        ParamSpec::number("size", "Effect Size", 0.0, 1.0, 0.5),
        ParamSpec::number("twin", "Film grain size", 0.0, 1.0, 0.5),
        ParamSpec::number("three", "3D Depth", 0.0, 1.0, 0.5),
    ];
    let keys = host_keys(&specs);
    // PhotoCraft's dialog reads camelCase as words: "filmGrainSize" shows as "Film Grain Size".
    assert_eq!(keys, ["filmGrainSize", "idValue", "layerValue", "effectSize2", "filmGrainSize2", "setting3dDepth"]);
    for k in &keys {
        assert!(k.bytes().all(|b| b.is_ascii_alphanumeric()) && k.starts_with(|c: char| c.is_ascii_lowercase()), "{k}");
    }
}

/// Every building block's opacity and fixed numbers become dials after the look's own settings;
/// at their defaults the look renders exactly as designed, and turning one changes the picture.
#[test]
fn building_block_dials_open_up_a_look_without_changing_it() {
    let g = stock();
    let (w, h) = (64, 48);
    let img = picture(w, h);
    let input = Arc::new(Image::from_pixels(w, h, img.as_chunks::<4>().0.to_vec()));
    let ctx = Ctx::look(&input);
    let mut checked = 0;
    for root in ["l.cyber_neon", "s.neon_noir", "l.woodcut_print", "c.street_wall", "s.linxen_signature"] {
        let Some(node) = g.node(root) else { continue };
        let dialled = dials::with_dials(&g, root, dials::MAX_DEPTH);
        let Some(after) = dialled.node(root) else { continue };
        let own = node.settings().len();
        let added = &after.settings()[own..];
        assert!(!added.is_empty(), "{root}: no dials");
        assert!(added.iter().all(|s| dials::is_dial(&s.key)), "{root}");
        assert!(node.settings().iter().all(|s| !dials::is_dial(&s.key)), "{root}");
        // The manifest: own settings, Effect Size, then dials; within PhotoCraft's limits.
        let m = manifest::manifest(&meta("t.t", "T"), &dialled, root);
        assert_eq!(check_manifest(&m), Ok(()), "{root}");
        let keys: Vec<&String> = m["params"].as_object().map(|o| o.keys().collect()).unwrap_or_default();
        assert!(keys.len() <= dials::MAX_PARAMS, "{root}: {} settings", keys.len());
        let at = keys.iter().position(|k| *k == SIZE_KEY);
        assert_eq!(at, Some(node.settings().iter().filter(|s| !matches!(s.kind, neodag::ParamKind::Color { .. })).count()), "{root}");
        // Exactly the look as designed at the defaults.
        let r = |graph: &Graph, values: &Params| Renderer::new(0).render(graph, root, values, &input, &ctx).map(|i| i.to_rgba8());
        let designed = r(&g, &Params::default());
        let with_dials = r(&dialled, &Params::default());
        assert!(designed.is_ok() && with_dials.is_ok(), "{root}");
        let (Ok(designed), Ok(with_dials)) = (designed, with_dials) else { continue };
        let worst = designed.iter().zip(&with_dials).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(worst <= 1, "{root}: dials at their defaults change the picture by {worst} levels");
        // A block's opacity at zero takes that block out.
        let Some(opacity) = added.iter().find(|s| s.name.ends_with(" Opacity")) else { continue };
        let mut v = Params::default();
        v.set(&opacity.key, Value::Num(0.0));
        let turned = r(&dialled, &v).unwrap_or_default();
        let moved = designed.iter().zip(&turned).filter(|(a, b)| a.abs_diff(**b) > 2).count();
        assert!(moved > 0, "{root}: {} at 0 changes nothing", opacity.name);
        // Dials never stretch the band overlap past what the look as designed needs, by much.
        let base = neofx::max_reach(&g, root);
        assert!(neofx::max_reach(&dialled, root) <= dials::allowed_reach(base) * 1.01 + 1e-9, "{root}");
        checked += 1;
    }
    assert!(checked >= 4);
}

#[test]
fn grayscale_documents_are_filtered_and_other_modes_refused() {
    let g = stock();
    let look = look_of(&g, "m.punch");
    let (w, h) = (40, 30);
    let rgba = picture(w, h);
    // Gray + alpha, two samples per pixel.
    let gray: Vec<f32> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [0.3 * p[0] + 0.6 * p[1] + 0.1 * p[2], p[3]]).collect();
    let mut buf = gray.clone();
    assert_eq!(look.run(&mut buf, w, h, 2, GRAY_A, &params(&json!({}), 0, 0, w, h, w, h)), Ok(()));
    assert!(mean_diff(&gray, &buf) > 1e-3);
    assert!(buf.as_chunks::<2>().0.iter().zip(gray.as_chunks::<2>().0).all(|(o, i)| o[1] == i[1]));

    let mut cmyk = vec![0.5f32; w * h * 4];
    let r = look.run(&mut cmyk, w, h, 4, CMYK, &params(&json!({}), 0, 0, w, h, w, h));
    assert_eq!(r.as_ref().map_err(Error::code), Err(3));
    assert!(cmyk.iter().all(|v| *v == 0.5), "a refused band is left untouched");
}

#[test]
fn bad_calls_fail_with_distinct_codes() {
    let look = Look::embedded();
    let Ok(look) = look else { return };
    let (w, h) = (8, 8);
    let mut short = vec![0.5f32; 10];
    let p = params(&json!({}), 0, 0, w, h, w, h);
    assert_eq!(look.run(&mut short, w, h, 4, RGBA, &p).map_err(|e| e.code()), Err(4));
    let mut buf = picture(w, h);
    assert_eq!(look.run(&mut buf, w, h, 4, RGBA, b"{not json").map_err(|e| e.code()), Err(5));
    let codes = [
        Error::Payload(String::new()),
        Error::Mode(0),
        Error::Buffer(String::new()),
        Error::Params(String::new()),
        Error::Render(String::new()),
        Error::Export(String::new()),
    ]
    .map(|e| e.code());
    assert!(codes.iter().all(|c| *c != 0));
    assert!(codes.windows(2).all(|w| w[0] != w[1]));
    assert!(Look::from_document(b"{}").is_err());
}

/// What PhotoCraft does for a reduced preview: a smaller picture, and every `px` parameter
/// (the effect size included) divided by the reduction.
#[test]
fn a_reduced_preview_shows_the_same_sizes_as_the_full_render() {
    let g = stock();
    let look = look_of(&g, "g.blur");
    let manifest = look.manifest();
    // Lengths follow the canvas, so the host has nothing to rescale for its reduced previews.
    assert!(manifest["params"].as_object().is_some_and(|m| m.values().all(|p| p.get("unit").is_none())), "{manifest}");
    let (w, h) = (128, 96);
    let img = picture(w, h);
    // A blur of 60 units: about six pixels on this canvas.
    let user = json!({ "radius": 60.0 });
    let mut full = img.clone();
    assert_eq!(look.run(&mut full, w, h, 4, RGBA, &params(&user, 0, 0, w, h, w, h)), Ok(()));
    let half = |v: &[f32]| -> Vec<f32> {
        let mut o = Vec::with_capacity(v.len() / 4);
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| v[((2 * y + dy) * w + 2 * x + dx) * 4 + c];
                    o.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4.0);
                }
            }
        }
        o
    };
    let target = half(&full);
    let small = half(&img);
    let (sw, sh) = (w / 2, h / 2);
    // The host's reduced copy has a reduced canvas; a plug-in that measured lengths in pixels
    // would blur it twice as much.
    let preview = |canvas: (usize, usize)| {
        let mut b = small.clone();
        assert_eq!(look.run(&mut b, sw, sh, 4, RGBA, &params(&user, 0, 0, sw, sh, canvas.0, canvas.1)), Ok(()));
        b
    };
    let right = mean_diff(&preview((sw, sh)), &target);
    let naive = mean_diff(&preview((w, h)), &target);
    assert!(right < 0.6 * naive, "preview on the reduced canvas {right} vs pixel lengths {naive}");
}

#[test]
fn the_effect_size_scales_every_length_and_the_overlap_keeps_up() {
    let g = stock();
    let look = look_of(&g, "s.linxen_signature");
    let max = look.max_size();
    assert!((100.0..=1000.0).contains(&max));
    // At the largest size the look reaches no further than the overlap the host provides.
    assert!(look.reach() * max / 100.0 <= f64::from(look.overlap()).max(MAX_OVERLAP) + 1e-6);
    let (w, h) = (64, 48);
    let img = picture(w, h);
    let at = |size: f64| {
        let mut b = img.clone();
        assert_eq!(look.run(&mut b, w, h, 4, RGBA, &params(&json!({ SIZE_KEY: size }), 0, 0, w, h, w, h)), Ok(()));
        b
    };
    let (a, b) = (at(100.0), at(200.0));
    assert!(mean_diff(&a, &b) > 1e-4, "doubling the effect size changes the result");
}
