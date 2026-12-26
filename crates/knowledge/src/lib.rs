//! Library, rule cards, memory with as-of recall and the knowledge graph.
//!
//! Imported text is data everywhere in this crate: it is stored, searched and quoted, never executed or obeyed.

mod cards;
mod coverage;
mod graph;
mod instructions;
pub mod library;
pub mod memory;
mod pack;
mod redact;
mod reflect;
mod split;
mod text;
mod vector;

pub use redact::redact;
