//! The frame around the subject on the picture, when a block of the look places it: drag the
//! subject to move it, a corner to size it, the knob to turn it. It snaps to the middle of the
//! picture and to straight.

use eframe::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use neodag::project::{self, LOOK};
use neodag::{Command, EdgeId, NodeKind, Params, Value};
use neofx::matte::Extent;
use neofx::ops::place::{Placement, subject_box};
use neofx::{Ctx, look_scale};

use super::{Intent, Path, View};
use crate::i18n::tr;
use crate::theme::{self, tokens};
use crate::widgets;

/// The outline is measured on a matte this large; the frame needs no more.
const MEASURED: f32 = 480.0;
/// How near, in points, the middle of the picture catches the subject.
const NEAR: f32 = 7.0;
/// How far above the frame the knob that turns it stands.
const STEM: f32 = 26.0;

/// The subject's box, and the size of the matte it was measured on.
#[derive(Clone, Copy, Debug)]
struct Measured {
    ext: Extent,
    size: [usize; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Body,
    Corner,
    Knob,
}

#[derive(Debug)]
struct Drag {
    path: Path,
    grip: Grip,
    /// Where the pointer took hold, and how things were then.
    at: Pos2,
    values: Params,
    centre: Pos2,
    pivot: Pos2,
}

/// The state of the frame.
#[derive(Debug, Default)]
pub struct Placing {
    /// The box of the subject with this identity.
    seen: Option<(u64, Option<Measured>)>,
    drag: Option<Drag>,
    /// Whether the person has moved something: from then on it needs no explaining.
    knows: bool,
}

impl Placing {
    /// The subject's box, measured once for each outline.
    fn measured(&mut self, view: &View<'_>) -> Option<Measured> {
        let m = view.photo.subject.as_ref()?;
        if self.seen.as_ref().is_none_or(|(fp, _)| *fp != m.fp) {
            let k = (MEASURED / m.width.max(m.height).max(1) as f32).min(1.0);
            let size = [m.width, m.height].map(|v| ((v as f32 * k).round() as usize).max(1));
            let ext = subject_box(&m.resized(size[0], size[1]));
            self.seen = Some((m.fp, ext.map(|ext| Measured { ext, size })));
        }
        self.seen.as_ref().and_then(|(_, m)| *m)
    }
}

/// Every block of the look that places the subject and is on, in order.
fn placers(view: &View<'_>) -> Vec<Path> {
    let g = view.graph();
    let on = |path: &[EdgeId]| (1..=path.len()).all(|n| view.place(&path[..n]).is_some_and(|p| p.edge.enabled));
    project::places(g, LOOK)
        .into_iter()
        .filter(|p| view.node_at(p).is_some_and(|n| matches!(&n.kind, NodeKind::Genesis { op } if op == "place_subject")) && on(p))
        .collect()
}

/// The settings of the block at `path` as they are.
fn values(view: &View<'_>, path: &[EdgeId]) -> Params {
    let settings = view.node_at(path).map_or(&[][..], |n| n.settings());
    Params(settings.iter().filter_map(|s| Some((s.key.clone(), project::value_at(view.graph(), path, Some(&s.key))?))).collect())
}

/// Whether the settings shown belong to this block: it is selected, or what wraps it is.
fn selected(view: &View<'_>, path: &[EdgeId]) -> bool {
    let sel = &view.sel.path;
    view.sel.item.is_none()
        && !sel.is_empty()
        && path.starts_with(sel)
        && (sel == path || view.node_at(sel).is_some_and(|n| view.is_single(n)))
}

fn turned(v: Vec2, degrees: f32) -> Vec2 {
    let (sn, cs) = degrees.to_radians().sin_cos();
    vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs)
}

/// The frame on the picture, which is shown at `img`, for the part of it in view.
pub fn show(ui: &Ui, st: &mut Placing, view: &View<'_>, p: &egui::Painter, img: Rect, vis: Rect, out: &mut Vec<Intent>) {
    let paths = placers(view);
    let Some(path) = paths.iter().find(|p| selected(view, p)).or(paths.last()).cloned() else { return };
    let Some(m) = st.measured(view) else { return };
    let [w, h] = m.size;
    let ctx = Ctx { scale: look_scale(w, h), origin: [0, 0], canvas: [w as f64, h as f64], seed: 0 };
    // What an earlier block moved, this one moves from there.
    let mut ext = m.ext;
    let mut now = Placement::new(&ext, w, h, &values(view, &paths[0]), &ctx);
    for q in &paths {
        now = Placement::new(&ext, w, h, &values(view, q), &ctx);
        if *q == path {
            break;
        }
        let ([x, y], [a, b]) = (now.centre, now.half);
        ext = Extent { x0: x - a, y0: y - b, x1: x + a, y1: y + b, ..ext };
    }
    let k = img.width() / w as f32;
    let on_screen = |v: [f32; 2]| img.min + vec2(v[0], v[1]) * k;
    let (centre, pivot, half) = (on_screen(now.centre), on_screen(now.pivot), Vec2::from(now.half) * k);
    // A subject larger than the picture has its corners out of reach: the frame ends where the
    // picture does.
    let frame = Rect::from_center_size(centre, half * 2.0);
    let seen = frame.intersect(vis.shrink(7.0));
    let frame = if now.turn.abs() < 0.05 && seen.is_positive() { seen } else { frame };
    let corner = |x: f32, y: f32| centre + turned(frame.center() + frame.size() * vec2(x, y) * 0.5 - centre, now.turn);
    let corners = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    // Where the picture leaves no room above the frame, the knob hangs into it.
    let above = corner(0.0, -1.0) + turned(vec2(0.0, -STEM), now.turn);
    let knob = if vis.shrink(8.0).contains(above) { above } else { corner(0.0, -1.0) + turned(vec2(0.0, STEM), now.turn) };

    let chosen = selected(view, &path);
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let id = ui.scope_id().with("placing");
    let around = Rect::from_points(&corners);
    let grips = [(Grip::Body, around.intersect(vis), 9), (Grip::Knob, Rect::from_center_size(knob, Vec2::splat(22.0)), 8)]
        .into_iter()
        .chain(corners.iter().enumerate().map(|(i, c)| (Grip::Corner, Rect::from_center_size(*c, Vec2::splat(20.0)), i)));
    let (mut held, mut near) = (None, false);
    for (grip, rect, n) in grips {
        if !rect.is_positive() {
            continue;
        }
        let r = ui.interact(rect.intersect(vis), id.with(n), Sense::DRAG);
        near |= r.contains_pointer() || r.dragged();
        if r.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin()).or(pointer)
        {
            st.drag = Some(Drag { path: path.clone(), grip, at, values: values(view, &path), centre, pivot });
            st.knows = true;
            if !chosen {
                out.push(Intent::Select(path.clone()));
            }
        }
        if r.contains_pointer() || r.dragged() {
            held = Some(match grip {
                Grip::Body if r.dragged() => CursorIcon::Grabbing,
                Grip::Body => CursorIcon::Grab,
                Grip::Knob => CursorIcon::Alias,
                Grip::Corner if (n % 2 == 0) == (now.turn.rem_euclid(180.0) < 45.0 || now.turn.rem_euclid(180.0) >= 135.0) => {
                    CursorIcon::ResizeNwSe
                }
                Grip::Corner => CursorIcon::ResizeNeSw,
            });
        }
    }
    if let Some(c) = held {
        ui.ctx().set_cursor_icon(c);
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        st.drag = None;
    }
    let mut guides = [false; 2];
    if let (Some(d), Some(at)) = (&st.drag, pointer) {
        guides = drag(ui, d, at, img, out);
    }

    // Quiet until the pointer comes near or the block is selected.
    if !chosen && !near && st.drag.is_none() {
        return;
    }
    let t = tokens();
    let (dark, ink) = (Color32::from_black_alpha(120), if chosen { t.accent } else { Color32::WHITE });
    if guides[0] {
        p.line_segment([pos2(img.center().x, vis.top()), pos2(img.center().x, vis.bottom())], Stroke::new(1.0, t.accent));
    }
    if guides[1] {
        p.line_segment([pos2(vis.left(), img.center().y), pos2(vis.right(), img.center().y)], Stroke::new(1.0, t.accent));
    }
    for (width, color) in [(3.0, dark), (1.5, theme::fade(ink, 0.95))] {
        for i in 0..4 {
            p.line_segment([corners[i], corners[(i + 1) % 4]], Stroke::new(width, color));
        }
        p.line_segment([corner(0.0, -1.0), knob], Stroke::new(width, color));
    }
    for c in corners {
        p.circle(c, 5.0, Color32::WHITE, Stroke::new(1.5, if chosen { t.accent } else { dark }));
    }
    p.circle(knob, 6.0, if chosen { t.accent } else { Color32::WHITE }, Stroke::new(1.5, Color32::WHITE));
    if !st.knows && near {
        let text = tr("Drag the subject to move it, a corner to size it, the knob to turn it");
        widgets::caption(p, vis.center_bottom() - vec2(0.0, 14.0), Align2::CENTER_BOTTOM, text);
    }
}

/// Follows the pointer; says which middle lines the subject is caught on.
fn drag(ui: &Ui, d: &Drag, at: Pos2, img: Rect, out: &mut Vec<Intent>) -> [bool; 2] {
    let (free, steps) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
    let mut guides = [false; 2];
    let new: Vec<(&str, f64)> = match d.grip {
        Grip::Body => {
            let mut to = d.centre + (at - d.at);
            for (i, guide) in guides.iter_mut().enumerate() {
                *guide = !free && (to[i] - img.center()[i]).abs() < NEAR && at != d.at;
                if *guide {
                    to[i] = img.center()[i];
                }
            }
            let by = (to - d.centre) / (img.size() * 0.5);
            vec![("x", d.values.num("x") + f64::from(by.x)), ("y", d.values.num("y") + f64::from(by.y))]
        }
        Grip::Corner => {
            let by = (at - d.pivot).length() / (d.at - d.pivot).length().max(4.0);
            vec![("size", d.values.num("size") * f64::from(by))]
        }
        Grip::Knob => {
            let by = (at - d.centre).angle() - (d.at - d.centre).angle();
            let mut to = (d.values.f("turn") + by.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
            if steps {
                to = (to / 15.0).round() * 15.0;
            } else if !free && to.abs() < 2.0 {
                to = 0.0;
            }
            vec![("turn", f64::from(to))]
        }
    };
    // Nothing to do while the pointer rests.
    if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
        let block = |(key, v): (&str, f64)| Command::BlockValue {
            path: d.path.clone(),
            setting: Some(key.to_owned()),
            value: Some(Value::Num(match key {
                "size" => v.clamp(0.25, 4.0),
                "turn" => v.clamp(-180.0, 180.0),
                _ => v.clamp(-1.0, 1.0),
            })),
        };
        out.push(Intent::Group {
            label: match d.grip {
                Grip::Body => tr("Move the subject"),
                Grip::Corner => tr("Size the subject"),
                Grip::Knob => tr("Turn the subject"),
            }
            .to_owned(),
            cmds: new.into_iter().map(block).collect(),
            merge: Some(format!("place:{:?}:{:?}", d.path, d.grip)),
        });
    }
    guides
}
