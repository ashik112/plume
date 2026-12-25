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

/// How far a part shows past its shape: a blur or a glow spreads it (both blur with a sigma of
/// half their radius; at one sigma out the paint still shows at about a sixth).
fn reach(part: &Part) -> f64 {
    let st = &part.style;
    let glow = st.glow.as_ref().map(|g| g.spread.max(0.0) + g.blur / 2.0).unwrap_or(0.0);
    (st.blur / 2.0).max(glow)
}

/// What each part shows over, for the parts that show past their shape (see `reach`): its mask
/// grown by that much (as a square, which is close enough to measure what shows). The others
/// show over their mask, as they cover.
fn seen_masks(scene: &Scene, masks: &[raster::Mask], k: f64, full: IRect) -> Vec<Option<raster::Mask>> {
    scene.parts.iter().zip(masks).map(|((_, p), m)| {
        let d = (reach(p) * k).round() as i32;
        (d > 0 && !m.r.is_empty()).then(|| grow_mask(m, d, full))
    }).collect()
}

/// A mask's covered pixels (more than half) grown by `d` pixels each way, within `full`: a
/// running count along each row, then each column, so it costs the same for any `d`.
fn grow_mask(m: &raster::Mask, d: i32, full: IRect) -> raster::Mask {
    let r = m.r.grow(d).intersect(&full);
    let (w, h) = (r.w(), r.h());
    let mut out = raster::Mask::empty(r);
    if w == 0 || h == 0 {
        return out;
    }
    let on = |x: i32, y: i32| x >= m.r.x0 && x < m.r.x1 && y >= m.r.y0 && y < m.r.y1 && m.a[(y - m.r.y0) as usize * m.r.w() + (x - m.r.x0) as usize] > 0.5;
    // Rows: a pixel is set when a covered pixel lies within d of it along the row.
    let mut rows = vec![false; w * h];
    let mut pre = vec![0u32; w + 1];
    for y in 0..h {
        let yy = r.y0 + y as i32;
        for x in 0..w {
            pre[x + 1] = pre[x] + on(r.x0 + x as i32, yy) as u32;
        }
        for x in 0..w {
            let (a, b) = (x.saturating_sub(d as usize), (x + d as usize + 1).min(w));
            rows[y * w + x] = pre[b] > pre[a];
        }
    }
    let mut pre = vec![0u32; h + 1];
    for x in 0..w {
        for y in 0..h {
            pre[y + 1] = pre[y] + rows[y * w + x] as u32;
        }
        for y in 0..h {
            let (a, b) = (y.saturating_sub(d as usize), (y + d as usize + 1).min(h));
            if pre[b] > pre[a] {
                out.a[y * w + x] = 1.0;
            }
        }
    }
    out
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
    check_first(scene, &std::collections::HashSet::new())
}

/// `check` on the first frame of an animation: the parts in `later` are off the canvas or faded
/// out in it but come into view in another frame, so it does not warn that they do not.
pub fn check_first(scene: &mut Scene, later: &std::collections::HashSet<String>) -> (Vec<PartReport>, Vec<Hidden>) {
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
    // Empty parts and parts off the canvas: told per object after the loop.
    let (mut empty, mut off, mut most_off) = (Vec::new(), Vec::new(), Vec::new());
    let objects = Objects::new(scene.parts.iter().map(|(n, _)| &**n));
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
            empty.push(i);
        } else if later.contains(&**name) {
        } else if outside > 0.999 {
            off.push(i);
        } else if outside > 0.5 && !p.text.is_some() && hiding(p) >= 0.5 {
            let c = bbox.center();
            let hint = if c.x.abs() < bbox.w() * 0.25 && c.y.abs() < bbox.h() * 0.25 {
                "; it sits round (0, 0): shapes are centred on at=, so give it at=(x, y)"
            } else {
                ""
            };
            if hint.is_empty() {
                most_off.push(i);
            } else {
                warnings.push(format!("part '{}' is mostly off the canvas ({}% outside, box {}..{}){}", name, (outside * 100.0).round(), fmt_pt(bbox.min), fmt_pt(bbox.max), hint));
            }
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
    let name = |i: &usize| scene.parts[*i].0.to_string();
    for (obj, members, parts) in objects.group(empty.iter().map(name)) {
        let k = parts.len();
        warnings.push(match (members, k) {
            (1, _) => format!("part '{}' is empty: nothing to draw", parts[0]),
            (m, k) if k == m => format!("{} of '{obj}' are empty: nothing to draw", all_of(m)),
            (m, 1) => format!("1 of the {m} parts of '{obj}' is empty, nothing to draw: '{}'", parts[0]),
            (m, k) => format!("{k} of the {m} parts of '{obj}' are empty, nothing to draw: {}", quoted_s(&parts, 8)),
        });
    }
    let canvas_size = format!("0..({}, {})", fmt(s.width), fmt(s.height));
    for (obj, members, parts) in objects.group(off.iter().map(name)) {
        let k = parts.len();
        warnings.push(if k == 1 {
            let b = reports.iter().find(|r| r.name == parts[0]).map(|r| r.bbox).unwrap_or(Rect::EMPTY);
            format!("part '{}' is off the canvas: its box {}..{} misses the canvas {canvas_size}", parts[0], fmt_pt(b.min), fmt_pt(b.max))
        } else if k == members {
            format!("{} of '{obj}' are off the canvas {canvas_size}", all_of(members))
        } else {
            format!("{k} of the {members} parts of '{obj}' are off the canvas {canvas_size}: {}", quoted_s(&parts, 8))
        });
    }
    for (obj, members, parts) in objects.group(most_off.iter().map(name)) {
        let r: Vec<&PartReport> = parts.iter().filter_map(|p| reports.iter().find(|r| r.name == *p)).collect();
        let pct = |x: f64| (x * 100.0).round();
        if let [one] = r[..] {
            warnings.push(format!("part '{}' is mostly off the canvas ({}% outside, box {}..{})", one.name, pct(one.outside), fmt_pt(one.bbox.min), fmt_pt(one.bbox.max)));
            continue;
        }
        let (lo, hi) = r.iter().fold((f64::MAX, 0.0f64), |(lo, hi), x| (lo.min(x.outside), hi.max(x.outside)));
        let k = parts.len();
        let who = if k == members { format!("{} of '{obj}' are", all_of(k)) } else { format!("{k} of the {members} parts of '{obj}' are") };
        warnings.push(format!("{who} mostly off the canvas ({}% to {}% outside): {}", pct(lo), pct(hi), quoted_s(&parts, 8)));
    }

    // Visibility. The parts that do not show are warned about by the caller, which can look at
    // more frames of an animation first (see `hidden_warnings`).
    let px = full.w() * full.h();
    let outside: Vec<f64> = reports.iter().map(|r| r.outside).collect();
    let seen = seen_masks(scene, &masks, k, full);
    let (vis, hidden) = visibility(scene, &masks, &seen, full, &outside);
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
                    if ratio < need && !later.contains(&*scene.parts[i].0) {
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
    // Pencil strokes are meant to be loose: nearly touching is no mistake there.
    // Nor is it one for soft edges, see-through parts, specks strewn about (stars, spray) or parts
    // too small to see: a hairline shows only between two solid edges.
    let hides: Vec<f64> = scene.parts.iter().map(|(_, p)| hiding(p)).collect();
    let speck = 0.012 * s.width.hypot(s.height);
    let solid = |i: usize| {
        let (st, r) = (&scene.parts[i].1.style, &reports[i]);
        let strewn = r.pieces >= 12 && (r.area / r.pieces as f64).sqrt() < speck;
        st.blur <= 0.0 && st.feather <= 0.0 && hides[i] >= 0.5 && !strewn && boxes[i].w().max(boxes[i].h()) * s.scale >= 2.0
    };
    let open = |i: usize| !sils[i].is_empty() && scene.parts[i].1.sketch.is_none() && solid(i);
    // Boxes in order of their left edge: a part meets only those that start before its right
    // edge (plus the gap), so a crowd of parts costs no more than its neighbours.
    let mut by_x: Vec<usize> = (0..seams).filter(|&i| open(i)).collect();
    by_x.sort_by(|&a, &b| boxes[a].min.x.total_cmp(&boxes[b].min.x));
    for (k, &i) in by_x.iter().enumerate() {
        for &j in &by_x[k + 1..] {
            if boxes[j].min.x > boxes[i].max.x + lim {
                break;
            }
            if boxes[i].gap(&boxes[j]) <= lim {
                cand.push((i.min(j), i.max(j)));
            }
        }
        // A dense heap of overlapping parts: enough pairs to pick the first 4000 from.
        if cand.len() > 400_000 {
            break;
        }
    }
    // In drawing order, as before: the first 4000.
    cand.sort_unstable();
    cand.truncate(4000);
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
    // One line per object that almost touches several parts: a nebula over a random star field
    // is one finding, not twenty. The object in the most pairs goes first.
    let mut left: Vec<(usize, usize, f64)> = cand.iter().zip(gaps).filter_map(|(&(i, j), g)| g.map(|g| (i, j, g))).collect();
    let obj = |i: usize| objects.of(&scene.parts[i].0).to_string();
    let pair = |&(i, j, _): &(usize, usize, f64)| format!("'{}' and '{}'", scene.parts[i].0, scene.parts[j].0);
    while !left.is_empty() {
        let mut count: Vec<(String, usize)> = Vec::new();
        for &(i, j, _) in &left {
            let (a, b) = (obj(i), obj(j));
            for o in if a == b { vec![a] } else { vec![a, b] } {
                match count.iter_mut().find(|c| c.0 == o) {
                    Some(c) => c.1 += 1,
                    None => count.push((o, 1)),
                }
            }
        }
        let (top, n) = count.into_iter().fold((String::new(), 0), |best, c| if c.1 > best.1 { c } else { best });
        if n < 2 {
            for one in left.drain(..) {
                warnings.push(format!("parts {} almost touch (gap {}): a hairline of background shows between them; overlap them or move one away", pair(&one), fmt(one.2)));
            }
            break;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|&(i, j, _)| obj(i) == top || obj(j) == top);
        left = rest;
        let (lo, hi) = mine.iter().fold((f64::MAX, 0.0f64), |(lo, hi), x| (lo.min(x.2), hi.max(x.2)));
        let gaps = if fmt(lo) == fmt(hi) { format!("gap {}", fmt(lo)) } else { format!("gaps {} to {}", fmt(lo), fmt(hi)) };
        let who = if objects.of(&top) == top && !scene.parts.iter().any(|(p, _)| list_base(p) == Some(top.as_str())) { format!("part '{top}' almost touches") } else { format!("parts of '{top}' almost touch") };
        let mut list: Vec<String> = mine.iter().take(4).map(pair).collect();
        if mine.len() > 4 {
            list.push(format!("and {} more", mine.len() - 4));
        }
        warnings.push(format!("{who} other parts in {} places ({gaps}): {}; a hairline of background shows at each; overlap them or move them apart", mine.len(), list.join(", ")));
    }    if !s.canvas_set && !scene.parts.is_empty() {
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
/// the canvas that is off it (shows 0) from an empty one (counts as showing). A part covers with
/// `masks` and shows over `seen` where it has one: a blurred glow under a disc still shows round it.
fn visibility(scene: &Scene, masks: &[raster::Mask], seen: &[Option<raster::Mask>], full: IRect, outside: &[f64]) -> (Vec<f64>, Vec<Hidden>) {
    let n = masks.len();
    let fw = full.w();
    let mut cover = vec![0.0f32; full.w() * full.h()];
    let mut vis = vec![1.0f64; n];
    for i in (0..n).rev() {
        let m = &masks[i];
        let sm = seen[i].as_ref().unwrap_or(m);
        let total: f64 = sm.sum();
        if total <= 0.0 {
            vis[i] = if outside[i] > 0.999 { 0.0 } else { 1.0 };
            continue;
        }
        let mut shows = 0.0f64;
        each_px(sm, fw, |j, a| {
            if a > 0.0 {
                shows += (a * (1.0 - cover[j])) as f64;
            }
        });
        vis[i] = (shows / total).clamp(0.0, 1.0);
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
    let seen = seen_masks(scene, &masks, k, full);
    visibility(scene, &masks, &seen, full, &vec![0.0; masks.len()]).1
}

/// The parts of a frame that its edge cuts: (name, share outside), for parts more than half an
/// art pixel (`cell` canvas units) outside.
pub fn cut_by_edge(scene: &Scene, cell: f64) -> Vec<(String, f64)> {
    let s = &scene.settings;
    let cr = Rect { min: v2(0.0, 0.0), max: v2(s.width, s.height) };
    let canvas = Region::new(vec![vec![v2(0.0, 0.0), v2(s.width, 0.0), v2(s.width, s.height), v2(0.0, s.height)]]);
    let mut out = Vec::new();
    for (name, p) in &scene.parts {
        let sil = silhouette(p, 0.05 * cell);
        let b = sil.bbox();
        if b.is_empty() || cr.intersect(&b).area() >= b.area() - 1e-9 {
            continue;
        }
        let area = sil.area();
        let gone = area - sil.intersection(&canvas).area();
        if area > 0.0 && gone > 0.5 * cell * cell {
            out.push((name.to_string(), (gone / area).clamp(0.0, 1.0)));
        }
    }
    out
}

/// Where a part is in one frame of a video, for the checks that need every frame.
pub struct Track {
    name: String,
    at: crate::geom::V2,
    /// It shows: its centre is on the canvas and it is not faded out.
    on: bool,
    /// It is not part-way through a fade.
    full: bool,
    text: Option<String>,
}

pub fn track(scene: &Scene) -> Vec<Track> {
    let s = &scene.settings;
    scene
        .parts
        .iter()
        .filter(|(_, p)| !p.region.bbox().is_empty())
        .map(|(n, p)| {
            let at = p.region.bbox().center();
            let on = p.style.opacity >= 0.3 && !p.region.is_empty() && at.x >= 0.0 && at.y >= 0.0 && at.x <= s.width && at.y <= s.height;
            Track { name: n.to_string(), at, on, full: p.style.opacity >= 0.9, text: p.text.as_ref().map(|t| t.text.clone()) }
        })
        .collect()
}

impl Track {
    /// This part shows in this frame.
    pub fn shows(&self) -> bool {
        self.on
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn full(&self) -> bool {
        self.full
    }
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

/// At most this many lines of each kind of warning about a video's movement.
const MOTION_LINES: usize = 4;

/// What only shows when a video plays: a part that jumps across the picture between two frames
/// while it moves far less on either side (a range worked out wrong), and text gone before it can
/// be read. `shots` has each frame's scene and fps.
pub fn motion_warnings(frames: &[Vec<Track>], shots: &[(&str, f64)], w: f64, h: f64) -> Vec<String> {
    use std::collections::HashMap;
    let mut out = Vec::new();
    let by: Vec<HashMap<&str, &Track>> = frames.iter().map(|f| f.iter().map(|t| (t.name.as_str(), t)).collect()).collect();
    let far = 0.15 * w.hypot(h);
    // How far a part goes from frame f - 1 to f; None if it does not show in both, or a new scene starts.
    let step = |name: &str, f: usize| -> Option<f64> {
        if f == 0 || f >= by.len() || shots[f].0 != shots[f - 1].0 {
            return None;
        }
        let (a, b) = (by[f - 1].get(name)?, by[f].get(name)?);
        (a.on && b.on).then(|| a.at.dist(b.at))
    };
    let objects = Objects::new(frames.iter().flatten().map(|t| t.name.as_str()));
    let mut told: Vec<String> = Vec::new();
    // A list that gains or loses parts numbers the rest anew: its names are then not the same parts.
    let count = |f: usize, obj: &str| frames[f].iter().filter(|t| objects.of(&t.name) == obj).count();
    for f in 1..frames.len() {
        let mut jumps: Vec<(String, &str, f64)> = Vec::new();
        for t in &frames[f] {
            let Some(d) = step(&t.name, f).filter(|d| *d > far) else { continue };
            let sides = [step(&t.name, f - 1), step(&t.name, f + 1)];
            if sides.iter().any(|s| s.is_some()) && sides.iter().flatten().all(|s| *s < d * 0.25) {
                let obj = objects.of(&t.name).to_string();
                if !jumps.iter().any(|j| j.0 == obj) && count(f - 1, &obj) == count(f, &obj) {
                    jumps.push((obj, &t.name, d));
                }
            }
        }
        // Most of the picture changing at once is a cut to another view, not a mistake.
        if jumps.len() >= 3 && jumps.len() * 2 >= frames[f].len() {
            continue;
        }
        for (obj, name, d) in jumps {
            if told.len() < MOTION_LINES && !told.contains(&obj) {
                let scene = if shots[f].0.is_empty() { String::new() } else { format!(" (in '{}')", shots[f].0) };
                out.push(format!("part '{}' jumps {} units between frames {} and {}{} but moves far less before and after: check the times and ranges its place is worked out from; if it starts over on purpose, let it leave the canvas or fade out first", name, fmt(d.round()), f - 1, f, scene));
                told.push(obj);
            }
        }
    }
    // Text: the longest each one stays, a text being typed out counting as one.
    let mut names: Vec<&str> = Vec::new();
    for t in frames.iter().flatten().filter(|t| t.text.is_some()) {
        if !names.contains(&t.name.as_str()) {
            names.push(&t.name);
        }
    }
    let mut texts: Vec<(String, f64)> = Vec::new();
    let mut ended = |run: Option<(String, f64)>| {
        if let Some((text, secs)) = run {
            match texts.iter_mut().find(|t| t.0 == text) {
                Some(t) => t.1 = t.1.max(secs),
                None => texts.push((text, secs)),
            }
        }
    };
    for name in names {
        let mut run: Option<(String, f64)> = None;
        for (f, parts) in by.iter().enumerate() {
            let now = parts.get(name).filter(|t| t.on).and_then(|t| t.text.as_deref());
            let dt = 1.0 / shots[f].1;
            match (&mut run, now) {
                (Some((text, secs)), Some(n)) if n.starts_with(text.as_str()) || text.starts_with(n) => {
                    *secs += dt;
                    if n.len() > text.len() {
                        *text = n.to_string();
                    }
                }
                (_, n) => ended(std::mem::replace(&mut run, n.map(|n| (n.to_string(), dt)))),
            }
        }
        ended(run);
    }
    let mut lines = 0;
    for (text, secs) in &texts {
        let words = text.split_whitespace().count();
        let need = 0.5 + 0.25 * words as f64;
        // Numbers count up and down faster than they are read, and that is fine.
        if text.chars().any(|c| c.is_alphabetic()) && *secs < need - 1e-6 && lines < MOTION_LINES {
            let short: String = text.chars().take(32).collect();
            out.push(format!("text {:?} shows for {} s; its {} word{} need about {} s to read", if short.len() < text.len() { format!("{}...", short) } else { short }, fmt((secs * 10.0).round() / 10.0), words, if words == 1 { "" } else { "s" }, fmt((need * 10.0).round() / 10.0)));
            lines += 1;
        }
    }
    out
}

/// The warnings for sprite frames whose edge cuts parts: one line per part, naming the frames.
/// `cuts` holds (part, frame name, share outside) for every frame.
pub fn cut_warnings(cuts: &[(String, String, f64)], w: f64, h: f64) -> Vec<String> {
    let objects = Objects::new(cuts.iter().map(|c| c.0.as_str()));
    let mut by: Vec<(String, Vec<&str>, Vec<&str>, f64)> = Vec::new();
    for (part, frame, share) in cuts {
        let obj = objects.of(part).to_string();
        let e = match by.iter_mut().position(|b| b.0 == obj) {
            Some(i) => &mut by[i],
            None => {
                by.push((obj, Vec::new(), Vec::new(), 0.0));
                by.last_mut().unwrap()
            }
        };
        if !e.1.contains(&part.as_str()) {
            e.1.push(part);
        }
        if !e.2.contains(&frame.as_str()) {
            e.2.push(frame);
        }
        e.3 = e.3.max(*share);
    }
    by.iter().map(|(obj, parts, frames, most)| {
        let what = if parts.len() == 1 { format!("part '{}'", parts[0]) } else { format!("parts of '{obj}'") };
        let n = frames.len();
        let fr = quoted(frames, 6).replace('\'', "");
        let pct = (most * 100.0).round().max(1.0);
        format!("{what} {} cut off by the frame edge in {} ({fr}), up to {pct}% outside: a sprite shows only its {} x {} frame, so move {} in or make the canvas bigger",
            if parts.len() == 1 { "is" } else { "are" }, if n == 1 { "frame".to_string() } else { format!("{n} frames") }, fmt(w), fmt(h), if parts.len() == 1 { "it" } else { "them" })
    }).collect()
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

/// The object a part belongs to when it came from a list (`legs_2` from `legs = [...]`): the
/// name before the last `_` and digits.
fn list_base(name: &str) -> Option<&str> {
    let (base, n) = name.rsplit_once('_')?;
    (!base.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(base)
}

/// The scene's objects: each list's name with how many parts it has.
struct Objects(std::collections::HashMap<String, usize>);

impl Objects {
    fn new<'a>(names: impl Iterator<Item = &'a str>) -> Objects {
        let mut m = std::collections::HashMap::new();
        for n in names {
            if let Some(b) = list_base(n) {
                *m.entry(b.to_string()).or_insert(0) += 1;
            }
        }
        Objects(m)
    }

    /// The object a part belongs to: its list's name, or the part itself.
    fn of<'a>(&self, name: &'a str) -> &'a str {
        match list_base(name) {
            Some(b) if self.0.get(b).is_some_and(|&n| n > 1) => b,
            _ => name,
        }
    }

    /// Parts grouped by object, in order: (object, its number of parts, these parts).
    fn group(&self, names: impl Iterator<Item = String>) -> Vec<(String, usize, Vec<String>)> {
        let mut out: Vec<(String, usize, Vec<String>)> = Vec::new();
        for n in names {
            let obj = self.of(&n).to_string();
            let members = if obj == n { 1 } else { self.0[&obj] };
            match out.iter_mut().find(|g| g.0 == obj) {
                Some(g) => g.2.push(n),
                None => out.push((obj, members, vec![n])),
            }
        }
        out
    }
}

/// ll 4 parts, or oth parts.
fn all_of(n: usize) -> String {
    if n == 2 { "both parts".to_string() } else { format!("all {n} parts") }
}

fn quoted_s(names: &[String], most: usize) -> String {
    quoted(&names.iter().map(|s| s.as_str()).collect::<Vec<_>>(), most)
}

/// The warnings for parts that do not show, one line per object: a part, or the parts of a list
/// (`bars_2`, `bars_3` of `bars`). Whole objects that do not show come first, the biggest first:
/// those are the likeliest mistakes. Then objects that lose some of their parts, by the share
/// lost times how well the rest shows: two bars of a chart that shows clearly, gone behind a
/// computer, before the bottom face of a mattress that is mostly under a blanket anyway. Unless
/// `all`, past `HIDDEN_LINES` the rest share a last line. `parts` are every part with how much
/// of it shows; `frames` are the frames looked at, for an animation.
///
/// A part nobody sees is a mistake or dead weight, never a style choice: the lines say so, and
/// what to do either way, so they are not waved off as "intentional layering".
pub fn hidden_warnings(hidden: &[Hidden], parts: &[(&str, f64)], animated: bool, frames: &[usize], all: bool) -> Vec<String> {
    // Each list object's parts and how well its parts show.
    let mut lists: std::collections::HashMap<&str, (usize, f64)> = std::collections::HashMap::new();
    for &(n, v) in parts {
        if let Some(b) = list_base(n) {
            let e = lists.entry(b).or_insert((0, 0.0));
            e.0 += 1;
            e.1 += v;
        }
    }
    struct Group<'a> {
        object: &'a str,
        members: usize,
        hidden: Vec<&'a Hidden>,
        rank: f64,
    }
    let mut groups: Vec<Group> = Vec::new();
    for h in hidden {
        let (object, members) = match list_base(&h.name).and_then(|b| lists.get(b).map(|e| (b, e.0))) {
            Some((b, m)) if m > 1 => (b, m),
            _ => (h.name.as_str(), 1),
        };
        match groups.iter_mut().find(|g| g.object == object) {
            Some(g) => g.hidden.push(h),
            None => groups.push(Group { object, members, hidden: vec![h], rank: 0.0 }),
        }
    }
    for g in &mut groups {
        let gone = g.hidden.len() as f64 / g.members as f64;
        // How well the parts still showing show: the hidden ones count with what little shows.
        let shown = if g.hidden.len() >= g.members {
            1.0
        } else {
            let sum = lists.get(g.object).map(|e| e.1).unwrap_or(0.0) - g.hidden.iter().map(|h| h.visible).sum::<f64>();
            sum / (g.members - g.hidden.len()) as f64
        };
        g.rank = if g.hidden.len() >= g.members { 2.0 } else { gone * shown };
    }
    let biggest = |g: &Group| g.hidden.iter().map(|h| h.size).fold(0.0, f64::max);
    groups.sort_by(|a, b| b.rank.total_cmp(&a.rank).then(biggest(b).total_cmp(&biggest(a))));
    let (when, to) = match (animated, frames.len()) {
        (false, _) => (String::new(), "the picture"),
        (true, 0 | 1) => (" in frame 0".to_string(), "that frame"),
        (true, _) => (format!(" in any of the frames checked ({})", list(frames)), "the animation"),
    };
    let fix_one = "If it should show, move it later in the script or give it z=1; if not, delete it";
    let fix_many = "If they should show, move them later in the script or give them z=1; if not, delete them";
    let keep = if all || groups.len() <= HIDDEN_LINES { groups.len() } else { HIDDEN_LINES - 1 };
    let mut out = Vec::new();
    for g in &groups[..keep] {
        // What covers them: not their own object's parts, which may lie over one another.
        let mut covers: Vec<&str> = Vec::new();
        for c in g.hidden.iter().flat_map(|h| h.covers.iter()) {
            let own = c == g.object || list_base(c) == Some(g.object) && g.members > 1;
            if !covers.contains(&c.as_str()) && !own {
                covers.push(c);
            }
        }
        let covers = &covers[..covers.len().min(3)];
        if let [h] = g.hidden[..] {
            if g.members == 1 {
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
                continue;
            }
        }
        let (k, n) = (g.hidden.len(), g.members);
        let (it, they, does, adds, fix) = if k == 1 { ("it", "it", "does", "adds", fix_one) } else { ("them", "they", "do", "add", fix_many) };
        let by = if covers.is_empty() { format!("parts drawn after {it} cover {it}") } else { format!("{} drawn after {it} cover{} {it}", quoted(covers, 3), if covers.len() == 1 { "s" } else { "" }) };
        let none = g.hidden.iter().all(|h| h.visible < 0.005);
        let what = match (k >= n, none) {
            (true, true) => format!("{} of '{}' do not show at all", all_of(n), g.object),
            (true, false) => format!("{} of '{}' do not show or barely show", all_of(n), g.object),
            (false, _) => format!("{k} of the {n} parts of '{}' {does} not show", g.object),
        };
        let names: Vec<&str> = g.hidden.iter().map(|h| h.name.as_str()).collect();
        out.push(format!("{what}{when}: {}; {by}, so {they} {adds} nothing to {to}. {fix}", quoted(&names, 8)));
    }
    // The rest in one line, by object, so every object is named.
    let rest = &groups[keep..];
    if !rest.is_empty() {
        let n: usize = rest.iter().map(|g| g.hidden.len()).sum();
        let mut objs: Vec<String> = rest.iter().take(12).map(|g| if g.members == 1 { format!("'{}'", g.object) } else { format!("{} of '{}'", g.hidden.len(), g.object) }).collect();
        if rest.len() > 12 {
            objs.push(format!("and {} more", rest.len() - 12));
        }
        out.push(format!("{n} more parts do not show{when}: {}. {fix_many}; --full lists each one", objs.join(", ")));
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

    fn shows<'a>(hidden: &'a [Hidden], also: &[(&'a str, f64)]) -> Vec<(&'a str, f64)> {
        hidden.iter().map(|h| (h.name.as_str(), h.visible)).chain(also.iter().copied()).collect()
    }

    #[test]
    fn hidden_parts_biggest_first_and_capped() {
        // Eight single parts: six lines, the biggest first, the three smallest in the last one,
        // which says how to see each.
        let parts: Vec<Hidden> = (0..8).map(|i| h(&format!("p{}", i), (i + 1) as f64, &format!("c{}", i))).collect();
        let w = hidden_warnings(&parts, &shows(&parts, &[]), false, &[0], false);
        assert_eq!(w.len(), HIDDEN_LINES);
        assert!(w[0].starts_with("part 'p7' does not show at all: 'c7' drawn after it covers"), "{}", w[0]);
        assert!(w[4].starts_with("part 'p3' "), "{}", w[4]);
        assert!(w[5].starts_with("3 more parts do not show: 'p2', 'p1', 'p0'."), "{}", w[5]);
        // The last line names objects: a part, or how many of a list's parts.
        let many: Vec<Hidden> = (0..6).map(|i| h(&format!("big{}", i), 9.0, "x")).chain((0..3).map(|i| h(&format!("leg_{}", i), 1.0, "rug"))).collect();
        let w = hidden_warnings(&many, &shows(&many, &[("leg_3", 1.0)]), false, &[0], false);
        assert!(w[5].starts_with("4 more parts do not show: 'big5', 3 of 'leg'."), "{}", w[5]);
        assert!(w[5].ends_with("--full lists each one"), "{}", w[5]);
        assert_eq!(hidden_warnings(&parts, &shows(&parts, &[]), false, &[0], true).len(), 8);
    }

    #[test]
    fn a_hidden_list_is_one_line() {
        let parts: Vec<Hidden> = (0..10).map(|i| h(&format!("leg_{}", i), 1.0, "rug")).collect();
        let w = hidden_warnings(&parts, &shows(&parts, &[]), false, &[0], false);
        assert_eq!(w.len(), 1);
        assert!(w[0].starts_with("all 10 parts of 'leg' do not show at all: 'leg_0', "), "{}", w[0]);
        assert!(w[0].contains("'leg_7', and 2 more; 'rug' drawn after them covers them, so they add nothing"), "{}", w[0]);
    }

    #[test]
    fn gaps_in_a_clear_object_rank_above_a_covered_one() {
        // Two bars of a chart that otherwise shows, behind a computer, before the bigger faces
        // of a mattress that is mostly under a blanket anyway; a whole hidden monitor first.
        let hidden = vec![h("mattress_0", 50.0, "blanket"), h("mattress_1", 40.0, "blanket"), h("bars_2", 2.0, "pc"), h("bars_3", 2.0, "pc"), h("monitor", 30.0, "pc")];
        let w = hidden_warnings(&hidden, &shows(&hidden, &[("mattress_2", 0.24), ("bars_0", 1.0), ("bars_1", 1.0)]), false, &[0], false);
        assert!(w[0].starts_with("part 'monitor' does not show at all"), "{}", w[0]);
        assert!(w[1].starts_with("2 of the 4 parts of 'bars' do not show: 'bars_2', 'bars_3'; 'pc' drawn after them covers them"), "{}", w[1]);
        assert!(w[2].starts_with("2 of the 3 parts of 'mattress' do not show"), "{}", w[2]);
        let one = vec![h("stand_1", 1.0, "headboard")];
        let w = hidden_warnings(&one, &shows(&one, &[("stand_0", 0.4), ("stand_2", 0.1)]), false, &[0], false);
        assert!(w[0].starts_with("1 of the 3 parts of 'stand' does not show: 'stand_1'; 'headboard' drawn after it covers it, so it adds nothing"), "{}", w[0]);
    }
}