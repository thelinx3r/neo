//! End-to-end checks of the agent on the stock library.

use std::sync::Arc;

use neodag::{Graph, NodeKind, Origin, Params};
use neofx::{Ctx, Renderer};

use crate::descriptor::{Dim, describe};
use crate::probe::{Step, run};
use crate::{Agent, AgentError, Proposal, Source, Variant};

fn stock() -> Graph {
    neodag::stock::graph().expect("stock graph")
}

fn moved(p: &Proposal, d: Dim) -> f32 {
    p.after.get(d) - p.before.get(d)
}

fn balanced(v: &[Proposal]) -> &Proposal {
    v.iter().find(|p| p.variant == Variant::Balanced).unwrap_or(&v[0])
}

#[test]
fn prompts_become_stacks_that_do_what_they_say() {
    let g = stock();
    let mut agent = Agent::new();

    let v = agent.from_prompt(&g, "warm faded film with heavy grain", None).expect("proposals");
    let p = balanced(&v);
    assert!(!p.blocks.is_empty() && p.blocks.len() <= 6);
    assert!(moved(p, Dim::Warmth) > 0.03, "warmer: {}", p.stack_text());
    assert!(moved(p, Dim::Black) > 0.03, "faded blacks: {}", p.stack_text());
    assert!(moved(p, Dim::Noise) > 0.1, "grain: {}", p.stack_text());
    assert!(p.confidence > 0.3, "{}", p.confidence);
    assert!(p.blocks.iter().all(|b| !b.reason.is_empty()));
    assert!(v.len() >= 2, "more than one way to get there");

    let v = agent.from_prompt(&g, "less contrast, slightly cooler", None).expect("proposals");
    let p = balanced(&v);
    assert!(moved(p, Dim::Contrast) < 0.0 && moved(p, Dim::Warmth) < 0.0, "{}", p.stack_text());

    let v = agent.from_prompt(&g, "warm and moody but no grain", None).expect("proposals");
    for p in &v {
        assert!(moved(p, Dim::Noise) < 0.1, "nothing grainy was asked for: {}", p.stack_text());
    }

    let v = agent.from_prompt(&g, "vaporwave", None).expect("proposals");
    let p = balanced(&v);
    assert!(
        p.blocks.iter().any(
            |b| matches!(&b.source, Source::Existing(id) if g.node(id).is_some_and(|n| n.tags.iter().any(|t| t.starts_with("vapor"))))
        ),
        "a named aesthetic uses the library's look: {}",
        p.stack_text()
    );

    let fine = v.iter().find(|p| p.variant == Variant::FineGrained);
    if let Some(f) = fine {
        assert!(f.blocks.iter().all(|b| matches!(&b.source, Source::Existing(id) if g.level(id) <= 2)));
    }

    match agent.from_prompt(&g, "qqqqq zzzzz", None) {
        Err(AgentError::NotUnderstood { unknown, .. }) => assert!(!unknown.is_empty()),
        other => panic!("nonsense is not understood: {other:?}"),
    }
}

#[test]
fn every_thing_a_prompt_names_gets_a_block_of_its_own() {
    let g = stock();
    let mut agent = Agent::new();
    let tagged = |p: &Proposal, tag: &str| {
        p.blocks.iter().any(|b| matches!(&b.source, Source::Existing(id) if g.node(id).is_some_and(|n| n.tags.iter().any(|t| t == tag))))
    };

    // Three things named: the drawing, the paper and the edge. None is left to a near miss.
    let v = agent.from_prompt(&g, "pencil sketch on rough paper with a torn edge", None).expect("proposals");
    let p = balanced(&v);
    for tag in ["pencil", "paper", "torn"] {
        assert!(tagged(p, tag), "{tag}: {}", p.stack_text());
    }
    assert!(p.blocks.len() <= 5, "{}", p.stack_text());

    // A look named alongside a colour is not dropped for not being that colour.
    let v = agent.from_prompt(&g, "oil painting with gold frame", None).expect("proposals");
    assert!(tagged(balanced(&v), "oil"), "{}", balanced(&v).stack_text());
    let v = agent.from_prompt(&g, "comic book halftone with bold ink", None).expect("proposals");
    assert!(tagged(balanced(&v), "comic"), "{}", balanced(&v).stack_text());

    // Small words inside a phrase are not searched for.
    let v = agent.from_prompt(&g, "moody teal and orange cinema", None).expect("proposals");
    assert!(v.iter().all(|p| !p.stack_text().contains("“and”")), "{}", balanced(&v).stack_text());
}

#[test]
fn a_proposal_becomes_a_connected_renderable_node() {
    let mut g = stock();
    let mut agent = Agent::new();
    let v = agent.from_prompt(&g, "cinematic teal and orange, crushed blacks", None).expect("proposals");
    let p = balanced(&v);
    let before = g.len();
    let id = p.apply(&mut g).expect("apply");
    assert_eq!(g.len(), before + 1);
    g.validate().expect("valid graph");
    let node = g.node(&id).expect("node");
    assert_eq!(node.origin, Origin::Agent);
    assert!(g.level(&id) >= 2, "built on existing nodes");
    let NodeKind::Composite { inputs, macros, .. } = &node.kind else { panic!("composite") };
    assert_eq!(inputs.len(), p.blocks.len());
    assert!(inputs.iter().all(|e| g.node(&e.source).is_some()));
    assert!(macros.iter().any(|m| m.key == crate::INTENSITY));
    // Rendering the node matches what the agent measured.
    let img = Arc::new(neofx::sample::scene(960, 600));
    let mut r = Renderer::default();
    let out = r.render(&g, &id, &Params::default(), &img, &Ctx::full(&img)).expect("render");
    let d = describe(&out);
    assert!((d.get(Dim::Warmth) - p.after.get(Dim::Warmth)).abs() < 0.08);
    // Intensity scales the look: at 0 the picture is (nearly) untouched.
    let change = |intensity: f64, r: &mut Renderer| {
        let mut v = Params::default();
        v.set(crate::INTENSITY, neodag::Value::Num(intensity));
        let o = r.render(&g, &id, &v, &img, &Ctx::full(&img)).expect("render");
        o.data.iter().zip(&img.data).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>()).sum::<f32>() / img.data.len() as f32
    };
    let (none, half, full) = (change(0.0, &mut r), change(0.5, &mut r), change(1.0, &mut r));
    assert!(none < 0.2 * full && half < full, "{none} {half} {full}");
}

#[test]
fn a_reference_is_matched_classified_and_compared() {
    let g = stock();
    let mut agent = Agent::new();
    // A reference made from a known recipe on the same picture: the answer exists.
    let src = Arc::new(neofx::sample::scene(800, 520));
    let recipe = [
        Step::genesis("white_balance", &[("temperature", 0.55), ("tint", 0.1)]),
        Step::genesis("fade", &[("lift", 0.16), ("cut", 0.05)]),
        Step::genesis("grain", &[("amount", 0.55)]),
        Step::genesis("vignette", &[("amount", -0.6)]),
    ];
    let mut r = Renderer::default();
    let hashes = neofx::render::structure_hashes(&g);
    let reference = run(&mut r, &g, &hashes, &recipe, &src, &Ctx::full(&src)).expect("reference");

    let v = agent.from_reference(&g, &reference, Some(&src)).expect("proposals");
    assert!(!v.is_empty());
    assert!(v.windows(2).all(|w| w[0].confidence >= w[1].confidence), "best first");
    let matched = v.iter().find(|p| p.variant == Variant::Matched).expect("a fitted match");
    assert!(matched.confidence > 0.6, "closes most of the gap: {} ({})", matched.confidence, matched.stack_text());
    let goal = describe(&reference);
    for d in [Dim::Warmth, Dim::Saturation, Dim::Noise, Dim::Vignette, Dim::Midtone] {
        let (before, after) = ((matched.before.get(d) - goal.get(d)).abs(), (matched.after.get(d) - goal.get(d)).abs());
        assert!(after < 0.5 * before + 0.01, "{}: {before} -> {after}\n{}", d.label(), matched.stack_text());
    }
    // The concepts it reads the reference as point the way the recipe went: warmer and grainier.
    let lean = |d: Dim| -> f32 {
        matched
            .concepts
            .iter()
            .filter_map(|(k, share)| {
                crate::lexicon::concept(k).map(|c| share * c.look.iter().find(|(x, _)| *x == d).map_or(0.0, |(_, v)| *v))
            })
            .sum()
    };
    assert!(lean(Dim::Warmth) > 0.0 && lean(Dim::Noise) > 0.0, "{:?}", matched.concepts);
    assert!(!matched.similar.is_empty());

    let mut g2 = g.clone();
    let id = matched.apply(&mut g2).expect("apply");
    g2.validate().expect("valid");
    assert_eq!(g2.len(), g.len() + 1 + matched.helpers.len());
    assert!(g2.descendants(&id).iter().any(|a| a.starts_with("g.")), "built from genesis operations");

    // Another picture entirely: the look still carries over.
    let other = neofx::sample::chart(640, 400);
    let v = agent.from_reference(&g, &reference, Some(&other)).expect("proposals");
    assert!(v[0].confidence > 0.3, "{}", v[0].confidence);
}
