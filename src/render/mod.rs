//! Turns a scene into pixels. Parts are painted in order, each as its own layer (fill, inner
//! shadow, bevel, grain, stroke, then blur), with drop shadows and glow beneath it, and blended
//! onto the canvas. Lights, if any, then light the whole picture, with soft shadows from the
//! parts that cast them. Compositing is in sRGB space with premultiplied alpha, as browsers do,
//! so a picture matches its SVG export.

pub mod fx;
pub mod paint;
pub mod pixel;
pub mod raster;

use crate::color::{self, Rgba};
use crate::geom::stroke::{self, Cap, StrokeStyle};
use crate::geom::{v2, Region, V2};
use crate::noise;
use crate::scene::{Blend, LightKind, Paint, PaintKind, Part, Scene, Settings, Shadow};
use paint::{premul, Px};
use raster::{rasterize, IRect, Mask};

/// A rendered picture: premultiplied sRGB RGBA, plus how much of each pixel is unlit (emissive).
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Px>,
    pub emit: Vec<f32>,
}

impl Canvas {
    pub fn rect(&self) -> IRect {
        IRect { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 }
    }
}

/// The stroke of a part as a region, honouring its align and dash.
pub fn stroke_region(part: &Part, tol: f64) -> Option<Region> {
    let s = part.style.stroke.as_ref()?;
    if part.region.is_empty() {
        return None;
    }
    let mut paths: Vec<(Vec<V2>, bool)> = part.region.contours.iter().map(|c| (c.clone(), true)).collect();
    if !s.dash.is_empty() {
        paths = stroke::dash(&paths, &s.dash, 0.0);
    }
    let width = if s.align == 0.0 { s.width } else { s.width * 2.0 };
    let cap = if s.dash.is_empty() { Cap::Butt } else { s.cap };
    let st = StrokeStyle { width, join: s.join, cap, miter_limit: 4.0, tol };
    let r = stroke::stroke(&paths, &st);
    Some(if s.align < 0.0 {
        r.intersection(&part.region)
    } else if s.align > 0.0 {
        r.difference(&part.region)
    } else {
        r
    })
}

/// The canvas size in pixels for the settings at `scale`.
pub fn pixel_size(s: &Settings, scale: f64) -> (usize, usize) {
    (((s.width * scale).round() as usize).max(1), ((s.height * scale).round() as usize).max(1))
}

fn blend_px(d: Px, s: Px, mode: Blend) -> Px {
    let sa = s[3];
    if sa <= 0.0 {
        return d;
    }
    let da = d[3];
    match mode {
        Blend::Normal => [s[0] + d[0] * (1.0 - sa), s[1] + d[1] * (1.0 - sa), s[2] + d[2] * (1.0 - sa), sa + da * (1.0 - sa)],
        Blend::Add => [(s[0] + d[0]).min(1.0), (s[1] + d[1]).min(1.0), (s[2] + d[2]).min(1.0), (sa + da).min(1.0)],
        _ => {
            let mut o = [0.0f32; 4];
            for i in 0..3 {
                let cs = (s[i] / sa).clamp(0.0, 1.0);
                let cd = if da > 0.0 { (d[i] / da).clamp(0.0, 1.0) } else { 0.0 };
                let b = match mode {
                    Blend::Multiply => cs * cd,
                    Blend::Screen => cs + cd - cs * cd,
                    Blend::Overlay => {
                        if cd <= 0.5 {
                            2.0 * cs * cd
                        } else {
                            1.0 - 2.0 * (1.0 - cs) * (1.0 - cd)
                        }
                    }
                    Blend::Darken => cs.min(cd),
                    Blend::Lighten => cs.max(cd),
                    Blend::Difference => (cs - cd).abs(),
                    Blend::SoftLight => {
                        if cs <= 0.5 {
                            cd - (1.0 - 2.0 * cs) * cd * (1.0 - cd)
                        } else {
                            let dd = if cd <= 0.25 { ((16.0 * cd - 12.0) * cd + 4.0) * cd } else { cd.sqrt() };
                            cd + (2.0 * cs - 1.0) * (dd - cd)
                        }
                    }
                    _ => cs,
                };
                o[i] = s[i] * (1.0 - da) + d[i] * (1.0 - sa) + sa * da * b;
            }
            o[3] = sa + da * (1.0 - sa);
            o
        }
    }
}

/// Composites `layer` (over rect `r`) onto the canvas.
fn composite(cv: &mut Canvas, r: IRect, layer: &[Px], mode: Blend, opacity: f32, emissive: bool) {
    let i = r.intersect(&cv.rect());
    if i.is_empty() {
        return;
    }
    let lw = r.w();
    let cw = cv.w;
    let e_src = if emissive { 1.0 } else { 0.0 };
    for y in i.y0..i.y1 {
        let lrow = (y - r.y0) as usize * lw;
        let crow = y as usize * cw;
        for x in i.x0..i.x1 {
            let mut s = layer[lrow + (x - r.x0) as usize];
            if s[3] <= 0.0 {
                continue;
            }
            if opacity < 1.0 {
                for c in &mut s {
                    *c *= opacity;
                }
            }
            let k = crow + x as usize;
            cv.px[k] = blend_px(cv.px[k], s, mode);
            cv.emit[k] = e_src * s[3] + cv.emit[k] * (1.0 - s[3]);
        }
    }
}

/// Draws a shadow or glow: the silhouette grown by `spread`, blurred, moved, in one colour.
/// For pixel art (`hard`) a shadow gets a hard edge again, so it is a flat shape, and a glow
/// becomes two flat rings, the outer one half as strong.
fn draw_shadow(cv: &mut Canvas, sil: &Mask, s: &Shadow, scale: f64, opacity: f32, hard: bool, glow: bool) {
    let m = fx::spread(sil, s.spread * scale);
    let mut m = fx::blur_mask(&m, s.blur * scale / 2.0);
    if hard && glow {
        for a in &mut m.a {
            *a = if *a >= 0.3 { 1.0 } else if *a >= 0.08 { 0.5 } else { 0.0 };
        }
    } else if hard {
        harden(&mut m);
    }
    let (dx, dy) = ((s.offset.x * scale).round() as i32, (s.offset.y * scale).round() as i32);
    let r = IRect { x0: m.r.x0 + dx, y0: m.r.y0 + dy, x1: m.r.x1 + dx, y1: m.r.y1 + dy };
    let c = premul(s.color);
    let layer: Vec<Px> = m.a.iter().map(|&a| [c[0] * a, c[1] * a, c[2] * a, c[3] * a]).collect();
    composite(cv, r, &layer, Blend::Normal, opacity, false);
}

/// Everything needed to draw one part.
pub struct PartMasks {
    pub fill: Option<Mask>,
    pub stroke: Option<Mask>,
}

/// Pixel art: a pixel is in a shape or out of it, by half coverage.
fn harden(m: &mut Mask) {
    for a in &mut m.a {
        *a = if *a >= 0.5 { 1.0 } else { 0.0 };
    }
}

/// `hard`: no anti-aliasing (pixel art).
pub fn part_masks(part: &Part, scale: f64, clip: IRect, tol: f64, hard: bool) -> PartMasks {
    let fill = part.style.fill.as_ref().map(|_| match &part.sketch {
        Some(sk) => sketch_mask(part, sk, scale, clip, tol),
        None => rasterize(&part.region, scale, clip),
    });
    let stroke = stroke_region(part, tol).map(|r| rasterize(&r, scale, clip));
    let mut pm = PartMasks { fill, stroke };
    if hard {
        pm.fill.iter_mut().chain(pm.stroke.iter_mut()).for_each(harden);
    }
    pm
}

/// The paper's tooth at a canvas point: 0 in its hollows, 1 on the peaks that catch graphite.
/// It is the same paper under every part, so strokes that cross share their white specks.
fn tooth(x: f64, y: f64) -> f32 {
    let n = noise::perlin(x / 1.5, y / 1.1, 9001) * 0.6 + noise::perlin(x / 0.6, y / 0.7, 9002) * 0.4;
    (0.5 + n * 1.25).clamp(0.0, 1.0) as f32
}

/// How much graphite a pencil part leaves on each pixel: its marks drawn one over another, so
/// they darken where they cross, clipped to the part if asked, then broken up by the paper's
/// tooth (light strokes catch only its peaks) and varied a little in darkness.
fn sketch_mask(part: &Part, sk: &crate::scene::Sketch, scale: f64, clip: IRect, tol: f64) -> Mask {
    let mut b = sk.marks.iter().fold(crate::geom::Rect::EMPTY, |r, m| r.union(&m.bbox()));
    if sk.clip {
        b = b.intersect(&part.region.bbox());
    }
    if b.is_empty() {
        return Mask::empty(IRect { x0: clip.x0, y0: clip.y0, x1: clip.x0, y1: clip.y0 });
    }
    let c = |v: f64| v.clamp(-1e8, 1e8);
    let r = IRect { x0: c((b.min.x * scale).floor()) as i32, y0: c((b.min.y * scale).floor()) as i32, x1: c((b.max.x * scale).ceil()) as i32 + 1, y1: c((b.max.y * scale).ceil()) as i32 + 1 }.intersect(&clip);
    if r.is_empty() {
        return Mask::empty(IRect { x0: clip.x0, y0: clip.y0, x1: clip.x0, y1: clip.y0 });
    }
    let w = r.w();
    // What each pixel still lets through: every mark takes its share.
    let mut through = vec![1.0f32; w * r.h()];
    for mk in &sk.marks {
        let mm = rasterize(&Region { contours: mk.loops(tol) }, scale, r);
        let i = mm.r.intersect(&r);
        let mw = mm.r.w();
        for y in i.y0..i.y1 {
            for x in i.x0..i.x1 {
                let a = mm.a[(y - mm.r.y0) as usize * mw + (x - mm.r.x0) as usize];
                if a > 0.0 {
                    through[(y - r.y0) as usize * w + (x - r.x0) as usize] *= 1.0 - mk.tone * a;
                }
            }
        }
    }
    let cm = if sk.clip { Some(rasterize(&part.region, scale, r)) } else { None };
    let g = sk.grain.clamp(0.0, 1.0) as f32;
    let mut out = Mask::empty(r);
    for (k, t) in through.iter().enumerate() {
        let mut v = 1.0 - t;
        if let Some(cm) = &cm {
            v *= cm.get(r.x0 + (k % w) as i32, r.y0 + (k / w) as i32);
        }
        if v <= 0.0 {
            continue;
        }
        let (x, y) = ((r.x0 as f64 + (k % w) as f64 + 0.5) / scale, (r.y0 as f64 + (k / w) as f64 + 0.5) / scale);
        if g > 0.0 {
            // Light pressure marks only the peaks; heavy pressure fills most hollows too.
            let caught = ((tooth(x, y) - (1.0 - v) + 0.2) / 0.4).clamp(0.0, 1.0);
            v *= 1.0 - g + g * (0.3 + 0.9 * caught);
        }
        // Pressure comes and goes along a stroke.
        let shade = 1.0 + 0.6 * noise::fbm(x / 20.0, y / 20.0, 4242, 2) as f32;
        out.a[k] = (v * shade).clamp(0.0, 1.0);
    }
    out
}

/// Fades a fill out toward the outline of its area: the mask times a ramp from nothing on the
/// outline to full strength `r` pixels inside, so a patch of shading has no hard edge while the
/// paint, pattern or hatching inside stays sharp (blur() would smear them too). Measured on the
/// area itself, so it fades where the area ends, not where the canvas does.
fn feather(m: &mut Mask, region: &Region, scale: f64, r: f64) {
    let sigma = r / 2.0;
    let pad = (sigma * 3.0).ceil() as i32 + 1;
    let inside = fx::blur_mask(&rasterize(region, scale, m.r.grow(pad)), sigma);
    let w = m.r.w();
    for (k, a) in m.a.iter_mut().enumerate() {
        if *a <= 0.0 {
            continue;
        }
        // The blurred area is a half on its outline and near 1 two sigmas in.
        let f = ((inside.get(m.r.x0 + (k % w) as i32, m.r.y0 + (k / w) as i32) - 0.5) * 2.0).clamp(0.0, 1.0);
        *a *= f * f * (3.0 - 2.0 * f);
    }
}

/// Frays a streak fill where its outline cuts across the streaks: each streak stops at its own
/// point up to `r` pixels short of the outline (measured along the streaks), as pencil strokes
/// end raggedly instead of on a ruled line. Edges running along the streaks are left as they are.
fn fray(m: &mut Mask, region: &Region, scale: f64, paint: &crate::scene::Paint, r: f64) {
    let crate::scene::PaintKind::Pattern { kind: kind @ (crate::scene::PatternKind::Streak | crate::scene::PatternKind::Smudge), scale: ps, angle, seed, .. } = &paint.kind else {
        return;
    };
    // Streaks end one by one, sharply; rubbed graphite ends in soft, broader tongues.
    let (rows, soft) = if *kind == crate::scene::PatternKind::Smudge { (0.5, (0.3 * r).max(1.5)) } else { (1.3, 1.5) };
    let Some(fwd) = paint.inv.inverse() else { return };
    // The streaks run along +x of the pattern, turned by `angle`: that direction on the canvas.
    let dp = v2(1.0, 0.0).rot(*angle);
    let dc = v2(fwd.a * dp.x + fwd.c * dp.y, fwd.b * dp.x + fwd.d * dp.y);
    if !(dc.len() > 1e-12) {
        return;
    }
    let dc = dc * (1.0 / dc.len());
    let reach = r.ceil().max(1.0) as i32;
    let inside = rasterize(region, scale, m.r.grow(reach + 1));
    let w = m.r.w();
    let out = |x: f64, y: f64| inside.get(x.round() as i32, y.round() as i32) < 0.5;
    for (k, a) in m.a.iter_mut().enumerate() {
        if *a <= 0.0 {
            continue;
        }
        let (px, py) = ((m.r.x0 + (k % w) as i32) as f64, (m.r.y0 + (k / w) as i32) as f64);
        // Pixels to the outline along the streaks, either way (none within reach: untouched).
        let mut d = None;
        for s in 1..=reach {
            let t = s as f64;
            if out(px + dc.x * t, py + dc.y * t) || out(px - dc.x * t, py - dc.y * t) {
                d = Some(t - 0.5);
                break;
            }
        }
        let Some(d) = d else { continue };
        // Each streak (a row of the pattern) stops at its own depth, from 0 to r.
        let q = paint.inv.apply(v2((px + 0.5) / scale, (py + 0.5) / scale));
        let row = q.rot(-angle).y / ps * rows;
        let (i, f) = (row.floor(), row - row.floor());
        let h = |j: f64| noise::hash01(j as i64, 17, seed ^ 0xF4A7);
        let f = f * f * (3.0 - 2.0 * f);
        let stop = (h(i) * (1.0 - f) + h(i + 1.0) * f) * r;
        *a *= ((d - stop) / soft + 0.5).clamp(0.0, 1.0) as f32;
    }
}

/// What casts a part's shadows: its fill and stroke together. With `cutout`, the part's fill when that
/// is a picture with see-through parts, the fill counts only as far as the picture shows.
fn silhouette(pm: &PartMasks, cutout: Option<&Paint>, scale: f64, threads: usize) -> Option<Mask> {
    let cut = cutout.zip(pm.fill.as_ref()).map(|(p, f)| {
        let (mut f, r, w) = (f.clone(), f.r, f.r.w());
        fx::par_rows(&mut f.a, w, threads, |y0, rows| {
            for (k, a) in rows.iter_mut().enumerate() {
                if *a > 0.0 {
                    let q = v2((r.x0 as f64 + (k % w) as f64 + 0.5) / scale, (r.y0 as f64 + (y0 + k / w) as f64 + 0.5) / scale);
                    *a *= paint::image_alpha(p, q) as f32;
                }
            }
        });
        f
    });
    match (cut.as_ref().or(pm.fill.as_ref()), &pm.stroke) {
        (Some(f), Some(s)) => {
            let mut m = f.reframe(f.r.union(&s.r));
            m.max_with(s);
            Some(m)
        }
        (Some(f), None) => Some(f.clone()),
        (None, Some(s)) => Some(s.clone()),
        (None, None) => None,
    }
}

fn draw_part(cv: &mut Canvas, part: &Part, settings: &Settings, scale: f64, light_dir: Option<V2>, threads: usize) {
    let st = &part.style;
    let reach = (st.reach() * scale).ceil() as i32 + 2;
    let clip = cv.rect().grow(reach);
    let tol = (0.25 / scale).min(0.1);
    let hard = settings.pixel.is_some();
    let pm = part_masks(part, scale, clip, tol, hard);
    let cutout = st.fill.as_ref().filter(|p| p.is_cutout() && !(st.shadows.is_empty() && st.glow.is_none()));
    let sil = match silhouette(&pm, cutout, scale, threads) {
        Some(s) if !s.r.is_empty() => s,
        _ => return,
    };
    let op = st.opacity as f32;
    for s in &st.shadows {
        draw_shadow(cv, &sil, s, scale, op, hard, false);
    }
    if let Some(g) = &st.glow {
        draw_shadow(cv, &sil, g, scale, op, hard, true);
    }

    // The part's own layer.
    let blur_pad = if st.blur > 0.0 { (st.blur * scale / 2.0 * 3.0).ceil() as i32 + 1 } else { 0 };
    let lr = sil.r.intersect(&clip);
    if lr.is_empty() {
        return;
    }
    let (lw, lh) = (lr.w(), lr.h());
    let mut layer = vec![[0.0f32; 4]; lw * lh];
    // Patterns smooth their edges over a pixel; pixel art keeps them hard.
    let px_size = if hard { 1e-6 } else { 1.0 / scale };
    if let (Some(fill), Some(fm)) = (&st.fill, &pm.fill) {
        let mut fm = fm.reframe(lr);
        if st.fray > 0.0 && !hard && part.sketch.is_none() {
            fray(&mut fm, &part.region, scale, fill, st.fray * scale);
        }
        if st.feather > 0.0 && !hard && part.sketch.as_ref().is_none_or(|s| s.clip) {
            feather(&mut fm, &part.region, scale, st.feather * scale);
        }
        let solid = fill.as_solid().map(premul);
        fx::par_rows(&mut layer, lw, threads, |y0, rows| {
            for (k, out) in rows.iter_mut().enumerate() {
                let (x, y) = (k % lw, y0 + k / lw);
                let a = fm.a[y * lw + x];
                if a <= 0.0 {
                    continue;
                }
                let c = match solid {
                    Some(c) => c,
                    None => {
                        let p = v2((lr.x0 as f64 + x as f64 + 0.5) / scale, (lr.y0 as f64 + y as f64 + 0.5) / scale);
                        premul(paint::eval(fill, p, px_size))
                    }
                };
                *out = [c[0] * a, c[1] * a, c[2] * a, c[3] * a];
            }
        });
        if let (PaintKind::Image { img, .. }, true) = (&fill.kind, fill.is_cutout() && (st.inner.is_some() || st.bevel.is_some())) {
            // Both follow what the picture shows: the layer holds only the fill so far, so its alpha,
            // against the picture's most solid pixel (one that is faint all over keeps its edges).
            let top = img.rgba.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0).max(1);
            let k = 255.0 / top as f32;
            fm.a.iter_mut().zip(&layer).for_each(|(a, p)| *a = (p[3] * k).min(1.0));
        }
        if let Some(sh) = &st.inner {
            inner_shadow(&mut layer, lr, &fm, sh, scale, hard);
        }
        if let Some(b) = &st.bevel {
            bevel(&mut layer, lr, &fm, b, light_dir, scale);
        }
        if st.grain > 0.0 {
            let g = st.grain as f32 * 0.25;
            for (k, out) in layer.iter_mut().enumerate() {
                if out[3] <= 0.0 {
                    continue;
                }
                let (x, y) = (lr.x0 as i64 + (k % lw) as i64, lr.y0 as i64 + (k / lw) as i64);
                let n = (noise::hash01(x, y, 77 + settings.seed) as f32 - 0.5) * g * out[3];
                let a = out[3];
                for c in out.iter_mut().take(3) {
                    *c = (*c + n).clamp(0.0, a);
                }
            }
        }
    }
    if let (Some(s), Some(sm)) = (&st.stroke, &pm.stroke) {
        let sm = sm.reframe(lr);
        let solid = s.paint.as_solid().map(premul);
        for (k, out) in layer.iter_mut().enumerate() {
            let a = sm.a[k];
            if a <= 0.0 {
                continue;
            }
            let c = match solid {
                Some(c) => c,
                None => {
                    let p = v2((lr.x0 as f64 + (k % lw) as f64 + 0.5) / scale, (lr.y0 as f64 + (k / lw) as f64 + 0.5) / scale);
                    premul(paint::eval(&s.paint, p, px_size))
                }
            };
            let src = [c[0] * a, c[1] * a, c[2] * a, c[3] * a];
            *out = blend_px(*out, src, Blend::Normal);
        }
    }
    let (lr, layer) = if blur_pad > 0 {
        let r2 = lr.grow(blur_pad);
        let (w2, h2) = (r2.w(), r2.h());
        let mut chans = vec![vec![0.0f32; w2 * h2]; 4];
        for y in 0..lh {
            for x in 0..lw {
                let v = layer[y * lw + x];
                let k = (y + blur_pad as usize) * w2 + x + blur_pad as usize;
                for c in 0..4 {
                    chans[c][k] = v[c];
                }
            }
        }
        let amax = layer.iter().fold(0.0f32, |m, p| m.max(p[3]));
        for ch in chans.iter_mut() {
            fx::blur_buf(ch, w2, h2, st.blur * scale / 2.0);
        }
        let mut out: Vec<Px> = (0..w2 * h2).map(|k| [chans[0][k], chans[1][k], chans[2][k], chans[3][k]]).collect();
        if hard {
            // Pixel art: the blur rounds and grows the shape, which keeps a hard edge.
            for p in out.iter_mut() {
                let a = p[3];
                *p = if a >= 0.5 * amax && a > 0.0 { [p[0] / a * amax, p[1] / a * amax, p[2] / a * amax, amax] } else { [0.0; 4] };
            }
        }
        (r2, out)
    } else {
        (lr, layer)
    };
    composite(cv, lr, &layer, st.blend, op, st.unlit);
}

fn inner_shadow(layer: &mut [Px], lr: IRect, fm: &Mask, s: &Shadow, scale: f64, hard: bool) {
    // The outside of the fill, moved and blurred, shows inside it.
    let (dx, dy) = ((s.offset.x * scale).round() as i32, (s.offset.y * scale).round() as i32);
    let pad = (s.blur * scale * 1.5).ceil() as i32 + dx.abs().max(dy.abs()) + 2;
    let r = lr.grow(pad);
    let mut inv = Mask::empty(r);
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            inv.a[(y - r.y0) as usize * r.w() + (x - r.x0) as usize] = 1.0 - fm.get(x - dx, y - dy);
        }
    }
    let inv = fx::spread(&inv, s.spread * scale);
    let mut b = fx::blur_mask(&inv, s.blur * scale / 2.0);
    if hard {
        harden(&mut b);
    }
    let c = premul(s.color);
    let lw = lr.w();
    for (k, out) in layer.iter_mut().enumerate() {
        let (x, y) = (lr.x0 + (k % lw) as i32, lr.y0 + (k / lw) as i32);
        let m = fm.a[k];
        if m <= 0.0 {
            continue;
        }
        let a = b.get(x, y).clamp(0.0, 1.0) * m;
        let src = [c[0] * a, c[1] * a, c[2] * a, c[3] * a];
        // Inside the fill only: keep the layer's coverage.
        let al = out[3];
        let o = blend_px(*out, src, Blend::Normal);
        *out = [o[0].min(al), o[1].min(al), o[2].min(al), al];
    }
}

fn bevel(layer: &mut [Px], lr: IRect, fm: &Mask, b: &crate::scene::Bevel, light_dir: Option<V2>, scale: f64) {
    let (lw, lh) = (lr.w(), lr.h());
    // Measured on a padded frame: an edge lying on the layer's border still has outside next to it.
    let pr = lr.grow(2);
    let pw = pr.w();
    let dpad = fx::distance_field(pr, |i| fm.get(pr.x0 + (i % pw) as i32, pr.y0 + (i / pw) as i32) < 0.5);
    let dist: Vec<f32> = (0..lw * lh).map(|i| dpad[(i / lw + 2) * pw + i % lw + 2]).collect();
    let wpx = (b.width * scale).max(1.0) as f32;
    // Height rises from 0 at the edge to 1 at `width` in, along a parabola (a rounded rim whose
    // slope stays finite at the edge). The distance field is quantised to pixel centres, so the
    // height is smoothed before taking its slope; otherwise curved edges come out spiky.
    let mut hgt: Vec<f32> = dist
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let d = if fm.a[i] <= 0.0 { 0.0 } else { (d - 1.0 + fm.a[i].min(1.0)).max(0.0) };
            let t = (d / wpx).clamp(0.0, 1.0);
            1.0 - (1.0 - t) * (1.0 - t)
        })
        .collect();
    fx::blur_buf(&mut hgt, lw, lh, (wpx as f64 * 0.12).clamp(0.8, 6.0));
    let l = light_dir.unwrap_or_else(|| v2(1.0, 0.0).rot(b.angle));
    let (lx, ly, lz) = (l.x as f32, l.y as f32, 1.1f32);
    let ln = (lx * lx + ly * ly + lz * lz).sqrt();
    let flat = lz / ln;
    let k = b.depth.clamp(0.0, 4.0) as f32 * wpx * 0.6;
    for y in 0..lh {
        for x in 0..lw {
            let i = y * lw + x;
            if fm.a[i] <= 0.0 {
                continue;
            }
            let hx = |xx: usize| hgt[y * lw + xx.min(lw - 1)];
            let hy = |yy: usize| hgt[yy.min(lh - 1) * lw + x];
            let gx = (hx(x + 1) - hx(x.saturating_sub(1))) * 0.5 * k;
            let gy = (hy(y + 1) - hy(y.saturating_sub(1))) * 0.5 * k;
            let (nx, ny, nz) = (-gx, -gy, 1.0f32);
            let nl = (nx * nx + ny * ny + nz * nz).sqrt();
            let s = ((nx * lx + ny * ly + nz * lz) / (nl * ln) - flat) * 1.6;
            let o = &mut layer[i];
            let a = o[3];
            if s > 0.0 {
                // Lit side: toward white, at most 70 %.
                for c in o.iter_mut().take(3) {
                    *c += (a - *c) * s.min(0.7);
                }
            } else {
                // Shaded side: darker, never below 45 % of the colour.
                for c in o.iter_mut().take(3) {
                    *c *= (1.0 + s).max(0.45);
                }
            }
        }
    }
}

/// Renders a scene at `scale` pixels per canvas unit.
pub fn render(scene: &Scene, scale: f64) -> Canvas {
    let s = &scene.settings;
    let (w, h) = pixel_size(s, scale);
    let threads = if s.threads > 0 { s.threads } else { fx::threads() };
    let mut cv = Canvas { w, h, px: vec![[0.0; 4]; w * h], emit: vec![0.0; w * h] };
    // Background.
    match &s.background {
        Some(p) => {
            let solid = p.as_solid().map(premul);
            fx::par_rows(&mut cv.px, w, threads, |y0, rows| {
                for (k, out) in rows.iter_mut().enumerate() {
                    *out = match solid {
                        Some(c) => c,
                        None => premul(paint::eval(p, v2(((k % w) as f64 + 0.5) / scale, ((y0 + k / w) as f64 + 0.5) / scale), 1.0 / scale)),
                    };
                }
            });
        }
        None if !s.transparent => cv.px.iter_mut().for_each(|p| *p = [1.0; 4]),
        None => {}
    }
    // Bevels follow the brightest light when there are lights.
    let light_dir = |part: &Part| -> Option<V2> {
        let c = part.region.bbox().center();
        scene
            .lights
            .iter()
            .map(|l| match l.kind {
                LightKind::Sun { dir } => (-(v2(1.0, 0.0).rot(dir)), l.power),
                _ => ((l.pos - c).norm(), l.power / (1.0 + (l.pos.dist(c) / l.radius).powi(2))),
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(d, _)| d)
    };
    for (_, part) in &scene.parts {
        draw_part(&mut cv, part, s, scale, light_dir(part), threads);
    }
    if !scene.lights.is_empty() {
        light(&mut cv, scene, scale, threads);
    }
    finish(&mut cv, s, threads);
    cv
}

/// Lights the picture: ambient plus every light, with soft shadows from casting parts.
fn light(cv: &mut Canvas, scene: &Scene, scale: f64, threads: usize) {
    let (w, h) = (cv.w, cv.h);
    let full = cv.rect();
    let tol = (0.25 / scale).min(0.1);
    // Occluders: the parts that cast shadows.
    let mut occ: Option<Mask> = None;
    for (_, p) in &scene.parts {
        if !p.style.cast {
            continue;
        }
        let pm = part_masks(p, scale, full, tol, scene.settings.pixel.is_some());
        if let Some(m) = silhouette(&pm, p.style.fill.as_ref().filter(|f| f.is_cutout()), scale, threads) {
            let m = m.reframe(full);
            match &mut occ {
                None => occ = Some(m),
                Some(o) => o.max_with(&m),
            }
        }
    }
    // Blurred a little: the binary mask's staircase edges would ripple the penumbrae (a blur of a
    // distance field still never overstates a distance, so sphere tracing stays safe).
    let dist = occ.as_ref().map(|o| {
        let mut d = fx::distance_field(full, |i| o.a[i] >= 0.5);
        fx::blur_buf(&mut d, w, h, 1.2);
        d
    });
    let s = &scene.settings;
    let amb = [s.ambient.r as f32 * s.ambient_level as f32, s.ambient.g as f32 * s.ambient_level as f32, s.ambient.b as f32 * s.ambient_level as f32];
    let lights = &scene.lights;
    let emit = &cv.emit;
    let occ_ref = occ.as_ref();
    let dist_ref = dist.as_deref();
    fx::par_rows(&mut cv.px, w, threads, |y0, rows| {
        for (k, out) in rows.iter_mut().enumerate() {
            let (x, y) = (k % w, y0 + k / w);
            let i = y * w + x;
            let p = v2(x as f64 + 0.5, y as f64 + 0.5);
            let mut lsum = amb;
            let mut halo = [0.0f32; 3];
            let inside = occ_ref.is_some_and(|o| o.a[i] >= 0.5);
            for l in lights {
                let lp = l.pos * scale;
                let (fall, to_light, dist_l, ang_k) = match l.kind {
                    LightKind::Sun { dir } => {
                        let d = -(v2(1.0, 0.0).rot(dir));
                        // A sun's size is its angular width in degrees.
                        (1.0, d, (w + h) as f64 * 2.0, 1.0 / (l.size.max(0.1).to_radians() * 0.5).tan().max(1e-3))
                    }
                    _ => {
                        let d = lp - p;
                        let dl = d.len();
                        let r = l.radius * scale;
                        let mut f = 1.0 / (1.0 + (dl / r).powi(2));
                        if let LightKind::Spot { dir, angle } = l.kind {
                            let axis = v2(1.0, 0.0).rot(dir);
                            let cosang = if dl > 0.0 { (-d).dot(axis) / dl } else { 1.0 };
                            let edge = (angle / 2.0).to_radians().cos();
                            let soft = ((angle / 2.0 + 8.0).min(179.0)).to_radians().cos();
                            f *= ((cosang - soft) / (edge - soft)).clamp(0.0, 1.0);
                        }
                        (f, if dl > 0.0 { d * (1.0 / dl) } else { v2(0.0, 0.0) }, dl, dl / (l.size * scale).max(0.5))
                    }
                };
                if fall <= 1e-4 {
                    continue;
                }
                let vis = match (dist_ref, inside) {
                    (Some(df), false) if l.shadow > 0.0 => {
                        // Trace to the light's edge, not its centre: a caster close to a big light must not
                        // shade everything round it.
                        let reach = if matches!(l.kind, LightKind::Sun { .. }) { dist_l } else { dist_l - l.size * scale };
                        let (v, behind) = if reach > 1.0 { soft_shadow(df, w, h, p, to_light, reach, ang_k) } else { (1.0, 0.0) };
                        // Shadows fade with the distance behind their caster, and never go
                        // fully dark unless shadow=1.
                        let fade = if l.fade > 0.0 { 1.0 / (1.0 + (behind / (l.fade * scale)).powi(2)) } else { 1.0 };
                        1.0 - (1.0 - v) * (l.shadow * fade) as f32
                    }
                    _ => 1.0,
                };
                let e = (fall * l.power) as f32 * vis;
                lsum[0] += l.color.r as f32 * e;
                lsum[1] += l.color.g as f32 * e;
                lsum[2] += l.color.b as f32 * e;
                if l.halo > 0.0 && !matches!(l.kind, LightKind::Sun { .. }) {
                    let r = (l.size * scale).max(1.0) * 3.0;
                    let g = (l.halo * l.power) as f32 / (1.0 + (dist_l / r).powi(2) as f32).powf(1.5);
                    halo[0] += l.color.r as f32 * g;
                    halo[1] += l.color.g as f32 * g;
                    halo[2] += l.color.b as f32 * g;
                }
            }
            let e = emit[i];
            let a = out[3];
            for c in 0..3 {
                let lit = out[c] * (e + (1.0 - e) * lsum[c]);
                out[c] = (lit + halo[c] * a.max(0.0)).min(1.0).max(0.0);
            }
            if halo.iter().any(|&v| v > 0.0) {
                let hmax = halo[0].max(halo[1]).max(halo[2]).min(1.0);
                let na = a + (1.0 - a) * hmax;
                if na > a {
                    for c in 0..3 {
                        out[c] = (out[c] + halo[c] * (na - a)).min(na);
                    }
                    out[3] = na;
                }
            }
        }
    });
}

/// Sphere-traces from `p` toward a light through the occluders' distance field; returns how much
/// of the light gets through (0 to 1), with soft penumbrae for large lights.
/// Also returns how far toward the light the caster lies (the distance used to fade shadows).
/// The distance field is read bilinearly, the closest approach between two steps is estimated
/// (Quilez's improved soft shadows), and the first step is jittered per pixel, so penumbrae come
/// out smooth instead of banded.
fn soft_shadow(df: &[f32], w: usize, h: usize, p: V2, dir: V2, max_t: f64, k: f64) -> (f32, f64) {
    let sample = |q: V2| -> f64 {
        let (x, y) = (q.x - 0.5, q.y - 0.5);
        let (x0, y0) = (x.floor().max(0.0) as usize, y.floor().max(0.0) as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = ((x - x0 as f64).clamp(0.0, 1.0), (y - y0 as f64).clamp(0.0, 1.0));
        let g = |xx: usize, yy: usize| df[yy * w + xx] as f64;
        let top = g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx;
        let bot = g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx;
        top * (1.0 - fy) + bot * fy
    };
    let jitter = noise::hash01(p.x as i64, p.y as i64, 1013);
    let mut t = 0.75 + 0.75 * jitter;
    let mut res = 1.0f64;
    let mut at = 0.0f64;
    let (mut lo, mut hi) = (t, t);
    let mut prev_t = t;
    let mut prev = 1e9f64;
    let mut best_open = false;
    let mut best_est = f64::INFINITY;
    for _ in 0..320 {
        if t >= max_t {
            break;
        }
        let q = p + dir * t;
        if q.x < 0.0 || q.y < 0.0 || q.x >= w as f64 || q.y >= h as f64 {
            break;
        }
        let d = sample(q) - 0.5;
        if d < 0.0 {
            return (0.0, t);
        }
        if best_open {
            hi = t;
            best_open = false;
        }
        // Where the ray passed nearest the caster between the last step and this one.
        // The estimate only picks the bracket to refine; the value comes from real samples.
        let y = if prev < 1e8 { (d * d / (2.0 * prev)).min(d) } else { 0.0 };
        let near = (d * d - y * y).max(0.0).sqrt();
        let est = k * near / (t - y).max(1e-3);
        if est < best_est {
            best_est = est;
            lo = prev_t;
            hi = t;
            best_open = true;
        }
        let r = k * d / t;
        if r < res {
            res = r;
            at = t;
        }
        prev = d;
        prev_t = t;
        t += (d * 0.5).clamp(0.35, 16.0);
    }
    // Refine the closest approach by sampling densely round it, so the penumbra does not depend
    // on where the march's steps happened to land (that shows as rings round the light).
    if best_est < 1.0 && hi > lo {
        let n = 32;
        let span = hi - lo;
        let (lo, hi) = ((lo - span).max(0.25), hi + span);
        for j in 0..=n {
            let tt = lo + (hi - lo) * j as f64 / n as f64;
            if tt <= 0.0 || tt >= max_t {
                continue;
            }
            let q = p + dir * tt;
            if q.x < 0.0 || q.y < 0.0 || q.x >= w as f64 || q.y >= h as f64 {
                continue;
            }
            let d = sample(q) - 0.5;
            if d < 0.0 {
                return (0.0, tt);
            }
            let r = k * d / tt;
            if r < res {
                res = r;
                at = tt;
            }
        }
    }
    let r = res.clamp(0.0, 1.0);
    ((r * r * (3.0 - 2.0 * r)) as f32, at)
}
/// Vignette and film grain over the finished picture.
fn finish(cv: &mut Canvas, s: &Settings, threads: usize) {
    if s.vignette <= 0.0 && s.grain <= 0.0 {
        return;
    }
    let (w, h) = (cv.w, cv.h);
    let c = v2(w as f64 / 2.0, h as f64 / 2.0);
    let rmax = c.len();
    fx::par_rows(&mut cv.px, w, threads, |y0, rows| {
        for (k, out) in rows.iter_mut().enumerate() {
            let (x, y) = (k % w, y0 + k / w);
            let mut f = 1.0f32;
            if s.vignette > 0.0 {
                let r = v2(x as f64 + 0.5, y as f64 + 0.5).dist(c) / rmax;
                let t = ((r - 0.35) / 0.65).clamp(0.0, 1.0);
                f = 1.0 - (s.vignette * t * t * (3.0 - 2.0 * t)) as f32 * 0.8;
            }
            let n = if s.grain > 0.0 { (noise::hash01(x as i64, y as i64, s.seed + 11) as f32 - 0.5) * s.grain as f32 * 0.3 } else { 0.0 };
            let a = out[3];
            for ch in out.iter_mut().take(3) {
                *ch = (*ch * f + n * a).clamp(0.0, a);
            }
        }
    });
}

/// 8-bit RGBA, straight alpha, with a little ordered dither so gradients do not band.
pub fn to_rgba8(cv: &Canvas, transparent: bool) -> Vec<u8> {
    rgba8(cv, transparent, true)
}

/// 8-bit RGBA, straight alpha; `dither` adds the ordered dither (pixel art goes without, so a
/// flat colour stays one exact colour).
pub fn rgba8(cv: &Canvas, transparent: bool, dither: bool) -> Vec<u8> {
    let mut out = vec![0u8; cv.w * cv.h * 4];
    for (k, p) in cv.px.iter().enumerate() {
        let (x, y) = (k % cv.w, k / cv.w);
        let d = if dither { (BAYER[(y & 3) * 4 + (x & 3)] - 7.5) / 16.0 } else { 0.0 };
        let a = p[3].clamp(0.0, 1.0);
        let (r, g, b, al) = if transparent {
            if a <= 0.0 {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                (p[0] / a, p[1] / a, p[2] / a, a)
            }
        } else {
            // Opaque output: whatever is left uncovered is white.
            (p[0] + 1.0 - a, p[1] + 1.0 - a, p[2] + 1.0 - a, 1.0)
        };
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + d).round().clamp(0.0, 255.0) as u8;
        out[k * 4] = q(r);
        out[k * 4 + 1] = q(g);
        out[k * 4 + 2] = q(b);
        out[k * 4 + 3] = (al * 255.0).round() as u8;
    }
    out
}

const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];

/// The average colour of a flat colour (used by checks).
pub fn flat(c: Rgba) -> Px {
    premul(c)
}

pub fn white() -> Rgba {
    color::WHITE
}
