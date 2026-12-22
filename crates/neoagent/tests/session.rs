//! Whole requests, with a scripted model in the place of a real one.

#![expect(clippy::expect_used, reason = "a test that cannot go on should say why; clippy only knows this inside #[test] functions")]

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use neoagent::cards::{Card, Kind};
use neoagent::cost;
use neoagent::model::{Failure, Item, Part, Reply, Scripted};
use neoagent::session::{Event, Request, Session, Wish};
use neodag::project::{self, LOOK};
use neodag::{Command, Graph, Value};
use serde_json::{Value as Json, json};

fn graph(commands: &[Command]) -> Arc<Graph> {
    let mut g = neodag::stock::graph().expect("stock");
    Command::LookNew { name: None }.apply(&mut g).expect("new");
    for c in commands {
        c.apply(&mut g).expect("command");
    }
    Arc::new(g)
}

fn dark_edges() -> Command {
    Command::BlockAdd { source: "m.vignette".into(), parent: LOOK.into(), index: None, pos: None }
}

fn request(wish: Wish, graph: &Arc<Graph>) -> Request {
    Request {
        wish,
        graph: Arc::clone(graph),
        photo: Arc::new(neofx::sample::scene(480, 320)),
        show_photo: true,
        reference: None,
        news: Vec::new(),
        taste: Vec::new(),
        price: cost::price_of("claude-opus-5-6").expect("price"),
        left: None,
    }
}

struct Run {
    card: Result<Card, Failure>,
    events: Vec<Event>,
    model: Scripted,
}

fn run(session: &mut Session, r: &Request, replies: Vec<Reply>) -> Run {
    let mut model = Scripted::new(replies);
    let mut events = Vec::new();
    let card = session.ask(&mut model, r, &AtomicBool::new(false), &mut |e| events.push(e)).map(|o| o.card);
    Run { card, events, model }
}

fn told(items: &[Item]) -> Vec<(bool, String)> {
    let text =
        |parts: &[Part]| parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None }).collect::<String>();
    items
        .iter()
        .map(|i| match i {
            Item::Say(p) => (false, text(p)),
            Item::Result { parts, failed, .. } => (*failed, text(parts)),
        })
        .collect()
}

fn pictures(items: &[Item]) -> usize {
    let count = |parts: &[Part]| parts.iter().filter(|p| matches!(p, Part::Picture(_))).count();
    items
        .iter()
        .map(|i| {
            let (Item::Say(p) | Item::Result { parts: p, .. }) = i;
            count(p)
        })
        .sum()
}

fn vignette() -> Json {
    json!([{"do": "add", "use": "m.vignette", "as": "edges", "why": "Pulls the eye to the lake"}])
}

#[test]
fn three_directions_are_tried_drafted_and_shown() {
    let g = graph(&[]);
    let looks: Vec<String> = g.nodes().filter(|n| n.id.starts_with("l.")).map(|n| n.id.clone()).take(3).collect();
    let options: Vec<Json> =
        ["a", "b", "c"].iter().map(|d| json!({"draft": d, "title": format!("Way {d}"), "why": "It suits the lake"})).collect();
    let replies = vec![
        Scripted::calls(&[("try_out", json!({"items": [looks[0], looks[1], "m.vignette", "m.nothing"]}))]),
        Scripted::calls(&[
            ("draft", json!({"name": "a", "from": looks[0]})),
            ("draft", json!({"name": "b", "from": looks[1], "changes": vignette()})),
            ("draft", json!({"name": "c", "from": "photo", "changes": [{"do": "add", "use": looks[2]}]})),
        ]),
        Scripted::calls(&[
            ("remember", json!({"note": "Likes lakes"})),
            ("show", json!({"kind": "directions", "title": "Three moods", "options": options, "next": ["Bolder", "Calmer."]})),
        ]),
    ];
    let mut s = Session::default();
    let out = run(&mut s, &request(Wish::Directions(String::new()), &g), replies);
    let Ok(Card::Options(o)) = out.card else { panic!("{:?}", out.card) };
    assert_eq!(o.kind, Kind::Directions);
    assert_eq!(o.choices.len(), 3);
    assert_eq!(o.next, ["Bolder", "Calmer"]);
    for c in &o.choices {
        assert!(c.fresh);
        assert!(!c.look.nodes().is_empty());
        c.look.0.validate().expect("valid");
    }
    assert_eq!(o.choices[1].reasons.values().next().map(String::as_str), Some("Pulls the eye to the lake"));
    // The photo, what its subject was taken to be, the sheet, and one picture per draft.
    assert_eq!(pictures(&out.model.sent), 6);
    assert!(out.events.iter().any(|e| matches!(e, Event::Tried(t) if t.len() == 3)));
    assert_eq!(out.events.iter().filter(|e| matches!(e, Event::Drafted(..))).count(), 3);
    assert!(out.events.iter().any(|e| matches!(e, Event::Learned(n) if n == "Likes lakes")));
    let all = told(&out.model.sent);
    assert!(all.iter().any(|(_, t)| t.contains("the library has no \"m.nothing\"")), "{all:?}");
}

#[test]
fn a_wish_becomes_a_change_with_dials() {
    let g = graph(&[dark_edges()]);
    let edges = project::places(&g, LOOK)[0][0];
    let change = json!({"title": "Late summer", "why": "Low sun over the lake", "changes": [
            {"do": "add", "use": "m.brighten", "as": "sun"},
            {"do": "set", "block": format!("#{edges}"), "opacity": 0.4, "why": "Lets the sky open up"}],
        "panel": {"title": "Late summer", "dials": [
            {"name": "Sun", "low": "Gray", "high": "Golden", "start": 0.6, "moves": [{"block": "sun", "setting": "amount", "from": 0, "to": 1}]},
            {"name": "Haze", "start": 0.3, "moves": [{"block": format!("#{edges}"), "setting": "opacity", "from": 0, "to": 1}]}]}});
    let mut s = Session::default();
    let wish = Wish::Change { text: "make it feel like late summer".into(), block: None };
    let out = run(&mut s, &request(wish, &g), vec![Scripted::calls(&[("apply", change)])]);
    let Ok(Card::Change(c)) = out.card else { panic!("{:?}", out.card) };
    assert!(!c.fresh);
    assert_eq!(c.panel.as_ref().map(|p| p.dials.len()), Some(2));
    assert!(c.moved.iter().any(|d| d.what == neodag::diff::What::Added));
    assert_eq!(c.reasons.get(&edges).map(String::as_str), Some("Lets the sky open up"));
    let strength = project::value_at(&c.after.0, &[edges], None).and_then(|v| v.as_f64()).expect("strength");
    assert!((strength - 0.3).abs() < 1e-6, "the dial says where it stands: {strength}");
    // The look had a block, so its picture was sent along with the photo and its subject.
    assert_eq!(pictures(&out.model.sent), 3);
    assert!(told(&out.model.sent)[0].1.contains("late summer"));
}

#[test]
fn a_change_that_does_nothing_goes_back_to_the_model() {
    let g = graph(&[dark_edges()]);
    let edges = format!("#{}", project::places(&g, LOOK)[0][0]);
    let set = |o: f64| json!({"title": "Softer", "why": "x", "changes": [{"do": "set", "block": edges, "opacity": o}]});
    let replies = vec![
        Scripted::calls(&[("apply", set(1.0))]),
        Scripted::calls(&[("apply", json!({"title": "Softer", "why": "x", "changes": [{"do": "set", "block": "#999", "opacity": 0.2}]}))]),
        Scripted::calls(&[("apply", set(0.3))]),
    ];
    let mut s = Session::default();
    let wish = Wish::Change { text: "softer".into(), block: Some(project::places(&g, LOOK)[0].clone()) };
    let out = run(&mut s, &request(wish, &g), replies);
    assert!(matches!(out.card, Ok(Card::Change(_))), "{:?}", out.card);
    let failed: Vec<String> = told(&out.model.sent).into_iter().filter(|(f, _)| *f).map(|(_, t)| t).collect();
    assert_eq!(failed.len(), 2);
    assert!(failed[0].contains("changes nothing") && failed[1].contains("no block"), "{failed:?}");
    assert!(told(&out.model.sent)[0].1.contains("Dark Vignette alone: \"softer\""));
}

#[test]
fn a_draft_is_looked_at_before_the_person_sees_it_and_dials_leave_it_as_it_was() {
    let g = graph(&[]);
    let changes = json!([
        {"do": "add", "use": "m.vignette", "as": "edges", "opacity": 0.8, "why": "Pulls the eye to the lake"},
        {"do": "add", "use": "m.brighten", "as": "idle", "opacity": 0, "why": "Lifts the sky"}]);
    let apply = |to: f64| {
        json!({"title": "Dark edges", "why": "x", "draft": "a", "panel": {"title": "Edges", "dials": [
            {"name": "Edges", "start": 0.1, "moves": [{"block": "edges", "setting": "opacity", "from": to - 1.0, "to": to}]}]}})
    };
    let replies = vec![
        Scripted::calls(&[("draft", json!({"name": "a", "from": "photo", "changes": changes})), ("apply", apply(1.0))]),
        Scripted::calls(&[("apply", {
            let mut weak = apply(1.0);
            weak["panel"]["dials"][0]["moves"][0]["from"] = json!(0.995);
            weak
        })]),
        Scripted::calls(&[("apply", apply(1.0))]),
    ];
    let mut s = Session::default();
    let out = run(&mut s, &request(Wish::Change { text: "darker edges".into(), block: None }, &g), replies);
    let Ok(Card::Change(c)) = out.card else { panic!("{:?}", out.card) };
    let all = told(&out.model.sent);
    let failed: Vec<&String> = all.iter().filter(|(f, _)| *f).map(|(_, t)| t).collect();
    assert_eq!(failed.len(), 2, "{failed:?}");
    assert!(failed[0].contains("before you could see \"a\"") && failed[1].contains("was not applied"), "{failed:?}");
    // It hears what every block does, and that one of them does nothing.
    let draft = &all.iter().find(|(_, t)| t.starts_with("Draft \"a\"")).expect("the draft").1;
    assert!(draft.contains("darker): opacity 0.8") && draft.contains("Brighten changes nothing"), "{draft}");
    assert_eq!(c.reasons.len(), 1, "no reason is given for a block that does nothing: {:?}", c.reasons);
    // The dial stands where the draft was, whatever place was named for it.
    let dial = &c.panel.as_ref().expect("a panel").dials[0];
    assert!((dial.start - 0.8).abs() < 1e-6, "{}", dial.start);
}

#[test]
fn a_question_needs_two_pictures_that_differ() {
    let g = graph(&[]);
    let show = |a: &str, b: &str| {
        json!({"kind": "question", "title": "Which kind of dark?", "options": [
        {"draft": a, "title": "Night", "why": "x"}, {"draft": b, "title": "Moody", "why": "y"}]})
    };
    let replies = vec![
        Scripted::calls(&[
            ("draft", json!({"name": "one", "from": "photo", "changes": vignette()})),
            ("draft", json!({"name": "two", "from": "one"})),
            ("show", show("one", "two")),
        ]),
        Scripted::calls(&[
            (
                "draft",
                json!({"name": "two", "from": "one", "changes": [{"do": "add", "use": "m.brighten", "values": [{"setting": "amount", "value": 1}]}]}),
            ),
            // Asked for before the new picture could be seen, so not done.
            ("show", show("one", "two")),
        ]),
        Scripted::calls(&[("show", show("one", "two"))]),
    ];
    let mut s = Session::default();
    let out = run(&mut s, &request(Wish::Change { text: "darker".into(), block: None }, &g), replies);
    let Ok(Card::Options(o)) = out.card else { panic!("{:?}", out.card) };
    assert_eq!((o.kind, o.choices.len()), (Kind::Question, 2));
    assert!(told(&out.model.sent).iter().any(|(f, t)| *f && t.contains("nearly the same")));
    assert!(told(&out.model.sent).iter().any(|(f, t)| *f && t.contains("before you could see \"two\"")));
}

#[test]
fn the_conversation_goes_on_and_hears_what_the_person_did() {
    let g = graph(&[dark_edges()]);
    let mut s = Session::default();
    let mut model = Scripted::new([
        Scripted::calls(&[("answer", json!({"text": "The edges are dark.", "blocks": ["Dark Vignette"], "next": []}))]),
        Scripted::calls(&[("answer", json!({"text": "Yes."}))]),
    ]);
    let stop = AtomicBool::new(false);
    let mut r = request(Wish::Change { text: "why is it dark?".into(), block: None }, &g);
    let first = s.ask(&mut model, &r, &stop, &mut |_| {}).expect("first");
    let Card::Answer(a) = first.card else { panic!("no answer") };
    assert_eq!(a.blocks.len(), 1);
    let sent = model.sent.len();
    let mut now = (*g).clone();
    Command::BlockValue { path: a.blocks[0].clone(), setting: None, value: Some(Value::Num(0.5)) }.apply(&mut now).expect("set");
    r.graph = Arc::new(now);
    r.news = vec!["turned Dark Vignette down to 50%".into()];
    s.ask(&mut model, &r, &stop, &mut |_| {}).expect("second");
    assert_eq!(model.restarts, 1, "one conversation");
    let after = &model.sent[sent..];
    assert!(matches!(&after[0], Item::Result { tool, .. } if tool == "answer"), "the result of the last call comes first");
    let said = &told(after)[1].1;
    assert!(said.contains("turned Dark Vignette down") && said.contains("opacity 0.5"), "{said}");
    assert!(!said.contains("The photo is"), "the photo is only described once");
    // Another photo is another conversation.
    r.photo = Arc::new(neofx::sample::chart(300, 300));
    let _ = s.ask(&mut model, &r, &stop, &mut |_| {});
    assert_eq!(model.restarts, 2);
}

#[test]
fn nothing_made_from_the_photo_is_sent_when_the_person_says_no() {
    let g = graph(&[dark_edges()]);
    let mut r = request(Wish::Change { text: "bolder".into(), block: None }, &g);
    r.show_photo = false;
    r.reference = Some(Arc::new(neofx::sample::chart(200, 200)));
    let replies = vec![
        Scripted::calls(&[
            ("try_out", json!({"items": ["m.brighten"], "on": "look"})),
            ("draft", json!({"name": "a", "from": "look", "changes": vignette()})),
        ]),
        Scripted::calls(&[("apply", json!({"title": "Bolder", "why": "x", "draft": "a"}))]),
    ];
    let mut s = Session::default();
    let out = run(&mut s, &r, replies);
    assert!(matches!(out.card, Ok(Card::Change(_))), "{:?}", out.card);
    assert_eq!(pictures(&out.model.sent), 0);
    assert!(told(&out.model.sent)[0].1.contains("does not want the photo sent"));
}

#[test]
fn it_hears_where_the_subject_is_once_that_is_known_and_can_leave_it_alone() {
    let mut s = Session::default();
    let answer = || Scripted::calls(&[("answer", json!({"text": "Yes.", "next": []}))]);
    let change = json!([{"do": "add", "use": "m.vignette", "where": {"by": "background"}}]);
    let apply = Scripted::calls(&[("apply", json!({"title": "Dark behind", "why": "", "changes": change}))]);
    let mut model = Scripted::new([answer(), apply, answer()]);
    let mut r = request(Wish::Change { text: "a darker background".into(), block: None }, &graph(&[]));
    let found = Arc::clone(&r.photo);
    r.photo = Arc::new((*found).clone().with_subject(None));
    let mut ask = |r: &Request| {
        let from = model.sent.len();
        let card = s.ask(&mut model, r, &AtomicBool::new(false), &mut |_| {}).expect("a card").card;
        let sent = &model.sent[from..];
        (card, told(sent).into_iter().map(|t| t.1).collect::<String>(), pictures(sent), model.restarts)
    };
    let (_, heard, ..) = ask(&r);
    assert!(heard.contains("does not know the outline"), "{heard}");

    // Found in the meantime: the same conversation goes on, with that and a picture of it as news.
    r.photo = found;
    let (card, heard, pictures, restarts) = ask(&r);
    assert!(heard.contains("guessed the outline") && pictures == 1 && restarts == 1, "{heard}");
    let Card::Change(c) = card else { panic!("{card:?}") };
    let mask = c.after.0.node(LOOK).expect("look").inputs()[0].mask;
    assert_eq!(mask, Some(neodag::Mask::background()));

    // Once told, it is not told again.
    assert!(!ask(&r).1.contains("the outline"));
}

#[test]
fn a_limit_a_stop_and_a_failure_end_it() {
    let g = graph(&[]);
    let mut s = Session::default();
    let mut r = request(Wish::Directions(String::new()), &g);
    r.left = Some(0.0);
    assert!(matches!(run(&mut s, &r, vec![]).card, Err(Failure::Limit)));
    // 1,000 tokens in and 500 out cost 1.4 cents, so there is money for one call but not for two.
    r.left = Some(0.016);
    let many = || vec![Scripted::calls(&[("look_closer", json!({"what": ["m.vignette"]}))]); 3];
    let out = run(&mut s, &r, many());
    assert!(matches!(out.card, Err(Failure::Limit)), "{:?}", out.card);
    assert_eq!(out.events.iter().filter(|e| matches!(e, Event::Spent(_))).count(), 1);
    r.left = None;
    let stopped = s.ask(&mut Scripted::new(many()), &r, &AtomicBool::new(true), &mut |_| {});
    assert!(matches!(stopped, Err(Failure::Stopped)));
    assert!(matches!(run(&mut s, &r, vec![]).card, Err(Failure::NoAnswer)));
}

#[test]
fn drafts_are_not_lost_when_the_model_never_finishes() {
    let g = graph(&[]);
    let mut replies = vec![Scripted::calls(&[
        ("draft", json!({"name": "golden_dusk", "from": "photo", "changes": vignette()})),
        ("draft", json!({"name": "b", "from": "photo", "changes": [{"do": "add", "use": "m.brighten"}]})),
    ])];
    replies.extend(vec![Scripted::calls(&[("look_closer", json!({"what": ["m.vignette"]}))]); 20]);
    let mut s = Session::default();
    let out = run(&mut s, &request(Wish::Directions(String::new()), &g), replies);
    let Ok(Card::Options(o)) = out.card else { panic!("{:?}", out.card) };
    assert_eq!(o.choices[0].title, "Golden dusk");
    assert!(told(&out.model.sent).iter().any(|(_, t)| t.contains("Time is running out")));
}
