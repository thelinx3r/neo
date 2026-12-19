//! Errors. Every refusal is a value with a readable message; nothing in the graph panics.

/// Why a graph operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("no node {0:?}")]
    NoNode(String),
    #[error("no path {0} in that node")]
    NoEdge(u64),
    #[error("a node {0:?} already exists")]
    Exists(String),
    #[error("connecting {child:?} into {parent:?} would close a loop: {parent:?} is already part of {child:?}")]
    Cycle { parent: String, child: String },
    #[error("{node:?} has no setting {key:?}")]
    NoSetting { node: String, key: String },
    #[error("no macro {0:?} on the receiving node")]
    NoMacro(String),
    #[error("{0}")]
    Invalid(String),
    #[error("file: {0}")]
    File(String),
}

pub type Result<T> = std::result::Result<T, Error>;
