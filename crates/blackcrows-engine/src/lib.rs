//! The BlackCrows engine.
//!
//! It will save what [`blackcrows_core`] decides, send the resulting messages,
//! and define the interfaces that adapters implement. The engine depends on the
//! core, never the reverse.
//!
//! Nothing is implemented yet beyond re-exporting the core.

#![forbid(unsafe_code)]

pub use blackcrows_core as core;
