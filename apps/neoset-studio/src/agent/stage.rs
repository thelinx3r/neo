//! NeoAgent on the picture: what it is trying while it works, the pictures to choose from, and
//! the chosen look building up block by block.

use std::rc::Rc;
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::cards::options_title;
use super::{Act, AgentState, Pic, Run, Want, art};
use neoagent::cards::Kind;

use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::Intent;
use crate::theme::{self, tokens};
use crate::widgets;

/// How long each block of a look takes to come on, and stays, in seconds.
const COMES: f32 = 0.45;
const STAYS: f32 = 0.75;
/// The longest a whole look takes to build up.
const LONGEST: f32 = 9.0;

/// Draws whatever NeoAgent has to show over the picture view. `area` is the whole view, `img`
/// where the picture is in it.
pub fn show(ui: &mut Ui, st: &mut AgentState, area: Rect, img: Rect, out: &mut Vec<Intent>) {
    if st.on_stage().is_some() {
        choose(ui, st, area, out);
    } else if st.build.is_some() {
        build(ui, st, area, img);
    } else if let Some((pic, name)) = &st.peek {
        let p = ui.painter_at(area);
        p.image(pic.tex(ui.ctx()).id(), img, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        widgets::caption(&p, img.intersect(area).left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, name);
    } else if st.run.as_ref().is_some_and(|r| !r.want.popup) {
        working(ui, st, area, out);
    }
}

/// Covers the view so nothing under it gets the pointer.
fn curtain(ui: &Ui, area: Rect, alpha: f32) {
    ui.interact(area, ui.scope_id().with("agent-curtain"), Sense::click_and_drag());
    ui.painter_at(area).rect_filled(area, 0.0, theme::fade(theme::shade(tokens().canvas, 0.55), alpha));
}

/// Places for `n` pictures with words, as large as they go: beside each other with the words
/// under them, or under each other with the words beside them.
fn arrange(area: Rect, n: usize, aspect: f32) -> Vec<(Rect, Rect)> {
    let n_f = n.max(1) as f32;
    let gap = 18.0;
    let words = 142.0;
    let cw = (area.width() - gap * (n_f - 1.0)) / n_f;
    let ch = (cw / aspect).min(area.height() - words).max(40.0);
    let cw_pic = (ch * aspect).min(cw);
    let rh = (area.height() - gap * (n_f - 1.0)) / n_f;
    let rw = (rh * aspect).min(area.width() - 270.0).max(60.0);
    let rh_pic = rw / aspect;
    let mut out = Vec::with_capacity(n);
    if cw_pic * ch >= rw * rh_pic * 0.92 {
        let top = area.top() + ((area.height() - ch - words) / 2.0).max(0.0);
        for i in 0..n {
            let x = area.left() + i as f32 * (cw + gap);
            let pic = Rect::from_min_size(pos2(x + (cw - cw_pic) / 2.0, top), vec2(cw_pic, ch));
            let text = Rect::from_min_size(pos2(pic.left(), pic.bottom() + 10.0), vec2(cw_pic.max(180.0).min(cw), words - 10.0));
            out.push((pic, text));
        }
    } else {
        let whole = rh_pic * n_f + gap * (n_f - 1.0);
        let top = area.top() + ((area.height() - whole) / 2.0).max(0.0);
        let text_w = (area.width() - rw - 22.0).min(420.0);
        let left = area.left() + (area.width() - rw - 22.0 - text_w) / 2.0;
        for i in 0..n {
            let pic = Rect::from_min_size(pos2(left, top + i as f32 * (rh_pic + gap)), vec2(rw, rh_pic));
            out.push((pic, Rect::from_min_size(pos2(pic.right() + 22.0, pic.top()), vec2(text_w, rh_pic))));
        }
    }
    out
}

/// The pictures to choose from.
fn choose(ui: &mut Ui, st: &mut AgentState, area: Rect, out: &mut Vec<Intent>) {
    let t = tokens();
    curtain(ui, area, 0.965);
    let Some((id, c)) = st.on_stage() else { return };
    let inner = area.shrink2(vec2(26.0, 16.0));
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), 30.0));
    art::star(ui, head.left_center() + vec2(9.0, 0.0), 9.0, false);
    widgets::text_at(
        ui,
        head.left_center() + vec2(27.0, 0.0),
        &options_title(c),
        theme::semibold(17.0),
        Color32::WHITE,
        head.width() - 70.0,
    );
    let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 30.0), inner.max);
    let room = Rect::from_min_max(pos2(inner.left(), head.bottom() + 12.0), pos2(inner.right(), foot.top() - 12.0));
    let aspect = c.pics.first().map_or(1.5, |p| p.aspect());
    let (n, question) = (c.pics.len(), c.card.kind == Kind::Question);
    let keys = [Key::Num1, Key::Num2, Key::Num3];
    let typing = ui.ctx().text_edit_focused();
    for (i, (pic, text)) in arrange(room, c.pics.len(), aspect).into_iter().enumerate() {
        let choice = &c.card.choices[i];
        let whole = pic.union(text);
        let resp = ui.interact(whole, ui.scope_id().with(("stage-choice", id, i)), Sense::click());
        let name = trf("Use {name}", &[("name", &choice.title)]);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let hot = resp.hovered() || resp.has_focus();
        let k = ui.ctx().animate_bool_with_time(resp.id, hot, 0.14);
        let p = ui.painter();
        let shown = pic.expand(3.0 * k);
        let split = resp.hover_pos().filter(|at| pic.contains(*at)).map_or(0.0, |at| (at.x - pic.left()) / pic.width());
        widgets::cover(p, c.pics[i].tex(ui.ctx()), shown, 8, Color32::WHITE);
        if split > 0.02 {
            // The photo as it was, up to the pointer.
            let left = shown.with_max_x(shown.left() + shown.width() * split);
            widgets::cover(&p.with_clip_rect(left.intersect(p.clip_rect())), c.was.tex(ui.ctx()), shown, 8, Color32::WHITE);
            p.line_segment([left.right_top(), left.right_bottom()], Stroke::new(1.5, theme::fade(Color32::WHITE, 0.9)));
        }
        if k > 0.0 {
            art::ring(p, shown.expand(1.5), 9.0, 2.5, 0.1, k);
        }
        // Its number: the key that chooses it.
        let badge = Rect::from_min_size(shown.min + vec2(9.0, 9.0), Vec2::splat(22.0));
        p.rect_filled(badge, 11.0, theme::fade(Color32::BLACK, 0.6));
        p.text(badge.center(), Align2::CENTER_CENTER, (i + 1).to_string(), theme::semibold(11.5), Color32::WHITE);
        words(ui, text, &choice.title, &choice.why, &choice.words, k);
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let key = !typing && ui.input(|x| x.key_pressed(keys[i.min(2)]) && x.modifiers.is_none());
        if resp.clicked() || key {
            out.push(Intent::Agent(Act::Take(id, i)));
        }
    }
    let more = st.entry_want(id).filter(|_| !question);
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut bar;
    if let Some(want) = more
        && widgets::pill(ui, tr("Three More")).on_hover_text(tr("Three quite different ones")).clicked()
    {
        out.push(Intent::Agent(Act::Ask(want)));
    }
    let mut close = false;
    if widgets::pill(ui, tr("None of These")).on_hover_text(tr("Your picture stays as it is. The card keeps them.")).clicked() {
        close = true;
    }
    ui.add_space(6.0);
    let keys = if n < 3 { tr("Press 1 or 2 to choose.") } else { tr("Press 1, 2 or 3 to choose.") };
    let tip = format!("{} {keys}", tr("Move across a picture to see your photo as it is now."));
    ui.add(egui::Label::new(RichText::new(tip).size(11.5).color(t.text_faint)).truncate());
    let x = Rect::from_center_size(head.right_center() - vec2(12.0, 0.0), Vec2::splat(26.0));
    let esc = !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    if icons::button_at(ui, ui.scope_id().with("stage-close"), Icon::Close, x, tr("Close"), Weight::Normal).clicked() || esc || close {
        st.stage = None;
    }
}

/// The words of a choice: its name, why it suits the photo, its character, and the button.
fn words(ui: &mut Ui, r: Rect, title: &str, why: &str, tags: &[String], hot: f32) {
    let t = tokens();
    let mut col = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
    let ui = &mut col;
    ui.set_clip_rect(r.expand2(vec2(2.0, 14.0)).intersect(ui.clip_rect()));
    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
    // Beside a picture, the words stand in its middle.
    if r.height() > 150.0 {
        ui.add_space(((r.height() - 150.0) / 2.0).min(60.0));
    }
    let title = RichText::new(title).font(theme::semibold(17.0)).color(Color32::WHITE);
    ui.add(egui::Label::new(title).truncate().selectable(false));
    if !why.is_empty() {
        ui.add(egui::Label::new(RichText::new(why).size(12.5).color(t.text_dim)).wrap().selectable(false));
    }
    if !tags.is_empty() {
        ui.horizontal(|ui| {
            for w in tags {
                widgets::badge(ui, w, theme::shade(art::hue(0.45), 1.45));
            }
        });
    }
    let (b, _) = ui.allocate_exact_size(vec2(86.0, 26.0), Sense::hover());
    art::fill(ui.painter(), b, 13.0, |x| theme::fade(art::hue(x), 0.55 + 0.45 * hot));
    ui.painter().text(b.center(), Align2::CENTER_CENTER, tr("Use This"), theme::semibold(12.0), Color32::WHITE);
}

/// What it is trying, while it works.
fn working(ui: &mut Ui, st: &mut AgentState, area: Rect, out: &mut Vec<Intent>) {
    let photo = st.photo.pic.clone();
    let Some(run) = &st.run else { return };
    if run.want.is_choice() && area.height() > 320.0 {
        curtain(ui, area, 0.965);
        let inner = area.shrink2(vec2(26.0, 16.0));
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), 30.0));
        art::star(ui, head.left_center() + vec2(9.0, 0.0), 9.0, true);
        let title = run.want.said();
        widgets::text_at(ui, head.left_center() + vec2(27.0, 0.0), &title, theme::semibold(17.0), Color32::WHITE, head.width() - 40.0);
        let strip = 118.0;
        let room = Rect::from_min_max(pos2(inner.left(), head.bottom() + 12.0), pos2(inner.right(), inner.bottom() - strip));
        let aspect = photo.as_ref().map_or(1.5, |p| p.aspect());
        slots(ui, run, photo.as_ref(), room, aspect);
        ticker(ui, run, Rect::from_min_max(pos2(inner.left(), inner.bottom() - strip + 14.0), inner.max), out);
    } else {
        // Taller once there are pictures to show.
        let more = ui.ctx().animate_bool_with_time(ui.scope_id().with("agent-strip"), !run.tried.is_empty(), 0.25);
        let h = (52.0 + 70.0 * more).min(area.height());
        let r = Rect::from_min_max(pos2(area.left(), area.bottom() - h), area.max);
        ui.interact(r, ui.scope_id().with("agent-curtain"), Sense::click_and_drag());
        ui.painter_at(area).rect_filled(r, 0.0, theme::fade(theme::shade(tokens().canvas, 0.5), 0.93));
        ticker(ui, run, r.shrink2(vec2(18.0, 10.0)), out);
    }
}

/// Three places that fill with its drafts.
fn slots(ui: &Ui, run: &Run, photo: Option<&Rc<Pic>>, room: Rect, aspect: f32) {
    let t = tokens();
    let drafts = &run.drafts[run.drafts.len().saturating_sub(3)..];
    let p = ui.painter();
    for (i, (pic, text)) in arrange(room, 3, aspect).into_iter().enumerate() {
        match drafts.get(i) {
            Some((name, draft, since)) => {
                let k = widgets::ease(since.elapsed().as_secs_f32() / 0.7);
                if let Some(photo) = photo.filter(|_| k < 1.0) {
                    widgets::cover(p, photo.tex(ui.ctx()), pic, 8, Color32::from_white_alpha(60));
                }
                // It sweeps in from the left.
                let part = pic.with_max_x(pic.left() + pic.width() * k);
                widgets::cover(&p.with_clip_rect(part.intersect(p.clip_rect())), draft.tex(ui.ctx()), pic, 8, Color32::WHITE);
                if k < 1.0 {
                    p.line_segment([part.right_top(), part.right_bottom()], Stroke::new(2.0, Color32::WHITE));
                    ui.ctx().request_repaint();
                }
                let at = text.left_top() + vec2(0.0, if text.top() > pic.bottom() { 10.0 } else { pic.height() / 2.0 });
                widgets::text_at(ui, at, &sentence(name), theme::semibold(14.0), t.text, text.width());
            }
            None => {
                if let Some(photo) = photo {
                    widgets::cover(p, photo.tex(ui.ctx()), pic, 8, Color32::from_white_alpha(26));
                } else {
                    p.rect_filled(pic, 8.0, theme::fade(Color32::WHITE, 0.04));
                }
                art::shimmer(ui, p, pic, 8.0, i as f32 * 0.16);
                // Lines where the words will be.
                for (j, w) in [0.55, 0.9, 0.7].into_iter().enumerate() {
                    let top = if text.top() > pic.bottom() { 4.0 } else { pic.height() / 2.0 - 26.0 };
                    let bar = Rect::from_min_size(
                        text.left_top() + vec2(0.0, top + j as f32 * 18.0),
                        vec2(text.width() * w, if j == 0 { 11.0 } else { 7.0 }),
                    );
                    p.rect_filled(bar, 4.0, theme::fade(Color32::WHITE, 0.07));
                }
            }
        }
    }
}

/// What it is doing, in words and with the pictures it tried, newest first.
fn ticker(ui: &mut Ui, run: &Run, r: Rect, out: &mut Vec<Intent>) {
    let t = tokens();
    art::running(ui, Rect::from_min_size(r.min, vec2(r.width(), 2.5)));
    let line = Rect::from_min_size(pos2(r.left(), r.top() + 9.0), vec2(r.width(), 22.0));
    let stop = Rect::from_min_size(pos2(line.right() - 64.0, line.top()), vec2(64.0, 24.0));
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(stop).layout(egui::Layout::right_to_left(egui::Align::Center)));
    if widgets::pill(&mut bar, tr("Stop")).clicked() {
        out.push(Intent::Agent(Act::Stop));
    }
    let secs = run.since.elapsed().as_secs();
    let time = format!("{}:{:02}", secs / 60, secs % 60);
    let doing = if run.stopping { tr("Stopping").to_owned() } else { run.doing.clone() };
    let g = widgets::fit_text(ui, &doing, theme::semibold(13.0), t.text, line.width() - 150.0);
    let end = line.left() + g.size().x;
    ui.painter().galley(pos2(line.left(), line.center().y - g.size().y / 2.0), g, t.text);
    ui.painter().text(pos2(end + 10.0, line.center().y), Align2::LEFT_CENTER, time, FontId::monospace(11.0), t.text_faint);
    let tiles = Rect::from_min_max(pos2(r.left(), line.bottom() + 8.0), r.max);
    if tiles.height() < 30.0 {
        return;
    }
    let w = tiles.height() * 1.45;
    let p = ui.painter_at(tiles);
    for (i, (name, pic)) in run.tried.iter().rev().enumerate() {
        let x = tiles.left() + i as f32 * (w + 8.0);
        if x > tiles.right() {
            break;
        }
        let at = Rect::from_min_size(pos2(x, tiles.top()), vec2(w, tiles.height()));
        widgets::cover(&p, pic.tex(ui.ctx()), at, 5, Color32::from_white_alpha(if i < 8 { 255 } else { 140 }));
        let low = Rect::from_min_max(pos2(at.left(), at.bottom() - 26.0), at.max);
        widgets::scrim_round(&p, low, 0.8, 5);
        let g = widgets::fit_text(ui, tr(name), FontId::proportional(10.0), Color32::WHITE, w - 10.0);
        p.galley(pos2(at.left() + 5.0, at.bottom() - 4.0 - g.size().y), g, Color32::WHITE);
    }
}

/// The chosen look comes on, one block after the other, each with its reason.
fn build(ui: &mut Ui, st: &mut AgentState, area: Rect, img: Rect) {
    let Some(photo) = st.photo.pic.clone() else { return st.build = None };
    let Some(b) = &mut st.build else { return };
    let resp = ui.interact(area, ui.scope_id().with("agent-curtain"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Skip to the finished look")));
    let step = (COMES + STAYS).min(LONGEST / b.whole.max(1) as f32);
    // On to the next block, once it is there.
    let (i, k) = match b.at {
        None if b.frames.is_empty() => (0, 0.0),
        None => {
            b.at = Some((0, Instant::now()));
            (0, 0.0)
        }
        Some((i, since)) => {
            let gone = since.elapsed().as_secs_f32();
            let last = i + 1 >= b.frames.len();
            if gone > step && !last {
                b.at = Some((i + 1, Instant::now()));
                (i + 1, 0.0)
            } else {
                (i, gone)
            }
        }
    };
    let over = b.complete && i + 1 >= b.frames.len() && k > step + 0.5;
    if over || resp.clicked() {
        st.build = None;
        ui.ctx().request_repaint();
        return;
    }
    ui.ctx().request_repaint();
    let t = tokens();
    let p = ui.painter_at(area);
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let before = if i == 0 { &photo } else { &b.frames[i - 1].1 };
    p.image(before.tex(ui.ctx()).id(), img, uv, Color32::WHITE);
    let vis = img.intersect(area);
    if let Some((_, now)) = b.frames.get(i) {
        let k = widgets::ease(k / COMES.min(step * 0.6));
        let x = img.left() + img.width() * k;
        p.image(now.tex(ui.ctx()).id(), img.with_max_x(x), Rect::from_min_max(Pos2::ZERO, pos2(k, 1.0)), Color32::WHITE);
        if k < 1.0 {
            // A soft light runs ahead of the edge.
            let glow = Rect::from_min_max(pos2(x - 26.0, vis.top()), pos2(x, vis.bottom())).intersect(vis);
            art::fill(&p, glow, 0.0, |f| theme::fade(Color32::WHITE, 0.28 * f * f));
            p.line_segment([pos2(x, vis.top()), pos2(x, vis.bottom())], Stroke::new(2.0, Color32::WHITE));
        }
    }
    // What is coming on and why.
    let (name, why) = b.block(i).unwrap_or_else(|| (b.title.clone(), String::new()));
    let width = (vis.width() - 28.0).min(460.0);
    let head = widgets::fit_text(ui, &name, theme::semibold(16.0), Color32::WHITE, width - 90.0);
    let note = (!why.is_empty()).then(|| {
        let job = egui::text::LayoutJob::simple(why, FontId::proportional(12.5), theme::fade(Color32::WHITE, 0.82), width - 28.0);
        ui.painter().layout_job(job)
    });
    let h = 46.0 + note.as_ref().map_or(0.0, |g| g.size().y + 4.0);
    let card = Rect::from_min_size(pos2(vis.left() + 14.0, vis.bottom() - 14.0 - h), vec2(width, h));
    p.rect_filled(card, 10.0, theme::fade(Color32::BLACK, 0.72));
    art::ring(&p, card.shrink(0.5), 10.0, 1.0, 0.1, 0.8);
    let y = card.top() + 20.0;
    p.galley(pos2(card.left() + 14.0, y - head.size().y / 2.0), head, Color32::WHITE);
    let count = trf("{i} of {n}", &[("i", &(i + 1).min(b.whole).to_string()), ("n", &b.whole.to_string())]);
    p.text(pos2(card.right() - 14.0, y), Align2::RIGHT_CENTER, count, FontId::proportional(11.5), t.text_dim);
    if let Some(g) = note {
        p.galley(pos2(card.left() + 14.0, y + 13.0), g, Color32::WHITE);
    }
    // One dash for each block.
    let (x0, w) = (card.left() + 14.0, card.width() - 28.0);
    let dash = (w - 3.0 * (b.whole as f32 - 1.0)) / b.whole as f32;
    for j in 0..b.whole {
        let r = Rect::from_min_size(pos2(x0 + j as f32 * (dash + 3.0), card.bottom() - 9.0), vec2(dash, 3.0));
        let on = j <= i && !b.frames.is_empty();
        let c = if on { theme::shade(art::hue(j as f32 / b.whole as f32), 1.2) } else { theme::fade(Color32::WHITE, 0.2) };
        p.rect_filled(r, 1.5, c);
    }
    widgets::caption(&p, vis.right_top() + vec2(-10.0, 10.0), Align2::RIGHT_TOP, tr("Click to skip"));
}

fn sentence(s: &str) -> String {
    let s = s.replace(['_', '-'], " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

impl AgentState {
    /// What to ask for to get more like card `id`.
    pub fn entry_want(&self, id: u64) -> Option<Want> {
        let e = self.entries.iter().find(|e| e.id == id).map(|e| &e.want);
        // While the cards are drawn they are out of the list, with their wishes kept here.
        e.or_else(|| self.drawn.as_ref().filter(|(d, _)| *d == id).map(|(_, w)| w))
            .map(|w| if w.is_choice() { w.clone() } else { Want { popup: w.popup, ..Want::alternatives(&w.said(), w.block().cloned()) } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_as_large_as_they_go_and_stay_inside() {
        let area = |w: f32, h: f32| Rect::from_min_size(pos2(10.0, 20.0), vec2(w, h));
        for (r, aspect) in [(area(900.0, 740.0), 1.6), (area(1500.0, 700.0), 1.6), (area(900.0, 740.0), 0.7), (area(500.0, 400.0), 1.0)] {
            for n in [2, 3] {
                let all = arrange(r, n, aspect);
                assert_eq!(all.len(), n);
                for (pic, text) in &all {
                    assert!((pic.width() / pic.height() - aspect).abs() < 0.02, "{pic:?}");
                    assert!(r.expand(1.0).contains_rect(*pic) && text.width() > 60.0, "{r:?} {pic:?} {text:?}");
                    assert!(!pic.intersects(text.shrink(1.0)), "{pic:?} {text:?}");
                }
                assert!(!all[0].0.intersects(all[1].0));
            }
        }
        // In a view that is not very wide, large pictures stand under each other.
        let tall = arrange(area(900.0, 740.0), 3, 1.6);
        assert!(tall[1].0.top() > tall[0].0.bottom());
        let wide = arrange(area(1700.0, 700.0), 3, 1.6);
        assert!(wide[1].0.left() > wide[0].0.right());
    }
}
