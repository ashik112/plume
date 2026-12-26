//! Strokes and offsets. A stroke is the union of simple convex pieces: a quad per edge, a wedge per
//! corner and a cap at each open end. The overlay is given the outline those pieces have together
//! (see `Sweep`), which winds round every point as often as they cover it. That is exact where
//! hand-written offset code is fragile: very short edges, cusps, a path doubling back on itself and
//! a corner sharper than the width all come out right.

use super::curve::{arc_points, circle_segs};
use super::overlay;
use super::{v2, Contour, Region, V2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Join {
    #[default]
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

/// A line drawn along a path, `hw[i]` to each side of its point i: a quad per edge (narrower at one
/// end where the widths differ), a wedge filling the outside of every bend, and `caps`. A dot has
/// caps alone.
///
/// The quads and wedges are built as the outline they have together: out along one side, back along
/// the other. That loop winds round a point once for every piece over it, as the loose pieces would,
/// but the edges they share are never made. So they need no finding and merging, they do not all
/// cross one another when the line is wide, and no crack is left where two were snapped apart.
#[derive(Default)]
pub(super) struct Sweep {
    pub p: Vec<V2>,
    pub hw: Vec<f64>,
    pub closed: bool,
    pub caps: Vec<Contour>,
    pub join: Join,
    /// Round joins cut bends of up to this many radians straight across.
    pub flat_bend: f64,
    pub miter_limit: f64,
    pub tol: f64,
}

impl Sweep {
    /// Appends one side of the line, from its first point to its last: the left (`s` = 1), where
    /// `perp` points, or the right (`s` = -1), to `out`, which is empty. When not `exact`, it may wind
    /// round a point fewer times than there are pieces over it, though never fewer than once.
    fn side(&self, s: f64, exact: bool, out: &mut Contour) {
        let (p, hw, n) = (&self.p, &self.hw, self.p.len());
        let edges = if self.closed { n } else { n - 1 };
        let edge = |i: usize| {
            let d = p[(i + 1) % n] - p[i];
            (d.norm(), d.len())
        };
        let first = edge(0);
        let (mut d0, mut l0) = first;
        // Whether the last point put out is also the next edge's first.
        let mut met = false;
        for i in 0..edges {
            let j = (i + 1) % n;
            let (c, h) = (p[j], hw[j]);
            let o0 = d0.perp() * (h * s);
            let from = p[i] + d0.perp() * (hw[i] * s);
            if !met {
                out.push(from);
            }
            out.push(c + o0);
            if i + 1 == edges && !self.closed {
                return;
            }
            let (d1, l1) = if j == 0 { first } else { edge(j) };
            let (turn, dot) = (d0.cross(d1), d0.dot(d1));
            met = turn.abs() < 1e-12 && dot > 0.0;
            if met {
                // Straight on.
            } else if (turn > 0.0) == (s < 0.0) {
                // The outside of the bend: the wedge's rim. Right back on itself (a turn of exactly 0)
                // counts as a right turn, so the rim goes round the tip.
                let ang = if turn == 0.0 { -std::f64::consts::PI } else { turn.atan2(dot) };
                let half = (ang.abs() / 2.0).cos();
                match self.join {
                    Join::Round if ang.abs() > self.flat_bend && h * (1.0 - half) > self.tol * 0.25 => {
                        let a0 = o0.y.atan2(o0.x).to_degrees();
                        let arc = arc_points(c, h, h, a0, a0 + ang.to_degrees(), self.tol);
                        out.extend_from_slice(&arc[1..arc.len() - 1]);
                    }
                    Join::Miter if half > 1e-9 && 1.0 / half <= self.miter_limit => {
                        out.push(c + (o0 + d1.perp() * (h * s)).norm() * (h / half));
                    }
                    _ => {}
                }
            } else {
                // The inside of the bend, where the two quads overlap. Turning where their sides meet
                // winds once less round the kite between there, the quads' corners and the point. That is
                // fine where both quads cover it. It reaches `back` along each edge, and while that is at
                // most half the edge, the kites of two neighbouring bends do not meet, so no quad has to
                // make up for two of them.
                let back = h * turn.abs();
                let (h0, h1) = (hw[i], hw[(j + 1) % n]);
                let covers = |l: f64, far: f64| back <= 0.5 * l && (h - far) * back <= h * (1.0 - dot) * l;
                let o1 = d1.perp() * (h * s);
                let meet = if exact || !(dot >= 0.0 && covers(l0, h0) && covers(l1, h1)) {
                    None
                } else if h0 == h && h1 == h {
                    Some(c + (o0 + o1) * (1.0 / (1.0 + dot)))
                } else {
                    // Sides that lean in or out may also miss each other.
                    let (a, b) = (c + o0 - from, p[(j + 1) % n] + d1.perp() * (h1 * s) - c - o1);
                    let (ta, tb) = ((c + o1 - from).cross(b) / a.cross(b), (c + o1 - from).cross(a) / a.cross(b));
                    ((0.0..=1.0).contains(&ta) && (0.0..=1.0).contains(&tb)).then(|| from + a * ta)
                };
                met = meet.is_some();
                match meet {
                    Some(m) => *out.last_mut().unwrap() = m,
                    // In to the point and out again.
                    None => out.push(c),
                }
            }
            (d0, l0) = (d1, l1);
        }
        if met {
            // Back at the first edge.
            out[0] = out.pop().unwrap();
        }
    }

    /// Appends the loops of the whole line: to the first list what winds round it (one loop for an
    /// open path, a closed one's right side, the caps), to the second what is to be taken off that (a
    /// closed one's left side).
    pub fn outline(&self, exact: bool, out: &mut [Vec<Contour>; 2]) {
        if !self.p.is_empty() {
            let (mut right, mut left) = (Vec::with_capacity(self.p.len() * 3), Vec::with_capacity(self.p.len() * 3));
            self.side(-1.0, exact, &mut right);
            self.side(1.0, exact, &mut left);
            if self.closed {
                out[0].push(right);
                out[1].push(left);
            } else {
                right.extend(left.into_iter().rev());
                out[0].push(right);
            }
        }
        out[0].extend_from_slice(&self.caps);
    }
}

/// The area several lines cover, as one clean region.
pub(super) fn union_lines(lines: &[Sweep]) -> Region {
    let mut loops = [Vec::new(), Vec::new()];
    lines.iter().for_each(|l| l.outline(false, &mut loops));
    overlay::wound(&loops).unwrap_or_else(|| union_runs(lines, [f64::INFINITY; 2]))
}

/// The edges in one run of `union_runs`: of 1, 2, 3, 4, 6, 8 and 16, the quickest on average over 56
/// strokes, with all threads and with one (8 paths of 135 to 4800 points, 6 to 480 wide; M4, 26 Dec 2026).
const RUN: usize = 6;

/// `union_lines` for lines wider than their bends are tight, whose outlines cross themselves at
/// nearly every point. Each path is taken in short runs, every run is merged alone and then those
/// two by two, so that each stage is rid of the edges the one before found inside. A run goes on
/// over the first edge of the next, narrowing to a point: they overlap, so no crack is left where they
/// meet, and they have no side in common, which would keep the points of both. The right and the left
/// side go no farther out than `most`.
fn union_runs(lines: &[Sweep], most: [f64; 2]) -> Region {
    let mut parts: Vec<Vec<Contour>> = Vec::new();
    for l in lines {
        let n = l.p.len();
        let edges = if l.closed { n } else { n.saturating_sub(1) };
        for from in (0..edges).step_by(RUN) {
            let to = if l.closed { from + RUN + 1 } else { (from + RUN + 1).min(edges) };
            let mut run = Sweep { p: (from..=to).map(|i| l.p[i % n]).collect(), hw: (from..=to).map(|i| l.hw[i % n]).collect(), closed: false, caps: Vec::new(), ..*l };
            if to > from + RUN {
                run.hw[RUN + 1] = 0.0;
            }
            let mut sides = [Vec::with_capacity(RUN * 6), Vec::with_capacity(RUN * 3)];
            let hw = run.hw.clone();
            for (i, out) in sides.iter_mut().enumerate() {
                run.hw = hw.iter().map(|w| w.min(most[i])).collect();
                run.side(if i == 0 { -1.0 } else { 1.0 }, false, out);
            }
            let [mut all, left] = sides;
            all.extend(left.into_iter().rev());
            parts.push(vec![all]);
        }
        parts.extend(l.caps.iter().map(|c| vec![c.clone()]));
    }
    overlay::union_stages(&parts)
}

/// The stroke of several polylines as one clean region.
pub fn stroke(paths: &[(Vec<V2>, bool)], st: &StrokeStyle) -> Region {
    let hw = st.width.abs() / 2.0;
    if !(hw > 0.0) {
        return Region::empty();
    }
    let mut lines = Vec::new();
    for (pts, closed) in paths {
        let (mut p, mut caps) = (dedup(pts, *closed), Vec::new());
        let n = p.len();
        let closed = *closed && n >= 3;
        match st.cap {
            _ if n == 0 || closed => {}
            Cap::Round => {
                caps.push(disc(p[0], hw, st.tol));
                if n > 1 {
                    caps.push(disc(p[n - 1], hw, st.tol));
                }
            }
            Cap::Square if n == 1 => {
                let c = p[0];
                caps.push(vec![c + v2(-hw, -hw), c + v2(hw, -hw), c + v2(hw, hw), c + v2(-hw, hw)]);
            }
            Cap::Square => {
                // The first and the last edge go on by half the width.
                let (a, b) = ((p[1] - p[0]).norm() * hw, (p[n - 1] - p[n - 2]).norm() * hw);
                p[0] = p[0] - a;
                p[n - 1] = p[n - 1] + b;
            }
            Cap::Butt => {}
        }
        if n < 2 {
            p.clear();
        }
        lines.push(Sweep { hw: vec![hw; p.len()], p, closed, caps, join: st.join, miter_limit: st.miter_limit, tol: st.tol, ..Default::default() });
    }
    union_lines(&lines)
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
    let mut lines = Vec::new();
    for c in &r.contours {
        let p = dedup(c, true);
        if p.len() >= 3 {
            lines.push(Sweep { hw: vec![d.abs(); p.len()], p, closed: true, join, miter_limit: 4.0, tol, ..Default::default() });
        }
    }
    // The solid side of a contour is its left. Its right side moved out by d winds round a point of
    // the region once, and once more for each piece of the band outside over it; its left side
    // moved in by d, once less for each piece inside. More than zero is what we want. The band's
    // other side adds nothing to that with round joins; a mitred or cut one can reach through a
    // thin shape and out beyond, so then both are drawn.
    if join == Join::Round {
        let mut loops = [Vec::new(), Vec::new()];
        for l in &lines {
            let mut side = Vec::with_capacity(l.p.len() * 3);
            l.side(-d.signum(), false, &mut side);
            loops[0].push(side);
        }
        if let Some(r) = overlay::wound(&loops) {
            return r;
        }
    }
    // Too crowded for that: the band by itself. With round joins its other side need only lap over
    // the region's edge, by as much as curves may be off.
    let band = match join {
        Join::Round if d > 0.0 => union_runs(&lines, [f64::INFINITY, tol]),
        Join::Round => union_runs(&lines, [tol, f64::INFINITY]),
        _ => union_lines(&lines),
    };
    overlay::boolean(r, &band, if d > 0.0 { overlay::Op::Union } else { overlay::Op::Difference })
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

    /// Overlapping discs in a row, as one region: dented where they meet. All exact but for the tolerance.
    fn discs(r: f64) -> Region {
        overlay::union_all(&(0..5).map(|i| disc(v2(i as f64 * 50.0, 0.0), r, 0.01)).collect::<Vec<_>>())
    }

    #[test]
    fn growing_far_gives_the_overlay_little_to_do() {
        // One loop of a few points per edge, crossing itself less than once per edge, however far
        // it goes. A piece per edge, each crossing every other, is what took seconds.
        let r = discs(40.0);
        for d in [2.0, 60.0, 1000.0] {
            let c = &r.contours[0];
            let line = Sweep { p: c.clone(), hw: vec![d; c.len()], closed: true, tol: 0.05, ..Default::default() };
            let mut side = Vec::new();
            line.side(-1.0, false, &mut side);
            assert!(side.len() < 4 * c.len(), "{} points for {} by {}", side.len(), c.len(), d);
            assert!(overlay::wound(&[vec![side], Vec::new()]).is_some(), "crowded by {}", d);
        }
    }

    #[test]
    fn growing_discs_gives_larger_discs() {
        let r = discs(40.0);
        for d in [2.0, 60.0, 1000.0] {
            // Every edge is off by less than the tolerances, so the area by less than those times the edge.
            let (big, want) = (offset(&r, d, Join::Round, 0.01), discs(40.0 + d));
            assert_eq!(big.contours.len(), 1);
            assert!(big.xor(&want).area() < 0.03 * want.perimeter(), "by {}: {}", d, big.xor(&want).area());
            let back = offset(&big, -d, Join::Round, 0.01);
            assert_eq!(back.contours.len(), 1);
            assert!(r.difference(&back).area() < 0.03 * r.perimeter(), "by {} and back", d);
        }
    }

    #[test]
    fn a_hole_closes_only_when_filled() {
        let ring = discs(40.0).difference(&Region::new(vec![disc(v2(0.0, 0.0), 20.0, 0.01)]));
        let grown = offset(&ring, 15.0, Join::Round, 0.01);
        assert_eq!(grown.contours.len(), 2);
        assert_eq!(offset(&ring, 21.0, Join::Round, 0.01).contours.len(), 1);
        let hole: f64 = grown.contours.iter().map(|c| crate::geom::signed_area(c)).fold(0.0, f64::min);
        assert!((hole + 25.0 * std::f64::consts::PI).abs() < 0.5, "{}", hole);
    }

    #[test]
    fn a_wide_curl_is_the_same_in_runs() {
        // A tight spiral drawn wider than its turns: too crowded for one overlay.
        let p: Vec<V2> = (0..120).map(|i| v2(3.0 + i as f64 * 0.2, 0.0).rot(i as f64 * 25.0)).collect();
        let line = [Sweep { hw: vec![30.0; p.len()], p, tol: 0.05, ..Default::default() }];
        let mut loops = [Vec::new(), Vec::new()];
        line[0].outline(false, &mut loops);
        assert!(overlay::wound(&loops).is_none());
        let (runs, one) = (union_runs(&line, [f64::INFINITY; 2]), overlay::normalize(&loops[0], overlay::FillRule::NonZero));
        assert_eq!(runs.contours.len(), one.contours.len());
        assert!(runs.xor(&one).area() < 1e-6 * one.area(), "{}", runs.xor(&one).area());
    }

    #[test]
    fn a_crumpled_shape_grows_as_with_the_whole_band() {
        // Chords of a circle all across one another: too crowded for one overlay, so only the half of
        // the band on the side it goes to is drawn.
        let p = (0..300).map(|i| v2(190.0, 0.0).rot((i as f64 * 1.2).to_degrees())).collect();
        let r = overlay::normalize(&[p], overlay::FillRule::NonZero);
        for d in [60.0, -12.0] {
            let sweep = |c: &Contour| Sweep { p: c.clone(), hw: vec![f64::abs(d); c.len()], closed: true, tol: 0.05, ..Default::default() };
            let lines: Vec<Sweep> = r.contours.iter().map(sweep).collect();
            let mut loops = [Vec::new(), Vec::new()];
            for l in &lines {
                let mut side = Vec::new();
                l.side(-d.signum(), false, &mut side);
                loops[0].push(side);
            }
            assert!(overlay::wound(&loops).is_none());
            let op = if d > 0.0 { overlay::Op::Union } else { overlay::Op::Difference };
            let (half, whole) = (offset(&r, d, Join::Round, 0.05), overlay::boolean(&r, &union_runs(&lines, [f64::INFINITY; 2]), op));
            assert_eq!(half.contours.len(), whole.contours.len());
            assert!(half.xor(&whole).area() < 1e-6 * r.area(), "by {}: {}", d, half.xor(&whole).area());
        }
    }

    #[test]
    fn a_gentle_bend_leaves_no_fold() {
        // Bends finer than the snapping grid, on whose inside the outline once stepped back on itself
        // by a hair; wobble() made a crumb of that.
        for k in 1..20 {
            let p: Vec<V2> = (0..30).map(|i| v2(800.0 + 1e-4 * (k * i * i) as f64, i as f64 * 76.3 - 1000.0)).collect();
            let r = stroke(&[(p, false)], &StrokeStyle { width: 19.0, join: Join::Round, cap: Cap::Butt, miter_limit: 4.0, tol: 0.05 });
            let (c, n) = (&r.contours[0], r.contours[0].len());
            for i in 0..n {
                let (a, b) = (c[(i + 1) % n] - c[i], c[(i + 2) % n] - c[(i + 1) % n]);
                assert!(a.norm().dot(b.norm()) > -0.5, "back at {:?}", c[(i + 1) % n]);
            }
        }
    }

    #[test]
    fn a_line_right_back_on_itself_has_a_round_tip() {
        let st = StrokeStyle { width: 2.0, join: Join::Round, cap: Cap::Butt, miter_limit: 4.0, tol: 0.001 };
        for x in [10.0, -10.0] {
            let r = stroke(&[(vec![v2(0.0, 0.0), v2(x, 0.0), v2(x / 2.0, 0.0)], false)], &st);
            assert!((r.area() - 20.0 - std::f64::consts::PI / 2.0).abs() < 0.01, "{}", r.area());
        }
    }

    #[test]
    fn dashes() {
        let d = dash(&[(vec![v2(0.0, 0.0), v2(10.0, 0.0)], false)], &[2.0, 1.0], 0.0);
        assert_eq!(d.len(), 4); // 0-2, 3-5, 6-8, 9-10
    }
}
