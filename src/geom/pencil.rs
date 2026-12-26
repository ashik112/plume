//! Pencil marks: strokes that swell and taper like a pencil pressed and lifted, along a centreline
//! that wobbles a little, and hatching that shades an area with rows of such strokes. A mark is
//! kept as its centreline with a width at each point, so the renderer can draw every mark at its
//! own darkness and crossing strokes build up as graphite does.

use super::curve::circle_segs;
use super::stroke::{union_lines, Sweep};
use super::{v2, Contour, Rect, Region, V2};
use crate::noise;

/// One pencil stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub pts: Vec<V2>,
    /// Full width at each point.
    pub w: Vec<f64>,
    /// Darkness, 0 to 1.
    pub tone: f32,
}

/// The most marks one part may hold (hatching, copies of pencil parts).
pub const MAX_MARKS: usize = 50_000;
/// The most points one pencil path is resampled to.
const MAX_PATH_PTS: usize = 4000;
/// The most points one hatch stroke has.
const HATCH_PTS: usize = 12;

fn disc(c: V2, r: f64, tol: f64) -> Contour {
    let n = circle_segs(r, tol);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            c + v2(a.cos(), a.sin()) * r
        })
        .collect()
}

impl Mark {
    pub fn transform(&mut self, m: &super::Affine) {
        for p in &mut self.pts {
            *p = m.apply(*p);
        }
        let k = m.det().abs().sqrt();
        if (k - 1.0).abs() > 1e-12 {
            for w in &mut self.w {
                *w *= k;
            }
        }
    }

    /// The box the mark covers, widths included.
    pub fn bbox(&self) -> Rect {
        let mut r = Rect::EMPTY;
        let hw = self.w.iter().copied().fold(0.0f64, f64::max) / 2.0;
        for p in &self.pts {
            r.add(*p);
        }
        r.grow(hw)
    }

    /// The mark as a line to draw, with a round cap at each blunt end; tapered ends already come to a
    /// point.
    fn line(&self, tol: f64) -> Sweep {
        let mut l = Sweep { flat_bend: 0.3, tol, ..Default::default() };
        let n = self.pts.len().min(self.w.len());
        let wmax = self.w[..n].iter().copied().fold(0.0f64, f64::max);
        if !(wmax > 0.0) || !wmax.is_finite() {
            return l;
        }
        if n == 1 {
            l.caps.push(disc(self.pts[0], self.w[0] / 2.0, tol));
            return l;
        }
        let tiny = wmax * 1e-6;
        for (&q, w) in self.pts.iter().zip(&self.w) {
            if l.p.last() != Some(&q) {
                l.p.push(q);
                l.hw.push(if w / 2.0 > tiny { w / 2.0 } else { 0.0 });
            }
        }
        if l.p.len() < 2 {
            l.p.clear();
        }
        for &i in &[0, n - 1] {
            if self.w[i] > wmax * 0.3 {
                l.caps.push(disc(self.pts[i], self.w[i] / 2.0, tol));
            }
        }
        l
    }

    /// Loops that wind round a point as often as the mark's quads, wedges and caps cover it, for the
    /// rasterizer, which adds that up over each pixel.
    pub fn loops(&self, tol: f64) -> Vec<Contour> {
        let mut out = [Vec::new(), Vec::new()];
        self.line(tol).outline(true, &mut out);
        std::mem::take(&mut out[0])
    }
}

/// The area the marks cover, as one clean region.
pub fn marks_region(marks: &[Mark], tol: f64) -> Region {
    union_lines(&marks.iter().map(|m| m.line(tol)).collect::<Vec<_>>())
}

/// A number in [0, 1) for a seed and an index.
fn rnd(seed: u64, i: u64) -> f64 {
    (noise::mix64(seed ^ noise::mix64(i.wrapping_add(0x7F4A_7C15))) >> 11) as f64 / (1u64 << 53) as f64
}

/// The width factor at `t` (0..1 along the stroke) for tapers `(a, b)`: the fraction of the
/// length over which the start and the end narrow to a point.
fn pressure(t: f64, a: f64, b: f64) -> f64 {
    let (mut a, mut b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    if a + b > 1.0 {
        let k = 1.0 / (a + b);
        a *= k;
        b *= k;
    }
    let mut f = 1.0f64;
    if a > 0.0 && t < a {
        f = f.min((t / a).max(0.0).powf(0.7));
    }
    if b > 0.0 && t > 1.0 - b {
        f = f.min(((1.0 - t) / b).max(0.0).powf(0.7));
    }
    f
}

fn dedup(pts: &[V2]) -> Vec<V2> {
    let mut out: Vec<V2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if p.is_finite() && out.last().is_none_or(|q| q.dist(p) > 1e-9) {
            out.push(p);
        }
    }
    out
}

/// Resamples a polyline at about `step` apart, keeping its sharp corners (turns over about 20
/// degrees) as points, so a corner stays a corner.
fn resample_keep_corners(p: &[V2], step: f64) -> Vec<V2> {
    let n = p.len();
    if n < 2 {
        return p.to_vec();
    }
    let mut breaks = vec![0];
    for i in 1..n - 1 {
        let (d0, d1) = ((p[i] - p[i - 1]).norm(), (p[i + 1] - p[i]).norm());
        if d0.cross(d1).atan2(d0.dot(d1)).abs() > 0.35 {
            breaks.push(i);
        }
    }
    breaks.push(n - 1);
    let mut out = vec![p[0]];
    for w in breaks.windows(2) {
        let run = &p[w[0]..=w[1]];
        let len: f64 = run.windows(2).map(|s| s[0].dist(s[1])).sum();
        let k = ((len / step).ceil() as usize).clamp(1, MAX_PATH_PTS);
        let r = super::curve::resample(run, k, false);
        out.extend_from_slice(&r[1..]);
    }
    out
}

/// How a pencil() stroke is drawn.
#[derive(Clone, Copy, Debug)]
pub struct PencilOpts {
    pub width: f64,
    /// Fractions of the length over which the start and the end taper to a point.
    pub taper: (f64, f64),
    /// The longest a taper may run, canvas units (None: the fractions as given). The default
    /// taper uses it, so a long line thins only near its ends, as a pencil line does, instead of
    /// fading over a third of its length.
    pub taper_max: Option<f64>,
    /// How far the centreline strays, canvas units.
    pub wobble: f64,
    pub tone: f64,
    pub seed: u64,
    /// Strokes drawn along each path (a sketchy line goes over itself).
    pub passes: usize,
}

/// Pencil marks along open or closed paths. A closed path is drawn as a hand closes a loop:
/// from a random point round to a little past it.
pub fn pencil_marks(paths: &[(Vec<V2>, bool)], o: &PencilOpts) -> Vec<Mark> {
    let mut out = Vec::new();
    let w = o.width;
    for (k, (pts, closed)) in paths.iter().enumerate() {
        for pass in 0..o.passes.max(1) {
            let seed = noise::mix64(o.seed ^ noise::mix64(k as u64 * 977 + pass as u64 * 131 + 1));
            let mut p = dedup(pts);
            if *closed && p.len() > 1 && p[0].dist(p[p.len() - 1]) <= 1e-9 {
                p.pop();
            }
            if p.is_empty() {
                continue;
            }
            let tone = (o.tone * (0.9 + 0.2 * rnd(seed, 1)) * if pass > 0 { 0.75 } else { 1.0 }).clamp(0.0, 1.0) as f32;
            if p.len() == 1 {
                out.push(Mark { pts: p, w: vec![w], tone });
                continue;
            }
            // A closed loop's two ends overlap by `over`: with the default taper they thin only
            // across that overlap, so they cross-fade and the outline keeps its weight all round.
            let mut cap = o.taper_max;
            if *closed && p.len() >= 3 {
                let n = p.len();
                let s0 = (rnd(seed, 2) * n as f64) as usize % n;
                p.rotate_left(s0);
                let per: f64 = (0..n).map(|i| p[i].dist(p[(i + 1) % n])).sum();
                let mut over = (0.03 * per + w).min(0.2 * per);
                if cap.is_some() {
                    cap = Some(over);
                }
                p.push(p[0]);
                for i in 0..n {
                    let (a, b) = (p[i], p[(i + 1) % n]);
                    let d = a.dist(b);
                    if d >= over {
                        p.push(a.lerp(b, over / d.max(1e-12)));
                        break;
                    }
                    p.push(b);
                    over -= d;
                }
            }
            let total: f64 = p.windows(2).map(|s| s[0].dist(s[1])).sum();
            if !(total > 1e-9) || !total.is_finite() {
                out.push(Mark { pts: vec![p[0]], w: vec![w], tone });
                continue;
            }
            let step = (w * 0.75).clamp(0.4, 3.0).max(total / MAX_PATH_PTS as f64);
            let p = resample_keep_corners(&p, step);
            let n = p.len();
            let mut s = vec![0.0; n];
            for i in 1..n {
                s[i] = s[i - 1] + p[i].dist(p[i - 1]);
            }
            let len = s[n - 1].max(1e-9);
            let taper = match cap {
                Some(c) => ((o.taper.0 * len).min(c) / len, (o.taper.1 * len).min(c) / len),
                None => o.taper,
            };
            let lam = (6.0 * w).max(18.0);
            let lam_w = (4.0 * w).max(10.0);
            // A second pass lies a little to one side.
            let side = if pass > 0 { (rnd(seed, 3) - 0.5) * w * 0.9 } else { 0.0 };
            let mut pts = Vec::with_capacity(n);
            let mut ws = Vec::with_capacity(n);
            for i in 0..n {
                let t = (p[(i + 1).min(n - 1)] - p[i.saturating_sub(1)]).norm();
                let nrm = t.perp();
                let off = o.wobble * 1.8 * noise::fbm(s[i] / lam, 0.37 * k as f64, seed, 2) + side;
                pts.push(p[i] + nrm * off);
                let jitter = 1.0 + 0.12 * noise::fbm(s[i] / lam_w + 31.7, 5.1, seed ^ 0x55, 2);
                ws.push(w * pressure(s[i] / len, taper.0, taper.1) * jitter.max(0.2));
            }
            out.push(Mark { pts, w: ws, tone });
        }
    }
    out
}

/// A stroke that tapers to its ends (line(taper=)): the marks of `paths`, with no wobble.
pub fn tapered(paths: &[(Vec<V2>, bool)], width: f64, taper: (f64, f64), tol: f64) -> Region {
    let mut marks = Vec::new();
    for (pts, closed) in paths {
        let mut p = dedup(pts);
        if *closed && p.len() >= 3 {
            p.push(p[0]);
        }
        if p.len() < 2 {
            marks.push(Mark { pts: p, w: vec![width], tone: 1.0 });
            continue;
        }
        let total: f64 = p.windows(2).map(|s| s[0].dist(s[1])).sum();
        let step = (width * 0.5).clamp(0.25, 2.0).max(total / MAX_PATH_PTS as f64);
        let p = resample_keep_corners(&p, step);
        let n = p.len();
        let mut s = vec![0.0; n];
        for i in 1..n {
            s[i] = s[i - 1] + p[i].dist(p[i - 1]);
        }
        let len = s[n - 1].max(1e-9);
        let w: Vec<f64> = s.iter().map(|x| width * pressure(x / len, taper.0, taper.1)).collect();
        marks.push(Mark { pts: p, w, tone: 1.0 });
    }
    marks_region(&marks, tol)
}

/// How hatch() shades an area.
#[derive(Clone, Copy, Debug)]
pub struct HatchOpts {
    pub angle: f64,
    /// The tone where the fade starts and where it ends (the same for an even tone).
    pub tone: (f64, f64),
    /// The direction the tone runs from its first value to its second, degrees.
    pub fade: f64,
    /// A second layer at `angle` plus this many degrees.
    pub cross: Option<f64>,
    pub width: f64,
    pub gap: Option<f64>,
    pub len: Option<f64>,
    pub seed: u64,
    /// How far short of the outline each row of strokes may stop, canvas units (each row at its
    /// own point, at most a fifth of the row), so a patch ends raggedly instead of on a ruled edge.
    pub fray: f64,
}

/// A row of strokes from `s0` to `s1`, its ends pulled in by up to `fray` each, by its own draws.
fn frayed(s0: f64, s1: f64, fray: f64, seed: u64) -> (f64, f64) {
    let f = fray.min(0.2 * (s1 - s0)).max(0.0);
    (s0 + rnd(seed, 0xF0) * f, s1 - rnd(seed, 0xF1) * f)
}

/// The stroke darkness used for tone `t`: light areas get lighter strokes, kept close together,
/// as a pencil pressed lightly greys the paper evenly instead of leaving sparse dark scratches.
fn stroke_tone(t: f64) -> f64 {
    (0.06 + 0.79 * t).clamp(0.0, 1.0)
}

/// Line spacing that gives tone `t` with strokes `w` wide. Sparse dark lines look darker than
/// the share of paper they cover, so light tones cover less than in proportion.
fn spacing(t: f64, w: f64) -> f64 {
    let cover = t.clamp(0.02, 1.0).powf(1.4);
    0.72 * w * stroke_tone(t) / (0.62 * cover)
}

impl HatchOpts {
    pub fn spacing(&self) -> f64 {
        self.gap.unwrap_or_else(|| spacing(self.tone.0.max(self.tone.1).clamp(0.0, 1.0), self.width))
    }
    pub fn stroke_len(&self) -> f64 {
        self.len.unwrap_or(24.0 * self.width + 16.0)
    }
    fn layers(&self) -> Vec<f64> {
        let mut l = vec![self.angle];
        if let Some(c) = self.cross {
            l.push(self.angle + c);
        }
        l
    }
    /// About how many strokes hatching `b` makes.
    pub fn estimate(&self, b: &Rect) -> f64 {
        let (g, len) = (self.spacing(), self.stroke_len());
        let mut n = 0.0;
        for a in self.layers() {
            let (d, nrm) = (v2(1.0, 0.0).rot(a), v2(1.0, 0.0).rot(a).perp());
            let (o0, o1) = span(b, nrm);
            let (s0, s1) = span(b, d);
            n += ((o1 - o0) / g + 1.0) * ((s1 - s0) / len + 1.0);
        }
        n
    }
}

/// The extent of a box along direction `d`.
fn span(b: &Rect, d: V2) -> (f64, f64) {
    let cs = [b.min, v2(b.max.x, b.min.y), b.max, v2(b.min.x, b.max.y)];
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in cs {
        let x = c.dot(d);
        lo = lo.min(x);
        hi = hi.max(x);
    }
    (lo, hi)
}

/// Hatching strokes over a clean region (they may reach a little past its edge; the renderer
/// clips them to it). Fails when the strokes would be too many.
pub fn hatch_marks(r: &Region, o: &HatchOpts) -> Result<Vec<Mark>, String> {
    let b = r.bbox();
    let tmax = o.tone.0.max(o.tone.1).clamp(0.0, 1.0);
    if b.is_empty() || tmax <= 0.0 {
        return Ok(Vec::new());
    }
    let est = o.estimate(&b);
    if !(est <= MAX_MARKS as f64) {
        return Err(format!(
            "about {:.0} strokes (gap {}, len {}, over a box {} x {}); at most {}: raise gap= or len=, lower tone=, or hatch a smaller part",
            est.min(1e15),
            crate::lang::value::fmt_num(o.spacing()),
            crate::lang::value::fmt_num(o.stroke_len()),
            crate::lang::value::fmt_num(b.w()),
            crate::lang::value::fmt_num(b.h()),
            MAX_MARKS
        ));
    }
    let g = o.spacing();
    let len = o.stroke_len();
    let w = o.width;
    // The tone across the box, along the fade direction (as linear(angle=) runs).
    let fd = v2(1.0, 0.0).rot(o.fade);
    let (f0, f1) = span(&b, fd);
    let tone_at = |p: V2| -> f64 {
        let u = if f1 - f0 > 1e-12 { ((p.dot(fd) - f0) / (f1 - f0)).clamp(0.0, 1.0) } else { 0.0 };
        (o.tone.0 + (o.tone.1 - o.tone.0) * u).clamp(0.0, 1.0)
    };
    let g_max = spacing(tmax, w);
    // The tone below which a stroke is dropped, for a stroke's random draw `q`: where the share
    // of strokes a tone keeps, g_max / spacing(t), which grows with t, reaches q.
    let keep_tone = |q: f64| -> f64 {
        let (mut lo, mut hi) = (0.0, tmax);
        for _ in 0..24 {
            let m = 0.5 * (lo + hi);
            if g_max / spacing(m, w) < q {
                lo = m;
            } else {
                hi = m;
            }
        }
        hi
    };
    let edges: Vec<(V2, V2)> = r.contours.iter().filter(|c| c.len() >= 3).flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()]))).collect();
    let mut out = Vec::new();
    for (layer, a) in o.layers().into_iter().enumerate() {
        let d = v2(1.0, 0.0).rot(a);
        let nrm = d.perp();
        let (o0, o1) = span(&b, nrm);
        let lines = ((o1 - o0) / g).ceil().max(1.0) as usize;
        let lseed = noise::mix64(o.seed ^ (layer as u64 + 1) * 0x9E37);
        // Line offsets, jittered but still in order.
        let offs: Vec<f64> = (0..lines).map(|j| o0 + (j as f64 + 0.5 + (rnd(lseed, j as u64) - 0.5) * 0.5) * g).collect();
        // Where each line crosses the outline, bucketed by line.
        let mut cross: Vec<Vec<f64>> = vec![Vec::new(); lines];
        for &(p, q) in &edges {
            let (hp, hq) = (p.dot(nrm), q.dot(nrm));
            let (lo, hi) = (hp.min(hq), hp.max(hq));
            let j0 = offs.partition_point(|&x| x < lo);
            let j1 = offs.partition_point(|&x| x < hi);
            for j in j0..j1 {
                let oj = offs[j];
                if (hp > oj) != (hq > oj) {
                    let t = (hp - oj) / (hp - hq);
                    cross[j].push(p.lerp(q, t).dot(d));
                }
            }
        }
        for (j, xs) in cross.iter_mut().enumerate() {
            xs.sort_by(|x, y| x.total_cmp(y));
            let base = nrm * offs[j];
            let mut k = 0u64;
            for iv in xs.chunks_exact(2) {
                let sseed = noise::mix64(lseed ^ (j as u64) << 20);
                let (s0, s1) = frayed(iv[0], iv[1], o.fray, noise::mix64(sseed ^ k));
                let span_len = s1 - s0;
                if span_len < w * 0.5 {
                    continue;
                }
                // Strokes of about `len` along the span, staggered from line to line.
                let mut pieces: Vec<(f64, f64)> = Vec::new();
                if span_len < len * 0.75 {
                    pieces.push((s0, s1));
                } else {
                    let mut pos = s0 - rnd(sseed, k) * len * 0.6;
                    k += 1;
                    while pos < s1 {
                        let l = len * (0.55 + 0.9 * rnd(sseed, k));
                        let gap = len * (-0.12 + 0.3 * rnd(sseed, k + 1));
                        k += 2;
                        let (a0, a1) = (pos.max(s0), (pos + l).min(s1));
                        if a1 - a0 > (w * 1.5).max(len * 0.15) {
                            pieces.push((a0, a1));
                        }
                        pos += l + gap;
                    }
                }
                for (a0, a1) in pieces {
                    let r0 = rnd(sseed, 1000 + k);
                    let r1 = rnd(sseed, 2000 + k);
                    let r2 = rnd(sseed, 3000 + k);
                    let r3 = rnd(sseed, 4000 + k);
                    let r4 = rnd(sseed, 5000 + k);
                    k += 1;
                    // Ends fall a little short of the outline, by different amounts.
                    let l = a1 - a0;
                    let e0 = r0 * (2.0 * w).min(0.12 * l);
                    let e1 = r1 * (2.0 * w).min(0.12 * l);
                    let (a0, a1) = (a0 + e0, a1 - e1);
                    let side = (r2 - 0.5) * 0.25 * g;
                    let mut pa = base + d * a0 + nrm * side;
                    let mut pb = base + d * a1 + nrm * side;
                    // A slight turn of the wrist.
                    let mid = pa.lerp(pb, 0.5);
                    let rot = (r4 - 0.5) * 3.6;
                    pa = mid + (pa - mid).rot(rot);
                    pb = mid + (pb - mid).rot(rot);
                    // The heavy end goes on the darker side.
                    let (mut ta, mut tb) = (tone_at(pa), tone_at(pb));
                    if ta < tb {
                        std::mem::swap(&mut pa, &mut pb);
                        std::mem::swap(&mut ta, &mut tb);
                    }
                    // Lighter areas get fewer strokes: as many as their tone needs, relative to
                    // the darkest. A stroke is drawn where the tone is at least the one at
                    // which it would be dropped, so strokes that run into a fade lift off there.
                    let tq = keep_tone(r3);
                    if ta < tq || ta <= 0.0 {
                        continue;
                    }
                    if tb < tq {
                        pb = pa.lerp(pb, (ta - tq) / (ta - tb));
                    }
                    let sl = pa.dist(pb);
                    if sl < (w * 1.5).max(len * 0.1) {
                        continue;
                    }
                    let tm = tone_at(pa.lerp(pb, 0.5));
                    let m = ((sl / (w * 3.0).max(sl / HATCH_PTS as f64)).ceil() as usize).clamp(2, HATCH_PTS);
                    let bow = (rnd(sseed, 6000 + k) - 0.5) * 0.04 * sl;
                    let dn = (pb - pa).norm().perp();
                    let mut pts = Vec::with_capacity(m);
                    let mut ws = Vec::with_capacity(m);
                    for i in 0..m {
                        let t = i as f64 / (m - 1) as f64;
                        let p = pa.lerp(pb, t) + dn * (bow * 4.0 * t * (1.0 - t));
                        let local = (tone_at(p) / tm.max(1e-6)).clamp(0.3, 1.4);
                        pts.push(p);
                        // A flick: it lands with weight and lifts off to a point.
                        let land = 0.5 + 0.5 * (t / 0.12).min(1.0);
                        let lift = ((1.0 - t) / 0.4).min(1.0).powf(0.8);
                        ws.push(w * land.min(lift) * (0.55 + 0.45 * local));
                    }
                    let tone = (stroke_tone(tm) * (0.85 + 0.3 * rnd(sseed, 7000 + k))).clamp(0.0, 1.0) as f32;
                    out.push(Mark { pts, w: ws, tone });
                }
            }
        }
    }
    Ok(out)
}

/// A coarse map of which points lie inside a region, for cutting stroke paths to it (the
/// renderer clips the strokes exactly; this only says where they run).
struct InsideGrid {
    x0: f64,
    y0: f64,
    cell: f64,
    w: usize,
    h: usize,
    bits: Vec<bool>,
}

impl InsideGrid {
    fn new(r: &Region, b: &Rect) -> InsideGrid {
        let cell = (b.w().max(b.h()) / 800.0).max(0.25);
        let w = (b.w() / cell).ceil() as usize + 1;
        let h = (b.h() / cell).ceil() as usize + 1;
        let mut bits = vec![false; w * h];
        let mut xs: Vec<(f64, i32)> = Vec::new();
        for row in 0..h {
            let y = b.min.y + (row as f64 + 0.5) * cell;
            xs.clear();
            for c in &r.contours {
                for i in 0..c.len() {
                    let (p, q) = (c[i], c[(i + 1) % c.len()]);
                    if (p.y <= y) != (q.y <= y) {
                        let t = (y - p.y) / (q.y - p.y);
                        xs.push((p.x + t * (q.x - p.x), if q.y > p.y { 1 } else { -1 }));
                    }
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut wind, mut start) = (0, 0.0);
            for &(x, d) in &xs {
                let before = wind;
                wind += d;
                if before == 0 && wind != 0 {
                    start = x;
                } else if before != 0 && wind == 0 {
                    let c0 = (((start - b.min.x) / cell).floor().max(0.0) as usize).min(w);
                    let c1 = (((x - b.min.x) / cell).ceil().max(0.0) as usize).min(w);
                    bits[row * w + c0..row * w + c1].iter_mut().for_each(|v| *v = true);
                }
            }
        }
        InsideGrid { x0: b.min.x, y0: b.min.y, cell, w, h, bits }
    }
    fn inside(&self, p: V2) -> bool {
        let (cx, cy) = ((p.x - self.x0) / self.cell, (p.y - self.y0) / self.cell);
        if !(cx >= 0.0 && cy >= 0.0) || cx as usize >= self.w || cy as usize >= self.h {
            return false;
        }
        self.bits[cy as usize * self.w + cx as usize]
    }
}

/// The point at arc length `s` along a polyline with cumulative lengths `cum`, and the
/// direction there.
fn at_length(q: &[V2], cum: &[f64], s: f64) -> (V2, V2) {
    let i = cum.partition_point(|&c| c < s).clamp(1, q.len() - 1);
    let seg = (cum[i] - cum[i - 1]).max(1e-12);
    let t = ((s - cum[i - 1]) / seg).clamp(0.0, 1.0);
    (q[i - 1].lerp(q[i], t), (q[i] - q[i - 1]).norm())
}

/// Hatching whose strokes run alongside a guide line (a lock's flow) instead of in straight
/// rows: copies of the guide, offset across the part `gap` apart, cut where they leave it and
/// broken into strokes as hatch() makes them. Each stroke bends with the guide.
pub fn hatch_along(r: &Region, o: &HatchOpts, guide: &[V2]) -> Result<Vec<Mark>, String> {
    let b = r.bbox();
    let tmax = o.tone.0.max(o.tone.1).clamp(0.0, 1.0);
    if b.is_empty() || tmax <= 0.0 {
        return Ok(Vec::new());
    }
    let gd = dedup(guide);
    if gd.len() < 2 {
        return Err("along= needs at least two different points".into());
    }
    let g = o.spacing();
    let len = o.stroke_len();
    let w = o.width;
    // The guide, run on along its end directions so its copies cross the whole part.
    let n0 = gd.len();
    let reach = b.w().hypot(b.h()) + g;
    let mut path = vec![gd[0] + (gd[0] - gd[1]).norm() * reach];
    path.extend_from_slice(&gd);
    path.push(gd[n0 - 1] + (gd[n0 - 1] - gd[n0 - 2]).norm() * reach);
    let step = (len / 8.0).min(g).clamp(0.25, 4.0);
    let c = super::curve::resample(&path, ((path.windows(2).map(|s| s[0].dist(s[1])).sum::<f64>() / step).ceil() as usize).clamp(2, 20_000), false);
    let m = c.len();
    let nrm: Vec<V2> = (0..m).map(|i| (c[(i + 1).min(m - 1)] - c[i.saturating_sub(1)]).norm().perp()).collect();
    // How far across the part reaches: each outline point measured from the nearest guide point.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for ct in &r.contours {
        for &v in ct {
            let (mut best, mut bi) = (f64::INFINITY, 0);
            for (i, p) in c.iter().enumerate() {
                let d = p.dist(v);
                if d < best {
                    best = d;
                    bi = i;
                }
            }
            let off = (v - c[bi]).dot(nrm[bi]);
            lo = lo.min(off);
            hi = hi.max(off);
        }
    }
    let lines = (((hi - lo) / g).ceil() + 1.0).max(1.0);
    if !(lines * m as f64 <= 20_000_000.0) {
        return Err(format!("about {:.0} lines of strokes along the guide; raise gap= or hatch a smaller part", lines.min(1e15)));
    }
    let lines = lines as usize;
    let grid = InsideGrid::new(r, &b);
    let fd = v2(1.0, 0.0).rot(o.fade);
    let (f0, f1) = span(&b, fd);
    let tone_at = |p: V2| -> f64 {
        let u = if f1 - f0 > 1e-12 { ((p.dot(fd) - f0) / (f1 - f0)).clamp(0.0, 1.0) } else { 0.0 };
        (o.tone.0 + (o.tone.1 - o.tone.0) * u).clamp(0.0, 1.0)
    };
    let g_max = spacing(tmax, w);
    let keep_tone = |q: f64| -> f64 {
        let (mut a, mut z) = (0.0, tmax);
        for _ in 0..24 {
            let mid = 0.5 * (a + z);
            if g_max / spacing(mid, w) < q {
                a = mid;
            } else {
                z = mid;
            }
        }
        z
    };
    let lseed = noise::mix64(o.seed ^ 0xA10C);
    let mut out = Vec::new();
    let mut q: Vec<V2> = Vec::with_capacity(m);
    let mut cum: Vec<f64> = Vec::with_capacity(m);
    for j in 0..lines {
        let off = lo - 0.5 * g + (j as f64 + 0.5 + (rnd(lseed, j as u64) - 0.5) * 0.5) * g;
        // The runs of this copy that lie inside the part; a copy folding back on itself (on the
        // inside of a tight bend) stops there.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start: Option<usize> = None;
        q.clear();
        for i in 0..m {
            q.push(c[i] + nrm[i] * off);
            let folds = i > 0 && (q[i] - q[i - 1]).dot(c[i] - c[i - 1]) <= 0.0;
            let ok = !folds && grid.inside(q[i]);
            match (ok, start) {
                (true, None) => start = Some(i.saturating_sub(1)),
                (false, Some(s)) => {
                    runs.push((s, i.min(m - 1)));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            runs.push((s, m - 1));
        }
        let sseed = noise::mix64(lseed ^ (j as u64) << 20);
        let mut k = 0u64;
        for (r0, r1) in runs {
            if r1 <= r0 {
                continue;
            }
            let run = &q[r0..=r1];
            cum.clear();
            cum.push(0.0);
            for s in run.windows(2) {
                let last = *cum.last().unwrap_or(&0.0);
                cum.push(last + s[0].dist(s[1]));
            }
            let (t0, t1) = frayed(0.0, *cum.last().unwrap_or(&0.0), o.fray, noise::mix64(sseed ^ k));
            let span_len = t1 - t0;
            if span_len < w * 0.5 {
                continue;
            }
            let mut pieces: Vec<(f64, f64)> = Vec::new();
            if span_len < len * 0.75 {
                pieces.push((t0, t1));
            } else {
                let mut pos = t0 - rnd(sseed, k) * len * 0.6;
                k += 1;
                while pos < t1 {
                    let l = len * (0.55 + 0.9 * rnd(sseed, k));
                    let gap = len * (-0.12 + 0.3 * rnd(sseed, k + 1));
                    k += 2;
                    let (a0, a1) = (pos.max(t0), (pos + l).min(t1));
                    if a1 - a0 > (w * 1.5).max(len * 0.15) {
                        pieces.push((a0, a1));
                    }
                    pos += l + gap;
                }
            }
            for (a0, a1) in pieces {
                let (r0r, r1r, r2r, r3r) = (rnd(sseed, 1000 + k), rnd(sseed, 2000 + k), rnd(sseed, 3000 + k), rnd(sseed, 4000 + k));
                k += 1;
                let l = a1 - a0;
                let (mut s0, mut s1) = (a0 + r0r * (2.0 * w).min(0.12 * l), a1 - r1r * (2.0 * w).min(0.12 * l));
                let side = (r2r - 0.5) * 0.25 * g;
                // The heavy end goes on the darker side.
                let (ta0, tb0) = (tone_at(at_length(run, &cum, s0).0), tone_at(at_length(run, &cum, s1).0));
                let flip = ta0 < tb0;
                if flip {
                    std::mem::swap(&mut s0, &mut s1);
                }
                let (ta, tb) = if flip { (tb0, ta0) } else { (ta0, tb0) };
                let tq = keep_tone(r3r);
                if ta < tq || ta <= 0.0 {
                    continue;
                }
                if tb < tq {
                    s1 = s0 + (s1 - s0) * (ta - tq) / (ta - tb);
                }
                let sl = (s1 - s0).abs();
                if sl < (w * 1.5).max(len * 0.1) {
                    continue;
                }
                let tm = tone_at(at_length(run, &cum, 0.5 * (s0 + s1)).0);
                let np = ((sl / (w * 3.0).max(sl / HATCH_PTS as f64)).ceil() as usize).clamp(2, HATCH_PTS);
                let mut pts = Vec::with_capacity(np);
                let mut ws = Vec::with_capacity(np);
                for i in 0..np {
                    let t = i as f64 / (np - 1) as f64;
                    let (p, d) = at_length(run, &cum, s0 + (s1 - s0) * t);
                    let p = p + d.perp() * side;
                    let local = (tone_at(p) / tm.max(1e-6)).clamp(0.3, 1.4);
                    pts.push(p);
                    let land = 0.5 + 0.5 * (t / 0.12).min(1.0);
                    let lift = ((1.0 - t) / 0.4).min(1.0).powf(0.8);
                    ws.push(w * land.min(lift) * (0.55 + 0.45 * local));
                }
                let tone = (stroke_tone(tm) * (0.85 + 0.3 * rnd(sseed, 7000 + k))).clamp(0.0, 1.0) as f32;
                out.push(Mark { pts, w: ws, tone });
                if out.len() > MAX_MARKS {
                    return Err(format!("more than {} strokes; raise gap= or len=, lower tone=, or hatch a smaller part", MAX_MARKS));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{shapes, signed_area};

    #[test]
    fn a_tapered_line_comes_to_points() {
        let r = tapered(&[(vec![v2(0.0, 0.0), v2(100.0, 0.0)], false)], 4.0, (1.0, 1.0), 0.01);
        let b = r.bbox();
        assert!(b.h() <= 4.01 && b.h() > 3.0, "{:?}", b);
        // A spindle: well under the area of the 100 x 4 bar it fits in.
        assert!(r.area() > 150.0 && r.area() < 340.0, "{}", r.area());
    }

    #[test]
    fn a_tapered_line_has_no_cuts() {
        // Cracks of no width ran in from the sides of a gently bent one, which a stroke drew as ticks.
        let bent = |x: f64| -> Vec<V2> { (0..=40).map(|i| v2(x + 6.0 * (i as f64 * 0.15).sin(), i as f64 * 15.0)).collect() };
        let len: f64 = bent(0.0).windows(2).map(|s| s[0].dist(s[1])).sum();
        let r = tapered(&[(bent(0.0), false)], 44.0, (0.0, 0.25), 0.05);
        assert_eq!(r.contours.len(), 1);
        // Down one side and up the other, and the round end. A crack goes in to the middle, 22, and
        // out again; half of that is left for the bends.
        assert!(r.perimeter() < 2.0 * len + 22.0 * std::f64::consts::PI + 22.0, "{} round {}", r.perimeter(), len);
        // Two that cross: one piece, and drawn in by less than the half width still whole.
        let two = tapered(&[(bent(0.0), false), (vec![v2(-150.0, 200.0), v2(150.0, 330.0)], false)], 44.0, (0.0, 0.25), 0.05);
        assert_eq!(two.contours.len(), 1);
        let thin = crate::geom::stroke::offset(&two, -6.0, crate::geom::stroke::Join::Round, 0.05);
        assert_eq!(thin.contours.len(), 1);
        assert!(thin.area() > two.area() - 6.0 * two.perimeter(), "{} of {}", thin.area(), two.area());
        // The gap between two that stand apart stays, and so does the hole in a loop.
        assert_eq!(tapered(&[(bent(0.0), false), (bent(44.5), false)], 44.0, (0.0, 0.25), 0.05).contours.len(), 2);
        let circle: Vec<V2> = (0..72).map(|i| v2(50.0, 0.0).rot(i as f64 * 5.0)).collect();
        let ring = tapered(&[(circle, true)], 20.0, (0.0, 0.0), 0.05);
        let hole: f64 = ring.contours.iter().map(|c| signed_area(c)).fold(0.0, f64::min);
        assert!((hole / (1600.0 * std::f64::consts::PI) + 1.0).abs() < 0.01, "{}", hole);
    }

    #[test]
    fn hatching_along_a_curve_follows_it() {
        // A thick half ring, hatched along its middle arc: every stroke runs round the ring,
        // across the radius, and stays in it.
        let arc = |r: f64| -> Vec<V2> { (0..=40).map(|i| v2(0.0, 0.0) + v2(1.0, 0.0).rot(180.0 * i as f64 / 40.0) * r).collect() };
        let mut c = arc(120.0);
        c.extend(arc(80.0).into_iter().rev());
        if signed_area(&c) < 0.0 {
            c.reverse();
        }
        let region = Region { contours: vec![c] };
        let o = HatchOpts { angle: 0.0, tone: (0.6, 0.6), fade: 90.0, cross: None, width: 1.0, gap: None, len: None, seed: 1, fray: 0.0 };
        let m = hatch_along(&region, &o, &arc(100.0)).unwrap();
        assert!(m.len() > 50, "{}", m.len());
        for mk in &m {
            let (a, b) = (mk.pts[0], *mk.pts.last().unwrap());
            let mid = mk.pts[mk.pts.len() / 2];
            let along = (b - a).norm();
            assert!(along.dot(mid.norm()).abs() < 0.35, "a stroke at {:?} runs {:?}, not round the ring", mid, along);
            assert!(mid.len() > 74.0 && mid.len() < 126.0 && mid.y > -6.0, "a stroke at {:?} is outside the ring", mid);
        }
        assert_eq!(m, hatch_along(&region, &o, &arc(100.0)).unwrap(), "the same seed draws the same strokes");
    }

    #[test]
    fn a_corner_stays_sharp() {
        // A V: the resampled centreline keeps its tip as a point.
        let p = resample_keep_corners(&[v2(0.0, 0.0), v2(10.0, 30.0), v2(20.0, 0.0)], 1.0);
        assert!(p.iter().any(|q| q.dist(v2(10.0, 30.0)) < 1e-9));
    }

    #[test]
    fn pencil_marks_follow_the_path() {
        let o = PencilOpts { width: 2.0, taper: (0.3, 0.3), taper_max: None, wobble: 0.5, tone: 0.8, seed: 3, passes: 1 };
        let m = pencil_marks(&[(vec![v2(0.0, 0.0), v2(50.0, 0.0)], false)], &o);
        assert_eq!(m.len(), 1);
        assert!(m[0].pts.iter().all(|p| p.y.abs() < 2.0 && p.x > -0.5 && p.x < 50.5));
        // Tapered ends, full width in the middle.
        assert!(m[0].w[0] < 0.1 && *m[0].w.last().unwrap() < 0.1);
        assert!(m[0].w[m[0].w.len() / 2] > 1.2);
        // The same seed draws the same stroke.
        assert_eq!(m, pencil_marks(&[(vec![v2(0.0, 0.0), v2(50.0, 0.0)], false)], &o));
    }

    #[test]
    fn the_default_taper_thins_only_the_ends() {
        // A long line: thin only within six widths of each end, full weight everywhere else.
        let o = PencilOpts { width: 2.0, taper: (0.3, 0.3), taper_max: Some(12.0), wobble: 0.0, tone: 0.8, seed: 3, passes: 1 };
        let m = &pencil_marks(&[(vec![v2(0.0, 0.0), v2(400.0, 0.0)], false)], &o)[0];
        assert!(m.w[0] < 0.1 && *m.w.last().unwrap() < 0.1, "still pointed at the ends");
        for (p, w) in m.pts.iter().zip(&m.w) {
            if p.x > 14.0 && p.x < 386.0 {
                assert!(*w > 1.3, "thin at x {}: {}", p.x, w);
            }
        }
        // A closed outline: its ends cross-fade over the overlap, so it has no faint gap. The
        // widest coverage within each tenth of the way round stays near full width.
        let circle: Vec<V2> = (0..72).map(|i| v2(50.0, 0.0).rot(i as f64 * 5.0)).collect();
        let m = &pencil_marks(&[(circle, true)], &o)[0];
        for k in 0..36 {
            let (a0, a1) = (k as f64 * 10.0 - 180.0, k as f64 * 10.0 - 170.0);
            let best = m.pts.iter().zip(&m.w).filter(|(p, _)| { let a = p.y.atan2(p.x).to_degrees(); a >= a0 && a < a1 }).map(|(_, w)| *w).fold(0.0, f64::max);
            assert!(best > 1.3, "faint at {} degrees: {}", a0, best);
        }
    }

    #[test]
    fn hatching_stays_near_the_shape_and_is_capped() {
        let r = shapes::ellipse(40.0, 25.0, 0.05);
        let o = HatchOpts { angle: 60.0, tone: (0.5, 0.5), fade: 90.0, cross: None, width: 1.0, gap: None, len: None, seed: 1, fray: 0.0 };
        let m = hatch_marks(&r, &o).unwrap();
        assert!(m.len() > 20);
        let b = r.bbox().grow(1.0);
        for mk in &m {
            for p in &mk.pts {
                assert!(p.x >= b.min.x && p.x <= b.max.x && p.y >= b.min.y && p.y <= b.max.y, "{:?}", p);
            }
        }
        let crossed = hatch_marks(&r, &HatchOpts { cross: Some(90.0), ..o }).unwrap();
        assert!(crossed.len() > m.len() * 3 / 2);
        let too_many = hatch_marks(&r, &HatchOpts { gap: Some(0.0001), ..o });
        assert!(too_many.is_err());
    }
}
