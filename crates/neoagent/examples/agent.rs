//! Prints NeoAgent's proposals for prompts given on the command line (or a built-in set).
//!
//! `cargo run -p neoagent --example agent -- "warm faded film with heavy grain"`

use neoagent::Agent;
use neoagent::descriptor::Dim;

fn main() {
    let g = match neodag::stock::graph() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("stock graph: {e}");
            return;
        }
    };
    let mut agent = Agent::new();
    let t = std::time::Instant::now();
    if let Err(e) = agent.prepare(&g) {
        eprintln!("prepare: {e}");
        return;
    }
    println!("library measured in {:?}", t.elapsed());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let prompts: Vec<String> = if args.is_empty() {
        [
            "warm faded film with heavy grain",
            "less contrast, slightly cooler",
            "vaporwave",
            "cyberpunk night city",
            "noir",
            "broken vhs tape",
            "dreamy pastel",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    } else {
        args
    };
    for prompt in prompts {
        println!("\n=== {prompt}");
        let t = std::time::Instant::now();
        match agent.from_prompt(&g, &prompt, None) {
            Ok(v) => {
                println!("({:?})", t.elapsed());
                for p in v {
                    print!("{}", p.stack_text());
                    println!("   confidence {:.2} · {}", p.confidence, p.notes.join(" "));
                    let moved: Vec<String> = Dim::ALL
                        .iter()
                        .filter(|d| (p.after.get(**d) - p.before.get(**d)).abs() > 0.03)
                        .map(|d| format!("{} {:+.2}", d.label(), p.after.get(*d) - p.before.get(*d)))
                        .collect();
                    println!("   moved: {}", moved.join(", "));
                }
            }
            Err(e) => println!("error: {e}"),
        }
    }
}
