//! GIF89a encoding from RGBA8 frames (still or looping animation), plus a
//! small decoder used by tests and output checks.
//!
//! Palette: one global table shared by every frame. If the frames use at
//! most 256 distinct opaque colours (255 when transparency is needed) they
//! are stored exactly. Otherwise colours are binned into a 6-bit-per-channel
//! histogram over all frames, split by variance-minimising median cut in
//! Oklab, and refined with a few weighted k-means passes.
//!
//! Mapping: ordered dithering with a Bayer 8x8 matrix over Knoll-style
//! pattern plans (for each colour, 16 palette entries whose average is that
//! colour). Gradients do not band, the dither only appears where the palette
//! cannot hit a colour exactly (flat illustration colours stay clean), and a
//! pixel's index depends only on its colour and position, so still regions
//! do not flicker between frames as they would with error diffusion.
//!
//! Frames: opaque animations store only the rectangle that changed (dispose
//! "leave in place"), and inside it write pixels that did not change as the
//! transparent index ("keep what is there") whenever that compresses smaller,
//! so rain or sparkle spread over the whole picture stays cheap. Animations
//! with transparency store full frames with dispose "restore to background",
//! since GIF cannot turn a pixel back to transparent otherwise. Identical
//! consecutive frames are merged by adding their delays.

use std::collections::{HashMap, HashSet};

/// Pixels with alpha below this are transparent; the rest are opaque.
const ALPHA_CUTOFF: u8 = 128;
const DEFAULT_FPS: f64 = 10.0;
/// Browsers treat delays below 2 centiseconds as 10, so never write less.
const MIN_DELAY_CS: u32 = 2;

/// Standard 8x8 Bayer threshold matrix (values 0..63).
const BAYER8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Encodes RGBA8 frames (`w * h * 4` bytes each) as a GIF. More than one
/// frame makes an endlessly looping animation at `fps` frames per second;
/// delays are whole centiseconds with the rounding carried from frame to
/// frame, so the average rate stays right (rates above 50 fps cannot be
/// shown by browsers and play at 50). Missing input bytes read as
/// transparent; a side over GIF's 65535 limit is cropped.
pub fn encode_gif(w: u32, h: u32, frames: &[Vec<u8>], fps: f64) -> Vec<u8> {
    let (wu, hu) = (w.min(u16::MAX as u32) as usize, h.min(u16::MAX as u32) as usize);
    let npx = wu * hu;
    let blank = [Vec::new()];
    let cropped: Vec<Vec<u8>>;
    let frames: &[Vec<u8>] = if frames.is_empty() {
        &blank
    } else if wu < w as usize {
        // Re-pack rows at the cropped width so pixel i is (i % wu, i / wu).
        let stride = w as usize * 4;
        cropped = frames
            .iter()
            .map(|f| f.chunks(stride).take(hu).flat_map(|row| &row[..row.len().min(wu * 4)]).copied().collect())
            .collect();
        &cropped
    } else {
        frames
    };

    let transparent = frames.iter().any(|f| frame_pixels(f, npx).any(|p| p[3] < ALPHA_CUTOFF));
    let animated = frames.len() > 1;
    // Opaque animations also keep a transparent slot: inside a changed rectangle, pixels that
    // did not change are written as "keep what is there", which compresses to almost nothing.
    let keep_slot = transparent || animated;
    let cap = if keep_slot { 255 } else { 256 };
    let mut mapper = Mapper::new(frames, npx, cap);
    let trans_index = mapper.palette.len(); // only meaningful when `keep_slot`

    // Colour table: a power of two with room for the transparent slot.
    let used = mapper.palette.len() + keep_slot as usize;
    let table_bits = (usize::BITS - (used.max(2) - 1).leading_zeros()) as u8;
    let min_code = table_bits.max(2);

    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&(wu as u16).to_le_bytes());
    out.extend_from_slice(&(hu as u16).to_le_bytes());
    out.push(0x80 | 0x70 | (table_bits - 1)); // global table, 8-bit colour resolution
    out.push(if transparent { trans_index as u8 } else { 0 }); // background index
    out.push(0); // pixel aspect ratio: unspecified
    for i in 0..1usize << table_bits {
        out.extend_from_slice(&mapper.palette.get(i).copied().unwrap_or([0; 3]));
    }
    if animated {
        out.extend_from_slice(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x00\x00\x00"); // loop forever
    }
    // Frames with real transparency are disposed to background and drawn in full; opaque
    // frames stay on the canvas and later ones draw over them.
    let disposal: u8 = if transparent { 2 } else { 1 };
    let full_trans = if transparent { Some(trans_index as u8) } else { None };

    let delays = frame_delays(frames.len(), fps);
    let mut prev: Option<Vec<u8>> = None;
    let mut pending: Option<PendingFrame> = None;
    for (frame, &delay) in frames.iter().zip(&delays) {
        let idx = mapper.map_frame(frame, wu, hu, trans_index as u8);
        let rect = match &prev {
            None => Some((0, 0, wu, hu)),
            Some(p) if transparent => if *p == idx { None } else { Some((0, 0, wu, hu)) },
            Some(p) => changed_rect(p, &idx, wu, hu),
        };
        let Some((x, y, rw, rh)) = rect else {
            // Same picture again: show the previous frame for longer.
            if let Some(pf) = pending.as_mut() {
                if pf.delay + delay <= u16::MAX as u32 {
                    pf.delay += delay;
                    continue;
                }
            }
            // The delay would overflow u16: repeat the frame. Opaque frames
            // stay on the canvas, so one unchanged pixel is enough; frames
            // that are disposed to background must be drawn in full.
            if let Some(pf) = pending.take() {
                pf.write(&mut out, animated, disposal);
            }
            let rect = if transparent { (0, 0, wu, hu) } else { (0, 0, 1, 1) };
            let n = if transparent { idx.len() } else { 1.min(idx.len()) };
            pending = Some(PendingFrame { rect, lzw: lzw_encode(&idx[..n], min_code), delay, trans: full_trans });
            continue;
        };
        let mut sub = Vec::with_capacity(rw * rh);
        for row in y..y + rh {
            sub.extend_from_slice(&idx[row * wu + x..row * wu + x + rw]);
        }
        let mut lzw = lzw_encode(&sub, min_code);
        let mut trans = full_trans;
        if let (Some(p), false) = (&prev, transparent) {
            // The same rectangle with unchanged pixels as "keep": kept if it is smaller.
            let mut keep = Vec::with_capacity(rw * rh);
            for row in y..y + rh {
                let r = row * wu + x..row * wu + x + rw;
                keep.extend(idx[r.clone()].iter().zip(&p[r]).map(|(&n, &o)| if n == o { trans_index as u8 } else { n }));
            }
            let kept = lzw_encode(&keep, min_code);
            if kept.len() < lzw.len() {
                lzw = kept;
                trans = Some(trans_index as u8);
            }
        }
        if let Some(pf) = pending.take() {
            pf.write(&mut out, animated, disposal);
        }
        pending = Some(PendingFrame { rect: (x, y, rw, rh), lzw, delay, trans });
        prev = Some(idx);
    }
    if let Some(pf) = pending.take() {
        pf.write(&mut out, animated, disposal);
    }
    out.push(0x3B); // trailer
    out
}

/// A frame held back until we know whether the next one repeats it.
struct PendingFrame {
    rect: (usize, usize, usize, usize),
    lzw: Vec<u8>,
    delay: u32,
    /// The index that leaves the canvas as it is, if this frame uses one.
    trans: Option<u8>,
}

impl PendingFrame {
    fn write(&self, out: &mut Vec<u8>, animated: bool, disposal: u8) {
        if animated || self.trans.is_some() {
            out.extend_from_slice(&[0x21, 0xF9, 0x04, disposal << 2 | self.trans.is_some() as u8]);
            out.extend_from_slice(&(self.delay as u16).to_le_bytes());
            out.extend_from_slice(&[self.trans.unwrap_or(0), 0x00]);
        }
        let (x, y, w, h) = self.rect;
        out.push(0x2C);
        for v in [x, y, w, h] {
            out.extend_from_slice(&(v as u16).to_le_bytes());
        }
        out.push(0); // no local table, not interlaced
        out.extend_from_slice(&self.lzw);
    }
}

/// Per-frame delays in centiseconds, carrying the rounding forward.
fn frame_delays(n: usize, fps: f64) -> Vec<u32> {
    let fps = if fps.is_finite() && fps > 0.0 { fps } else { DEFAULT_FPS };
    let mut shown = 0f64;
    (0..n)
        .map(|i| {
            let target = ((i + 1) as f64 * 100.0 / fps).round();
            let d = (target - shown).clamp(MIN_DELAY_CS as f64, u16::MAX as f64) as u32;
            shown += d as f64;
            d
        })
        .collect()
}

/// The `npx` pixels of a frame; a short buffer is padded with transparent black.
fn frame_pixels(f: &[u8], npx: usize) -> impl Iterator<Item = [u8; 4]> + '_ {
    let have = (f.len() / 4).min(npx);
    f.chunks_exact(4)
        .take(have)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .chain(std::iter::repeat_n([0u8; 4], npx - have))
}

/// Bounding box of differing indices, or `None` when the frames are equal.
fn changed_rect(a: &[u8], b: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let row = |y: usize| y * w..(y + 1) * w;
    let top = (0..h).find(|&y| a[row(y)] != b[row(y)])?;
    let bottom = (top..h).rev().find(|&y| a[row(y)] != b[row(y)])?;
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let (ra, rb) = (&a[row(y)], &b[row(y)]);
        if let Some(x) = (0..left).find(|&x| ra[x] != rb[x]) {
            left = x;
        }
        if let Some(x) = (right..w).rev().find(|&x| ra[x] != rb[x]) {
            right = x + 1;
        }
    }
    Some((left, top, right - left, bottom - top + 1))
}

// ---------------------------------------------------------------------------
// Colour space
// ---------------------------------------------------------------------------

/// sRGB byte to linear light.
fn linear_table() -> [f32; 256] {
    std::array::from_fn(|i| {
        let c = i as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// Oklab of an sRGB colour (channels may be fractional, 0..=255).
fn oklab(lin: &[f32; 256], rgb: [f32; 3]) -> [f32; 3] {
    // Interpolate the table so fractional means stay smooth.
    let to_lin = |v: f32| {
        let v = v.clamp(0.0, 255.0);
        let i = (v as usize).min(254);
        let t = v - i as f32;
        lin[i] + (lin[i + 1] - lin[i]) * t
    };
    let (r, g, b) = (to_lin(rgb[0]), to_lin(rgb[1]), to_lin(rgb[2]));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_8 * m - 0.808_675_77 * s,
    ]
}

#[inline]
fn dist2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let (d0, d1, d2) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    d0 * d0 + d1 * d1 + d2 * d2
}

fn nearest(palette_lab: &[[f32; 3]], c: &[f32; 3]) -> usize {
    let mut best = (f32::INFINITY, 0);
    for (i, p) in palette_lab.iter().enumerate() {
        let d = dist2(p, c);
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

/// One occupied histogram cell.
#[derive(Clone)]
struct Bin {
    count: f64,
    sum: [f64; 3],
    lab: [f32; 3],
    /// Per-channel range of the exact colours in the cell.
    lo: [u8; 3],
    hi: [u8; 3],
}

/// The global palette and how to map pixels onto it.
struct Mapper {
    palette: Vec<[u8; 3]>,
    /// Some when the palette holds every colour exactly: then no dithering.
    exact: Option<HashMap<u32, u8>>,
    lab: Vec<[f32; 3]>,
    lin: [f32; 256],
    /// Palette indices ranked by lightness, for ordering dither plans.
    rank: Vec<u8>,
    /// Nearest entry per 7-bit-per-channel colour cell (u16::MAX = unknown),
    /// shared by all frames.
    lut: Vec<u16>,
    /// Direct-mapped cache of dither plans keyed by exact colour.
    plan_keys: Vec<u32>,
    plans: Vec<[u8; PLAN]>,
}

/// Candidates per dither plan; the Bayer threshold picks one of them.
const PLAN: usize = 16;
const PLAN_CACHE: usize = 1 << 16;

impl Mapper {
    fn new(frames: &[Vec<u8>], npx: usize, cap: usize) -> Mapper {
        let lin = linear_table();
        let exact_colors = distinct_colors(frames, npx, cap);
        let palette: Vec<[u8; 3]> = match &exact_colors {
            Some(colors) => colors.iter().map(|&c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]).collect(),
            None => quantize(frames, npx, cap, &lin),
        };
        let exact = exact_colors.map(|colors| colors.iter().enumerate().map(|(i, &c)| (c, i as u8)).collect());
        let lab: Vec<[f32; 3]> = palette.iter().map(|p| oklab(&lin, p.map(|v| v as f32))).collect();
        let mut order: Vec<usize> = (0..palette.len()).collect();
        order.sort_by(|&a, &b| lab[a][0].total_cmp(&lab[b][0]).then(a.cmp(&b)));
        let mut rank = vec![0u8; palette.len()];
        for (r, &i) in order.iter().enumerate() {
            rank[i] = r as u8;
        }
        Mapper {
            palette,
            exact,
            lab,
            lin,
            rank,
            lut: Vec::new(),
            plan_keys: Vec::new(),
            plans: Vec::new(),
        }
    }

    /// Nearest palette entry (in Oklab) to an sRGB colour, via the cell LUT.
    fn nearest_cached(&mut self, c: [f32; 3]) -> u8 {
        if self.lut.is_empty() {
            self.lut = vec![u16::MAX; 1 << 21];
        }
        let q = c.map(|v| (v.round().clamp(0.0, 255.0) as usize) >> 1);
        let key = q[0] << 14 | q[1] << 7 | q[2];
        if self.lut[key] == u16::MAX {
            let centre = q.map(|v| v as f32 * 2.0 + 0.5);
            self.lut[key] = nearest(&self.lab, &oklab(&self.lin, centre)) as u16;
        }
        self.lut[key] as u8
    }

    /// Knoll-style pattern dither plan for colour `c`: PLAN palette entries
    /// whose average approximates `c`, chosen by repeatedly picking the entry
    /// nearest to `c` plus the error accumulated so far, then sorted by
    /// lightness so the Bayer matrix spreads them evenly. A colour that is
    /// in the palette gets a plan of only itself, so flat areas stay flat.
    fn plan(&mut self, c: [u8; 3]) -> [u8; PLAN] {
        if self.plan_keys.is_empty() {
            self.plan_keys = vec![u32::MAX; PLAN_CACHE];
            self.plans = vec![[0; PLAN]; PLAN_CACHE];
        }
        let key = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
        let slot = (key.wrapping_mul(0x9E37_79B1) >> 16) as usize;
        if self.plan_keys[slot] == key {
            return self.plans[slot];
        }
        let goal = c.map(|v| v as f32);
        let mut plan = [0u8; PLAN];
        let first = self.nearest_cached(goal);
        let p = self.palette[first as usize];
        if (0..3).all(|k| p[k].abs_diff(c[k]) <= 1) {
            // Already (within rounding of) a palette colour: no dither.
            plan = [first; PLAN];
        } else {
            let mut err = [0f32; 3];
            for entry in plan.iter_mut() {
                let attempt =
                    [0, 1, 2].map(|k| goal[k] + (err[k] * DITHER_STRENGTH).clamp(-DITHER_REACH, DITHER_REACH));
                let i = self.nearest_cached(attempt);
                *entry = i;
                let p = self.palette[i as usize];
                for k in 0..3 {
                    err[k] += goal[k] - p[k] as f32;
                }
            }
            let rank = &self.rank;
            plan.sort_by_key(|&i| rank[i as usize]);
        }
        self.plan_keys[slot] = key;
        self.plans[slot] = plan;
        plan
    }

    /// Palette indices for one frame (transparent pixels get `trans`).
    fn map_frame(&mut self, frame: &[u8], w: usize, h: usize, trans: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(w * h);
        if let Some(exact) = &self.exact {
            for p in frame_pixels(frame, w * h) {
                let i = if p[3] < ALPHA_CUTOFF {
                    trans
                } else {
                    exact.get(&rgb_key(p)).copied().unwrap_or(0)
                };
                out.push(i);
            }
            return out;
        }
        let mut last: Option<([u8; 3], [u8; PLAN])> = None;
        for (i, p) in frame_pixels(frame, w * h).enumerate() {
            if p[3] < ALPHA_CUTOFF {
                out.push(trans);
                continue;
            }
            let c = [p[0], p[1], p[2]];
            let plan = match last {
                Some((lc, plan)) if lc == c => plan,
                _ => {
                    let plan = self.plan(c);
                    last = Some((c, plan));
                    plan
                }
            };
            let t = BAYER8[(i / w) % 8][(i % w) % 8] as usize;
            out.push(plan[t * PLAN / 64]);
        }
        out
    }
}

/// How much of the accumulated error each dither step corrects (1.0 is a
/// full error-cancelling mix). Slightly below 1 trades a little accuracy in
/// the average for less noise.
const DITHER_STRENGTH: f32 = 0.85;
/// Largest shift (sRGB levels per channel) a dither step may aim away from
/// the true colour. Keeps the dither low-noise: a colour far from every
/// palette entry mixes only its nearby entries instead of distant ones.
const DITHER_REACH: f32 = 16.0;

#[inline]
fn rgb_key(p: [u8; 4]) -> u32 {
    (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32
}

/// All distinct opaque colours, sorted, or `None` if there are more than `cap`.
fn distinct_colors(frames: &[Vec<u8>], npx: usize, cap: usize) -> Option<Vec<u32>> {
    let mut set = HashSet::new();
    let mut last = u32::MAX;
    for f in frames {
        for p in frame_pixels(f, npx) {
            if p[3] < ALPHA_CUTOFF {
                continue;
            }
            let c = rgb_key(p);
            if c != last {
                last = c;
                if set.insert(c) && set.len() > cap {
                    return None;
                }
            }
        }
    }
    let mut v: Vec<u32> = set.into_iter().collect();
    v.sort_unstable();
    if v.is_empty() {
        v.push(0); // fully transparent input still needs one real colour
    }
    Some(v)
}

/// Builds at most `cap` colours for the opaque pixels of all frames.
fn quantize(frames: &[Vec<u8>], npx: usize, cap: usize, lin: &[f32; 256]) -> Vec<[u8; 3]> {
    // 6-bit histogram with exact sums, so cell means are true colour means.
    const CELLS: usize = 1 << 18;
    let mut count = vec![0u64; CELLS];
    let mut sums = vec![[0u64; 3]; CELLS];
    let mut lo = vec![[255u8; 3]; CELLS];
    let mut hi = vec![[0u8; 3]; CELLS];
    let mut add = |p: [u8; 4], n: u64| {
        let k = (p[0] as usize >> 2) << 12 | (p[1] as usize >> 2) << 6 | p[2] as usize >> 2;
        count[k] += n;
        for c in 0..3 {
            sums[k][c] += p[c] as u64 * n;
            lo[k][c] = lo[k][c].min(p[c]);
            hi[k][c] = hi[k][c].max(p[c]);
        }
    };
    for f in frames {
        // Runs of equal pixels are counted in one step.
        let mut run: Option<([u8; 4], u64)> = None;
        for p in frame_pixels(f, npx).filter(|p| p[3] >= ALPHA_CUTOFF) {
            match &mut run {
                Some((q, n)) if q[..3] == p[..3] => *n += 1,
                _ => {
                    if let Some((q, n)) = run.take() {
                        add(q, n);
                    }
                    run = Some((p, 1));
                }
            }
        }
        if let Some((q, n)) = run {
            add(q, n);
        }
    }
    let bins: Vec<Bin> = (0..CELLS)
        .filter(|&k| count[k] > 0)
        .map(|k| {
            let n = count[k] as f64;
            let sum = sums[k].map(|s| s as f64);
            let lab = oklab(lin, sum.map(|s| (s / n) as f32));
            Bin { count: n, sum, lab, lo: lo[k], hi: hi[k] }
        })
        .collect();

    let boxes = median_cut(&bins, cap);
    let palette = kmeans(&bins, boxes);
    if palette.is_empty() {
        vec![[0; 3]]
    } else {
        palette
    }
}

/// Weighted sums of a set of bins, for variance computations.
#[derive(Clone, Copy, Default)]
struct Moments {
    w: f64,
    s: [f64; 3],
    s2: f64,
}

impl Moments {
    fn add(&mut self, b: &Bin) {
        self.w += b.count;
        for c in 0..3 {
            let v = b.lab[c] as f64;
            self.s[c] += b.count * v;
            self.s2 += b.count * v * v;
        }
    }
    /// Sum of squared distances to the mean.
    fn sse(&self) -> f64 {
        if self.w <= 0.0 {
            return 0.0;
        }
        (self.s2 - (self.s[0] * self.s[0] + self.s[1] * self.s[1] + self.s[2] * self.s[2]) / self.w).max(0.0)
    }
}

/// Splits the bins into at most `cap` boxes, always splitting the box with
/// the largest squared error, along its widest axis, at the cut that
/// minimises the summed error of the two halves.
fn median_cut(bins: &[Bin], cap: usize) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..bins.len()).collect();
    let sse_of = |set: &[usize]| {
        let mut m = Moments::default();
        set.iter().for_each(|&i| m.add(&bins[i]));
        m.sse()
    };
    let mut boxes = vec![(sse_of(&all), all)];
    while boxes.len() < cap {
        let Some(pick) = (0..boxes.len())
            .filter(|&i| boxes[i].1.len() > 1 && boxes[i].0 > 0.0)
            .max_by(|&a, &b| boxes[a].0.total_cmp(&boxes[b].0))
        else {
            break;
        };
        let (_, mut set) = boxes.swap_remove(pick);
        // Widest axis by weighted variance.
        let mut m = Moments::default();
        let mut sq = [0f64; 3];
        for &i in &set {
            m.add(&bins[i]);
            for c in 0..3 {
                sq[c] += bins[i].count * (bins[i].lab[c] as f64).powi(2);
            }
        }
        let var = |c: usize| sq[c] - m.s[c] * m.s[c] / m.w;
        let axis = (0..3).max_by(|&a, &b| var(a).total_cmp(&var(b))).unwrap_or(0);
        set.sort_by(|&a, &b| bins[a].lab[axis].total_cmp(&bins[b].lab[axis]).then(a.cmp(&b)));
        // Best cut: prefix moments against the total.
        let mut left = Moments::default();
        let mut best = (f64::INFINITY, 1);
        for (k, &i) in set.iter().enumerate().take(set.len() - 1) {
            left.add(&bins[i]);
            let right = Moments { w: m.w - left.w, s: [0, 1, 2].map(|c| m.s[c] - left.s[c]), s2: m.s2 - left.s2 };
            let e = left.sse() + right.sse();
            if e < best.0 {
                best = (e, k + 1);
            }
        }
        let tail = set.split_off(best.1);
        boxes.push((sse_of(&set), set));
        boxes.push((sse_of(&tail), tail));
    }
    boxes.into_iter().map(|(_, s)| s).collect()
}

/// Refines the box means with weighted k-means in Oklab, then returns one
/// sRGB colour per non-empty cluster (see the comments on the final step).
fn kmeans(bins: &[Bin], boxes: Vec<Vec<usize>>) -> Vec<[u8; 3]> {
    let mut centres: Vec<[f32; 3]> = boxes
        .iter()
        .filter(|b| !b.is_empty())
        .map(|set| {
            let mut m = Moments::default();
            set.iter().for_each(|&i| m.add(&bins[i]));
            [0, 1, 2].map(|c| (m.s[c] / m.w) as f32)
        })
        .collect();
    // Bound the work to roughly 1e8 distance evaluations.
    let iters = (100_000_000 / (bins.len() * centres.len()).max(1)).clamp(1, 6);
    let assign_all = |centres: &[[f32; 3]]| -> Vec<usize> {
        bins.iter().map(|b| nearest(centres, &b.lab)).collect()
    };
    for _ in 0..iters {
        let mut acc = vec![Moments::default(); centres.len()];
        for (a, b) in assign_all(&centres).into_iter().zip(bins) {
            acc[a].add(b);
        }
        for (c, m) in centres.iter_mut().zip(&acc) {
            if m.w > 0.0 {
                *c = [0, 1, 2].map(|k| (m.s[k] / m.w) as f32);
            }
        }
    }
    // Final clusters: mean colour, per-channel range and heaviest bin.
    struct Cluster {
        sum: [f64; 3],
        n: f64,
        lo: [u8; 3],
        hi: [u8; 3],
        top: Option<usize>,
    }
    let mut cl: Vec<Cluster> = centres
        .iter()
        .map(|_| Cluster { sum: [0.0; 3], n: 0.0, lo: [255; 3], hi: [0; 3], top: None })
        .collect();
    let (mut glo, mut ghi) = ([255u8; 3], [0u8; 3]);
    for (i, (a, b)) in assign_all(&centres).into_iter().zip(bins).enumerate() {
        let k = &mut cl[a];
        for c in 0..3 {
            k.sum[c] += b.sum[c];
            k.lo[c] = k.lo[c].min(b.lo[c]);
            k.hi[c] = k.hi[c].max(b.hi[c]);
            glo[c] = glo[c].min(b.lo[c]);
            ghi[c] = ghi[c].max(b.hi[c]);
        }
        k.n += b.count;
        if k.top.is_none_or(|t| bins[t].count < b.count) {
            k.top = Some(i);
        }
    }
    cl.into_iter()
        .filter(|k| k.n > 0.0)
        .map(|k| {
            // A flat colour that dominates its cluster is kept exactly, so
            // flat areas of an illustration map to one index, undithered.
            if let Some(t) = k.top.map(|t| &bins[t]) {
                if t.lo == t.hi && t.count * 2.5 >= k.n {
                    return t.lo;
                }
            }
            // Ordered dithering only reproduces colours inside the palette's
            // hull, and cluster means sit inside the gamut by half a cluster.
            // A cluster reaching the gamut's edge in a channel is therefore
            // moved halfway to that edge, so black, white and saturated ends
            // of ramps stay reachable.
            [0, 1, 2].map(|c| {
                let mut v = k.sum[c] / k.n;
                if k.lo[c] == glo[c] {
                    v = (v + k.lo[c] as f64) / 2.0;
                } else if k.hi[c] == ghi[c] {
                    v = (v + k.hi[c] as f64) / 2.0;
                }
                v.round().clamp(0.0, 255.0) as u8
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// LZW
// ---------------------------------------------------------------------------

/// GIF LZW: returns the minimum-code-size byte, the data sub-blocks and the
/// block terminator. Codes grow from `min + 1` to 12 bits; when the table
/// would reach code 4095 a clear code resets it (giflib's convention, which
/// every decoder accepts).
fn lzw_encode(indices: &[u8], min: u8) -> Vec<u8> {
    const HBITS: u32 = 13;
    let clear = 1u32 << min;
    let eoi = clear + 1;
    let mut size = min as u32 + 1;
    let mut next = eoi + 1;
    // Open-addressed table of (prefix << 8 | byte) + 1 -> code; 0 = empty.
    let mut keys = vec![0u32; 1 << HBITS];
    let mut vals = vec![0u16; 1 << HBITS];
    let slot = |key: u32| (key.wrapping_mul(0x9E37_79B1) >> (32 - HBITS)) as usize;

    let mut bits = BitPacker::default();
    bits.put(clear, size);
    let Some((&first, rest)) = indices.split_first() else {
        bits.put(eoi, size);
        return bits.finish(min);
    };
    let mut prefix = first as u32;
    for &k in rest {
        let key = (prefix << 8 | k as u32) + 1;
        let mut s = slot(key);
        let mut found = None;
        while keys[s] != 0 {
            if keys[s] == key {
                found = Some(vals[s] as u32);
                break;
            }
            s = (s + 1) & ((1 << HBITS) - 1);
        }
        if let Some(code) = found {
            prefix = code;
            continue;
        }
        bits.put(prefix, size);
        if next == 4095 {
            bits.put(clear, size);
            keys.fill(0);
            size = min as u32 + 1;
            next = eoi + 1;
        } else {
            // The decoder widens its codes once it has filled the current
            // size; `next` is the entry it will add after reading `prefix`.
            if next >= 1 << size {
                size += 1;
            }
            keys[s] = key;
            vals[s] = next as u16;
            next += 1;
        }
        prefix = k as u32;
    }
    bits.put(prefix, size);
    if next >= 1 << size && size < 12 {
        size += 1;
    }
    bits.put(eoi, size);
    bits.finish(min)
}

#[derive(Default)]
struct BitPacker {
    bytes: Vec<u8>,
    buf: u32,
    n: u32,
}

impl BitPacker {
    fn put(&mut self, code: u32, size: u32) {
        self.buf |= code << self.n;
        self.n += size;
        while self.n >= 8 {
            self.bytes.push(self.buf as u8);
            self.buf >>= 8;
            self.n -= 8;
        }
    }

    fn finish(mut self, min: u8) -> Vec<u8> {
        if self.n > 0 {
            self.bytes.push(self.buf as u8);
        }
        let mut out = Vec::with_capacity(self.bytes.len() + self.bytes.len() / 255 + 3);
        out.push(min);
        for chunk in self.bytes.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0);
        out
    }
}

// ---------------------------------------------------------------------------
// Decoding (for tests and checks)
// ---------------------------------------------------------------------------

/// Decodes the first image of a GIF onto a transparent canvas of the
/// logical screen size. Returns `Err` on malformed input.
pub fn decode_gif_first_frame(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h, mut frames) = decode_gif(bytes, 1)?;
    Ok((w, h, frames.swap_remove(0).0))
}

/// Decodes every frame as a viewer would show it (composited, with disposal
/// methods 1-3 applied), each with its delay in centiseconds.
pub fn decode_gif_frames(bytes: &[u8]) -> Result<(u32, u32, Vec<(Vec<u8>, u16)>), String> {
    decode_gif(bytes, usize::MAX)
}

/// Graphic Control Extension state for the next image.
#[derive(Clone, Copy, Default)]
struct Control {
    trans: Option<u8>,
    disposal: u8,
    delay: u16,
}

fn decode_gif(bytes: &[u8], max_frames: usize) -> Result<(u32, u32, Vec<(Vec<u8>, u16)>), String> {
    let mut r = Reader { b: bytes, pos: 0 };
    let sig = r.take(6)?;
    if sig != b"GIF87a" && sig != b"GIF89a" {
        return Err("gif: bad signature".into());
    }
    let (w, h) = (r.u16()? as usize, r.u16()? as usize);
    if w * h > 100_000_000 {
        return Err("gif: image too large".into());
    }
    let flags = r.byte()?;
    r.take(2)?; // background index, aspect ratio
    let global = if flags & 0x80 != 0 { r.take(3 << ((flags & 7) + 1))?.to_vec() } else { Vec::new() };
    let mut canvas = vec![0u8; w * h * 4];
    let mut frames = Vec::new();
    let mut ctl = Control::default();
    loop {
        match r.byte()? {
            0x21 => {
                let label = r.byte()?;
                let mut first = true;
                loop {
                    let n = r.byte()? as usize;
                    if n == 0 {
                        break;
                    }
                    let b = r.take(n)?;
                    if label == 0xF9 && first && n >= 4 {
                        ctl = Control {
                            trans: if b[0] & 1 != 0 { Some(b[3]) } else { None },
                            disposal: (b[0] >> 2) & 7,
                            delay: u16::from_le_bytes([b[1], b[2]]),
                        };
                    }
                    first = false;
                }
            }
            0x2C => {
                let (x, y, iw, ih) = (r.u16()? as usize, r.u16()? as usize, r.u16()? as usize, r.u16()? as usize);
                let f = r.byte()?;
                let local = if f & 0x80 != 0 { Some(r.take(3 << ((f & 7) + 1))?.to_vec()) } else { None };
                let table = local.as_deref().unwrap_or(&global);
                let min = r.byte()?;
                let mut data = Vec::new();
                loop {
                    let n = r.byte()? as usize;
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(r.take(n)?);
                }
                let idx = lzw_decode(&data, min, iw * ih)?;
                let rows: Vec<usize> = if f & 0x40 != 0 {
                    [(0, 8), (4, 8), (2, 4), (1, 2)].iter().flat_map(|&(s, st)| (s..ih).step_by(st)).collect()
                } else {
                    (0..ih).collect()
                };
                let saved = if ctl.disposal == 3 { Some(canvas.clone()) } else { None };
                for (src_row, &row) in rows.iter().enumerate() {
                    for col in 0..iw {
                        let (cx, cy) = (x + col, y + row);
                        let i = idx[src_row * iw + col];
                        if cx >= w || cy >= h || ctl.trans == Some(i) {
                            continue;
                        }
                        let c = table.get(i as usize * 3..i as usize * 3 + 3).unwrap_or(&[0, 0, 0]);
                        let d = (cy * w + cx) * 4;
                        canvas[d..d + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
                frames.push((canvas.clone(), ctl.delay));
                if frames.len() >= max_frames {
                    return Ok((w as u32, h as u32, frames));
                }
                match (ctl.disposal, saved) {
                    (3, Some(s)) => canvas = s,
                    (2, _) => {
                        for cy in y..(y + ih).min(h) {
                            for cx in x..(x + iw).min(w) {
                                canvas[(cy * w + cx) * 4..(cy * w + cx) * 4 + 4].fill(0);
                            }
                        }
                    }
                    _ => {}
                }
                ctl = Control::default();
            }
            0x3B if frames.is_empty() => return Err("gif: no image".into()),
            0x3B => return Ok((w as u32, h as u32, frames)),
            _ => return Err("gif: unexpected block".into()),
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.pos..self.pos + n).ok_or("gif: truncated")?;
        self.pos += n;
        Ok(s)
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
}

/// Decodes exactly `count` indices (extra codes are ignored).
fn lzw_decode(data: &[u8], min: u8, count: usize) -> Result<Vec<u8>, String> {
    if !(2..=11).contains(&min) {
        return Err("gif: bad LZW code size".into());
    }
    let clear = 1usize << min;
    let eoi = clear + 1;
    let mut prefix = [0u16; 4096];
    let mut suffix = [0u8; 4096];
    let mut first = [0u8; 4096];
    for i in 0..clear {
        suffix[i] = i as u8;
        first[i] = i as u8;
    }
    let (mut size, mut next, mut prev): (u32, usize, Option<usize>) = (min as u32 + 1, eoi + 1, None);
    let (mut buf, mut nbits, mut pos) = (0u32, 0u32, 0usize);
    let mut out = Vec::with_capacity(count);
    let mut stack = Vec::new();
    while out.len() < count {
        while nbits < size {
            let b = *data.get(pos).ok_or("gif: LZW data ends early")?;
            buf |= (b as u32) << nbits;
            nbits += 8;
            pos += 1;
        }
        let code = (buf & ((1 << size) - 1)) as usize;
        buf >>= size;
        nbits -= size;
        if code == clear {
            size = min as u32 + 1;
            next = eoi + 1;
            prev = None;
            continue;
        }
        if code == eoi {
            return Err("gif: LZW data ends early".into());
        }
        let Some(p) = prev else {
            if code >= clear {
                return Err("gif: bad first LZW code".into());
            }
            out.push(code as u8);
            prev = Some(code);
            continue;
        };
        // Expand the code (or, for the KwKwK case, the previous string plus
        // its own first byte).
        let (start, tail) = match code.cmp(&next) {
            std::cmp::Ordering::Less => (code, None),
            std::cmp::Ordering::Equal => (p, Some(first[p])),
            std::cmp::Ordering::Greater => return Err("gif: bad LZW code".into()),
        };
        stack.clear();
        let mut c = start;
        while c >= clear {
            stack.push(suffix[c]);
            c = prefix[c] as usize;
        }
        stack.push(c as u8);
        out.extend(stack.iter().rev());
        out.extend(tail);
        if next < 4096 {
            prefix[next] = p as u16;
            suffix[next] = first[start];
            first[next] = first[p];
            next += 1;
            if next == 1 << size && size < 12 {
                size += 1;
            }
        }
        prev = Some(code);
    }
    out.truncate(count);
    Ok(out)
}
