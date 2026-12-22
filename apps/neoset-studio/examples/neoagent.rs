//! NeoAgent at work with a scripted model in the place of a real one, driven through the window
//! the way a person drives it, with a picture of every state it can be in:
//!
//! ```text
//! cargo run -p neoset-studio --example neoagent -- target/neoagent [--picture FILE]
//! ```

#![allow(clippy::expect_used, clippy::panic, reason = "a demonstration that cannot go on should say why")]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui::accesskit::{Action, ActionRequest, NodeId, TreeId};
use neoagent::model::{Ear, Failure, Item, Model, Part, Reply, Script, Scripted, Setup};
use neodag::project::{self, LOOK};
use neoset_studio::prefs::Home;
use neoset_studio::theme::Brightness;
use neoset_studio::workspace::Pane;
use neoset_studio::{Options, Studio};
use serde_json::{Value as Json, json};

/// Every named thing in the window and where it is, as a screen reader is told.
type Seen = Arc<Mutex<Vec<(String, Rect, NodeId)>>>;

struct Listener(Seen);

impl egui::Plugin for Listener {
    fn debug_name(&self) -> &'static str {
        "listener"
    }

    fn input_hook(&mut self, ctx: &egui::Context, _: &mut egui::RawInput) {
        ctx.enable_accesskit();
    }

    fn output_hook(&mut self, _: &egui::Context, out: &mut egui::FullOutput) {
        let Some(tree) = &out.platform_output.accesskit_update else { return };
        let named = tree.nodes.iter().filter_map(|(id, n)| {
            let name = n.label().or_else(|| n.value())?.to_owned();
            let b = n.bounds()?;
            Some((name, Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32)), *id))
        });
        *self.0.lock().expect("seen") = named.collect();
    }
}

/// The scripted model, which prints what NeoAgent told it was wrong with its replies.
struct Loud(Scripted);

impl Model for Loud {
    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        for i in &items {
            if let Item::Result { parts, failed: true, .. } = i {
                let text: Vec<&str> = parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None }).collect();
                println!("refused: {}", text.join(" "));
            }
        }
        self.0.send(items, hear)
    }

    fn restart(&mut self, setup: &Setup) {
        self.0.restart(setup);
    }
}

type Replies = Box<dyn Fn(&Studio) -> Vec<Reply>>;

enum Step {
    /// Gives NeoAgent its scripted model.
    Connect,
    /// What the model will say next.
    Say(Replies),
    Click(&'static str),
    /// The same, where it is.
    ClickNow(&'static str),
    Point(&'static str),
    /// Points at nothing.
    Away,
    /// Drags across something named, from one part of it to another.
    Drag(&'static str, Pos2, Pos2),
    Type(&'static str),
    Press(Modifiers, Key),
    Wait(u64),
    /// Until NeoAgent and all pictures are ready.
    Settle,
    Shot(&'static str),
}

struct Demo {
    studio: Studio,
    script: Script,
    steps: VecDeque<Step>,
    events: VecDeque<Vec<Event>>,
    seen: Seen,
    out: PathBuf,
    since: Instant,
    shot: Option<Arc<AtomicBool>>,
}

impl Demo {
    fn find(&self, name: &str) -> Option<(Rect, NodeId)> {
        let seen = self.seen.lock().expect("seen");
        let hit = |test: &dyn Fn(&str) -> bool| seen.iter().find(|(n, r, _)| test(n) && r.is_positive()).map(|(_, r, id)| (*r, *id));
        hit(&|n| n == name).or_else(|| hit(&|n| n.starts_with(name)))
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn click(&mut self, at: Pos2) {
        self.events.extend([vec![Event::PointerMoved(at)], vec![], vec![Self::button(at, true)], vec![Self::button(at, false)], vec![]]);
    }

    /// Goes one step further if the last one is done.
    fn go(&mut self, ctx: &egui::Context) {
        if !self.events.is_empty() {
            return;
        }
        if let Some(done) = &self.shot {
            if !done.load(Ordering::Acquire) {
                return;
            }
            self.shot = None;
        }
        let Some(step) = self.steps.front() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        let waited = self.since.elapsed();
        let find = |name: &str| {
            let r = self.find(name);
            if r.is_none() && waited > Duration::from_secs(8) {
                let mut names: Vec<String> = self.seen.lock().expect("seen").iter().map(|(n, _, _)| n.clone()).collect();
                names.sort();
                names.dedup();
                panic!("there is no \"{name}\" in the window, only {}", names.join(" | "));
            }
            r
        };
        match step {
            Step::Connect => {
                let model = Scripted { script: self.script.clone(), pace: Duration::from_millis(1800), ..Scripted::default() };
                self.studio.use_model(ctx, "Scripted", "claude-opus-5-6", Box::new(Loud(model)));
            }
            Step::Say(f) => {
                let replies = f(&self.studio);
                self.script.add(replies);
            }
            Step::Click(name) => {
                let name = *name;
                let Some((_, target_node)) = find(name) else { return };
                // Into view first; then where it is by then.
                let show = ActionRequest { action: Action::ScrollIntoView, target_tree: TreeId::ROOT, target_node, data: None };
                self.events.push_back(vec![Event::AccessKitActionRequest(show)]);
                self.events.extend(std::iter::repeat_n(Vec::new(), 30));
                self.steps[0] = Step::ClickNow(name);
                return;
            }
            Step::ClickNow(name) => {
                let Some((r, _)) = find(name) else { return };
                self.click(r.center());
            }
            Step::Point(name) => {
                let Some((r, _)) = find(name) else { return };
                self.events.push_back(vec![Event::PointerMoved(r.center() + vec2(2.0, 1.0))]);
                self.events.push_back(vec![Event::PointerMoved(r.center())]);
            }
            Step::Away => self.events.push_back(vec![Event::PointerMoved(pos2(700.0, 990.0))]),
            Step::Drag(name, a, b) => {
                let Some((r, _)) = find(name) else { return };
                let on = |p: Pos2| r.min + r.size() * p.to_vec2();
                let (a, b) = (on(*a), on(*b));
                self.events.push_back(vec![Event::PointerMoved(a)]);
                self.events.push_back(vec![Self::button(a, true)]);
                for k in 1..=10 {
                    self.events.push_back(vec![Event::PointerMoved(a.lerp(b, k as f32 / 10.0))]);
                }
                self.events.push_back(vec![Self::button(b, false)]);
            }
            Step::Type(text) => self.events.push_back(vec![Event::Text((*text).to_owned())]),
            Step::Press(m, key) => {
                let e = |pressed| Event::Key { key: *key, physical_key: None, pressed, repeat: false, modifiers: *m };
                self.events.push_back(vec![e(true)]);
                self.events.push_back(vec![e(false)]);
            }
            Step::Wait(ms) => {
                if waited < Duration::from_millis(*ms) {
                    return;
                }
            }
            Step::Settle => {
                assert!(waited < Duration::from_secs(120), "it never settled");
                if waited < Duration::from_millis(400) || !self.studio.is_settled() {
                    return;
                }
            }
            Step::Shot(name) => {
                let done = Arc::new(AtomicBool::new(false));
                self.shot = Some(Arc::clone(&done));
                let path = self.out.join(format!("{name}.png"));
                println!("{}", path.display());
                ctx.request_screenshot(move |img| {
                    let bytes = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let all: image::RgbaImage =
                        image::ImageBuffer::from_raw(img.width() as u32, img.height() as u32, bytes).expect("a picture");
                    image::DynamicImage::ImageRgba8(all).to_rgb8().save(&path).expect("saved");
                    done.store(true, Ordering::Release);
                });
            }
        }
        self.steps.pop_front();
        self.since = Instant::now();
    }
}

impl eframe::App for Demo {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        // Nothing but the script moves the pointer.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. }));
        if let Some(e) = self.events.pop_front() {
            input.events.extend(e);
        }
        input.focused = true;
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.studio.ui(ui, frame);
        self.go(&ctx);
        ctx.request_repaint();
    }
}

// ------------------------------------------------------------------------------------------------
// What the model says

/// The handle of the look's block of this name.
fn block(s: &Studio, name: &str) -> String {
    let g = s.graph();
    let path = project::places(g, LOOK)
        .into_iter()
        .filter(|p| project::locate(g, p).is_some_and(|l| project::block_name(l.edge, l.node) == name))
        .min_by_key(Vec::len)
        .unwrap_or_else(|| panic!("no block called {name}"));
    format!("#{}", path.last().expect("a block"))
}

fn calls(c: &[(&str, Json)]) -> Reply {
    Scripted::calls(c)
}

fn directions(_: &Studio) -> Vec<Reply> {
    vec![
        calls(&[(
            "try_out",
            json!({"items": ["l.cyber_neon", "s.neon_noir", "l.copperplate", "l.watercolour_journal", "l.gallery_screenprint",
                "l.swirling_night", "l.golden_seams", "l.brush_and_ink", "l.layered_paper", "l.last_light"]}),
        )]),
        calls(&[(
            "draft",
            json!({"name": "neon", "from": "s.neon_noir", "changes": [
                {"do": "add", "use": "m.lens_streak", "opacity": 0.4, "why": "Light spills off the bill, right across the frame"},
                {"do": "add", "use": "m.grain_fine", "opacity": 0.5, "why": "Keeps the dark leaves alive"}]}),
        )]),
        calls(&[
            (
                "draft",
                json!({"name": "plate", "from": "l.copperplate", "changes": [
                    {"do": "add", "use": "m.amber_wash", "opacity": 0.4, "why": "Ages the paper by a century"}]}),
            ),
            (
                "draft",
                json!({"name": "poster", "from": "l.gallery_screenprint", "changes": [
                    {"do": "add", "use": "m.newsprint_paper", "opacity": 0.7, "why": "Gives the ink something to sit on"}]}),
            ),
        ]),
        calls(&[
            ("remember", json!({"note": "Likes bold colour more than soft pastels"})),
            (
                "show",
                json!({"kind": "directions", "title": "Three lives for this hornbill", "options": [
                    {"draft": "neon", "title": "Night Witness", "why": "That sideways stare has seen something. Neon through the blinds does the rest.", "words": ["electric", "nocturnal"]},
                    {"draft": "plate", "title": "Expedition Plate", "why": "A profile this clean belongs in a naturalist's book of engravings.", "words": ["patient", "inky", "aged"]},
                    {"draft": "poster", "title": "Loud Bird", "why": "That huge curved bill already wants to be a poster.", "words": ["graphic", "playful"]}],
                "next": ["Something calmer", "Only black and white", "More like a film"]}),
            ),
        ]),
    ]
}

fn late_summer(_: &Studio) -> Vec<Reply> {
    vec![calls(&[(
        "apply",
        json!({"title": "Late summer evening", "why": "Low sun through the leaves, and the haze of a warm day over it.",
            "changes": [
                {"do": "add", "use": "c.golden_hour", "as": "sun", "why": "The last hour of light over everything"},
                {"do": "add", "use": "g.light_rays", "as": "rays", "values": [
                    {"setting": "center_x", "value": 0.86}, {"setting": "center_y", "value": -0.12}, {"setting": "length", "value": 0.75},
                    {"setting": "threshold", "value": 0.55}, {"setting": "streaks", "value": 0.7}, {"setting": "tint", "value": "#ffcc7a"}],
                    "why": "Sun through the leaves, from the upper right"},
                {"do": "add", "use": "m.mist", "as": "haze", "why": "Warm air between you and the bird"},
                {"do": "add", "use": "m.leak_warm", "as": "leak", "opacity": 0.4, "why": "A little light gets into the camera"},
                {"do": "add", "use": "m.grain_fine", "as": "grain", "opacity": 0.8, "why": "Grain like film left in the sun"}],
            "panel": {"title": "Late summer", "dials": [
                {"name": "Sun warmth", "low": "Overcast", "high": "Golden", "start": 0.62, "moves": [
                    {"block": "sun", "setting": "opacity", "from": 0.1, "to": 1.0}, {"block": "rays", "setting": "intensity", "from": 0.0, "to": 1.6},
                    {"block": "rays", "setting": "haze", "from": 0.0, "to": 0.75}, {"block": "leak", "setting": "opacity", "from": 0.0, "to": 0.7}]},
                {"name": "Haze", "low": "Clear", "high": "Dreamy", "start": 0.4, "moves": [{"block": "haze", "setting": "opacity", "from": 0.0, "to": 1.0}]},
                {"name": "Nostalgia", "low": "Today", "high": "Old film", "start": 0.35, "moves": [
                    {"block": "grain", "setting": "opacity", "from": 0.2, "to": 1.0}]}],
                "pad": {"across": "Sun warmth", "up": "Haze"},
                "stops": [
                    {"name": "Morning", "values": [{"dial": "Sun warmth", "value": 0.25}, {"dial": "Haze", "value": 0.7}, {"dial": "Nostalgia", "value": 0.1}]},
                    {"name": "Golden hour", "values": [{"dial": "Sun warmth", "value": 0.62}, {"dial": "Haze", "value": 0.4}, {"dial": "Nostalgia", "value": 0.35}]},
                    {"name": "Old holiday", "values": [{"dial": "Sun warmth", "value": 0.85}, {"dial": "Haze", "value": 0.6}, {"dial": "Nostalgia", "value": 0.95}]}]},
            "next": ["Cooler shadows", "Less grain", "Make the bill the star"]}),
    )])]
}

fn other_leaks(s: &Studio) -> Vec<Reply> {
    let b = block(s, "Warm Light Leak");
    let swap = |to: &str, k: f64| json!([{"do": "swap", "block": b, "use": to, "opacity": k}]);
    vec![
        calls(&[
            ("draft", json!({"name": "a", "from": "look", "changes": swap("m.leak_magenta", 0.9)})),
            ("draft", json!({"name": "b", "from": "look", "changes": swap("m.dusk_ramp", 0.6)})),
            ("draft", json!({"name": "c", "from": "look", "changes": swap("m.star_six", 1.0)})),
        ]),
        calls(&[(
            "show",
            json!({"kind": "alternatives", "title": "Three other kinds of light", "options": [
                {"draft": "a", "title": "Pink leak", "why": "The same accident, on another roll of film."},
                {"draft": "b", "title": "Sunset sky", "why": "The whole frame takes the colour of a late sky."},
                {"draft": "c", "title": "Glints", "why": "Small stars where the bill catches the sun."}], "next": ["Softer still"]}),
        )]),
    ]
}

fn which_dramatic(s: &Studio) -> Vec<Reply> {
    let _ = s;
    vec![
        calls(&[
            (
                "draft",
                json!({"name": "a", "from": "look", "changes": [{"do": "add", "use": "m.vignette"}, {"do": "add", "use": "m.crush"}]}),
            ),
            (
                "draft",
                json!({"name": "b", "from": "look", "changes": [{"do": "add", "use": "m.zoom_burst"}, {"do": "add", "use": "m.vivid"}]}),
            ),
        ]),
        calls(&[(
            "show",
            json!({"kind": "question", "title": "Which kind of dramatic?", "options": [
                {"draft": "a", "title": "Darker", "why": "The forest falls away and the head stands alone."},
                {"draft": "b", "title": "Wilder", "why": "Everything rushes towards the eye."}], "next": []}),
        )]),
    ]
}

fn why_so_dark(s: &Studio) -> Vec<Reply> {
    vec![calls(&[(
        "answer",
        json!({"text": "Noir with Neon turns the leaves almost black, so that the bill is the brightest thing left. Turn its strength down to get them back.",
            "blocks": [block(s, "Noir with Neon")], "next": ["Lighter leaves", "Darker still"]}),
    )])]
}

fn story() -> Vec<Step> {
    use Step::*;
    let ctrl = Modifiers::COMMAND;
    vec![
        // Before there is a key.
        Settle,
        Shot("01-before-a-key"),
    ]
    .into_iter()
    .chain([
        Connect,
        Settle,
        Press(ctrl, Key::J),
        Wait(100),
        Shot("02-ideas"),
        // A wish becomes controls.
        Say(Box::new(late_summer)),
        Type("make it feel like late summer"),
        Wait(300),
        Press(Modifiers::NONE, Key::Enter),
        Wait(900),
        Shot("03-working-on-a-wish"),
        Settle,
        Wait(3000),
        Settle,
        Shot("04-a-wish-becomes-controls"),
        Click("Old holiday"),
        Away,
        Settle,
        Shot("05-one-of-its-stops"),
        Drag("Sun warmth across, Haze up", pos2(0.85, 0.4), pos2(0.3, 0.7)),
        Away,
        Settle,
        Shot("06-on-the-pad"),
        // At a block.
        Say(Box::new(other_leaks)),
        Click("Step: Warm Light Leak"),
        Settle,
        Click("Ask NeoAgent about Warm Light Leak"),
        Wait(500),
        Shot("07-at-a-block"),
        Click("Three Alternatives"),
        Settle,
        Shot("08-three-alternatives"),
        Click("Use Sunset sky"),
        Settle,
        Shot("09-the-block-swapped"),
        Press(Modifiers::NONE, Key::Escape),
        Press(Modifiers::NONE, Key::Escape),
        // Three directions.
        Press(ctrl, Key::J),
        Say(Box::new(directions)),
        Click("Show Me Three Directions"),
        Away,
        Wait(2600),
        Shot("10-trying-things"),
        Wait(2600),
        Shot("11-drafts-arriving"),
        Settle,
        Shot("12-three-directions"),
        Point("Use Night Witness"),
        Wait(300),
        Shot("13-pointing-at-one"),
        Click("Use Night Witness"),
        Away,
        Wait(1500),
        Shot("14-being-built"),
        Settle,
        Wait(4500),
        Settle,
        Shot("15-built"),
        // An unclear wish.
        Say(Box::new(which_dramatic)),
        Press(ctrl, Key::J),
        Type("more dramatic"),
        Press(Modifiers::NONE, Key::Enter),
        Settle,
        Shot("16-which-one"),
        Press(Modifiers::NONE, Key::Num1),
        Settle,
        Wait(2500),
        // A question about the look.
        Say(Box::new(why_so_dark)),
        Press(ctrl, Key::J),
        Type("why is it so dark?"),
        Press(Modifiers::NONE, Key::Enter),
        Settle,
        Shot("17-an-answer"),
        // Nothing scripted: the model fails.
        Press(ctrl, Key::J),
        Type("and now?"),
        Press(Modifiers::NONE, Key::Enter),
        Settle,
        Shot("18-a-problem"),
        Click("NeoAgent settings"),
        Settle,
        Shot("19-settings"),
    ])
    .collect()
}

/// Asking before a photo of the person's own is sent.
fn permission() -> Vec<Step> {
    use Step::*;
    vec![
        Connect,
        Settle,
        Click("Show Me Three Directions"),
        Settle,
        Shot("20-may-it-see-the-photo"),
        Say(Box::new(directions)),
        Click("Without the Photo"),
        Away,
    ]
}

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let mut out = PathBuf::from("target/neoagent");
    let mut picture = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--picture" => picture = args.next().map(PathBuf::from),
            _ => out = PathBuf::from(a),
        }
    }
    std::fs::create_dir_all(&out).expect("a folder for the pictures");
    let own = picture.is_some();
    let opts = Options {
        picture,
        home: Home::Nowhere,
        brightness: Some(Brightness::MediumGray),
        show: vec![Pane::Agent],
        welcome: Some(false),
        ..Options::default()
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1600.0, 1000.0]).with_title("NeoAgent"),
        ..Default::default()
    };
    eframe::run_native(
        "neoagent-demo",
        native,
        Box::new(move |cc| {
            let seen = Seen::default();
            cc.egui_ctx.add_plugin(Listener(Arc::clone(&seen)));
            let studio = Studio::new(&cc.egui_ctx, opts);
            Ok(Box::new(Demo {
                studio,
                script: Script::default(),
                steps: if own { permission() } else { story() }.into(),
                events: VecDeque::new(),
                seen,
                out,
                since: Instant::now(),
                shot: None,
            }))
        }),
    )
}
