//! Finding a look without knowing what anything is called: Explore, Blend and Watch, driven the
//! way a person drives them.

#![expect(clippy::expect_used, reason = "a test that cannot go on should say why; clippy only knows this inside #[test] functions")]

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, vec2};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use neodag::Graph;
use neodag::project::{self, LOOK, OUT};
use neolab::blend::{self, At};
use neolab::explore::{MIDDLE, TILES};
use neoset_studio::panels::{Peek, picture_key};
use neoset_studio::prefs::Home;
use neoset_studio::theme::Brightness;
use neoset_studio::workspace::Workspace;
use neoset_studio::{Options, Studio};

type Window = Harness<'static, Studio>;

fn studio(preset: Option<&str>, workspace: Workspace) -> Window {
    let opts = Options {
        open: preset.map(str::to_owned),
        workspace: Some(workspace),
        brightness: Some(Brightness::MediumGray),
        home: Home::Nowhere,
        welcome: Some(false),
        ..Options::default()
    };
    let mut h =
        Harness::builder().with_size([1600.0, 1000.0]).with_step_dt(1.0 / 60.0).build_eframe(move |cc| Studio::new(&cc.egui_ctx, opts));
    h.run_steps(4);
    h
}

/// Two presets, whatever the library holds.
fn two() -> [String; 2] {
    let g = neodag::stock::graph().expect("stock");
    let ids: Vec<String> = neolab::presets(&g).map(|n| n.id.clone()).collect();
    [ids[1].clone(), ids[ids.len() - 2].clone()]
}

fn name_of(id: &str) -> String {
    neodag::stock::graph().expect("stock").node(id).expect("a preset").name.clone()
}

/// A preset whose film has a group that can be opened.
fn with_a_group() -> String {
    let g = neodag::stock::graph().expect("stock");
    neolab::presets(&g)
        .map(|n| n.id.clone())
        .find(|id| {
            let mut g = g.clone();
            project::open(&mut g, id).expect("open");
            let look = project::extract(&g);
            let film = neolab::playback::steps(&look, Default::default(), &neolab::playback::opening(&look));
            film.len() < 9 && film.iter().any(|s| s.inside > 1)
        })
        .expect("a preset with a group")
}

fn wait(h: &mut Window, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(60), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(2);
    }
}

fn click(h: &mut Window, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(4);
}

fn mouse(h: &mut Window, pos: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
}

/// Presses at `from`, moves to `to` in small steps and lets go, as a hand drags.
fn drag(h: &mut Window, from: Pos2, to: Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    mouse(h, from, true);
    for k in 1..=12 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 12.0)));
        h.run_steps(1);
    }
    mouse(h, to, false);
    h.run_steps(3);
}

fn undo(h: &mut Window) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
}

fn does(look: &Graph) -> u64 {
    picture_key(look, OUT)
}

fn name(s: &Studio) -> String {
    s.graph().node(LOOK).expect("a look").name.clone()
}

fn versions(s: &Studio) -> usize {
    s.document().history.len()
}

/// The button of a variation, by its number on the grid.
fn tile(h: &Window, i: usize) -> Pos2 {
    let start = format!("Version {}: ", i + 1);
    h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(&start))).rect().center()
}

fn click_at(h: &mut Window, pos: Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.run_steps(1);
    mouse(h, pos, true);
    mouse(h, pos, false);
    h.run_steps(3);
}

/// Waits for the grid that `grown` says: around a look, or of new styles.
fn wait_for_grid(h: &mut Window, grown: bool) {
    wait(h, "a grid", |s| {
        let r = s.explore().trail().round();
        !s.explore().is_busy() && r.is_some_and(|r| r.tiles.len() == TILES && r.around.is_some() == grown)
    });
    // The new pictures come in one after the other.
    h.run_steps(60);
}

#[test]
fn a_fresh_picture_is_offered_nine_styles_and_the_picked_one_grows_eight_more() {
    let mut h = studio(None, Workspace::Explore);
    wait_for_grid(&mut h, false);
    let first = h.state().explore().trail().round().expect("a grid").tiles.clone();
    let before = versions(h.state());
    let at = tile(&h, 2);
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(10);
    assert!(matches!(h.state().peek(), Some(Peek::Look(s)) if s.name == first[2].words.join(" · ")), "pointing at one tries it on");
    click_at(&mut h, at);
    assert_eq!(name(h.state()), name_of(first[2].preset.as_deref().expect("a preset")), "the click opened it");
    assert_eq!(versions(h.state()), before + 1, "as one step");
    wait_for_grid(&mut h, true);
    let next = h.state().explore().trail().round().expect("a grid").tiles.clone();
    assert_eq!(does(&next[MIDDLE].look), does(h.state().document().look()), "it stands in the middle");
    // The next pick is a change of the same look.
    let at = tile(&h, 0);
    click_at(&mut h, at);
    assert_eq!(does(h.state().document().look()), does(&next[0].look));
    assert_eq!(versions(h.state()), before + 2);
    wait_for_grid(&mut h, true);
    assert_eq!(h.state().explore().trail().rounds().0.len(), 3);
    // Undo goes back to the grid it was picked from.
    undo(&mut h);
    assert_eq!(does(h.state().document().look()), does(&next[MIDDLE].look));
    wait(&mut h, "the grid before", |s| s.explore().trail().rounds().1 == 1);
    let back = h.state().explore().trail().round().expect("a grid");
    assert!(back.tiles.iter().zip(&next).all(|(a, b)| does(&a.look) == does(&b.look)), "with the same nine");
}

/// The first preset that works on the subject of the picture.
fn a_cut_out() -> String {
    let g = neodag::stock::graph().expect("stock");
    neolab::presets(&g).map(|n| n.id.clone()).find(|id| g.needs_subject(id)).expect("a preset with a cut-out")
}

#[test]
fn someone_who_waits_sees_how_far_it_is() {
    let mut h = studio(None, Workspace::Explore);
    let mut seen = Vec::new();
    wait(&mut h, "progress", |s| s.explore().is_busy());
    let until = Instant::now() + Duration::from_secs(60);
    while h.state().explore().trail().round().is_none() {
        assert!(Instant::now() < until, "no grid");
        h.run_steps(1);
        seen.extend(h.query_by_role_and_label(Role::ProgressIndicator, "New pictures").and_then(|n| n.accesskit_node().numeric_value()));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(seen.iter().any(|v| *v > 0.2 && *v < 0.95), "{seen:?}");
    // The grid never comes empty: the small pictures it was chosen by are there with it.
    assert!(h.state().explore().is_filled());
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::ProgressIndicator, "New pictures").is_none(), "it is done");
}

#[test]
fn a_grid_that_was_left_early_is_finished_when_someone_comes_back() {
    let mut h = studio(Some(&a_cut_out()), Workspace::Explore);
    let round = |s: &Studio, at: usize| s.explore().trail().rounds().1 == at && s.explore().trail().rounds().0.len() > at;
    wait(&mut h, "a grid", |s| round(s, 0));
    assert!(h.state().explore().is_filled());
    // A click before the sharp pictures are there stops the work on them.
    h.run_steps(40);
    let at = tile(&h, 0);
    click_at(&mut h, at);
    wait(&mut h, "the next grid", |s| round(s, 1));
    undo(&mut h);
    wait(&mut h, "the grid before", |s| round(s, 0));
    assert!(h.state().explore().is_filled());
    wait(&mut h, "all of its pictures", |s| s.explore().is_sharp());
}

#[test]
fn the_grid_starts_at_the_look_and_follows_it() {
    let [a, _] = two();
    let mut h = studio(Some(&a), Workspace::Explore);
    wait_for_grid(&mut h, true);
    let middle = |s: &Studio| does(&s.explore().trail().round().expect("a grid").tiles[MIDDLE].look);
    assert_eq!(middle(h.state()), does(h.state().document().look()));
    // Something else changes the look: a control beside the grid.
    let slider = h
        .get_all_by_role(Role::Slider)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == "Overall strength"))
        .expect("a control")
        .rect();
    drag(&mut h, slider.right_center() - vec2(8.0, 0.0), slider.center());
    assert_ne!(middle(h.state()), does(h.state().document().look()));
    wait(&mut h, "a grid around the changed look", |s| !s.explore().is_busy() && middle(s) == does(s.document().look()));
}

#[test]
fn something_always_changes_in_the_variations() {
    let [a, _] = two();
    let mut h = studio(Some(&a), Workspace::Explore);
    wait_for_grid(&mut h, true);
    for kind in ["settings", "colors", "effects", "mixes"] {
        click(&mut h, kind);
    }
    let kinds = h.state().explore().trail().kinds.clone();
    assert_eq!(kinds.len(), 1, "the last one stays on: {kinds:?}");
    wait_for_grid(&mut h, true);
    let tiles = &h.state().explore().trail().round().expect("a grid").tiles;
    assert!(tiles.iter().all(|t| t.kinds().iter().all(|k| kinds.contains(k))), "only what is on changes");
}

/// Finds the preset in the Blend view and clicks it.
fn mix_with(h: &mut Window, id: &str) {
    let card = format!("Mix with {}", name_of(id));
    h.get_by_role_and_label(Role::Button, &card).scroll_to_me();
    h.run_steps(30);
    click(h, &card);
    wait(h, "the blend", |s| blend::sides(s.document().look()).is_some());
    h.run_steps(3);
}

#[test]
fn a_look_and_a_preset_mix_and_the_dot_moves_between_them() {
    let [a, b] = two();
    let mut h = studio(Some(&a), Workspace::Blend);
    let before = versions(h.state());
    mix_with(&mut h, &b);
    let sides = blend::sides(h.state().document().look()).expect("a blend");
    assert_eq!(sides.names, [name_of(&a), name_of(&b)]);
    assert_eq!(versions(h.state()), before + 1);
    // The ends of the pad are the two looks themselves.
    let place = |s: &Studio| blend::place(s.document().look()).expect("a place");
    let pad = h.get_by_role_and_label(Role::Slider, "Blend pad").rect();
    click_at(&mut h, pad.center());
    assert_eq!(place(h.state()), At::MIDDLE);
    let ends: Vec<Pos2> = h.get_all_by_role_and_label(Role::Button, &sides.names[1]).map(|n| n.rect().center()).collect();
    click_at(&mut h, ends[ends.len() - 1]);
    assert_eq!(place(h.state()), At::SECOND);
    // A drag is one step, however far it goes.
    let steps = versions(h.state());
    std::thread::sleep(Duration::from_millis(1100));
    drag(&mut h, pad.center() + vec2(60.0, 0.0), pad.center() + vec2(-60.0, 40.0));
    let there = place(h.state());
    assert!(there.style < 0.5 && there.colours > there.style, "left and down: {there:?}");
    assert_eq!(versions(h.state()), steps + 1);
    undo(&mut h);
    assert_eq!(place(h.state()), At::SECOND);
    // The other one works last.
    let other = &sides.names[1 - sides.on_top];
    h.get_by_role_and_label(Role::RadioButton, other).click();
    h.run_steps(4);
    assert_eq!(blend::sides(h.state().document().look()).expect("a blend").on_top, 1 - sides.on_top);
}

#[test]
fn a_preset_dropped_on_the_pad_takes_that_side() {
    let [a, b] = two();
    let mut h = studio(Some(&a), Workspace::Blend);
    mix_with(&mut h, &b);
    let pad = h.get_by_role_and_label(Role::Slider, "Blend pad").rect();
    // The first card of the library that is neither of them.
    let taken = [name_of(&a), name_of(&b)];
    let g = neodag::stock::graph().expect("stock");
    let names: Vec<&str> = neolab::presets(&g).map(|n| n.name.as_str()).filter(|n| !taken.iter().any(|t| t == n)).collect();
    let (card, from) = h
        .get_all_by_role(Role::Button)
        .filter_map(|n| Some((n.accesskit_node().label()?, n.rect())))
        .find(|(l, r)| names.contains(&l.as_str()) && r.right() < 300.0 && r.top() > 150.0 && r.bottom() < 900.0)
        .expect("a card in the library");
    drag(&mut h, from.center(), pad.center() + vec2(80.0, 10.0));
    wait(&mut h, "the new blend", |s| blend::sides(s.document().look()).is_some_and(|s| s.names[1] == card));
    assert_eq!(blend::sides(h.state().document().look()).expect("a blend").names[0], taken[0], "the other side stays");
}

#[test]
fn a_film_runs_from_the_picture_to_the_finished_look() {
    let [a, _] = two();
    let mut h = studio(Some(&a), Workspace::Watch);
    h.run_steps(2);
    assert!(h.state().watch().is_playing(), "it starts by itself");
    h.get_by_role_and_label(Role::RadioButton, "Fast").click();
    wait(&mut h, "the end", |s| !s.watch().is_playing());
    let (at, steps) = h.state().watch().position();
    assert!(steps > 0 && at == steps);
    assert_eq!(does(&h.state().watch().steps()[steps - 1].look), does(h.state().document().look()), "the last step is the look");
    assert!(h.state().selected().is_empty(), "the whole look is what is on show");
    // Space plays it again, and stops it.
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(h.state().watch().is_playing());
    assert_eq!(h.state().watch().position().0, 0);
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(!h.state().watch().is_playing());
}

#[test]
fn a_step_that_is_clicked_is_the_block_to_change() {
    let id = with_a_group();
    let mut h = studio(Some(&id), Workspace::Watch);
    h.run_steps(2);
    let film = h.state().watch().steps().to_vec();
    click(&mut h, &format!("Step 1: {}", film[0].name));
    assert!(!h.state().watch().is_playing());
    assert_eq!(h.state().watch().position().0, 1);
    assert_eq!(h.state().selected(), film[0].path);
    // A group opens into the steps inside, and closes again.
    let (at, group) = film.iter().enumerate().find(|(_, s)| s.inside > 1).expect("a group");
    h.get_by_role_and_label(Role::Button, &format!("Step {}: {}", at + 1, group.name)).scroll_to_me();
    h.run_steps(20);
    let open: Vec<Pos2> = h.get_all_by_role_and_label(Role::Button, &format!("Open {}", group.name)).map(|n| n.rect().center()).collect();
    click_at(&mut h, open[open.len() - 1]);
    let more = h.state().watch().steps().len();
    assert_eq!(more, film.len() + group.inside - 1);
    let close: Vec<Pos2> = h.get_all_by_role_and_label(Role::Button, &format!("Close {}", group.name)).map(|n| n.rect().center()).collect();
    click_at(&mut h, close[close.len() - 1]);
    assert_eq!(h.state().watch().steps().len(), film.len());
    // Down to the single effects.
    h.get_by_role_and_label(Role::RadioButton, "Every effect").click();
    h.run_steps(4);
    assert!(h.state().watch().steps().iter().all(|s| s.inside == 0));
}
