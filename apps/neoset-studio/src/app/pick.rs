//! Asking for a file or a folder with the system's own window, while the studio keeps running
//! behind it: a window that stopped drawing meanwhile would soon be called "not responding".

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use rfd::FileDialog;

use super::{Studio, Tone};
use crate::i18n::tr;

/// What is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileQuestion {
    Open,
    Save,
    Folder,
}

/// Puts the question to the person and waits for the answer: none when they close the window.
pub(super) type Asker = Arc<dyn Fn(FileQuestion, FileDialog) -> Option<PathBuf> + Send + Sync>;

/// The system's own window.
pub(super) fn system(what: FileQuestion, window: FileDialog) -> Option<PathBuf> {
    match what {
        FileQuestion::Open => window.pick_file(),
        FileQuestion::Save => window.save_file(),
        FileQuestion::Folder => window.pick_folder(),
    }
}

/// No person closes a window this fast: it never opened.
const NEVER_OPENED: Duration = Duration::from_millis(250);

/// `p`, ending in one of `endings`. The person has agreed to replace the file they named, not
/// another one: a name that is made longer here never meets a file that is there.
fn with_ending(p: PathBuf, endings: &[&str]) -> PathBuf {
    let (Some(name), Some(first)) = (p.file_name().map(|n| n.to_string_lossy().into_owned()), endings.first()) else { return p };
    let lower = name.to_lowercase();
    if endings.iter().any(|e| lower.ends_with(&format!(".{e}"))) {
        return p;
    }
    let named = p.with_file_name(format!("{name}.{first}"));
    if !named.exists() {
        return named;
    }
    (2..1000).map(|i| p.with_file_name(format!("{name}-{i}.{first}"))).find(|q| !q.exists()).unwrap_or(p)
}

type Then = Box<dyn FnOnce(&mut Studio, &egui::Context, PathBuf)>;

/// A question that has no answer yet.
pub(super) struct Picking {
    what: FileQuestion,
    /// The window, until it is opened.
    window: Option<FileDialog>,
    /// The file, and how long it took to choose it.
    answer: Option<Receiver<(Option<PathBuf>, Duration)>>,
    then: Then,
}

impl Studio {
    /// Asks for a file or a folder, and goes on with `then` once there is one. One question at a
    /// time.
    pub(super) fn ask_file(
        &mut self,
        what: FileQuestion,
        window: FileDialog,
        then: impl FnOnce(&mut Studio, &egui::Context, PathBuf) + 'static,
    ) {
        if self.picking.is_some() {
            self.notify(Tone::Info, tr("A window for choosing a file is open already"));
            return;
        }
        self.picking = Some(Picking { what, window: Some(window), answer: None, then: Box::new(then) });
    }

    /// Asks where to save. A name without one of `endings` gets the first of them, so that the
    /// file can be opened again.
    pub(super) fn ask_save(
        &mut self,
        window: FileDialog,
        endings: &'static [&'static str],
        then: impl FnOnce(&mut Studio, &egui::Context, PathBuf) + 'static,
    ) {
        self.ask_file(FileQuestion::Save, window, move |s, ctx, p| then(s, ctx, with_ending(p, endings)));
    }

    /// Opens the window that was asked for, and takes its answer when there is one.
    pub(super) fn poll_picking(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(p) = &mut self.picking else { return };
        if let Some(window) = p.window.take() {
            // It belongs to the studio's window, so that it cannot end up behind it.
            let window = window.set_parent(frame);
            let (tx, rx) = mpsc::channel();
            let (what, ask, ctx) = (p.what, Arc::clone(&self.asker), ctx.clone());
            let spawned = std::thread::Builder::new().name("file window".into()).spawn(move || {
                let start = Instant::now();
                let file = ask(what, window);
                let _ = tx.send((file, start.elapsed()));
                ctx.request_repaint();
            });
            if spawned.is_ok() {
                p.answer = Some(rx);
                return;
            }
        }
        let answer = match p.answer.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(a)) => a,
            // The thread could not start, or ended without a word.
            None | Some(Err(TryRecvError::Disconnected)) => (None, Duration::ZERO),
        };
        let Some(p) = self.picking.take() else { return };
        match answer {
            (Some(file), _) => (p.then)(self, ctx, file),
            (None, took) if took < NEVER_OPENED => self.notify(
                Tone::Problem,
                tr("The system's window for choosing files did not open. Installing xdg-desktop-portal, or zenity, brings it back."),
            ),
            (None, _) => {}
        }
    }

    /// For tests: answers instead of the system's window.
    pub fn answer_files_with(&mut self, ask: impl Fn(FileQuestion) -> Option<PathBuf> + Send + Sync + 'static) {
        self.asker = Arc::new(move |what, _| ask(what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_without_an_ending_gets_one_and_replaces_nothing() {
        let dir = std::env::temp_dir().join(format!("neoset-endings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let of = |name: &str| with_ending(dir.join(name), &["png", "jpg"]);
        assert_eq!(of("pic"), dir.join("pic.png"));
        assert_eq!(of("night.v2"), dir.join("night.v2.png"));
        assert_eq!(of("PIC.JPG"), dir.join("PIC.JPG"));
        std::fs::write(dir.join("pic.png"), "mine").expect("a file");
        assert_eq!(of("pic"), dir.join("pic-2.png"));
        assert_eq!(of("pic.png"), dir.join("pic.png"), "the person named it");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
