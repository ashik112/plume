//! Shared helpers: a seeded RNG, test images, a PNG chunk writer and the
//! bridge to the Python reference checks.

use crate::codec::deflate::crc32_update;
use std::path::PathBuf;
use std::process::Command;

/// xorshift64* — small, seeded, deterministic.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
    pub fn byte(&mut self) -> u8 {
        (self.next_u64() >> 24) as u8
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
}

/// Scratch output folder inside this test crate's target dir.
pub fn out_dir(sub: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("testout").join(sub);
    std::fs::create_dir_all(&d).expect("create test output dir");
    d
}

/// Runs one of the scripts in `py/` with Python in isolated mode and returns
/// its stdout; fails the test if the script fails.
pub fn python(script: &str, args: &[String]) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("py").join(script);
    let out = Command::new("python")
        .arg("-I")
        .arg(&path)
        .args(args)
        .output()
        .expect("python must be on PATH");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "{script} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

pub fn path_arg(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Appends a PNG chunk with its CRC.
pub fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_update(crc32_update(0, kind), data).to_be_bytes());
}

/// Splits a PNG into (type, data) chunks without validation.
pub fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut v = Vec::new();
    let mut p = 8;
    while p + 12 <= png.len() {
        let len = u32::from_be_bytes([png[p], png[p + 1], png[p + 2], png[p + 3]]) as usize;
        let kind = [png[p + 4], png[p + 5], png[p + 6], png[p + 7]];
        v.push((kind, png[p + 8..p + 8 + len].to_vec()));
        p += 12 + len;
    }
    v
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// An illustration-like RGBA picture: a sky gradient, a radial-gradient sun,
/// flat anti-aliased discs and bands, thin strokes, and (optionally) a soft
/// transparent corner. Deterministic for a given seed.
pub fn illustration(w: usize, h: usize, seed: u64, alpha: bool) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let (wf, hf) = (w as f32, h as f32);
    let discs: Vec<([f32; 3], f32, f32, f32)> = (0..10)
        .map(|_| {
            let c = [rng.byte() as f32, rng.byte() as f32, rng.byte() as f32];
            let r = (0.03 + rng.below(100) as f32 / 900.0) * wf.min(hf).max(8.0);
            (c, rng.below(w) as f32, rng.below(h) as f32, r)
        })
        .collect();
    let palette = [[46.0, 94.0, 58.0], [86.0, 130.0, 66.0], [120.0, 90.0, 60.0]];
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        let t = y as f32 / hf;
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut c = [lerp(40.0, 190.0, t), lerp(90.0, 215.0, t), lerp(170.0, 245.0, t)];
            // Sun: radial gradient.
            let (sx, sy, sr) = (wf * 0.78, hf * 0.22, hf * 0.16);
            let d = ((fx - sx).powi(2) + (fy - sy).powi(2)).sqrt();
            if d < sr * 2.0 {
                let k = (1.0 - d / (sr * 2.0)).powi(2);
                c = [lerp(c[0], 255.0, k), lerp(c[1], 230.0, k), lerp(c[2], 150.0, k)];
            }
            // Flat ground bands with anti-aliased wavy edges.
            for (i, band) in palette.iter().enumerate() {
                let edge = hf * (0.6 + 0.12 * i as f32) + (fx / wf * 9.0 + i as f32).sin() * hf * 0.02;
                let cov = (fy - edge + 0.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    c[k] = lerp(c[k], band[k], cov);
                }
            }
            for (dc, cx, cy, r) in &discs {
                let cov = (r - ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    c[k] = lerp(c[k], dc[k], cov);
                }
            }
            // A few 1.5 px diagonal strokes.
            let s = ((fx - fy * 1.7) % (wf * 0.31 + 1.0)).abs();
            if s < 1.5 && fy > hf * 0.3 {
                c = [20.0, 20.0, 30.0];
            }
            let mut a = 255.0;
            if alpha {
                let dd = (fx * fx + fy * fy).sqrt() / (wf.min(hf) * 0.25);
                a = (dd * 255.0 - 128.0).clamp(0.0, 255.0);
            }
            let o = (y * w + x) * 4;
            img[o] = c[0].round() as u8;
            img[o + 1] = c[1].round() as u8;
            img[o + 2] = c[2].round() as u8;
            img[o + 3] = a as u8;
        }
    }
    img
}
