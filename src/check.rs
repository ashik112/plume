//! The checks an agent reads instead of looking at the picture: each part's size and place, how
//! much of it is actually visible, and warnings for likely mistakes (a part hidden behind others,
//! a part off the canvas, a hairline seam between parts that should touch, text that is hard to
//! read against what is behind it).

use crate::geom::{measure, shapes, v2, Rect, Region};
use crate::render::{self, raster, raster::IRect};
use crate::scene::{Blend, Part, Scene};

#[derive(Clone, Debug)]
pub struct PartReport {
    pub name: String,
    pub area: f64,
    pub bbox: Rect,
    pub pieces: usize,
    pub holes: usize,
    pub verts: usize,
    pub perimeter: f64,
    /// Fraction of the part that shows in the picture (0 to 1).
    pub visible: f64,
    /// Fraction of the part's area outside the canvas.
    pub outside: f64,
    pub fill: Option<String>,
    pub text: Option<String>,
    pub contrast: Option<f64>,
}

/// The resolution the checks rasterize at (longest side, pixels).
const CHECK_SIDE: f64 = 480.0;

fn silhouette(part: &Part, tol: f64) -> Region {
    match render::stroke_region(part, tol) {
        Some(s) if part.style.fill.is_some() => part.region.union(&s),
        Some(s) => s,
        None => part.region.clone(),
    }
}

/// The widest gap between two parts that counts as a hairline seam (canvas units).
const SEAM_LIM: f64 = 0.75;
/// How far the seam test looks for edges of two parts that come close: the seam width plus a
/// margin well above the booleans' snapping (see `seam_shows`).
const SEAM_REACH: f64 = SEAM_LIM + 0.05;

/// The contours of `r` whose boxes meet `w`. Inside `w` this is the same region: a contour that
/// encloses or crosses a point of `w` has a box that meets `w`. It stays clean, since a hole's
/// box lies inside its solid's, so a kept hole keeps its solid.
fn near_contours(r: &Region, w: &Rect) -> Region {
    let meets = |c: &Vec<crate::geom::V2>| {
        let mut b = Rect::EMPTY;
        for &p in c {
            b.add(p);
        }
        !b.intersect(w).is_empty()
    };
    Region::new(r.contours.iter().filter(|c| meets(c)).cloned().collect())
}

/// Whether the sliver between nearly touching parts `i` and `j` (i drawn first) still shows: an
/// opaque part drawn after `i` fills it, so only what lies under both can show through.
///
/// The sliver is the points outside both parts but within `lim` of each. `offset` grows a
/// region only by bands along its edges and corner wedges inside the circle of radius `lim`, so
/// every such point lies within `lim` of an edge of each part, two edges at most `2 lim` apart:
/// `zone` (from `boundary_gap_zone`) holds all of it. So only the contours near the zone take
/// part, and only those of a covering part near what is left; far contours cannot change the
/// answer, and a huge part (a star field, a crowd of streaks) no longer costs its whole outline.
fn seam_shows(hides: &[f64], sils: &[Region], i: usize, j: usize, lim: f64, tol: f64, zone: &Rect) -> bool {
    use crate::geom::stroke::{offset, Join};
    let near = zone.grow(2.0 * SEAM_REACH);
    let (a, b) = (near_contours(&sils[i], &near), near_contours(&sils[j], &near));
    let mut rest = offset(&a, lim, Join::Round, tol).intersection(&offset(&b, lim, Join::Round, tol)).difference(&a.union(&b));
    for k in (i + 1..sils.len()).filter(|&k| k != j) {
        if rest.is_empty() {
            break;
        }
        let rb = rest.bbox();
        if hides[k] > 0.99 && !rb.intersect(&sils[k].bbox()).is_empty() {
            rest = rest.difference(&near_contours(&sils[k], &rb));
        }
    }
    rest.area() > 0.02
}

/// Calls `f(index, coverage)` for every pixel of a mask, in rows, with the pixel's index in a
/// buffer `fw` pixels wide that starts at (0, 0).
fn each_px(m: &raster::Mask, fw: usize, mut f: impl FnMut(usize, f32)) {
    let (w, r) = (m.r.w(), m.r);
    for y in r.y0..r.y1 {
        let row = &m.a[(y - r.y0) as usize * w..][..w];
        let base = y as usize * fw + r.x0 as usize;
        for (x, &a) in row.iter().enumerate() {
            f(base + x, a);
        }
    }
}

/// The sum of the products of two masks' coverage where they overlap.
fn overlap(a: &raster::Mask, b: &raster::Mask) -> f64 {
    let i = a.r.intersect(&b.r);
    if i.is_empty() {
        return 0.0;
    }
    let mut s = 0.0f64;
    for y in i.y0..i.y1 {
        let ra = &a.a[(y - a.r.y0) as usize * a.r.w() + (i.x0 - a.r.x0) as usize..][..i.w()];
        let rb = &b.a[(y - b.r.y0) as usize * b.r.w() + (i.x0 - b.r.x0) as usize..][..i.w()];
        s += ra.iter().zip(rb).map(|(&x, &y)| (x * y) as f64).sum::<f64>();
    }
    s
}

/// Whether two parts surely overlap: in some pixel their coverage adds up to more than the whole
/// pixel, so their areas must share part of it. The masks hold exact area coverage, so this is
/// sound, and far cheaper than the geometry it saves.
fn surely_overlap(a: &raster::Mask, b: &raster::Mask) -> bool {
    let i = a.r.intersect(&b.r);
    if i.is_empty() {
        return false;
    }
    (i.y0..i.y1).any(|y| {
        let ra = &a.a[(y - a.r.y0) as usize * a.r.w() + (i.x0 - a.r.x0) as usize..][..i.w()];
        let rb = &b.a[(y - b.r.y0) as usize * b.r.w() + (i.x0 - b.r.x0) as usize..][..i.w()];
        ra.iter().zip(rb).any(|(&x, &y)| x + y > 1.01)
    })
}

/// How strongly a part hides what is under it (0 to 1).
fn hiding(part: &Part) -> f64 {
    let st = &part.style;
    if st.blend != Blend::Normal {
        return 0.0;
    }
    let a = match (&st.fill, &st.stroke) {
        (Some(f), _) => f.average().a,
        (None, Some(s)) => s.paint.average().a,
        _ => 0.0,
    };
    let blur = if st.blur > 0.0 { 0.5 } else { 1.0 };
    // Pencil marks cover only part of their area: hatching leaves paper between its strokes.
    let marks = match &part.sketch {
        Some(s) if s.clip => 0.3,
        Some(_) => 0.8,
        None => 1.0,
    };
    (a * st.opacity * blur * marks).clamp(0.0, 1.0)
}

/// Pixel art: warns about parts that vanish or break up on the art-pixel grid (`cell` canvas
/// units per art pixel), where a pixel is drawn only if a part covers half of it.
pub fn pixel_check(scene: &mut Scene, cell: f64) {
    let s = scene.settings.clone();
    let k = 1.0 / cell;
    let grid = IRect { x0: 0, y0: 0, x1: (s.width * k).round().max(1.0) as i32, y1: (s.height * k).round().max(1.0) as i32 };
    let tol = (0.25 * cell).min(0.1);
    let mut warnings = Vec::new();
    for (name, p) in &scene.parts {
        let sil = silhouette(p, tol);
        let area = sil.area() * k * k;
        if !(area > 0.0) || hiding(p) <= 0.0 {
            continue;
        }
        let m = raster::rasterize(&sil, k, grid);
        let soft = m.sum();
        if soft < 0.05 {
            continue; // off the grid: the other checks say so
        }
        let hard = m.a.iter().filter(|&&a| a >= 0.5).count() as f64;
        if hard == 0.0 {
            warnings.push(format!("part '{}' vanishes in the pixel art: it is smaller or thinner than one art pixel ({} canvas units); make it bigger or thicker", name, fmt(cell)));
        } else if hard < 0.35 * soft && soft > 2.0 {
            warnings.push(format!("part '{}' breaks up in the pixel art: only {} of about {} art pixels are drawn, as it is thinner than one art pixel ({} canvas units); make lines at least that wide", name, hard, soft.round(), fmt(cell)));
        }
    }
    for w in warnings {
        if !scene.warnings.contains(&w) {
            scene.warnings.push(w);
        }
    }
}

/// The report of every part and the warnings, all but the ones about parts that do not show:
/// those are returned for the caller to warn about (`hidden_warnings`), once it has looked at
/// other frames of an animation too.
pub fn check(scene: &mut Scene) -> (Vec<PartReport>, Vec<Hidden>) {
    let s = scene.settings.clone();
    let canvas = Region::new(vec![vec![v2(0.0, 0.0), v2(s.width, 0.0), v2(s.width, s.height), v2(0.0, s.height)]]);
    let cr = Rect { min: v2(0.0, 0.0), max: v2(s.width, s.height) };
    let k = (CHECK_SIDE / s.width.max(s.height)).min(4.0);
    let tol = 0.5 / k;
    let full = IRect { x0: 0, y0: 0, x1: (s.width * k).ceil() as i32, y1: (s.height * k).ceil() as i32 };
    let n = scene.parts.len();
    let mut warnings: Vec<String> = Vec::new();

    let sils: Vec<Region> = scene.parts.iter().map(|(_, p)| silhouette(p, tol)).collect();
    // Each mask covers only its part's box: a picture of a thousand small strokes would otherwise
    // hold a thousand canvas-sized masks.
    let masks: Vec<raster::Mask> = sils.iter().map(|r| raster::rasterize(r, k, full)).collect();
    let fw = full.w();
    let mut reports = Vec::with_capacity(n);
    for (i, (name, p)) in scene.parts.iter().enumerate() {
        let area = p.region.area();
        let bbox = p.region.bbox();
        let (pieces, holes) = measure::pieces_and_holes(&p.region);
        let sil_area = sils[i].area();
        let outside = if sil_area > 0.0 {
            if cr.intersect(&sils[i].bbox()).area() >= sils[i].bbox().area() - 1e-9 {
                0.0
            } else {
                (1.0 - sils[i].intersection(&canvas).area() / sil_area).clamp(0.0, 1.0)
            }
        } else {
            0.0
        };
        if p.region.is_empty() && p.style.stroke.is_none() {
            warnings.push(format!("part '{}' is empty: nothing to draw", name));
        } else if outside > 0.999 {
            warnings.push(format!(
                "part '{}' is off the canvas: its box {}..{} misses the canvas 0..({}, {})",
                name,
                fmt_pt(bbox.min),
                fmt_pt(bbox.max),
                fmt(s.width),
                fmt(s.height)
            ));
        } else if outside > 0.5 && !p.text.is_some() {
            let c = bbox.center();
            let hint = if c.x.abs() < bbox.w() * 0.25 && c.y.abs() < bbox.h() * 0.25 {
                "; it sits round (0, 0): shapes are centred on at=, so give it at=(x, y)"
            } else {
                ""
            };
            warnings.push(format!("part '{}' is mostly off the canvas ({}% outside, box {}..{}){}", name, (outside * 100.0).round(), fmt_pt(bbox.min), fmt_pt(bbox.max), hint));
        } else if p.text.is_some() && outside > 0.001 {
            warnings.push(format!("text '{}' runs off the canvas ({}% outside); move it in or make it smaller", name, (outside * 100.0).round()));
        }
        reports.push(PartReport {
            name: name.to_string(),
            area,
            bbox,
            pieces,
            holes,
            verts: p.region.vertex_count(),
            perimeter: p.region.perimeter(),
            visible: 1.0,
            outside,
            fill: p.style.fill.as_ref().map(|f| f.average().hex()),
            text: p.text.as_ref().map(|t| t.text.clone()),
            contrast: None,
        });
    }

    // Visibility. The parts that do not show are warned about by the caller, which can look at
    // more frames of an animation first (see `hidden_warnings`).
    let px = full.w() * full.h();
    let outside: Vec<f64> = reports.iter().map(|r| r.outside).collect();
    let (vis, hidden) = visibility(scene, &masks, full, &outside);
    for (r, v) in reports.iter_mut().zip(vis) {
        r.visible = v;
    }

    // Text contrast: composite flat colours bottom-up and compare each text with what is
    // behind it.
    let has_text = scene.parts.iter().any(|(_, p)| p.text.is_some());
    if has_text {
        let bg = s.background.as_ref().map(|b| b.average()).unwrap_or(crate::color::WHITE);
        let mut buf: Vec<[f32; 3]> = vec![[bg.r as f32, bg.g as f32, bg.b as f32]; px];
        for i in 0..n {
            let p = &scene.parts[i].1;
            let m = &masks[i];
            if let (Some(t), Some(fill)) = (&p.text, &p.style.fill) {
                let mut acc = [0.0f64; 3];
                let mut wsum = 0.0f64;
                each_px(m, fw, |j, a| {
                    if a > 0.5 {
                        for c in 0..3 {
                            acc[c] += buf[j][c] as f64;
                        }
                        wsum += 1.0;
                    }
                });
                if wsum > 0.0 {
                    let behind = crate::color::rgba(acc[0] / wsum, acc[1] / wsum, acc[2] / wsum, 1.0);
                    let fg = fill.average();
                    let fgc = behind.lerp(fg.with_alpha(1.0), fg.a * p.style.opacity);
                    let ratio = fgc.contrast(behind);
                    reports[i].contrast = Some(ratio);
                    let need = if t.size >= 24.0 { 3.0 } else { 4.5 };
                    if ratio < need {
                        warnings.push(format!(
                            "text '{}' is hard to read: contrast {}:1 against what is behind it ({}), under the {}:1 it needs; darken or lighten one",
                            scene.parts[i].0,
                            fmt1(ratio),
                            behind.hex(),
                            fmt1(need)
                        ));
                    }
                }
            }
            let c = p.style.fill.as_ref().map(|f| f.average()).or_else(|| p.style.stroke.as_ref().map(|s| s.paint.average()));
            if let Some(c) = c {
                let h = hiding(p) as f32 * c.a.min(1.0) as f32;
                let col = [c.r as f32, c.g as f32, c.b as f32];
                each_px(m, fw, |j, a| {
                    let t = a * h;
                    if t > 0.0 {
                        for ch in 0..3 {
                            buf[j][ch] += (col[ch] - buf[j][ch]) * t;
                        }
                    }
                });
            }
        }
    }

    // Hairline seams: parts that nearly touch but leave a sliver of background between them.
    // Outlines count (a stroke that closes the gap closes the seam), and so do parts drawn later
    // that cover the sliver. Pixel art has no hairlines: a pixel is one part or another.
    let lim = SEAM_LIM;
    // The pairs to look at, in order (at most 4000), then the costly test on all threads.
    let mut cand: Vec<(usize, usize)> = Vec::new();
    let seams = if scene.settings.pixel.is_some() { 0 } else { n };
    let boxes: Vec<Rect> = sils.iter().map(|r| r.bbox()).collect();
    'outer: for i in 0..seams {
        for j in i + 1..n {
            if sils[i].is_empty() || sils[j].is_empty() || boxes[i].gap(&boxes[j]) > lim {
                continue;
            }
            // Pencil strokes are meant to be loose: nearly touching is no mistake there.
            if scene.parts[i].1.sketch.is_some() || scene.parts[j].1.sketch.is_some() {
                continue;
            }
            if cand.len() == 4000 {
                break 'outer;
            }
            cand.push((i, j));
        }
    }
    let hides: Vec<f64> = scene.parts.iter().map(|(_, p)| hiding(p)).collect();
    let gaps = crate::geom::overlay::par_map(&cand, |&(i, j)| {
        let (a, b) = (&sils[i], &sils[j]);
        let (g, zone) = measure::boundary_gap_zone(a, b, lim, SEAM_REACH)?;
        // Parts that overlap leave no sliver between them (the intersection test below would say
        // so too, at far greater cost). Exact coverage of shapes that do not overlap never adds up
        // to more than a whole pixel.
        if surely_overlap(&masks[i], &masks[j]) {
            return None;
        }
        (g > 1e-6 && a.intersection(b).is_empty() && seam_shows(&hides, &sils, i, j, lim, tol, &zone)).then_some(g)
    });
    for (&(i, j), g) in cand.iter().zip(gaps) {
        if let Some(g) = g {
            warnings.push(format!(
                "parts '{}' and '{}' almost touch (gap {}): a hairline of background shows between them; overlap them or move one away",
                scene.parts[i].0,
                scene.parts[j].0,
                fmt(g)
            ));
        }
    }
    if !s.canvas_set && !scene.parts.is_empty() {
        let all = scene.parts.iter().fold(Rect::EMPTY, |r, (_, p)| r.union(&p.region.bbox()));
        if !all.is_empty() && (all.max.x > s.width || all.max.y > s.height) {
            warnings.push(format!("no canvas(): using 800 x 600, but the parts reach ({}, {}); call canvas(w, h)", fmt(all.max.x), fmt(all.max.y)));
        }
    }
    for w in warnings {
        if !scene.warnings.contains(&w) {
            scene.warnings.push(w);
        }
    }
    let _ = shapes::ngon; // keep the shapes module linked for tests
    (reports, hidden)
}

/// A part that does not show, or barely: under 3% of it is visible.
#[derive(Clone, Debug)]
pub struct Hidden {
    pub name: String,
    /// The fraction that shows (the most in any frame looked at).
    pub visible: f64,
    /// Its size, for putting the biggest first (check pixels).
    pub size: f64,
    /// Up to three parts drawn after it that cover it, the most first.
    pub covers: Vec<String>,
}

/// How much of each part shows (0 to 1), walking from the top part down and tracking how much
/// is already covered, and the parts that do not show. `outside` tells a part with nothing on
/// the canvas that is off it (shows 0) from an empty one (counts as showing).
fn visibility(scene: &Scene, masks: &[raster::Mask], full: IRect, outside: &[f64]) -> (Vec<f64>, Vec<Hidden>) {
    let n = masks.len();
    let fw = full.w();
    let mut cover = vec![0.0f32; full.w() * full.h()];
    let mut vis = vec![1.0f64; n];
    for i in (0..n).rev() {
        let m = &masks[i];
        let total: f64 = m.sum();
        if total <= 0.0 {
            vis[i] = if outside[i] > 0.999 { 0.0 } else { 1.0 };
            continue;
        }
        let mut seen = 0.0f64;
        each_px(m, fw, |j, a| {
            if a > 0.0 {
                seen += (a * (1.0 - cover[j])) as f64;
            }
        });
        vis[i] = (seen / total).clamp(0.0, 1.0);
        let h = hiding(&scene.parts[i].1) as f32;
        each_px(m, fw, |j, a| cover[j] += (1.0 - cover[j]) * a * h);
    }
    let mut hidden = Vec::new();
    for i in 0..n {
        let size = masks[i].sum();
        if vis[i] < 0.03 && outside[i] < 0.999 && size > 0.0 {
            // Which later parts cover it.
            let mut over: Vec<(f64, &str)> = Vec::new();
            for j in i + 1..n {
                let ov = overlap(&masks[i], &masks[j]);
                if ov > 0.1 * size && hiding(&scene.parts[j].1) > 0.5 {
                    over.push((ov, &scene.parts[j].0));
                }
            }
            over.sort_by(|a, b| b.0.total_cmp(&a.0));
            hidden.push(Hidden { name: scene.parts[i].0.to_string(), visible: vis[i], size, covers: over.iter().take(3).map(|(_, c)| c.to_string()).collect() });
        }
    }
    (vis, hidden)
}

/// The parts that do not show in a scene: for the other frames of an animation.
pub fn hidden(scene: &Scene) -> Vec<Hidden> {
    let s = &scene.settings;
    let k = (CHECK_SIDE / s.width.max(s.height)).min(4.0);
    let full = IRect { x0: 0, y0: 0, x1: (s.width * k).ceil() as i32, y1: (s.height * k).ceil() as i32 };
    let sils: Vec<Region> = scene.parts.iter().map(|(_, p)| silhouette(p, 0.5 / k)).collect();
    let masks: Vec<raster::Mask> = crate::geom::overlay::par_map(&sils, |r| raster::rasterize(r, k, full));
    visibility(scene, &masks, full, &vec![0.0; masks.len()]).1
}

/// At most this many lines of warnings about parts that do not show.
const HIDDEN_LINES: usize = 6;

fn list(frames: &[usize]) -> String {
    frames.iter().map(|f| f.to_string()).collect::<Vec<_>>().join(", ")
}

fn quoted(names: &[&str], most: usize) -> String {
    let mut q: Vec<String> = names.iter().take(most).map(|n| format!("'{}'", n)).collect();
    if names.len() > most {
        q.push(format!("and {} more", names.len() - most));
    }
    q.join(", ")
}

/// The warnings for parts that do not show: one line for each group of parts the same part
/// covers, the group with the biggest part first, so a whole hidden object is read before a
/// hidden sliver; past `HIDDEN_LINES` the smallest groups share a last line. `frames` are the
/// frames looked at, for an animation.
///
/// A part nobody sees is a mistake or dead weight, never a style choice: the lines say so, and
/// what to do either way, so they are not waved off as "intentional layering".
pub fn hidden_warnings(hidden: &[Hidden], animated: bool, frames: &[usize]) -> Vec<String> {
    let mut groups: Vec<(&str, Vec<&Hidden>)> = Vec::new();
    for h in hidden {
        let key = h.covers.first().map(|c| c.as_str()).unwrap_or("");
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(h),
            None => groups.push((key, vec![h])),
        }
    }
    let biggest = |g: &[&Hidden]| g.iter().map(|h| h.size).fold(0.0, f64::max);
    groups.sort_by(|a, b| biggest(&b.1).total_cmp(&biggest(&a.1)));
    for (_, g) in &mut groups {
        g.sort_by(|a, b| b.size.total_cmp(&a.size));
    }
    let (when, to) = match (animated, frames.len()) {
        (false, _) => (String::new(), "the picture"),
        (true, 0 | 1) => (" in frame 0".to_string(), "that frame"),
        (true, _) => (format!(" in any of the frames checked ({})", list(frames)), "the animation"),
    };
    let fix_one = "If it should show, move it later in the script or give it z=1; if not, delete it";
    let fix_many = "If they should show, move them later in the script or give them z=1; if not, delete them";
    let keep = if groups.len() > HIDDEN_LINES { HIDDEN_LINES - 1 } else { groups.len() };
    let mut out = Vec::new();
    for (_, g) in &groups[..keep] {
        // What covers the group: not its own members, which may lie over one another.
        let mut covers: Vec<&str> = Vec::new();
        for c in g.iter().flat_map(|h| h.covers.iter()) {
            if !covers.contains(&c.as_str()) && !g.iter().any(|h| h.name == *c) {
                covers.push(c);
            }
        }
        let covers = &covers[..covers.len().min(3)];
        if let [h] = g[..] {
            let by = if covers.is_empty() { "parts drawn after it cover".to_string() } else { format!("{} drawn after it cover{}", quoted(covers, 3), if covers.len() == 1 { "s" } else { "" }) };
            let pct = (h.visible * 100.0).round();
            let what = if pct < 1.0 {
                format!("does not show at all{when}: {by} all of it")
            } else if animated && frames.len() > 1 {
                format!("barely shows in the frames checked ({}), at most {pct}% visible: {by} almost all of it", list(frames))
            } else {
                format!("barely shows{when} ({pct}% visible): {by} almost all of it")
            };
            out.push(format!("part '{}' {what}, so it adds nothing to {to}. {fix_one}", h.name));
        } else {
            let by = if covers.is_empty() { "parts drawn after them cover them".to_string() } else { format!("{} drawn after them cover{} them", quoted(covers, 3), if covers.len() == 1 { "s" } else { "" }) };
            let what = if g.iter().all(|h| h.visible < 0.005) { "do not show at all" } else { "do not show or barely show" };
            let names: Vec<&str> = g.iter().map(|h| h.name.as_str()).collect();
            out.push(format!("{} parts {what}{when}: {}; {by}, so they add nothing to {to}. {fix_many}", g.len(), quoted(&names, 8)));
        }
    }
    let rest: Vec<&str> = groups[keep..].iter().flat_map(|(_, g)| g.iter().map(|h| h.name.as_str())).collect();
    if !rest.is_empty() {
        out.push(format!("{} more parts, all smaller, do not show{when}: {}. {fix_many}", rest.len(), quoted(&rest, 8)));
    }
    out
}

pub fn fmt(x: f64) -> String {
    crate::lang::value::fmt_num((x * 100.0).round() / 100.0)
}

fn fmt1(x: f64) -> String {
    // Rounded down, so a ratio just under the limit never prints as the limit itself.
    format!("{:.1}", (x * 10.0).floor() / 10.0)
}

pub fn fmt_pt(p: crate::geom::V2) -> String {
    format!("({}, {})", fmt(p.x), fmt(p.y))
}

/// A text picture of the scene: one character per cell, naming the top part there.
pub fn ascii(scene: &Scene, cols: usize) -> String {
    let s = &scene.settings;
    let cols = cols.clamp(8, 400);
    // Character cells are about twice as tall as wide.
    let rows = ((cols as f64 * s.height / s.width / 2.0).round() as usize).clamp(2, 200);
    let sym: Vec<char> = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789@$%&*+=?".chars().collect();
    let k = cols as f64 / s.width;
    let ky = rows as f64 / s.height;
    let mut grid = vec![vec!['.'; cols]; rows];
    let mut legend = Vec::new();
    for (i, (name, p)) in scene.parts.iter().enumerate() {
        let c = sym[i % sym.len()];
        legend.push(format!("{}={}", c, name));
        let sil = silhouette(p, 0.5);
        if sil.is_empty() {
            continue;
        }
        // Scale y separately: rasterize a squashed copy.
        let squashed = sil.transform(&crate::geom::Affine::scale(1.0, ky / k));
        let m = raster::rasterize(&squashed, k, IRect { x0: 0, y0: 0, x1: cols as i32, y1: rows as i32 });
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                if m.get(x as i32, y as i32) >= 0.5 && hiding(p) > 0.0 {
                    *cell = c;
                }
            }
        }
    }
    let mut out = String::new();
    for row in grid {
        out.extend(row);
        out.push('\n');
    }
    out.push_str(&legend.join(" "));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(name: &str, size: f64, cover: &str) -> Hidden {
        Hidden { name: name.into(), visible: 0.0, size, covers: vec![cover.into()] }
    }

    #[test]
    fn hidden_parts_biggest_first_and_capped() {
        // Eight parts, each under a different cover: six lines, the biggest first, the three
        // smallest folded into the last.
        let parts: Vec<Hidden> = (0..8).map(|i| h(&format!("p{}", i), (i + 1) as f64, &format!("c{}", i))).collect();
        let w = hidden_warnings(&parts, false, &[0]);
        assert_eq!(w.len(), HIDDEN_LINES);
        assert!(w[0].starts_with("part 'p7' does not show at all: 'c7' drawn after it covers"), "{}", w[0]);
        assert!(w[4].starts_with("part 'p3' "), "{}", w[4]);
        assert!(w[5].starts_with("3 more parts, all smaller, do not show: 'p2', 'p1', 'p0'."), "{}", w[5]);
    }

    #[test]
    fn hidden_parts_under_one_cover_share_a_line() {
        let parts: Vec<Hidden> = (0..10).map(|i| h(&format!("leg_{}", i), 1.0, "rug")).collect();
        let w = hidden_warnings(&parts, false, &[0]);
        assert_eq!(w.len(), 1);
        assert!(w[0].starts_with("10 parts do not show at all: 'leg_0', "), "{}", w[0]);
        assert!(w[0].contains("'leg_7', and 2 more; 'rug' drawn after them covers them"), "{}", w[0]);
    }
}