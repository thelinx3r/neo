//! Times the fixed (per band) work of a plug-in natively: `cargo run --release -p
//! photocraft-neoset --example fixed_cost -- [node]`.
use std::time::Instant;

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| "x.linxen_odyssey".into());
    let Ok(g) = neodag::stock::graph() else { return };
    let Ok(file) = neodag::io::bundle(&g, &root) else { return };
    let meta = photocraft_neoset::PluginMeta {
        id: "a.b".into(),
        name: "x".into(),
        version: String::new(),
        author: String::new(),
        description: String::new(),
    };
    let doc = photocraft_neoset::Payload {
        format: "neoset-plugin".into(),
        version: 1,
        plugin: meta,
        root: root.clone(),
        graph: Some(file),
        fuse: false,
    };
    let Ok(doc) = serde_json::to_vec(&doc) else { return };
    let n = 100u32;
    let time = |label: &str, f: &mut dyn FnMut()| {
        let t = Instant::now();
        for _ in 0..n {
            f();
        }
        println!("{label:<24} {:>9.1} µs", t.elapsed().as_secs_f64() * 1e6 / f64::from(n));
    };
    println!("{root}: payload {} bytes", doc.len());
    time("Graph::new", &mut || drop(neodag::Graph::new()));
    time("parse payload", &mut || drop(serde_json::from_slice::<photocraft_neoset::Payload>(&doc)));
    time("Look::from_document", &mut || drop(photocraft_neoset::Look::from_document(&doc)));
    let Ok(look) = photocraft_neoset::Look::from_document(&doc) else { return };
    time("structure hashes", &mut || drop(neofx::render::structure_hashes_of(&look.graph, &root)));
    time("graph.validate", &mut || drop(look.graph.validate()));
    let p = br#"{"_image":{"x":0,"y":0,"canvasWidth":2,"canvasHeight":2,"overlap":0}}"#;
    time("run 2×2", &mut || {
        let mut b = vec![0.5f32; 16];
        drop(look.run(&mut b, 2, 2, 4, 8 | 256 | (3 << 16), p));
    });
}
