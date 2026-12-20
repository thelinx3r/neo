//! NeoSet Studio: the NeoDAG editor.
//!
//! A library of every node, an inspector where every value of every path can be changed, the
//! NeoDAG as a graph and any node as a block stack, a live before/after preview, and
//! NeoAgent, which turns a description or a reference picture into a new stack. Every change is
//! a [`neodag::Command`], so it can be undone, scripted, or done by the agent the same way.
#![forbid(unsafe_code)]

pub mod actions;
pub mod app;
pub mod doc;
pub mod i18n;
pub mod jobs;
pub mod panels;
pub mod prefs;
pub mod theme;
pub mod widgets;

pub use app::{BottomTab, Options, SideTab, Studio};
