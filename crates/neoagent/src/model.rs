//! What NeoAgent needs of a language model, whoever provides it.
//!
//! A [`Model`] holds one conversation in its provider's own form and only ever adds to it: models
//! refuse or forget a history that was edited, and an unchanged beginning is what makes repeated
//! requests cheap.

use serde_json::Value as Json;

use crate::cost::Usage;
use crate::picture::Jpeg;

/// What a conversation starts with: who the model is, and what it can do.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    pub system: String,
    pub tools: Vec<Tool>,
}

/// Something the model can ask for.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// The JSON Schema of its input.
    pub input: Json,
}

/// A piece of what the model is told.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Picture(Jpeg),
}

/// What is sent next: words and pictures, or the results of what the model asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Say(Vec<Part>),
    Result { call: String, tool: String, parts: Vec<Part>, failed: bool },
}

/// One thing the model asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub tool: String,
    pub input: Json,
}

/// One answer of the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    pub usage: Usage,
    /// It stopped because it ran out of room, not because it was done.
    pub cut_short: bool,
}

/// What can be heard while the model works.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// A short title of what it is thinking about.
    Thought(String),
    /// It began to write a call of this tool.
    Writing(String),
    /// Nothing new; it is still at work.
    Still,
}

/// Who listens while a model works; returns whether it should go on.
pub type Ear<'a> = &'a mut dyn FnMut(Heard) -> bool;

/// A language model with a conversation.
pub trait Model: Send {
    /// Adds `items` to the conversation and returns the answer. Asks `hear` often whether to go on,
    /// and gives up with [`Failure::Stopped`] when not. After an error the conversation must be
    /// started again.
    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure>;

    /// Forgets the conversation.
    fn restart(&mut self, setup: &Setup);
}

/// Why a request came to nothing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("The service did not accept the key. Check it, or make a new one.")]
    BadKey,
    #[error("The key is fine, but it may not use this model. Choose another one.")]
    NotAllowed,
    #[error("The account behind the key has no credit left. Add some with the provider, then try again.")]
    NoCredit,
    #[error("Too many requests for this key right now. Wait a minute, then try again.")]
    TooMany,
    #[error("The service is busy. Try again in a moment.")]
    Busy,
    #[error("The service could not be reached. Check the internet connection.")]
    Offline,
    #[error("There is no such model any more. Choose another one.")]
    NoModel,
    #[error("The model declined this request. Say it another way, or try another model.")]
    Declined,
    #[error("Stopped.")]
    Stopped,
    #[error("This would go over the monthly limit you set.")]
    Limit,
    #[error("The model gave no usable answer. Try again, or say it another way.")]
    NoAnswer,
    #[error("The service said: {0}")]
    Other(String),
}

/// The replies a [`Scripted`] model has still to give. More can be added while it is in use.
#[derive(Clone, Debug, Default)]
pub struct Script(std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Reply>>>);

impl Script {
    pub fn add(&self, replies: impl IntoIterator<Item = Reply>) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(replies);
    }

    fn next(&self) -> Option<Reply> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop_front()
    }
}

/// A model that says what it was told to, one reply after another: for tests and demonstrations.
#[derive(Debug, Default)]
pub struct Scripted {
    pub script: Script,
    /// Everything it was sent since the last restart.
    pub sent: Vec<Item>,
    /// How often a conversation was begun.
    pub restarts: usize,
    /// How long it takes over each reply.
    pub pace: std::time::Duration,
}

impl Scripted {
    pub fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        let new = Self::default();
        new.script.add(replies);
        new
    }

    /// A reply that calls tools.
    pub fn calls(calls: &[(&str, Json)]) -> Reply {
        let calls = calls
            .iter()
            .enumerate()
            .map(|(i, (tool, input))| Call { id: format!("call_{i}_{tool}"), tool: (*tool).to_owned(), input: input.clone() })
            .collect();
        Reply { calls, usage: Usage { input: 1_000, output: 500, ..Usage::default() }, ..Reply::default() }
    }
}

impl Model for Scripted {
    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        self.sent.extend(items);
        let r = self.script.next().ok_or(Failure::NoAnswer)?;
        let until = std::time::Instant::now() + self.pace;
        while std::time::Instant::now() < until {
            if !hear(Heard::Still) {
                return Err(Failure::Stopped);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let go = r.calls.iter().all(|c| hear(Heard::Writing(c.tool.clone())));
        if go { Ok(r) } else { Err(Failure::Stopped) }
    }

    fn restart(&mut self, _: &Setup) {
        self.sent.clear();
        self.restarts += 1;
    }
}
