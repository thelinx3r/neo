//! Engine-wide guarantees, checked over the whole catalog.

use std::sync::Arc;

use neodag::{Category, Params, Value, catalog};

use crate::image::{Ctx, Image};
use crate::matte::Matte;
use crate::ops::kernel;
use crate::render::{RenderError, Renderer};
use crate::sample;

fn test_image() -> Image {
    sample::scene(96, 64)
}

#[test]
fn every_genesis_operation_has_a_kernel() {
    for s in catalog().all() {
        assert!(kernel(&s.op).is_some(), "no kernel for {}", s.op);
    }
}

#[test]
fn every_kernel_gives_finite_pixels_of_the_same_size_at_its_domain_corners() {
    let img = test_image();
    let ctx = Ctx::full(&img);
    for s in catalog().all() {
        let k = kernel(&s.op).expect("kernel");
        for t in [0.0, 0.5, 1.0] {
            let mut p = Params::defaults(&s.params);
            for spec in &s.params {
                if let Some(x) = spec.from_unit(t) {
                    p.set(&spec.key, Value::Num(x));
                }
            }
            let out = k(&img, &p, &ctx);
            assert_eq!((out.width, out.height, out.data.len()), (img.width, img.height, img.data.len()), "{} changed the size", s.op);
            assert!(out.data.iter().flatten().all(|v| v.is_finite()), "{} produced a non-finite sample at t={t}", s.op);
        }
    }
}

#[test]
fn every_default_genesis_node_visibly_changes_the_image() {
    // Large enough for sparse effects (dust specks, scratches) to land somewhere.
    let img = sample::scene(192, 128);
    for s in catalog().all() {
        let k = kernel(&s.op).expect("kernel");
        // The cut-out effects work around a balloon of a few pixels, so their lengths have to be as
        // small as the picture is.
        let ctx = if s.category == Category::Cutout { Ctx::look(&img) } else { Ctx::full(&img) };
        let out = k(&img, &Params::defaults(&s.params), &ctx);
        let diff: f32 = out.data.iter().zip(&img.data).map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>()).sum::<f32>()
            / img.data.len() as f32;
        assert!(diff > 1e-3, "{}'s defaults show no effect (mean change {diff})", s.op);
    }
}

/// The central promise behind PhotoCraft plug-ins: a band rendered on its own (with its declared
/// reach as margin) equals the same rows of a whole-image render.
#[test]
fn band_renders_match_whole_image_renders() {
    let img = sample::scene(160, 120);
    let whole_ctx = Ctx::full(&img);
    for s in catalog().all().iter().filter(|s| !s.full_frame) {
        let k = kernel(&s.op).expect("kernel");
        let p = Params::defaults(&s.params);
        let whole = k(&img, &p, &whole_ctx);
        let reach = (s.reach.fixed + s.reach.terms.iter().map(|(key, f)| f * p.num(key).abs()).sum::<f64>()).ceil() as usize + 1;
        // A band: rows 40..80 and columns 32..128, padded by the reach (clamped to the image).
        let (y0, y1, x0, x1) = (40usize, 80usize, 32usize, 128usize);
        let (py0, py1) = (y0.saturating_sub(reach), (y1 + reach).min(img.height));
        let (px0, px1) = (x0.saturating_sub(reach), (x1 + reach).min(img.width));
        let (bw, bh) = (px1 - px0, py1 - py0);
        let mut band = Vec::with_capacity(bw * bh);
        for y in py0..py1 {
            band.extend_from_slice(&img.data[y * img.width + px0..y * img.width + px1]);
        }
        let band = Image::from_pixels(bw, bh, band);
        let ctx = Ctx { origin: [px0 as i64, py0 as i64], ..whole_ctx };
        let out = k(&band, &p, &ctx);
        let mut worst = 0.0f32;
        for y in y0..y1 {
            for x in x0..x1 {
                let a = whole.data[y * img.width + x];
                let b = out.data[(y - py0) * bw + (x - px0)];
                for c in 0..4 {
                    worst = worst.max((a[c] - b[c]).abs());
                }
            }
        }
        assert!(worst < 2e-3, "{}: band differs from the whole render by {worst}", s.op);
    }
}

#[test]
fn a_reduced_preview_resembles_the_full_render() {
    // Scale-true lengths: blurring a half-size image by half the radius looks like the half-size
    // version of the full blur.
    let full = sample::scene(200, 120);
    let half = full.downscale(100);
    let spec = catalog().get("blur").expect("blur");
    let p = Params::defaults(&spec.params);
    let k = kernel("blur").expect("kernel");
    let big = k(&full, &p, &Ctx::full(&full)).downscale(100);
    let small = k(&half, &p, &Ctx::preview(&half, 0.5));
    let mean: f32 = big.data.iter().zip(&small.data).map(|(a, b)| (a[0] - b[0]).abs()).sum::<f32>() / big.len() as f32;
    assert!(mean < 0.02, "preview drifts from the full render by {mean}");
}

#[test]
fn the_cache_reuses_unchanged_steps_of_a_chain() {
    let mut g = neodag::Graph::new();
    let mut n = neodag::Node::composite("t.chain", "Chain", neodag::Mode::Chain);
    if let Some(i) = n.inputs_mut() {
        i.push(neodag::Edge::to("g.blur").set("radius", 3.0));
        i.push(neodag::Edge::to("g.grain"));
    }
    g.insert(n).expect("insert");
    let img = Arc::new(test_image());
    let ctx = Ctx::full(&img);
    let mut r = Renderer::default();
    r.render(&g, "t.chain", &Params::default(), &img, &ctx).expect("render");
    let misses = r.misses;
    // Change only the last step: the blur comes from the cache.
    let e = g.node("t.chain").map(|n| n.inputs()[1].id).unwrap_or(0);
    g.update_edge("t.chain", e, |e| {
        e.values.insert("amount".into(), neodag::Binding::num(0.9));
    })
    .expect("edit");
    r.render(&g, "t.chain", &Params::default(), &img, &ctx).expect("render");
    assert!(r.hits >= 1, "the unchanged blur was reused");
    assert_eq!(r.misses - misses, 2, "only the changed grain and its parent re-rendered");
}

#[test]
fn every_stock_node_renders_finite_and_changes_the_image() {
    let g = neodag::stock::graph().expect("stock");
    let img = Arc::new(sample::scene(128, 80));
    let ctx = Ctx::full(&img);
    let mut r = Renderer::default();
    for n in g.composites() {
        let out = r.render(&g, &n.id, &Params::default(), &img, &ctx).unwrap_or_else(|e| panic!("{}: {e}", n.id));
        assert!(out.data.iter().flatten().all(|v| v.is_finite()), "{} produced a non-finite sample", n.id);
        let diff: f32 =
            out.data.iter().zip(&img.data).map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>()).sum::<f32>() / img.len() as f32;
        assert!(diff > 1e-3, "{} leaves the image unchanged", n.id);
    }
}

#[test]
fn macros_reach_into_the_look() {
    // Turning a look's macro from its minimum to its maximum changes the rendered result.
    let g = neodag::stock::graph().expect("stock");
    let img = Arc::new(sample::scene(96, 64));
    // Up close, and with the look shrunk to fit so small a picture.
    let views = [Ctx::full(&img), Ctx::look(&img)];
    let mut r = Renderer::default();
    let mut idle = Vec::new();
    for n in g.composites().into_iter().filter(|n| !n.settings().is_empty()) {
        for m in n.settings() {
            let mut lo = Params::default();
            lo.set(&m.key, Value::Num(m.from_unit(0.0).unwrap_or(0.0)));
            let mut hi = Params::default();
            hi.set(&m.key, Value::Num(m.from_unit(1.0).unwrap_or(1.0)));
            let mut at = |p: &Params, ctx: &Ctx| r.render(&g, &n.id, p, &img, ctx).expect("render");
            if views.iter().all(|ctx| at(&lo, ctx).data == at(&hi, ctx).data) {
                idle.push(format!("{}: {}", n.id, m.key));
            }
        }
    }
    assert!(idle.is_empty(), "controls that do nothing: {idle:?}");
}

#[test]
fn every_look_answers_its_controls_and_stays_a_picture_at_their_ends() {
    // Whatever one control is set to, what the picture shows can still be made out: some of its
    // light and dark is left, and it has not gone black or white. And whoever moves a control from
    // one end to the other sees it: a control that hardly does anything looks broken.
    // The subject is as large as in most photos: a cut-out on a plain page is mostly page.
    let g = neodag::stock::graph().expect("stock");
    let (w, h) = (180, 120);
    let disc = |i: usize| f32::from(u8::from(((i % w) as f32 - 90.0).hypot((i / w) as f32 - 63.0) < 45.0));
    let img = Arc::new(sample::scene(w, h).with_subject(Some(Arc::new(Matte::new(w, h, (0..w * h).map(disc).collect())))));
    // With the look shrunk to fit so small a picture, and up close, where its finest lines and dots show.
    let views = [Ctx::look(&img), Ctx::full(&img)];
    let mut r = Renderer::default();
    let (mut lost, mut timid) = (Vec::new(), Vec::new());
    for n in g.nodes().filter(|n| neodag::stock::is_preset(n)) {
        for m in n.settings() {
            let mut at = |end: f64, ctx: &Ctx| {
                let mut p = Params::default();
                p.set(&m.key, Value::Num(m.from_unit(end).unwrap_or(end)));
                r.render(&g, &n.id, &p, &img, ctx).expect("render")
            };
            let ends = views.each_ref().map(|ctx| [at(0.0, ctx), at(1.0, ctx)]);
            for (end, out) in ["lowest", "highest"].iter().zip(&ends[0]) {
                let l: Vec<f32> = out.data.iter().map(|c| crate::color::luma(*c)).collect();
                let mean = l.iter().sum::<f32>() / l.len() as f32;
                let spread = (l.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / l.len() as f32).sqrt();
                if !(0.06..=0.92).contains(&mean) || spread < 0.05 {
                    lost.push(format!("{} with {} at its {end}: mean {mean:.2}, spread {spread:.2}", n.id, m.key));
                }
            }
            // Either all of the picture changes a little, or a small part of it (a few drawn stars) a lot.
            let seen = ends.iter().any(|[lo, hi]| {
                let by: Vec<f32> =
                    lo.data.iter().zip(&hi.data).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>() / 3.0).collect();
                let share = |v: f32| v / by.len() as f32;
                share(by.iter().sum()) > 0.006 || share(by.iter().filter(|v| **v > 0.2).count() as f32) > 0.008
            });
            if !seen {
                timid.push(format!("{} hardly shows {}", n.id, m.key));
            }
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    assert!(timid.is_empty(), "{}", timid.join("\n"));
}

#[test]
fn colour_only_operations_ignore_position() {
    // A pixel's result depends on its colour alone, whatever else is in the picture or where.
    let img = test_image();
    let shifted = Image::from_pixels(img.width, img.height, img.data.iter().rev().copied().collect());
    for op in crate::ops::POINTWISE {
        let spec = catalog().get(op).unwrap_or_else(|| panic!("{op} is not in the catalog"));
        let p = Params::defaults(&spec.params);
        let k = kernel(op).expect("kernel");
        let a = k(&img, &p, &Ctx::full(&img));
        let b = k(&shifted, &p, &Ctx { origin: [37, 11], ..Ctx::full(&shifted) });
        assert!(a.data.iter().rev().zip(&b.data).all(|(x, y)| x == y), "{op} depends on more than the pixel's color");
    }
}

#[test]
fn a_fused_colour_run_matches_the_exact_render() {
    let mut g = neodag::Graph::new();
    let mut n = neodag::Node::composite("t.grade", "Grade", neodag::Mode::Chain);
    if let Some(i) = n.inputs_mut() {
        i.push(neodag::Edge::to("g.exposure").set("ev", 0.2));
        i.push(neodag::Edge::to("g.contrast").set("amount", 0.5));
        i.push(neodag::Edge::to("g.saturation").set("amount", 0.15));
        i.push(neodag::Edge::to("g.blur").set("radius", 2.0));
        i.push(neodag::Edge::to("g.fade").set("lift", 0.2));
        i.push(neodag::Edge::to("g.white_balance").set("temperature", 0.3));
    }
    g.insert(n).expect("insert");
    let img = Arc::new(sample::scene(160, 100));
    let ctx = Ctx::full(&img);
    let exact = Renderer::new(0).render(&g, "t.grade", &Params::default(), &img, &ctx).expect("render");
    let fused = Renderer::new(0).fused(true).render(&g, "t.grade", &Params::default(), &img, &ctx).expect("render");
    let worst = exact.to_rgba8().iter().zip(fused.to_rgba8()).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
    assert!(worst <= 1, "the fused grade differs by {worst} levels");
    assert!(exact.data != img.data, "the grade changes the picture");
}

/// Seeded noise gives bit for bit the values of the plain functions.
#[test]
fn seeded_noise_matches_the_plain_noise_exactly() {
    use crate::noise::{FbmNoise, ValueNoise, fbm, value2};
    for seed in [0, 99, u64::MAX] {
        let one = ValueNoise::new(seed);
        let octaves = FbmNoise::new(3, seed);
        for i in 0..4000 {
            let x = -2000.0 + (i % 80) as f64 * 51.37 + (i as f64 * 0.618).fract();
            let y = -50.0 + (i / 80) as f64 * 1.11 + (i as f64 * 0.414).fract();
            assert_eq!(one.value2(x, y).to_bits(), value2(x, y, seed).to_bits(), "value at {x}, {y}");
            assert_eq!(octaves.at(x, y).to_bits(), fbm(x, y, 3, seed).to_bits(), "fbm at {x}, {y}");
        }
    }
}

#[test]
fn a_render_that_is_called_off_goes_on_from_where_it_was() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut g = neodag::Graph::new();
    let mut n = neodag::Node::composite("t.chain", "Chain", neodag::Mode::Chain);
    if let Some(i) = n.inputs_mut() {
        for radius in [2.0, 3.0, 4.0] {
            i.push(neodag::Edge::to("g.blur").set("radius", radius));
        }
    }
    g.insert(n).expect("insert");
    let img = Arc::new(test_image());
    let ctx = Ctx::full(&img);
    // Calls it off once, before the last blur: the chain itself is the first thing asked about.
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let mut r = Renderer::default().stopped_by(move || count.fetch_add(1, Ordering::Relaxed) == 3);
    assert_eq!(r.render(&g, "t.chain", &Params::default(), &img, &ctx).err(), Some(RenderError::Stopped));
    let hits = r.hits;
    let out = r.render(&g, "t.chain", &Params::default(), &img, &ctx).expect("render");
    assert_eq!(r.hits - hits, 2, "the first two blurs were kept");
    let whole = Renderer::default().render(&g, "t.chain", &Params::default(), &img, &ctx).expect("render");
    assert_eq!(out.data, whole.data, "and the picture is the same");
}

#[test]
fn a_picture_is_known_by_its_pixels_whatever_its_subject() {
    let bare = sample::scene(60, 40).with_subject(None);
    let half = |k: usize| Arc::new(Matte::new(60, 40, (0..60 * 40).map(|i| f32::from(u8::from(i % 60 < k))).collect()));
    let (a, b) = (bare.clone().with_subject(Some(half(20))), bare.clone().with_subject(Some(half(30))));
    assert_eq!([a.pixels(), b.pixels()], [bare.fp; 2]);
    assert!(a.fp != b.fp && a.fp != bare.fp && b.fp != bare.fp);
    assert_eq!(a.with_subject(None).fp, bare.fp, "taking the subject away leads back");
}

/// A picture with a grey ground and, as its subject, a box `x0..x1` by `y0..y1` whose left half is
/// red and right half blue.
fn boxed(w: usize, h: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> Image {
    let inside = |i: usize| x.contains(&(i % w)) && y.contains(&(i / w));
    let half = (x.start + x.end) / 2;
    let data = (0..w * h)
        .map(|i| match inside(i) {
            true if i % w < half => [0.9, 0.1, 0.1, 1.0],
            true => [0.1, 0.1, 0.9, 1.0],
            false => [0.5, 0.5, 0.5, 1.0],
        })
        .collect();
    let matte = Matte::new(w, h, (0..w * h).map(|i| f32::from(u8::from(inside(i)))).collect());
    Image::from_pixels(w, h, data).with_subject(Some(Arc::new(matte)))
}

fn placed(img: &Image, values: &[(&str, Value)]) -> (Arc<Image>, crate::matte::Extent) {
    let g = neodag::Graph::new();
    let mut p = Params::default();
    for (k, v) in values {
        p.set(k, v.clone());
    }
    let img = Arc::new(img.clone());
    let out = Renderer::default().render(&g, "g.place_subject", &p, &img, &Ctx::look(&img)).expect("render");
    let ext = out.subject.as_ref().and_then(|m| m.extent()).expect("still has a subject");
    (out, ext)
}

#[test]
fn a_small_subject_fills_the_frame_and_its_outline_goes_with_it() {
    let img = boxed(120, 80, 10..26, 8..28);
    let (out, e) = placed(&img, &[]);
    assert!(e.height() > 40.0, "much larger: {e:?}");
    assert!(e.x0 > 0.0 && e.y0 > 0.0 && e.x1 < 120.0 && e.y1 < 80.0, "all of it in the picture: {e:?}");
    assert!((e.x0 + e.x1 - 120.0).abs() < 3.0 && (e.y0 + e.y1 - 80.0).abs() < 3.0, "in the middle: {e:?}");
    assert!(out.at(52, 40)[0] > 0.7 && out.at(68, 40)[2] > 0.7, "the subject itself is there");
    // Where it was, the ground closes.
    let hole = out.at(14, 12);
    assert!((hole[0] - 0.5).abs() < 0.08 && (hole[2] - 0.5).abs() < 0.08, "{hole:?}");
    // Halfway there, it is halfway.
    let (_, half) = placed(&img, &[("fill", Value::Num(0.5))]);
    assert!(half.height() > 22.0 && half.height() < e.height() - 4.0, "{half:?}");
}

#[test]
fn what_the_picture_cuts_off_stays_at_its_edge() {
    // Someone cut off by the foot of the picture, someone cut off at both sides.
    let (_, e) = placed(&boxed(120, 80, 20..44, 40..80), &[]);
    assert!(e.y1 >= 79.0 && e.height() > 50.0, "{e:?}");
    let (_, e) = placed(&boxed(120, 80, 20..44, 40..80), &[("size", Value::Num(0.6))]);
    assert!(e.y1 >= 79.0 && e.height() < 50.0, "also when made smaller by hand: {e:?}");
    let (_, e) = placed(&boxed(120, 80, 0..120, 30..60), &[]);
    assert!(e.x0 <= 0.0 && e.x1 >= 120.0, "{e:?}");
    let close = boxed(120, 80, 0..120, 0..80);
    let hole = |i: usize| f32::from(u8::from((i % 120).abs_diff(90) > 6 || (i / 120).abs_diff(12) > 6));
    let close = close.with_subject(Some(Arc::new(Matte::new(120, 80, (0..120 * 80).map(hole).collect()))));
    assert_eq!(placed(&close, &[]).0.data, close.data, "a close-up is not cropped any further");
}

#[test]
fn a_subject_can_be_moved_mirrored_and_turned_by_hand() {
    let img = boxed(120, 80, 40..60, 30..50);
    let still = ("fill", Value::Num(0.0));
    let (out, e) = placed(&img, std::slice::from_ref(&still));
    assert_eq!((e.x0, e.x1), (40.0, 60.0));
    assert_eq!(out.data, img.data, "nothing asked for, nothing done");
    let (_, e) = placed(&img, &[still.clone(), ("x", Value::Num(0.5)), ("size", Value::Num(0.5))]);
    assert!((e.x0 - 75.0).abs() < 1.6 && (e.width() - 10.0).abs() < 1.6, "{e:?}");
    let (out, _) = placed(&img, &[still.clone(), ("mirror", Value::Bool(true))]);
    assert!(out.at(45, 40)[2] > 0.7 && out.at(55, 40)[0] > 0.7, "the blue half is on the left now");
    let (out, _) = placed(&img, &[still, ("turn", Value::Num(90.0))]);
    assert!(out.at(50, 34)[0] > 0.7 && out.at(50, 46)[2] > 0.7, "a quarter turn puts the left half on top");
}

#[test]
fn blocks_after_a_move_work_on_the_subject_where_it_now_is() {
    let mut g = neodag::Graph::new();
    let mut n = neodag::Node::composite("t.moved", "Moved", neodag::Mode::Chain);
    if let Some(i) = n.inputs_mut() {
        i.push(neodag::Edge::to("g.place_subject"));
        let mut grey = neodag::Edge::to("g.monochrome");
        grey.mask = Some(neodag::Mask::subject());
        i.push(grey);
    }
    g.insert(n).expect("insert");
    let img = Arc::new(boxed(120, 80, 10..26, 8..28));
    let out = Renderer::default().render(&g, "t.moved", &Params::default(), &img, &Ctx::look(&img)).expect("render");
    let p = out.at(52, 40);
    assert!((p[0] - p[2]).abs() < 0.02, "the moved subject is gray: {p:?}");
}
