//! Pixel art: palettes, snapping every pixel to one, nearest-neighbour scaling, and an SVG made
//! of one path of square pixels per colour.

use crate::color::{self, Rgba};
use crate::scene::PixelPalette;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Named palettes made for pixel art (palette("pico8") gives them too).
pub const PIXEL_PALETTES: &[(&str, &[&str])] = &[
    (
        "pico8",
        &[
            "#000000", "#1d2b53", "#7e2553", "#008751", "#ab5236", "#5f574f", "#c2c3c7", "#fff1e8", "#ff004d", "#ffa300", "#ffec27", "#00e436", "#29adff", "#83769c", "#ff77a8",
            "#ffccaa",
        ],
    ),
    ("gameboy", &["#0f380f", "#306230", "#8bac0f", "#9bbc0f"]),
    (
        "db16",
        &[
            "#140c1c", "#442434", "#30346d", "#4e4a4e", "#854c30", "#346524", "#d04648", "#757161", "#597dce", "#d27d2c", "#8595a1", "#6daa2c", "#d2aa99", "#6dc2ca", "#dad45e",
            "#deeed6",
        ],
    ),
];

/// The most colours a palette may have.
pub const MAX_COLORS: usize = 256;

fn lab(c: [u8; 3]) -> [f32; 3] {
    let l = color::rgba(c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, 1.0).to_oklab();
    [l[0] as f32, l[1] as f32, l[2] as f32]
}

fn d2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

pub fn rgb8(c: Rgba) -> [u8; 3] {
    let q = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(c.r), q(c.g), q(c.b)]
}

/// The palette's colours: the ones given, or `n` chosen from the frames' visible pixels by
/// median cut in OKLab (each box keeps its most common colour, so flat colours stay exact).
pub fn resolve(p: &PixelPalette, frames: &[&[u8]]) -> Vec<[u8; 3]> {
    let n = match p {
        PixelPalette::Colors(cs) => return cs.iter().map(|c| rgb8(*c)).collect(),
        PixelPalette::Count(n) => (*n).clamp(1, MAX_COLORS),
    };
    let mut counts: HashMap<[u8; 3], u64> = HashMap::new();
    for f in frames {
        for px in f.chunks_exact(4) {
            if px[3] > 0 {
                *counts.entry([px[0], px[1], px[2]]).or_insert(0) += 1;
            }
        }
    }
    let mut cols: Vec<([u8; 3], [f32; 3], u64)> = counts.into_iter().map(|(c, k)| (c, lab(c), k)).collect();
    cols.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    if cols.len() <= n {
        return cols.into_iter().map(|c| c.0).collect();
    }
    // Median cut: split the box with the most weighted spread along its widest axis.
    let mut boxes: Vec<Vec<usize>> = vec![(0..cols.len()).collect()];
    let spread = |b: &[usize]| -> (f64, usize) {
        let mut best = (0.0, 0);
        for ax in 0..3 {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &i in b {
                lo = lo.min(cols[i].1[ax]);
                hi = hi.max(cols[i].1[ax]);
            }
            let wsum: u64 = b.iter().map(|&i| cols[i].2).sum();
            let s = (hi - lo) as f64 * (wsum as f64).sqrt();
            if s > best.0 {
                best = (s, ax);
            }
        }
        best
    };
    while boxes.len() < n {
        let (k, ax) = match boxes.iter().enumerate().filter(|(_, b)| b.len() > 1).map(|(k, b)| (k, spread(b))).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0)) {
            Some((k, (s, ax))) if s > 0.0 => (k, ax),
            _ => break,
        };
        let mut b = boxes.swap_remove(k);
        b.sort_by(|&i, &j| cols[i].1[ax].total_cmp(&cols[j].1[ax]));
        let total: u64 = b.iter().map(|&i| cols[i].2).sum();
        let mut acc = 0;
        let mut cut = 1;
        for (pos, &i) in b.iter().enumerate() {
            acc += cols[i].2;
            if acc * 2 >= total {
                cut = (pos + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(cut);
        boxes.push(b);
        boxes.push(rest);
    }
    let mut out: Vec<[u8; 3]> = boxes.iter().filter_map(|b| b.iter().max_by_key(|&&i| (cols[i].2, std::cmp::Reverse(cols[i].0))).map(|&i| cols[i].0)).collect();
    out.sort();
    out.dedup();
    out
}

const BAYER4: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];

/// Snaps every visible pixel's colour to the nearest palette colour (in OKLab). With `dither`
/// a pixel between two palette colours takes one or the other in an ordered 4 x 4 pattern.
/// Alpha is left as it is.
pub fn snap(rgba: &mut [u8], w: usize, palette: &[[u8; 3]], dither: bool) {
    if palette.is_empty() || w == 0 {
        return;
    }
    let pl: Vec<[f32; 3]> = palette.iter().map(|c| lab(*c)).collect();
    // Per colour: the nearest entry, the second nearest and how far toward it the colour lies.
    let mut cache: HashMap<[u8; 3], (usize, usize, f32)> = HashMap::new();
    for (k, px) in rgba.chunks_exact_mut(4).enumerate() {
        if px[3] == 0 {
            continue;
        }
        let c = [px[0], px[1], px[2]];
        let (i1, i2, r) = *cache.entry(c).or_insert_with(|| {
            let l = lab(c);
            let (mut i1, mut i2) = (0, 0);
            let (mut e1, mut e2) = (f32::INFINITY, f32::INFINITY);
            for (i, p) in pl.iter().enumerate() {
                let e = d2(&l, p);
                if e < e1 {
                    (i2, e2) = (i1, e1);
                    (i1, e1) = (i, e);
                } else if e < e2 {
                    (i2, e2) = (i, e);
                }
            }
            let (s1, s2) = (e1.sqrt(), e2.sqrt());
            (i1, i2, if s1 + s2 > 0.0 && e2.is_finite() { s1 / (s1 + s2) } else { 0.0 })
        });
        let pick = if dither && r > (BAYER4[((k / w) & 3) * 4 + ((k % w) & 3)] + 0.5) / 16.0 { i2 } else { i1 };
        px[..3].copy_from_slice(&palette[pick]);
    }
}

/// Scales an image up `k` times with nearest neighbour: each pixel becomes a k x k block.
pub fn upscale(rgba: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    if k <= 1 {
        return rgba.to_vec();
    }
    let ow = w * k;
    let mut out = vec![0u8; ow * h * k * 4];
    for y in 0..h {
        let mut row = Vec::with_capacity(ow * 4);
        for x in 0..w {
            let p = &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for _ in 0..k {
                row.extend_from_slice(p);
            }
        }
        for j in 0..k {
            let d = (y * k + j) * ow * 4;
            out[d..d + ow * 4].copy_from_slice(&row);
        }
    }
    out
}

/// A pixel grid as SVG: one path of square pixels per colour, drawn with crisp edges, so the
/// file scales without blur and each colour is one shape in an editor. A grid with more than
/// 4096 colours is embedded as a PNG shown with `image-rendering: pixelated` instead.
pub fn svg(rgba: &[u8], gw: usize, gh: usize, cell: f64) -> String {
    let (w, h) = (gw as f64 * cell, gh as f64 * cell);
    let n = |x: f64| crate::lang::value::fmt_num(x);
    let head = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" shape-rendering=\"crispEdges\">", n(w), n(h), gw, gh);
    let mut runs: HashMap<[u8; 4], String> = HashMap::new();
    let mut order: Vec<[u8; 4]> = Vec::new();
    for y in 0..gh {
        let mut x = 0;
        while x < gw {
            let i = (y * gw + x) * 4;
            let c = [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
            let mut e = x + 1;
            while e < gw && rgba[(y * gw + e) * 4..(y * gw + e) * 4 + 4] == c {
                e += 1;
            }
            if c[3] > 0 {
                let d = runs.entry(c).or_insert_with(|| {
                    order.push(c);
                    String::new()
                });
                let _ = write!(d, "M{} {}h{}v1h-{}z", x, y, e - x, e - x);
            }
            x = e;
        }
        if order.len() > 4096 {
            let png = crate::codec::png::encode_png(gw as u32, gh as u32, rgba, true);
            return format!(
                "{}<image width=\"{}\" height=\"{}\" style=\"image-rendering:pixelated\" href=\"data:image/png;base64,{}\"/></svg>\n",
                head,
                gw,
                gh,
                crate::export::base64(&png)
            );
        }
    }
    let mut out = head;
    for c in order {
        let a = if c[3] < 255 { format!(" fill-opacity=\"{}\"", n((c[3] as f64 / 255.0 * 1000.0).round() / 1000.0)) } else { String::new() };
        let _ = write!(out, "<path fill=\"#{:02x}{:02x}{:02x}\"{} d=\"{}\"/>", c[0], c[1], c[2], a, runs[&c]);
    }
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_uses_only_palette_colours() {
        let mut img: Vec<u8> = (0..64u32).flat_map(|i| [(i * 4) as u8, 100, 255 - (i * 4) as u8, 255]).collect();
        let pal = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 0, 255]];
        snap(&mut img, 8, &pal, false);
        assert!(img.chunks(4).all(|p| pal.contains(&[p[0], p[1], p[2]])));
        let mut d: Vec<u8> = (0..64u32).flat_map(|_| [128u8, 128, 128, 255]).collect();
        snap(&mut d, 8, &pal, true);
        // Dithered mid-grey mixes black and white.
        assert!(d.chunks(4).any(|p| p[0] == 0) && d.chunks(4).any(|p| p[0] == 255));
    }

    #[test]
    fn a_chosen_palette_keeps_flat_colours() {
        let mut img = Vec::new();
        for i in 0..100u32 {
            img.extend_from_slice(&if i < 50 { [200, 30, 30, 255] } else if i < 90 { [30, 30, 200, 255] } else { [(i * 2) as u8, 200, 0, 255] });
        }
        let p = resolve(&PixelPalette::Count(3), &[&img]);
        assert_eq!(p.len(), 3);
        assert!(p.contains(&[200, 30, 30]) && p.contains(&[30, 30, 200]));
    }

    #[test]
    fn upscale_makes_blocks() {
        let img = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let up = upscale(&img, 2, 1, 3);
        assert_eq!(up.len(), 6 * 3 * 4);
        assert_eq!(&up[0..4], &[1, 2, 3, 4]);
        assert_eq!(&up[8..12], &[1, 2, 3, 4]);
        assert_eq!(&up[12..16], &[5, 6, 7, 8]);
        assert_eq!(&up[(2 * 6 + 5) * 4..(2 * 6 + 5) * 4 + 4], &[5, 6, 7, 8]);
    }

    #[test]
    fn svg_has_a_path_per_colour() {
        let img = [255u8, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
        let s = svg(&img, 2, 2, 4.0);
        assert!(s.contains("crispEdges"));
        assert_eq!(s.matches("<path").count(), 2);
        assert!(s.contains("M0 0h2v1h-2z"));
    }
}
