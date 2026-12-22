//! Prints the ready-made controls every look opens with.
use neodag::{controls, project, stock};

fn main() -> neodag::Result<()> {
    let lib = stock::graph()?;
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    for n in lib.composites() {
        if lib.level(&n.id) < 3 || !(wanted.is_empty() || wanted.contains(&n.id)) {
            continue;
        }
        let mut g = lib.clone();
        project::open(&mut g, &n.id)?;
        let Some(look) = g.node(project::LOOK) else { continue };
        println!("{} ({} blocks)", n.id, look.inputs().len());
        for m in look.settings() {
            println!("    [{:<7}] {:<28} {} target(s)", m.group, m.name, controls::targets(&g, &m.key).len());
        }
    }
    Ok(())
}
