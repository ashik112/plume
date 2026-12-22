//! Test harness for `src/codec`, kept outside the main crate's tests so its slow cases and
//! output files stay separate: `cargo test --release` in this folder. The codec uses other
//! parts of Plume (threads, noise), so it comes from the plume crate itself.

pub use plume::codec;

#[cfg(test)]
#[path = "cases/mod.rs"]
mod cases;
