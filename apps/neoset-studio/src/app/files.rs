//! Files: pictures, projects, presets and exports, and what is saved by itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use neodag::project::{LOOK, OUT};
use neodag::{Command, Graph, NodeId, Origin};
use neofx::Image;

use super::{FileQuestion, PLUGIN_TEMPLATE, Studio, Tone};
use crate::doc::{Document, own_nodes};
use crate::i18n::{tr, trf};
use crate::jobs::Task;
use crate::panels::{self, stock};
use crate::prefs::{self, Home};
use crate::samples::Sample;

/// What the studio saves by itself, and when it last did.
#[derive(Debug)]
pub(super) struct Saver {
    library: u64,
    session: u64,
    /// Since when there is something to save.
    waiting: Option<Instant>,
    failed: bool,
}

/// How long after a change it is saved, so a slider drag is one write.
const SETTLE: Duration = Duration::from_millis(1500);

impl Saver {
    pub(super) fn new(doc: &Document) -> Self {
        Self { library: doc.library_rev(), session: doc.rev(), waiting: None, failed: false }
    }

    /// Something in the session changed that the document does not count (a star, a name).
    pub(super) fn touch_session(&mut self) {
        self.session = 0;
    }
}

/// Adds the person's own presets, and their changes to built-in ones, to `library`.
pub(super) fn load_own(library: &mut Graph, home: &Home) -> Result<(), String> {
    let Some(path) = home.library().filter(|p| p.exists()) else { return Ok(()) };
    let mut read = || -> Result<(), String> {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let file = neodag::io::parse(&text).map_err(|e| e.to_string())?;
        neodag::io::merge(library, file).map_err(|e| e.to_string())?;
        Ok(())
    };
    read().map_err(|e| {
        // Never write over presets that could not be read.
        let aside = path.with_extension("unreadable.json");
        let kept = std::fs::rename(&path, &aside).is_ok();
        let text = trf("Your own presets could not be read: {error}.", &[("error", &e)]);
        if kept { format!("{text} {}", trf("The file is kept as {file}.", &[("file", &aside.display().to_string())])) } else { text }
    })
}

pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Reads a picture at full precision (16-bit files keep their precision).
pub fn read_picture(p: &Path) -> Result<Image, String> {
    let name = file_name(p);
    if !p.exists() {
        return Err(trf("There is no file {name} there any more", &[("name", &name)]));
    }
    neofx::files::read(p).map_err(|e| {
        let why = e.strip_prefix(&format!("{}: ", p.display())).unwrap_or(&e);
        trf("{name} could not be read as a picture ({error})", &[("name", &name), ("error", why)])
    })
}

/// Writes a picture: 16-bit PNG, or JPEG.
pub fn write_picture(img: &Image, p: &Path) -> Result<(), String> {
    neofx::files::write(img, p).map_err(|e| trf("Could not save {name}: {error}", &[("name", &file_name(p)), ("error", &e)]))
}

/// A file name from a preset's name.
fn stem(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "look".to_owned() } else { s }
}

pub(super) const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

impl Studio {
    // ----------------------------------------------------------------------------------------
    // Opening

    pub(super) fn pick_file(&mut self) {
        let all: Vec<&str> = PICTURES.into_iter().chain(["neoset", "json"]).collect();
        let window = rfd::FileDialog::new()
            .add_filter(tr("Everything NeoSet opens"), &all)
            .add_filter(tr("NeoSet projects"), &["neoset"])
            .add_filter(tr("Pictures"), &PICTURES)
            .add_filter(tr("Presets"), &["json"]);
        self.ask_file(FileQuestion::Open, window, |s, _, p| s.open_file(&p));
    }

    pub(super) fn pick_picture(&mut self) {
        let window = rfd::FileDialog::new().add_filter(tr("Pictures"), &PICTURES);
        self.ask_file(FileQuestion::Open, window, |s, _, p| s.open_picture(&p));
    }

    /// Opens whatever `p` is: a picture, a project, or a file of presets.
    pub(super) fn open_file(&mut self, p: &Path) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            e if PICTURES.contains(&e) => self.open_picture(p),
            "neoset" => self.open_project(p),
            "json" => self.import(p),
            _ => self.notify(
                Tone::Problem,
                trf(
                    "NeoSet opens pictures (PNG, JPEG, WebP), projects (.neoset) and presets (.neodag.json), not {name}",
                    &[("name", &file_name(p))],
                ),
            ),
        }
        self.dialogs.welcome = false;
    }

    /// Puts a picture that comes with the studio on the table.
    pub(super) fn open_sample(&mut self, s: Sample) {
        let photo = s.load();
        let photo = if let Some(m) = s.subject() { photo.with_subject(Some(Arc::new(m))) } else { photo };
        self.set_picture(photo, tr(s.label()).to_owned(), Some(s.as_file()));
    }

    pub(super) fn open_picture(&mut self, p: &Path) {
        match read_picture(p) {
            Ok(img) => self.set_picture(img, file_name(p), Some(p.to_path_buf())),
            Err(e) => self.notify(Tone::Problem, e),
        }
    }

    pub(super) fn set_picture(&mut self, img: Image, name: String, file: Option<PathBuf>) {
        self.render.set_picture(&img);
        self.panels.agent.set_photo(&img, file.as_deref().is_some_and(|f| Sample::from_file(f).is_some()));
        self.forget_subject(img.subject.clone());
        self.picture = Arc::new(img);
        self.picture_file = file;
        self.panels.picture.name = name;
        self.panels.picture.fit();
        self.panels.picture.settle();
        self.impact.clear();
        self.saver.touch_session();
    }

    pub(super) fn open_project(&mut self, p: &Path) {
        if self.read_project(p) {
            self.doc.path = Some(p.to_path_buf());
            self.notify(Tone::Done, trf("Opened {name}", &[("name", &file_name(p))]));
        }
    }

    fn read_project(&mut self, p: &Path) -> bool {
        let opened = std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| self.doc.open_project(&t));
        match opened {
            Ok(picture) => {
                let painted = std::mem::take(&mut self.doc.painted);
                self.fresh_look();
                match picture {
                    Some(pic) if Sample::from_file(&pic).is_some() => {
                        if let Some(s) = Sample::from_file(&pic) {
                            self.open_sample(s);
                        }
                    }
                    Some(pic) if pic.exists() => self.open_picture(&pic),
                    Some(pic) => self.notify(
                        Tone::Info,
                        trf(
                            "The project's picture, {name}, is not where it was. Open it, or any other picture.",
                            &[("name", &file_name(&pic))],
                        ),
                    ),
                    None => {}
                }
                self.restore_painted(painted);
                true
            }
            Err(e) => {
                self.notify(Tone::Problem, trf("Could not open {name}: {error}", &[("name", &file_name(p)), ("error", &e)]));
                false
            }
        }
    }

    /// Carries on with the look that was open when the studio last closed.
    pub(super) fn resume(&mut self) {
        if let Some(p) = self.home.session().filter(|p| p.exists()) {
            self.read_project(&p);
        }
    }

    pub(super) fn save_project(&mut self, elsewhere: bool) {
        if let Some(p) = self.doc.path.clone().filter(|_| !elsewhere) {
            return self.write_project(p);
        }
        let window = rfd::FileDialog::new()
            .add_filter(tr("NeoSet projects"), &["neoset"])
            .set_file_name(format!("{}.neoset", stem(self.doc.look_name())));
        self.ask_save(window, &["neoset"], |s, _, p| s.write_project(p));
    }

    fn write_project(&mut self, p: PathBuf) {
        match prefs::write(&p, &self.doc.to_project(self.picture_file.as_deref())) {
            Ok(()) => {
                self.notify(Tone::Done, trf("Saved {name} with its whole timeline", &[("name", &file_name(&p))]));
                self.doc.path = Some(p);
            }
            Err(e) => self.notify(Tone::Problem, trf("Could not save {name}: {error}", &[("name", &file_name(&p)), ("error", &e)])),
        }
    }

    // ----------------------------------------------------------------------------------------
    // The library

    pub(super) fn update_preset(&mut self) {
        let Some(p) = self.doc.preset().cloned() else {
            self.notify(Tone::Info, tr("Built-in presets stay as they are: save the look as a preset of your own"));
            return;
        };
        let cmd = Command::LookSave {
            name: p.name.clone(),
            id: Some(p.id.clone()),
            path: Vec::new(),
            family: p.family.clone(),
            tags: p.tags.clone(),
            description: p.description.clone(),
        };
        if self.run(&cmd, None).is_some() {
            self.notify(Tone::Done, trf("Updated your preset {name}", &[("name", &p.name)]));
        }
    }

    pub(super) fn import_presets(&mut self) {
        let window = rfd::FileDialog::new().add_filter(tr("Presets"), &["json"]);
        self.ask_file(FileQuestion::Open, window, |s, _, p| s.import(&p));
    }

    /// Adds the presets of a file to the library.
    fn import(&mut self, p: &Path) {
        let read = || -> Result<(Graph, Vec<NodeId>), String> {
            let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            let mut file = neodag::io::parse(&text).map_err(|e| e.to_string())?;
            // Built-in items the file merely carries along do not undo the person's own changes.
            file.nodes.retain(|n| !crate::doc::same_node(stock().node(&n.id), n) && !neodag::project::is_project(&n.id));
            let mut g = (**self.doc.library()).clone();
            let ids = neodag::io::merge(&mut g, file).map_err(|e| e.to_string())?;
            Ok((g, ids))
        };
        match read() {
            Ok((_, ids)) if ids.is_empty() => {
                self.notify(Tone::Info, trf("Everything in {name} is in your library already", &[("name", &file_name(p))]));
            }
            Ok((g, ids)) => {
                let top: Vec<&NodeId> =
                    ids.iter().filter(|id| g.node(id).is_some_and(|n| n.part_of.is_none()) && g.parents(id).is_empty()).collect();
                let (count, only) = (top.len().max(1), top.first().map(|s| (*s).clone()));
                self.doc.replace_library(&g, &trf("Added presets from {name}", &[("name", &file_name(p))]));
                self.after_change();
                self.note(
                    Tone::Done,
                    trf("Added {n} from {name} to your library", &[("n", &count.to_string()), ("name", &file_name(p))]),
                    true,
                );
                // A file with one look in it was opened to see that look.
                if let Some(id) = only.filter(|_| count == 1) {
                    self.open_preset(&id);
                }
            }
            Err(e) => self.notify(Tone::Problem, trf("Could not read {name}: {error}", &[("name", &file_name(p)), ("error", &e)])),
        }
    }

    pub(super) fn export_presets(&mut self) {
        let own = own_nodes(self.doc.library(), stock());
        if own.is_empty() {
            self.notify(Tone::Info, tr("You have no presets of your own yet: save a look as a preset first"));
            return;
        }
        let text = neodag::io::to_json(self.doc.library(), Some(&own));
        let window = rfd::FileDialog::new().add_filter(tr("Presets"), &["json"]).set_file_name("my-presets.neodag.json");
        self.ask_save(window, &["neodag.json", "json"], move |s, _, p| match prefs::write(&p, &text) {
            Ok(()) => s.notify(Tone::Done, trf("Saved your presets in {name}", &[("name", &file_name(&p))])),
            Err(e) => s.notify(Tone::Problem, e),
        });
    }

    /// Puts changed built-in items back; the person's own presets stay.
    pub(super) fn reset_library(&mut self) {
        let lib = self.doc.library();
        let changed: Vec<Command> = own_nodes(lib, stock())
            .iter()
            .filter_map(|id| stock().node(id).filter(|_| lib.node(id).is_some_and(|n| n.origin == Origin::Stock)))
            .map(|n| Command::NodeRestore { node: Box::new(n.clone()) })
            .collect();
        if changed.is_empty() {
            self.notify(Tone::Info, tr("Every built-in preset is as it came"));
            return;
        }
        let label = trf("Put {n} built-in items back", &[("n", &changed.len().to_string())]);
        if self.run_group(&label, &changed, None) {
            self.note(Tone::Done, label, true);
        }
    }

    // ----------------------------------------------------------------------------------------
    // Saved by itself

    /// Saves the person's presets, the look being worked on and their settings a moment after
    /// each change.
    pub(super) fn autosave(&mut self, ctx: &egui::Context, now: bool) {
        self.keep_layout_if_changed();
        let library = self.saver.library != self.doc.library_rev();
        let session = self.saver.session != self.doc.rev();
        if !(library || session || self.prefs_changed) {
            self.saver.waiting = None;
            return;
        }
        let since = self.saver.waiting.get_or_insert_with(Instant::now).elapsed();
        if !now && (since < SETTLE || ctx.input(|i| i.pointer.any_down())) {
            ctx.request_repaint_after(SETTLE);
            return;
        }
        self.saver.waiting = None;
        self.autosave_now();
    }

    pub(super) fn autosave_now(&mut self) {
        let mut problem = None;
        if self.saver.library != self.doc.library_rev() {
            self.saver.library = self.doc.library_rev();
            if let Some(p) = self.home.library() {
                let own = own_nodes(self.doc.library(), stock());
                problem = prefs::write(&p, &neodag::io::to_json(self.doc.library(), Some(&own))).err();
            }
        }
        if self.saver.session != self.doc.rev() {
            self.saver.session = self.doc.rev();
            if let Some(p) = self.home.session() {
                // An empty look is nothing to carry on with: the last real one stays.
                if !self.doc.is_blank() || self.doc.history.len() > 1 {
                    problem = prefs::write(&p, &self.doc.to_project(self.picture_file.as_deref())).err().or(problem);
                }
            }
        }
        if std::mem::take(&mut self.prefs_changed) {
            problem = self.prefs.save(&self.home).err().or(problem);
        }
        // Said once: every change would run into the same full disk.
        if let Some(e) = problem
            && !std::mem::replace(&mut self.saver.failed, true)
        {
            self.notify(Tone::Problem, trf("Your work could not be saved by itself: {error}", &[("error", &e)]));
        }
    }

    fn keep_layout_if_changed(&mut self) {
        let same = match self.prefs.layouts.get(&self.workspace) {
            Some(l) => serde_json::to_string(l).ok() == serde_json::to_string(&self.layout).ok(),
            None => !crate::workspace::is_rearranged(self.workspace, &self.layout),
        };
        if !same {
            self.keep_layout();
            self.prefs_changed = true;
        }
    }

    // ----------------------------------------------------------------------------------------
    // Exports

    /// Whether there is a look to export; says so when there is none.
    fn has_look(&mut self) -> bool {
        let some = self.doc.look().node(LOOK).is_some_and(|n| !n.inputs().is_empty());
        if !some {
            self.notify(Tone::Info, tr("Open a preset or build a look first"));
        }
        some
    }

    pub(super) fn export_picture(&mut self) {
        let base = match self.picture_file.as_deref() {
            Some(p) if Sample::from_file(p).is_none() => p.file_stem().map(|s| s.to_string_lossy().into_owned()),
            _ => None,
        };
        let base = base.unwrap_or_else(|| stem(&self.panels.picture.name));
        let name = if self.doc.is_blank() { base } else { format!("{base}-{}", stem(self.doc.look_name())) };
        let window = rfd::FileDialog::new()
            .add_filter("PNG (16-bit)", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .set_file_name(format!("{name}.png"));
        self.ask_save(window, &["png", "jpg", "jpeg"], Self::render_to);
    }

    /// Renders the look at full size into the file at `path`.
    fn render_to(&mut self, ctx: &egui::Context, path: PathBuf) {
        let (graph, picture) = (Arc::clone(self.doc.look()), Arc::clone(&self.picture));
        let label = trf("Rendering {name}", &[("name", &file_name(&path))]);
        let finish = self.finish_subject();
        self.tasks.push(Task::spawn(ctx, label, move || {
            let picture = finish.map_or_else(|| Arc::clone(&picture), |f| Arc::new(f.picture(&picture)));
            let mut r = neofx::Renderer::new(1 << 30);
            let out =
                r.render(&graph, OUT, &neodag::Params::default(), &picture, &neofx::Ctx::look(&picture)).map_err(|e| e.to_string())?;
            write_picture(&out, &path)?;
            Ok(trf("Saved {name}", &[("name", &file_name(&path))]))
        }));
    }

    /// The look as a preset in a library of its own: what sharing it and making plug-ins of it
    /// start from.
    fn as_preset(&self) -> Result<(Graph, NodeId), String> {
        let mut g = self.doc.graph().clone();
        let origin = self.doc.origin().cloned();
        let cmd = Command::LookSave {
            name: self.doc.look_name().to_owned(),
            id: None,
            path: Vec::new(),
            family: origin.as_ref().map(|o| o.family.clone()).unwrap_or_default(),
            tags: origin.as_ref().map(|o| o.tags.clone()).unwrap_or_default(),
            description: origin.map(|o| o.description).unwrap_or_default(),
        };
        let id = cmd.apply(&mut g).map_err(|e| e.to_string())?.node.ok_or_else(|| tr("The look could not be saved").to_owned())?;
        Ok((g, id))
    }

    pub(super) fn export_bundle(&mut self) {
        if !self.has_look() {
            return;
        }
        let name = format!("{}.neodag.json", stem(self.doc.look_name()));
        let text = self.as_preset().and_then(|(g, id)| {
            let file = neodag::io::bundle(&g, &id).map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
        });
        let text = match text {
            Ok(t) => t,
            Err(e) => return self.notify(Tone::Problem, e),
        };
        let window = rfd::FileDialog::new().add_filter(tr("Presets"), &["json"]).set_file_name(name);
        self.ask_save(window, &["neodag.json", "json"], move |s, _, path| match prefs::write(&path, &text) {
            Ok(()) => {
                let text = trf("Saved {name}. Anyone with NeoSet can open it to get this look.", &[("name", &file_name(&path))]);
                s.notify(Tone::Done, text);
            }
            Err(e) => s.notify(Tone::Problem, e),
        });
    }

    pub(super) fn export_plugin(&mut self) {
        if !self.has_look() {
            return;
        }
        let (graph, node) = match self.as_preset() {
            Ok(x) => x,
            Err(e) => return self.notify(Tone::Problem, e),
        };
        let Some(meta) = graph.node(&node).map(photocraft_neoset::PluginMeta::for_node) else { return };
        let window = rfd::FileDialog::new().add_filter(tr("PhotoCraft plug-in"), &["wasm"]).set_file_name(format!("{}.wasm", meta.id));
        self.ask_save(window, &["wasm"], move |s, ctx, path| {
            let label = trf("Making and testing {name}", &[("name", &meta.name)]);
            s.tasks.push(Task::spawn(ctx, label, move || {
                let name = meta.name.clone();
                let out = photocraft_neoset::export_checked(PLUGIN_TEMPLATE, &graph, &node, meta).map_err(|e| e.to_string())?;
                std::fs::write(&path, &out.module).map_err(|e| e.to_string())?;
                let mut text = trf(
                    "Saved {file}: install it in PhotoCraft (Filter › Plug-ins) to get “{name}”.",
                    &[("file", &file_name(&path)), ("name", &name)],
                );
                if let Some(c) = out.cost {
                    text += " ";
                    text += &trf("It uses {pct}% of PhotoCraft's speed budget.", &[("pct", &format!("{:.0}", c.budget_share() * 100.0))]);
                }
                for w in out.warnings {
                    text += "\n• ";
                    text += &w;
                }
                Ok(text)
            }));
        });
    }

    /// Every preset as a PhotoCraft filter, in a folder that PhotoCraft's Additional Plug-ins
    /// Folder preference installs in one go.
    pub(super) fn export_plugin_pack(&mut self) {
        let graph = Arc::clone(self.doc.library());
        let nodes = photocraft_neoset::pack::ready_made(&graph);
        if nodes.is_empty() {
            self.notify(Tone::Info, tr("There are no presets to make plug-ins of"));
            return;
        }
        let window = rfd::FileDialog::new().set_title(tr("Choose a folder for the plug-in pack"));
        self.ask_file(FileQuestion::Folder, window, move |s, ctx, dir| {
            let label = trf("Making {count} PhotoCraft plug-ins and testing each", &[("count", &nodes.len().to_string())]);
            s.tasks.push(Task::spawn(ctx, label, move || {
                let items = photocraft_neoset::pack::pack(PLUGIN_TEMPLATE, &graph, &nodes);
                let mut made = 0usize;
                for item in &items {
                    if let Ok(e) = &item.result {
                        let path = dir.join(&item.file);
                        std::fs::write(&path, &e.module).map_err(|err| format!("{}: {err}", path.display()))?;
                        made += 1;
                    }
                }
                let readme = dir.join("READ ME.txt");
                std::fs::write(&readme, photocraft_neoset::pack::read_me(&items)).map_err(|err| format!("{}: {err}", readme.display()))?;
                let mut text = trf(
                    "Saved {count} PhotoCraft plug-ins in {folder}. To install them all, choose this folder in PhotoCraft under Edit › \
                 Preferences › Plug-ins › Use Additional Plug-ins Folder.",
                    &[("count", &made.to_string()), ("folder", &file_name(&dir))],
                );
                if made < items.len() {
                    text += " ";
                    text += &trf(
                        "{count} presets stay in NeoSet: they need the whole picture at once or more than PhotoCraft allows a plug-in (the \
                     folder's READ ME says which and why).",
                        &[("count", &(items.len() - made).to_string())],
                    );
                }
                Ok(text)
            }));
        });
    }

    /// Files dropped on the window.
    pub(super) fn file_drops(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let t = crate::theme::tokens();
            let screen = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop")));
            p.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(140));
            p.rect_stroke(screen.shrink(8.0), 8.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
            let text = tr("Drop a picture to work on it, or a project or presets to open them");
            p.text(screen.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0), egui::Color32::WHITE);
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let path = f.path().to_path_buf();
            if path.is_absolute() {
                self.open_file(&path);
            } else {
                self.notify(Tone::Problem, tr("Only files from your computer can be dropped here"));
            }
        }
    }

    /// Whether `id` is one of the built-in items.
    pub(super) fn is_built_in(id: &str) -> bool {
        panels::stock().node(id).is_some()
    }
}
