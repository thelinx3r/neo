//! The studio driven the way a person drives it: through its widgets and shortcuts, found by
//! their accessible names (what a screen reader announces).

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use neoset_studio::{Options, Studio};

fn studio(opts: Options) -> Harness<'static, Studio> {
    let mut h = Harness::builder().with_size([1600.0, 1000.0]).build_eframe(move |cc| Studio::new(&cc.egui_ctx, opts));
    h.run_steps(4);
    h
}

fn cmd() -> egui::Modifiers {
    egui::Modifiers::COMMAND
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
