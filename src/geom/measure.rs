//! Measurements an agent reads back: pieces, holes, gaps and self-crossings.

use super::{signed_area, Rect, Region, V2};

/// Separate solid pieces (positive contours) and holes (negative contours) of a clean region.
pub fn pieces_and_holes(r: &Region) -> (usize, usize) {
    let mut p = 0;
    let mut h = 0;
    for c in &r.contours {
        if signed_area(c) > 0.0 {
            p += 1;
        } else {
            h += 1;
        }
    }
    (p, h)
}

fn seg_dist(a: V2, b: V2, c: V2, d: V2) -> f64 {
    if segs_cross(a, b, c, d) {
        return 0.0;
    }
    pt_seg(a, c, d).min(pt_seg(b, c, d)).min(pt_seg(c, a, b)).min(pt_seg(d, a, b))
}

pub fn pt_seg(p: V2, a: V2, b: V2) -> f64 {
    let ab = b - a;
    let l2 = ab.dot(ab);
    let t = if l2 > 0.0 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + ab * t)
}

fn segs_cross(a: V2, b: V2, c: V2, d: V2) -> bool {
    let d1 = (b - a).cross(c - a);
    let d2 = (b - a).cross(d - a);
    let d3 = (d - c).cross(a - c);
    let d4 = (d - c).cross(b - c);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn edges(r: &Region) -> Vec<(V2, V2)> {
    let mut e = Vec::new();
    for c in &r.contours {
        for i in 0..c.len() {
            e.push((c[i], c[(i + 1) % c.len()]));
        }
    }
    e
}

/// The shortest distance between the boundaries of two regions, looking no further than `limit`
/// (returns None when they are further apart than that).
pub fn boundary_gap(a: &Region, b: &Region, limit: f64) -> Option<f64> {
    let (ba, bb) = (a.bbox(), b.bbox());
    if ba.is_empty() || bb.is_empty() || ba.gap(&bb) > limit {
        return None;
    }
    let ea = edges(a);
    let eb: Vec<(V2, V2, Rect)> = edges(b)
        .into_iter()
        .map(|(p, q)| {
            let mut r = Rect::EMPTY;
            r.add(p);
            r.add(q);
            (p, q, r.grow(limit))
        })
        .filter(|(_, _, r)| !r.intersect(&ba.grow(limit)).is_empty())
        .collect();
    let mut best = f64::INFINITY;
    for (p, q) in ea {
        let mut r = Rect::EMPTY;
        r.add(p);
        r.add(q);
        if r.intersect(&bb.grow(limit)).is_empty() {
            continue;
        }
        for (c, d, rb) in &eb {
            if r.intersect(rb).is_empty() {
                continue;
            }
            best = best.min(seg_dist(p, q, *c, *d));
        }
    }
    if best <= limit {
        Some(best)
    } else {
        None
    }
}

/// The first point where a closed outline crosses itself, if it does.
pub fn self_crossing(pts: &[V2]) -> Option<V2> {
    let n = pts.len();
    if n < 4 || n > 20_000 {
        return None;
    }
    let mut order: Vec<usize> = (0..n).collect();
    let minx = |i: usize| pts[i].x.min(pts[(i + 1) % n].x);
    let maxx = |i: usize| pts[i].x.max(pts[(i + 1) % n].x);
    order.sort_by(|&a, &b| minx(a).total_cmp(&minx(b)));
    let mut active: Vec<usize> = Vec::new();
    for &i in &order {
        let x0 = minx(i);
        active.retain(|&j| maxx(j) >= x0);
        for &j in &active {
            // Neighbouring edges share a corner; that is not a crossing.
            if (i + 1) % n == j || (j + 1) % n == i {
                continue;
            }
            let (a, b, c, d) = (pts[i], pts[(i + 1) % n], pts[j], pts[(j + 1) % n]);
            if segs_cross(a, b, c, d) {
                let den = (b - a).cross(d - c);
                let t = (c - a).cross(d - c) / den;
                return Some(a + (b - a) * t);
            }
        }
        active.push(i);
    }
    None
}
