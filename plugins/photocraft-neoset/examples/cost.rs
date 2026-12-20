//! Measures nodes in PhotoCraft's interpreter, at their defaults, lowest and highest settings:
//! `cargo run --release -p photocraft-neoset --example cost -- node…` (after
//! `scripts/build-plugin.sh`, which refreshes the template).
use serde_json::json;

fn main() {
    let Ok(template) = std::fs::read("plugins/photocraft-neoset/dist/neoset.wasm") else {
        eprintln!("run from the repository root, after scripts/build-plugin.sh");
        return;
    };
    let Ok(g) = neodag::stock::graph() else { return };
    for root in std::env::args().skip(1) {
        let Some(node) = g.node(&root) else {
            eprintln!("no node {root}");
            continue;
        };
        let meta = photocraft_neoset::PluginMeta::for_node(node);
        let out = match photocraft_neoset::export(&template, &g, &root, meta) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("{root}: {e}");
                continue;
            }
        };
        let mut lo = serde_json::Map::new();
        let mut hi = serde_json::Map::new();
        for (k, p) in out.manifest["params"].as_object().into_iter().flatten() {
            if matches!(p["type"].as_str(), Some("number" | "int")) {
                lo.insert(k.clone(), p["min"].clone());
                hi.insert(k.clone(), p["max"].clone());
            }
        }
        let row: Vec<String> = [json!({}), json!(lo), json!(hi)]
            .iter()
            .map(|s| match photocraft_neoset::measure::measure(&out.module, std::slice::from_ref(s)) {
                Ok(c) => format!("{:>8.0}", c.per_pixel),
                Err(e) => format!("error {e}"),
            })
            .collect();
        println!("{root:<24} default/lowest/highest per pixel: {}", row.join(" "));
    }
}
