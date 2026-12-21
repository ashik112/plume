//! Pencil marks: strokes that swell and taper like a pencil pressed and lifted, along a centreline
//! that wobbles a little, and hatching that shades an area with rows of such strokes. A mark is
//! kept as its centreline with a width at each point, so the renderer can draw every mark at its
//! own darkness and crossing strokes build up as graphite does.

use super::curve::{arc_points, circle_segs};
use super::overlay::union_all;
use super::{signed_area, v2, Contour, Rect, Region, V2};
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

fn positive(mut c: Contour) -> Contour {
    if signed_area(&c) < 0.0 {
        c.reverse();
    }
    c
}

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

    /// Convex pieces whose union is the mark: a trapezoid per segment, a wedge per bend and a
    /// round cap at a blunt end. All are positively oriented, so the rasterizer can draw them
    /// as they are and the overlay can unite them.
    pub fn pieces(&self, tol: f64, out: &mut Vec<Contour>) {
        let n = self.pts.len().min(self.w.len());
        if n == 0 {
            return;
        }
        let wmax = self.w[..n].iter().copied().fold(0.0f64, f64::max);
        if !(wmax > 0.0) || !wmax.is_finite() {
            return;
        }
        if n == 1 {
            out.push(disc(self.pts[0], self.w[0] / 2.0, tol));
            return;
        }
        let tiny = wmax * 1e-6;
        for i in 0..n - 1 {
            let (a, b) = (self.pts[i], self.pts[i + 1]);
            let d = (b - a).norm();
            if d.len() == 0.0 {
                continue;
            }
            let nl = d.perp();
            let (ha, hb) = (self.w[i] / 2.0, self.w[i + 1] / 2.0);
            let c = match (ha > tiny, hb > tiny) {
                (true, true) => vec![a + nl * ha, a - nl * ha, b - nl * hb, b + nl * hb],
                (false, true) => vec![a, b - nl * hb, b + nl * hb],
                (true, false) => vec![a + nl * ha, a - nl * ha, b],
                (false, false) => continue,
            };
            out.push(positive(c));
        }
        // Fill the outside of every bend.
        for i in 1..n - 1 {
            let hw = self.w[i] / 2.0;
            if hw <= tiny {
                continue;
            }
            let (a, c, b) = (self.pts[i - 1], self.pts[i], self.pts[i + 1]);
            let (d0, d1) = ((c - a).norm(), (b - c).norm());
            let turn = d0.cross(d1);
            let dot = d0.dot(d1);
            if turn.abs() < 1e-12 && dot > 0.0 {
                continue;
            }
            let side = if turn > 0.0 { -1.0 } else { 1.0 };
            let o0 = d0.perp() * (hw * side);
            let o1 = d1.perp() * (hw * side);
            let theta = turn.atan2(dot).abs();
            if theta > 0.3 && hw * (1.0 - (theta / 2.0).cos()) > tol * 0.25 {
                let a0 = o0.y.atan2(o0.x).to_degrees();
                let a1 = a0 + turn.atan2(dot).to_degrees();
                let mut w = vec![c];
                w.extend(arc_points(c, hw, hw, a0, a1, tol));
                out.push(positive(w));
            } else {
                out.push(positive(vec![c, c + o0, c + o1]));
            }
        }
        // Blunt ends get a round cap; tapered ends already come to a point.
        for &i in &[0, n - 1] {
            if self.w[i] > wmax * 0.3 {
                out.push(disc(self.pts[i], self.w[i] / 2.0, tol));
            }
        }
    }
}

/// The area the marks cover, as one clean region.
pub fn marks_region(marks: &[Mark], tol: f64) -> Region {
    let mut pieces = Vec::new();
    for m in marks {
        m.pieces(tol, &mut pieces);
    }
    union_all(&pieces)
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
            if *closed && p.len() >= 3 {
                let n = p.len();
                let s0 = (rnd(seed, 2) * n as f64) as usize % n;
                p.rotate_left(s0);
                let per: f64 = (0..n).map(|i| p[i].dist(p[(i + 1) % n])).sum();
                let mut over = (0.03 * per + w).min(0.2 * per);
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
                let jitter = 1.0 + 0.3 * noise::fbm(s[i] / lam_w + 31.7, 5.1, seed ^ 0x55, 2);
                ws.push(w * pressure(s[i] / len, o.taper.0, o.taper.1) * jitter.max(0.2));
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
}

/// The stroke darkness used for tone `t`: light areas get lighter strokes as well as fewer.
fn stroke_tone(t: f64) -> f64 {
    (0.3 + 0.55 * t).clamp(0.0, 1.0)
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
                let (s0, s1) = (iv[0], iv[1]);
                let span_len = s1 - s0;
                if span_len < w * 0.5 {
                    continue;
                }
                let sseed = noise::mix64(lseed ^ (j as u64) << 20);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::shapes;

    #[test]
    fn a_tapered_line_comes_to_points() {
        let r = tapered(&[(vec![v2(0.0, 0.0), v2(100.0, 0.0)], false)], 4.0, (1.0, 1.0), 0.01);
        let b = r.bbox();
        assert!(b.h() <= 4.01 && b.h() > 3.0, "{:?}", b);
        // A spindle: well under the area of the 100 x 4 bar it fits in.
        assert!(r.area() > 150.0 && r.area() < 340.0, "{}", r.area());
    }

    #[test]
    fn a_corner_stays_sharp() {
        // A V: the resampled centreline keeps its tip as a point.
        let p = resample_keep_corners(&[v2(0.0, 0.0), v2(10.0, 30.0), v2(20.0, 0.0)], 1.0);
        assert!(p.iter().any(|q| q.dist(v2(10.0, 30.0)) < 1e-9));
    }

    #[test]
    fn pencil_marks_follow_the_path() {
        let o = PencilOpts { width: 2.0, taper: (0.3, 0.3), wobble: 0.5, tone: 0.8, seed: 3, passes: 1 };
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
    fn hatching_stays_near_the_shape_and_is_capped() {
        let r = shapes::ellipse(40.0, 25.0, 0.05);
        let o = HatchOpts { angle: 60.0, tone: (0.5, 0.5), fade: 90.0, cross: None, width: 1.0, gap: None, len: None, seed: 1 };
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
