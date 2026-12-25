//! Plume: a drawing and animation engine for AI agents. A short script goes in; checked shapes and
//! finished pictures (PNG, SVG, GIF, APNG) come out. No dependencies beyond the Rust standard
//! library: the geometry, rasterizer, fonts, image codecs and MCP server are all here.

pub mod check;
pub mod cli;
pub mod codec;
pub mod color;
pub mod export;
pub mod font;
pub mod fpmode;
pub mod geom;
pub mod json;
pub mod lang;
pub mod mcp;
pub mod noise;
pub mod render;
pub mod run;
pub mod scene;
pub mod spec;
pub mod update;
pub mod video;
