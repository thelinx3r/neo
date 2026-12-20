//! `neoset-studio [file.neodag.json] [options]`: opens NeoSet Studio.

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use neoset_studio::{BottomTab, Options, SideTab, Studio};

const HELP: &str = "NeoSet Studio: the NeoDAG editor

Usage: neoset-studio [FILE.neodag.json] [options]

Options:
  --picture FILE      preview on this picture (PNG, JPEG or WebP)
  --select NODE       select a node (by id) at start
  --pin NODE          keep previewing a node while editing others
  --stack | --graph   show the stack or the graph below the preview
  --whole-graph       show the whole NeoDAG in the graph view
  --agent PROMPT      ask NeoAgent at start, and preview its first proposal
  --compare           start with the before/after split
  --brightness B      interface brightness for this run: medium (default) or dark
  --size WxH          window size in points (default 1600x1000)
  --screenshot FILE   save a picture of the window once it has rendered, then quit
  -h, --help          show this help";

fn parse() -> Result<(Options, [f32; 2]), String> {
    let mut o = Options::default();
    let mut size = [1600.0, 1000.0];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Err(String::new()),
            "--picture" => o.picture = Some(PathBuf::from(value("--picture")?)),
            "--select" => o.select = Some(value("--select")?),
            "--pin" => o.pin = Some(value("--pin")?),
            "--stack" => o.bottom = Some(BottomTab::Stack),
            "--graph" => o.bottom = Some(BottomTab::Graph),
            "--whole-graph" => {
                o.bottom = Some(BottomTab::Graph);
                o.whole_graph = true;
            }
            "--agent" => {
                o.prompt = Some(value("--agent")?);
                o.side = Some(SideTab::Agent);
            }
            "--compare" => o.compare = true,
            "--brightness" => {
                let v = value("--brightness")?;
                o.brightness = Some(neoset_studio::theme::Brightness::from_key(&v).ok_or("--brightness takes medium or dark")?);
            }
            "--screenshot" => o.screenshot = Some(PathBuf::from(value("--screenshot")?)),
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size takes WxH, e.g. 1600x1000")?;
                size = [w.parse().map_err(|_| "bad --size width")?, h.parse().map_err(|_| "bad --size height")?];
            }
            f if !f.starts_with('-') && o.file.is_none() => o.file = Some(PathBuf::from(f)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok((o, size))
}

fn main() -> ExitCode {
    let (opts, size) = match parse() {
        Ok(v) => v,
        Err(e) if e.is_empty() => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("neoset-studio: {e}\n\n{HELP}");
            return ExitCode::FAILURE;
        }
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("NeoSet Studio")
            .with_inner_size(size)
            .with_min_inner_size([960.0, 640.0])
            .with_app_id("com.linxen.neoset"),
        ..Default::default()
    };
    match eframe::run_native("NeoSet Studio", native, Box::new(move |cc| Ok(Box::new(Studio::new(&cc.egui_ctx, opts))))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("neoset-studio: {e}");
            ExitCode::FAILURE
        }
    }
}
