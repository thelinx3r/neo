//! The studio driven the way a person drives it: through its widgets and shortcuts, found by
//! their accessible names (what a screen reader announces).

#![expect(clippy::expect_used, reason = "a test that cannot go on should say why; clippy only knows this inside #[test] functions")]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2, vec2};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use neodag::project::{self, LOOK};
use neodag::{EdgeId, Value};
use neofx::ops::place::{Placement, subject_box};
use neoset_studio::panels::Peek;
use neoset_studio::panels::subject::Known;
use neoset_studio::prefs::Home;
use neoset_studio::theme::Brightness;
use neoset_studio::workspace::{self, Pane, Workspace};
use neoset_studio::{FileQuestion, Options, Studio};

type Window = Harness<'static, Studio>;

fn studio(opts: Options) -> Window {
    // Nothing the person saved may change what the tests see, and the tests must not change it.
    let home = if opts.home == Home::Usual { Home::Nowhere } else { opts.home };
    let opts = Options { brightness: opts.brightness.or(Some(Brightness::MediumGray)), home, ..opts };
    let mut h =
        Harness::builder().with_size([1600.0, 1000.0]).with_step_dt(1.0 / 60.0).build_eframe(move |cc| Studio::new(&cc.egui_ctx, opts));
    h.run_steps(4);
    h
}

/// The studio with a preset open.
fn with(preset: &str, workspace: Workspace) -> Window {
    studio(Options { open: Some(preset.into()), workspace: Some(workspace), ..Options::default() })
}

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

fn click(h: &mut Window, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(4);
}

/// Brings a button further down a list into view.
fn scroll_to(h: &mut Window, name: &str) {
    h.get_by_role_and_label(Role::Button, name).scroll_to_me();
    h.run_steps(8);
}

fn point_at(h: &mut Window, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(3);
}

/// Presses at `from`, moves to `to` in small steps and lets go, as a hand drags.
fn drag(h: &mut Window, from: egui::Pos2, to: egui::Pos2) {
    let button =
        |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(button(from, true));
    h.run_steps(1);
    for k in 1..=12 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 12.0)));
        h.run_steps(1);
    }
    h.event(button(to, false));
    h.run_steps(3);
}

fn rect(h: &Window, role: Role, name: &str) -> egui::Rect {
    h.get_by_role_and_label(role, name).rect()
}

/// Where something drawn at `r` on a canvas that zooms is in the window.
fn on_canvas(h: &Window, r: egui::Rect) -> egui::Rect {
    let layers: Vec<egui::LayerId> = h.ctx.memory(|m| m.layer_ids().collect());
    let zoom = layers.into_iter().find_map(|l| h.ctx.layer_transform_to_global(l)).expect("a canvas");
    zoom * r
}

fn click_at(h: &mut Window, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.run_steps(2);
    }
    h.run_steps(2);
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(120), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}

/// The names of the look's outermost blocks, in order.
fn blocks(s: &Studio) -> Vec<String> {
    let look = s.graph().node(LOOK).expect("a look");
    look.inputs().iter().map(|e| project::block_name(e, s.graph().node(&e.source).expect("a block")).to_owned()).collect()
}

/// Every value a person can see of every block of the look, but for the block at `except`.
fn values(s: &Studio, except: &[EdgeId]) -> Vec<(Vec<EdgeId>, Option<String>, Value)> {
    let g = s.graph();
    let mut all = Vec::new();
    for path in project::places(g, LOOK).into_iter().filter(|p| p != except) {
        let place = project::locate(g, &path).expect("a place");
        let keys = std::iter::once(None).chain(place.node.settings().iter().map(|p| Some(p.key.clone())).filter(|k| !is_wiring(k)));
        for key in keys {
            if let Some(v) = project::value_at(g, &path, key.as_deref()) {
                all.push((path.clone(), key, v));
            }
        }
    }
    all
}

/// Settings that only hand a control's value on to the blocks inside a group.
fn is_wiring(key: &Option<String>) -> bool {
    key.as_ref().is_some_and(|k| k.starts_with(project::VIA))
}

/// A folder of the test's own, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("neoset-studio-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------------------------------------------
// Presets

#[test]
fn one_click_opens_a_preset_as_a_copy_of_its_own() {
    let mut h = studio(Options { welcome: Some(false), ..Options::default() });
    assert!(h.state().document().is_blank());
    let library = h.state().document().library_rev();
    scroll_to(&mut h, "Cyber Neon");
    click(&mut h, "Cyber Neon");
    let s = h.state();
    assert_eq!(s.document().look_name(), "Cyber Neon");
    assert_eq!(s.document().origin().map(|n| n.id.as_str()), Some("l.cyber_neon"));
    assert!(!blocks(s).is_empty());
    assert_eq!(s.document().library_rev(), library, "opening changes nothing in the library");
}

#[test]
fn the_start_screen_opens_a_preset_or_an_empty_look() {
    let mut h = studio(Options::default());
    click(&mut h, "Start with Golden Seams");
    assert_eq!(h.state().document().look_name(), "Golden Seams");
    assert!(h.query_by_label("What will your picture become?").is_none(), "the start screen has done its job");

    let mut h = studio(Options::default());
    click(&mut h, "Start from Scratch");
    assert!(h.state().document().is_blank());
    assert!(h.query_by_label("What will your picture become?").is_none());
}

#[test]
fn the_first_look_starts_a_tour_that_never_comes_back_unasked() {
    let folder = Folder::new("tour");
    let opts = || Options { welcome: Some(true), home: Home::Folder(folder.0.clone()), ..Options::default() };
    let mut h = studio(opts());
    assert_eq!(h.state().tour_stop(), None, "it waits behind the start screen");
    click(&mut h, "Start with Neon Noir");
    assert_eq!(h.state().tour_stop(), Some(0));
    // Every stop finds its part of the window, and nothing is locked meanwhile.
    for stop in 1..7 {
        click(&mut h, "Next");
        assert_eq!(h.state().tour_stop(), Some(stop));
    }
    let look = h.state().document().look_rev();
    press(&mut h, CTRL, egui::Key::Z);
    assert_ne!(h.state().document().look_rev(), look);
    click(&mut h, "Start Creating");
    assert_eq!(h.state().tour_stop(), None);
    eframe::App::on_exit(h.state_mut(), None);
    let mut again = studio(opts());
    click(&mut again, "Start with Neon Noir");
    assert_eq!(again.state().tour_stop(), None);
}

#[test]
fn a_look_saved_as_a_preset_shows_where_it_comes_from() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let stock = h.state().document().library().node("l.cyber_neon").cloned();
    let at = rect(&h, Role::Slider, "Neon contours").center();
    drag(&mut h, at, at - vec2(60.0, 0.0));
    assert!(h.state().document().is_changed());
    // One in the menu bar, one beside the controls: the same action.
    h.get_all_by_role_and_label(Role::Button, "Save as Preset…").next().expect("a button").click();
    h.run_steps(4);
    write(&mut h, "Pink Wires");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    let s = h.state();
    let mine = s.document().library().nodes().find(|n| n.name == "Pink Wires").expect("in the library");
    assert_eq!(mine.based_on.as_deref(), Some("l.cyber_neon"));
    assert_eq!(s.document().library().node("l.cyber_neon").cloned(), stock, "the preset it came from is as it was");
    assert_eq!(s.document().look_name(), "Pink Wires");
    assert!(!s.document().is_changed());
    h.get_by_role_and_label(Role::Button, "Pink Wires");
}

#[test]
fn a_change_to_a_saved_preset_can_go_back_into_it() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    press(&mut h, CTRL, egui::Key::K);
    write(&mut h, "save as preset");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    write(&mut h, "Mine");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    let id = h.state().document().preset().expect("saved").id.clone();
    let at = rect(&h, Role::Slider, "Neon contours").center();
    drag(&mut h, at, at - vec2(60.0, 0.0));
    let before = h.state().document().library().node(&id).cloned();
    click(&mut h, "Update");
    let s = h.state();
    assert_ne!(s.document().library().node(&id).cloned(), before);
    assert!(!s.document().is_changed());
    assert_eq!(s.document().preset().map(|n| n.id.clone()), Some(id));
}

// ------------------------------------------------------------------------------------------------
// One block at a time

#[test]
fn a_click_selects_one_block_and_brings_its_settings_forward() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    assert!(workspace::is_in_front(h.state().layout(), Pane::Controls));
    for name in blocks(h.state()) {
        click(&mut h, &format!("Step: {name}"));
        let s = h.state();
        assert_eq!(s.selection().all().len(), 1, "{name}: one block, not several");
        assert_eq!(project::locate(s.graph(), s.selected()).map(|p| p.name().to_owned()), Some(name));
        assert!(workspace::is_in_front(s.layout(), Pane::Inspector));
    }
    press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(h.state().selection().all().is_empty());
    assert!(workspace::is_in_front(h.state().layout(), Pane::Controls), "back to the controls");
}

#[test]
fn every_node_on_the_canvas_can_be_selected_alone() {
    let mut h = with("l.cyber_neon", Workspace::Build);
    let places = project::places(h.state().graph(), LOOK);
    let nodes: Vec<egui::Pos2> =
        h.get_all_by_role(Role::Button).filter(|n| is(n, "Node: ")).map(|n| on_canvas(&h, n.rect()).center_top()).collect();
    assert!(nodes.len() > blocks(h.state()).len(), "the blocks inside groups are on the canvas too");
    let mut seen = std::collections::BTreeSet::new();
    for at in nodes {
        click_at(&mut h, at + vec2(0.0, 10.0));
        assert_eq!(h.state().selection().all().len(), 1);
        assert!(places.contains(&h.state().selected().to_vec()));
        assert!(seen.insert(h.state().selected().to_vec()), "another block than before");
    }
}

fn is<'a>(n: &impl NodeT<'a>, start: &str) -> bool {
    n.accesskit_node().label().is_some_and(|l| l.starts_with(start))
}

#[test]
fn moving_a_setting_of_one_block_leaves_all_others_alone() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    click(&mut h, "Step: Neon Scene");
    let path = h.state().selected().to_vec();
    let before = values(h.state(), &path);
    let at = rect(&h, Role::Slider, "Strength").right_center() - vec2(8.0, 0.0);
    drag(&mut h, at, at - vec2(90.0, 0.0));
    let now = project::value_at(h.state().graph(), &path, None).and_then(|v| v.as_f64()).expect("a strength");
    assert!(now < 0.9, "the drag moved it: {now}");
    assert_eq!(values(h.state(), &path), before);
}

#[test]
fn the_eye_shows_the_picture_without_a_block_and_switches_it_off_and_on() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let on = |h: &Window| project::locate(h.state().graph(), &first(h)).map(|p| p.edge.enabled);
    let eye = "Point: the picture without Neon Scene. Click: switch it off";
    let at = rect(&h, Role::Button, eye).center();
    // The block itself does nothing to the picture; its eye does, for as long as it is pointed at.
    let step = rect(&h, Role::Button, "Step: Neon Scene");
    point_at(&mut h, step.center());
    assert_eq!(h.state().peek(), None);
    point_at(&mut h, at);
    assert_eq!(h.state().peek(), Some(&Peek::Without(first(&h))));
    point_at(&mut h, step.center());
    assert_eq!(h.state().peek(), None);
    assert_eq!(on(&h), Some(true), "looking changes nothing");
    // A click counts at once: the pointer still rests on the eye, and the block must not come back.
    point_at(&mut h, at);
    click_at(&mut h, at);
    assert_eq!(on(&h), Some(false));
    assert_eq!(h.state().peek(), None, "off, and shown as off");
    point_at(&mut h, step.center());
    point_at(&mut h, at);
    assert_eq!(h.state().peek(), None, "what is off is hidden already");
    click_at(&mut h, at);
    assert_eq!(on(&h), Some(true));
    assert_eq!(h.state().peek(), None, "on, and shown as on");
    point_at(&mut h, step.center());
    point_at(&mut h, at);
    assert_eq!(h.state().peek(), Some(&Peek::Without(first(&h))), "pointing at it again hides it again");
}

fn right_click(h: &mut Window, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.run_steps(2);
    }
}

#[test]
fn the_studio_runs_on_while_a_file_window_is_open() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let dir = std::env::temp_dir().join(format!("neoset-file-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("look.neoset");
    // The person takes a while to choose.
    let (choose, chosen) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let chosen = std::sync::Mutex::new(chosen);
    h.state_mut().answer_files_with(move |what| {
        assert_eq!(what, FileQuestion::Save);
        chosen.lock().expect("one question at a time").recv().ok().flatten()
    });
    press(&mut h, CTRL, egui::Key::S);
    let before = values(h.state(), &[]);
    let at = rect(&h, Role::Slider, "Neon color").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    assert_ne!(values(h.state(), &[]), before, "the sliders still move");
    assert!(!file.exists());
    choose.send(Some(file.clone())).expect("the question is still open");
    wait(&mut h, "the project to be saved", |s| s.document().path.is_some());
    assert!(file.exists());
    // Saving once more needs no question; closing the window without a choice changes nothing.
    std::fs::remove_file(&file).expect("the project");
    press(&mut h, CTRL, egui::Key::S);
    assert!(file.exists());
    press(&mut h, CTRL_SHIFT, egui::Key::S);
    choose.send(None).expect("the question is open");
    h.run_steps(4);
    assert_eq!(h.state().document().path.as_ref(), Some(&file));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_control_gets_another_name_and_section_from_its_menu() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let menu = "Change the control “Neon contours”";
    click(&mut h, menu);
    // The name at the top of the menu: a click into it starts to edit, and the menu stays.
    let name = h.get_all_by_role(Role::TextInput).find(|n| n.accesskit_node().value().as_deref() == Some("Neon contours"));
    let at = name.expect("the name in the menu").rect().center();
    click_at(&mut h, at);
    press(&mut h, CTRL, egui::Key::A);
    write(&mut h, "Wires");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    let find = |h: &Window, name: &str| h.state().graph().node(LOOK).and_then(|n| n.settings().iter().find(|s| s.name == name)).cloned();
    assert!(find(&h, "Wires").is_some());
    click(&mut h, "Change the control “Wires”");
    click(&mut h, "Put in section");
    let field = h.get_all_by_role(Role::TextInput).last().expect("a field for a new section").rect().center();
    click_at(&mut h, field);
    write(&mut h, "Mine");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    assert_eq!(find(&h, "Wires").map(|s| s.group), Some("Mine".into()));
}

#[test]
fn a_right_click_in_a_field_copies_cuts_and_selects() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    press(&mut h, CTRL, egui::Key::F);
    write(&mut h, "warm film");
    press(&mut h, CTRL, egui::Key::A);
    let field = h.get_all_by_role(Role::TextInput).find(|n| n.accesskit_node().value().as_deref() == Some("warm film"));
    let at = field.expect("the search field").rect().left_center() + vec2(40.0, 0.0);
    let copied = |h: &mut Window, line: &str| {
        h.get_by_role_and_label(Role::Button, line).click();
        let mut text = None;
        for _ in 0..4 {
            h.run_steps(1);
            text = text.or(h.output().platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            }));
        }
        text
    };
    let is_there = |h: &Window, text: &str| h.get_all_by_role(Role::TextInput).any(|n| n.accesskit_node().value().as_deref() == Some(text));
    right_click(&mut h, at);
    assert_eq!(copied(&mut h, "Copy").as_deref(), Some("warm film"), "the right click kept the selection");
    assert!(is_there(&h, "warm film"));
    right_click(&mut h, at);
    assert_eq!(copied(&mut h, "Cut").as_deref(), Some("warm film"));
    assert!(!is_there(&h, "warm film"));
    h.event(egui::Event::Paste("neon".into()));
    h.run_steps(3);
    assert!(is_there(&h, "neon"), "the cursor is still in the field");
}

/// Goes to a workspace the way it is offered: its word in the top bar, or in the menu that takes
/// its place in a small window.
fn go_to(h: &mut Window, from: Workspace, to: Workspace) {
    if h.query_by_role_and_label(Role::RadioButton, to.label()).is_none() {
        h.get_all_by_role_and_label(Role::Button, from.label()).next().expect("the menu of workspaces").click();
        h.run_steps(2);
    }
    h.get_by_role_and_label(Role::RadioButton, to.label()).click();
    h.run_steps(4);
}

#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut all = BTreeSet::new();
    // The smallest the window can be, a common laptop at 140 %, and the usual size.
    for size in [vec2(960.0, 640.0), vec2(1207.0, 743.0), vec2(1600.0, 1000.0)] {
        let mut h = with("l.cyber_neon", Workspace::Simple);
        h.set_size(size);
        h.run_steps(4);
        let mut from = Workspace::Simple;
        for w in Workspace::ALL {
            go_to(&mut h, from, w);
            from = w;
            // Nothing of the top bar lies over anything else of it: the menus and workspaces from the
            // left, undo to export from the right.
            let words = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().unwrap_or_default();
            let bar: Vec<(String, egui::Rect)> = h
                .root()
                .children_recursive()
                .filter(|n| matches!(n.accesskit_node().role(), Role::Button | Role::RadioButton))
                .filter(|n| {
                    let l = words(n);
                    ["Help", w.label(), "Overview", "NeoAgent", "Ask NeoAgent", "Save as Preset…", "Export Picture…"].contains(&l.as_str())
                        || ["Undo", "Redo", "Find anything"].iter().any(|s| l.starts_with(s))
                })
                .map(|n| (words(&n), n.rect()))
                .filter(|(_, r)| r.bottom() < 34.0)
                .collect();
            assert!(bar.len() >= 8, "{bar:?}");
            for (i, (a, ra)) in bar.iter().enumerate() {
                assert!(ra.right() <= size.x, "{a} is past the edge at {size:?}");
                for (b, rb) in &bar[i + 1..] {
                    let both = ra.intersect(*rb);
                    if both.width() > 1.0 && both.height() > 1.0 {
                        all.insert(format!("{a} and {b} lie over each other at {size:?}"));
                    }
                }
            }
            // Once with nothing selected, once with a group: the Inspector shows the most then.
            for select in [false, true] {
                if select {
                    h.state_mut().select_first();
                }
                let panes: Vec<Pane> = h.state().layout().iter_all_tabs().map(|(_, p)| *p).collect();
                for p in panes {
                    h.state_mut().bring_forward(p);
                    h.run_steps(4);
                    all.extend(h.state().spilled().iter().map(|p| format!("{p:?} in {w:?} at {size:?}, a block selected: {select}")));
                }
            }
        }
    }
    assert!(all.is_empty(), "{all:#?}");
}

/// The path of the look's first block.
fn first(h: &Window) -> Vec<EdgeId> {
    vec![h.state().graph().node(LOOK).expect("a look").inputs()[0].id]
}

#[test]
fn the_light_shows_what_a_block_changes_and_can_stay_lit() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let light = "Point: light up what Neon Scene changes. Click: keep it lit";
    let at = rect(&h, Role::Button, light).center();
    point_at(&mut h, at);
    assert_eq!(h.state().peek(), Some(&Peek::Lit(first(&h))));
    let step = rect(&h, Role::Button, "Step: Neon Scene").center();
    point_at(&mut h, step);
    assert_eq!(h.state().peek(), None);
}

#[test]
fn every_block_says_how_much_it_matters() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    wait(&mut h, "the strength bars", |s| project::places(s.graph(), LOOK).iter().all(|p| s.impact().contains_key(p)));
    let all: Vec<f32> = h.state().impact().values().copied().collect();
    assert!(all.iter().all(|k| (0.0..=1.0).contains(k)));
    assert!(all.iter().any(|k| *k > 0.2), "some block carries the look: {all:?}");
}

// ------------------------------------------------------------------------------------------------
// Controls

#[test]
fn a_control_moves_the_picture_in_one_step_that_undo_takes_back() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let steps = h.state().document().history.len();
    let before = values(h.state(), &[]);
    let at = rect(&h, Role::Slider, "Neon color").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    let after = values(h.state(), &[]);
    assert_ne!(after, before);
    assert_eq!(h.state().document().history.len(), steps + 1, "a whole drag is one step");
    press(&mut h, CTRL, egui::Key::Z);
    assert_eq!(values(h.state(), &[]), before);
    // With Shift it is the other way, not the same again.
    press(&mut h, CTRL_SHIFT, egui::Key::Z);
    assert_eq!(values(h.state(), &[]), after);
}

#[test]
fn a_slider_stays_under_the_hand_that_first_moves_it() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let before = rect(&h, Role::Slider, "Neon color");
    drag(&mut h, before.center(), before.center() - vec2(40.0, 0.0));
    assert!(h.state().document().is_changed());
    assert_eq!(rect(&h, Role::Slider, "Neon color"), before);
}

#[test]
fn any_setting_becomes_a_control_with_a_click_on_its_diamond() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let count = |h: &Window| h.state().graph().node(LOOK).map_or(0, |n| n.settings().len());
    let before = count(&h);
    click(&mut h, "Open Neon Scene: 2 steps inside");
    click(&mut h, "Open Neon Tubing: 5 steps inside");
    click(&mut h, "Step: Levels");
    let values_before = values(h.state(), &[]);
    let free = h.get_all_by_role(Role::Button).find(|n| is(n, "Make a control of “")).expect("a free setting");
    free.click();
    h.run_steps(4);
    click(&mut h, "Make a new control of this");
    assert_eq!(count(&h), before + 1);
    assert_eq!(values(h.state(), &[]), values_before, "it starts where the setting was");
}

#[test]
fn double_clicking_a_slider_puts_it_back() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let before = values(h.state(), &[]);
    let at = rect(&h, Role::Slider, "Neon color").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    assert_ne!(values(h.state(), &[]), before);
    for pressed in [true, false, true, false] {
        let modifiers = egui::Modifiers::NONE;
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers });
        h.run_steps(1);
    }
    h.run_steps(3);
    assert_eq!(values(h.state(), &[]), before);
}

// ------------------------------------------------------------------------------------------------
// Building

#[test]
fn a_look_grows_from_nothing_by_adding_blocks() {
    let mut h = studio(Options { welcome: Some(false), workspace: Some(Workspace::Build), ..Options::default() });
    for (typed, name) in [("newsprint dots", "Newsprint Dots"), ("dark corners", "Dark Corners")] {
        h.get_all_by_label_contains("Add a Block…").next().expect("a button").click();
        h.run_steps(4);
        write(&mut h, typed);
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        assert_eq!(blocks(h.state()).last().map(String::as_str), Some(name));
    }
    assert_eq!(blocks(h.state()).len(), 2);
    press(&mut h, CTRL, egui::Key::Z);
    assert_eq!(blocks(h.state()).len(), 1);
}

#[test]
fn a_search_says_what_it_finds_among_the_other_kinds() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    choose(&mut h, "search the library");
    h.event(egui::Event::Text("sticker".into()));
    h.run_steps(4);
    // Nothing here is called that, and the way to what is stands right there.
    assert!(h.query_by_label("Sticker Outline").is_none());
    click(&mut h, "2 in Basics");
    let _ = h.get_by_role_and_label(Role::Button, "Sticker Outline");
}

#[test]
fn pointing_at_a_library_item_shows_what_a_click_would_do() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    scroll_to(&mut h, "Detective Noir");
    let preset = rect(&h, Role::Button, "Detective Noir").center();
    point_at(&mut h, preset);
    assert_eq!(h.state().peek(), Some(&Peek::Item("l.detective_noir".into())), "a preset takes the place of the look");
    h.get_by_role_and_label(Role::RadioButton, "Effects").click();
    h.run_steps(4);
    let effect = rect(&h, Role::Button, "Airy Highlights").center();
    point_at(&mut h, effect);
    assert!(matches!(h.state().peek(), Some(Peek::Adding(_))), "an effect joins the look");
    // Once it is in, the picture shows the look itself, until the pointer goes to another item.
    let before = blocks(h.state()).len();
    click_at(&mut h, effect);
    assert_eq!(blocks(h.state()).len(), before + 1);
    assert_eq!(h.state().peek(), None);
    let next = rect(&h, Role::Button, "Brighten").center();
    point_at(&mut h, next);
    assert!(matches!(h.state().peek(), Some(Peek::Adding(_))));
}

#[test]
fn a_library_item_dragged_into_the_steps_lands_where_it_is_dropped() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let before = blocks(h.state());
    scroll_to(&mut h, "Detective Noir");
    let from = rect(&h, Role::Button, "Detective Noir").center();
    let to = rect(&h, Role::Button, &format!("Step: {}", before[1])).center_top() + vec2(0.0, 3.0);
    drag(&mut h, from, to);
    let now = blocks(h.state());
    assert_eq!(now[..3], [before[0].as_str(), "Detective Noir", before[1].as_str()]);
    assert_eq!(now[2..], before[1..], "the rest stays in order");
}

#[test]
fn steps_change_places_when_dragged() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let before = blocks(h.state());
    let from = rect(&h, Role::Button, &format!("Step: {}", before[1])).left_center() + vec2(12.0, 0.0);
    let to = rect(&h, Role::Button, &format!("Step: {}", before[0])).center_top() + vec2(0.0, 3.0);
    drag(&mut h, from, to);
    let now = blocks(h.state());
    assert_eq!(now[..2], [before[1].as_str(), before[0].as_str()]);
    assert_eq!(now[2..], before[2..], "the rest stays in order");
}

#[test]
fn a_wire_pulled_to_another_input_connects_the_block_there() {
    let mut h = with("l.cyber_neon", Workspace::Build);
    let steps = |h: &Window| blocks(h.state()).len();
    let inside = |h: &Window| {
        let g = h.state().graph();
        g.node(LOOK).and_then(|n| g.node(&n.inputs()[0].source)).map_or(0, |n| n.inputs().len())
    };
    let (before, scene) = (steps(&h), inside(&h));
    let from = on_canvas(&h, rect(&h, Role::Button, "Connect Scanlines")).center();
    let to = on_canvas(&h, rect(&h, Role::Button, "Add a block to Neon Scene")).left_center();
    drag(&mut h, from, to);
    assert_eq!(steps(&h), before - 1);
    assert_eq!(inside(&h), scene + 1);
}

#[test]
fn a_deleted_block_comes_back_with_undo() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let before = blocks(h.state());
    click(&mut h, &format!("Step: {}", before[0]));
    press(&mut h, egui::Modifiers::NONE, egui::Key::Delete);
    assert_eq!(blocks(h.state()), before[1..]);
    press(&mut h, CTRL, egui::Key::Z);
    assert_eq!(blocks(h.state()), before);
}

// ------------------------------------------------------------------------------------------------
// The timeline

#[test]
fn any_version_on_the_timeline_is_a_click_away() {
    let mut h = studio(Options { open: Some("l.cyber_neon".into()), show: vec![Pane::Timeline], ..Options::default() });
    let start = values(h.state(), &[]);
    let at = rect(&h, Role::Slider, "Neon color").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    click(&mut h, "Version: Opened Cyber Neon");
    assert_eq!(values(h.state(), &[]), start);
    let versions = h.state().document().history.len();
    // Going another way from here keeps the way not taken.
    let at = rect(&h, Role::Slider, "Neon contours").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    assert_eq!(h.state().document().history.len(), versions + 1);
}

// ------------------------------------------------------------------------------------------------
// The window

#[test]
fn views_can_be_closed_brought_back_and_put_in_order_again() {
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let shown = |h: &Window| Pane::ALL.into_iter().filter(|p| workspace::is_shown(h.state().layout(), *p)).collect::<Vec<_>>();
    let at_first = shown(&h);
    assert!(!at_first.contains(&Pane::Nodes));
    press(&mut h, CTRL, egui::Key::Num7);
    assert!(workspace::is_in_front(h.state().layout(), Pane::Nodes));
    assert!(workspace::is_rearranged(Workspace::Simple, h.state().layout()));
    press(&mut h, CTRL, egui::Key::K);
    write(&mut h, "reset this workspace");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    assert_eq!(shown(&h), at_first);
    assert!(!workspace::is_rearranged(Workspace::Simple, h.state().layout()));
}

#[test]
fn everything_is_found_by_typing() {
    let mut h = studio(Options { welcome: Some(false), ..Options::default() });
    press(&mut h, CTRL, egui::Key::K);
    write(&mut h, "detective noir");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    assert_eq!(h.state().document().look_name(), "Detective Noir");
}

/// The button of a group on the map.
fn group(h: &Window, start: &str) -> egui::Rect {
    h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(start))).rect()
}

#[test]
fn the_map_starts_with_named_groups_that_open() {
    let mut h = with("l.cyber_neon", Workspace::Overview);
    let map = h.state().map();
    assert_eq!(map.count(), h.state().document().library().nodes().count(), "everything is in some group");
    assert!(map.groups().count() < 45, "few enough to take in at once");
    assert!(h.query_by_label_contains("On the map:").is_none(), "nothing but groups at first");
    let look = h.state().document().look_rev();
    let at = group(&h, "Presets: Cinematic").center();
    click_at(&mut h, at);
    h.run_steps(3);
    // A click on an item looks into it, and leaves the look alone.
    let at = rect(&h, Role::Button, "On the map: Detective Noir").center();
    click_at(&mut h, at);
    assert_eq!(h.state().selection().item.as_deref(), Some("l.detective_noir"));
    assert_eq!(h.state().map().focus(), Some("l.detective_noir"));
    assert_eq!(h.state().document().look_rev(), look);
}

#[test]
fn the_map_shows_what_a_preset_is_made_of_and_the_way_back() {
    let mut h = with("l.cyber_neon", Workspace::Overview);
    h.state_mut().show_on_map("l.cyber_neon");
    h.run_steps(4);
    // All of it, down to the basics, and nothing else.
    let library = h.state().document().library();
    let made_of: BTreeSet<String> =
        library.descendants("l.cyber_neon").iter().filter_map(|id| library.node(id)).map(|n| n.name.clone()).collect();
    let users: BTreeSet<String> =
        library.ancestors("l.cyber_neon").iter().filter_map(|id| library.node(id)).map(|n| n.name.clone()).collect();
    let shown: BTreeSet<String> = h
        .query_all_by_label_contains("On the map: ")
        .filter_map(|n| n.accesskit_node().label())
        .map(|l| l.trim_start_matches("On the map: ").to_owned())
        .collect();
    assert_eq!(shown, made_of.union(&users).cloned().collect());
    // Into a part, one step back, and back to everything.
    let at = h.query_all_by_label("On the map: Scanlines").next().expect("a part").rect().center();
    click_at(&mut h, at);
    assert_eq!(h.state().map().focus(), Some("g.scanlines"));
    press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert_eq!(h.state().map().focus(), Some("l.cyber_neon"));
    assert_eq!(h.state().selection().item.as_deref(), Some("l.cyber_neon"));
    press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert_eq!(h.state().map().focus(), None);
    assert_eq!(h.state().selection().item, None);
}

#[test]
fn the_parts_of_a_preset_fit_a_small_window_too() {
    let mut h = with("l.cyber_neon", Workspace::Overview);
    h.state_mut().show_on_map("l.cyber_neon");
    h.set_size(vec2(760.0, 700.0));
    h.run_steps(6);
    let edge = rect(&h, Role::Image, "Your picture").left();
    let parts: Vec<egui::Rect> = h.query_all_by_label_contains("On the map: ").map(|n| n.rect()).collect();
    assert!(parts.len() > 5);
    assert!(parts.iter().all(|r| r.right() <= edge && r.width() > 100.0), "none is cut off at {edge}: {parts:?}");
}

#[test]
fn a_search_on_the_map_opens_what_it_finds() {
    let mut h = with("l.cyber_neon", Workspace::Overview);
    let at = h.get_by(|n| n.role() == Role::TextInput && n.placeholder().is_some_and(|p| p.contains("Search everything"))).rect().center();
    click_at(&mut h, at);
    write(&mut h, "halftone");
    h.run_steps(3);
    let n = h.state().map().count();
    assert!((2..80).contains(&n), "{n}");
    assert!(h.query_all_by_label_contains("On the map: ").count() == n, "all that was found is in sight");
}

#[test]
fn every_way_to_see_the_map_shows_the_same_things() {
    let mut h = with("l.cyber_neon", Workspace::Overview);
    let n = h.state().map().count();
    for shape in ["All at once", "Pictures"] {
        let at = rect(&h, Role::RadioButton, shape).center();
        click_at(&mut h, at);
        assert_eq!(h.query_all_by_label_contains("On the map: ").count(), n, "{shape}");
    }
}

// ------------------------------------------------------------------------------------------------
// The subject of the picture

/// A picture of the person's own: nothing says what it is of.
fn own_picture(folder: &Folder) -> PathBuf {
    let file = folder.0.join("own.png");
    let scene = neofx::sample::scene(480, 320);
    let at = |x: u32, y: u32| scene.at(x as isize, y as isize).map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    image::RgbaImage::from_fn(480, 320, |x, y| image::Rgba(at(x, y))).save(&file).expect("saved");
    file
}

/// How much of the subject there is at a place of the picture, given in shares of its size.
fn subject_at(s: &Studio, x: f32, y: f32) -> f32 {
    let p = s.picture();
    p.subject.as_ref().map_or(0.0, |m| m.at((x * p.width as f32) as isize, (y * p.height as f32) as isize))
}

/// Where such a place is in the window, with the whole picture in view.
fn in_window(h: &Window, x: f32, y: f32) -> egui::Pos2 {
    let canvas = rect(h, Role::Image, "Your picture");
    let (w, t) = (h.state().picture().width as f32, h.state().picture().height as f32);
    let k = (canvas.width() / w).min(canvas.height() / t) * 0.97;
    canvas.center() + vec2((x - 0.5) * w * k, (y - 0.5) * t * k)
}

fn choose(h: &mut Window, command: &str) {
    press(h, CTRL, egui::Key::K);
    write(h, command);
    press(h, egui::Modifiers::NONE, egui::Key::Enter);
}

#[test]
fn a_look_that_needs_a_subject_finds_it_by_itself() {
    let folder = Folder::new("found");
    let mut h = studio(Options {
        picture: Some(own_picture(&folder)),
        open: Some("g.sticker".into()),
        workspace: Some(Workspace::Simple),
        ..Options::default()
    });
    wait(&mut h, "the subject", |s| s.subject().known == Known::Found);
    assert!(h.state().picture().subject.is_some());
    let _ = h.get_by_label("Fix with a Brush");
}

#[test]
fn the_built_in_photos_know_their_subject_from_the_start() {
    let mut h = with("g.sticker", Workspace::Simple);
    wait(&mut h, "the outline", |s| s.picture().subject.is_some());
    assert!(h.state().subject().search.is_none());
    assert!(subject_at(h.state(), 0.4, 0.4) > 0.9 && subject_at(h.state(), 0.9, 0.1) < 0.1);
}

#[test]
fn the_subject_is_not_looked_for_once_that_is_turned_off() {
    let folder = Folder::new("asked");
    let opts = || Options {
        home: Home::Folder(folder.0.clone()),
        picture: Some(own_picture(&folder)),
        open: Some("g.sticker".into()),
        workspace: Some(Workspace::Simple),
        ..Options::default()
    };
    let mut h = studio(opts());
    choose(&mut h, "find the subject by itself");
    let saved = folder.0.join("studio.json");
    wait(&mut h, "the settings to be saved", |_| saved.exists());
    drop(h);
    // It stays that way.
    let mut h = studio(opts());
    std::thread::sleep(Duration::from_millis(1200));
    h.run_steps(4);
    assert_eq!(h.state().subject().known, Known::Not);
    click(&mut h, "Find It");
    wait(&mut h, "the subject", |s| s.subject().known == Known::Found);
}

#[test]
fn a_brush_puts_the_subject_right_stroke_by_stroke() {
    let mut h = with("g.sticker", Workspace::Simple);
    wait(&mut h, "the outline", |s| s.picture().subject.is_some());
    let versions = h.state().document().history.len();
    click(&mut h, "Subject");
    click(&mut h, "Follow edges");
    let (from, to) = (in_window(&h, 0.82, 0.12), in_window(&h, 0.92, 0.12));
    drag(&mut h, from, to);
    assert_eq!(h.state().document().painted.strokes.len(), 1);
    wait(&mut h, "the added part", |s| subject_at(s, 0.87, 0.12) > 0.9);
    // Holding Alt takes away instead.
    let at = in_window(&h, 0.4, 0.4);
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event_modifiers(
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::ALT },
            egui::Modifiers::ALT,
        );
        h.run_steps(2);
    }
    wait(&mut h, "the hole", |s| subject_at(s, 0.4, 0.4) < 0.1);
    press(&mut h, CTRL, egui::Key::Z);
    wait(&mut h, "the hole gone", |s| subject_at(s, 0.4, 0.4) > 0.9);
    assert!(subject_at(h.state(), 0.87, 0.12) > 0.9, "only the last stroke is taken back");
    press(&mut h, CTRL_SHIFT, egui::Key::Z);
    wait(&mut h, "the hole again", |s| subject_at(s, 0.4, 0.4) < 0.1);
    assert_eq!(h.state().document().history.len(), versions, "the look has not changed");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!h.state().subject().editing);
}

#[test]
fn a_project_keeps_what_was_painted() {
    let folder = Folder::new("painted");
    let mut h = with("g.sticker", Workspace::Simple);
    click(&mut h, "Subject");
    let at = in_window(&h, 0.9, 0.12);
    drag(&mut h, at, at - vec2(30.0, 0.0));
    let file = folder.0.join("bird.neoset");
    let sample = Some(neoset_studio::samples::Sample::Hornbill.as_file());
    std::fs::write(&file, h.state().document().to_project(sample.as_deref())).expect("written");
    let painted = h.state().document().painted.clone();
    assert_eq!(painted.strokes.len(), 1);
    let again = studio(Options { file: Some(file), ..Options::default() });
    assert_eq!(again.state().document().painted, painted);
}

// ------------------------------------------------------------------------------------------------
// Keeping things

#[test]
fn a_project_opens_with_its_look_and_its_whole_timeline() {
    let folder = Folder::new("project");
    let mut h = with("l.cyber_neon", Workspace::Simple);
    let at = rect(&h, Role::Slider, "Neon color").center();
    drag(&mut h, at, at - vec2(80.0, 0.0));
    let file = folder.0.join("cat.neoset");
    std::fs::write(&file, h.state().document().to_project(None)).expect("written");
    let again = studio(Options { file: Some(file), ..Options::default() });
    // The blocks get new numbers; everything else is the same.
    let all = |h: &Window| values(h.state(), &[]).into_iter().map(|(_, key, v)| (key, v)).collect::<Vec<_>>();
    assert_eq!(all(&again), all(&h));
    assert_eq!(again.state().document().history.len(), h.state().document().history.len());
}

#[test]
fn own_presets_and_the_last_look_are_there_the_next_time() {
    let folder = Folder::new("home");
    let opts = || Options { home: Home::Folder(folder.0.clone()), ..Options::default() };
    let mut h = studio(Options { open: Some("l.vapor_dream".into()), ..opts() });
    press(&mut h, CTRL, egui::Key::K);
    write(&mut h, "save as preset");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    write(&mut h, "Seaside");
    press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    let done = folder.0.join("last-session.neoset");
    wait(&mut h, "the autosave", |_| done.exists() && folder.0.join("library.neodag.json").exists());
    drop(h);

    let mut h = studio(opts());
    assert!(h.state().document().library().nodes().any(|n| n.name == "Seaside"));
    click(&mut h, "Carry On Where You Left Off");
    assert_eq!(h.state().document().look_name(), "Seaside");
}

/// What the block that places the subject in the look has `key` set to.
fn placed(s: &Studio, key: &str) -> f64 {
    let g = s.document().graph();
    let place = |p: &Vec<EdgeId>| project::node_at(g, p).is_some_and(|n| n.id == "g.place_subject");
    let path = project::places(g, LOOK).into_iter().find(place).expect("a block that places the subject");
    project::value_at(g, &path, Some(key)).and_then(|v| v.as_f64()).expect("a number")
}

#[test]
fn the_subject_is_dragged_and_sized_on_the_picture() {
    let mut h = with("l.sticker_pop", Workspace::Simple);
    wait(&mut h, "the outline", |s| s.picture().subject.is_some());
    h.run_steps(4);
    assert_eq!((placed(h.state(), "x"), placed(h.state(), "y")), (0.0, 0.0));
    let versions = h.state().document().history.len();
    let (from, to) = (in_window(&h, 0.5, 0.6), in_window(&h, 0.6, 0.5));
    drag(&mut h, from, to);
    let (x, y) = (placed(h.state(), "x"), placed(h.state(), "y"));
    assert!((x - 0.2).abs() < 0.02 && (y + 0.2).abs() < 0.02, "a tenth of the picture across and up: {x} {y}");
    assert_eq!(h.state().document().history.len(), versions + 1, "one drag is one step");
    press(&mut h, CTRL, egui::Key::Z);
    assert_eq!((placed(h.state(), "x"), placed(h.state(), "y")), (0.0, 0.0));
    // Near the middle of the picture it catches: a few points more or less end up the same.
    let photo = h.state().picture();
    let at = photo.subject.as_ref().and_then(|m| subject_box(m)).expect("a subject");
    let mut p = neodag::Params::default();
    for (k, v) in [("fill", 0.8), ("room", 90.0), ("size", 1.0)] {
        p.set(k, Value::Num(v));
    }
    let now = Placement::new(&at, photo.width, photo.height, &p, &neofx::Ctx::look(photo));
    let shown = |h: &Window, x: f32, y: f32| {
        let photo = h.state().picture();
        in_window(h, x / photo.width as f32, y / photo.height as f32)
    };
    let off = in_window(&h, 0.5, 0.5) - shown(&h, now.centre[0], now.centre[1]);
    let mut ends = Vec::new();
    for near in [-4.0, 4.0] {
        drag(&mut h, from, from + off + Vec2::splat(near));
        ends.push((placed(h.state(), "x"), placed(h.state(), "y")));
        press(&mut h, CTRL, egui::Key::Z);
    }
    assert!((ends[0].0 - ends[1].0).abs() < 1e-3 && (ends[0].1 - ends[1].1).abs() < 1e-3, "{ends:?}");
    // The upper right corner, halfway in to what the photo cuts off at the lower left.
    let (corner, pivot) = (shown(&h, now.centre[0] + now.half[0], now.centre[1] - now.half[1]), shown(&h, now.pivot[0], now.pivot[1]));
    drag(&mut h, corner, corner.lerp(pivot, 0.5));
    assert!((placed(h.state(), "size") - 0.5).abs() < 0.05, "{}", placed(h.state(), "size"));
}
