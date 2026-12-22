//! What the model can ask for, and the shapes it asks in.
//!
//! The schemas use only what every provider supports (types, descriptions, lists of choices,
//! required keys). The inputs are checked again when they arrive, by [`crate::change`],
//! [`crate::panel`] and [`crate::session`].

use serde_json::{Value as Json, json};

use crate::change::{self, Action};
use crate::model::Tool;

pub const LOOK_CLOSER: &str = "look_closer";
pub const TRY_OUT: &str = "try_out";
pub const DRAFT: &str = "draft";
pub const SHOW: &str = "show";
pub const APPLY: &str = "apply";
pub const ANSWER: &str = "answer";
pub const REMEMBER: &str = "remember";

fn text(about: &str) -> Json {
    json!({"type": "string", "description": about})
}

fn list(of: Json, about: &str) -> Json {
    json!({"type": "array", "items": of, "description": about})
}

fn object(required: &[&str], properties: Json) -> Json {
    json!({"type": "object", "properties": properties, "required": required})
}

fn changes() -> Json {
    let actions: Vec<&str> = Action::ALL.iter().map(|(n, _)| *n).collect();
    let step = object(
        &["do"],
        json!({
            "do": {"type": "string", "enum": actions, "description": "add a library item as a block; set settings of a block; remove it; move it; swap it for another library item, keeping its place; group blocks that stand side by side; reset a block to how its preset has it"},
            "use": text("add, swap: the id of the library item, such as m.vignette"),
            "block": text("set, remove, move, swap, reset: the block, by its handle (#14) or a name given with \"as\"; \"look\" for the look itself and its controls"),
            "blocks": list(json!({"type": "string"}), "group: the blocks to group"),
            "as": text("a short name for the block, to use in later steps and in dials"),
            "before": text("add, move: put it right before this block, or \"first\""),
            "after": text("add, move: put it right after this block, or \"last\" (where new blocks go by themselves)"),
            "inside": text("add, move: put it at the end of this group"),
            "values": list(object(&["setting", "value"], json!({"setting": text("the setting's key"), "value": text("a number, on/off, an option or a color such as #ff8800, as text")})), "the settings to change; the others stay"),
            "opacity": {"type": "number", "description": "how much of the block shows, 0 to 1"},
            "blend": {"type": "string", "enum": change::blend_names(), "description": "how it is laid over what comes before it"},
            "where": object(&["by"], json!({
                "by": {"type": "string", "enum": change::area_names(), "description": "subject: only what the photo is of; background: only what is behind it; or from..to of brightness (0 black, 1 white), colorfulness (0 gray, 1 vivid) or distance (0 the center of the frame, 1 its corners), measured on the picture as it reaches this block"},
                "from": {"type": "number", "description": "0 to 1; not for subject and background"},
                "to": {"type": "number", "description": "0 to 1; not for subject and background"},
                "soft": {"type": "number", "description": "how soft the border is, 0 to 0.5"},
                "invert": {"type": "boolean", "description": "everywhere but there"}
            })),
            "on": {"type": "boolean", "description": "switch the block on or off"},
            "mode": {"type": "string", "enum": ["sequence", "parallel"], "description": "groups: each block works on the result of the one before it, or all on the same picture and are laid over each other"},
            "name": text("group, set: what people see the block called"),
            "why": text("what this does for this photo, in at most 10 plain words; people see it beside the block")
        }),
    );
    list(step, "steps, carried out in order, all or none")
}

fn panel() -> Json {
    let mut p = object(
        &["title", "dials"],
        json!({
            "title": text("what the dials are about, 1 to 3 words, such as Late summer"),
            "dials": list(object(&["name", "start", "moves"], json!({
                "name": text("what a person would call it, 1 to 3 words, such as Sun warmth"),
                "low": text("its lowest end in 1 or 2 words"),
                "high": text("its highest end in 1 or 2 words"),
                "start": {"type": "number", "description": "where it stands now, 0 to 1: the settings it moves take the values they have there"},
                "moves": list(object(&["block", "setting", "from", "to"], json!({
                    "block": text("a block's handle or \"as\" name, or \"look\" for a control the look already has, which the dial then takes the place of"),
                    "setting": text("one of its number settings, or opacity"),
                    "from": {"type": "number", "description": "the setting's value when the dial is at 0"},
                    "to": {"type": "number", "description": "the setting's value when the dial is at 1"}
                })), "every setting this dial moves together")
            })), "2 to 4 dials, the most telling first"),
            "pad": object(&["across", "up"], json!({"across": text("a dial's name"), "up": text("another dial's name")})),
            "stops": list(object(&["name", "values"], json!({
                "name": text("a place on the way, such as Golden hour"),
                "values": list(object(&["dial", "value"], json!({"dial": text("a dial's name"), "value": {"type": "number", "description": "0 to 1"}})), "where the dials stand there")
            })), "optional: 2 to 4 named positions of all the dials")
        }),
    );
    p["description"] = json!("dials made for this wish, each moving several settings at once in a way the person thinks about it");
    p
}

fn next() -> Json {
    list(
        json!({"type": "string"}),
        "2 to 4 things the person may want next, as they would say them, at most 4 words each, such as Softer shadows",
    )
}

/// Every tool, in a fixed order.
pub fn all() -> Vec<Tool> {
    vec![
        Tool {
            name: LOOK_CLOSER,
            about: "Shows all settings of blocks or library items, with their ranges and what they mean, and what a block is made of. Ask about everything you need in one call.",
            input: object(
                &["what"],
                json!({"what": list(json!({"type": "string"}), "block handles (#14) or library ids (m.vignette)"), "draft": text("the draft the handles are from; leave it out for the look as it is")}),
            ),
        },
        Tool {
            name: TRY_OUT,
            about: "Puts up to 16 library items on the photo, each on its own, and returns one numbered sheet of small pictures with readings. The quickest way to see what suits this photo. Use it before you choose what to build from.",
            input: object(
                &["items"],
                json!({"items": list(json!({"type": "string"}), "library ids, the more different the better"), "on": text("what to put them on: photo (the default), look (the look as it is), or the name of a draft")}),
            ),
        },
        Tool {
            name: DRAFT,
            about: "Makes or changes a draft nobody sees yet, and returns how it looks: the picture, readings, and an outline with the handle of every block and how much each changes the picture. Call it several times in one turn to make several drafts at once.",
            input: object(
                &["name", "from"],
                json!({
                    "name": text("a short name for the draft; an existing one is replaced"),
                    "from": text("what to start from: photo (no blocks yet), look (the look as it is), a library id of a whole look, or the name of a draft"),
                    "changes": changes(),
                    "panel": panel()
                }),
            ),
        },
        Tool {
            name: SHOW,
            about: "Shows 2 or 3 drafts, which you have looked at, to the person as live pictures of their photo to choose from. This ends your turn; what they choose becomes their look.",
            input: object(
                &["kind", "options"],
                json!({
                    "kind": {"type": "string", "enum": ["directions", "alternatives", "question"], "description": "directions: different ways the photo could go; alternatives: variations of one thing they asked about; question: two readings of an unclear wish"},
                    "title": text("a line above the pictures, at most 8 words; for a question, the question itself"),
                    "options": list(object(&["draft", "title", "why"], json!({
                        "draft": text("the draft's name"),
                        "title": text("an evocative name of 1 to 4 words"),
                        "why": text("why it suits this photo, one sentence of at most 14 words that names something in it"),
                        "words": list(json!({"type": "string"}), "2 or 3 single words for its character, such as dusty, calm")
                    })), "2 or 3 options"),
                    "next": next()
                }),
            ),
        },
        Tool {
            name: APPLY,
            about: "Changes the person's look, as one step they can take back or turn up and down. Give a draft, or changes to the look as it is, or both. This ends your turn.",
            input: object(
                &["title", "why"],
                json!({
                    "title": text("what changed, at most 5 words, such as Warmer evening light"),
                    "why": text("one sentence of at most 16 words: what it does for this photo"),
                    "draft": text("the draft to use, when you made one and have looked at it"),
                    "changes": changes(),
                    "panel": panel(),
                    "next": next()
                }),
            ),
        },
        Tool {
            name: ANSWER,
            about: "Says something without changing the look: explains, or says what looks cannot do and what comes closest. This ends your turn.",
            input: object(
                &["text"],
                json!({
                    "text": text("at most 2 short sentences"),
                    "blocks": list(json!({"type": "string"}), "handles of the blocks it is about, which light up on the picture"),
                    "next": next()
                }),
            ),
        },
        Tool {
            name: REMEMBER,
            about: "Keeps a lasting preference of this person for the next photos, when their words or choices show one. Not for what this photo needs.",
            input: object(&["note"], json!({"note": text("one short sentence, such as Likes grain and faded blacks, dislikes neon")})),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every schema stays within what all providers accept.
    fn check(s: &Json, at: &str) {
        let o = s.as_object().unwrap_or_else(|| panic!("{at} is no object"));
        for k in o.keys() {
            assert!(["type", "description", "enum", "items", "properties", "required"].contains(&k.as_str()), "{at}: {k}");
        }
        let kind = o["type"].as_str().unwrap_or_default();
        assert!(["string", "number", "boolean", "array", "object"].contains(&kind), "{at}: {kind}");
        if kind == "array" {
            check(&o["items"], &format!("{at}[]"));
        }
        if kind == "object" {
            let props = o["properties"].as_object().expect("properties");
            for r in o["required"].as_array().expect("required") {
                assert!(props.contains_key(r.as_str().unwrap_or_default()), "{at} requires {r}");
            }
            for (k, v) in props {
                check(v, &format!("{at}.{k}"));
            }
        }
    }

    #[test]
    fn schemas_are_plain() {
        for t in all() {
            check(&t.input, t.name);
            assert!(t.about.len() > 40);
        }
        assert_eq!(serde_json::to_string(&all()[2].input).unwrap(), serde_json::to_string(&all()[2].input).unwrap());
    }
}
