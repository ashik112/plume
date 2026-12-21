//! SVG export. Shapes become paths (text included, as outlines), gradients become SVG gradients,
//! shadows, glows and blur become SVG filters. Looks SVG cannot express (patterns, conic
//! gradients, images, bevels, inner shadows, grain) are rendered and embedded as a picture
//! clipped to the part, so the file still looks like the PNG.

use crate::color::Rgba;
use crate::geom::{Affine, Region};
use crate::scene::{Blend, Paint, PaintKind, Part, Scene};
use std::fmt::Write as _;

fn n(x: f64) -> String {
    let r = (x * 1000.0).round() / 1000.0;
    let s = format!("{}", if r == 0.0 { 0.0 } else { r });
    s
}

pub fn path_d(r: &Region) -> String {
    let mut d = String::new();
    for c in &r.contours {
        if c.len() < 3 {
            continue;
        }
        let _ = write!(d, "M{} {}", n(c[0].x), n(c[0].y));
        for p in &c[1..] {
            let _ = write!(d, "L{} {}", n(p.x), n(p.y));
        }
        d.push('Z');
    }
    d
}

fn color_attr(c: Rgba) -> (String, Option<f64>) {
    let hex = c.with_alpha(1.0).hex();
    (hex, if c.a < 1.0 { Some(c.a) } else { None })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let v = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(v >> 18) as usize & 63] as char);
        out.push(T[(v >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(v >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[v as usize & 63] as char } else { '=' });
    }
    out
}

/// Whether SVG can draw this paint natively.
fn vector_paint(p: &Paint) -> bool {
    matches!(p.kind, PaintKind::Solid(_) | PaintKind::Linear { .. } | PaintKind::Radial { .. })
}

fn matrix(m: &Affine) -> String {
    format!("matrix({} {} {} {} {} {})", n(m.a), n(m.b), n(m.c), n(m.d), n(m.e), n(m.f))
}

/// Writes a gradient definition and returns the fill attribute value.
fn paint_ref(defs: &mut String, id: &str, p: &Paint) -> (String, Option<f64>) {
    let stops_xml = |stops: &[(f64, Rgba)]| {
        // SVG blends stops in sRGB; an OKLab gradient gets in-between stops so it looks the same.
        let mut all: Vec<(f64, Rgba)> = Vec::with_capacity(stops.len() * 9);
        for (k, &(t, c)) in stops.iter().enumerate() {
            if k > 0 && p.space == crate::scene::Space::Oklab {
                let (t0, c0) = stops[k - 1];
                for j in 1..8 {
                    let u = j as f64 / 8.0;
                    all.push((t0 + (t - t0) * u, c0.mix_oklab(c, u)));
                }
            }
            all.push((t, c));
        }
        let mut s = String::new();
        for (t, c) in &all {
            let (hex, a) = color_attr(*c);
            let _ = write!(s, "<stop offset=\"{}\" stop-color=\"{}\"{}/>", n(*t), hex, a.map(|a| format!(" stop-opacity=\"{}\"", n(a))).unwrap_or_default());
        }
        s
    };
    // The gradient's own space maps to the canvas by the inverse of `inv`.
    let gt = p.inv.inverse().filter(|m| *m != Affine::ID).map(|m| format!(" gradientTransform=\"{}\"", matrix(&m))).unwrap_or_default();
    match &p.kind {
        PaintKind::Solid(c) => color_attr(*c),
        PaintKind::Linear { stops, p0, p1 } => {
            let _ = write!(
                defs,
                "<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{}>{}</linearGradient>",
                id,
                n(p0.x),
                n(p0.y),
                n(p1.x),
                n(p1.y),
                gt,
                stops_xml(stops)
            );
            (format!("url(#{})", id), None)
        }
        PaintKind::Radial { stops, c, r } => {
            let _ = write!(defs, "<radialGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\"{}>{}</radialGradient>", id, n(c.x), n(c.y), n(*r), gt, stops_xml(stops));
            (format!("url(#{})", id), None)
        }
        _ => ("#808080".into(), None),
    }
}

fn shadow_filter(defs: &mut String, id: &str, part: &Part) -> Option<String> {
    let st = &part.style;
    if st.shadows.is_empty() && st.glow.is_none() && st.blur <= 0.0 {
        return None;
    }
    let reach = st.reach() + 4.0;
    let b = part.region.bbox().grow(reach);
    let _ = write!(defs, "<filter id=\"{}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\">", id, n(b.min.x), n(b.min.y), n(b.w()), n(b.h()));
    let mut merge = Vec::new();
    for (k, s) in st.shadows.iter().chain(st.glow.iter()).enumerate() {
        let src = if s.spread > 0.0 {
            let _ = write!(defs, "<feMorphology in=\"SourceAlpha\" operator=\"dilate\" radius=\"{}\" result=\"m{}\"/>", n(s.spread), k);
            format!("m{}", k)
        } else if s.spread < 0.0 {
            let _ = write!(defs, "<feMorphology in=\"SourceAlpha\" operator=\"erode\" radius=\"{}\" result=\"m{}\"/>", n(-s.spread), k);
            format!("m{}", k)
        } else {
            "SourceAlpha".to_string()
        };
        let (hex, a) = color_attr(s.color);
        let _ = write!(
            defs,
            "<feGaussianBlur in=\"{}\" stdDeviation=\"{}\" result=\"b{}\"/><feOffset in=\"b{}\" dx=\"{}\" dy=\"{}\" result=\"o{}\"/><feFlood flood-color=\"{}\" flood-opacity=\"{}\"/><feComposite in2=\"o{}\" operator=\"in\" result=\"s{}\"/>",
            src,
            n(s.blur / 2.0),
            k,
            k,
            n(s.offset.x),
            n(s.offset.y),
            k,
            hex,
            n(a.unwrap_or(1.0)),
            k,
            k
        );
        merge.push(format!("s{}", k));
    }
    let src = if st.blur > 0.0 {
        let _ = write!(defs, "<feGaussianBlur in=\"SourceGraphic\" stdDeviation=\"{}\" result=\"g\"/>", n(st.blur / 2.0));
        "g"
    } else {
        "SourceGraphic"
    };
    defs.push_str("<feMerge>");
    for m in merge {
        let _ = write!(defs, "<feMergeNode in=\"{}\"/>", m);
    }
    let _ = write!(defs, "<feMergeNode in=\"{}\"/></feMerge></filter>", src);
    Some(format!("url(#{})", id))
}

/// Renders one part's own look (no shadows, glow or blur: those stay SVG filters) as a PNG
/// cropped to its box, for looks SVG cannot express.
fn raster_part(scene: &Scene, part: &Part, scale: f64) -> Option<(String, crate::geom::Rect)> {
    let mut p = part.clone();
    p.style.shadows.clear();
    p.style.glow = None;
    p.style.blur = 0.0;
    p.style.opacity = 1.0;
    p.style.blend = Blend::Normal;
    let mut sc = Scene { parts: vec![("p".into(), p.clone())], ..Default::default() };
    sc.settings = scene.settings.clone();
    sc.settings.background = None;
    sc.settings.transparent = true;
    sc.settings.vignette = 0.0;
    sc.settings.grain = 0.0;
    let reach = p.style.reach();
    let b = p.region.bbox().grow(reach + 1.0).intersect(&crate::geom::Rect { min: crate::geom::v2(0.0, 0.0), max: crate::geom::v2(scene.settings.width, scene.settings.height) });
    if b.is_empty() {
        return None;
    }
    let cv = crate::render::render(&sc, scale);
    let rgba = crate::render::to_rgba8(&cv, true);
    let (x0, y0) = ((b.min.x * scale).floor().max(0.0) as usize, (b.min.y * scale).floor().max(0.0) as usize);
    let (x1, y1) = (((b.max.x * scale).ceil() as usize).min(cv.w), ((b.max.y * scale).ceil() as usize).min(cv.h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut crop = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        let src = ((y0 + y) * cv.w + x0) * 4;
        crop[y * cw * 4..(y + 1) * cw * 4].copy_from_slice(&rgba[src..src + cw * 4]);
    }
    let png = crate::codec::png::encode_png(cw as u32, ch as u32, &crop, true);
    let rect = crate::geom::Rect { min: crate::geom::v2(x0 as f64 / scale, y0 as f64 / scale), max: crate::geom::v2(x1 as f64 / scale, y1 as f64 / scale) };
    Some((base64(&png), rect))
}

/// The scene as an SVG document. `notes` collects what could not be exported exactly.
pub fn svg(scene: &Scene, notes: &mut Vec<String>) -> String {
    let s = &scene.settings;
    let mut defs = String::new();
    let mut body = String::new();
    if let Some(bg) = &s.background {
        if vector_paint(bg) {
            let (f, a) = paint_ref(&mut defs, "bg", bg);
            let _ = write!(body, "<rect width=\"{}\" height=\"{}\" fill=\"{}\"{}/>", n(s.width), n(s.height), f, a.map(|a| format!(" fill-opacity=\"{}\"", n(a))).unwrap_or_default());
        } else {
            let p = Part { region: Region::new(vec![vec![crate::geom::v2(0.0, 0.0), crate::geom::v2(s.width, 0.0), crate::geom::v2(s.width, s.height), crate::geom::v2(0.0, s.height)]]), style: crate::scene::Style { fill: Some(bg.clone()), ..Default::default() }, text: None, src: None };
            if let Some((b64, r)) = raster_part(scene, &p, 1.0) {
                let _ = write!(body, "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" href=\"data:image/png;base64,{}\"/>", n(r.min.x), n(r.min.y), n(r.w()), n(r.h()), b64);
            }
        }
    } else if !s.transparent {
        let _ = write!(body, "<rect width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>", n(s.width), n(s.height));
    }
    let raster_scale = s.scale.max(2.0);
    for (i, (name, part)) in scene.parts.iter().enumerate() {
        let st = &part.style;
        let id = format!("p{}", i);
        let mut attrs = format!(" id=\"{}\"", esc(name));
        if st.opacity < 1.0 {
            let _ = write!(attrs, " opacity=\"{}\"", n(st.opacity));
        }
        if st.blend != Blend::Normal {
            let _ = write!(attrs, " style=\"mix-blend-mode:{}\"", st.blend.css());
        }
        if let Some(f) = shadow_filter(&mut defs, &format!("{}f", id), part) {
            let _ = write!(attrs, " filter=\"{}\"", f);
        }
        let _ = write!(body, "<g{}>", attrs);
        let needs_raster = st.fill.as_ref().is_some_and(|f| !vector_paint(f)) || st.stroke.as_ref().is_some_and(|s| !vector_paint(&s.paint)) || st.bevel.is_some() || st.inner.is_some() || st.grain > 0.0;
        if needs_raster {
            if let Some((b64, r)) = raster_part(scene, part, raster_scale) {
                let _ = write!(body, "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{}\"/>", n(r.min.x), n(r.min.y), n(r.w()), n(r.h()), b64);
            }
        } else {
            if let Some(f) = &st.fill {
                let (fill, a) = paint_ref(&mut defs, &format!("{}g", id), f);
                let _ = write!(body, "<path d=\"{}\" fill=\"{}\"{}/>", path_d(&part.region), fill, a.map(|a| format!(" fill-opacity=\"{}\"", n(a))).unwrap_or_default());
            }
            if let (Some(sp), Some(sr)) = (&st.stroke, crate::render::stroke_region(part, 0.05)) {
                let (fill, a) = paint_ref(&mut defs, &format!("{}s", id), &sp.paint);
                let _ = write!(body, "<path d=\"{}\" fill=\"{}\"{}/>", path_d(&sr), fill, a.map(|a| format!(" fill-opacity=\"{}\"", n(a))).unwrap_or_default());
            }
        }
        body.push_str("</g>");
    }
    if !scene.lights.is_empty() {
        notes.push("the SVG leaves out lighting (lights and their shadows); the PNG has it".into());
    }
    if s.vignette > 0.0 || s.grain > 0.0 {
        notes.push("the SVG leaves out render(vignette=, grain=)".into());
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}{}{}</svg>\n",
        n(s.width),
        n(s.height),
        n(s.width),
        n(s.height),
        if defs.is_empty() { String::new() } else { format!("<defs>{}</defs>", defs) },
        body,
        ""
    )
}
