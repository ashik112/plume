//! Shapes (which make parts), operations on parts (which reshape them) and the look (fill,
//! stroke, shadows and other effects).

use super::interp::{Args, Interp};
use super::value::{fmt_num, to_color, to_paint, Value};
use crate::color;
use crate::geom::curve::{parse_svg_path, spline_corners};
use crate::geom::overlay::{normalize, union_all, FillRule};
use crate::geom::pencil::{self, HatchOpts, PencilOpts, MAX_MARKS};
use crate::geom::stroke::{self, Cap, Join, StrokeStyle};
use crate::geom::{measure, shapes, v2, warp, Affine, Contour, Rect, Region, V2};
use crate::scene::{Bevel, Blend, Image, Paint, PaintKind, Part, PatternKind, Shadow, Sketch, Space, Spine, StrokeSpec, TextInfo};
use std::rc::Rc;
use std::sync::Arc;

/// Operations that take a part first.
pub const PART_OPS: &[&str] = &[
    "add", "cut", "intersect", "xor", "clip", "move", "place", "align", "on", "rot", "scale", "skew", "flip", "mirror", "array", "grid",
    "around", "offset", "round", "round_corners", "outline", "smooth", "wobble", "wave", "bend", "taper", "twist", "hull", "fill",
    "stroke", "opacity", "blend", "shadow", "glow", "inner", "blur", "feather", "bevel", "grain", "z", "cast", "unlit", "pencil", "hatch",
];

/// The ink line() and text() start with.
const INK: color::Rgba = color::rgba(0.13, 0.13, 0.13, 1.0);
/// The graphite pencil() and hatch() draw with unless the part has its own colour.
const GRAPHITE: color::Rgba = color::rgba(0.17, 0.17, 0.18, 1.0);

/// Points that may mark sharp corners: (x, y), or (x, y, "corner"). None when `v` is not a list
/// of points at all.
pub fn corner_points(f: &str, v: &Value) -> Result<Option<(Vec<V2>, Vec<bool>)>, String> {
    let l = match v {
        Value::List(l) => l,
        _ => return Ok(None),
    };
    let mut pts = Vec::with_capacity(l.len());
    let mut corners = Vec::with_capacity(l.len());
    for item in l.iter() {
        let p = match item {
            Value::List(p) if p.len() == 2 || p.len() == 3 => p,
            _ => return Ok(None),
        };
        let (Some(x), Some(y)) = (p[0].num(), p[1].num()) else { return Ok(None) };
        let corner = match p.get(2) {
            None => false,
            Some(Value::Str(s)) if &**s == "corner" => true,
            Some(_) => return Err(format!("{}: a point is (x, y), or (x, y, \"corner\") for a sharp point, not {}", f, item.show())),
        };
        pts.push(v2(x, y));
        corners.push(corner);
    }
    Ok(Some((pts, corners)))
}

/// taper=: the share of the length over which both ends narrow (0 to 1), or (start, end).
fn taper_arg(a: &mut Args) -> Result<Option<(f64, f64)>, String> {
    let bad = |a: &Args| format!("{}: taper= is from 0 to 1 (the share of the length each end narrows over), or (start, end) such as (0, 1) for a lash", a.f);
    let t = match a.get(None, "taper")? {
        None => return Ok(None),
        Some(Value::Num(t)) => (t, t),
        Some(v) => match v.as_point() {
            Some(p) => (p.x, p.y),
            None => return Err(bad(a)),
        },
    };
    if !((0.0..=1.0).contains(&t.0) && (0.0..=1.0).contains(&t.1)) {
        return Err(bad(a));
    }
    Ok(Some(t))
}

/// tone=: 0 (none) to 1 (darkest), or (start, end) for a fade.
fn tone_arg(a: &mut Args, d: f64) -> Result<(f64, f64), String> {
    let bad = |a: &Args| format!("{}: tone= is from 0 (light) to 1 (dark), or (start, end) to fade from one to the other", a.f);
    let t = match a.get(None, "tone")? {
        None => (d, d),
        Some(Value::Num(t)) => (t, t),
        Some(v) => match v.as_point() {
            Some(p) => (p.x, p.y),
            None => return Err(bad(a)),
        },
    };
    if !((0.0..=1.0).contains(&t.0) && (0.0..=1.0).contains(&t.1)) {
        return Err(bad(a));
    }
    Ok(t)
}

/// pencil() and hatch() draw in graphite unless the part was given a colour of its own.
fn graphite_fill(p: &mut Part) {
    let plain = match &p.style.fill {
        None => true,
        Some(f) => f.as_solid().is_some_and(|c| c == INK || c == crate::scene::DEFAULT_FILL),
    };
    if plain {
        p.style.fill = Some(Paint::solid(GRAPHITE));
    }
}

const ANCHORS: &[&str] = &["center", "top_left", "top", "top_right", "left", "right", "bottom_left", "bottom", "bottom_right"];

fn anchor_point(b: &Rect, which: &str) -> V2 {
    let (x0, y0, x1, y1) = (b.min.x, b.min.y, b.max.x, b.max.y);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    match which {
        "top_left" => v2(x0, y0),
        "top" => v2(cx, y0),
        "top_right" => v2(x1, y0),
        "left" => v2(x0, cy),
        "right" => v2(x1, cy),
        "bottom_left" => v2(x0, y1),
        "bottom" => v2(cx, y1),
        "bottom_right" => v2(x1, y1),
        _ => v2(cx, cy),
    }
}

fn join_word(a: &mut Args, d: &'static str) -> Result<Join, String> {
    Ok(match a.word(None, "join", &["round", "miter", "bevel"], d)?.as_str() {
        "miter" => Join::Miter,
        "bevel" => Join::Bevel,
        _ => Join::Round,
    })
}

fn cap_word(a: &mut Args, d: &'static str) -> Result<Cap, String> {
    Ok(match a.word(None, "cap", &["round", "butt", "square"], d)?.as_str() {
        "butt" => Cap::Butt,
        "square" => Cap::Square,
        _ => Cap::Round,
    })
}

fn axis_word(a: &mut Args, idx: Option<usize>, d: &'static str) -> Result<char, String> {
    Ok(if a.word(idx, "axis", &["x", "y"], d)? == "x" { 'x' } else { 'y' })
}

fn part0(a: &mut Args) -> Result<Rc<Part>, String> {
    match a.req(Some(0), "part")? {
        Value::Part(p) => Ok(p),
        Value::List(l) if l.is_empty() => Err(format!("{}: the list of parts is empty", a.f)),
        v => Err(format!("{}: works on a part (write part | {}(...)), not a {}", a.f, a.f, v.kind())),
    }
}

fn done(p: Part) -> Result<Value, String> {
    Ok(Value::Part(Rc::new(p)))
}

/// Resolves positions given as fractions of the part's box into canvas coordinates.
pub fn resolve_relative(p: &mut Paint, b: &Rect) {
    if let PaintKind::Pattern { a, b: bb, .. } = &mut p.kind {
        resolve_relative(a, b);
        resolve_relative(bb, b);
    }
    if !p.relative {
        return;
    }
    p.relative = false;
    if b.is_empty() {
        return;
    }
    let map = |q: V2| v2(b.min.x + q.x * b.w(), b.min.y + q.y * b.h());
    let size = b.w().max(b.h());
    match &mut p.kind {
        PaintKind::Linear { p0, p1, .. } => {
            // An angle-made gradient (centred on the box) spans the box along its true angle,
            // reaching the far corners; from=/to= map as fractions.
            let mid = p0.lerp(*p1, 0.5);
            if (mid.x - 0.5).abs() < 1e-12 && (mid.y - 0.5).abs() < 1e-12 && ((*p1 - *p0).len() - 1.0).abs() < 1e-12 {
                let d = (*p1 - *p0).norm();
                let half = (b.w() / 2.0 * d.x).abs() + (b.h() / 2.0 * d.y).abs();
                let c = b.center();
                *p0 = c - d * half;
                *p1 = c + d * half;
            } else {
                *p0 = map(*p0);
                *p1 = map(*p1);
            }
        }
        PaintKind::Radial { c, r, .. } => {
            *c = map(*c);
            *r *= size;
        }
        PaintKind::Conic { c, .. } => *c = map(*c),
        _ => {}
    }
}

/// Applies a shape's placement arguments: rot= turns it about its own centre, anchor= picks the
/// box point that lands on at=, and a list of points in at= makes a copy at each.
fn place(it: &mut Interp, a: &mut Args, part: Part) -> Result<Value, String> {
    place_by(it, a, part, false)
}

/// Like `place`, but with no anchor= the part's own origin goes to at=: pie() and arc() are
/// placed by their circle's centre, which is where slices of one chart or gauge meet.
fn place_by(it: &mut Interp, a: &mut Args, mut part: Part, origin: bool) -> Result<Value, String> {
    if let Some(r) = a.num(None, "rot")? {
        part.transform(&Affine::rotate(r));
    }
    let anchor = a.word(None, "anchor", ANCHORS, if origin { "" } else { "center" })?;
    let b = part.region.bbox();
    if !b.is_empty() && !anchor.is_empty() {
        let p = anchor_point(&b, &anchor);
        if p.x != 0.0 || p.y != 0.0 {
            part.transform(&Affine::translate(-p.x, -p.y));
        }
    }
    let at = a.get(None, "at")?;
    let pts = match &at {
        None => vec![v2(0.0, 0.0)],
        Some(v) => match (v.as_point(), v.as_points()) {
            (Some(p), _) => vec![p],
            (None, Some(ps)) if !ps.is_empty() => ps,
            _ => return Err(format!("{}: at= must be a point (x, y) or a list of points, not {}", a.f, v.show())),
        },
    };
    Ok(Value::Part(Rc::new(copies(it, &part, &pts)?)))
}

/// The part moved to each point, all in one part.
fn copies(_it: &mut Interp, part: &Part, pts: &[V2]) -> Result<Part, String> {
    part.copies_fit(pts.len())?;
    let mut out = part.clone();
    if pts.len() == 1 {
        out.transform(&Affine::translate(pts[0].x, pts[0].y));
        return Ok(out);
    }
    let mut all: Vec<Contour> = Vec::new();
    for p in pts {
        all.extend(part.region.translate(*p).contours);
    }
    out.region = union_all(&all);
    // The look stays where the first copy is (gradients span the first copy).
    out.style.transform(&Affine::translate(pts[0].x, pts[0].y));
    with_copies(&mut out, part, pts.iter().map(|p| Affine::translate(p.x, p.y)).collect())?;
    Ok(out)
}

/// Gives `out` the centrelines and pencil marks of `part` copied by each map in `ms` (in place
/// of its own), for ops that join several copies of one part.
fn with_copies(out: &mut Part, part: &Part, ms: Vec<Affine>) -> Result<(), String> {
    if part.spine.is_none() && part.sketch.is_none() {
        return Ok(());
    }
    let mut base = part.clone();
    if let Some(s) = &mut base.spine {
        Rc::make_mut(s).paths.clear();
    }
    if let Some(s) = &mut base.sketch {
        Rc::make_mut(s).marks.clear();
    }
    base.join_extras(part, &ms)?;
    out.spine = base.spine;
    out.sketch = base.sketch;
    Ok(())
}

fn new_part(r: Region) -> Part {
    Part::new(r)
}

fn tol(it: &Interp) -> f64 {
    it.opts.tol
}

macro_rules! positive_size {
    ($a:expr, $w:expr, $x:expr) => {{
        let x = $x;
        positive_size_fn(&*$a, $w, x)
    }};
}

/// For poly() and path(), whose points are usually already where they belong: keep them there
/// (at= then shifts by that much and rot= turns about the box centre), unless center=true asks
/// for the usual centring and placement.
fn in_place(it: &mut Interp, a: &mut Args, mut p: Part) -> Result<Value, String> {
    if a.bool_or(None, "center", false)? {
        let c = p.region.bbox().center();
        p.transform(&Affine::translate(-c.x, -c.y));
        return place(it, a, p);
    }
    if a.has("anchor") {
        return Err(format!("{}: anchor= needs center=true; without it the points stay where they are written", a.f));
    }
    if let Some(q) = a.point(None, "at")? {
        p.transform(&Affine::translate(q.x, q.y));
    }
    if let Some(r) = a.num(None, "rot")? {
        let c = p.region.bbox().center();
        p.transform(&Affine::rotate(r).about(c));
    }
    a.finish()?;
    Ok(Value::Part(Rc::new(p)))
}

fn positive_size_fn(a: &Args, what: &str, x: f64) -> Result<f64, String> {
    if x > 0.0 && x.is_finite() {
        Ok(x)
    } else {
        Err(format!("{}: {} must be above 0, not {}", a.f, what, fmt_num(x)))
    }
}

pub fn call(it: &mut Interp, name: &str, a: &mut Args) -> Option<Result<Value, String>> {
    let t = tol(it);
    Some(match name {
        // ---- shapes ----
        "rect" | "square" => (|| {
            let w = positive_size!(a, "w", a.req_num(Some(0), if name == "square" { "s" } else { "w" })?)?;
            let h = if name == "square" { w } else { a.num(Some(1), "h")?.unwrap_or(w) };
            let radii = match a.get(None, "r")? {
                None => [0.0; 4],
                Some(Value::Num(r)) => [r; 4],
                Some(Value::List(l)) if l.len() == 4 => {
                    let mut out = [0.0; 4];
                    for (i, v) in l.iter().enumerate() {
                        out[i] = v.num().ok_or("rect: r= takes a number or 4 numbers (top-left, top-right, bottom-right, bottom-left)")?;
                    }
                    out
                }
                Some(_) => return Err("rect: r= takes a number or 4 numbers (top-left, top-right, bottom-right, bottom-left)".into()),
            };
            place(it, a, new_part(shapes::rect(w, h, radii, t)))
        })(),
        "circle" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            place(it, a, new_part(shapes::ellipse(r, r, t)))
        })(),
        "ellipse" => (|| {
            let rx = positive_size!(a, "rx", a.req_num(Some(0), "rx")?)?;
            let ry = positive_size!(a, "ry", a.num(Some(1), "ry")?.unwrap_or(rx))?;
            place(it, a, new_part(shapes::ellipse(rx, ry, t)))
        })(),
        "ngon" => (|| {
            let n = a.req_num(Some(0), "n")?;
            if !(3.0..=1000.0).contains(&n) || n != n.trunc() {
                return Err(format!("ngon: n must be a whole number from 3 to 1000, not {}", fmt_num(n)));
            }
            let r = positive_size!(a, "r", a.req_num(Some(1), "r")?)?;
            place(it, a, new_part(shapes::ngon(n as usize, r)))
        })(),
        "star" => (|| {
            let n = a.req_num(Some(0), "n")?;
            if !(2.0..=1000.0).contains(&n) || n != n.trunc() {
                return Err(format!("star: n must be a whole number from 2 to 1000, not {}", fmt_num(n)));
            }
            let r = positive_size!(a, "r", a.req_num(Some(1), "r")?)?;
            let ri = a.num(Some(2), "ri")?.unwrap_or(r * 0.45);
            place(it, a, new_part(shapes::star(n as usize, r, ri.abs())))
        })(),
        "ring" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            let ri = a.req_num(Some(1), "ri")?;
            if ri >= r {
                return Err(format!("ring: ri ({}) must be smaller than r ({})", fmt_num(ri), fmt_num(r)));
            }
            place(it, a, new_part(shapes::ring(r, ri, t)))
        })(),
        "pie" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            let s = a.req_num(Some(1), "start")?;
            let e = a.req_num(Some(2), "end")?;
            place_by(it, a, new_part(shapes::pie(r, s, e, t)), true)
        })(),
        "arc" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            let s = a.req_num(Some(1), "start")?;
            let e = a.req_num(Some(2), "end")?;
            let w = positive_size!(a, "w", a.num_or(None, "w", 4.0)?)?;
            let cap = cap_word(a, "butt")?;
            place_by(it, a, new_part(shapes::arc(r, s, e, w, cap, t)), true)
        })(),
        "blob" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            let n = a.num_or(None, "n", 7.0)?.clamp(3.0, 200.0) as usize;
            let wob = a.num_or(None, "wobble", 0.25)?.clamp(0.0, 0.95);
            let seed = a.num_or(None, "seed", 0.0)?;
            place(it, a, new_part(shapes::blob(r, n, wob, seed, t)))
        })(),
        "heart" => (|| {
            let s = positive_size!(a, "size", a.req_num(Some(0), "size")?)?;
            place(it, a, new_part(shapes::heart(s, t)))
        })(),
        "drop" => (|| {
            let r = positive_size!(a, "r", a.req_num(Some(0), "r")?)?;
            let h = a.num_or(Some(1), "h", r * 3.0)?;
            if h <= 2.0 * r {
                return Err(format!("drop: h ({}) must be more than twice r ({})", fmt_num(h), fmt_num(r)));
            }
            place(it, a, new_part(shapes::drop(r, h, t)))
        })(),
        "poly" => (|| {
            let pts = a.points(Some(0), "pts")?.ok_or("poly: missing argument 'pts'")?;
            if pts.len() < 3 {
                return Err(format!("poly: needs at least 3 points, got {}", pts.len()));
            }
            let rule = fill_rule(a)?;
            if let Some(p) = measure::self_crossing(&pts) {
                it.warn(format!("poly: the outline crosses itself near ({}, {}); it is filled by the {} rule", fmt_num(p.x), fmt_num(p.y), if rule == FillRule::NonZero { "nonzero" } else { "evenodd" }));
            }
            let r = shapes::polygon(&pts, rule);
            if r.is_empty() {
                it.warn("poly: the points enclose no area (they lie on a line)");
            }
            in_place(it, a, new_part(r))
        })(),
        "path" => (|| {
            let d = a.str_opt(Some(0), "d")?.ok_or("path: missing argument 'd' (SVG path data, e.g. \"M0 0 L10 0 L5 8 Z\")")?;
            let rule = fill_rule(a)?;
            let subs = parse_svg_path(&d, t)?;
            let contours: Vec<Contour> = subs.into_iter().filter(|s| s.pts.len() >= 3).map(|s| s.pts).collect();
            if contours.is_empty() {
                return Err("path: the data encloses no area; to draw an open path use line(path_pts(...)) or stroke it".into());
            }
            in_place(it, a, new_part(normalize(&contours, rule)))
        })(),
        "line" | "curve" => (|| {
            let first = a.req(Some(0), "pts")?;
            let (mut pts, corners) = match (corner_points(&a.f, &first)?, first.as_point()) {
                (_, Some(p0)) => {
                    // line(p0, p1)
                    let p1 = a.point(Some(1), "p1")?.ok_or(format!("{}: give a list of points, or two points", a.f))?;
                    (vec![p0, p1], vec![false, false])
                }
                (Some(pc), _) => pc,
                _ => return Err(format!("{}: needs a list of points [(x, y), ...]", a.f)),
            };
            let w = positive_size!(a, "w", a.num_or(None, "w", 2.0)?)?;
            let closed = a.bool_or(None, "closed", false)?;
            if name == "curve" {
                let n = a.num_or(None, "n", 12.0)?.clamp(1.0, 256.0) as usize;
                pts = spline_corners(&pts, &corners, n, closed);
            }
            let cap = cap_word(a, "round")?;
            let join = join_word(a, "round")?;
            let taper = taper_arg(a)?;
            let mut paths = vec![(pts, closed)];
            if let Some(Value::List(d)) = a.get(None, "dash")? {
                let pat: Vec<f64> = d.iter().filter_map(|v| v.num()).collect();
                let n = stroke::dash_count(&paths, &pat);
                if n > stroke::MAX_DASHES && n.is_finite() {
                    return Err(format!("{}: dash= would cut this line into about {:.0e} dashes; at most {}: use longer dashes or a shorter line", a.f, n, stroke::MAX_DASHES));
                }
                paths = stroke::dash(&paths, &pat, 0.0);
            }
            let r = match taper {
                Some(tp) if tp != (0.0, 0.0) => pencil::tapered(&paths, w, tp, t),
                _ => stroke::stroke(&paths, &StrokeStyle { width: w, join, cap, miter_limit: 4.0, tol: t }),
            };
            // Lines are drawn where their points are.
            let mut p = new_part(r);
            p.spine = Some(Rc::new(Spine { paths, width: w, taper }));
            p.style.fill = Some(Paint::solid(INK));
            if let Some(q) = a.point(None, "at")? {
                p.transform(&Affine::translate(q.x, q.y));
            }
            done(p)
        })(),
        "text" => text(it, a),
        "image" => image(it, a),
        "union" => (|| {
            let v = a.req(Some(0), "parts")?;
            let mut ps = Vec::new();
            v.parts(&mut ps);
            if ps.is_empty() {
                return Err("union: needs a list of parts".into());
            }
            let all: Vec<Contour> = ps.iter().flat_map(|p| p.region.contours.iter().cloned()).collect();
            let mut out = (*ps[0]).clone();
            out.region = union_all(&all);
            out.src = None;
            for q in &ps[1..] {
                out.join_extras(q, &[Affine::ID])?;
            }
            done(out)
        })(),
        "empty" => done(new_part(Region::empty())),
        // An outline round a whole character: one part under the others, their silhouettes
        // together grown by w. It comes back first in the list, so it is drawn first, and it takes
        // the lowest z among them.
        "backing" => (|| {
            let v = a.req(Some(0), "parts")?;
            let mut ps = Vec::new();
            v.parts(&mut ps);
            if ps.is_empty() {
                return Err("backing: works on a part or a list of parts (write [head, body] | backing(\"black\"))".into());
            }
            let paint = to_paint(&a.req(Some(1), "color")?)?;
            let w = a.num_or(Some(2), "w", 1.0)?;
            if !(w > 0.0) {
                return Err(format!("backing: w= is how far it reaches past the parts, more than 0, not {}", fmt_num(w)));
            }
            let mut all: Vec<Contour> = Vec::new();
            for p in &ps {
                all.extend(p.region.contours.iter().cloned());
                if let Some(s) = crate::render::stroke_region(p, t) {
                    all.extend(s.contours);
                }
            }
            // Pixel art: the shape moved a whole pixel each way (and w pixels in all at most), so
            // the outline takes the pixels beside the shape and not those across its corners, as
            // pixel artists draw it, on the grid or off it.
            let region = match it.scene.settings.pixel {
                // Up to 6 pixels out (85 copies); past that, grown, as outside pixel art.
                Some(cell) if w / cell < 6.5 => {
                    let n = ((w / cell).round() as i32).max(1);
                    let mut moved = Vec::new();
                    for dx in -n..=n {
                        for dy in -n..=n {
                            if dx.abs() + dy.abs() <= n {
                                let (mx, my) = (dx as f64 * cell, dy as f64 * cell);
                                moved.extend(all.iter().map(|c| c.iter().map(|q| crate::geom::v2(q.x + mx, q.y + my)).collect::<Contour>()));
                            }
                        }
                    }
                    union_all(&moved)
                }
                _ => stroke::offset(&union_all(&all), w, Join::Round, t),
            };
            let mut out = new_part(region);
            out.style.fill = Some(paint);
            out.style.z = ps.iter().map(|p| p.style.z).fold(f64::INFINITY, f64::min);
            let mut list = vec![Value::Part(Rc::new(out))];
            match v {
                Value::List(items) => list.extend(items.iter().cloned()),
                other => list.push(other),
            }
            Ok(Value::List(Rc::new(list)))
        })(),

        // ---- booleans ----
        "add" | "cut" | "intersect" | "xor" | "clip" => (|| {
            let p = part0(a)?;
            let n = a.npos();
            let mut tools = Vec::new();
            for i in 1..n {
                a.req(Some(i), "other")?.parts(&mut tools);
            }
            if tools.is_empty() {
                return Err(format!("{}: needs a part to {} (write part | {}(other))", a.f, if name == "cut" { "cut away" } else { "combine with" }, a.f));
            }
            let at = match a.get(None, "at")? {
                None => None,
                Some(v) => match (v.as_point(), v.as_points()) {
                    (Some(q), _) => Some(vec![q]),
                    (None, Some(qs)) => Some(qs),
                    _ => return Err(format!("{}: at= must be a point or a list of points", a.f)),
                },
            };
            let op = if name == "clip" { "intersect" } else { name };
            boolean(it, op, &p, &tools, at.as_deref())
        })(),

        // ---- placement ----
        "move" => (|| {
            let mut p = (*part0(a)?).clone();
            let d = match a.get(Some(1), "dx")? {
                Some(v) if v.as_point().is_some() => v.as_point().unwrap_or_default(),
                Some(v) => {
                    let dx = v.num().ok_or_else(|| format!("move: dx must be a number, not a {}", v.kind()))?;
                    v2(dx, a.num_or(Some(2), "dy", 0.0)?)
                }
                None => v2(0.0, a.num_or(Some(2), "dy", 0.0)?),
            };
            p.transform(&Affine::translate(d.x, d.y));
            done(p)
        })(),
        "place" => (|| {
            let mut p = (*part0(a)?).clone();
            let q = match a.get(Some(1), "x")? {
                Some(v) if v.as_point().is_some() => v.as_point().unwrap_or_default(),
                Some(v) => {
                    let x = v.num().ok_or_else(|| format!("place: x must be a number, not a {}", v.kind()))?;
                    v2(x, a.req_num(Some(2), "y")?)
                }
                None => return Err("place: missing the point to place the part at: place(x, y)".into()),
            };
            let anchor = a.word(None, "anchor", ANCHORS, "center")?;
            let b = p.region.bbox();
            if b.is_empty() {
                return Err("place: the part is empty".into());
            }
            let from = anchor_point(&b, &anchor);
            p.transform(&Affine::translate(q.x - from.x, q.y - from.y));
            done(p)
        })(),
        "align" => (|| {
            let mut p = (*part0(a)?).clone();
            let b = p.region.bbox();
            if b.is_empty() {
                return Err("align: the part is empty".into());
            }
            let mut d = v2(0.0, 0.0);
            let l = a.num(None, "left")?;
            let r = a.num(None, "right")?;
            let cx = a.num(None, "cx")?;
            let tp = a.num(None, "top")?;
            let bt = a.num(None, "bottom")?;
            let cy = a.num(None, "cy")?;
            if [l, r, cx].iter().filter(|x| x.is_some()).count() > 1 || [tp, bt, cy].iter().filter(|x| x.is_some()).count() > 1 {
                return Err("align: give at most one of left/right/cx and one of top/bottom/cy".into());
            }
            if l.is_none() && r.is_none() && cx.is_none() && tp.is_none() && bt.is_none() && cy.is_none() {
                return Err("align: give an edge, e.g. align(bottom=500) or align(left=20, top=20)".into());
            }
            if let Some(x) = l {
                d.x = x - b.min.x;
            }
            if let Some(x) = r {
                d.x = x - b.max.x;
            }
            if let Some(x) = cx {
                d.x = x - b.center().x;
            }
            if let Some(y) = tp {
                d.y = y - b.min.y;
            }
            if let Some(y) = bt {
                d.y = y - b.max.y;
            }
            if let Some(y) = cy {
                d.y = y - b.center().y;
            }
            p.transform(&Affine::translate(d.x, d.y));
            done(p)
        })(),
        "on" => (|| {
            let mut p = (*part0(a)?).clone();
            let base = match a.req(Some(1), "base")? {
                Value::Part(q) => q,
                v => return Err(format!("on: base must be a part, not a {}", v.kind())),
            };
            let gap = a.num_or(None, "gap", 0.0)?;
            let center = a.bool_or(None, "center", false)?;
            let (b, bb) = (p.region.bbox(), base.region.bbox());
            if b.is_empty() || bb.is_empty() {
                return Err("on: a part is empty".into());
            }
            let dx = if center { bb.center().x - b.center().x } else { 0.0 };
            p.transform(&Affine::translate(dx, bb.min.y - gap - b.max.y));
            done(p)
        })(),
        "rot" | "scale" | "skew" | "flip" => (|| {
            let mut p = (*part0(a)?).clone();
            let m = match name {
                "rot" => Affine::rotate(a.req_num(Some(1), "deg")?),
                "scale" => {
                    let s = a.req_num(Some(1), "s")?;
                    let sy = a.num(Some(2), "sy")?.unwrap_or(s);
                    if s == 0.0 || sy == 0.0 {
                        return Err("scale: a factor of 0 flattens the part to nothing".into());
                    }
                    Affine::scale(s, sy)
                }
                "skew" => {
                    let ax = a.req_num(Some(1), "ax")?;
                    let ay = a.num_or(Some(2), "ay", 0.0)?;
                    if ax.abs() >= 89.0 || ay.abs() >= 89.0 {
                        return Err("skew: angles must be between -89 and 89 degrees".into());
                    }
                    Affine::skew(ax, ay)
                }
                _ => {
                    if axis_word(a, Some(1), "x")? == 'x' {
                        Affine::scale(-1.0, 1.0)
                    } else {
                        Affine::scale(1.0, -1.0)
                    }
                }
            };
            let origin = match a.point(None, "origin")? {
                Some(o) => o,
                None => {
                    let b = p.region.bbox();
                    if b.is_empty() {
                        v2(0.0, 0.0)
                    } else {
                        b.center()
                    }
                }
            };
            p.transform(&m.about(origin));
            done(p)
        })(),
        "mirror" => (|| {
            let p = part0(a)?;
            let ax = axis_word(a, Some(1), "x")?;
            let at = a.num_or(None, "at", 0.0)?;
            let m = if ax == 'x' { Affine::scale(-1.0, 1.0).about(v2(at, 0.0)) } else { Affine::scale(1.0, -1.0).about(v2(0.0, at)) };
            let mut out = (*p).clone();
            out.region = p.region.union(&p.region.transform(&m));
            with_copies(&mut out, &p, vec![Affine::ID, m])?;
            done(out)
        })(),
        "array" => (|| {
            let p = part0(a)?;
            let n = count(a, 1, "n")?;
            let d = match a.get(Some(2), "dx")? {
                Some(v) if v.as_point().is_some() => v.as_point().unwrap_or_default(),
                Some(v) => v2(v.num().ok_or("array: dx must be a number")?, a.num_or(Some(3), "dy", 0.0)?),
                None => v2(0.0, a.num_or(Some(3), "dy", 0.0)?),
            };
            let pts: Vec<V2> = (0..n).map(|i| d * i as f64).collect();
            Ok(Value::Part(Rc::new(copies(it, &p, &pts)?)))
        })(),
        "grid" => (|| {
            let p = part0(a)?;
            let nx = count(a, 1, "nx")?;
            let ny = count(a, 2, "ny")?;
            let dx = a.req_num(Some(3), "dx")?;
            let dy = a.num(Some(4), "dy")?.unwrap_or(dx);
            if nx * ny > 100_000 {
                return Err("grid: at most 100000 copies".into());
            }
            let pts: Vec<V2> = (0..ny).flat_map(|j| (0..nx).map(move |i| v2(dx * i as f64, dy * j as f64))).collect();
            Ok(Value::Part(Rc::new(copies(it, &p, &pts)?)))
        })(),
        "around" => (|| {
            let p = part0(a)?;
            let n = count(a, 1, "n")?;
            let c = a.point(None, "center")?.unwrap_or(v2(0.0, 0.0));
            let sweep = a.num_or(None, "angle", 360.0)?;
            let step = if (sweep.abs() - 360.0).abs() < 1e-9 || n == 1 { sweep / n as f64 } else { sweep / (n - 1) as f64 };
            p.copies_fit(n)?;
            let mut all = Vec::new();
            for i in 0..n {
                all.extend(p.region.transform(&Affine::rotate(step * i as f64).about(c)).contours);
            }
            let mut out = (*p).clone();
            out.region = union_all(&all);
            with_copies(&mut out, &p, (0..n).map(|i| Affine::rotate(step * i as f64).about(c)).collect())?;
            done(out)
        })(),

        // ---- reshaping ----
        "offset" => (|| {
            let p = part0(a)?;
            let d = a.req_num(Some(1), "d")?;
            let join = join_word(a, "round")?;
            let mut out = (*p).clone();
            out.reshape(stroke::offset(&p.region, d, join, t));
            if out.region.is_empty() && !p.region.is_empty() {
                it.warn(format!("offset({}) leaves nothing: the part is thinner than {}", fmt_num(d), fmt_num(-2.0 * d)));
            }
            done(out)
        })(),
        "round" | "round_corners" => {
            // round(x) on a number is arithmetic.
            match a.pos.first() {
                Some(Value::Part(_)) => (|| {
                    let p = part0(a)?;
                    let r = a.req_num(Some(1), "r")?.abs();
                    let which = a.word(None, "corners", &["all", "convex", "concave"], "all")?;
                    let mut reg = p.region.clone();
                    if which != "concave" {
                        reg = stroke::offset(&reg, -r, Join::Round, t);
                        reg = stroke::offset(&reg, r, Join::Round, t);
                    }
                    if which != "convex" {
                        reg = stroke::offset(&reg, r, Join::Round, t);
                        reg = stroke::offset(&reg, -r, Join::Round, t);
                    }
                    if reg.is_empty() && !p.region.is_empty() {
                        it.warn(format!("round({}) leaves nothing: the part is thinner than {}", fmt_num(r), fmt_num(2.0 * r)));
                    }
                    let mut out = (*p).clone();
                    out.reshape(reg);
                    done(out)
                })(),
                _ if name == "round" => return None,
                _ => Err("round_corners: works on a part".into()),
            }
        }
        "outline" => (|| {
            let p = part0(a)?;
            let w = positive_size!(a, "w", a.req_num(Some(1), "w")?)?;
            let align = match a.word(None, "align", &["center", "inside", "outside"], "center")?.as_str() {
                "inside" => -1.0,
                "outside" => 1.0,
                _ => 0.0,
            };
            let join = join_word(a, "round")?;
            let mut out = (*p).clone();
            out.reshape(stroke::outline(&p.region, w, align, join, t));
            done(out)
        })(),
        "smooth" => (|| {
            let p = part0(a)?;
            let n = a.num_or(Some(1), "passes", 2.0)?.clamp(1.0, 6.0) as usize;
            let mut out = (*p).clone();
            out.reshape(warp::chaikin(&p.region, n));
            done(out)
        })(),
        "wobble" => (|| {
            let p = part0(a)?;
            let amp = a.num_or(Some(1), "amp", 2.0)?;
            let scale = a.num_or(None, "scale", 30.0)?;
            let seed = a.num_or(None, "seed", 0.0)?;
            let mut out = (*p).clone();
            out.reshape(warp::wobble(&p.region, amp, scale, seed, t));
            done(out)
        })(),
        "wave" => (|| {
            let p = part0(a)?;
            let amp = a.req_num(Some(1), "amp")?;
            let len = positive_size!(a, "len", a.req_num(Some(2), "len")?)?;
            let ax = axis_word(a, None, "y")?;
            let phase = a.num_or(None, "phase", 0.0)?;
            let mut out = (*p).clone();
            out.reshape(warp::wave(&p.region, amp, len, phase, ax, t));
            done(out)
        })(),
        "bend" => (|| {
            let p = part0(a)?;
            let ang = a.req_num(Some(1), "angle")?;
            if ang.abs() > 359.0 {
                return Err("bend: angle must be between -359 and 359".into());
            }
            let ax = axis_word(a, None, "x")?;
            let mut out = (*p).clone();
            out.reshape(warp::bend(&p.region, ang, ax, t));
            done(out)
        })(),
        "taper" => (|| {
            let p = part0(a)?;
            let f = a.req_num(Some(1), "factor")?;
            let ax = axis_word(a, None, "y")?;
            let mut out = (*p).clone();
            out.reshape(warp::taper(&p.region, f, ax, t));
            done(out)
        })(),
        "twist" => (|| {
            let p = part0(a)?;
            let ang = a.req_num(Some(1), "angle")?;
            let mut out = (*p).clone();
            out.reshape(warp::twist(&p.region, ang, t));
            done(out)
        })(),
        "hull" => (|| {
            let p = part0(a)?;
            let pts: Vec<V2> = p.region.contours.iter().flatten().copied().collect();
            let mut out = (*p).clone();
            out.reshape(Region::new(vec![convex_hull(pts)]));
            done(out)
        })(),

        // ---- pencil ----
        "pencil" => (|| {
            let mut p = (*part0(a)?).clone();
            let spine = p.spine.clone();
            let w = match a.num(None, "w")? {
                Some(w) => positive_size!(a, "w", w)?,
                None => spine.as_ref().map(|s| s.width).unwrap_or(1.5),
            };
            let given = taper_arg(a)?.or(spine.as_ref().and_then(|s| s.taper));
            let taper = given.unwrap_or((0.3, 0.3));
            // The default thins each end over at most six widths, so a long line keeps its
            // weight; a taper you give is used as given.
            let taper_max = if given.is_none() { Some((6.0 * w).max(6.0)) } else { None };
            // A drawn line is steady: by default it strays a fraction of a unit, so a long curve
            // stays smooth up close (wobble= roughens it on purpose).
            let wobble = a.num_or(None, "wobble", (0.08 * w).clamp(0.1, 0.5))?;
            if !(0.0..=1000.0).contains(&wobble) {
                return Err(format!("pencil: wobble= is how far the line strays, from 0 to 1000 canvas units, not {}", fmt_num(wobble)));
            }
            let tone = a.num_or(None, "tone", 0.85)?;
            if !(0.0..=1.0).contains(&tone) {
                return Err(format!("pencil: tone= is from 0 (light) to 1 (dark), not {}", fmt_num(tone)));
            }
            let grain = a.num_or(None, "grain", 0.5)?;
            if !(0.0..=1.0).contains(&grain) {
                return Err(format!("pencil: grain= is from 0 (smooth) to 1 (the paper's tooth shows most), not {}", fmt_num(grain)));
            }
            let passes = a.num_or(None, "passes", 1.0)?;
            if !(1.0..=8.0).contains(&passes) || passes != passes.trunc() {
                return Err(format!("pencil: passes= is a whole number from 1 to 8, not {}", fmt_num(passes)));
            }
            let seed = a.num_or(None, "seed", 0.0)?;
            // Along the line's own centreline, or round the outline of any other part.
            let paths: Vec<(Vec<V2>, bool)> = match &spine {
                Some(s) => s.paths.clone(),
                None => p.region.contours.iter().map(|c| (c.clone(), true)).collect(),
            };
            if paths.len() * passes as usize > MAX_MARKS {
                return Err(format!("pencil: {} strokes ({} paths x {} passes); at most {}: draw fewer lines or pencil them in groups", paths.len() * passes as usize, paths.len(), passes, MAX_MARKS));
            }
            let o = PencilOpts { width: w, taper, taper_max, wobble, tone, seed: (seed * 1000.0) as i64 as u64, passes: passes as usize };
            let marks = pencil::pencil_marks(&paths, &o);
            if marks.is_empty() {
                it.warn("pencil: the part is empty: nothing to draw");
            }
            if p.sketch.is_some() && spine.is_none() {
                it.warn("pencil: the part's hatching is replaced by its outline; draw the outline as a part of its own");
            }
            p.region = pencil::marks_region(&marks, t);
            if spine.is_none() {
                p.spine = Some(Rc::new(Spine { paths, width: w, taper: None }));
            }
            p.sketch = Some(Rc::new(Sketch { marks, grain, clip: false }));
            graphite_fill(&mut p);
            done(p)
        })(),
        "hatch" => (|| {
            let mut p = (*part0(a)?).clone();
            let angle = a.num_or(Some(1), "angle", 45.0)?;
            let tone = tone_arg(a, 0.5)?;
            let fade = a.num_or(None, "fade", 90.0)?;
            let cross = match a.get(None, "cross")? {
                None | Some(Value::Bool(false)) => None,
                Some(Value::Bool(true)) => Some(90.0),
                Some(Value::Num(d)) if d.is_finite() => Some(d),
                Some(v) => return Err(format!("hatch: cross= is true (a second layer at right angles) or the angle between the layers in degrees, not {}", v.show())),
            };
            let w = positive_size!(a, "w", a.num_or(None, "w", 1.0)?)?;
            let gap = match a.num(None, "gap")? {
                Some(g) => Some(positive_size!(a, "gap", g)?),
                None => None,
            };
            let len = match a.num(None, "len")? {
                Some(l) => Some(positive_size!(a, "len", l)?),
                None => None,
            };
            let grain = a.num_or(None, "grain", 0.5)?;
            if !(0.0..=1.0).contains(&grain) {
                return Err(format!("hatch: grain= is from 0 (smooth) to 1 (the paper's tooth shows most), not {}", fmt_num(grain)));
            }
            let seed = a.num_or(None, "seed", 0.0)?;
            if !angle.is_finite() || !fade.is_finite() {
                return Err("hatch: angle= and fade= are directions in degrees".into());
            }
            if p.region.is_empty() {
                it.warn("hatch: the part is empty: nothing to shade");
            }
            if p.sketch.as_ref().is_some_and(|s| !s.clip) {
                it.warn("hatch: this shades a pencil line's own strokes; hatch the shape as a part of its own (before pencil())");
            }
            let along = match a.get(None, "along")? {
                None => None,
                Some(v) => match corner_points("hatch", &v)? {
                    Some((pts, corners)) if pts.len() >= 2 => Some(spline_corners(&pts, &corners, 8, false)),
                    _ => return Err("hatch: along= is a list of at least two points [(x, y), ...]: the line the strokes follow, such as the flow of a lock of hair".into()),
                },
            };
            if along.is_some() && cross.is_some() {
                return Err("hatch: cross= does not go with along=; hatch again with another along= for a second layer".into());
            }
            // Rows of strokes stop short of the outline by their own amounts: a ragged end.
            let fray = a.num_or(None, "fray", 6.0)?;
            if !(0.0..=500.0).contains(&fray) {
                return Err(format!("hatch: fray= is how far short of the outline the rows may stop, from 0 (flush) to 500 canvas units, not {}", fmt_num(fray)));
            }
            let o = HatchOpts { angle, tone, fade, cross, width: w, gap, len, seed: (seed * 1000.0) as i64 as u64, fray };
            let marks = match &along {
                Some(gd) => pencil::hatch_along(&p.region, &o, gd),
                None => pencil::hatch_marks(&p.region, &o),
            }
            .map_err(|e| format!("hatch: {}", e))?;
            // A second hatch() on the same part adds a layer.
            match &mut p.sketch {
                Some(s) if s.clip => {
                    if s.marks.len() + marks.len() > MAX_MARKS {
                        return Err(format!("hatch: the part would hold {} strokes; at most {}: raise gap= or len=, or lower tone=", s.marks.len() + marks.len(), MAX_MARKS));
                    }
                    Rc::make_mut(s).marks.extend(marks);
                }
                _ => p.sketch = Some(Rc::new(Sketch { marks, grain, clip: true })),
            }
            p.spine = None;
            graphite_fill(&mut p);
            done(p)
        })(),

        // ---- look ----
        "fill" => (|| {
            let mut p = (*part0(a)?).clone();
            let v = a.req(Some(1), "paint")?;
            let mut paint = match &v {
                Value::Str(s) if &**s == "none" => {
                    p.style.fill = None;
                    a.get(None, "pattern")?;
                    return done(p);
                }
                _ => to_paint(&v)?,
            };
            p.style.fray = 0.0;
            if let Some(kind) = a.str_opt(None, "pattern")? {
                let k = PatternKind::ALL.iter().find(|(n, _)| **n == *kind).map(|(_, k)| *k).ok_or_else(|| {
                    let names: Vec<&str> = PatternKind::ALL.iter().map(|(n, _)| *n).collect();
                    let hint = super::value::closest(&kind, names.iter().copied()).map(|h| format!("; did you mean \"{}\"?", h)).unwrap_or_default();
                    format!("fill: no pattern \"{}\"{} (have: {})", kind, hint, names.join(" "))
                })?;
                // Graphite patterns: paper (clear) as the second paint, a pencil-sized scale and
                // ragged ends.
                let streak = matches!(k, PatternKind::Streak | PatternKind::Smudge);
                let c2 = match a.get(None, "color2")? {
                    Some(v) => to_paint(&v)?,
                    // Pencil streaks: the paper shows between them.
                    None if streak => Paint::solid(crate::color::CLEAR),
                    None => {
                        let c = paint.average();
                        let (h, s, l) = c.to_hsl();
                        Paint::solid(crate::color::Rgba::from_hsl(h, s, if l > 0.5 { l - 0.25 } else { l + 0.25 }, c.a))
                    }
                };
                let scale = positive_size!(a, "scale", a.num_or(None, "scale", if streak { 3.0 } else { 20.0 })?)?;
                let angle = a.num_or(None, "angle", 0.0)?;
                let seed = a.num_or(None, "seed", 0.0)?;
                let amount = a.num_or(None, "amount", 1.0)?.clamp(0.0, 1.0);
                // Streaks end raggedly where the outline cuts across them, as pencil strokes do.
                let fray = a.num_or(None, "fray", if streak { 4.0 * scale } else { 0.0 })?;
                if !(0.0..=500.0).contains(&fray) {
                    return Err(format!("fill: fray= is how far in the streaks may stop, from 0 (a clean cut) to 500 canvas units, not {}", fmt_num(fray)));
                }
                if fray > 0.0 && !streak {
                    it.warn("fill: fray= frays the ends of streaks; only pattern=\"streak\" has them, so it is ignored");
                }
                p.style.fray = if streak { fray } else { 0.0 };
                paint = Paint {
                    kind: PaintKind::Pattern { kind: k, a: Box::new(paint), b: Box::new(c2), scale, angle, seed: (seed * 1000.0) as i64 as u64, amount },
                    inv: Affine::ID,
                    space: Space::Srgb,
                    relative: false,
                };
            }
            if let Some(o) = a.num(None, "opacity")? {
                p.style.opacity = o.clamp(0.0, 1.0);
            }
            resolve_relative(&mut paint, &p.region.bbox());
            p.style.fill = Some(paint);
            done(p)
        })(),
        "stroke" => (|| {
            let mut p = (*part0(a)?).clone();
            let v = a.get(Some(1), "paint")?.unwrap_or(Value::Str("#222222".into()));
            if let Value::Str(s) = &v {
                if &**s == "none" {
                    p.style.stroke = None;
                    return done(p);
                }
            }
            let mut paint = to_paint(&v)?;
            resolve_relative(&mut paint, &p.region.bbox());
            let w = positive_size!(a, "w", a.num(Some(2), "w")?.unwrap_or(2.0))?;
            let join = join_word(a, "round")?;
            let cap = cap_word(a, "round")?;
            let align = match a.word(None, "align", &["center", "inside", "outside"], "center")?.as_str() {
                "inside" => -1.0,
                "outside" => 1.0,
                _ => 0.0,
            };
            let dash = match a.get(None, "dash")? {
                None => Vec::new(),
                Some(Value::List(l)) => l.iter().map(|v| v.num().filter(|x| *x >= 0.0).ok_or("stroke: dash= is a list of lengths, e.g. [8, 4]")).collect::<Result<Vec<f64>, _>>()?,
                Some(Value::Num(n)) => vec![n, n],
                Some(_) => return Err("stroke: dash= is a list of lengths, e.g. [8, 4]".into()),
            };
            p.style.stroke = Some(StrokeSpec { paint, width: w, join, cap, dash, align });
            done(p)
        })(),
        "opacity" => (|| {
            let mut p = (*part0(a)?).clone();
            p.style.opacity = a.req_num(Some(1), "a")?.clamp(0.0, 1.0);
            done(p)
        })(),
        "blend" => (|| {
            let mut p = (*part0(a)?).clone();
            let names: Vec<&str> = Blend::ALL.iter().map(|(n, _)| *n).collect();
            let w = a.word(Some(1), "mode", &names, "normal")?;
            p.style.blend = Blend::ALL.iter().find(|(n, _)| *n == w).map(|(_, b)| *b).unwrap_or(Blend::Normal);
            done(p)
        })(),
        "shadow" | "glow" | "inner" => (|| {
            let mut p = (*part0(a)?).clone();
            let glow = name == "glow";
            let (ddx, ddy, dblur) = match name {
                "glow" => (0.0, 0.0, 12.0),
                "inner" => (0.0, 3.0, 6.0),
                _ => (4.0, 6.0, 10.0),
            };
            let dx = a.num_or(None, "dx", ddx)?;
            let dy = a.num_or(None, "dy", ddy)?;
            let blur = a.num_or(if glow { Some(1) } else { None }, "blur", dblur)?.max(0.0);
            let spread = a.num_or(None, "spread", 0.0)?;
            let default_color = if glow { p.style.fill.as_ref().map(|f| f.average()).unwrap_or(color::WHITE) } else { color::rgba(0.0, 0.0, 0.0, 0.35) };
            let mut c = match a.get(if glow { Some(2) } else { Some(1) }, "color")? {
                Some(v) => to_color(&v)?,
                None => default_color,
            };
            if let Some(o) = a.num(None, "opacity")? {
                c.a = o.clamp(0.0, 1.0);
            }
            let s = Shadow { offset: v2(dx, dy), blur, spread, color: c };
            match name {
                "glow" => p.style.glow = Some(s),
                "inner" => p.style.inner = Some(s),
                _ => {
                    if p.style.shadows.len() >= 4 {
                        return Err("shadow: at most 4 shadows on one part".into());
                    }
                    p.style.shadows.push(s)
                }
            }
            done(p)
        })(),
        "blur" => (|| {
            let mut p = (*part0(a)?).clone();
            p.style.blur = a.req_num(Some(1), "r")?.clamp(0.0, 500.0);
            done(p)
        })(),
        "feather" => (|| {
            let mut p = (*part0(a)?).clone();
            p.style.feather = a.req_num(Some(1), "r")?.clamp(0.0, 500.0);
            if p.sketch.as_ref().is_some_and(|s| !s.clip) {
                it.warn("feather softens the edge of an area (a fill or a hatch); a pencil line has no area to soften, so it is left as it is");
            }
            done(p)
        })(),
        "bevel" => (|| {
            let mut p = (*part0(a)?).clone();
            let w = positive_size!(a, "w", a.num_or(Some(1), "w", 6.0)?)?;
            let depth = a.num_or(None, "depth", 1.0)?.clamp(0.0, 4.0);
            let angle = a.num_or(None, "angle", -135.0)?;
            p.style.bevel = Some(Bevel { width: w, depth, angle });
            done(p)
        })(),
        "grain" => (|| {
            let mut p = (*part0(a)?).clone();
            p.style.grain = a.num_or(Some(1), "amount", 0.1)?.clamp(0.0, 1.0);
            done(p)
        })(),
        "z" => (|| {
            let mut p = (*part0(a)?).clone();
            p.style.z = a.req_num(Some(1), "z")?;
            done(p)
        })(),
        "cast" | "unlit" => (|| {
            let mut p = (*part0(a)?).clone();
            let on = a.bool_or(Some(1), "on", true)?;
            if name == "cast" {
                p.style.cast = on;
            } else {
                p.style.unlit = on;
            }
            done(p)
        })(),
        _ => return None,
    })
}

fn count(a: &mut Args, idx: usize, name: &'static str) -> Result<usize, String> {
    let n = a.req_num(Some(idx), name)?;
    if !(1.0..=10_000.0).contains(&n) || n != n.trunc() {
        return Err(format!("{}: {} must be a whole number from 1 to 10000, not {}", a.f, name, fmt_num(n)));
    }
    Ok(n as usize)
}

fn fill_rule(a: &mut Args) -> Result<FillRule, String> {
    Ok(if a.word(None, "rule", &["nonzero", "evenodd"], "nonzero")? == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero })
}

fn convex_hull(mut pts: Vec<V2>) -> Contour {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<V2> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && (lower[lower.len() - 1] - lower[lower.len() - 2]).cross(p - lower[lower.len() - 2]) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<V2> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && (upper[upper.len() - 1] - upper[upper.len() - 2]).cross(p - upper[upper.len() - 2]) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// add / cut / intersect / xor, with the checks an agent needs: a cut that misses, an intersect
/// that leaves nothing, a near miss that looks joined, and a cutter that is also drawn.
pub fn boolean(it: &mut Interp, op: &str, a: &Rc<Part>, tools: &[Rc<Part>], at: Option<&[V2]>) -> Result<Value, String> {
    let mut tool_contours: Vec<Contour> = Vec::new();
    for tp in tools {
        if let Some(src) = &tp.src {
            if !src.starts_with('_') && (op == "cut" || op == "intersect") {
                it.warn(format!("'{}' is drawn and also used to {} another part; if it is only a cutter, name it _{}", src, op, src));
            }
        }
        match at {
            None => tool_contours.extend(tp.region.contours.iter().cloned()),
            Some(pts) => {
                for p in pts {
                    tool_contours.extend(tp.region.translate(*p).contours);
                }
            }
        }
    }
    // Several tools (or copies) are united first, so overlapping cutters cut cleanly.
    let tool = if tools.len() == 1 && at.is_none_or(|p| p.len() == 1) { Region::new(tool_contours) } else { union_all(&tool_contours) };
    let reg = match op {
        "add" => a.region.union(&tool),
        "cut" => a.region.difference(&tool),
        "intersect" => a.region.intersection(&tool),
        _ => a.region.xor(&tool),
    };
    let (a0, a1) = (a.region.area(), reg.area());
    let eps = 1e-9 * a0.abs().max(1.0);
    match op {
        "cut" if (a0 - a1).abs() <= eps && !tool.is_empty() => {
            let (bp, bt) = (a.region.bbox(), tool.bbox());
            it.warn(format!(
                "cut removed nothing: the cutter {}..{} misses the part {}..{}",
                super::value::fmt_pt(bt.min),
                super::value::fmt_pt(bt.max),
                super::value::fmt_pt(bp.min),
                super::value::fmt_pt(bp.max)
            ));
        }
        "intersect" if reg.is_empty() && !a.region.is_empty() => it.warn("intersect leaves nothing: the parts do not overlap"),
        "add" => {
            let (p0, _) = measure::pieces_and_holes(&a.region);
            let (p1, _) = measure::pieces_and_holes(&reg);
            if p1 > p0.max(1) && !tool.is_empty() {
                let lim = 2.0;
                if let Some(g) = measure::boundary_gap(&a.region, &tool, lim) {
                    if g > 0.0 {
                        it.warn(format!("add: the parts almost touch (gap {}) but stay apart; overlap them or move one", fmt_num(g)));
                    }
                }
            }
        }
        _ => {}
    }
    let mut out = (**a).clone();
    out.reshape(reg);
    out.src = None;
    if op == "add" {
        // A pencil part draws only its strokes, and a plain part only its fill: mixing them in
        // one add would silently lose the other kind.
        if a.sketch.is_some() && tools.iter().any(|tp| tp.sketch.is_none() && !tp.region.is_empty()) {
            it.warn("add: a pencil part draws only its pencil strokes, so the plain shape added to it will not show; draw that shape as a part of its own");
        } else if a.sketch.is_none() && tools.iter().any(|tp| tp.sketch.is_some()) {
            it.warn("add: the added part's pencil strokes are lost (this part is plain, so only its fill shows); draw the pencil part as a part of its own");
        } else if at.is_some() && tools.iter().any(|tp| tp.sketch.is_some()) {
            it.warn("add(at=) copies only the shape of a pencil part, not its strokes; pencil the copies as their own part");
        }
        // Pencil marks of added pencil parts come along.
        for tp in tools.iter().filter(|_| at.is_none()) {
            if let (Some(s), Some(ts)) = (&mut out.sketch, &tp.sketch) {
                if s.marks.len() + ts.marks.len() > MAX_MARKS {
                    return Err(format!("add: the part would hold {} pencil marks; at most {}", s.marks.len() + ts.marks.len(), MAX_MARKS));
                }
                Rc::make_mut(s).marks.extend(ts.marks.iter().cloned());
            }
        }
        for tp in tools {
            if let (Some(fa), Some(fb)) = (&a.style.fill, &tp.style.fill) {
                if fa.average() != fb.average() && tp.style.fill.as_ref().map(|f| f.average()) != Some(crate::scene::DEFAULT_FILL) {
                    it.warn("add keeps the first part's fill; the added part's fill is lost (keep differently coloured pieces as separate parts)");
                    break;
                }
            }
        }
    }
    Ok(Value::Part(Rc::new(out)))
}

fn text(it: &mut Interp, a: &mut Args) -> Result<Value, String> {
    use crate::font::{self, Align, LayoutOpts};
    let s = match a.req(Some(0), "text")? {
        Value::Str(s) => s.to_string(),
        v => v.show(),
    };
    let size = positive_size!(a, "size", a.num_or(Some(1), "size", 40.0)?)?;
    let font_name = a.str_opt(None, "font")?.map(|s| s.to_string()).unwrap_or_else(|| "plume".into());
    let align = match a.word(None, "align", &["center", "left", "right"], "center")?.as_str() {
        "left" => Align::Left,
        "right" => Align::Right,
        _ => Align::Center,
    };
    let width = a.num(None, "width")?;
    let tracking = a.num_or(None, "tracking", 0.0)?;
    let line_height = a.num_or(None, "line_height", 1.2)?;
    let builtin = font_name == "plume";
    let weight = a.num_or(None, "weight", if builtin { 0.1 } else { 0.0 })?;
    let opts = LayoutOpts { size, tracking, line_height, align, max_width: width, tolerance: it.opts.tol };
    let shape = if builtin {
        font::builtin::layout(&s, &opts)
    } else {
        let f = load_font(it, &font_name)?;
        f.layout(&s, &opts)
    };
    if !shape.missing.is_empty() {
        let m: String = shape.missing.iter().take(8).collect();
        it.warn(format!("text: the font has no glyph for {:?}; they show as boxes", m));
    }
    let contours: Vec<Vec<V2>> = shape.contours.iter().map(|c| c.iter().map(|p| v2(p[0], p[1])).collect()).collect();
    let mut region = normalize(&contours, FillRule::NonZero);
    let mut spine = None;
    if !shape.strokes.is_empty() {
        let w = (weight * size).max(size * 0.01);
        let paths: Vec<(Vec<V2>, bool)> = shape.strokes.iter().map(|s| (s.iter().map(|p| v2(p[0], p[1])).collect(), false)).collect();
        let st = StrokeStyle { width: w, join: Join::Round, cap: Cap::Round, miter_limit: 4.0, tol: it.opts.tol };
        let r = stroke::stroke(&paths, &st);
        if region.is_empty() {
            // The built-in font is strokes: pencil() can write along them.
            spine = Some(Rc::new(Spine { paths, width: w, taper: None }));
        }
        region = if region.is_empty() { r } else { region.union(&r) };
    } else if weight > 0.0 {
        region = stroke::offset(&region, weight * size / 2.0, Join::Round, it.opts.tol);
    }
    if let Some(w) = width {
        if shape.width > w + 1e-6 {
            it.warn(format!("text: a word is wider ({}) than width={}; the line overflows", fmt_num(shape.width), fmt_num(w)));
        }
    }
    // Centre the layout box (not the ink) on the origin so lines of text align predictably.
    let lines = shape.lines.max(1) as f64;
    let top = -shape.ascent;
    let bottom = (lines - 1.0) * shape.line_height + shape.descent;
    let (x0, x1) = match align {
        Align::Left => (0.0, shape.width),
        Align::Right => (-shape.width, 0.0),
        Align::Center => (-shape.width / 2.0, shape.width / 2.0),
    };
    let c = v2((x0 + x1) / 2.0, (top + bottom) / 2.0);
    let mut part = Part::new(region);
    part.spine = spine;
    part.transform(&Affine::translate(-c.x, -c.y));
    part.text = Some(TextInfo { text: s, size });
    part.style.fill = Some(Paint::solid(INK));
    // anchor= uses the layout box: build the box offsets for left/right alignment.
    let anchor = a.word(None, "anchor", ANCHORS, "center")?;
    let half = v2((x1 - x0) / 2.0, (bottom - top) / 2.0);
    let box_ = Rect { min: -half, max: half };
    let p = anchor_point(&box_, &anchor);
    if let Some(r) = a.num(None, "rot")? {
        part.transform(&Affine::rotate(r).about(p));
    }
    part.transform(&Affine::translate(-p.x, -p.y));
    let at = match a.get(None, "at")? {
        None => vec![v2(0.0, 0.0)],
        Some(v) => match (v.as_point(), v.as_points()) {
            (Some(q), _) => vec![q],
            (None, Some(qs)) if !qs.is_empty() => qs,
            _ => return Err("text: at= must be a point (x, y) or a list of points".into()),
        },
    };
    Ok(Value::Part(Rc::new(copies(it, &part, &at)?)))
}

fn load_font(it: &mut Interp, name: &str) -> Result<Arc<crate::font::ttf::Font>, String> {
    if let Some(f) = it.assets.borrow().fonts.get(name) {
        return Ok(f.clone());
    }
    let path = if name.to_ascii_lowercase().ends_with(".ttf") || name.to_ascii_lowercase().ends_with(".ttc") || name.contains('/') || name.contains('\\') {
        let p = std::path::Path::new(name);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            it.opts.base_dir.join(p)
        }
    } else {
        crate::font::ttf::find_system_font(name).ok_or_else(|| format!("text: no system font for \"{}\"; give a .ttf path, or use font=\"plume\" (built in)", name))?
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("text: cannot read font {}: {}", path.display(), e))?;
    let f = Arc::new(crate::font::ttf::Font::parse(bytes).map_err(|e| format!("text: {}: {}", path.display(), e))?);
    it.assets.borrow_mut().fonts.insert(name.to_string(), f.clone());
    Ok(f)
}

fn image(it: &mut Interp, a: &mut Args) -> Result<Value, String> {
    let file = a.str_opt(Some(0), "file")?.ok_or("image: missing argument 'file' (a .png)")?;
    let img = load_image(it, &file)?;
    let (iw, ih) = (img.w as f64, img.h as f64);
    let w = a.num(Some(1), "w")?;
    let h = a.num(Some(2), "h")?;
    let (w, h) = match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * ih / iw),
        (None, Some(h)) => (h * iw / ih, h),
        (None, None) => (iw, ih),
    };
    let (w, h) = (positive_size!(a, "w", w)?, positive_size!(a, "h", h)?);
    let mut p = Part::new(shapes::rect(w, h, [0.0; 4], it.opts.tol));
    p.style.fill = Some(Paint { kind: PaintKind::Image { img, min: v2(-w / 2.0, -h / 2.0), size: v2(w, h) }, inv: Affine::ID, space: Space::Srgb, relative: false });
    place(it, a, p)
}

pub fn load_image(it: &mut Interp, file: &str) -> Result<Arc<Image>, String> {
    if let Some(i) = it.assets.borrow().images.get(file) {
        return Ok(i.clone());
    }
    let p = std::path::Path::new(file);
    let path = if p.is_absolute() { p.to_path_buf() } else { it.opts.base_dir.join(p) };
    if !file.to_ascii_lowercase().ends_with(".png") {
        return Err(format!("image: only PNG images are supported, not {}", file));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("image: cannot read {}: {}", path.display(), e))?;
    let (w, h, rgba) = crate::codec::png::decode_png(&bytes).map_err(|e| format!("image: {}: {}", file, e))?;
    let see_through = rgba.chunks_exact(4).any(|p| p[3] < 255);
    let img = Arc::new(Image { w, h, rgba, see_through, path: file.to_string() });
    it.assets.borrow_mut().images.insert(file.to_string(), img.clone());
    Ok(img)
}
