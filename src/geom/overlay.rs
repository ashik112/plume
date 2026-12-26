//! Exact polygon booleans by overlay.
//!
//! Every input edge is snapped to an integer grid (about 2^26 steps across the whole input) and
//! split wherever it meets another edge, until no two edges cross or touch except at shared
//! endpoints (iterated snap rounding). Coincident edges are merged, keeping a signed count per
//! operand. Each remaining edge then learns the winding number of every operand on both of its
//! sides, by one exact integer ray cast; the fill rule and the operation decide whether each side
//! is inside the result, and an edge with inside on exactly one side is kept, turned so the
//! inside is on its left. The kept edges are finally linked into loops.
//!
//! All the predicates are exact (i128), so touching, overlapping and coincident inputs, the cases
//! that break floating-point clippers, come out right: two boxes sharing an edge union into one
//! contour, a cut that only grazes a face removes nothing, and so on.

use super::{signed_area, v2, Contour, Rect, Region, V2};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    Difference,
    Intersection,
    Xor,
}

type P = (i64, i64);

/// Maps between user coordinates and the doubled integer grid (doubled so that the midpoint of
/// any grid edge is itself a grid point).
struct Grid {
    c: V2,
    s: f64,
}

impl Grid {
    fn new(contours: &[&[Contour]]) -> Grid {
        let mut lo = v2(f64::INFINITY, f64::INFINITY);
        let mut hi = v2(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for set in contours {
            for c in set.iter() {
                for p in c {
                    if p.is_finite() {
                        lo = v2(lo.x.min(p.x), lo.y.min(p.y));
                        hi = v2(hi.x.max(p.x), hi.y.max(p.y));
                    }
                }
            }
        }
        if !(lo.x <= hi.x) {
            return Grid { c: v2(0.0, 0.0), s: 1.0 };
        }
        // Centre on a round number so that shapes at round coordinates snap exactly.
        let c = v2(((lo.x + hi.x) / 2.0).round(), ((lo.y + hi.y) / 2.0).round());
        let ext = (hi.x - c.x).abs().max((lo.x - c.x).abs()).max((hi.y - c.y).abs()).max((lo.y - c.y).abs());
        // A power of two keeps grid coordinates exact in f64 both ways.
        let mut s = 1.0f64;
        if ext > 0.0 {
            let e = ((1u64 << 26) as f64 / ext).log2().floor();
            s = 2f64.powf(e.clamp(-60.0, 60.0));
        }
        Grid { c, s }
    }
    fn to_grid(&self, p: V2) -> P {
        (((p.x - self.c.x) * self.s).round() as i64 * 2, ((p.y - self.c.y) * self.s).round() as i64 * 2)
    }
    fn from_grid(&self, p: P) -> V2 {
        v2(p.0 as f64 / 2.0 / self.s + self.c.x, p.1 as f64 / 2.0 / self.s + self.c.y)
    }
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    a: P,
    b: P,
    w: [i32; 2],
}

fn orient(a: P, b: P, c: P) -> i128 {
    (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128
}

/// For `p` collinear with a-b: whether it lies strictly between them.
fn strictly_between(a: P, b: P, p: P) -> bool {
    if a.0 != b.0 {
        a.0.min(b.0) < p.0 && p.0 < a.0.max(b.0)
    } else {
        a.1.min(b.1) < p.1 && p.1 < a.1.max(b.1)
    }
}

/// n / d rounded to the nearest integer, halves away from zero; the result is a grid coordinate,
/// made even so it stays on the doubled grid.
fn round_div_even(n: i128, d: i128) -> i64 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    // Round n/(2d) and double it: the doubled grid only holds even coordinates.
    let q = if n >= 0 { (n + d) / (2 * d) } else { -((-n + d) / (2 * d)) };
    (q * 2) as i64
}

fn bounds(s: &Seg) -> (i64, i64, i64, i64) {
    (s.a.0.min(s.b.0), s.a.0.max(s.b.0), s.a.1.min(s.b.1), s.a.1.max(s.b.1))
}

/// From this many segments on, `box_pairs` buckets the boxes on a grid instead of sweeping.
const GRID_PAIRS_MIN: usize = 4096;

/// Calls `f(i, j)` for every pair of segments whose boxes touch, each pair once, with `i` the
/// later of the two in order of left edge, until `f` returns false.
///
/// Few segments are swept over x. Many are first bucketed on a grid of cells about the size of
/// an average segment, and only segments sharing a cell are compared: a sweep compares each
/// segment with everything in its vertical strip, and a strip crowded with thousands of tiny
/// segments (the stroke of a finely wobbled outline) made that all against all. Both give the same
/// pairs in the same orientation, so the overlay comes out the same.
fn box_pairs(segs: &[Seg], mut f: impl FnMut(usize, usize) -> bool) {
    let bb: Vec<(i64, i64, i64, i64)> = segs.iter().map(bounds).collect();
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_unstable_by_key(|&i| bb[i].0);
    if segs.len() < GRID_PAIRS_MIN {
        let mut active: Vec<usize> = Vec::new();
        for &i in &order {
            let (x0, _, y0, y1) = bb[i];
            active.retain(|&j| bb[j].1 >= x0);
            for &j in &active {
                if bb[j].3 >= y0 && bb[j].2 <= y1 && !f(i, j) {
                    return;
                }
            }
            active.push(i);
        }
        return;
    }
    let mut rank = vec![0u32; segs.len()];
    for (r, &i) in order.iter().enumerate() {
        rank[i] = r as u32;
    }
    let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
    let mut ext_sum = 0.0f64;
    for b in &bb {
        lo = (lo.0.min(b.0), lo.1.min(b.2));
        hi = (hi.0.max(b.1), hi.1.max(b.3));
        ext_sum += (b.1 - b.0).max(b.3 - b.2) as f64;
    }
    let n = segs.len() as i64;
    let span = (hi.0 - lo.0).max(hi.1 - lo.1).max(1);
    // Cells about as big as an average segment (at most 4096 to a side), grown until the boxes
    // cover no more than 8 cells each on average.
    let mut cs = ((ext_sum / n as f64).ceil() as i64).max(span / 4096 + 1).max(1);
    let cells = |b: &(i64, i64, i64, i64), cs: i64| ((b.1 - lo.0) / cs - (b.0 - lo.0) / cs + 1) * ((b.3 - lo.1) / cs - (b.2 - lo.1) / cs + 1);
    while cs < span && bb.iter().map(|b| cells(b, cs)).sum::<i64>() > 8 * n {
        cs *= 2;
    }
    let nx = ((hi.0 - lo.0) / cs + 1) as u64;
    let mut entries: Vec<(u64, u32)> = Vec::with_capacity(bb.iter().map(|b| cells(b, cs)).sum::<i64>() as usize);
    for (i, b) in bb.iter().enumerate() {
        for cy in (b.2 - lo.1) / cs..=(b.3 - lo.1) / cs {
            for cx in (b.0 - lo.0) / cs..=(b.1 - lo.0) / cs {
                entries.push((cy as u64 * nx + cx as u64, i as u32));
            }
        }
    }
    entries.sort_unstable();
    let mut s = 0;
    while s < entries.len() {
        let key = entries[s].0;
        let mut e = s + 1;
        while e < entries.len() && entries[e].0 == key {
            e += 1;
        }
        let (cx, cy) = ((key % nx) as i64, (key / nx) as i64);
        for a in s + 1..e {
            let i = entries[a].1 as usize;
            let bi = bb[i];
            for c in s..a {
                let j = entries[c].1 as usize;
                let bj = bb[j];
                if bi.0 > bj.1 || bj.0 > bi.1 || bi.2 > bj.3 || bj.2 > bi.3 {
                    continue;
                }
                // Each pair once: in the cell that holds the low corner of the boxes' overlap,
                // which both boxes cover.
                if (bi.0.max(bj.0) - lo.0) / cs != cx || (bi.2.max(bj.2) - lo.1) / cs != cy {
                    continue;
                }
                let (i, j) = if rank[i] > rank[j] { (i, j) } else { (j, i) };
                if !f(i, j) {
                    return;
                }
            }
        }
        s = e;
    }
}

/// Many lists in one block of memory: list i is `items[starts[i]..starts[i + 1]]`, in the order given.
struct Lists<T> {
    starts: Vec<u32>,
    items: Vec<T>,
}

impl<T: Copy> Lists<T> {
    /// `n` lists filled from (list, item) pairs.
    fn new(n: usize, pairs: impl Iterator<Item = (usize, T)> + Clone) -> Lists<T> {
        let mut starts = vec![0u32; n + 1];
        for (i, _) in pairs.clone() {
            starts[i + 1] += 1;
        }
        for i in 0..n {
            starts[i + 1] += starts[i];
        }
        let mut items = Vec::new();
        if let Some((_, first)) = pairs.clone().next() {
            items = vec![first; starts[n] as usize];
            let mut at = starts.clone();
            for (i, x) in pairs {
                items[at[i] as usize] = x;
                at[i] += 1;
            }
        }
        Lists { starts, items }
    }
    fn get(&self, i: usize) -> &[T] {
        &self.items[self.starts[i] as usize..self.starts[i + 1] as usize]
    }
}

/// Snap rounding (Hobby; Guibas and Marimont): every endpoint and every crossing, rounded to the
/// grid, is a hot pixel (a 2 x 2 square of the doubled grid round an even point), and every
/// segment is rerouted through the centres of all the hot pixels it touches, in order. The
/// result has no proper crossings, so one pass suffices; what remains (a vertex lying on an edge,
/// overlapping collinear edges) is cut exactly by `split_all`, which adds no new points.
fn snap_round(segs: Vec<Seg>, most: usize) -> Option<Vec<Seg>> {
    let mut hot: Vec<P> = Vec::with_capacity(segs.len() * 2);
    for s in &segs {
        hot.push(s.a);
        hot.push(s.b);
    }
    let most = hot.len().saturating_add(most);
    box_pairs(&segs, |i, j| {
        let (a, b, c, d) = (segs[i].a, segs[i].b, segs[j].a, segs[j].b);
        let d1 = orient(a, b, c);
        let d2 = orient(a, b, d);
        let d3 = orient(c, d, a);
        let d4 = orient(c, d, b);
        if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
            let den = d1 - d2;
            hot.push((c.0 + round_div_even((d.0 - c.0) as i128 * d1, den), c.1 + round_div_even((d.1 - c.1) as i128 * d1, den)));
        }
        hot.len() <= most
    });
    if hot.len() > most {
        return None;
    }
    hot.sort_unstable();
    hot.dedup();
    // Bucket the hot pixels on a coarse grid.
    let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
    for h in &hot {
        lo = (lo.0.min(h.0), lo.1.min(h.1));
        hi = (hi.0.max(h.0), hi.1.max(h.1));
    }
    let ext = (hi.0 - lo.0).max(hi.1 - lo.1).max(2);
    let per_side = ((hot.len() as f64).sqrt().ceil() as i64).clamp(1, 2048);
    let bs = (ext / per_side + 1).max(4);
    let key = |p: (i64, i64)| ((p.0 - lo.0).div_euclid(bs), (p.1 - lo.1).div_euclid(bs));
    // At most `per_side` + 1 buckets each way (`bs` > ext / per_side), so about one per pixel: a plain table.
    let (nx, ny) = (key(hi).0 + 1, key(hi).1 + 1);
    let cell = |k: (i64, i64)| (k.0 * ny + k.1) as usize;
    let buckets = Lists::new((nx * ny) as usize, hot.iter().map(|&h| (cell(key(h)), h)));
    let mut out = Vec::with_capacity(segs.len() + segs.len() / 2);
    let mut found: Vec<(i128, P)> = Vec::new();
    for s in &segs {
        let (a, b) = (s.a, s.b);
        let dx = (b.0 - a.0) as i128;
        let dy = (b.1 - a.1) as i128;
        let len2 = dx * dx + dy * dy;
        let (x0, x1, y0, y1) = bounds(s);
        let (k0, k1) = (key((x0 - 1, y0 - 1)), key((x1 + 1, y1 + 1)));
        found.clear();
        // Walk the buckets the segment's box covers; for a long slanted segment only those near
        // the line hold anything it can touch.
        for kx in k0.0.max(0)..=k1.0.min(nx - 1) {
            for ky in k0.1.max(0)..=k1.1.min(ny - 1) {
                if dx != 0 && dy != 0 && (k1.0 - k0.0) > 2 && (k1.1 - k0.1) > 2 {
                    // Skip buckets the line cannot reach: all four corners on one side.
                    let bx0 = lo.0 + kx * bs - 1;
                    let by0 = lo.1 + ky * bs - 1;
                    let (bx1, by1) = (bx0 + bs + 2, by0 + bs + 2);
                    let o = [orient(a, b, (bx0, by0)), orient(a, b, (bx1, by0)), orient(a, b, (bx0, by1)), orient(a, b, (bx1, by1))];
                    if o.iter().all(|&v| v > 0) || o.iter().all(|&v| v < 0) {
                        continue;
                    }
                }
                for &h in buckets.get(cell((kx, ky))) {
                    if h.0 + 1 < x0 || h.0 - 1 > x1 || h.1 + 1 < y0 || h.1 - 1 > y1 {
                        continue;
                    }
                    let t = if h == a {
                        -1
                    } else if h == b {
                        len2 + 1
                    } else {
                        let o = [orient(a, b, (h.0 - 1, h.1 - 1)), orient(a, b, (h.0 + 1, h.1 - 1)), orient(a, b, (h.0 - 1, h.1 + 1)), orient(a, b, (h.0 + 1, h.1 + 1))];
                        if o.iter().all(|&v| v > 0) || o.iter().all(|&v| v < 0) {
                            continue;
                        }
                        ((h.0 - a.0) as i128 * dx + (h.1 - a.1) as i128 * dy).clamp(0, len2)
                    };
                    found.push((t, h));
                }
            }
        }
        found.sort_unstable();
        let mut prev = a;
        for &(_, h) in found.iter() {
            if h != prev {
                out.push(Seg { a: prev, b: h, w: s.w });
                prev = h;
            }
        }
        if prev != b {
            out.push(Seg { a: prev, b, w: s.w });
        }
    }
    Some(out)
}

/// Splits every segment at every point where another one crosses or touches it, repeating until
/// nothing changes (after `snap_round` this only cuts at existing vertices).
fn split_all(mut segs: Vec<Seg>) -> Vec<Seg> {
    for _ in 0..16 {
        let n = segs.len();
        let mut cuts: Vec<Vec<P>> = vec![Vec::new(); n];
        let (mut any, mut crossed) = (false, false);
        box_pairs(&segs, |i, j| {
            let (hit, cross) = intersect(&segs[i], &segs[j], i, j, &mut cuts);
            any |= hit;
            crossed |= cross;
            true
        });
        if !any {
            break;
        }
        let mut out = Vec::with_capacity(n + n / 4);
        for (i, s) in segs.iter().enumerate() {
            let c = &mut cuts[i];
            if c.is_empty() {
                out.push(*s);
                continue;
            }
            let d = ((s.b.0 - s.a.0) as i128, (s.b.1 - s.a.1) as i128);
            c.sort_unstable_by_key(|p| (p.0 - s.a.0) as i128 * d.0 + (p.1 - s.a.1) as i128 * d.1);
            c.dedup();
            let mut prev = s.a;
            for &p in c.iter() {
                if p != prev && p != s.b {
                    out.push(Seg { a: prev, b: p, w: s.w });
                    prev = p;
                }
            }
            if prev != s.b {
                out.push(Seg { a: prev, b: s.b, w: s.w });
            }
        }
        segs = out;
        // Cut only at points that were ends already: no new point can lie inside another segment.
        if !crossed {
            break;
        }
    }
    segs
}

/// Notes where `s` and `t` must be cut: whether they must, and whether at a crossing of the two,
/// which may be a new point.
fn intersect(s: &Seg, t: &Seg, i: usize, j: usize, cuts: &mut [Vec<P>]) -> (bool, bool) {
    let (a, b, c, d) = (s.a, s.b, t.a, t.b);
    let d1 = orient(a, b, c);
    let d2 = orient(a, b, d);
    let mut hit = false;
    if d1 == 0 && d2 == 0 {
        // Collinear: split each at the other's endpoints that fall inside it.
        for (seg, idx, p) in [((a, b), i, c), ((a, b), i, d), ((c, d), j, a), ((c, d), j, b)] {
            if strictly_between(seg.0, seg.1, p) {
                cuts[idx].push(p);
                hit = true;
            }
        }
        return (hit, false);
    }
    let d3 = orient(c, d, a);
    let d4 = orient(c, d, b);
    // An endpoint of one lying inside the other (a T-junction).
    if d1 == 0 && strictly_between(a, b, c) {
        cuts[i].push(c);
        hit = true;
    }
    if d2 == 0 && strictly_between(a, b, d) {
        cuts[i].push(d);
        hit = true;
    }
    if d3 == 0 && strictly_between(c, d, a) {
        cuts[j].push(a);
        hit = true;
    }
    if d4 == 0 && strictly_between(c, d, b) {
        cuts[j].push(b);
        hit = true;
    }
    let cross = ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0));
    if cross {
        // A proper crossing, at c + (d - c) * d1 / (d1 - d2), snapped to the grid.
        let den = d1 - d2;
        let mut p = (c.0 + round_div_even((d.0 - c.0) as i128 * d1, den), c.1 + round_div_even((d.1 - c.1) as i128 * d1, den));
        // Hot pixels: a crossing that rounds into the cell next to an endpoint goes through that
        // endpoint. Otherwise a shallow crossing near an end snaps just past it, makes a new
        // crossing there, and the splitting creeps on forever.
        let near = |e: P| (e.0 - p.0).abs().max((e.1 - p.1).abs());
        if let Some(e) = [a, b, c, d].into_iter().filter(|&e| near(e) <= 2).min_by_key(|&e| near(e)) {
            p = e;
        }
        if p != a && p != b {
            cuts[i].push(p);
            hit = true;
        }
        if p != c && p != d {
            cuts[j].push(p);
            hit = true;
        }
    }
    (hit, cross)
}

/// Hashes grid points: a multiply and a fold per number, which the standard hasher (made to
/// withstand chosen keys) takes many times longer over.
#[derive(Default)]
struct Mix(u64);

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_i64(b as i64));
    }
    fn write_i64(&mut self, v: i64) {
        // The 64-bit golden ratio, as in Knuth's multiplicative hashing (TAOCP 3, section 6.4).
        let m = (self.0 ^ v as u64) as u128 * 0x9E37_79B9_7F4A_7C15;
        self.0 = (m as u64) ^ (m >> 64) as u64;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Merges coincident segments: one entry per undirected segment, stored from its lexicographically
/// smaller end, with the signed count of each operand's edges along that direction.
fn merge(segs: Vec<Seg>) -> Vec<Seg> {
    let mut map: HashMap<(P, P), [i32; 2], BuildHasherDefault<Mix>> = HashMap::with_capacity_and_hasher(segs.len(), Default::default());
    let mut order: Vec<(P, P)> = Vec::new();
    for s in segs {
        let (key, sign) = if s.a < s.b { ((s.a, s.b), 1) } else { ((s.b, s.a), -1) };
        let e = map.entry(key).or_insert_with(|| {
            order.push(key);
            [0, 0]
        });
        e[0] += sign * s.w[0];
        e[1] += sign * s.w[1];
    }
    order
        .into_iter()
        .filter_map(|k| {
            let w = map[&k];
            if w == [0, 0] {
                None
            } else {
                Some(Seg { a: k.0, b: k.1, w })
            }
        })
        .collect()
}

/// Horizontal bands over y, each listing the segments that span it (with their places in the
/// overlay), for the ray casts.
struct Bands {
    y0: i64,
    h: i64,
    lists: Lists<(Seg, u32)>,
}

impl Bands {
    fn new(segs: &[Seg]) -> Bands {
        let (mut lo, mut hi, mut sum) = (i64::MAX, i64::MIN, 0.0f64);
        for s in segs {
            lo = lo.min(s.a.1.min(s.b.1));
            hi = hi.max(s.a.1.max(s.b.1));
            sum += (s.a.1 - s.b.1).abs() as f64;
        }
        if segs.is_empty() {
            return Bands { y0: 0, h: 1, lists: Lists::new(1, std::iter::empty()) };
        }
        // As tall as an average segment, so each is listed about twice and a band holds little but
        // what a ray through it meets; no more bands than segments.
        let h = ((sum / segs.len() as f64) as i64).max((hi - lo) / segs.len() as i64) + 1;
        let band = |y: i64| ((y - lo) / h) as usize;
        // A horizontal edge never crosses a horizontal ray.
        let pairs = segs.iter().enumerate().filter(|(_, s)| s.a.1 != s.b.1).flat_map(|(k, s)| {
            let (y0, y1) = (s.a.1.min(s.b.1), s.a.1.max(s.b.1));
            (band(y0)..=band(y1)).map(move |b| (b, (*s, k as u32)))
        });
        Bands { y0: lo, h, lists: Lists::new(band(hi) + 1, pairs) }
    }
    fn get(&self, y: i64) -> &[(Seg, u32)] {
        self.lists.get(((y - self.y0) / self.h) as usize)
    }
}

/// The winding numbers at `m` nudged up by an infinitesimal (and right by a smaller one), from a
/// ray toward +x, skipping segment `skip` (the one `m` lies on).
fn winding_at(bands: &Bands, m: P, skip: usize) -> [i32; 2] {
    let mut w = [0i32; 2];
    for (s, k) in bands.get(m.1) {
        if *k as usize == skip {
            continue;
        }
        let (u, v) = (s.a, s.b);
        let up = u.1 <= m.1;
        if up != (v.1 > m.1) || u.0.max(v.0) < m.0 {
            continue;
        }
        // It counts when `m` is on its left going up, or on its right going down: surely so when all
        // of it lies beyond `m`.
        let sign = if up { 1 } else { -1 };
        if u.0.min(v.0) > m.0 || orient(u, v, m).signum() == sign as i128 {
            w[0] += sign * s.w[0];
            w[1] += sign * s.w[1];
        }
    }
    w
}

/// From this many edges on, the threads share the ray casts. The smallest of 250, 500, 1000 and so on,
/// doubling, at which that paid (M4, 26 Dec 2026): scattered discs took 6.1 ms and not 8.2, one long
/// outline 3.9 and not 3.7.
const RAYS_SPREAD: usize = 8000;

/// Computes the overlay and returns clean contours. `inside` maps the operands' winding numbers
/// to membership in the result.
fn overlay(sets: &[&[Contour]], inside: impl Fn([i32; 2]) -> bool + Sync) -> Region {
    overlay_on(&Grid::new(sets), sets, inside, 0).unwrap_or_default()
}

/// `overlay` on a given grid, given up (None) as soon as there is more than one crossing
/// to every `spare` edges; 0 never gives up.
fn overlay_on(grid: &Grid, sets: &[&[Contour]], inside: impl Fn([i32; 2]) -> bool + Sync, spare: usize) -> Option<Region> {
    let mut segs = Vec::new();
    for (k, set) in sets.iter().enumerate() {
        for c in set.iter() {
            let pts: Vec<P> = c.iter().filter(|p| p.is_finite()).map(|&p| grid.to_grid(p)).collect();
            let n = pts.len();
            if n < 3 {
                continue;
            }
            for i in 0..n {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                if a != b {
                    let mut w = [0, 0];
                    w[k] = 1;
                    segs.push(Seg { a, b, w });
                }
            }
        }
    }
    if segs.is_empty() {
        return Some(Region::empty());
    }
    let most = segs.len().checked_div(spare).unwrap_or(usize::MAX);
    let segs = merge(split_all(snap_round(segs, most)?));
    let bands = Bands::new(&segs);

    // Keep the edges with the inside on exactly one side, turned to have it on their left.
    let keep = |k: usize| {
        let s = &segs[k];
        let m = ((s.a.0 + s.b.0) / 2, (s.a.1 + s.b.1) / 2);
        let w = winding_at(&bands, m, k);
        // `a < b`, so a non-vertical segment runs toward +x and the nudged point m + (0, e) is on
        // its left; the ray from there crosses the segment itself only when it rises. A vertical
        // segment runs toward +y, and skipping it gives the winding on its +x side, its right.
        let (left, right) = if s.a.0 != s.b.0 {
            let l = if s.b.1 > s.a.1 { [w[0] + s.w[0], w[1] + s.w[1]] } else { w };
            (l, [l[0] - s.w[0], l[1] - s.w[1]])
        } else {
            ([w[0] + s.w[0], w[1] + s.w[1]], w)
        };
        match (inside(left), inside(right)) {
            (true, false) => Some((s.a, s.b)),
            (false, true) => Some((s.b, s.a)),
            _ => None,
        }
    };
    let kept: Vec<(P, P)> = if segs.len() < RAYS_SPREAD {
        (0..segs.len()).filter_map(keep).collect()
    } else {
        let each = segs.len().div_ceil(crate::render::fx::threads().max(1));
        let runs: Vec<_> = (0..segs.len()).step_by(each).map(|k| k..(k + each).min(segs.len())).collect();
        par_map(&runs, |r| r.clone().filter_map(keep).collect::<Vec<_>>()).concat()
    };
    Some(Region { contours: link(&kept).into_iter().map(|l| l.into_iter().map(|p| grid.from_grid(p)).collect()).collect() })
}

/// Links directed edges into closed loops. At a vertex with several ways on, the loop takes the
/// sharpest left turn, which keeps the inside on its left and splits pinches into separate loops.
fn link(edges: &[(P, P)]) -> Vec<Vec<P>> {
    // The edges by where they start, in order.
    let mut out_of: Vec<(P, usize)> = edges.iter().enumerate().map(|(i, e)| (e.0, i)).collect();
    out_of.sort_unstable();
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut pts = Vec::new();
        let mut cur = start;
        loop {
            used[cur] = true;
            let (a, v) = edges[cur];
            pts.push(a);
            let din = ((v.0 - a.0) as f64, (v.1 - a.1) as f64);
            let mut best: Option<usize> = None;
            let mut best_turn = f64::NEG_INFINITY;
            let from = out_of.partition_point(|x| x.0 < v);
            let ways = out_of[from..].iter().take_while(|x| x.0 == v).count();
            for &(_, c) in &out_of[from..from + ways] {
                if used[c] && c != start {
                    continue;
                }
                if ways == 1 {
                    best = Some(c);
                    break;
                }
                let w = edges[c].1;
                let dout = ((w.0 - v.0) as f64, (w.1 - v.1) as f64);
                let turn = (din.0 * dout.1 - din.1 * dout.0).atan2(din.0 * dout.0 + din.1 * dout.1);
                // Going straight back is the last resort.
                let turn = if turn >= std::f64::consts::PI - 1e-12 { -10.0 } else { turn };
                if turn > best_turn {
                    best_turn = turn;
                    best = Some(c);
                }
            }
            match best {
                Some(c) if c != start => cur = c,
                _ => break,

            }
        }
        let pts = drop_collinear(pts);
        if pts.len() >= 3 {
            loops.push(pts);
        }
    }
    loops
}

/// Removes vertices where the loop runs straight on.
fn drop_collinear(mut pts: Vec<P>) -> Vec<P> {
    let mut changed = true;
    while changed && pts.len() >= 3 {
        changed = false;
        let n = pts.len();
        let mut keep = Vec::with_capacity(n);
        for i in 0..n {
            let (p, q, r) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let straight = orient(p, q, r) == 0 && ((q.0 - p.0) as i128 * (r.0 - q.0) as i128 + (q.1 - p.1) as i128 * (r.1 - q.1) as i128) >= 0;
            if straight || q == p {
                changed = true;
            } else {
                keep.push(q);
            }
        }
        if keep.len() < 3 {
            return Vec::new();
        }
        pts = keep;
    }
    pts
}

fn filled(rule: FillRule, w: i32) -> bool {
    match rule {
        FillRule::NonZero => w != 0,
        FillRule::EvenOdd => w % 2 != 0,
    }
}

/// Turns any contours (crossing, overlapping, either orientation) into a clean region.
pub fn normalize(contours: &[Contour], rule: FillRule) -> Region {
    let r = overlay(&[contours], |w| filled(rule, w[0]));
    drop_specks(r)
}

/// `wound` gives up at more than one crossing to this many edges. Of 1/8, 1/4, 1/2, 1, 2, 4 and 16
/// crossings per edge, 1/2 was the quickest on average over the 56 strokes measured for `stroke::RUN`, on
/// all threads. It was also never twice as slow as going straight to runs over 28 offsets of scribbles
/// (100 to 1000 points, by -12 to 1000; the same day), where 1 was up to 6 times as slow.
const CROWDED: usize = 2;

/// The points the first loops wind round (counter-clockwise, y up) more often than the second do.
/// None when the loops are too crowded for one overlay to be quick.
pub(super) fn wound(loops: &[Vec<Contour>; 2]) -> Option<Region> {
    let sets = [loops[0].as_slice(), loops[1].as_slice()];
    overlay_on(&Grid::new(&sets), &sets, |w| w[0] > w[1], CROWDED).map(drop_specks)
}

/// The parts each task of `union_stages` merges before the tasks' results are merged. A power of
/// two, so that the pairs are the same as without tasks, however many threads there are. Quickest
/// of 1, 4, 8, 16, 32, 64 and 256 over the same strokes.
const STAGES_TASK: usize = 8;

/// The union of all the loops in `parts`, by the nonzero rule: each part is merged alone, then the
/// parts two by two in the order given. All on one grid, so that a stage leaves the points of the
/// one before where they are.
pub(super) fn union_stages(parts: &[Vec<Contour>]) -> Region {
    let grid = Grid::new(&parts.iter().map(|p| p.as_slice()).collect::<Vec<_>>());
    let pair = |p: &[Region]| if p.len() == 2 { union_pair(&p[0], &p[1], Some(&grid)) } else { p[0].clone() };
    let mut parts = par_map(&parts.chunks(STAGES_TASK).collect::<Vec<_>>(), |task| {
        let mut rs: Vec<Region> = task.iter().map(|c| overlay_on(&grid, &[c], |w| w[0] != 0, 0).unwrap_or_default()).collect();
        while rs.len() > 1 {
            rs = rs.chunks(2).map(pair).collect();
        }
        rs.remove(0)
    });
    while parts.len() > 1 {
        parts = par_map(&parts.chunks(2).collect::<Vec<_>>(), |p| pair(p));
    }
    drop_specks(parts.pop().unwrap_or_default())
}

/// Above this many contours, `union_all` merges in stages.
const UNION_STAGED_MIN: usize = 4096;
/// Or when the contours' areas add up to this many times their joint box (how deep they pile).
const UNION_STAGED_DEPTH: f64 = 3.0;
/// Contours merged together in the first stage. Small, since tiny pieces in one group overlap
/// heavily and a group's crossings grow with the square of its size.
const UNION_GROUP: usize = 8;

/// The union of many regions (or loose contours) at once, by the nonzero rule.
///
/// A great many overlapping pieces (the stroke of an outline that a fine wobble broke into
/// hundreds of specks is tens of thousands of quads lying over one another) are merged in stages
/// instead: neighbouring pieces in groups, then the groups two by two. Each stage drops the edges
/// inside, so the millions of crossings among them are never all in one overlay. Only when every
/// contour is a positive piece: a hole must stay with the outline round it.
pub fn union_all(contours: &[Contour]) -> Region {
    if contours.len() < 32 || contours.iter().any(|c| !(signed_area(c) > 0.0)) {
        return normalize(contours, FillRule::NonZero);
    }
    // Also in stages when the pieces pile up deep, as the quads of a stroke much wider than its
    // shape all lie over one another: then nearly every edge crosses every other. An ordinary
    // stroke is one or two pieces deep and takes the single overlay.
    if contours.len() < UNION_STAGED_MIN {
        let mut b = Rect::EMPTY;
        let mut area = 0.0;
        for c in contours {
            for &p in c {
                b.add(p);
            }
            area += signed_area(c);
        }
        if !(area > UNION_STAGED_DEPTH * b.area()) {
            return normalize(contours, FillRule::NonZero);
        }
    }
    // Neighbours first: order the pieces along a Z curve through their centres.
    let mut lo = v2(f64::INFINITY, f64::INFINITY);
    let mut hi = v2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let centres: Vec<V2> = contours
        .iter()
        .map(|c| {
            let (mut a, mut b) = (c[0], c[0]);
            for p in c {
                a = v2(a.x.min(p.x), a.y.min(p.y));
                b = v2(b.x.max(p.x), b.y.max(p.y));
            }
            let m = (a + b) * 0.5;
            lo = v2(lo.x.min(m.x), lo.y.min(m.y));
            hi = v2(hi.x.max(m.x), hi.y.max(m.y));
            m
        })
        .collect();
    let ext = (hi.x - lo.x).max(hi.y - lo.y).max(1e-300);
    let spread = |v: u64| {
        let mut v = v & 0xFFFF;
        v = (v | (v << 8)) & 0x00FF_00FF;
        v = (v | (v << 4)) & 0x0F0F_0F0F;
        v = (v | (v << 2)) & 0x3333_3333;
        (v | (v << 1)) & 0x5555_5555
    };
    let z = |m: V2| {
        let qx = (((m.x - lo.x) / ext) * 65535.0).clamp(0.0, 65535.0) as u64;
        let qy = (((m.y - lo.y) / ext) * 65535.0).clamp(0.0, 65535.0) as u64;
        spread(qx) | (spread(qy) << 1)
    };
    let mut order: Vec<usize> = (0..contours.len()).collect();
    order.sort_by_key(|&i| (z(centres[i]), i));
    let groups: Vec<&[usize]> = order.chunks(UNION_GROUP).collect();
    let mut parts: Vec<Region> = par_map(&groups, |g| normalize(&g.iter().map(|&i| contours[i].clone()).collect::<Vec<_>>(), FillRule::NonZero));
    while parts.len() > 1 {
        let pairs: Vec<&[Region]> = parts.chunks(2).collect();
        parts = par_map(&pairs, |p| if p.len() == 2 { union_pair(&p[0], &p[1], None) } else { p[0].clone() });
    }
    // Groups snap their edges separately, so where pieces of two groups just touch, a sliver of
    // a hole can be left between them that one overlay would have closed. Every input piece is
    // solid, so any hole far below a pixel is such a sliver: fill it.
    let r = parts.pop().unwrap_or_else(Region::empty);
    let tiny = r.bbox().area() * 1e-6;
    Region { contours: r.contours.into_iter().filter(|c| signed_area(c) > 0.0 || signed_area(c).abs() > tiny).collect() }
}

/// The union of two clean regions, where only the loops near the other region take part in the
/// overlay: a loop whose box misses the other region's box can neither cross it nor be covered by
/// it, and goes through as it is. Two long arcs of many small pieces (the dashes round a huge
/// circle) then meet only at their ends, instead of every loop of both going through the overlay.
fn union_pair(a: &Region, b: &Region, grid: Option<&Grid>) -> Region {
    let (ba, bb) = (a.bbox(), b.bbox());
    let mut out: Vec<Contour> = Vec::new();
    let mut near = |r: &Region, other: &Rect| -> Vec<Contour> {
        let mut keep = Vec::new();
        for c in &r.contours {
            let mut cb = Rect::EMPTY;
            c.iter().for_each(|&p| cb.add(p));
            if cb.intersect(other).is_empty() {
                out.push(c.clone());
            } else {
                keep.push(c.clone());
            }
        }
        keep
    };
    let (na, nb) = (near(a, &bb), near(b, &ba));
    if na.is_empty() || nb.is_empty() {
        // Nothing of one side reaches the other: nothing overlaps.
        out.extend(na);
        out.extend(nb);
        return Region { contours: out };
    }
    out.extend(match grid {
        Some(g) => drop_specks(overlay_on(g, &[&na, &nb], |w| w != [0, 0], 0).unwrap_or_default()).contours,
        None => boolean(&Region { contours: na }, &Region { contours: nb }, Op::Union).contours,
    });
    Region { contours: out }
}

/// `f` applied to every item, spread over the machine's threads, in order.
pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = crate::render::fx::threads().max(1);
    if threads == 1 || items.len() < 2 {
        return items.iter().map(&f).collect();
    }
    let per = items.len().div_ceil(threads);
    let f = &f;
    let mode = crate::fpmode::current();
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .chunks(per)
            .map(|chunk| {
                s.spawn(move || {
                    mode.apply();
                    chunk.iter().map(f).collect::<Vec<R>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

pub fn boolean(a: &Region, b: &Region, op: Op) -> Region {
    let (ea, eb) = (a.is_empty(), b.is_empty());
    let (ba, bb) = (a.bbox(), b.bbox());
    let apart = ea || eb || ba.intersect(&bb).is_empty();
    if apart {
        // Nothing overlaps: no overlay needed.
        return match op {
            Op::Union | Op::Xor => Region { contours: a.contours.iter().chain(b.contours.iter()).cloned().collect() },
            Op::Difference => a.clone(),
            Op::Intersection => Region::empty(),
        };
    }
    if op == Op::Intersection {
        // A loop whose box misses the other side's box winds round no point inside it, so it adds
        // nothing to the intersection: leave it out of the overlay (a huge dashed circle clipped
        // to the canvas is then a handful of loops, not fifty thousand).
        let within = |r: &Region, other: &Rect| -> Option<Vec<Contour>> {
            let keep: Vec<Contour> = r
                .contours
                .iter()
                .filter(|c| {
                    let mut cb = Rect::EMPTY;
                    c.iter().for_each(|&p| cb.add(p));
                    !cb.intersect(other).is_empty()
                })
                .cloned()
                .collect();
            (keep.len() < r.contours.len()).then_some(keep)
        };
        let (ka, kb) = (within(a, &bb), within(b, &ba));
        if ka.is_some() || kb.is_some() {
            let a2 = ka.map(|c| Region { contours: c }).unwrap_or_else(|| a.clone());
            let b2 = kb.map(|c| Region { contours: c }).unwrap_or_else(|| b.clone());
            return boolean(&a2, &b2, Op::Intersection);
        }
    }
    let r = overlay(&[&a.contours, &b.contours], |w| {
        let (x, y) = (w[0] != 0, w[1] != 0);
        match op {
            Op::Union => x || y,
            Op::Difference => x && !y,
            Op::Intersection => x && y,
            Op::Xor => x != y,
        }
    });
    drop_specks(r)
}

/// Drops loops so small that they are snapping debris (far below anything visible).
fn drop_specks(r: Region) -> Region {
    let bb = r.bbox();
    let tiny = (bb.w().max(bb.h()) * 1e-7).powi(2);
    Region { contours: r.contours.into_iter().filter(|c| signed_area(c).abs() > tiny).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_union_matches_single_overlay() {
        // Big turned squares round a wobbly loop pile up many deep, as the pieces of a stroke far
        // wider than its shape: the staged union must give the same region as one overlay.
        let n = 200;
        let mut pieces = Vec::new();
        let mut area = 0.0;
        let mut b = Rect::EMPTY;
        for i in 0..n {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            let r = 100.0 + 6.0 * (a * 23.0).sin();
            let c = v2(r * a.cos(), r * a.sin());
            let (u, w) = (v2(a.cos(), a.sin()) * 150.0, v2(-a.sin(), a.cos()) * 150.0);
            let q = vec![c + u + w, c - u + w, c - u - w, c + u - w];
            let q: Contour = if signed_area(&q) > 0.0 { q } else { q.into_iter().rev().collect() };
            area += signed_area(&q);
            q.iter().for_each(|&p| b.add(p));
            pieces.push(q);
        }
        assert!(area > UNION_STAGED_DEPTH * b.area(), "the test must take the staged path");
        let staged = union_all(&pieces);
        let single = normalize(&pieces, FillRule::NonZero);
        let (sa, ua) = (staged.area(), single.area());
        // Each overlay snaps to its own fine grid (about 2^-26 of the extent), so the two agree to
        // within that rounding.
        assert!(sa > 0.0 && ((sa - ua) / ua).abs() < 1e-7, "staged {} vs single {}", sa, ua);
        assert!(staged.xor(&single).area() < 1e-6 * ua);
    }

    #[test]
    fn far_loops_change_nothing() {
        // Small squares round a big ring, a few of them inside a box: the intersection and the
        // pairwise union skip the far ones, and must agree with one overlay of everything.
        let sq = |c: V2, h: f64| vec![c + v2(-h, -h), c + v2(h, -h), c + v2(h, h), c + v2(-h, h)];
        let ring: Vec<Contour> = (0..400)
            .map(|i| {
                let a = i as f64 / 400.0 * std::f64::consts::TAU;
                sq(v2(1000.0 * a.cos(), 1000.0 * a.sin()), 3.0)
            })
            .collect();
        let ring = Region { contours: ring };
        let boxr = Region { contours: vec![sq(v2(1000.0, 0.0), 40.0)] };
        let trimmed = boolean(&ring, &boxr, Op::Intersection);
        let whole = drop_specks(overlay(&[&ring.contours, &boxr.contours], |w| w[0] != 0 && w[1] != 0));
        assert!(trimmed.contours.len() > 2 && trimmed.contours.len() < 20);
        assert!((trimmed.area() - whole.area()).abs() < 1e-6 * whole.area());
        // Each side clean on its own; the extra square overlaps the other side's square at 180°.
        let half = Region { contours: ring.contours[..200].iter().cloned().chain(std::iter::once(sq(v2(-1000.0, 0.0), 10.0))).collect() };
        let other = Region { contours: ring.contours[200..].to_vec() };
        let u = union_pair(&half, &other, None);
        let all: Vec<Contour> = half.contours.iter().chain(other.contours.iter()).cloned().collect();
        let one = normalize(&all, FillRule::NonZero);
        assert!((u.area() - one.area()).abs() < 1e-6 * one.area());
        assert!(u.xor(&one).area() < 1e-6 * one.area());
    }

    #[test]
    fn grid_pairs_match_every_pair() {
        // Many tiny segments crowded together plus some long ones and some duplicates: the grid
        // path must report exactly the touching pairs, once each, later-left-edge first.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |m: i64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % m as u64) as i64
        };
        let mut segs = Vec::new();
        for k in 0..6000 {
            let (x, y) = (next(20_000), next(2_000));
            let (dx, dy) = if k % 97 == 0 { (next(15_000) - 7_500, next(1_500)) } else { (next(60) - 30, next(60) - 30) };
            segs.push(Seg { a: (x, y), b: (x + dx, y + dy), w: [1, 0] });
            if k % 500 == 0 {
                segs.push(Seg { a: (x, y), b: (x + dx, y + dy), w: [1, 0] });
            }
        }
        assert!(segs.len() >= GRID_PAIRS_MIN);
        let mut got = Vec::new();
        box_pairs(&segs, |i, j| {
            got.push((i, j));
            true
        });
        let bb: Vec<_> = segs.iter().map(bounds).collect();
        let mut order: Vec<usize> = (0..segs.len()).collect();
        order.sort_unstable_by_key(|&i| bb[i].0);
        let mut rank = vec![0; segs.len()];
        for (r, &i) in order.iter().enumerate() {
            rank[i] = r;
        }
        let mut want = Vec::new();
        for i in 0..segs.len() {
            for j in 0..i {
                let (a, b) = (bb[i], bb[j]);
                if a.0 <= b.1 && b.0 <= a.1 && a.2 <= b.3 && b.2 <= a.3 {
                    want.push(if rank[i] > rank[j] { (i, j) } else { (j, i) });
                }
            }
        }
        got.sort_unstable();
        want.sort_unstable();
        assert_eq!(got.len(), want.len());
        assert!(got == want);
    }

    fn sq(x: f64, y: f64, s: f64) -> Region {
        Region::new(vec![vec![v2(x, y), v2(x + s, y), v2(x + s, y + s), v2(x, y + s)]])
    }

    #[test]
    fn union_sharing_an_edge_is_one_contour() {
        let r = sq(0.0, 0.0, 1.0).union(&sq(1.0, 0.0, 1.0));
        assert_eq!(r.contours.len(), 1);
        assert_eq!(r.contours[0].len(), 4);
        assert!((r.area() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn hole_and_counts() {
        let r = sq(0.0, 0.0, 3.0).difference(&sq(1.0, 1.0, 1.0));
        assert_eq!(r.contours.len(), 2);
        assert!((r.area() - 8.0).abs() < 1e-9);
        let neg = r.contours.iter().filter(|c| signed_area(c) < 0.0).count();
        assert_eq!(neg, 1);
    }

    #[test]
    fn identical_and_inside() {
        let a = sq(0.0, 0.0, 2.0);
        assert!((a.union(&a).area() - 4.0).abs() < 1e-9);
        assert!(a.difference(&a).is_empty());
        assert!((a.intersection(&a).area() - 4.0).abs() < 1e-9);
        let b = sq(0.5, 0.5, 1.0);
        assert!((a.intersection(&b).area() - 1.0).abs() < 1e-9);
        assert!((b.difference(&a).area()).abs() < 1e-12);
    }

    #[test]
    fn touching_at_a_corner() {
        let r = sq(0.0, 0.0, 1.0).union(&sq(1.0, 1.0, 1.0));
        assert!((r.area() - 2.0).abs() < 1e-9);
        assert_eq!(r.contours.len(), 2);
    }

    #[test]
    fn self_crossing_star_nonzero_and_evenodd() {
        // A pentagram drawn in one stroke.
        let pts: Vec<V2> = (0..5).map(|i| {
            let a = (i as f64 * 144.0 - 90.0).to_radians();
            v2(a.cos(), a.sin())
        }).collect();
        let nz = normalize(&[pts.clone()], FillRule::NonZero);
        let eo = normalize(&[pts], FillRule::EvenOdd);
        assert_eq!(nz.contours.len(), 1);
        assert!(eo.area() < nz.area());
        assert!(nz.area() > 0.0 && eo.area() > 0.0);
    }

    #[test]
    fn inclusion_exclusion_random() {
        let mut seed = 12345u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f64 / 10_000.0
        };
        for _ in 0..200 {
            let poly = |n: usize, rnd: &mut dyn FnMut() -> f64| {
                let c = v2(rnd() * 4.0, rnd() * 4.0);
                let mut pts: Vec<V2> = (0..n)
                    .map(|i| {
                        let a = i as f64 / n as f64 * std::f64::consts::TAU;
                        let r = 0.5 + rnd() * 2.0;
                        c + v2(a.cos(), a.sin()) * r
                    })
                    .collect();
                if rnd() < 0.5 {
                    pts.reverse();
                }
                normalize(&[pts], FillRule::NonZero)
            };
            let na = 3 + (rnd() * 12.0) as usize;
            let a = poly(na, &mut rnd);
            let nb = 3 + (rnd() * 12.0) as usize;
            let b = poly(nb, &mut rnd);
            let u = a.union(&b).area();
            let i = a.intersection(&b).area();
            let d = a.difference(&b).area();
            let x = a.xor(&b).area();
            let tol = 1e-6 * (a.area() + b.area());
            assert!((a.area() + b.area() - u - i).abs() < tol, "A+B=U+I");
            assert!((a.area() - i - d).abs() < tol, "A-I=D");
            assert!((u - i - x).abs() < tol, "U-I=X");
        }
    }
}
