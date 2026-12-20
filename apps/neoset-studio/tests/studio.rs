//! The studio driven the way a person drives it: through its widgets and shortcuts, found by
//! their accessible names (what a screen reader announces).

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use neoset_studio::theme::Brightness;
use neoset_studio::{Options, Studio};

fn studio(opts: Options) -> Harness<'static, Studio> {
    // The person's saved brightness must not change what the tests see.
    let opts = Options { brightness: opts.brightness.or(Some(Brightness::MediumGray)), ..opts };
    let mut h = Harness::builder().with_size([1600.0, 1000.0]).build_eframe(move |cc| Studio::new(&cc.egui_ctx, opts));
    h.run_steps(4);
    h
}

fn cmd() -> egui::Modifiers {
    egui::Modifiers::COMMAND
}

/// Presses at `from`, moves to `to` in small steps and lets go, as a hand drags.
fn drag(h: &mut Harness<'_, Studio>, from: egui::Pos2, to: egui::Pos2) {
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

#[test]
fn clicking_a_library_row_selects_and_previews_it() {
    let mut h = studio(Options::default());
    assert_eq!(h.state().selected(), Some("s.linxen_signature"));
    h.get_by_role_and_label(Role::ListItem, "Neon Noir").click();
    h.run_steps(3);
    assert_eq!(h.state().selected(), Some("s.neon_noir"));
    assert_eq!(h.state().previewed(), Some("s.neon_noir"));
}

#[test]
fn a_new_node_gets_a_path_from_the_add_menu_and_undo_takes_it_back() {
    let mut h = studio(Options::default());
    let before = h.state().graph().len();
    h.key_press_modifiers(egui::Modifiers { shift: true, ..cmd() }, egui::Key::N);
    h.run_steps(3);
    assert_eq!(h.state().graph().len(), before + 1);
    let id = h.state().selected().map(str::to_owned).unwrap_or_default();
    assert!(h.state().graph().node(&id).is_some_and(|n| n.inputs().is_empty()));

    h.get_by_label("+ Path").click();
    h.run_steps(2);
    h.event(egui::Event::Text("Film Grain".into()));
    h.run_steps(2);
    h.get_by_label_contains("Film Grain  ·").click();
    h.run_steps(3);
    let paths = h.state().graph().node(&id).map(|n| n.inputs().len());
    assert_eq!(paths, Some(1), "the menu adds the chosen node as a path");

    h.key_press_modifiers(cmd(), egui::Key::Z);
    h.run_steps(3);
    assert_eq!(h.state().graph().node(&id).map(|n| n.inputs().len()), Some(0), "undo removes the path again");
}

#[test]
fn the_command_palette_jumps_to_a_node() {
    let mut h = studio(Options::default());
    h.key_press_modifiers(cmd(), egui::Key::K);
    h.run_steps(2);
    h.event(egui::Event::Text("detective noir".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().selected(), Some("l.detective_noir"));
}

#[test]
fn a_shortcut_with_shift_is_not_taken_for_the_one_without() {
    let mut h = studio(Options::default());
    let before = h.state().graph().len();
    // Ctrl+Shift+N (New Node) must not run Ctrl+N (New from Stock), which would keep the count.
    h.key_press_modifiers(egui::Modifiers { shift: true, ..cmd() }, egui::Key::N);
    h.run_steps(3);
    assert_eq!(h.state().graph().len(), before + 1);
}

#[test]
fn removing_a_path_from_its_menu_is_undoable() {
    let mut h = studio(Options { select: Some("l.cyber_neon".into()), ..Options::default() });
    let paths = |h: &Harness<'_, Studio>| h.state().graph().node("l.cyber_neon").map(|n| n.inputs().len()).unwrap_or(0);
    let start = paths(&h);
    assert!(start >= 2);
    if let Some(menu) = h.get_all_by_label("⋯").next() {
        menu.click();
    }
    h.run_steps(2);
    h.get_by_label("Remove path").click();
    h.run_steps(3);
    assert_eq!(paths(&h), start - 1);
    assert!(h.state().can_undo());
    h.key_press_modifiers(cmd(), egui::Key::Z);
    h.run_steps(3);
    assert_eq!(paths(&h), start);
}

#[test]
fn an_edited_stock_node_reverts_to_stock_in_one_step() {
    let mut h = studio(Options { select: Some("l.cyber_neon".into()), ..Options::default() });
    let stock = h.state().graph().node("l.cyber_neon").cloned();
    assert!(h.query_by_label_contains("Revert to Stock").is_none(), "nothing to revert before an edit");
    if let Some(menu) = h.get_all_by_label("⋯").next() {
        menu.click();
    }
    h.run_steps(2);
    h.get_by_label("Remove path").click();
    h.run_steps(3);
    assert_ne!(h.state().graph().node("l.cyber_neon").cloned(), stock);
    h.get_by_label_contains("Revert to Stock").click();
    h.run_steps(3);
    let now = h.state().graph().node("l.cyber_neon").map(|n| (n.kind.clone(), n.name.clone()));
    assert_eq!(now, stock.map(|n| (n.kind, n.name)), "back to the stock definition");
    assert!(h.query_by_label_contains("Revert to Stock").is_none());
    // One undo brings the edit back.
    h.key_press_modifiers(cmd(), egui::Key::Z);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Revert to Stock").is_some());
}

#[test]
fn a_library_row_dragged_onto_the_paths_becomes_a_path() {
    let mut h = studio(Options::default());
    h.key_press_modifiers(egui::Modifiers { shift: true, ..cmd() }, egui::Key::N);
    h.run_steps(3);
    let id = h.state().selected().map(str::to_owned).unwrap_or_default();
    h.get_by_role_and_label(Role::ListItem, "Neon Noir").scroll_to_me();
    h.run_steps(3);
    let from = h.get_by_role_and_label(Role::ListItem, "Neon Noir").rect().center();
    let to = h.get_by_role_and_label(Role::List, "Paths").rect().center();
    drag(&mut h, from, to);
    let sources: Vec<String> =
        h.state().graph().node(&id).map(|n| n.inputs().iter().map(|e| e.source.clone()).collect()).unwrap_or_default();
    assert_eq!(sources, ["s.neon_noir"], "the dropped node is the new node's path");
}

#[test]
fn a_path_dragged_by_its_grip_below_the_next_one_moves_there() {
    let mut h = studio(Options { select: Some("s.linxen_signature".into()), ..Options::default() });
    let order = |h: &Harness<'_, Studio>| -> Vec<String> {
        h.state().graph().node("s.linxen_signature").map(|n| n.inputs().iter().map(|e| e.source.clone()).collect()).unwrap_or_default()
    };
    let before = order(&h);
    assert!(before.len() >= 2);
    let first = h.state().graph().node(&before[0]).map(|n| n.name.clone()).unwrap_or_default();
    assert!(before.len() >= 3);
    let third = h.state().graph().node(&before[2]).map(|n| n.name.clone()).unwrap_or_default();
    let from = h.get_by_role_and_label(Role::Button, &format!("Reorder {first}")).rect().center();
    // Just above the third card: the slot between the second and the third.
    let target = h.get_by_role_and_label(Role::Button, &format!("Reorder {third}")).rect().center() - egui::vec2(0.0, 12.0);
    drag(&mut h, from, target);
    let after = order(&h);
    assert_eq!(after[0], before[1], "the second path is now first");
    assert_eq!(after[1], before[0], "the dragged path follows it");
}
