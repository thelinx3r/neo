//! # NeoDAG
//!
//! The hierarchical network of looks behind **LINXEN NeoSet**.
//!
//! Everything starts from **genesis nodes**: single image operations from the [`catalog`]
//! (exposure, hue band, pixel sort, film grain, …). A **path** ([`Edge`]) from a node into a
//! composite node carries a *configuration* of it: values for its settings, how strongly it
//! applies, how it blends and where. A composite node combines paths and declares **macros**,
//! its own settings, which the paths above it set in turn. Configurations of configurations, with
//! no limit on height: a node sits one level above its highest input, and paths may skip levels.
//!
//! The graph is a directed acyclic graph by construction ([`Graph::connect`] refuses loops).
//! Every change is a [`Command`], so editors and scripts share one interface, and the
//! whole thing saves to the small, versioned [`io`] format.
#![forbid(unsafe_code)]

pub mod catalog;
pub mod command;
pub mod controls;
pub mod diff;
pub mod error;
pub mod graph;
pub mod hash;
pub mod io;
pub mod merge;
pub mod param;
pub mod project;
pub mod search;
pub mod stack;
pub mod stock;
pub mod words;

pub use catalog::{Category, GenesisSpec, catalog};
pub use command::{Command, Outcome};
pub use error::{Error, Result};
pub use graph::{
    Binding, BlendMode, Curve, Edge, EdgeId, Graph, Link, Mask, MaskSource, Meta, Mode, Node, NodeId, NodeKind, Origin, resolve,
    resolve_opacity,
};
pub use param::{ParamKind, ParamSpec, Params, Scale, Unit, Value};
