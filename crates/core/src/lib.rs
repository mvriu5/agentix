//! Everything that does not need a window: the canvas model, the protocol the
//! agents write in, and the processes that run them.

pub mod agent;
pub mod model;
pub mod protocol;

/// System prompt for every agent. Also the reference for block formats.
pub const GUIDE: &str = include_str!("guide.md");
