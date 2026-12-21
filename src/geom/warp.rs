//! Non-affine deformations of a region. Each densifies the outline first so straight edges bend
//! smoothly, maps every point, and cleans the result (a strong warp can fold an outline over).

use super::curve::densify;
use super::overlay::{normalize, FillRule};
use super::{v2, Region, V2};
use crate::noise;

fn warp(r: &Region, step: f64, f: impl Fn(V2) -> V2) -> Region {
    let contours: Vec<Vec<V2>> = r.contours.iter().map(|c| densify(c, step, true).into_iter().map(&f).collect()).collect();
    normalize(&contours, FillRule::NonZero)
}

/// A sine wave across the shape: points move along `axis` ('x' moves x by a wave running down y,
/// 'y' moves y by a wave running along x) by `amp`, with wavelength `len` and phase in degrees.
pub fn wave(r: &Region, amp: f64, len: f64, phase: f64, axis: char, tol: f64) -> Region {
    let len = if len.abs() > 1e-9 { len } else { 1.0 };
    let step = (len / 24.0).max(tol * 4.0);
    let k = std::f64::consts::TAU / len;
    let ph = phase.to_radians();
    warp(r, step, |p| if axis == 'x' { v2(p.x + amp * (p.y * k + ph).sin(), p.y) } else { v2(p.x, p.y + amp * (p.x * k + ph).sin()) })
}

/// Hand-drawn wobble: every point moves by smooth noise of size `amp` and feature size `scale`.
pub fn wobble(r: &Region, amp: f64, scale: f64, seed: f64, tol: f64) -> Region {
    let scale = scale.abs().max(1e-6);
    let step = (scale / 6.0).max(tol * 4.0);
    let s = (seed * 1000.0) as i64 as u64;
    warp(r, step, |p| {
        let dx = noise::fbm(p.x / scale, p.y / scale, s, 3);
        let dy = noise::fbm(p.x / scale + 31.7, p.y / scale - 11.3, s ^ 0x5bd1, 3);
        p + v2(dx, dy) * (amp * 2.0)
    })
}

/// Bends the shape along `axis` into an arc turning `angle` degrees over its length, about its
/// bounding-box centre. Positive angles bend the ends up on screen ('x' axis) or right ('y').
pub fn bend(r: &Region, angle: f64, axis: char, tol: f64) -> Region {
    let bb = r.bbox();
    if bb.is_empty() || angle.abs() < 1e-9 {
        return r.clone();
    }
    let c = bb.center();
    let len = if axis == 'x' { bb.w() } else { bb.h() };
    if len <= 0.0 {
        return r.clone();
    }
    let theta = angle.to_radians();
    let radius = len / theta;
    let step = (len / 64.0).max(tol * 4.0);
    warp(r, step, |p| {
        // u runs along the axis, v across it; the arc's centre sits `radius` across from the shape.
        let (u, v) = if axis == 'x' { (p.x - c.x, -(p.y - c.y)) } else { (p.y - c.y, p.x - c.x) };
        let a = u / radius;
        let rr = radius - v;
        let (nu, nv) = (rr * a.sin(), radius - rr * a.cos());
        if axis == 'x' {
            v2(c.x + nu, c.y - nv)
        } else {
            v2(c.x + nv, c.y + nu)
        }
    })
}

/// Tapers the shape along `axis`: the far end (max y for 'y', max x for 'x') is scaled by
/// `factor` across the axis, the near end kept, linearly in between.
pub fn taper(r: &Region, factor: f64, axis: char, tol: f64) -> Region {
    let bb = r.bbox();
    if bb.is_empty() {
        return r.clone();
    }
    let c = bb.center();
    let step = (bb.w().max(bb.h()) / 48.0).max(tol * 4.0);
    warp(r, step, |p| {
        if axis == 'x' {
            let t = if bb.w() > 0.0 { (p.x - bb.min.x) / bb.w() } else { 0.0 };
            let k = 1.0 + (factor - 1.0) * t;
            v2(p.x, c.y + (p.y - c.y) * k)
        } else {
            let t = if bb.h() > 0.0 { (p.y - bb.min.y) / bb.h() } else { 0.0 };
            let k = 1.0 + (factor - 1.0) * t;
            v2(c.x + (p.x - c.x) * k, p.y)
        }
    })
}

/// Twists the shape about its centre: points turn by `angle` degrees at the outer edge, less
/// toward the middle.
pub fn twist(r: &Region, angle: f64, tol: f64) -> Region {
    let bb = r.bbox();
    if bb.is_empty() {
        return r.clone();
    }
    let c = bb.center();
    let rmax = (bb.w().max(bb.h()) / 2.0).max(1e-9);
    let step = (rmax / 32.0).max(tol * 4.0);
    warp(r, step, |p| {
        let d = p - c;
        let t = (d.len() / rmax).min(1.0);
        c + d.rot(angle * t)
    })
}

/// Chaikin corner cutting: each pass replaces every corner by two points a quarter of the way
/// along its edges, rounding the outline.
pub fn chaikin(r: &Region, passes: usize) -> Region {
    let mut contours = r.contours.clone();
    for _ in 0..passes.min(8) {
        contours = contours
            .into_iter()
            .map(|c| {
                let n = c.len();
                let mut out = Vec::with_capacity(n * 2);
                for i in 0..n {
                    let (a, b) = (c[i], c[(i + 1) % n]);
                    out.push(a.lerp(b, 0.25));
                    out.push(a.lerp(b, 0.75));
                }
                out
            })
            .collect();
    }
    normalize(&contours, FillRule::NonZero)
}
