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

fn seg_box(p: V2, q: V2) -> Rect {
    let mut r = Rect::EMPTY;
    r.add(p);
    r.add(q);
    r
}

/// Calls `f(p, q, c, d)` exactly once for every edge `pq` of `a` and `cd` of `b` whose boxes come
/// within `reach` of each other, so for every pair of edges less than `reach` apart. A uniform
/// grid over `b`'s edges finds them, so two long outlines cost about the pairs that are near,
/// not the product of their sizes.
fn near_edge_pairs(a: &Region, b: &Region, reach: f64, mut f: impl FnMut(V2, V2, V2, V2)) {
    let (ba, bb) = (a.bbox(), b.bbox());
    if ba.is_empty() || bb.is_empty() || ba.gap(&bb) > reach {
        return;
    }
    let (ga, gb) = (ba.grow(reach), bb.grow(reach));
    let eb: Vec<(V2, V2, Rect)> = edges(b).into_iter().map(|(p, q)| (p, q, seg_box(p, q).grow(reach))).filter(|(_, _, r)| !r.intersect(&ga).is_empty()).collect();
    if eb.is_empty() {
        return;
    }
    // Cells about the size that holds one edge each, and never more cells than edges along a side.
    let dom = eb.iter().fold(Rect::EMPTY, |d, e| d.union(&e.2));
    let n = eb.len() as f64;
    let s = (dom.w() * dom.h() / n).sqrt().max(dom.w().max(dom.h()) / n).max(1e-9);
    let nx = ((dom.w() / s) as usize + 1).min(eb.len() + 1);
    let ny = ((dom.h() / s) as usize + 1).min(eb.len() + 1);
    let cell = |v: f64, lo: f64, m: usize| (((v - lo) / s).floor().max(0.0) as usize).min(m - 1);
    let span = |r: &Rect| (cell(r.min.x, dom.min.x, nx), cell(r.max.x, dom.min.x, nx), cell(r.min.y, dom.min.y, ny), cell(r.max.y, dom.min.y, ny));
    // Edges spanning many cells (a long straight side) are kept apart and tried against every edge.
    let mut long: Vec<u32> = Vec::new();
    let mut count = vec![0u32; nx * ny + 1];
    let mut spans = Vec::with_capacity(eb.len());
    for (k, e) in eb.iter().enumerate() {
        let (x0, x1, y0, y1) = span(&e.2);
        let big = (x1 - x0 + 1) * (y1 - y0 + 1) > 64;
        if big {
            long.push(k as u32);
        } else {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    count[y * nx + x + 1] += 1;
                }
            }
        }
        spans.push((x0, x1, y0, y1, big));
    }
    for c in 1..count.len() {
        count[c] += count[c - 1];
    }
    let mut fill = count.clone();
    let mut items = vec![0u32; count[nx * ny] as usize];
    for (k, &(x0, x1, y0, y1, big)) in spans.iter().enumerate() {
        if big {
            continue;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                items[fill[y * nx + x] as usize] = k as u32;
                fill[y * nx + x] += 1;
            }
        }
    }
    let mut seen = vec![u32::MAX; eb.len()];
    for (stamp, (p, q)) in edges(a).into_iter().enumerate() {
        let r = seg_box(p, q);
        if r.intersect(&gb).is_empty() || r.intersect(&dom).is_empty() {
            continue;
        }
        let stamp = stamp as u32;
        let mut visit = |k: u32| {
            let k = k as usize;
            if seen[k] != stamp {
                seen[k] = stamp;
                let (c, d, rb) = &eb[k];
                if !r.intersect(rb).is_empty() {
                    f(p, q, *c, *d);
                }
            }
        };
        let (x0, x1, y0, y1) = span(&r.intersect(&dom));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = y * nx + x;
                for &k in &items[count[c] as usize..count[c + 1] as usize] {
                    visit(k);
                }
            }
        }
        for &k in &long {
            visit(k);
        }
    }
}

/// The shortest distance between the boundaries of two regions, looking no further than `limit`
/// (returns None when they are further apart than that).
pub fn boundary_gap(a: &Region, b: &Region, limit: f64) -> Option<f64> {
    let mut best = f64::INFINITY;
    near_edge_pairs(a, b, limit, |p, q, c, d| best = best.min(seg_dist(p, q, c, d)));
    (best <= limit).then_some(best)
}

/// `boundary_gap`, plus a box `zone` holding every point that lies within `reach` of an edge of
/// each region, from the pairs of edges at most `2 reach` apart. The gap is exactly
/// `boundary_gap`'s: it comes only from the pairs that pass `boundary_gap`'s own box tests with
/// `limit` (a wider test can let in a pair whose rounded distance lands on `limit` exactly).
pub fn boundary_gap_zone(a: &Region, b: &Region, limit: f64, reach: f64) -> Option<(f64, Rect)> {
    let reach = reach.max(limit);
    let (ba, bb) = (a.bbox(), b.bbox());
    if ba.is_empty() || bb.is_empty() || ba.gap(&bb) > limit {
        return None;
    }
    let (ga, gb) = (ba.grow(limit), bb.grow(limit));
    let mut best = f64::INFINITY;
    let mut zone = Rect::EMPTY;
    near_edge_pairs(a, b, 2.0 * reach, |p, q, c, d| {
        let g = seg_dist(p, q, c, d);
        let (r, rb) = (seg_box(p, q), seg_box(c, d).grow(limit));
        if !rb.intersect(&ga).is_empty() && !r.intersect(&gb).is_empty() && !r.intersect(&rb).is_empty() {
            best = best.min(g);
        }
        if g <= 2.0 * reach {
            zone = zone.union(&seg_box(p, q).grow(reach).intersect(&seg_box(c, d).grow(reach)));
        }
    });
    (best <= limit).then_some((best, zone))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::v2;

    /// The plain all-pairs search the grid replaced: the reference it must match exactly.
    fn gap_all_pairs(a: &Region, b: &Region, limit: f64) -> Option<f64> {
        let (ba, bb) = (a.bbox(), b.bbox());
        if ba.is_empty() || bb.is_empty() || ba.gap(&bb) > limit {
            return None;
        }
        let eb: Vec<(V2, V2, Rect)> = edges(b).into_iter().map(|(p, q)| (p, q, seg_box(p, q).grow(limit))).filter(|(_, _, r)| !r.intersect(&ba.grow(limit)).is_empty()).collect();
        let mut best = f64::INFINITY;
        for (p, q) in edges(a) {
            let r = seg_box(p, q);
            if r.intersect(&bb.grow(limit)).is_empty() {
                continue;
            }
            for (c, d, rb) in &eb {
                if !r.intersect(rb).is_empty() {
                    best = best.min(seg_dist(p, q, *c, *d));
                }
            }
        }
        (best <= limit).then_some(best)
    }

    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// Many small polygons scattered over `span` (like a star field or a crowd of streaks).
    fn scatter(r: &mut Rng, n: usize, span: f64, size: f64) -> Region {
        let cs = (0..n)
            .map(|_| {
                let c = v2(r.f() * span, r.f() * span);
                let k = 3 + (r.f() * 6.0) as usize;
                let s = size * (0.2 + r.f());
                (0..k).map(|i| c + v2(1.0, 0.0).rot(360.0 * i as f64 / k as f64) * s).collect()
            })
            .collect();
        Region::new(cs)
    }

    /// One long jagged loop, plus a big box whose sides each span many grid cells.
    fn jagged(r: &mut Rng, n: usize, span: f64) -> Region {
        let c = v2(span / 2.0, span / 2.0);
        let ring: Vec<V2> = (0..n).map(|i| c + v2(1.0, 0.0).rot(360.0 * i as f64 / n as f64) * (span * (0.3 + 0.1 * r.f()))).collect();
        let o = r.f() * span;
        let boxed = vec![v2(o, o), v2(o + span, o), v2(o + span, o + span * 0.3), v2(o, o + span * 0.3)];
        Region::new(vec![ring, boxed])
    }

    fn shape(r: &mut Rng, kind: usize) -> Region {
        match kind % 3 {
            0 => {
                let n = 1 + (r.f() * 300.0) as usize;
                scatter(r, n, 60.0, 2.0)
            }
            1 => {
                let n = 3 + (r.f() * 400.0) as usize;
                jagged(r, n, 60.0)
            }
            _ => {
                let mut s = scatter(r, 50, 60.0, 1.5);
                s.contours.extend(jagged(r, 200, 50.0).contours);
                s
            }
        }
    }

    #[test]
    fn grid_gap_matches_all_pairs() {
        let mut r = Rng(0x9E37_79B9_7F4A_7C15);
        for round in 0..600 {
            let a = shape(&mut r, round);
            let mut b = shape(&mut r, round / 3);
            if round % 4 == 0 {
                // A shifted copy: near everywhere along its length.
                b = a.translate(v2(0.3 + r.f(), 0.2 * r.f()));
            }
            for &lim in &[0.0, 0.2, 0.75, 1.6, 5.0, 40.0] {
                let want = gap_all_pairs(&a, &b, lim).map(f64::to_bits);
                assert_eq!(boundary_gap(&a, &b, lim).map(f64::to_bits), want, "round {round}, limit {lim}");
                let z = boundary_gap_zone(&a, &b, lim, lim + 0.05).map(|(g, _)| g.to_bits());
                assert_eq!(z, want, "zone gap, round {round}, limit {lim}");
            }
        }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Region {
        Region::new(vec![vec![v2(x0, y0), v2(x1, y0), v2(x1, y1), v2(x0, y1)]])
    }

    #[test]
    fn zone_gap_matches_on_round_numbers() {
        // 1.05 - 0.75 rounds above 0.3, so the plain search never compares these edges, while
        // 1.05 - 0.3 rounds to exactly 0.75: a wider search must not report that pair.
        let (a, b) = (rect(0.0, 0.0, 100.0, 0.3), rect(0.0, 1.05, 100.0, 21.05));
        assert_eq!(gap_all_pairs(&a, &b, 0.75), None);
        assert_eq!(boundary_gap(&a, &b, 0.75), None);
        assert_eq!(boundary_gap_zone(&a, &b, 0.75, 0.8), None);
        // Boxes on a grid of hundredths, as scripts write them, at every gap round the limit.
        let mut r = Rng(0xD1B5_4A32_D192_ED03);
        let q = |v: f64| (v * 100.0).round() / 100.0;
        for round in 0..20000 {
            let (x, y, w, h) = (q(r.f() * 3.0), q(r.f() * 3.0), q(0.01 + r.f() * 2.0), q(0.01 + r.f() * 2.0));
            let a = rect(x, y, x + w, y + h);
            let (dx, dy) = (q(r.f() * 4.0 - 2.0), q(r.f() * 4.0 - 2.0));
            let b = rect(x + w + dx, y + dy, x + w + dx + q(0.01 + r.f() * 2.0), y + dy + q(0.01 + r.f() * 2.0));
            for &lim in &[0.75, 0.5, 0.05] {
                let want = gap_all_pairs(&a, &b, lim).map(f64::to_bits);
                let got = boundary_gap_zone(&a, &b, lim, lim + 0.05).map(|(g, _)| g.to_bits());
                assert_eq!(got, want, "round {round}, limit {lim}");
                assert_eq!(boundary_gap(&a, &b, lim).map(f64::to_bits), want, "round {round}, limit {lim}");
            }
        }
    }

    #[test]
    fn zone_holds_every_point_near_both() {
        let dist = |p: V2, r: &Region| edges(r).iter().map(|&(a, b)| pt_seg(p, a, b)).fold(f64::INFINITY, f64::min);
        let mut r = Rng(0x2545_F491_4F6C_DD1D);
        let (lim, reach) = (0.75, 0.8);
        let mut tried = 0;
        for round in 0..120 {
            let a = shape(&mut r, round);
            let b = a.translate(v2(0.4 + 0.8 * r.f(), 0.3 * r.f()));
            let Some((_, zone)) = boundary_gap_zone(&a, &b, lim, reach) else { continue };
            let ea = edges(&a);
            for _ in 0..400 {
                // A point near a random edge of `a`; it counts when it is near `b` too.
                let (p, q) = ea[(r.f() * ea.len() as f64) as usize % ea.len()];
                let x = p.lerp(q, r.f()) + v2(1.0, 0.0).rot(360.0 * r.f()) * (reach * r.f());
                if dist(x, &a) <= reach && dist(x, &b) <= reach {
                    tried += 1;
                    assert!(x.x >= zone.min.x && x.x <= zone.max.x && x.y >= zone.min.y && x.y <= zone.max.y, "round {round}: {x:?} is near both but outside {zone:?}");
                }
            }
        }
        assert!(tried > 1000, "only {tried} points near both");
    }
}