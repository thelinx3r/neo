//! `neoset`: NeoSet without a window. Render any node of the NeoDAG onto a picture, see how a
//! node is built, script the NeoDAG with the same commands the studio
//! uses, export PhotoCraft plug-ins, and generate the reference documentation.

/// `println!` that ends the program quietly when the reader has gone away (for example
/// `neoset list | head`), instead of panicking on the closed pipe.
macro_rules! say {
    () => {
        $crate::emit(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::emit(format_args!("{}\n", format_args!($($arg)*)))
    };
}

/// `print!` with the same care as [`say!`].
macro_rules! say_raw {
    ($($arg:tt)*) => {
        $crate::emit(format_args!($($arg)*))
    };
}

/// Writes to standard output; a closed pipe ends the program successfully, other errors are reported once.
fn emit(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    if let Err(e) = std::io::stdout().lock().write_fmt(args) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("neoset: cannot write the output: {e}");
        std::process::exit(1);
    }
}

mod docs;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use neodag::search::folded;
use neodag::{Command, Graph, ParamKind, ParamSpec, Params, Value};
use neofx::{Ctx, Image, Matte, Renderer};
use neosubject::{Method, Model};

/// The PhotoCraft plug-in every exported filter is made from (built by `scripts/build-plugin.sh`).
const PLUGIN_TEMPLATE: &[u8] = include_bytes!("../../../plugins/photocraft-neoset/dist/neoset.wasm");

const HELP: &str = "neoset: NeoSet from the command line

Usage: neoset <command> [arguments] [--file GRAPH.neodag.json]

Commands:
  list [WORDS…] [--level N]           nodes of the NeoDAG (all, or those matching every word)
  show NODE                           a node: description, macros, paths
  stack NODE [--depth N]              how a node is built, as a stack of blocks
  render NODE -o OUT [--in PICTURE]   render a node onto a picture (default: the sample scene)
         [--chart] [--size WxH] [--set KEY=VALUE]…
         [--subject HOW]              how the subject is found when the node works on one: best
                                      (default), instant, precise, none (the whole picture)
                                      or a gray picture that is white where the subject is
  finders                             the ways to find a subject, and which are on this computer
  finders get|remove precise          download the precise finder (free), or delete it
  run SCRIPT.json [--out GRAPH]       run NeoDAG commands from a file (an array, or {\"commands\": […]})
  plugin NODE -o OUT.wasm             make a PhotoCraft filter plug-in of a node
         [--id ID] [--name NAME]
  pack FOLDER [NODE…]                 a PhotoCraft plug-in of every look and signature (or of the
                                      nodes named) in one folder, with a read-me; point PhotoCraft's
                                      Additional Plug-ins Folder at it to install them all
  check [GRAPH.neodag.json]           validate a NeoDAG file
  docs genesis|stock|commands         reference documentation, as Markdown

Options:
  --file GRAPH    work on this NeoDAG instead of the stock library
  -h, --help      this help

Pictures are read at full precision and written as 16-bit PNG (or JPEG for .jpg).";

/// Command-line arguments: positional words and `--name value` options.
#[derive(Debug, Default)]
struct Args {
    words: Vec<String>,
    opts: BTreeMap<String, Vec<String>>,
    flags: Vec<String>,
}

/// Options that take no value.
const FLAGS: &[&str] = &["--chart", "--json", "-h", "--help"];

impl Args {
    fn parse(raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut a = Args::default();
        let mut raw = raw.peekable();
        while let Some(w) = raw.next() {
            if FLAGS.contains(&w.as_str()) {
                a.flags.push(w);
            } else if w.starts_with('-') && w.len() > 1 && w.parse::<f64>().is_err() {
                let v = raw.next().ok_or_else(|| format!("{w} needs a value"))?;
                let key = if w == "-o" { "--out".to_owned() } else { w };
                a.opts.entry(key).or_default().push(v);
            } else {
                a.words.push(w);
            }
        }
        Ok(a)
    }

    fn opt(&self, name: &str) -> Option<&str> {
        self.opts.get(name).and_then(|v| v.last()).map(String::as_str)
    }

    fn all(&self, name: &str) -> &[String] {
        self.opts.get(name).map_or(&[], Vec::as_slice)
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    fn need(&self, name: &str) -> Result<&str, String> {
        self.opt(name).ok_or_else(|| format!("{name} is required"))
    }
}

fn main() -> ExitCode {
    // Options may come before or after the command: the first plain word is the command.
    let mut args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => return fail(&e),
    };
    if args.words.is_empty() || args.flag("-h") || args.flag("--help") || args.words[0] == "help" {
        say!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let cmd = args.words.remove(0);
    let result = match cmd.as_str() {
        "list" => load(&args).map(|g| list(&g, &args)),
        "show" => load(&args).and_then(|g| show(&g, &args)),
        "stack" => load(&args).and_then(|g| stack(&g, &args)),
        "render" => load(&args).and_then(|g| render(&g, &args)),
        "finders" => finders(&args),
        "run" => load(&args).and_then(|g| run(g, &args)),
        "plugin" => load(&args).and_then(|g| plugin(&g, &args)),
        "pack" => load(&args).and_then(|g| pack(&g, &args)),
        "check" => check(&args),
        "docs" => load(&args).and_then(|g| docs::print(&g, args.words.first().map_or("", String::as_str))),
        other => Err(format!("unknown command {other:?} (try neoset --help)")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

fn fail(e: &str) -> ExitCode {
    eprintln!("neoset: {e}");
    ExitCode::FAILURE
}

fn read_graph(path: &Path) -> Result<Graph, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    neodag::io::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn load(args: &Args) -> Result<Graph, String> {
    match args.opt("--file") {
        Some(f) => read_graph(Path::new(f)),
        None => neodag::stock::graph().map_err(|e| format!("stock NeoDAG: {e}")),
    }
}

fn save(g: &Graph, path: &str) -> Result<(), String> {
    std::fs::write(path, neodag::io::to_json(g, None)).map_err(|e| format!("{path}: {e}"))?;
    eprintln!("saved {path}");
    Ok(())
}

fn node_arg<'a>(g: &'a Graph, args: &Args) -> Result<&'a neodag::Node, String> {
    let id = args.words.first().ok_or("which node? give its id (see neoset list)")?;
    g.node(id).ok_or_else(|| {
        let near: Vec<&str> = g
            .nodes()
            .filter(|n| n.id.contains(id.as_str()) || folded(&n.name).contains(&folded(id)))
            .take(5)
            .map(|n| n.id.as_str())
            .collect();
        if near.is_empty() { format!("no node {id:?}") } else { format!("no node {id:?}; did you mean {}?", near.join(", ")) }
    })
}

fn level_name(level: u32) -> String {
    match level {
        0 => "genesis".into(),
        1 => "micro".into(),
        2 => "component".into(),
        n => format!("level {n}"),
    }
}

/// What a node is called in lists: a finished look by that name, anything else by its level.
fn kind_name(n: &neodag::Node, level: u32) -> String {
    if neodag::stock::is_preset(n) { "look".into() } else { level_name(level) }
}

fn list(g: &Graph, args: &Args) {
    let levels = g.levels();
    let want: Option<u32> = args.opt("--level").and_then(|l| l.parse().ok());
    let words: Vec<String> = args.words.iter().map(|w| folded(w)).collect();
    let mut rows: Vec<(u32, &neodag::Node)> = g
        .nodes()
        .map(|n| (levels.get(&n.id).copied().unwrap_or(0), n))
        .filter(|(l, _)| want.is_none_or(|w| w == *l))
        .filter(|(_, n)| {
            let hay = folded(&format!("{} {} {} {} {}", n.id, n.name, n.family, n.tags.join(" "), n.description));
            words.iter().all(|w| hay.contains(w))
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    for (level, n) in &rows {
        say!("{:<26} {:<10} {:<28} {}", n.id, kind_name(n, *level), n.name, n.description);
    }
    eprintln!("{} nodes", rows.len());
}

fn describe_spec(p: &ParamSpec) -> String {
    match &p.kind {
        ParamKind::Number { min, max, default, unit, .. } => format!("{min} … {max}{}, default {default}", unit.suffix()),
        ParamKind::Int { min, max, default, unit } => format!("{min} … {max}{}, default {default}", unit.suffix()),
        ParamKind::Bool { default } => format!("on/off, default {}", if *default { "on" } else { "off" }),
        ParamKind::Choice { options, default } => format!("{} (default {default})", options.join(" | ")),
        ParamKind::Color { default } => format!("color, default {}", hex(*default)),
    }
}

fn hex(c: [f32; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)
}

fn show(g: &Graph, args: &Args) -> Result<(), String> {
    let n = node_arg(g, args)?;
    say!("{} ({})  ·  {}", n.name, n.id, kind_name(n, g.level(&n.id)));
    if !n.description.is_empty() {
        say!("{}", n.description);
    }
    if !n.tags.is_empty() {
        say!("tags: {}", n.tags.join(", "));
    }
    let settings = n.settings();
    if !settings.is_empty() {
        say!("\n{}:", if n.is_genesis() { "settings" } else { "macros" });
        for s in settings {
            say!("  {:<14} {:<22} {}", s.key, s.name, describe_spec(s));
        }
    }
    if !n.is_genesis() {
        say!(
            "\npaths ({}):",
            match n.mode() {
                neodag::Mode::Chain => "chain: each on the result of the one before",
                neodag::Mode::Mix => "mix: each on the input, blended in order",
            }
        );
        for (i, e) in n.inputs().iter().enumerate() {
            let name = g.node(&e.source).map_or(e.source.as_str(), |s| s.name.as_str());
            let opacity = match &e.opacity {
                neodag::Binding::Const(v) => format!("{:.0}%", v.as_f64().unwrap_or(1.0) * 100.0),
                neodag::Binding::Link(l) => format!("{:.0}–{:.0}% by {}", l.from * 100.0, l.to * 100.0, l.macro_key),
            };
            let off = if e.enabled { "" } else { "  (off)" };
            say!("  {}. {name}  {opacity} {}{off}  [edge {}]", i + 1, e.blend.label(), e.id);
            for (k, b) in &e.values {
                let v = match b {
                    neodag::Binding::Const(v) => serde_json::to_string(v).unwrap_or_default(),
                    neodag::Binding::Link(l) => format!("{} → {} by {}", l.from, l.to, l.macro_key),
                };
                say!("       {k} = {v}");
            }
        }
        let users = g.parents(&n.id);
        if !users.is_empty() {
            let names: Vec<&str> = users.iter().filter_map(|(p, _)| g.node(p)).map(|p| p.name.as_str()).collect();
            say!("\nused by: {}", names.join(", "));
        }
    }
    Ok(())
}

fn stack(g: &Graph, args: &Args) -> Result<(), String> {
    let n = node_arg(g, args)?;
    let depth = args.opt("--depth").and_then(|d| d.parse().ok()).unwrap_or(12);
    let b = neodag::stack::build(g, &n.id, depth).ok_or("no stack")?;
    say_raw!("{}", neodag::stack::render_text(&b));
    Ok(())
}

/// Parses `--set key=value` against a node's settings.
fn settings(node: &neodag::Node, sets: &[String]) -> Result<Params, String> {
    let mut p = Params::defaults(node.settings());
    for s in sets {
        let (k, v) = s.split_once('=').ok_or_else(|| format!("--set {s}: use KEY=VALUE"))?;
        let spec = node.settings().iter().find(|p| p.key == k).ok_or_else(|| {
            let keys: Vec<&str> = node.settings().iter().map(|p| p.key.as_str()).collect();
            format!("{} has no setting {k:?} (it has: {})", node.name, keys.join(", "))
        })?;
        let value = match &spec.kind {
            ParamKind::Number { .. } | ParamKind::Int { .. } => Value::Num(v.parse().map_err(|_| format!("{k}: {v:?} is not a number"))?),
            ParamKind::Bool { .. } => Value::Bool(matches!(v, "1" | "true" | "on" | "yes")),
            ParamKind::Choice { .. } => Value::Text(v.to_owned()),
            ParamKind::Color { .. } => Value::Color(parse_color(v).ok_or_else(|| format!("{k}: use #rrggbb"))?),
        };
        p.set(k, spec.coerce(&value).map_err(|e| format!("{k}: {e}"))?);
    }
    Ok(p)
}

fn parse_color(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([c(0)?, c(2)?, c(4)?])
}

fn size(args: &Args) -> Result<[usize; 2], String> {
    match args.opt("--size") {
        None => Ok([1800, 1125]),
        Some(s) => {
            let (w, h) = s.split_once('x').ok_or("--size takes WxH")?;
            let w: usize = w.parse().map_err(|_| "bad --size width")?;
            let h: usize = h.parse().map_err(|_| "bad --size height")?;
            if !(16..=16384).contains(&w) || !(16..=16384).contains(&h) {
                return Err("--size: 16 to 16384 pixels a side".into());
            }
            Ok([w, h])
        }
    }
}

fn picture(args: &Args) -> Result<Image, String> {
    match args.opt("--in") {
        Some(p) => neofx::files::read(Path::new(p)),
        None => {
            let [w, h] = size(args)?;
            Ok(if args.flag("--chart") { neofx::sample::chart(w, h) } else { neofx::sample::scene(w, h) })
        }
    }
}

/// The picture with its subject, as `--subject` asks for it.
fn with_subject(img: Image, how: Option<&str>) -> Result<Image, String> {
    let method = match how {
        // The sample scene knows its subject.
        None if img.subject.is_some() => return Ok(img),
        None => Method::Best,
        Some("none") => return Ok(img.with_subject(None)),
        Some(h) => match Method::from_key(h) {
            Some(m) => m,
            None => {
                let grey = neofx::files::read(Path::new(h)).map_err(|e| format!("--subject {h}: {e}"))?;
                let m = grey.data.iter().map(|p| (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]) * p[3]).collect();
                return Ok(img.with_subject(Some(Arc::new(Matte::new(grey.width, grey.height, m)))));
            }
        },
    };
    let found = neosubject::find(&img, method, &|_| true).map_err(|e| format!("finding the subject: {e}"))?;
    match &found {
        Some(_) => eprintln!("subject found ({})", method.settled().key()),
        None => eprintln!("nothing stands out in this picture: all of it counts as the subject"),
    }
    Ok(img.with_subject(found.map(Arc::new)))
}

fn finders(args: &Args) -> Result<(), String> {
    let model = || match args.words.get(1).map(String::as_str) {
        Some("precise") => Ok(Model::Precise),
        _ => Err("which finder? precise".to_owned()),
    };
    match args.words.first().map(String::as_str) {
        None => {
            let used = Method::Best.settled();
            for m in Method::ALL.into_iter().filter(|m| *m != Method::Best) {
                let state = match m.model() {
                    None => "built in".to_owned(),
                    Some(x) if x.built_in() => "on this computer, built in".to_owned(),
                    Some(x) if x.installed() => "on this computer".to_owned(),
                    Some(x) => format!("a free download of {} ({})", x.size_label(), x.credit()),
                };
                say!("{:<10} {state}{}", m.key(), if m == used { ", in use" } else { "" });
            }
            Ok(())
        }
        Some("get") => {
            let model = model()?;
            eprintln!("{} from {}", model.size_label(), model.url());
            let last = std::sync::atomic::AtomicU32::new(0);
            let progress = |k: f32| {
                let tenth = (k * 10.0) as u32;
                if last.fetch_max(tenth, std::sync::atomic::Ordering::Relaxed) < tenth {
                    eprintln!("{}%", tenth * 10);
                }
                true
            };
            neosubject::download(model, &progress).map_err(|e| e.to_string())?;
            say!("ready: {}", model.path().unwrap_or_default().display());
            Ok(())
        }
        Some("remove") => {
            let model = model()?;
            let downloaded = model.path().is_some_and(|p| p.is_file());
            model.remove().map_err(|e| e.to_string())?;
            if model.built_in() {
                if downloaded {
                    say!("removed the copy you downloaded; the one that came with NeoSet stays");
                } else {
                    return Err(format!("{} came with NeoSet and stays: it goes with the package that brought it", args.words[1]));
                }
            }
            Ok(())
        }
        Some(other) => Err(format!("finders {other}? get or remove")),
    }
}

fn render(g: &Graph, args: &Args) -> Result<(), String> {
    let n = node_arg(g, args)?;
    let out = PathBuf::from(args.need("--out")?);
    let values = settings(n, args.all("--set"))?;
    let img = picture(args)?;
    let input = Arc::new(if g.needs_subject(&n.id) { with_subject(img, args.opt("--subject"))? } else { img });
    let t = Instant::now();
    let img = Renderer::new(1 << 30).render(g, &n.id, &values, &input, &Ctx::look(&input)).map_err(|e| e.to_string())?;
    let took = t.elapsed();
    neofx::files::write(&img, &out)?;
    eprintln!("{} → {} ({}×{}, {:.0} ms)", n.name, out.display(), img.width, img.height, took.as_secs_f64() * 1000.0);
    Ok(())
}

fn run(mut g: Graph, args: &Args) -> Result<(), String> {
    let path = args.words.first().ok_or("which script? neoset run script.json")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let list = match json {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(mut o) => match o.remove("commands") {
            Some(serde_json::Value::Array(a)) => a,
            _ => return Err(format!("{path}: expected an array of commands, or {{\"commands\": [...]}}")),
        },
        _ => return Err(format!("{path}: expected an array of commands")),
    };
    for (i, c) in list.into_iter().enumerate() {
        let cmd: Command = serde_json::from_value(c).map_err(|e| format!("command {}: {e}", i + 1))?;
        let outcome = cmd.apply(&mut g).map_err(|e| format!("command {} ({}): {e}", i + 1, cmd.id()))?;
        say!("{:>3}. {:<24} {}", i + 1, cmd.id(), outcome.message);
    }
    match args.opt("--out") {
        Some(out) => save(&g, out),
        None => {
            eprintln!("every command ran; nothing saved (add --out GRAPH.neodag.json)");
            Ok(())
        }
    }
}

fn plugin(g: &Graph, args: &Args) -> Result<(), String> {
    let n = node_arg(g, args)?;
    let out = args.need("--out")?;
    let mut meta = photocraft_neoset::PluginMeta::for_node(n);
    if let Some(id) = args.opt("--id") {
        id.clone_into(&mut meta.id);
    }
    if let Some(name) = args.opt("--name") {
        name.clone_into(&mut meta.name);
    }
    eprintln!("making {} and running it the way PhotoCraft will…", meta.name);
    let e = photocraft_neoset::export_checked(PLUGIN_TEMPLATE, g, &n.id, meta).map_err(|e| e.to_string())?;
    std::fs::write(out, &e.module).map_err(|err| format!("{out}: {err}"))?;
    say!("{out}: {} bytes", e.module.len());
    if let Some(c) = e.cost {
        say!("cost: about {:.0} instructions per RGBA pixel, {:.0}% of PhotoCraft's allowance", c.per_pixel, c.budget_share() * 100.0);
    }
    for w in &e.warnings {
        say!("note: {w}");
    }
    Ok(())
}

fn pack(g: &Graph, args: &Args) -> Result<(), String> {
    use photocraft_neoset::pack;
    let (dir, named) = args.words.split_first().ok_or("which folder? (neoset pack FOLDER)")?;
    let nodes: Vec<String> = if named.is_empty() { pack::ready_made(g) } else { named.to_vec() };
    if let Some(missing) = nodes.iter().find(|id| g.node(id).is_none()) {
        return Err(format!("no node {missing:?}"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    eprintln!("making {} plug-ins and running each the way PhotoCraft will…", nodes.len());
    let items = pack::pack(PLUGIN_TEMPLATE, g, &nodes);
    let dir = Path::new(dir);
    let mut made = 0;
    for i in &items {
        match &i.result {
            Ok(e) => {
                let path = dir.join(&i.file);
                std::fs::write(&path, &e.module).map_err(|err| format!("{}: {err}", path.display()))?;
                made += 1;
            }
            Err(e) => say!("not in the pack: {}: {e}", i.name),
        }
    }
    let readme = dir.join("READ ME.txt");
    std::fs::write(&readme, pack::read_me(&items)).map_err(|e| format!("{}: {e}", readme.display()))?;
    say!("{made} of {} plug-ins written to {}; see {}", items.len(), dir.display(), readme.display());
    Ok(())
}

fn check(args: &Args) -> Result<(), String> {
    let g = match args.words.first().or(args.opts.get("--file").and_then(|v| v.last())) {
        Some(f) => read_graph(Path::new(f))?,
        None => neodag::stock::graph().map_err(|e| e.to_string())?,
    };
    g.validate().map_err(|e| e.to_string())?;
    let mut by_level: BTreeMap<u32, usize> = BTreeMap::new();
    for l in g.levels().values() {
        *by_level.entry(*l).or_default() += 1;
    }
    let summary: Vec<String> = by_level.iter().map(|(l, n)| format!("{n} {}", level_name(*l))).collect();
    let looks = g.nodes().filter(|n| neodag::stock::is_preset(n)).count();
    say!("valid NeoDAG: {}; {looks} finished looks", summary.join(", "));
    let needs_all = |id: &str| g.unmeasured(id).as_ref().unwrap_or(&g).needs_full_frame(id);
    let frame: Vec<&str> = g.nodes().filter(|n| !n.is_genesis() && needs_all(&n.id)).map(|n| n.id.as_str()).collect();
    if !frame.is_empty() {
        say!("{} nodes need the whole frame and cannot become PhotoCraft plug-ins: {}", frame.len(), frame.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Args {
        Args::parse(s.split_whitespace().map(str::to_owned)).unwrap_or_default()
    }

    #[test]
    fn options_values_and_words_are_told_apart() {
        let a = args("s.neon_noir -o out.png --set noir=0.7 --set dream=-0.2 --chart");
        assert_eq!(a.words, vec!["s.neon_noir"]);
        assert_eq!(a.opt("--out"), Some("out.png"));
        assert_eq!(a.all("--set"), ["noir=0.7", "dream=-0.2"]);
        assert!(a.flag("--chart"));
    }

    #[test]
    fn settings_are_checked_against_the_node() {
        let g = neodag::stock::graph().unwrap_or_default();
        let Some(n) = g.node("s.neon_noir") else { return };
        let key = n.settings().first().map(|s| s.key.clone()).unwrap_or_default();
        let p = settings(n, &[format!("{key}=0.25")]);
        assert!(p.is_ok_and(|p| (p.num(&key) - 0.25).abs() < 1e-9));
        assert!(settings(n, &["nope=1".into()]).is_err());
        assert!(settings(n, &[format!("{key}=loud")]).is_err());
    }

    #[test]
    fn colours_read_as_hex() {
        assert_eq!(parse_color("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(parse_color("ff8000"), None);
    }
}
