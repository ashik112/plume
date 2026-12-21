//! Curves: flattening Béziers and arcs to polylines, splines through points, even resampling,
//! and the SVG path-data mini language.

use super::{v2, V2};
use std::f64::consts::{PI, TAU};

/// How many segments a full circle of radius `r` needs so no chord strays more than `tol`.
pub fn circle_segs(r: f64, tol: f64) -> usize {
    let r = r.abs();
    if !(r > 0.0) || !(tol > 0.0) {
        return 8;
    }
    let x = (1.0 - (tol / r).min(1.0)).clamp(-1.0, 1.0);
    let n = (PI / x.acos()).ceil();
    if !n.is_finite() {
        return 1024;
    }
    // A multiple of 4, so a full circle has vertices at its four extremes and its box is exact.
    (n as usize).clamp(8, 1024).div_ceil(4) * 4
}

/// Points along a circular arc from `a0` to `a1` degrees (both ends included).
pub fn arc_points(c: V2, rx: f64, ry: f64, a0: f64, a1: f64, tol: f64) -> Vec<V2> {
    let sweep = a1 - a0;
    let full = circle_segs(rx.abs().max(ry.abs()), tol) as f64;
    let n = ((sweep.abs() / 360.0 * full).ceil() as usize).max(1);
    (0..=n)
        .map(|i| {
            let a = (a0 + sweep * i as f64 / n as f64).to_radians();
            c + v2(rx * a.cos(), ry * a.sin())
        })
        .collect()
}

/// Wang's bound: segments needed for a Bézier of degree `d` with max second difference `m`.
fn bezier_segs(d: f64, m: f64, tol: f64) -> usize {
    let n = (d * (d - 1.0) / 8.0 * m / tol.max(1e-9)).sqrt().ceil();
    if n.is_finite() {
        (n as usize).clamp(1, 4096)
    } else {
        1
    }
}

/// Appends a quadratic Bézier (without its start point).
pub fn quad_to(out: &mut Vec<V2>, p0: V2, p1: V2, p2: V2, tol: f64) {
    let n = bezier_segs(2.0, (p0 - p1 * 2.0 + p2).len(), tol);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        out.push(p0 * (u * u) + p1 * (2.0 * u * t) + p2 * (t * t));
    }
}

/// Appends a cubic Bézier (without its start point).
pub fn cubic_to(out: &mut Vec<V2>, p0: V2, p1: V2, p2: V2, p3: V2, tol: f64) {
    let m = (p0 - p1 * 2.0 + p2).len().max((p1 - p2 * 2.0 + p3).len());
    let n = bezier_segs(3.0, m, tol);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        out.push(p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t));
    }
}

/// One Bézier curve of any degree through its control points, as `segs + 1` points.
pub fn bezier(ctrl: &[V2], segs: usize) -> Vec<V2> {
    if ctrl.len() < 2 {
        return ctrl.to_vec();
    }
    let segs = segs.max(1);
    (0..=segs)
        .map(|i| {
            let t = i as f64 / segs as f64;
            let mut pts = ctrl.to_vec();
            for k in (1..pts.len()).rev() {
                for j in 0..k {
                    pts[j] = pts[j].lerp(pts[j + 1], t);
                }
            }
            pts[0]
        })
        .collect()
}

/// A centripetal Catmull-Rom spline through `pts`, `n` steps per span. It passes through every
/// point, never overshoots into loops or cusps, and keeps straight runs straight.
pub fn spline(pts: &[V2], n: usize, closed: bool) -> Vec<V2> {
    let m = pts.len();
    if m < 3 {
        return pts.to_vec();
    }
    let n = n.max(1);
    let get = |i: isize| -> V2 {
        if closed {
            pts[i.rem_euclid(m as isize) as usize]
        } else if i < 0 {
            // Mirror the first span so the curve leaves the end along it.
            pts[0] * 2.0 - pts[1]
        } else if i >= m as isize {
            pts[m - 1] * 2.0 - pts[m - 2]
        } else {
            pts[i as usize]
        }
    };
    let spans = if closed { m } else { m - 1 };
    let mut out = Vec::with_capacity(spans * n + 1);
    for s in 0..spans {
        let (p0, p1, p2, p3) = (get(s as isize - 1), get(s as isize), get(s as isize + 1), get(s as isize + 2));
        let knot = |a: V2, b: V2| (a.dist(b)).sqrt().max(1e-12);
        let t0 = 0.0;
        let t1 = t0 + knot(p0, p1);
        let t2 = t1 + knot(p1, p2);
        let t3 = t2 + knot(p2, p3);
        let start = if s == 0 { 0 } else { 1 };
        for i in start..=n {
            if closed && s == spans - 1 && i == n {
                break; // the loop closes on the first point
            }
            let t = t1 + (t2 - t1) * i as f64 / n as f64;
            let a1 = p0 * ((t1 - t) / (t1 - t0)) + p1 * ((t - t0) / (t1 - t0));
            let a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
            let a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
            let b1 = a1 * ((t2 - t) / (t2 - t0)) + a2 * ((t - t0) / (t2 - t0));
            let b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
            out.push(b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1)));
        }
    }
    out
}

/// Like `spline`, but the curve comes to a point at every `corners[i]` that is true: it is smooth
/// between corners and keeps the corner points sharp (a collar tip, a leaf's point).
pub fn spline_corners(pts: &[V2], corners: &[bool], n: usize, closed: bool) -> Vec<V2> {
    let m = pts.len();
    let is_corner = |i: usize| corners.get(i).copied().unwrap_or(false);
    let ks: Vec<usize> = (0..m).filter(|&i| is_corner(i)).collect();
    if ks.is_empty() || m < 3 {
        return spline(pts, n, closed);
    }
    // Runs from corner to corner, each an open spline.
    let mut out: Vec<V2> = Vec::new();
    let mut push_run = |run: &[V2]| {
        let s = spline(run, n, false);
        let skip = if out.is_empty() { 0 } else { 1 };
        out.extend_from_slice(&s[skip.min(s.len())..]);
    };
    if closed {
        // Start at the first corner and go all the way round to it.
        let k0 = ks[0];
        let order: Vec<usize> = (0..=m).map(|i| (k0 + i) % m).collect();
        let mut run: Vec<V2> = vec![pts[order[0]]];
        for &i in &order[1..] {
            run.push(pts[i]);
            if is_corner(i) {
                push_run(&run);
                run = vec![pts[i]];
            }
        }
        // The loop closes on its first point.
        if out.len() > 1 && out[0].dist(out[out.len() - 1]) < 1e-12 {
            out.pop();
        }
    } else {
        let mut run: Vec<V2> = vec![pts[0]];
        for (i, &p) in pts.iter().enumerate().skip(1) {
            run.push(p);
            if is_corner(i) || i == m - 1 {
                push_run(&run);
                run = vec![p];
            }
        }
    }
    out
}

/// `n + 1` points evenly spaced by length along an open polyline (`n` points on a closed one).
pub fn resample(pts: &[V2], n: usize, closed: bool) -> Vec<V2> {
    if pts.len() < 2 || n == 0 {
        return pts.to_vec();
    }
    let mut p = pts.to_vec();
    if closed {
        p.push(pts[0]);
    }
    let mut cum = vec![0.0];
    for i in 1..p.len() {
        cum.push(cum[i - 1] + p[i].dist(p[i - 1]));
    }
    let total = *cum.last().unwrap_or(&0.0);
    if !(total > 0.0) {
        return pts.to_vec();
    }
    let count = if closed { n } else { n + 1 };
    let mut out = Vec::with_capacity(count);
    let mut j = 0;
    for i in 0..count {
        let d = total * i as f64 / n as f64;
        while j + 2 < p.len() && cum[j + 1] < d {
            j += 1;
        }
        let seg = cum[j + 1] - cum[j];
        let t = if seg > 0.0 { ((d - cum[j]) / seg).clamp(0.0, 1.0) } else { 0.0 };
        out.push(p[j].lerp(p[j + 1], t));
    }
    out
}

/// Splits long edges so that no edge is longer than `max_len` (before warping a shape).
pub fn densify(c: &[V2], max_len: f64, closed: bool) -> Vec<V2> {
    let n = c.len();
    if n < 2 || !(max_len > 0.0) {
        return c.to_vec();
    }
    let mut out = Vec::with_capacity(n * 2);
    let last = if closed { n } else { n - 1 };
    for i in 0..last {
        let a = c[i];
        let b = c[(i + 1) % n];
        out.push(a);
        let k = ((a.dist(b) / max_len).ceil() as usize).min(10_000);
        for j in 1..k {
            out.push(a.lerp(b, j as f64 / k as f64));
        }
    }
    if !closed {
        out.push(c[n - 1]);
    }
    out
}

/// A subpath of SVG path data: its points and whether it was closed with Z.
#[derive(Clone, Debug)]
pub struct SubPath {
    pub pts: Vec<V2>,
    pub closed: bool,
}

/// Parses SVG path data (`d`) into flattened subpaths. Errors name the offending character.
pub fn parse_svg_path(d: &str, tol: f64) -> Result<Vec<SubPath>, String> {
    let b = d.as_bytes();
    let mut i = 0usize;
    let mut out: Vec<SubPath> = Vec::new();
    let mut cur: Vec<V2> = Vec::new();
    let mut pos = v2(0.0, 0.0);
    let mut start = v2(0.0, 0.0);
    let mut last_ctrl: Option<(u8, V2)> = None; // for S/s (cubic) and T/t (quadratic)
    let mut cmd: u8 = 0;

    fn skip_ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
    }
    fn number(b: &[u8], i: &mut usize) -> Result<f64, String> {
        skip_ws(b, i);
        let s = *i;
        if *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') {
            *i += 1;
        }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot)) {
            if b[*i] == b'.' {
                dot = true;
            }
            *i += 1;
        }
        if *i < b.len() && (b[*i] == b'e' || b[*i] == b'E') {
            let save = *i;
            *i += 1;
            if *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') {
                *i += 1;
            }
            if *i < b.len() && b[*i].is_ascii_digit() {
                while *i < b.len() && b[*i].is_ascii_digit() {
                    *i += 1;
                }
            } else {
                *i = save;
            }
        }
        let text = std::str::from_utf8(&b[s..*i]).unwrap_or("");
        text.parse::<f64>().map_err(|_| format!("path: expected a number at character {}", s + 1))
    }
    fn flag(b: &[u8], i: &mut usize) -> Result<bool, String> {
        skip_ws(b, i);
        match b.get(*i) {
            Some(b'0') => {
                *i += 1;
                Ok(false)
            }
            Some(b'1') => {
                *i += 1;
                Ok(true)
            }
            _ => Err(format!("path: expected an arc flag 0 or 1 at character {}", *i + 1)),
        }
    }
    let flush = |cur: &mut Vec<V2>, out: &mut Vec<SubPath>, closed: bool| {
        if cur.len() >= 2 {
            out.push(SubPath { pts: std::mem::take(cur), closed });
        } else {
            cur.clear();
        }
    };

    loop {
        skip_ws(b, &mut i);
        if i >= b.len() {
            break;
        }
        let c = b[i];
        if c.is_ascii_alphabetic() {
            cmd = c;
            i += 1;
            if c == b'Z' || c == b'z' {
                flush(&mut cur, &mut out, true);
                pos = start;
                last_ctrl = None;
                continue;
            }
            if !b"MmLlHhVvCcSsQqTtAa".contains(&c) {
                return Err(format!("path: unknown command '{}' at character {}", c as char, i));
            }
        } else if cmd == 0 {
            return Err("path: data must start with M".to_string());
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { pos } else { v2(0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let p = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                flush(&mut cur, &mut out, false);
                cur.push(p);
                pos = p;
                start = p;
                // Further pairs after M are implicit L.
                cmd = if rel { b'l' } else { b'L' };
                last_ctrl = None;
            }
            b'L' => {
                let p = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                if cur.is_empty() {
                    cur.push(pos);
                }
                cur.push(p);
                pos = p;
                last_ctrl = None;
            }
            b'H' => {
                let x = number(b, &mut i)? + if rel { pos.x } else { 0.0 };
                if cur.is_empty() {
                    cur.push(pos);
                }
                pos = v2(x, pos.y);
                cur.push(pos);
                last_ctrl = None;
            }
            b'V' => {
                let y = number(b, &mut i)? + if rel { pos.y } else { 0.0 };
                if cur.is_empty() {
                    cur.push(pos);
                }
                pos = v2(pos.x, y);
                cur.push(pos);
                last_ctrl = None;
            }
            b'C' | b'S' => {
                let is_s = cmd.to_ascii_uppercase() == b'S';
                let c1 = if is_s {
                    match last_ctrl {
                        Some((b'C', k)) => pos * 2.0 - k,
                        _ => pos,
                    }
                } else {
                    base + v2(number(b, &mut i)?, number(b, &mut i)?)
                };
                let c2 = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                let p = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                if cur.is_empty() {
                    cur.push(pos);
                }
                cubic_to(&mut cur, pos, c1, c2, p, tol);
                last_ctrl = Some((b'C', c2));
                pos = p;
            }
            b'Q' | b'T' => {
                let is_t = cmd.to_ascii_uppercase() == b'T';
                let c1 = if is_t {
                    match last_ctrl {
                        Some((b'Q', k)) => pos * 2.0 - k,
                        _ => pos,
                    }
                } else {
                    base + v2(number(b, &mut i)?, number(b, &mut i)?)
                };
                let p = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                if cur.is_empty() {
                    cur.push(pos);
                }
                quad_to(&mut cur, pos, c1, p, tol);
                last_ctrl = Some((b'Q', c1));
                pos = p;
            }
            b'A' => {
                let rx = number(b, &mut i)?;
                let ry = number(b, &mut i)?;
                let rot = number(b, &mut i)?;
                let large = flag(b, &mut i)?;
                let sweep = flag(b, &mut i)?;
                let p = base + v2(number(b, &mut i)?, number(b, &mut i)?);
                if cur.is_empty() {
                    cur.push(pos);
                }
                svg_arc(&mut cur, pos, rx, ry, rot, large, sweep, p, tol);
                pos = p;
                last_ctrl = None;
            }
            _ => return Err(format!("path: unknown command '{}'", cmd as char)),
        }
    }
    flush(&mut cur, &mut out, false);
    Ok(out)
}

/// Appends an SVG elliptical arc (endpoint form, per the SVG spec's conversion).
#[allow(clippy::too_many_arguments)]
pub fn svg_arc(out: &mut Vec<V2>, p0: V2, rx: f64, ry: f64, rot_deg: f64, large: bool, sweep: bool, p1: V2, tol: f64) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if p0 == p1 {
        return;
    }
    if rx == 0.0 || ry == 0.0 {
        out.push(p1);
        return;
    }
    let (s, c) = rot_deg.to_radians().sin_cos();
    let d = (p0 - p1) * 0.5;
    let x1 = c * d.x + s * d.y;
    let y1 = -s * d.x + c * d.y;
    let lam = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lam > 1.0 {
        rx *= lam.sqrt();
        ry *= lam.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let mid = (p0 + p1) * 0.5;
    let cx = c * cx1 - s * cy1 + mid.x;
    let cy = s * cx1 + c * cy1 + mid.y;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = ang(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = ang((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !sweep && dt > 0.0 {
        dt -= TAU;
    } else if sweep && dt < 0.0 {
        dt += TAU;
    }
    let n = ((dt.abs() / TAU * circle_segs(rx.max(ry), tol) as f64).ceil() as usize).max(1);
    for i in 1..=n {
        let t = t1 + dt * i as f64 / n as f64;
        let (st, ct) = t.sin_cos();
        let x = rx * ct;
        let y = ry * st;
        out.push(if i == n { p1 } else { v2(c * x - s * y + cx, s * x + c * y + cy) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_path_square_and_arc() {
        let p = parse_svg_path("M0 0 H10 V10 H0 Z", 0.1).unwrap();
        assert_eq!(p.len(), 1);
        assert!(p[0].closed);
        assert_eq!(p[0].pts.len(), 4);
        let a = parse_svg_path("M0,0 A5,5 0 0 1 10,0", 0.01).unwrap();
        let mid = a[0].pts[a[0].pts.len() / 2];
        assert!((mid.dist(v2(5.0, 0.0)) - 5.0).abs() < 0.05);
        assert!(parse_svg_path("M0 0 X", 0.1).is_err());
        assert!(parse_svg_path("0 0", 0.1).is_err());
        let rel = parse_svg_path("m10 10 l5 0 l0 5 z m20 0 h3 v3 z", 0.1).unwrap();
        assert_eq!(rel.len(), 2);
        assert_eq!(rel[1].pts[0], v2(30.0, 10.0));
    }

    #[test]
    fn spline_passes_through_points() {
        let pts = [v2(0.0, 0.0), v2(1.0, 2.0), v2(3.0, 1.0), v2(4.0, 3.0)];
        let s = spline(&pts, 8, false);
        for p in pts {
            assert!(s.iter().any(|q| q.dist(p) < 1e-9));
        }
        let r = resample(&s, 10, false);
        assert_eq!(r.len(), 11);
    }

    #[test]
    fn a_corner_point_stays_sharp() {
        // A collar: smooth sides that meet at a point at (10, 20).
        let pts = [v2(0.0, 0.0), v2(4.0, 12.0), v2(10.0, 20.0), v2(16.0, 12.0), v2(20.0, 0.0)];
        let s = spline_corners(&pts, &[false, false, true, false, false], 8, false);
        let k = s.iter().position(|q| q.dist(v2(10.0, 20.0)) < 1e-9).expect("the corner is on the curve");
        // The curve turns sharply there, where a smooth spline would round it off.
        let (d0, d1) = ((s[k] - s[k - 1]).norm(), (s[k + 1] - s[k]).norm());
        assert!(d0.dot(d1) < 0.5, "{:?} {:?}", d0, d1);
        let smooth = spline(&pts, 8, false);
        let j = smooth.iter().position(|q| q.dist(v2(10.0, 20.0)) < 1e-9).unwrap();
        assert!((smooth[j] - smooth[j - 1]).norm().dot((smooth[j + 1] - smooth[j]).norm()) > 0.7);
        // Closed, with one corner: still a loop through every point.
        let c = spline_corners(&pts, &[false, false, true, false, false], 8, true);
        for p in pts {
            assert!(c.iter().any(|q| q.dist(p) < 1e-9));
        }
        assert!(c[0].dist(c[c.len() - 1]) > 1e-9);
    }
}
