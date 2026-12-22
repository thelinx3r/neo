//! `neoset-studio [FILE] [options]`: opens NeoSet Studio.

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use neoset_studio::theme::Brightness;
use neoset_studio::workspace::{Pane, Workspace};
use neoset_studio::{Options, Studio};

const HELP: &str = "NeoSet Studio: looks for pictures, made of parts you can see, move and change

Usage: neoset-studio [FILE] [options]

FILE is a picture (PNG, JPEG, WebP), a project (.neoset) or presets (.neodag.json).

Options:
  --picture FILE      work on this picture
  --open ID           open a preset (by id) as the look
  --blend ID          mix the opened look with this preset, in the Blend view
  --select NAME       select the look's block of this name
  --workspace W       simple, explore, blend, build, watch or overview
  --show VIEW         bring a view to the front: library, picture, controls, inspector,
                      steps, blocks, nodes, timeline, map, explore, blend, watch
                      or neoagent (may be repeated)
  --compare           start with the before/after split
  --subject           start with the subject of the picture shown, and the brush for it
  --start-screen      show the start screen
  --brightness B      interface brightness for this run: dark or medium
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
            "--open" => o.open = Some(value("--open")?),
            "--blend" => o.blend = Some(value("--blend")?),
            "--select" => o.select = Some(value("--select")?),
            "--workspace" => {
                let v = value("--workspace")?;
                o.workspace = Some(Workspace::from_key(&v).ok_or("--workspace takes simple, explore, blend, build, watch or overview")?);
            }
            "--show" => {
                let v = value("--show")?;
                o.show.push(Pane::from_key(&v).ok_or_else(|| format!("there is no view called {v}"))?);
            }
            "--start-screen" => o.welcome = Some(true),
            "--compare" => o.compare = true,
            "--subject" => o.subject = true,
            "--brightness" => {
                let v = value("--brightness")?;
                o.brightness = Some(Brightness::from_key(&v).ok_or("--brightness takes medium or dark")?);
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

#[cfg(test)]
mod tests {
    /// eframe does without them silently: everything builds and looks right, but pasting and links
    /// do nothing. Version 0.2.0 was released like that. `tests/window.sh` pastes for real.
    #[test]
    fn the_window_can_copy_paste_and_open_web_pages() {
        let manifest = include_str!("../Cargo.toml");
        let eframe = manifest.lines().find(|l| l.starts_with("eframe = ")).unwrap_or_default();
        for feature in ["\"clipboard\"", "\"links\""] {
            assert!(eframe.contains(feature), "eframe needs its {feature} feature");
        }
    }
}
