//! NeoSet Studio: looks for pictures, made of parts anyone can see, move and change.
//!
//! The person opens a preset from the library and works on a private copy of it (a *look*): as
//! ready-made controls, as a list of steps, as building blocks or as connected nodes. Every
//! change is a [`neodag::Command`] on the [`doc::Document`], and a version on its timeline. The
//! views ([`panels`]) stand in a dock the person arranges ([`workspace`]); they only read the
//! document and report [`panels::Intent`]s, which the [`app`] carries out.
#![forbid(unsafe_code)]

pub mod actions;
pub mod agent;
pub mod app;
pub mod bench;
pub mod doc;
pub mod glyphs;
pub mod history;
pub mod i18n;
pub mod icons;
pub mod jobs;
pub mod masks;
pub mod panels;
pub mod prefs;
pub mod samples;
pub mod shelves;
pub mod theme;
pub mod widgets;
pub mod workspace;

pub use app::{FileQuestion, Options, Studio};
