use super::{Intent, View};
use eframe::egui::Ui;
#[derive(Debug, Default)]
pub struct WatchState;
impl WatchState {
    pub fn is_busy(&self) -> bool {
        false
    }
}
pub fn show(_ui: &mut Ui, _st: &mut WatchState, _view: &View<'_>, _out: &mut Vec<Intent>) {}
