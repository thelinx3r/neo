//! What a person gets to see: choices as pictures, changes with their reasons, short answers.
//!
//! NeoAgent does not chat. Whatever the model comes up with ends as one of these cards.

use std::sync::Arc;

use neodag::diff::{self, Difference};
use neodag::{EdgeId, Graph, Node, NodeId, project};
use neofx::Image;

use crate::change::Reasons;
use crate::panel::Panel;

/// One result, ready to show.
#[derive(Clone, Debug)]
pub enum Card {
    /// Pictures to choose from.
    Options(Options),
    /// A change to the look.
    Change(Box<Change>),
    /// A few words.
    Answer(Answer),
}

/// Why there are pictures to choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Different ways the photo could go.
    Directions,
    /// Variations of one thing.
    Alternatives,
    /// Two readings of an unclear wish.
    Question,
}

/// Two or three looks to choose from, each a picture of the person's own photo.
#[derive(Clone, Debug)]
pub struct Options {
    pub kind: Kind,
    pub title: String,
    /// The look they were made from.
    pub base: Version,
    /// The photo in that look.
    pub was: Arc<Image>,
    pub choices: Vec<Choice>,
    pub next: Vec<String>,
}

/// One of the looks to choose from.
#[derive(Clone, Debug)]
pub struct Choice {
    pub title: String,
    /// Why it suits this photo.
    pub why: String,
    /// Its character in single words.
    pub words: Vec<String>,
    pub look: Version,
    /// The photo in this look.
    pub image: Arc<Image>,
    /// Made from scratch or from a preset, not from the look that was there.
    pub fresh: bool,
    pub panel: Option<Panel>,
    pub reasons: Reasons,
}

/// A change to the look, made or about to be made.
#[derive(Clone, Debug)]
pub struct Change {
    pub title: String,
    pub why: String,
    pub before: Version,
    pub after: Version,
    /// The photo before the change.
    pub was: Arc<Image>,
    /// The photo after the change.
    pub image: Arc<Image>,
    pub fresh: bool,
    /// What is different, in the order people see the blocks.
    pub moved: Vec<Difference>,
    /// Why, block by block.
    pub reasons: Reasons,
    pub panel: Option<Panel>,
    pub next: Vec<String>,
}

/// A few words, with the blocks they are about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub blocks: Vec<Vec<EdgeId>>,
    pub next: Vec<String>,
}

/// A version of the look, with the library around it so it can be rendered.
#[derive(Clone, Debug)]
pub struct Version(pub Arc<Graph>);

impl Version {
    /// The look's own nodes: what a document keeps.
    pub fn nodes(&self) -> Vec<Node> {
        project::nodes(&self.0).cloned().collect()
    }

    /// Whether both are the same look.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || project::nodes(&self.0).eq(project::nodes(&other.0))
    }

    /// The preset it was opened from.
    pub fn origin(&self) -> Option<NodeId> {
        project::origin(&self.0).map(|n| n.id.clone())
    }
}

impl Change {
    /// The change that turns `before`, which looks like `was`, into this choice.
    pub fn choosing(choice: &Choice, before: Version, was: Arc<Image>, next: Vec<String>) -> Self {
        Self {
            title: choice.title.clone(),
            why: choice.why.clone(),
            moved: diff::differences(&before.0, &choice.look.0),
            before,
            after: choice.look.clone(),
            was,
            image: Arc::clone(&choice.image),
            fresh: choice.fresh,
            reasons: choice.reasons.clone(),
            panel: choice.panel.clone(),
            next,
        }
    }
}

impl Card {
    /// What the person could ask for next.
    pub fn next(&self) -> &[String] {
        match self {
            Card::Options(o) => &o.next,
            Card::Change(c) => &c.next,
            Card::Answer(a) => &a.next,
        }
    }

    /// The card in a few words, for the model's memory of earlier requests.
    pub fn gist(&self) -> String {
        match self {
            Card::Options(o) => {
                format!("you showed {}", o.choices.iter().map(|c| format!("\"{}\"", c.title)).collect::<Vec<_>>().join(", "))
            }
            Card::Change(c) => format!("you changed the look: {} ({})", c.title, c.why),
            Card::Answer(a) => format!("you answered: {}", a.text),
        }
    }
}
