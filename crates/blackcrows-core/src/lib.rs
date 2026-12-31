//! The part of BlackCrows that decides, and nothing else.
//!
//! This crate makes no outside calls: no database, network, async runtime or
//! file access. It never reads the clock or generates random values, so the
//! caller passes in times and IDs. The same input always gives the same answer.
//!
//! It is `no_std` so that the compiler enforces most of this. Use `alloc` for
//! `String`, `Vec` and `BTreeMap`.
//!
//! Nothing is implemented yet beyond [`VERSION`].

#![no_std]
#![forbid(unsafe_code)]

/// The version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
