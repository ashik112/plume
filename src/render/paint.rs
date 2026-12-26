//! Evaluating paints at a point: gradients, procedural patterns and images.

use crate::color::{rgba, Rgba};
use crate::geom::{v2, V2};
use crate::noise;
use crate::scene::{Paint, PaintKind, PatternKind, Space};

/// Premultiplied RGBA in sRGB space.
pub type Px = [f32; 4];

pub fn premul(c: Rgba) -> Px {
    let a = c.a.clamp(0.0, 1.0) as f32;
    [c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, a]
}

fn stop_color(stops: &[(f64, Rgba)], t: f64, space: Space) -> Rgba {
    if stops.is_empty() {
        return crate::color::CLEAR;
    }
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t <= t1 {
            let u = if t1 > t0 { (t - t0) / (t1 - t0) } else { 1.0 };
            return match space {
                Space::Oklab => c0.mix_oklab(c1, u),
                Space::Srgb => c0.lerp(c1, u),
            };
        }
    }
    stops[stops.len() - 1].1
}

/// A step from 0 to 1 at `edge`, smoothed over a footprint `fw` (anti-aliasing for patterns).
fn aa_step(edge: f64, x: f64, fw: f64) -> f64 {
    let fw = fw.max(1e-6);
    ((x - edge) / fw + 0.5).clamp(0.0, 1.0)
}

/// 1 inside the band |x - c| < half of a periodic pattern, anti-aliased.
fn band(x: f64, half: f64, fw: f64) -> f64 {
    let f = x - x.floor();
    let d = (f - 0.5).abs();
    1.0 - aa_step(half, d, fw)
}

/// The pattern's mixing amount (0 = first paint, 1 = second) at pattern-space point u, where one
/// pixel spans `fw` pattern units.
fn pattern_value(kind: PatternKind, u: V2, fw: f64, seed: u64) -> f64 {
    match kind {
        // Octaves finer than about half a pixel are left out (fbm_lod): they cannot show.
        PatternKind::Noise => (0.5 + 0.9 * noise::fbm_lod(u.x, u.y, seed, 5, fw)).clamp(0.0, 1.0),
        PatternKind::Grain => noise::hash01((u.x * 20.0).floor() as i64, (u.y * 20.0).floor() as i64, seed),
        PatternKind::Stripes => band(u.x, 0.25, fw),
        PatternKind::Checker => {
            let a = aa_step(0.5, u.x - u.x.floor(), fw);
            let b = aa_step(0.5, u.y - u.y.floor(), fw);
            a + b - 2.0 * a * b
        }
        PatternKind::Dots => {
            let c = v2(u.x - u.x.floor() - 0.5, u.y - u.y.floor() - 0.5);
            1.0 - aa_step(0.3, c.len(), fw)
        }
        PatternKind::Hatch => band((u.x + u.y) * std::f64::consts::FRAC_1_SQRT_2, 0.1, fw),
        PatternKind::Cross => {
            let a = band(u.x, 0.08, fw);
            let b = band(u.y, 0.08, fw);
            a.max(b)
        }
        PatternKind::Waves => band(u.y + 0.25 * (u.x * std::f64::consts::TAU).sin(), 0.2, fw),
        PatternKind::Wood => {
            // Growth rings run along x, bent by slow noise; fine fibres are noise stretched along x.
            let warp = noise::fbm(u.x * 0.3, u.y * 1.1, seed, 4) * 1.3;
            let v = (u.y + warp) * 4.0;
            let f = v - v.floor();
            let ring = (0.5 + 0.5 * (std::f64::consts::TAU * v).cos()).powi(6);
            let fibre = 0.5 + noise::fbm(u.x * 0.7, u.y * 28.0, seed ^ 0x9e37, 3);
            let w = (0.55 * ring + 0.25 * f + 0.25 * fibre).clamp(0.0, 1.0);
            // Rings closer than a pixel fade to their average instead of aliasing.
            let fade = (fw * 6.0).clamp(0.0, 1.0);
            w + (0.42 - w) * fade
        }
        PatternKind::Marble => {
            let n = noise::fbm(u.x * 0.55, u.y * 0.55, seed, 5);
            let v = ((u.x + u.y * 0.35) * 1.7 + n * 4.0).sin();
            let vein = (1.0 - v.abs()).powi(10);
            let cloud = 0.18 * (0.5 + noise::fbm(u.x * 1.3, u.y * 1.3, seed ^ 0x51, 3));
            (vein + cloud).clamp(0.0, 1.0)
        }
        PatternKind::Cells => {
            let (f1, f2, _) = noise::worley(u.x, u.y, seed);
            1.0 - aa_step(0.06, f2 - f1, fw * 2.0)
        }
        PatternKind::Paper => (0.5 + noise::fbm_lod(u.x * 3.0, u.y * 3.0, seed, 6, fw * 3.0) * 0.8 + (noise::hash01((u.x * 60.0) as i64, (u.y * 60.0) as i64, seed) - 0.5) * 0.3).clamp(0.0, 1.0),
        PatternKind::Streak => {
            // Graphite dragged along x: noise stretched about 25 times along the stroke, two
            // sizes of streak, broken by the paper's tooth. 0 is graphite, 1 the second paint
            // (by default clear, so the paper shows between the streaks).
            let n = 0.65 * noise::fbm_lod(u.x * 0.04, u.y, seed, 4, fw) + 0.35 * noise::fbm_lod(u.x * 0.1, u.y * 2.6, seed ^ 0x5d1, 3, fw * 2.6);
            let tooth = 0.8 + 0.2 * noise::hash01((u.x * 9.0).floor() as i64, (u.y * 9.0).floor() as i64, seed ^ 0x7a);
            let dense = (0.45 + n * 4.0).clamp(0.0, 1.0) * tooth;
            1.0 - dense
        }
        PatternKind::Smudge => {
            // Graphite rubbed in with a finger or a stump: a continuous tone, lighter and darker in
            // long soft strands along x (noise stretched 7 times along, about 2 units across),
            // a broad mottle, and the paper's tooth (grain about 2/3 of a unit) where the
            // graphite sits in the hollows. Little bare paper, no separate lines.
            let strands = noise::fbm_lod(u.x * 0.07, u.y * 0.5, seed, 2, fw * 0.5);
            let mottle = noise::fbm_lod(u.x * 0.15, u.y * 0.25, seed ^ 0x3c1, 2, fw * 0.25);
            let tooth = (0.5 + 1.6 * noise::fbm_lod(u.x * 1.6, u.y * 1.6, seed ^ 0x7a, 2, fw * 1.6)).clamp(0.0, 1.0);
            let tone = (0.72 + 1.4 * strands + 0.5 * mottle).clamp(0.15, 1.0);
            1.0 - tone * (0.5 + 0.5 * tooth)
        }
        PatternKind::Brick => {
            // Bricks 2 x 1; mortar on whole rows, and every other row shifted half a brick.
            let row = u.y.floor();
            let x = u.x * 0.5 + if (row as i64).rem_euclid(2) == 0 { 0.0 } else { 0.5 };
            let mortar_h = 1.0 - band(u.y, 0.44, fw);
            let mortar_v = 1.0 - band(x, 0.47, fw * 0.5);
            mortar_h.max(mortar_v)
        }
        PatternKind::Scales => {
            // Overlapping discs in rows half a unit apart, each row shifted half a disc, upper
            // rows on top: every scale shows its lower half, outlined and shaded toward the rim.
            let j0 = (u.y * 2.0).floor() as i64 - 1;
            for j in j0..=j0 + 2 {
                let cy = j as f64 * 0.5;
                let off = if j.rem_euclid(2) == 0 { 0.0 } else { 0.5 };
                let cx = (u.x - off).round() + off;
                let r = v2(u.x - cx, u.y - cy).len();
                if r <= 0.5 + 1e-9 {
                    let rim = aa_step(0.43, r, fw);
                    return (rim * 0.9 + (r / 0.5).powi(2) * 0.35).min(1.0);
                }
            }
            0.0
        }
    }
}

/// Samples a paint at canvas point `p`; `px` is the size of one pixel in canvas units.
pub fn eval(paint: &Paint, p: V2, px: f64) -> Rgba {
    let q = paint.inv.apply(p);
    match &paint.kind {
        PaintKind::Solid(c) => *c,
        PaintKind::Linear { stops, p0, p1 } => {
            let d = *p1 - *p0;
            let dd = d.dot(d);
            let t = if dd > 0.0 { (q - *p0).dot(d) / dd } else { 0.0 };
            stop_color(stops, t, paint.space)
        }
        PaintKind::Radial { stops, c, r } => {
            let t = if *r > 0.0 { q.dist(*c) / r } else { 0.0 };
            stop_color(stops, t, paint.space)
        }
        PaintKind::Conic { stops, c, angle } => {
            let d = q - *c;
            let a = (d.y.atan2(d.x).to_degrees() - angle).rem_euclid(360.0);
            stop_color(stops, a / 360.0, paint.space)
        }
        PaintKind::Pattern { kind, a, b, scale, angle, seed, amount } => {
            let u = q.rot(-angle) * (1.0 / scale);
            // How many pattern units one pixel covers, including the paint's own scaling.
            let k = paint.inv.max_scale();
            let fw = px * k / scale;
            let m = pattern_value(*kind, u, fw, *seed) * amount;
            let ca = eval(a, p, px);
            if m <= 0.0 {
                return ca;
            }
            let cb = eval(b, p, px);
            ca.lerp(cb, m)
        }
        PaintKind::Image { img, min, size } => {
            let u = (q.x - min.x) / size.x * img.w as f64 - 0.5;
            let v = (q.y - min.y) / size.y * img.h as f64 - 0.5;
            sample(img, u, v)
        }
    }
}

/// How solid a picture is at canvas point `p`: the alpha `eval` gives there, without working out the
/// colour. 1 for any other paint.
pub fn image_alpha(paint: &Paint, p: V2) -> f64 {
    let PaintKind::Image { img, min, size } = &paint.kind else { return 1.0 };
    let (w, h) = (img.w as i64, img.h as i64);
    if w == 0 || h == 0 {
        return 0.0;
    }
    let q = paint.inv.apply(p);
    let (u, v) = ((q.x - min.x) / size.x * w as f64 - 0.5, (q.y - min.y) / size.y * h as f64 - 0.5);
    let (x0, y0) = (u.floor(), v.floor());
    let get = |x: i64, y: i64| img.rgba[((y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) * 4) as usize + 3];
    let (x, y) = (x0 as i64, y0 as i64);
    let c = [get(x, y), get(x + 1, y), get(x, y + 1), get(x + 1, y + 1)];
    if c == [c[0]; 4] {
        return c[0] as f64 / 255.0;
    }
    let ([a, b, c, d], fx, fy) = (c.map(f64::from), u - x0, v - y0);
    ((a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy) / 255.0
}

/// Bilinear image sample at pixel coordinates (centres at integers), clamped at the edges.
fn sample(img: &crate::scene::Image, u: f64, v: f64) -> Rgba {
    let (w, h) = (img.w as i64, img.h as i64);
    if w == 0 || h == 0 {
        return crate::color::CLEAR;
    }
    let x0 = u.floor();
    let y0 = v.floor();
    let (fx, fy) = (u - x0, v - y0);
    let get = |x: i64, y: i64| -> [f64; 4] {
        let x = x.clamp(0, w - 1);
        let y = y.clamp(0, h - 1);
        let i = ((y * w + x) * 4) as usize;
        let a = img.rgba[i + 3] as f64 / 255.0;
        // Interpolate premultiplied so transparent pixels do not bleed colour.
        [img.rgba[i] as f64 / 255.0 * a, img.rgba[i + 1] as f64 / 255.0 * a, img.rgba[i + 2] as f64 / 255.0 * a, a]
    };
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b, c, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
    let mut o = [0.0; 4];
    for i in 0..4 {
        o[i] = (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
    }
    if o[3] <= 1e-9 {
        return crate::color::CLEAR;
    }
    rgba(o[0] / o[3], o[1] / o[3], o[2] / o[3], o[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise and Paper with every octave, as before octaves finer than a pixel were dropped.
    fn all_octaves(kind: PatternKind, u: V2, seed: u64) -> f64 {
        match kind {
            PatternKind::Noise => (0.5 + 0.9 * noise::fbm(u.x, u.y, seed, 5)).clamp(0.0, 1.0),
            _ => (0.5 + noise::fbm(u.x * 3.0, u.y * 3.0, seed, 6) * 0.8 + (noise::hash01((u.x * 60.0) as i64, (u.y * 60.0) as i64, seed) - 0.5) * 0.3).clamp(0.0, 1.0),
        }
    }

    #[test]
    fn image_alpha_is_the_alpha_of_the_sample() {
        let rgba: Vec<u8> = (0..5 * 4 * 4).map(|i| (i * 37 % 256) as u8).collect();
        let img = std::sync::Arc::new(crate::scene::Image { w: 5, h: 4, rgba, see_through: true, path: String::new() });
        let mut p = Paint::solid(crate::color::CLEAR);
        p.kind = PaintKind::Image { img, min: v2(-1.0, 2.0), size: v2(10.0, 6.0) };
        for i in 0..400 {
            let q = v2(-3.0 + (i % 20) as f64 * 0.7, (i / 20) as f64 * 0.5);
            assert!((image_alpha(&p, q) - eval(&p, q, 1.0).a).abs() < 1e-12, "{:?}", q);
        }
    }

    #[test]
    fn dropping_subpixel_octaves_barely_changes_noise_and_paper() {
        for kind in [PatternKind::Noise, PatternKind::Paper] {
            let (mut worst, mut total, mut n) = (0.0f64, 0.0, 0);
            for j in 0..200 {
                for i in 0..200 {
                    let u = v2(i as f64 * 0.173 - 7.0, j as f64 * 0.131 + 3.0);
                    // Zoomed in far enough that every octave is wider than a pixel: unchanged.
                    assert_eq!(pattern_value(kind, u, 1e-4, 5), all_octaves(kind, u, 5));
                    // One pixel = 1/6 unit, as fill(pattern="paper", scale=6) at render scale 1.
                    let d = (pattern_value(kind, u, 1.0 / 6.0, 5) - all_octaves(kind, u, 5)).abs();
                    worst = worst.max(d);
                    total += d;
                    n += 1;
                }
            }
            // Some octaves were dropped, but the mix between the two colours moves by at most a
            // few hundredths.
            assert!(worst > 0.0 && worst < 0.08 && total / (n as f64) < 0.02, "{kind:?}: worst {worst}, mean {}", total / n as f64);
        }
    }

    #[test]
    fn streaks_run_along_and_leave_paper_between() {
        // Neighbours along a streak (x) are alike; across it (y) they differ: long thin streaks.
        let (mut along, mut across, mut clear, mut dark, mut n) = (0.0, 0.0, 0, 0, 0);
        for j in 0..120 {
            for i in 0..120 {
                let u = v2(i as f64 * 0.7, j as f64 * 0.37);
                let v = pattern_value(PatternKind::Streak, u, 0.0, 3);
                along += (v - pattern_value(PatternKind::Streak, u + v2(0.5, 0.0), 0.0, 3)).abs();
                across += (v - pattern_value(PatternKind::Streak, u + v2(0.0, 0.5), 0.0, 3)).abs();
                clear += (v > 0.95) as usize;
                dark += (v < 0.4) as usize;
                n += 1;
            }
        }
        assert!(across > along * 3.0, "along {along}, across {across}");
        // Both paper and graphite show: neither covers almost everything.
        let (c, d) = (clear as f64 / n as f64, dark as f64 / n as f64);
        assert!(c > 0.1 && d > 0.1 && c < 0.85, "clear {c}, dark {d}");
    }
}
