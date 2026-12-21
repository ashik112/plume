//! Image codecs, written from scratch on std alone: zlib/DEFLATE, PNG and
//! APNG, and GIF.

pub mod deflate;
pub mod gif;
pub mod png;

pub use deflate::{adler32, crc32, crc32_update, zlib_compress, zlib_decompress, zlib_decompress_limited};
pub use gif::{decode_gif_first_frame, decode_gif_frames, encode_gif};
pub use png::{decode_png, encode_apng, encode_png};
