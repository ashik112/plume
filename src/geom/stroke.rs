//! Strokes and offsets. A stroke is built as the union of simple convex pieces (a quad per edge,
//! a wedge per corner and a cap at each open end), all positively oriented, in one overlay. That
//! is exact where hand-written offset code is fragile: very short edges, cusps, a path doubling
//! back on itself and a corner sharper than the width all come out right.

use super::curve::{arc_points, circle_segs};
use super::overlay::{self, union_all};
use super::{signed_area, v2, Contour, Region, V2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Round,
    Miter,
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug)]
pub struct StrokeStyle {
    pub width: f64,
    pub join: Join,
    pub cap: Cap,
    pub miter_limit: f64,
    pub tol: f64,
}

fn positive(mut c: Contour) -> Contour {
    if signed_area(&c) < 0.0 {
        c.reverse();
    }
    c
}

fn dedup(pts: &[V2], closed: bool) -> Vec<V2> {
    let mut out: Vec<V2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if !p.is_finite() {
            continue;
        }
        if out.last().is_none_or(|q| q.dist(p) > 1e-12) {
            out.push(p);
        }
    }
    if closed && out.len() > 1 && out[0].dist(out[out.len() - 1]) <= 1e-12 {
        out.pop();
    }
    out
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

/// The convex pieces whose union is the stroke of one polyline.
pub fn stroke_pieces(pts: &[V2], closed: bool, st: &StrokeStyle, out: &mut Vec<Contour>) {
    let hw = st.width.abs() / 2.0;
    if !(hw > 0.0) {
        return;
    }
    let p = dedup(pts, closed);
    let n = p.len();
    if n == 0 {
        return;
    }
    if n == 1 {
        match st.cap {
            Cap::Round => out.push(disc(p[0], hw, st.tol)),
            Cap::Square => {
                let c = p[0];
                out.push(vec![c + v2(-hw, -hw), c + v2(hw, -hw), c + v2(hw, hw), c + v2(-hw, hw)]);
            }
            Cap::Butt => {}
        }
        return;
    }
    let closed = closed && n >= 3;
    let nseg = if closed { n } else { n - 1 };
    // One quad per edge (squared-off ends extend the first and last).
    for i in 0..nseg {
        let (mut a, mut b) = (p[i], p[(i + 1) % n]);
        let d = (b - a).norm();
        if !closed && st.cap == Cap::Square {
            if i == 0 {
                a = a - d * hw;
            }
            if i == nseg - 1 {
                b = b + d * hw;
            }
        }
        let nl = d.perp() * hw;
        // With a and b as corners of their own: a side only passing through them can snap a grid step
        // off, leaving a crack down to the corner that the next offset grows into a bite.
        out.push(positive(vec![a + nl, a, a - nl, b - nl, b, b + nl]));
    }
    // A wedge filling the outside of every corner.
    let corners: Vec<usize> = if closed { (0..n).collect() } else { (1..n - 1).collect() };
    for i in corners {
        let (a, c, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let d0 = (c - a).norm();
        let d1 = (b - c).norm();
        let turn = d0.cross(d1);
        let dot = d0.dot(d1);
        if turn.abs() < 1e-12 && dot > 0.0 {
            continue; // straight on: the quads already meet exactly
        }
        // The outer side of a left turn is on the right.
        let side = if turn > 0.0 { -1.0 } else { 1.0 };
        let o0 = d0.perp() * (hw * side);
        let o1 = d1.perp() * (hw * side);
        let theta = turn.atan2(dot).abs(); // how far the path turns, 0..pi
        match st.join {
            Join::Round if hw * (1.0 - (theta / 2.0).cos()) > st.tol * 0.25 => {
                // Both offsets turn with the path, so the arc sweeps the signed turn.
                let a0 = o0.y.atan2(o0.x).to_degrees();
                let a1 = a0 + turn.atan2(dot).to_degrees();
                let mut w = vec![c];
                w.extend(arc_points(c, hw, hw, a0, a1, st.tol));
                out.push(positive(w));
            }
            Join::Miter => {
                let half = (theta / 2.0).cos();
                if half > 1e-9 && 1.0 / half <= st.miter_limit {
                    let tip = c + (o0 + o1).norm() * (hw / half);
                    out.push(positive(vec![c, c + o0, tip, c + o1]));
                } else {
                    out.push(positive(vec![c, c + o0, c + o1]));
                }
            }
            _ => out.push(positive(vec![c, c + o0, c + o1])),
        }
    }
    if !closed && st.cap == Cap::Round {
        out.push(disc(p[0], hw, st.tol));
        out.push(disc(p[n - 1], hw, st.tol));
    }
}

/// The stroke of several polylines as one clean region.
pub fn stroke(paths: &[(Vec<V2>, bool)], st: &StrokeStyle) -> Region {
    let mut pieces = Vec::new();
    for (pts, closed) in paths {
        stroke_pieces(pts, *closed, st, &mut pieces);
    }
    union_all(&pieces)
}

/// The most dashes one dashed stroke may have.
pub const MAX_DASHES: f64 = 200_000.0;

/// How many dash periods `pattern` makes along `paths` (infinite for a bad pattern).
pub fn dash_count(paths: &[(Vec<V2>, bool)], pattern: &[f64]) -> f64 {
    let total: f64 = pattern.iter().sum();
    let len: f64 = paths
        .iter()
        .map(|(p, closed)| p.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>() + if *closed && p.len() > 1 { p[p.len() - 1].dist(p[0]) } else { 0.0 })
        .sum();
    if total > 0.0 {
        len / total
    } else {
        f64::INFINITY
    }
}

/// Splits polylines into dashes. `pattern` alternates on and off lengths; `phase` shifts it.
/// A pattern that would make more than MAX_DASHES dashes leaves the lines whole.
pub fn dash(paths: &[(Vec<V2>, bool)], pattern: &[f64], phase: f64) -> Vec<(Vec<V2>, bool)> {
    let total: f64 = pattern.iter().sum();
    if pattern.is_empty() || !(total > 0.0) || pattern.iter().any(|x| *x < 0.0) || !(dash_count(paths, pattern) <= MAX_DASHES) {
        return paths.to_vec();
    }
    let mut out = Vec::new();
    for (pts, closed) in paths {
        let mut p = pts.clone();
        if *closed && !p.is_empty() {
            p.push(p[0]);
        }
        // Where in the pattern we start.
        let mut k = 0usize;
        let mut left = pattern[0];
        let mut ph = phase.rem_euclid(total);
        while ph > 0.0 {
            if ph >= left {
                ph -= left;
                k = (k + 1) % pattern.len();
                left = pattern[k];
            } else {
                left -= ph;
                ph = 0.0;
            }
        }
        let mut cur: Vec<V2> = Vec::new();
        if k % 2 == 0 && !p.is_empty() {
            cur.push(p[0]);
        }
        for w in p.windows(2) {
            let (mut a, b) = (w[0], w[1]);
            let mut seg = a.dist(b);
            while seg > 0.0 {
                if left >= seg {
                    left -= seg;
                    if k % 2 == 0 {
                        cur.push(b);
                    }
                    seg = 0.0;
                } else {
                    let m = a.lerp(b, left / seg);
                    seg -= left;
                    if k % 2 == 0 {
                        cur.push(m);
                        if cur.len() >= 2 {
                            out.push((std::mem::take(&mut cur), false));
                        }
                        cur.clear();
                    } else {
                        cur.clear();
                        cur.push(m);
                    }
                    a = m;
                    k = (k + 1) % pattern.len();
                    left = pattern[k];
                }
            }
        }
        if k % 2 == 0 && cur.len() >= 2 {
            out.push((cur, false));
        }
    }
    out
}

/// Grows (d > 0) or shrinks (d < 0) a region by |d| everywhere, rounding or mitring the new
/// corners per `join`.
pub fn offset(r: &Region, d: f64, join: Join, tol: f64) -> Region {
    if d == 0.0 || r.is_empty() {
        return r.clone();
    }
    let st = StrokeStyle { width: 2.0 * d.abs(), join, cap: Cap::Butt, miter_limit: 4.0, tol };
    let mut band = Vec::new();
    for c in &r.contours {
        stroke_pieces(c, true, &st, &mut band);
    }
    // The band is merged alone, all of it solid, so `union_all` can take its pieces in stages. With
    // the region's holes among them it could not, and a tiny shape grown far piles up so deep that
    // every piece crosses every other.
    let op = if d > 0.0 { overlay::Op::Union } else { overlay::Op::Difference };
    overlay::boolean(r, &union_all(&band), op)
}

/// The ring along a region's boundary, `w` wide, centred on it (or inside/outside it).
pub fn outline(r: &Region, w: f64, align: f64, join: Join, tol: f64) -> Region {
    // align: 0 centred, -1 inside, +1 outside.
    let st = StrokeStyle { width: w, join, cap: Cap::Butt, miter_limit: 4.0, tol };
    let paths: Vec<(Vec<V2>, bool)> = r.contours.iter().map(|c| (c.clone(), true)).collect();
    let ring = stroke(&paths, &st);
    if align < 0.0 {
        ring.intersection(r)
    } else if align > 0.0 {
        ring.difference(r)
    } else {
        ring
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_of_a_line_is_a_rectangle() {
        let st = StrokeStyle { width: 2.0, join: Join::Miter, cap: Cap::Butt, miter_limit: 4.0, tol: 0.01 };
        let r = stroke(&[(vec![v2(0.0, 0.0), v2(10.0, 0.0)], false)], &st);
        assert!((r.area() - 20.0).abs() < 1e-6);
        let r = stroke(&[(vec![v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0)], false)], &st);
        // Two 10x2 bars overlapping in a 1x1 corner, plus the 1x1 miter square.
        assert!((r.area() - 40.0).abs() < 1e-6, "{}", r.area());
    }

    #[test]
    fn offset_square() {
        let sq = Region::new(vec![vec![v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)]]);
        let grown = offset(&sq, 1.0, Join::Miter, 0.01);
        assert!((grown.area() - 144.0).abs() < 1e-6, "{}", grown.area());
        let shrunk = offset(&sq, -1.0, Join::Round, 0.01);
        assert!((shrunk.area() - 64.0).abs() < 1e-6, "{}", shrunk.area());
        let round = offset(&sq, 1.0, Join::Round, 0.001);
        let want = 100.0 + 40.0 + std::f64::consts::PI;
        assert!((round.area() - want).abs() < 0.01, "{}", round.area());
    }

    #[test]
    fn growing_and_shrinking_back_bites_nothing_out() {
        // The hill whose rounded peaks came out with round holes in them.
        let hill = [(-60.0, 820.0), (384.0, 720.0), (864.0, 840.0), (1440.0, 700.0), (1980.0, 810.0), (1980.0, 1200.0), (-60.0, 1200.0)];
        let r = Region::new(vec![hill.iter().map(|&(x, y)| v2(x, y)).collect()]);
        let by = |r: &Region, d: f64| offset(r, d, Join::Round, 0.05);
        let open = by(&by(&r, -60.0), 60.0);
        let shut = by(&by(&open, 60.0), -60.0);
        assert!(shut.area() > open.area() - 1.0, "{} then {}", open.area(), shut.area());
    }

    #[test]
    fn dashes() {
        let d = dash(&[(vec![v2(0.0, 0.0), v2(10.0, 0.0)], false)], &[2.0, 1.0], 0.0);
        assert_eq!(d.len(), 4); // 0-2, 3-5, 6-8, 9-10
    }
}
