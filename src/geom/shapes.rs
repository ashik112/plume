//! Shape constructors. Every shape is centred on the origin (the engine moves it with `at=`).
//! Angles are degrees measured clockwise on screen from 3 o'clock, as in SVG and CSS.

use super::curve::{arc_points, circle_segs, spline};
use super::overlay::{normalize, FillRule};
use super::stroke::{stroke, Cap, Join, StrokeStyle};
use super::{signed_area, v2, Contour, Region, V2};
use crate::noise;

fn positive(mut c: Contour) -> Contour {
    if signed_area(&c) < 0.0 {
        c.reverse();
    }
    c
}

pub fn ellipse(rx: f64, ry: f64, tol: f64) -> Region {
    let (rx, ry) = (rx.abs(), ry.abs());
    if !(rx > 0.0 && ry > 0.0) {
        return Region::empty();
    }
    let n = circle_segs(rx.max(ry), tol);
    // Start at the top so a circle's points fall symmetrically.
    let c: Contour = (0..n)
        .map(|i| {
            let a = (i as f64 / n as f64) * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
            v2(rx * a.cos(), ry * a.sin())
        })
        .collect();
    Region::new(vec![c])
}

/// A w x h rectangle; `radii` are the corner radii (top-left, top-right, bottom-right,
/// bottom-left), each clamped so neighbours never overlap.
pub fn rect(w: f64, h: f64, radii: [f64; 4], tol: f64) -> Region {
    let (w, h) = (w.abs(), h.abs());
    if !(w > 0.0 && h > 0.0) {
        return Region::empty();
    }
    let (hx, hy) = (w / 2.0, h / 2.0);
    let lim = hx.min(hy);
    let r: Vec<f64> = radii.iter().map(|r| r.max(0.0).min(lim)).collect();
    if r.iter().all(|&x| x == 0.0) {
        return Region::new(vec![vec![v2(-hx, -hy), v2(hx, -hy), v2(hx, hy), v2(-hx, hy)]]);
    }
    let mut c = Vec::new();
    // Corners clockwise on screen from the top-left, each arc a quarter turn.
    let corners = [(v2(-hx, -hy), v2(1.0, 1.0), 180.0), (v2(hx, -hy), v2(-1.0, 1.0), 270.0), (v2(hx, hy), v2(-1.0, -1.0), 0.0), (v2(-hx, hy), v2(1.0, -1.0), 90.0)];
    for (k, &(p, inward, a0)) in corners.iter().enumerate() {
        let rk = r[k];
        if rk == 0.0 {
            c.push(p);
        } else {
            let center = v2(p.x + inward.x * rk, p.y + inward.y * rk);
            c.extend(arc_points(center, rk, rk, a0, a0 + 90.0, tol));
        }
    }
    Region::new(vec![positive(dedup_closed(c))])
}

fn dedup_closed(c: Vec<V2>) -> Vec<V2> {
    let mut out: Vec<V2> = Vec::with_capacity(c.len());
    for p in c {
        if out.last().is_none_or(|q| q.dist(p) > 1e-12) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].dist(out[out.len() - 1]) <= 1e-12 {
        out.pop();
    }
    out
}

/// A regular n-gon of circumradius r with a corner at the top.
pub fn ngon(n: usize, r: f64) -> Region {
    let n = n.max(3);
    let c: Contour = (0..n)
        .map(|i| {
            let a = (i as f64 / n as f64 * 360.0 - 90.0).to_radians();
            v2(r * a.cos(), r * a.sin())
        })
        .collect();
    Region::new(vec![positive(c)])
}

/// A star with n points, outer radius ro and inner radius ri, a point at the top.
pub fn star(n: usize, ro: f64, ri: f64) -> Region {
    let n = n.max(2);
    let c: Contour = (0..2 * n)
        .map(|i| {
            let r = if i % 2 == 0 { ro } else { ri };
            let a = (i as f64 / (2 * n) as f64 * 360.0 - 90.0).to_radians();
            v2(r * a.cos(), r * a.sin())
        })
        .collect();
    normalize(&[c], FillRule::NonZero)
}

/// A ring (annulus).
pub fn ring(ro: f64, ri: f64, tol: f64) -> Region {
    let (ro, ri) = (ro.abs().max(ri.abs()), ro.abs().min(ri.abs()));
    let outer = ellipse(ro, ro, tol);
    if ri <= 0.0 {
        return outer;
    }
    let mut inner = ellipse(ri, ri, tol).contours.remove(0);
    inner.reverse();
    Region::new(vec![outer.contours[0].clone(), inner])
}

/// A pie slice from a0 to a1 degrees.
pub fn pie(r: f64, a0: f64, a1: f64, tol: f64) -> Region {
    if (a1 - a0).abs() >= 360.0 {
        return ellipse(r, r, tol);
    }
    let mut c = vec![v2(0.0, 0.0)];
    c.extend(arc_points(v2(0.0, 0.0), r, r, a0, a1, tol));
    normalize(&[c], FillRule::NonZero)
}

/// An arc-shaped band of width w along the circle of radius r, from a0 to a1 degrees.
pub fn arc(r: f64, a0: f64, a1: f64, w: f64, cap: Cap, tol: f64) -> Region {
    let pts = arc_points(v2(0.0, 0.0), r, r, a0, a1, tol);
    let closed = (a1 - a0).abs() >= 360.0;
    stroke(&[(pts, closed)], &StrokeStyle { width: w, join: Join::Round, cap, miter_limit: 4.0, tol })
}

/// An organic closed shape: `n` points around a circle of radius r, each pushed in or out by up to
/// `wobble` (a fraction of r), joined by a smooth spline.
pub fn blob(r: f64, n: usize, wobble: f64, seed: f64, tol: f64) -> Region {
    let n = n.max(3);
    let pts: Vec<V2> = (0..n)
        .map(|i| {
            let a = (i as f64 / n as f64 * 360.0 - 90.0).to_radians();
            let k = 1.0 + wobble * (noise::rand(i as f64, seed) * 2.0 - 1.0);
            v2(a.cos(), a.sin()) * (r * k)
        })
        .collect();
    let steps = (circle_segs(r, tol) / n).max(4);
    normalize(&[spline(&pts, steps, true)], FillRule::NonZero)
}

/// A heart about `size` wide, point down.
pub fn heart(size: f64, tol: f64) -> Region {
    let s = size / 32.0;
    let n = circle_segs(size / 2.0, tol).max(48);
    let c: Contour = (0..n)
        .map(|i| {
            let t = i as f64 / n as f64 * std::f64::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            v2(x * s, -(y + 2.5) * s)
        })
        .collect();
    normalize(&[c], FillRule::NonZero)
}

/// A teardrop of radius r, its tip pointing up, `h` tall in all.
pub fn drop(r: f64, h: f64, tol: f64) -> Region {
    let h = h.max(r * 1.01);
    // Tangents from the tip to the circle centred at (0, h/2 - r) (bottom of the drop at y = h/2).
    let c = v2(0.0, h / 2.0 - r);
    let tip = v2(0.0, -h / 2.0);
    let d = c.dist(tip);
    let half = (r / d).asin().to_degrees();
    // The tangent points sit at angle (90 +- (90 - half)) around the centre, measured on screen.
    let a0 = -90.0 + (90.0 - half);
    let a1 = 270.0 - (90.0 - half);
    let mut pts = vec![tip];
    pts.extend(arc_points(c, r, r, a0, a1, tol));
    normalize(&[pts], FillRule::NonZero)
}

/// A filled polygon through `pts` (self-crossing outlines are filled by `rule`).
pub fn polygon(pts: &[V2], rule: FillRule) -> Region {
    normalize(&[pts.to_vec()], rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas() {
        let tol = 0.001;
        let c = ellipse(10.0, 10.0, tol);
        assert!((c.area() - std::f64::consts::PI * 100.0).abs() < 0.5);
        let r = rect(20.0, 10.0, [0.0; 4], tol);
        assert!((r.area() - 200.0).abs() < 1e-9);
        let rr = rect(20.0, 10.0, [2.0; 4], tol);
        let want = 200.0 - 4.0 * 4.0 + std::f64::consts::PI * 4.0;
        assert!((rr.area() - want).abs() < 0.05, "{}", rr.area());
        let g = ring(10.0, 5.0, tol);
        assert!((g.area() - std::f64::consts::PI * 75.0).abs() < 0.5);
        let p = pie(10.0, 0.0, 90.0, tol);
        assert!((p.area() - std::f64::consts::PI * 25.0).abs() < 0.2, "{}", p.area());
        assert!(heart(32.0, tol).area() > 0.0);
        assert!(drop(10.0, 30.0, tol).area() > 0.0);
        assert!(star(5, 10.0, 4.0, ).area() > 0.0);
        assert!(blob(10.0, 7, 0.2, 1.0, tol).area() > 0.0);
    }
}
