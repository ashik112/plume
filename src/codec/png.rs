//! PNG and APNG encoding from 8-bit RGBA, and a PNG decoder to 8-bit RGBA.
//!
//! The encoder writes 8-bit truecolour (with or without alpha), picks a
//! filter per row by the minimum-sum-of-absolute-differences heuristic and
//! tags the image as sRGB. The APNG encoder stores every frame after the
//! first as just the rectangle that changed (dispose NONE, blend SOURCE), so
//! still regions of an animation cost almost nothing.
//!
//! The decoder accepts every standard PNG: bit depths 1-16, colour types 0, 2,
//! 3, 4 and 6, tRNS transparency and Adam7 interlacing. It rejects oversized
//! images up front and returns `Err` (never panics) on corrupt input.

use super::deflate::{crc32_update, zlib_compress, zlib_decompress_limited};

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
/// Largest width or height `decode_png` accepts.
pub const MAX_DIMENSION: u32 = 16384;
/// Largest pixel count `decode_png` accepts.
pub const MAX_PIXELS: u64 = 100_000_000;
/// IDAT payloads are split into chunks of this size.
const IDAT_CHUNK: usize = 1 << 20;
/// Frame rate used when a caller passes a non-positive or non-finite fps.
const DEFAULT_FPS: f64 = 10.0;

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

/// Encodes `w`x`h` RGBA8 pixels (row-major, `w * h * 4` bytes) as a PNG.
/// With `keep_alpha` the file is RGBA (colour type 6), otherwise RGB (colour
/// type 2) and alpha is dropped. Missing input bytes read as transparent
/// black. `w` and `h` must be at least 1 for the file to be valid.
pub fn encode_png(w: u32, h: u32, rgba: &[u8], keep_alpha: bool) -> Vec<u8> {
    let channels = if keep_alpha { 4 } else { 3 };
    let rect = Rect { x: 0, y: 0, w: w as usize, h: h as usize };
    let idat = compress_rect(rgba, w as usize, rect, channels);
    let mut out = Vec::with_capacity(idat.len() + 64);
    write_header(&mut out, w, h, keep_alpha);
    for chunk in idat.chunks(IDAT_CHUNK) {
        write_chunk(&mut out, b"IDAT", chunk);
    }
    write_chunk(&mut out, b"IEND", &[]);
    out
}

/// Encodes an endlessly looping animated PNG. Every frame is `w * h * 4`
/// bytes of RGBA8 and is shown for `1 / fps` seconds (stored as the nearest
/// u16 fraction: 24 fps is exactly 1/24, 30000/1001 fps exactly 1001/30000).
///
/// Frame 0 is the default image, so viewers without APNG support show it.
/// Later frames store only the bounding box of the pixels that differ from
/// the previous frame; with dispose NONE and blend SOURCE that box replaces
/// the canvas region exactly, alpha included.
pub fn encode_apng(w: u32, h: u32, frames: &[Vec<u8>], fps: f64, keep_alpha: bool) -> Vec<u8> {
    if frames.is_empty() {
        return encode_png(w, h, &[], keep_alpha);
    }
    let channels = if keep_alpha { 4 } else { 3 };
    let (wu, hu) = (w as usize, h as usize);
    let (num, den) = frame_delay(fps);
    let mut out = Vec::new();
    write_header(&mut out, w, h, keep_alpha);
    let mut actl = Vec::with_capacity(8);
    actl.extend_from_slice(&(frames.len() as u32).to_be_bytes());
    actl.extend_from_slice(&0u32.to_be_bytes()); // 0 plays = loop forever
    write_chunk(&mut out, b"acTL", &actl);

    let mut seq = 0u32;
    for (i, frame) in frames.iter().enumerate() {
        let full = Rect { x: 0, y: 0, w: wu, h: hu };
        let rect = if i == 0 {
            full
        } else {
            // An unchanged frame still needs a (1x1, identical) region.
            changed_rect(&frames[i - 1], frame, wu, hu, channels)
                .unwrap_or(Rect { x: 0, y: 0, w: 1, h: 1 })
        };
        let mut fctl = Vec::with_capacity(26);
        for v in [seq, rect.w as u32, rect.h as u32, rect.x as u32, rect.y as u32] {
            fctl.extend_from_slice(&v.to_be_bytes());
        }
        fctl.extend_from_slice(&num.to_be_bytes());
        fctl.extend_from_slice(&den.to_be_bytes());
        fctl.push(0); // dispose_op NONE: leave the frame on the canvas
        fctl.push(0); // blend_op SOURCE: replace, alpha included
        write_chunk(&mut out, b"fcTL", &fctl);
        seq += 1;

        let data = compress_rect(frame, wu, rect, channels);
        for chunk in data.chunks(IDAT_CHUNK) {
            if i == 0 {
                write_chunk(&mut out, b"IDAT", chunk);
            } else {
                let mut fdat = Vec::with_capacity(chunk.len() + 4);
                fdat.extend_from_slice(&seq.to_be_bytes());
                fdat.extend_from_slice(chunk);
                write_chunk(&mut out, b"fdAT", &fdat);
                seq += 1;
            }
        }
    }
    write_chunk(&mut out, b"IEND", &[]);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Signature, IHDR and sRGB.
fn write_header(out: &mut Vec<u8>, w: u32, h: u32, keep_alpha: bool) {
    out.extend_from_slice(&SIGNATURE);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    // depth 8, colour type, compression 0, filter 0, no interlace
    ihdr.extend_from_slice(&[8, if keep_alpha { 6 } else { 2 }, 0, 0, 0]);
    write_chunk(out, b"IHDR", &ihdr);
    write_chunk(out, b"sRGB", &[0]); // rendering intent: perceptual
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_update(crc32_update(0, kind), data).to_be_bytes());
}

/// RGBA pixel `i` of a frame; bytes past the end of a short buffer read as 0.
#[inline]
fn pixel(frame: &[u8], i: usize) -> [u8; 4] {
    match frame.get(i * 4..i * 4 + 4) {
        Some(p) => [p[0], p[1], p[2], p[3]],
        None => [0; 4],
    }
}

/// Packs, filters and zlib-compresses one rectangle of an RGBA frame.
fn compress_rect(rgba: &[u8], full_w: usize, r: Rect, channels: usize) -> Vec<u8> {
    let stride = r.w * channels;
    let mut px = Vec::with_capacity(stride * r.h);
    for y in r.y..r.y + r.h {
        let start = (y * full_w + r.x) * 4;
        match rgba.get(start..start + r.w * 4) {
            Some(row) if channels == 4 => px.extend_from_slice(row),
            Some(row) => {
                for p in row.chunks_exact(4) {
                    px.extend_from_slice(&p[..3]);
                }
            }
            None => {
                for x in 0..r.w {
                    px.extend_from_slice(&pixel(rgba, y * full_w + r.x + x)[..channels]);
                }
            }
        }
    }
    zlib_compress(&filter_rows(&px, stride, r.h, channels))
}

/// Bounding box of the pixels that differ between two frames (RGB only when
/// alpha is not stored), or `None` when they are identical.
fn changed_rect(prev: &[u8], cur: &[u8], w: usize, h: usize, channels: usize) -> Option<Rect> {
    let same = |i: usize| pixel(prev, i)[..channels] == pixel(cur, i)[..channels];
    let row_same = |y: usize| {
        let s = y * w * 4;
        match (prev.get(s..s + w * 4), cur.get(s..s + w * 4)) {
            (Some(a), Some(b)) if channels == 4 => a == b,
            _ => (0..w).all(|x| same(y * w + x)),
        }
    };
    let top = (0..h).find(|&y| !row_same(y))?;
    let bottom = (top..h).rev().find(|&y| !row_same(y))?;
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let row = y * w;
        if let Some(x) = (0..left).find(|&x| !same(row + x)) {
            left = x;
        }
        if let Some(x) = (right..w).rev().find(|&x| !same(row + x)) {
            right = x + 1;
        }
    }
    Some(Rect { x: left, y: top, w: right - left, h: bottom - top + 1 })
}

/// Frame delay of `1 / fps` seconds as the closest fraction whose numerator
/// and denominator both fit in u16 (continued-fraction convergents).
fn frame_delay(fps: f64) -> (u16, u16) {
    let fps = if fps.is_finite() && fps > 0.0 { fps } else { DEFAULT_FPS };
    let x = 1.0 / fps;
    const MAX: u64 = u16::MAX as u64;
    if x >= MAX as f64 {
        return (u16::MAX, 1);
    }
    // Convergents h/k of the continued fraction of x.
    let (mut h0, mut h1, mut k0, mut k1) = (0u64, 1u64, 1u64, 0u64);
    let mut best = (0u64, 1u64);
    let mut v = x;
    for _ in 0..64 {
        let a = v.floor();
        if a > MAX as f64 {
            break;
        }
        let a = a as u64;
        let (h2, k2) = (a * h1 + h0, a * k1 + k0);
        if h2 > MAX || k2 > MAX {
            break;
        }
        best = (h2, k2);
        (h0, h1, k0, k1) = (h1, h2, k1, k2);
        let frac = v - a as f64;
        if frac < 1e-9 {
            break;
        }
        v = 1.0 / frac;
    }
    if best.0 == 0 {
        // Faster than 65535 fps: use the shortest expressible delay.
        return (1, u16::MAX);
    }
    (best.0 as u16, best.1 as u16)
}

/// Filtered images at least this large are filtered on several threads.
const PAR_FILTER_MIN: usize = 256 * 1024;

/// Filters `rows` rows of `stride` bytes. For each row all five filters are
/// tried and the one with the smallest sum of |byte as i8| is kept, the
/// heuristic recommended by the PNG specification. Each row depends only on
/// itself and the unfiltered row above, so large images are filtered in
/// bands on several threads with the same result.
fn filter_rows(px: &[u8], stride: usize, rows: usize, bpp: usize) -> Vec<u8> {
    let mut out = vec![0u8; (stride + 1) * rows];
    let threads = if out.len() >= PAR_FILTER_MIN { crate::render::fx::threads() } else { 1 };
    crate::render::fx::par_rows(&mut out, stride + 1, threads, |y0, band| {
        filter_band(px, stride, bpp, y0, band);
    });
    out
}

/// Filters rows `y0..` of `px` into `band`, one filter byte plus `stride`
/// bytes per row.
fn filter_band(px: &[u8], stride: usize, bpp: usize, y0: usize, band: &mut [u8]) {
    let zero = vec![0u8; stride];
    let mut cand: [Vec<u8>; 5] = std::array::from_fn(|_| vec![0u8; stride]);
    for (k, line) in band.chunks_exact_mut(stride + 1).enumerate() {
        let y = y0 + k;
        let cur = &px[y * stride..(y + 1) * stride];
        let prev = if y == 0 { &zero[..] } else { &px[(y - 1) * stride..y * stride] };
        let mut best = (u64::MAX, 0usize);
        for (f, buf) in cand.iter_mut().enumerate() {
            filter_row(f as u8, cur, prev, bpp, buf);
            let sum: u64 = buf.iter().map(|&b| (b as i8).unsigned_abs() as u64).sum();
            if sum < best.0 {
                best = (sum, f);
            }
        }
        line[0] = best.1 as u8;
        line[1..].copy_from_slice(&cand[best.1]);
    }
}

fn filter_row(filter: u8, cur: &[u8], prev: &[u8], bpp: usize, out: &mut [u8]) {
    let n = cur.len();
    match filter {
        0 => out.copy_from_slice(cur),
        1 => {
            out[..bpp.min(n)].copy_from_slice(&cur[..bpp.min(n)]);
            for i in bpp..n {
                out[i] = cur[i].wrapping_sub(cur[i - bpp]);
            }
        }
        2 => {
            for i in 0..n {
                out[i] = cur[i].wrapping_sub(prev[i]);
            }
        }
        3 => {
            for i in 0..n {
                let a = if i >= bpp { cur[i - bpp] as u16 } else { 0 };
                out[i] = cur[i].wrapping_sub(((a + prev[i] as u16) / 2) as u8);
            }
        }
        _ => {
            for i in 0..n {
                let (a, c) = if i >= bpp { (cur[i - bpp], prev[i - bpp]) } else { (0, 0) };
                out[i] = cur[i].wrapping_sub(paeth(a, prev[i], c));
            }
        }
    }
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (a as i16, b as i16, c as i16);
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

struct Header {
    width: usize,
    height: usize,
    depth: u8,
    color: u8,
    interlaced: bool,
}

impl Header {
    fn parse(b: &[u8]) -> Result<Header, String> {
        if b.len() != 13 {
            return Err("png: bad IHDR length".into());
        }
        let w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        let h = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
        let (depth, color) = (b[8], b[9]);
        if w == 0 || h == 0 {
            return Err("png: zero width or height".into());
        }
        if w > MAX_DIMENSION || h > MAX_DIMENSION || w as u64 * h as u64 > MAX_PIXELS {
            return Err(format!("png: image too large ({w}x{h})"));
        }
        let depth_ok = match color {
            0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(depth, 8 | 16),
            _ => return Err(format!("png: invalid colour type {color}")),
        };
        if !depth_ok {
            return Err(format!("png: invalid bit depth {depth} for colour type {color}"));
        }
        if b[10] != 0 || b[11] != 0 {
            return Err("png: unknown compression or filter method".into());
        }
        if b[12] > 1 {
            return Err("png: unknown interlace method".into());
        }
        Ok(Header { width: w as usize, height: h as usize, depth, color, interlaced: b[12] == 1 })
    }

    fn channels(&self) -> usize {
        match self.color {
            0 | 3 => 1,
            4 => 2,
            2 => 3,
            _ => 4,
        }
    }

    /// Bytes per complete pixel, at least 1 (the filter's "bpp").
    fn filter_bpp(&self) -> usize {
        (self.channels() * self.depth as usize).div_ceil(8)
    }

    fn row_bytes(&self, width: usize) -> usize {
        (width * self.channels() * self.depth as usize).div_ceil(8)
    }
}

/// Adam7 passes: (x0, y0, dx, dy).
const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

/// Width and height of each sub-image: one full image, or the 7 Adam7 passes.
fn passes(h: &Header) -> Vec<(usize, usize, usize, usize, usize, usize)> {
    if !h.interlaced {
        return vec![(0, 0, 1, 1, h.width, h.height)];
    }
    ADAM7
        .iter()
        .map(|&(x0, y0, dx, dy)| {
            let pw = if h.width > x0 { (h.width - x0).div_ceil(dx) } else { 0 };
            let ph = if h.height > y0 { (h.height - y0).div_ceil(dy) } else { 0 };
            (x0, y0, dx, dy, pw, ph)
        })
        .collect()
}

/// Transparency information gathered from PLTE and tRNS.
struct Colors {
    palette: Vec<[u8; 4]>,
    trns: Vec<u8>,
}

/// Decodes a PNG to `(width, height, rgba8)`.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if bytes.len() < 8 || bytes[..8] != SIGNATURE {
        return Err("png: not a PNG file".into());
    }
    let mut pos = 8;
    let mut header: Option<Header> = None;
    let mut colors = Colors { palette: Vec::new(), trns: Vec::new() };
    let mut idat = Vec::new();
    // A file cut off after its last IDAT still decodes; anything cut off
    // inside the image data fails in inflate below.
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        if len > 0x7FFF_FFFF {
            return Err("png: bad chunk length".into());
        }
        let len = len as usize;
        let kind = [bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]];
        let end = pos + 8 + len;
        let body = bytes.get(pos + 8..end).ok_or("png: truncated chunk")?;
        let crc_bytes = bytes.get(end..end + 4).ok_or("png: truncated chunk")?;
        let crc = u32::from_be_bytes([crc_bytes[0], crc_bytes[1], crc_bytes[2], crc_bytes[3]]);
        pos = end + 4;
        let critical = kind[0] & 0x20 == 0;
        if crc32_update(crc32_update(0, &kind), body) != crc {
            if critical {
                return Err(format!("png: CRC mismatch in {} chunk", String::from_utf8_lossy(&kind)));
            }
            continue; // a damaged ancillary chunk is just skipped
        }
        if &kind == b"IHDR" {
            if header.is_some() {
                return Err("png: duplicate IHDR".into());
            }
            header = Some(Header::parse(body)?);
            continue;
        }
        if header.is_none() {
            return Err("png: first chunk is not IHDR".into());
        }
        match &kind {
            b"PLTE" => {
                if body.len() % 3 != 0 || body.len() > 768 {
                    return Err("png: bad PLTE length".into());
                }
                colors.palette = body.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => colors.trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ if critical => {
                return Err(format!("png: unknown critical chunk {}", String::from_utf8_lossy(&kind)))
            }
            _ => {}
        }
    }
    let h = header.ok_or("png: missing IHDR")?;
    if idat.is_empty() {
        return Err("png: no image data".into());
    }
    if h.color == 3 {
        if colors.palette.is_empty() {
            return Err("png: palette image without PLTE".into());
        }
        for (entry, &a) in colors.palette.iter_mut().zip(&colors.trns) {
            entry[3] = a;
        }
    }

    let passes = passes(&h);
    let expected: usize = passes
        .iter()
        .filter(|p| p.4 > 0 && p.5 > 0)
        .map(|p| p.5 * (1 + h.row_bytes(p.4)))
        .sum();
    // A little slack tolerates encoders that leave junk after the last row.
    let mut raw = zlib_decompress_limited(&idat, expected + 4096)?;
    if raw.len() < expected {
        return Err("png: image data too short".into());
    }

    let (w, hh) = (h.width, h.height);
    let mut rgba = vec![0u8; w * hh * 4];
    let mut row_rgba = vec![0u8; w * 4];
    let mut offset = 0;
    for &(x0, y0, dx, dy, pw, ph) in &passes {
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = h.row_bytes(pw);
        let size = ph * (stride + 1);
        let data = &mut raw[offset..offset + size];
        offset += size;
        unfilter(data, stride, ph, h.filter_bpp())?;
        for py in 0..ph {
            let row = &data[py * (stride + 1) + 1..(py + 1) * (stride + 1)];
            let y = y0 + py * dy;
            if !h.interlaced {
                expand_row(&h, &colors, row, pw, &mut rgba[y * w * 4..(y + 1) * w * 4]);
                continue;
            }
            expand_row(&h, &colors, row, pw, &mut row_rgba[..pw * 4]);
            for px in 0..pw {
                let d = (y * w + x0 + px * dx) * 4;
                rgba[d..d + 4].copy_from_slice(&row_rgba[px * 4..px * 4 + 4]);
            }
        }
    }
    Ok((w as u32, hh as u32, rgba))
}

/// Reverses the per-row filters in place. `data` holds `rows` rows of one
/// filter-type byte followed by `stride` bytes.
fn unfilter(data: &mut [u8], stride: usize, rows: usize, bpp: usize) -> Result<(), String> {
    let line = stride + 1;
    for y in 0..rows {
        let (before, rest) = data.split_at_mut(y * line);
        let filter = rest[0];
        let cur = &mut rest[1..line];
        let prev: &[u8] = if y == 0 { &[] } else { &before[(y - 1) * line + 1..] };
        let up = |i: usize| if prev.is_empty() { 0 } else { prev[i] };
        match filter {
            0 => {}
            1 => {
                for i in bpp..stride {
                    cur[i] = cur[i].wrapping_add(cur[i - bpp]);
                }
            }
            2 => {
                for i in 0..stride {
                    cur[i] = cur[i].wrapping_add(up(i));
                }
            }
            3 => {
                for i in 0..stride {
                    let a = if i >= bpp { cur[i - bpp] as u16 } else { 0 };
                    cur[i] = cur[i].wrapping_add(((a + up(i) as u16) / 2) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let (a, c) = if i >= bpp { (cur[i - bpp], up(i - bpp)) } else { (0, 0) };
                    cur[i] = cur[i].wrapping_add(paeth(a, up(i), c));
                }
            }
            _ => return Err(format!("png: invalid filter type {filter}")),
        }
    }
    Ok(())
}

/// Sample `idx` of an unfiltered row at the given bit depth.
#[inline]
fn sample(row: &[u8], idx: usize, depth: u8) -> u16 {
    match depth {
        8 => row[idx] as u16,
        16 => u16::from_be_bytes([row[2 * idx], row[2 * idx + 1]]),
        d => {
            let bit = idx * d as usize;
            let shift = 8 - d as usize - bit % 8;
            ((row[bit / 8] >> shift) & ((1u8 << d) - 1)) as u16
        }
    }
}

/// Scales a sample to 8 bits with rounding.
#[inline]
fn to8(v: u16, depth: u8) -> u8 {
    match depth {
        8 => v as u8,
        16 => ((v as u32 + 128) / 257) as u8,
        d => (v as u32 * 255 / ((1u32 << d) - 1)) as u8,
    }
}

/// Converts one unfiltered row of `width` pixels to RGBA8 in `dst`.
fn expand_row(h: &Header, c: &Colors, row: &[u8], width: usize, dst: &mut [u8]) {
    let d = h.depth;
    // tRNS colour key, compared at the file's own bit depth.
    let key = |i: usize| -> Option<u16> {
        c.trns.get(2 * i..2 * i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    match h.color {
        6 if d == 8 => dst.copy_from_slice(&row[..width * 4]),
        0 => {
            let k = if c.trns.len() == 2 { key(0) } else { None };
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let g = sample(row, x, d);
                let v = to8(g, d);
                let a = if k == Some(g) { 0 } else { 255 };
                px.copy_from_slice(&[v, v, v, a]);
            }
        }
        2 => {
            let k = if c.trns.len() == 6 { [key(0), key(1), key(2)] } else { [None; 3] };
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let s = [sample(row, 3 * x, d), sample(row, 3 * x + 1, d), sample(row, 3 * x + 2, d)];
                let a = if k == [Some(s[0]), Some(s[1]), Some(s[2])] { 0 } else { 255 };
                px.copy_from_slice(&[to8(s[0], d), to8(s[1], d), to8(s[2], d), a]);
            }
        }
        3 => {
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                // Out-of-range indices show as opaque black, as libpng does.
                let i = sample(row, x, d) as usize;
                px.copy_from_slice(&c.palette.get(i).copied().unwrap_or([0, 0, 0, 255]));
            }
        }
        4 => {
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let v = to8(sample(row, 2 * x, d), d);
                px.copy_from_slice(&[v, v, v, to8(sample(row, 2 * x + 1, d), d)]);
            }
        }
        _ => {
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                for (ch, out) in px.iter_mut().enumerate() {
                    *out = to8(sample(row, 4 * x + ch, d), d);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::mix64;

    /// A test picture: a soft gradient with paper-like speckle, so rows pick
    /// different filters and the compressor sees both matches and noise.
    fn picture(w: usize, h: usize) -> Vec<u8> {
        let mut rgba = vec![0u8; w * h * 4];
        for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % w, i / w);
            let k = (mix64(i as u64) % 12) as u8;
            let a = if (x / 7 + y / 5) % 9 == 0 { 128 } else { 255 };
            p.copy_from_slice(&[(x * 255 / w) as u8 / 2 + k, (y * 255 / h) as u8 / 2 + k, 180 + k, a]);
        }
        rgba
    }

    #[test]
    fn large_and_small_images_round_trip() {
        // 700 x 400 RGB is ~840 KB of filtered data: compressed in chunks on
        // several threads. 100 x 60 stays on the single-stream path.
        for (w, h) in [(700usize, 400usize), (100, 60), (1, 1)] {
            let rgba = picture(w, h);
            for keep_alpha in [false, true] {
                let png = encode_png(w as u32, h as u32, &rgba, keep_alpha);
                let (dw, dh, back) = decode_png(&png).unwrap();
                assert_eq!((dw as usize, dh as usize), (w, h));
                if keep_alpha {
                    assert!(back == rgba, "{w}x{h} RGBA differs after a round trip");
                } else {
                    let rgb_same = back.chunks_exact(4).zip(rgba.chunks_exact(4)).all(|(a, b)| a[..3] == b[..3] && a[3] == 255);
                    assert!(rgb_same, "{w}x{h} RGB differs after a round trip");
                }
            }
        }
    }

    #[test]
    fn parallel_filtering_matches_one_band() {
        let (w, h) = (500usize, 300usize);
        let rgba = picture(w, h);
        for bpp in [3usize, 4] {
            let px: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| p[..bpp].to_vec()).collect();
            let stride = w * bpp;
            assert!((stride + 1) * h >= PAR_FILTER_MIN, "the test image must take the threaded path");
            let mut serial = vec![0u8; (stride + 1) * h];
            filter_band(&px, stride, bpp, 0, &mut serial);
            assert!(filter_rows(&px, stride, h, bpp) == serial);
        }
    }

    #[test]
    fn large_apng_frames_decode() {
        let (w, h) = (640usize, 400usize);
        let first = picture(w, h);
        let mut second = first.clone();
        // Rows 0..260 change: 260 rows of 1 + 640 * 4 bytes, over PAR_MIN.
        for p in second.chunks_exact_mut(4).take(w * 260) {
            p[0] = p[0].wrapping_add(40);
        }
        let apng = encode_apng(w as u32, h as u32, &[first.clone(), second], 12.0, true);
        // The default image is frame 0; the decoder shows it.
        let (_, _, back) = decode_png(&apng).unwrap();
        assert!(back == first);
        // Frame 1 lives in fdAT chunks (sequence number, then zlib data).
        let (mut pos, mut fdat) = (8, Vec::new());
        while pos + 8 <= apng.len() {
            let len = u32::from_be_bytes(apng[pos..pos + 4].try_into().unwrap()) as usize;
            if &apng[pos + 4..pos + 8] == b"fdAT" {
                fdat.extend_from_slice(&apng[pos + 12..pos + 8 + len]);
            }
            pos += 12 + len;
        }
        let raw = crate::codec::deflate::zlib_decompress(&fdat).unwrap();
        assert_eq!(raw.len(), 260 * (1 + w * 4));
    }
}
