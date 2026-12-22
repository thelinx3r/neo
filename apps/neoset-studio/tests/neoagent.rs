//! NeoAgent driven the way a person drives it, with a scripted model or a stand-in service on
//! this computer in the place of a real one.

#![expect(clippy::expect_used, reason = "a test that cannot go on should say why; clippy only knows this inside #[test] functions")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use neoagent::model::{Ear, Failure, Item, Model, Part, Reply, Script, Scripted, Setup};
use neodag::diff;
use neodag::project::{self, LOOK};
use neodag::{EdgeId, Graph};
use neoset_studio::agent::{Body, Link, Made};
use neoset_studio::prefs::Home;
use neoset_studio::theme::Brightness;
use neoset_studio::workspace::Pane;
use neoset_studio::{Options, Studio};
use serde_json::{Value as Json, json};

type Window = Harness<'static, Studio>;

/// What the model was told, for as long as the test runs.
type Told = Arc<Mutex<Vec<Item>>>;

struct Listening(Scripted, Told);

impl Model for Listening {
    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        self.1.lock().expect("told").extend(items.iter().cloned());
        self.0.send(items, hear)
    }

    fn restart(&mut self, setup: &Setup) {
        self.0.restart(setup);
    }
}

struct Agent {
    h: Window,
    script: Script,
    told: Told,
}

fn window(opts: Options) -> Window {
    let home = if opts.home == Home::Usual { Home::Nowhere } else { opts.home };
    let opts = Options { brightness: Some(Brightness::MediumGray), home, show: vec![Pane::Agent], ..opts };
    let mut h =
        Harness::builder().with_size([1600.0, 1000.0]).with_step_dt(1.0 / 60.0).build_eframe(move |cc| Studio::new(&cc.egui_ctx, opts));
    h.run_steps(4);
    h
}

fn agent(opts: Options) -> Agent {
    let mut h = window(opts);
    let (model, told) = (Scripted::default(), Told::default());
    let script = model.script.clone();
    let ctx = h.ctx.clone();
    h.state_mut().use_model(&ctx, "Scripted", "claude-opus-5-6", Box::new(Listening(model, Arc::clone(&told))));
    h.run_steps(3);
    Agent { h, script, told }
}

fn blank() -> Options {
    Options { welcome: Some(false), ..Options::default() }
}

fn open(preset: &str) -> Options {
    Options { open: Some(preset.into()), ..Options::default() }
}

const NONE: egui::Modifiers = egui::Modifiers::NONE;
const CTRL: egui::Modifiers = egui::Modifiers::COMMAND;
const CTRL_SHIFT: egui::Modifiers = egui::Modifiers { shift: true, ..egui::Modifiers::COMMAND };

fn press(h: &mut Window, m: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(m, key);
    h.run_steps(3);
}

fn write(h: &mut Window, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(3);
}

/// Presses the button with this name, wherever it is in its list.
fn click(h: &mut Window, name: &str) {
    h.get_by_role_and_label(Role::Button, name).scroll_to_me();
    h.run_steps(30);
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(4);
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(60), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn answered(s: &Studio) -> bool {
    !s.neoagent().is_busy()
}

impl Agent {
    /// Types into the box and waits for what comes of it.
    fn ask(&mut self, text: &str, replies: Vec<Reply>) {
        self.script.add(replies);
        press(&mut self.h, CTRL, egui::Key::J);
        write(&mut self.h, text);
        press(&mut self.h, NONE, egui::Key::Enter);
        wait(&mut self.h, text, answered);
    }

    fn graph(&self) -> &Graph {
        self.h.state().graph()
    }

    /// The names of the look's outermost blocks, in order.
    fn blocks(&self) -> Vec<String> {
        let g = self.graph();
        g.node(LOOK)
            .expect("a look")
            .inputs()
            .iter()
            .map(|e| project::block_name(e, g.node(&e.source).expect("a block")).to_owned())
            .collect()
    }

    fn handle(&self, name: &str) -> EdgeId {
        let i = self.blocks().iter().position(|b| b == name).expect("the block");
        self.graph().node(LOOK).expect("a look").inputs()[i].id
    }

    fn strength(&self, name: &str) -> f64 {
        project::value_at(self.graph(), &[self.handle(name)], None).and_then(|v| v.as_f64()).expect("a strength")
    }

    fn versions(&self) -> usize {
        self.h.state().document().history.len()
    }

    fn change(&self, title: &str) -> &Made {
        let made = self.h.state().neoagent().entries.iter().find_map(|e| match &e.body {
            Body::Change(m) if m.card.title == title => Some(m),
            _ => None,
        });
        made.expect("the card")
    }

    fn pictures_sent(&self) -> usize {
        let told = self.told.lock().expect("told");
        let count = |parts: &[Part]| parts.iter().filter(|p| matches!(p, Part::Picture(_))).count();
        told.iter()
            .map(|i| {
                let (Item::Say(p) | Item::Result { parts: p, .. }) = i;
                count(p)
            })
            .sum()
    }

    fn was_told(&self, text: &str) -> bool {
        let told = self.told.lock().expect("told");
        told.iter().any(|i| {
            let (Item::Say(p) | Item::Result { parts: p, .. }) = i;
            p.iter().any(|p| matches!(p, Part::Text(t) if t.contains(text)))
        })
    }
}

fn late_summer() -> Vec<Reply> {
    vec![Scripted::calls(&[(
        "apply",
        json!({"title": "Late summer", "why": "Low sun and a little haze",
            "changes": [{"do": "add", "use": "m.warm", "as": "sun"}, {"do": "add", "use": "m.fog", "as": "haze"}],
            "panel": {"title": "Late summer", "dials": [
                {"name": "Sun warmth", "start": 0.6, "moves": [{"block": "sun", "setting": "opacity", "from": 0, "to": 1}]},
                {"name": "Haze", "start": 0.3, "moves": [{"block": "haze", "setting": "opacity", "from": 0, "to": 1}]}],
                "stops": [
                    {"name": "Morning", "values": [{"dial": "Sun warmth", "value": 0.2}, {"dial": "Haze", "value": 0.8}]},
                    {"name": "Evening", "values": [{"dial": "Sun warmth", "value": 0.9}, {"dial": "Haze", "value": 0.4}]}]},
            "next": ["Cooler shadows"]}),
    )])]
}

fn directions() -> Vec<Reply> {
    let draft = |name: &str, from: &str| ("draft", json!({"name": name, "from": from}));
    let option = |name: &str, title: &str| json!({"draft": name, "title": title, "why": "It suits the bird"});
    vec![
        Scripted::calls(
            &[draft("a", "s.neon_noir"), draft("b", "l.gallery_screenprint"), draft("c", "l.vapor_dream")].map(|(t, j)| (t, j)),
        ),
        Scripted::calls(&[(
            "show",
            json!({"kind": "directions", "title": "Three moods", "options": [option("a", "Wires"), option("b", "Poster"), option("c", "Dream")], "next": []}),
        )]),
    ]
}

#[test]
fn a_wish_becomes_controls_and_its_undo_leaves_later_work_alone() {
    let mut a = agent(blank());
    a.ask("make it feel like late summer", late_summer());
    assert_eq!(a.blocks(), ["Warm", "Fog"]);
    assert_eq!(a.h.state().document().look_name(), "Late summer");
    assert!((a.strength("Warm") - 0.6).abs() < 1e-6);
    assert_eq!(a.versions(), 2, "one step on the timeline");
    // The card has its controls; a named place moves both of them, as one step.
    click(&mut a.h, "Morning");
    assert!((a.strength("Warm") - 0.2).abs() < 1e-6 && (a.strength("Fog") - 0.8).abs() < 1e-6);
    assert_eq!(a.versions(), 3);
    // Something by hand on top, then the change alone is taken back, and put on again.
    let vignette = json!([{"do": "add", "use": "m.vignette"}]);
    a.ask("darker edges", vec![Scripted::calls(&[("apply", json!({"title": "Dark edges", "why": "", "changes": vignette}))])]);
    assert_eq!(a.blocks(), ["Warm", "Fog", "Dark Vignette"]);
    click(&mut a.h, "Take back “Late summer” and nothing else");
    assert_eq!(a.blocks(), ["Dark Vignette"]);
    assert!(!a.change("Late summer").on);
    click(&mut a.h, "Open the card: Late summer");
    click(&mut a.h, "Put Back");
    let mut all = a.blocks();
    all.sort();
    assert_eq!(all, ["Dark Vignette", "Fog", "Warm"]);
    assert!((a.strength("Warm") - 0.2).abs() < 1e-6, "as it was when it was taken back");
}

#[test]
fn three_directions_show_large_and_a_key_takes_one() {
    let mut a = agent(blank());
    a.script.add(directions());
    press(&mut a.h, CTRL_SHIFT, egui::Key::J);
    wait(&mut a.h, "three directions", |s| s.neoagent().on_stage().is_some());
    let before = a.versions();
    press(&mut a.h, NONE, egui::Key::Num2);
    assert_eq!(a.h.state().document().look_name(), "Poster");
    assert_eq!(a.versions(), before + 1);
    assert!(a.h.state().neoagent().on_stage().is_none());
    // It is a copy of a preset like any other, and knows where it is from.
    assert_eq!(project::origin(a.graph()).map(|n| n.id.as_str()), Some("l.gallery_screenprint"));
    // Another one from the same card takes its place; the first is history.
    click(&mut a.h, "Open the card: Three moods");
    click(&mut a.h, "Use Wires");
    assert_eq!(a.h.state().document().look_name(), "Wires");
    assert!(!a.change("Poster").here && a.change("Wires").here);
    press(&mut a.h, CTRL, egui::Key::Z);
    assert_eq!(a.h.state().document().look_name(), "Poster");
    assert!(a.change("Poster").here && a.change("Poster").on && !a.change("Wires").on);
    // What was chosen is told with the next request.
    a.ask("softer", vec![Scripted::calls(&[("answer", json!({"text": "It is soft already.", "next": []}))])]);
    assert!(a.was_told("chose \"Poster\" over"), "the choice is news to the model");
}

#[test]
fn a_block_has_alternatives_right_there() {
    let mut a = agent(open("l.faded_summer"));
    let name = a.blocks()[1].clone();
    let block = format!("#{}", a.handle(&name));
    let others = a.graph().clone();
    let draft = |n: &str, to: &str| ("draft", json!({"name": n, "from": "look", "changes": [{"do": "swap", "block": block, "use": to}]}));
    let option = |n: &str| json!({"draft": n, "title": format!("Way {n}"), "why": ""});
    a.script.add(vec![
        Scripted::calls(&[draft("a", "m.newsprint"), draft("b", "m.neon_edges"), draft("c", "m.mosaic")]),
        Scripted::calls(&[(
            "show",
            json!({"kind": "alternatives", "title": "Other marks", "options": [option("a"), option("b"), option("c")]}),
        )]),
    ]);
    a.h.get_by_role_and_label(Role::Button, &format!("Step: {name}")).click();
    a.h.run_steps(4);
    let star = format!("Ask NeoAgent about {name}: softer, bolder, three alternatives");
    a.h.get_all_by_role_and_label(Role::Button, &star).next().expect("the star").click();
    a.h.run_steps(8);
    click(&mut a.h, "Three Alternatives");
    wait(&mut a.h, "the alternatives", |s| answered(s) && !s.neoagent().entries.is_empty());
    assert!(a.h.state().neoagent().on_stage().is_none(), "at a block they stay at the block");
    a.h.get_by_role_and_label(Role::Button, "Use Way b").click();
    a.h.run_steps(4);
    assert_eq!(a.blocks()[1], "Neon Edges");
    let moved = diff::differences(&others, a.graph());
    assert_eq!(moved.len(), 1, "only that block: {moved:?}");
    // Escape puts the window away and keeps the block; the next one lets go of it.
    press(&mut a.h, NONE, egui::Key::Escape);
    assert!(a.h.state().neoagent().popup.is_none() && !a.h.state().selected().is_empty());
    press(&mut a.h, NONE, egui::Key::Escape);
    assert!(a.h.state().selected().is_empty());
}

#[test]
fn part_of_a_change_can_be_kept() {
    let mut a = agent(blank());
    let changes = json!([{"do": "add", "use": "m.warm", "opacity": 0.8}]);
    a.ask("warmer", vec![Scripted::calls(&[("apply", json!({"title": "Warmer", "why": "", "changes": changes}))])]);
    let at = a.h.get_by_role_and_label(Role::Slider, "Amount of this change").rect();
    let versions = a.versions();
    // From 100% of 150% down to about a half.
    for (pos, pressed) in [(at.lerp_inside(egui::vec2(0.66, 0.5)), true), (at.lerp_inside(egui::vec2(0.33, 0.5)), false)] {
        a.h.event(egui::Event::PointerMoved(pos));
        a.h.run_steps(2);
        a.h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: NONE });
        a.h.run_steps(2);
    }
    let now = a.strength("Warm");
    assert!((0.25..0.55).contains(&now), "{now}");
    assert_eq!(a.versions(), versions + 1, "a drag is one step");
    press(&mut a.h, CTRL, egui::Key::Z);
    assert!((a.strength("Warm") - 0.8).abs() < 1e-6);
}

fn own_photo(folder: &Folder) -> Options {
    let file = folder.0.join("holiday.png");
    let (w, h) = (320, 200);
    let bytes: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8 / 2, (i / w) as u8, 90, 255]).collect();
    image::RgbaImage::from_raw(w, h, bytes).expect("a picture").save(&file).expect("saved");
    Options { picture: Some(file), ..blank() }
}

#[test]
fn a_photo_of_ones_own_leaves_only_after_a_yes() {
    let folder = Folder::new("photo");
    let answer = || vec![Scripted::calls(&[("answer", json!({"text": "A quiet shore.", "next": []}))])];
    let mut a = agent(own_photo(&folder));
    a.script.add(answer());
    press(&mut a.h, CTRL, egui::Key::J);
    write(&mut a.h, "what is this?");
    press(&mut a.h, NONE, egui::Key::Enter);
    assert!(a.told.lock().expect("told").is_empty(), "nothing is sent before the answer");
    click(&mut a.h, "Without the Photo");
    wait(&mut a.h, "an answer", answered);
    assert_eq!(a.pictures_sent(), 0);
    assert!(!a.was_told("holiday"), "not even its name");
    // It asks once for each photo.
    a.ask("and now?", answer());
    assert_eq!(a.pictures_sent(), 0);

    let mut a = agent(own_photo(&folder));
    a.script.add(answer());
    press(&mut a.h, CTRL, egui::Key::J);
    write(&mut a.h, "what is this?");
    press(&mut a.h, NONE, egui::Key::Enter);
    click(&mut a.h, "Show It");
    wait(&mut a.h, "an answer", answered);
    assert_eq!(a.pictures_sent(), 1);
}

#[test]
fn without_a_key_the_view_shows_the_way_in() {
    let mut h = window(blank());
    assert!(h.query_by_role_and_label(Role::Button, "Get a Key…").is_some());
    // Asking anyway leads there, and nothing else happens.
    press(&mut h, CTRL_SHIFT, egui::Key::J);
    assert!(h.state().neoagent().entries.is_empty() && answered(h.state()));
    // The three looks it shows are presets that open.
    let versions = h.state().document().history.len();
    let first =
        h.get_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).find(|l| l.starts_with("Open ")).expect("a look");
    click(&mut h, &first);
    assert_eq!(h.state().document().history.len(), versions + 1);
    assert_eq!(first.trim_start_matches("Open "), h.state().document().look_name());
}

#[test]
fn a_failure_is_said_plainly_and_changes_nothing() {
    let mut a = agent(open("l.vapor_dream"));
    let before = a.versions();
    a.ask("softer", Vec::new());
    assert!(matches!(a.h.state().neoagent().entries[0].body, Body::Problem(Failure::NoAnswer)));
    assert!(a.h.query_by_role_and_label(Role::Button, "Try Again").is_some());
    assert_eq!(a.versions(), before);
}

/// A service that lists one model and answers every request with the same call.
fn service(call: &'static str, input: Json) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/v1", listener.local_addr().expect("address"));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        while let Ok((mut s, _)) = listener.accept() {
            let mut r = BufReader::new(s.try_clone().expect("clone"));
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().expect("length");
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).expect("body");
            let answer = if head.starts_with("GET") {
                json!({"data": [{"id": "sees-pictures-1"}]})
            } else {
                let f = json!({"name": call, "arguments": input.to_string()});
                let m = json!({"role": "assistant", "content": null, "tool_calls": [{"id": "c1", "type": "function", "function": f}]});
                json!({"choices": [{"message": m, "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 900, "completion_tokens": 80}})
            };
            log.lock().expect("log").push(head);
            let answer = answer.to_string();
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (url, seen)
}

#[test]
fn a_key_connects_to_a_service_and_is_written_nowhere() {
    const KEY: &str = "sk-only-for-this-test-4711";
    let folder = Folder::new("key");
    let changes = json!([{"do": "add", "use": "m.warm"}]);
    let (url, seen) = service("apply", json!({"title": "Warmer", "why": "Like late sun", "changes": changes}));
    let mut h = window(Options { home: Home::Folder(folder.0.clone()), ..blank() });
    h.get_by_label("Other").click();
    h.run_steps(4);
    for (field, text) in [("Address, like https://example.com/v1", url.as_str()), ("Paste the key here", KEY)] {
        h.get_by_label(field).focus();
        h.run_steps(2);
        write(&mut h, text);
    }
    h.get_by_role_and_label(Role::CheckBox, "Keep the key on this computer").click();
    h.run_steps(2);
    click(&mut h, "Connect");
    wait(&mut h, "the connection", |s| s.neoagent().link == Link::Ready);
    press(&mut h, CTRL, egui::Key::J);
    write(&mut h, "warmer");
    press(&mut h, NONE, egui::Key::Enter);
    wait(&mut h, "the change", |s| answered(s) && !s.neoagent().entries.is_empty());
    let look = h.state().graph().node(LOOK).expect("a look");
    assert_eq!(look.inputs().len(), 1, "{:?}", h.state().neoagent().entries[0].body);
    let seen = seen.lock().expect("seen");
    assert!(seen.iter().all(|r| r.contains(KEY)), "the service gets it with every request");
    // Settings, the last session: whatever is kept, the key is not in it.
    let done = folder.0.join("neoagent.json");
    wait(&mut h, "the settings", |_| done.exists());
    wait(&mut h, "the autosave", |_| folder.0.join("last-session.neoset").exists());
    for f in std::fs::read_dir(&folder.0).expect("folder") {
        let path = f.expect("file").path();
        let text = std::fs::read(&path).expect("read");
        assert!(!text.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "the key is in {}", path.display());
    }
}

/// What the window was asked to do in the last frame.
fn asked(h: &Window) -> Vec<egui::ViewportCommand> {
    h.output().viewport_output.values().flat_map(|v| v.commands.iter().cloned()).collect()
}

#[test]
fn a_key_is_pasted_with_the_button_the_keys_or_the_menu() {
    const CLAUDE: &str = "sk-ant-only-for-this-test";
    const GEMINI: &str = "AIza-only-for-this-test";
    let key = |h: &Window| h.state().neoagent().form.key.clone();
    let mut h = window(blank());
    // The button asks the system for what was copied; a key often comes with a line break.
    h.get_by_role_and_label(Role::Button, "Paste").click();
    let mut sent = false;
    for _ in 0..4 {
        h.run_steps(1);
        sent |= asked(&h).contains(&egui::ViewportCommand::RequestPaste);
    }
    assert!(sent, "the button asks for the clipboard");
    h.event(egui::Event::Paste(format!("  {CLAUDE}\n")));
    h.run_steps(3);
    assert_eq!(key(&h), CLAUDE);
    // Again: what is pasted takes the place of what was there, and shows its own service.
    h.get_by_role_and_label(Role::Button, "Paste").click();
    h.run_steps(2);
    h.event(egui::Event::Paste(GEMINI.into()));
    h.run_steps(3);
    assert_eq!(key(&h), GEMINI);
    assert_eq!(h.state().neoagent().form.provider, neoagent::connect::Provider::Gemini);
    // With the cursor in the field, and in no field at all.
    h.get_by_label("Paste the key here").focus();
    h.run_steps(2);
    press(&mut h, CTRL, egui::Key::A);
    h.event(egui::Event::Paste(CLAUDE.into()));
    h.run_steps(3);
    assert_eq!(key(&h), CLAUDE);
    assert_eq!(h.state().neoagent().form.provider, neoagent::connect::Provider::Claude);
    let mut h = window(blank());
    h.event(egui::Event::Paste(CLAUDE.into()));
    h.run_steps(3);
    assert_eq!(key(&h), CLAUDE, "there is only one thing to paste here");
}

#[test]
fn pasting_nothing_says_so() {
    let mut h = window(blank());
    h.get_by_role_and_label(Role::Button, "Paste").click();
    h.run_steps(40);
    assert!(h.state().neoagent().form.problem.as_ref().is_some_and(|p| p.contains("no key to paste")));
    h.event(egui::Event::Paste("sk-ant-only-for-this-test".into()));
    h.run_steps(3);
    assert_eq!(h.state().neoagent().form.problem, None);
}

#[test]
fn a_key_can_be_pasted_from_the_menu_but_not_copied() {
    let mut h = window(blank());
    h.event(egui::Event::Paste("sk-ant-only-for-this-test".into()));
    h.run_steps(2);
    let at = h.get_by_label("Paste the key here").rect().center();
    let press_right = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: NONE };
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(press_right(pressed));
        h.run_steps(2);
    }
    assert!(h.get_by_role_and_label(Role::Button, "Copy").accesskit_node().is_disabled(), "a key is a secret");
    // One is the button beside the field, the other the line of the menu.
    assert_eq!(h.get_all_by_role_and_label(Role::Button, "Paste").count(), 2);
}

#[test]
fn nothing_of_neoagent_is_cut_off_in_a_small_window() {
    for size in [egui::vec2(960.0, 640.0), egui::vec2(1207.0, 743.0), egui::vec2(1600.0, 1000.0)] {
        let mut h = window(open("l.cyber_neon"));
        h.set_size(size);
        for name in ["Claude", "Gemini", "Other"] {
            h.get_by_role_and_label(Role::RadioButton, name).click();
            h.run_steps(4);
            assert!(!h.state().spilled().contains(&Pane::Agent), "{name} at {size:?}");
        }
        let mut a = agent(open("l.cyber_neon"));
        a.h.set_size(size);
        a.h.run_steps(4);
        assert!(!a.h.state().spilled().contains(&Pane::Agent), "connected, at {size:?}");
        a.h.state_mut().select_first();
        a.h.run_steps(4);
        assert!(!a.h.state().spilled().contains(&Pane::Agent), "connected, about one block, at {size:?}");
        a.h.get_by_role_and_label(Role::Button, "NeoAgent settings: model, spending, what it remembers").click();
        a.h.run_steps(4);
        assert!(!a.h.state().spilled().contains(&Pane::Agent), "its settings, at {size:?}");
        // Every kind of card.
        let mut a = agent(blank());
        a.h.set_size(size);
        a.h.run_steps(4);
        let long = "a long wish that says a lot about the light, the colors and the mood of this photo";
        for (what, replies) in [("a problem", Vec::new()), ("controls", late_summer()), ("directions", directions())] {
            a.ask(long, replies);
            a.h.run_steps(4);
            assert!(!a.h.state().spilled().contains(&Pane::Agent), "{what}, at {size:?}");
        }
    }
}

/// A folder of its own for one test, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("neoset-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
