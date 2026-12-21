//! Test harness for `src/codec`, kept outside the main crate so it can be
//! built and run on its own: `cargo test --release` in this folder.

#[path = "../../src/codec/mod.rs"]
pub mod codec;

#[cfg(test)]
#[path = "cases/mod.rs"]
mod cases;
