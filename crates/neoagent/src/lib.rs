//! # NeoAgent
//!
//! The assistant of **LINXEN NeoSet**. It turns a wish about a photo ("late summer", "softer
//! here", "surprise me") into things a person can look at and move: finished looks on their own
//! photo to choose from, controls made for the wish, and changes shown one by one, each of which
//! can be taken back. It is not a chat.
//!
//! The thinking is done by a language model the person connects with their own API key (see
//! [`model`]). The model never touches the look itself. It can only call the few [`tools`] this
//! crate gives it: try blocks out, draft looks in private, show them, change the look, answer.
//! Everything it asks for is checked and carried out here as ordinary edits of a NeoDAG, on a
//! copy; it can read no files and reach no network.
//!
//! - [`change`]: the small language in which the model writes edits, checked with errors it can
//!   learn from;
//! - [`menu`] and [`outline`]: the library and the look as text;
//! - [`measure`] and [`picture`]: what a render looks like, in numbers and as a small JPEG;
//! - [`panel`]: controls made for a wish;
//! - [`session`]: one conversation about one photo, from a [`session::Request`] to [`cards`];
//! - [`agent`]: the same on a thread of its own, for the studio;
//! - [`cost`]: what it costs, and the limit a person sets.
#![forbid(unsafe_code)]

#[cfg(feature = "connect")]
pub mod agent;
pub mod brief;
pub mod cards;
pub mod change;
#[cfg(feature = "connect")]
pub mod connect;
pub mod cost;
pub mod measure;
pub mod menu;
pub mod model;
pub mod outline;
pub mod panel;
pub mod picture;
pub mod session;
pub mod tools;
