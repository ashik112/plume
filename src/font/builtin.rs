//! "plume": the built-in stroke font.
//!
//! A monoline, rounded geometric sans compiled into the binary, so text works
//! the same everywhere with no font files. Glyphs are centre lines; the engine
//! thickens them with round caps and joins (about [`WEIGHT`] em looks best,
//! 0.08 to 0.16 all work).
//!
//! Design grid (centre lines, 1/100 em, y up, baseline 0): cap height 70,
//! x-height 50, ascender 74, descender -22; round letters overshoot by 1.
//! Straight stems sit 12 units in from the advance edges, round sides 10,
//! diagonals about 7, which leaves roughly 0.06 em of white on each side
//! once the stroke is thickened.
//!
//! Each glyph is a tiny path program, parsed once on first use:
//!
//! | command | meaning |
//! |---|---|
//! | `M x y` | start a new stroke at (x, y) |
//! | `L x y [x y ...]` | straight lines from the current point |
//! | `A cx cy rx ry a0 a1` | elliptical arc from angle a0 to a1 (degrees, counter-clockwise when a1 > a0); joins the current stroke, with a line if it starts elsewhere, or starts a stroke after `/` |
//! | `T cx cy rx ry a1 dir` | line from the current point to where it meets the ellipse tangentially, then follow the ellipse (dir 1 = counter-clockwise, -1 = clockwise) to a1 |
//! | `U cx cy rx ry a0 dir px py` | arc from a0 in direction dir until its tangent passes through (px, py), then a line to that point |
//! | `D x y` | a dot (a stroke a hundredth of an em long) |
//! | `/` | end the current stroke |
//!
//! Accented letters are composed from a base letter and an accent; small
//! figures (superscripts, fractions) from scaled copies of other glyphs.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::{arrange, flatten_arc, GlyphSource, LayoutOpts, TextShape};

/// The font's name.
pub const NAME: &str = "plume";
/// Stroke weight the design is spaced for, as a fraction of the em.
pub const WEIGHT: f64 = 0.11;
/// Vertical metrics of the centre lines, as fractions of the em.
pub const CAP_HEIGHT: f64 = 0.70;
pub const X_HEIGHT: f64 = 0.50;
pub const ASCENDER: f64 = 0.74;
pub const DESCENDER: f64 = -0.22;
/// Line-box metrics reported in `TextShape` (room for accented capitals
/// and descenders including half a stroke).
const ASCENT: f64 = 0.95;
const DESCENT: f64 = 0.30;

/// Lays out `text` in the built-in font as centre-line strokes.
pub fn layout(text: &str, opts: &LayoutOpts) -> TextShape {
    let font = font();
    let o = opts.clean();
    let laid = arrange(font, text, &o);
    let s = o.size / 100.0;
    // Flatten in design units, at the tolerance that maps to `o.tolerance`.
    let tol = if s > 0.0 { o.tolerance / s } else { 1.0 };
    let mut cache: HashMap<usize, Vec<Vec<[f64; 2]>>> = HashMap::new();
    let mut strokes = Vec::new();
    for g in &laid.glyphs {
        let lines = cache.entry(g.glyph).or_insert_with(|| font.glyphs[g.glyph].flatten(tol));
        for line in lines.iter() {
            strokes.push(line.iter().map(|p| [g.x + p[0] * s, g.y - p[1] * s]).collect());
        }
    }
    TextShape {
        contours: Vec::new(),
        strokes,
        width: laid.width,
        ascent: ASCENT * o.size,
        descent: DESCENT * o.size,
        line_height: o.line_height,
        lines: laid.lines,
        missing: laid.missing,
    }
}

/// Whether the built-in font has a glyph for `c`.
pub fn has_char(c: char) -> bool {
    font().index.contains_key(&c)
}

/// Every character the built-in font can draw, in code point order.
pub fn chars() -> Vec<char> {
    let mut v: Vec<char> = font().index.keys().copied().collect();
    v.sort_unstable();
    v
}

// ---------------------------------------------------------------------------
// Glyph model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Seg {
    Line([f64; 2]),
    /// Elliptical arc; angles in radians, from `a0` to `a1`.
    Arc { c: [f64; 2], r: [f64; 2], a0: f64, a1: f64 },
}

#[derive(Clone, Debug)]
struct Stroke {
    start: [f64; 2],
    segs: Vec<Seg>,
}

#[derive(Clone, Debug)]
struct Glyph {
    advance: f64,
    strokes: Vec<Stroke>,
    /// Glyph whose kerning this one uses (accented letters kern as their base).
    kern_as: usize,
}

impl Glyph {
    /// Centre lines as polylines in design units (y up).
    fn flatten(&self, tol: f64) -> Vec<Vec<[f64; 2]>> {
        self.strokes
            .iter()
            .map(|st| {
                let mut pts = vec![st.start];
                for seg in &st.segs {
                    match *seg {
                        Seg::Line(p) => pts.push(p),
                        Seg::Arc { c, r, a0, a1 } => flatten_arc(c, r, a0, a1, tol, &mut pts),
                    }
                }
                pts
            })
            .collect()
    }

    /// Copy scaled by (sx, sy) about the origin, then moved by (dx, dy).
    fn transformed(&self, sx: f64, sy: f64, dx: f64, dy: f64) -> Vec<Stroke> {
        let tp = |p: [f64; 2]| [p[0] * sx + dx, p[1] * sy + dy];
        self.strokes
            .iter()
            .map(|st| Stroke {
                start: tp(st.start),
                segs: st
                    .segs
                    .iter()
                    .map(|seg| match *seg {
                        Seg::Line(p) => Seg::Line(tp(p)),
                        Seg::Arc { c, r, a0, a1 } => Seg::Arc { c: tp(c), r: [r[0] * sx, r[1] * sy], a0, a1 },
                    })
                    .collect(),
            })
            .collect()
    }

    /// Horizontal extent of the centre lines.
    fn x_range(&self) -> Option<(f64, f64)> {
        let pts: Vec<[f64; 2]> = self.flatten(0.5).into_iter().flatten().collect();
        let lo = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let hi = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        (lo <= hi).then_some((lo, hi))
    }
}

struct Builtin {
    /// Index 0 is the box drawn for missing characters.
    glyphs: Vec<Glyph>,
    index: HashMap<char, usize>,
    /// Kerning in em between `kern_as` indices.
    kerning: HashMap<(usize, usize), f64>,
    /// Problems found in the glyph tables (empty in a correct build).
    #[cfg_attr(not(test), allow(dead_code))]
    errors: Vec<String>,
}

impl GlyphSource for Builtin {
    type Glyph = usize;

    fn lookup(&self, c: char) -> Option<(usize, f64)> {
        let &i = self.index.get(&c)?;
        Some((i, self.glyphs[i].advance / 100.0))
    }

    fn fallback(&self) -> (usize, f64) {
        (0, self.glyphs[0].advance / 100.0)
    }

    fn kern(&self, left: usize, right: usize) -> f64 {
        let key = (self.glyphs[left].kern_as, self.glyphs[right].kern_as);
        self.kerning.get(&key).copied().unwrap_or(0.0)
    }
}

fn font() -> &'static Builtin {
    static FONT: OnceLock<Builtin> = OnceLock::new();
    FONT.get_or_init(build)
}

fn build() -> Builtin {
    let mut errors = Vec::new();
    let box_strokes = parse_path(MISSING_BOX).unwrap_or_default();
    let mut glyphs = vec![Glyph { advance: MISSING_ADVANCE, strokes: box_strokes, kern_as: 0 }];
    let mut index: HashMap<char, usize> = HashMap::new();

    let add = |glyphs: &mut Vec<Glyph>, index: &mut HashMap<char, usize>, c: char, g: Glyph, errors: &mut Vec<String>| {
        if index.contains_key(&c) {
            errors.push(format!("{c:?} is defined twice"));
            return;
        }
        let i = glyphs.len();
        let kern_as = if g.kern_as == usize::MAX { i } else { g.kern_as };
        glyphs.push(Glyph { kern_as, ..g });
        index.insert(c, i);
    };

    for &(c, advance, src) in GLYPHS {
        match parse_path(src) {
            Ok(strokes) => add(&mut glyphs, &mut index, c, Glyph { advance, strokes, kern_as: usize::MAX }, &mut errors),
            Err(e) => errors.push(format!("glyph {c:?}: {e}")),
        }
    }

    let mut accents: HashMap<&str, Glyph> = HashMap::new();
    for &(name, src) in ACCENTS {
        match parse_path(src) {
            Ok(strokes) => {
                accents.insert(name, Glyph { advance: 0.0, strokes, kern_as: 0 });
            }
            Err(e) => errors.push(format!("accent {name}: {e}")),
        }
    }

    for &(c, base, accent) in ACCENTED {
        let (Some(&bi), Some(acc)) = (index.get(&base), accents.get(accent)) else {
            errors.push(format!("accented {c:?}: unknown base {base:?} or accent {accent}"));
            continue;
        };
        let b = glyphs[bi].clone();
        let anchor_x = ANCHORS.iter().find(|a| a.0 == base).map(|a| a.1).or_else(|| b.x_range().map(|(lo, hi)| (lo + hi) / 2.0)).unwrap_or(b.advance / 2.0);
        let mut strokes = b.strokes.clone();
        if accent == "cedilla" {
            strokes.extend(acc.transformed(1.0, 1.0, anchor_x, 0.0));
        } else if base.is_uppercase() {
            strokes.extend(acc.transformed(1.0, CAP_ACCENT_SCALE, anchor_x, CAP_ACCENT_Y));
        } else {
            strokes.extend(acc.transformed(1.0, 1.0, anchor_x, LOWER_ACCENT_Y));
        }
        add(&mut glyphs, &mut index, c, Glyph { advance: b.advance, strokes, kern_as: b.kern_as }, &mut errors);
    }

    for &(c, advance, parts) in COMPOUND {
        let mut strokes = Vec::new();
        for &(part, scale, dx, dy) in parts {
            match index.get(&part) {
                Some(&pi) => strokes.extend(glyphs[pi].transformed(scale, scale, dx, dy)),
                None => errors.push(format!("compound {c:?}: unknown part {part:?}")),
            }
        }
        add(&mut glyphs, &mut index, c, Glyph { advance, strokes, kern_as: usize::MAX }, &mut errors);
    }

    let mut kerning = HashMap::new();
    for &(pair, value) in KERNING {
        let mut cs = pair.chars();
        match (cs.next().and_then(|a| index.get(&a)), cs.next().and_then(|b| index.get(&b)), cs.next()) {
            (Some(&a), Some(&b), None) => {
                kerning.insert((glyphs[a].kern_as, glyphs[b].kern_as), value / 100.0);
            }
            _ => errors.push(format!("kerning pair {pair:?} is not two known characters")),
        }
    }

    Builtin { glyphs, index, kerning, errors }
}

// ---------------------------------------------------------------------------
// Path mini-language
// ---------------------------------------------------------------------------

/// Distance under which an arc start counts as the current point.
const JOIN_EPS: f64 = 0.05;

fn ellipse_point(c: [f64; 2], r: [f64; 2], deg: f64) -> [f64; 2] {
    let t = deg.to_radians();
    [c[0] + r[0] * t.cos(), c[1] + r[1] * t.sin()]
}

/// Parametric angles (degrees) where tangents from `p` touch the ellipse:
/// `(arrive_ccw, arrive_cw)`. A line from `p` meeting the ellipse at
/// `arrive_ccw` continues smoothly counter-clockwise; the same points serve
/// for leaving towards `p` (clockwise from `arrive_ccw`, and vice versa).
fn tangent_angles(c: [f64; 2], r: [f64; 2], p: [f64; 2]) -> Result<(f64, f64), String> {
    if r[0] <= 0.0 || r[1] <= 0.0 {
        return Err("ellipse radii must be positive".into());
    }
    // In the frame where the ellipse is the unit circle, the tangent points
    // sit at phi +- acos(1/d) around the direction phi of p.
    let q = [(p[0] - c[0]) / r[0], (p[1] - c[1]) / r[1]];
    let d = (q[0] * q[0] + q[1] * q[1]).sqrt();
    if d <= 1.0 + 1e-9 {
        return Err(format!("point ({}, {}) is inside the ellipse", p[0], p[1]));
    }
    let phi = q[1].atan2(q[0]).to_degrees();
    let alpha = (1.0 / d).acos().to_degrees();
    Ok((phi + alpha, phi - alpha))
}

/// Sweep from `from` to `to` (degrees) going in direction `dir`, in (0, 360).
fn directed_sweep(from: f64, to: f64, dir: f64) -> f64 {
    let s = (to - from).rem_euclid(360.0);
    if dir >= 0.0 {
        s
    } else if s == 0.0 {
        0.0
    } else {
        s - 360.0
    }
}

fn parse_path(src: &str) -> Result<Vec<Stroke>, String> {
    let toks: Vec<&str> = src.split_whitespace().collect();
    let mut i = 0;
    let mut strokes: Vec<Stroke> = Vec::new();
    let mut cur: Option<Stroke> = None;
    let mut pen = [0.0f64; 2];

    let is_num = |t: &str| t.parse::<f64>().is_ok();
    let nums = |i: &mut usize, n: usize, cmd: &str| -> Result<Vec<f64>, String> {
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let t = toks.get(*i).ok_or_else(|| format!("{cmd}: expected {n} numbers"))?;
            v.push(t.parse::<f64>().map_err(|_| format!("{cmd}: bad number {t:?}"))?);
            *i += 1;
        }
        Ok(v)
    };
    fn finish(cur: &mut Option<Stroke>, strokes: &mut Vec<Stroke>) {
        if let Some(s) = cur.take() {
            if !s.segs.is_empty() {
                strokes.push(s);
            }
        }
    }
    // Continue the current stroke to `p` (a line if it is elsewhere), or
    // start a stroke there.
    fn join(cur: &mut Option<Stroke>, pen: [f64; 2], p: [f64; 2]) {
        match cur {
            Some(s) => {
                if (p[0] - pen[0]).hypot(p[1] - pen[1]) > JOIN_EPS {
                    s.segs.push(Seg::Line(p));
                }
            }
            None => *cur = Some(Stroke { start: p, segs: Vec::new() }),
        }
    }
    fn arc(cur: &mut Option<Stroke>, c: [f64; 2], r: [f64; 2], a0: f64, a1: f64) {
        if let Some(s) = cur {
            if a1 != a0 {
                s.segs.push(Seg::Arc { c, r, a0: a0.to_radians(), a1: a1.to_radians() });
            }
        }
    }

    while i < toks.len() {
        let cmd = toks[i];
        i += 1;
        match cmd {
            "M" => {
                let v = nums(&mut i, 2, cmd)?;
                finish(&mut cur, &mut strokes);
                pen = [v[0], v[1]];
                cur = Some(Stroke { start: pen, segs: Vec::new() });
            }
            "L" => {
                let s = cur.as_mut().ok_or("L without a current point")?;
                loop {
                    let v = nums(&mut i, 2, cmd)?;
                    pen = [v[0], v[1]];
                    s.segs.push(Seg::Line(pen));
                    if !toks.get(i).is_some_and(|t| is_num(t)) {
                        break;
                    }
                }
            }
            "A" => {
                let v = nums(&mut i, 6, cmd)?;
                let (c, r) = ([v[0], v[1]], [v[2], v[3]]);
                join(&mut cur, pen, ellipse_point(c, r, v[4]));
                arc(&mut cur, c, r, v[4], v[5]);
                pen = ellipse_point(c, r, v[5]);
            }
            "T" => {
                let v = nums(&mut i, 6, cmd)?;
                let (c, r, end, dir) = ([v[0], v[1]], [v[2], v[3]], v[4], v[5]);
                if cur.is_none() {
                    return Err("T without a current point".into());
                }
                let (ccw, cw) = tangent_angles(c, r, pen)?;
                let start = if dir >= 0.0 { ccw } else { cw };
                join(&mut cur, pen, ellipse_point(c, r, start));
                let a1 = start + directed_sweep(start, end, dir);
                arc(&mut cur, c, r, start, a1);
                pen = ellipse_point(c, r, a1);
            }
            "U" => {
                let v = nums(&mut i, 8, cmd)?;
                let (c, r, a0, dir, p) = ([v[0], v[1]], [v[2], v[3]], v[4], v[5], [v[6], v[7]]);
                let (ccw, cw) = tangent_angles(c, r, p)?;
                // Leaving clockwise towards p is arriving counter-clockwise
                // from p, run backwards.
                let leave = if dir >= 0.0 { cw } else { ccw };
                join(&mut cur, pen, ellipse_point(c, r, a0));
                let a1 = a0 + directed_sweep(a0, leave, dir);
                arc(&mut cur, c, r, a0, a1);
                if let Some(s) = cur.as_mut() {
                    s.segs.push(Seg::Line(p));
                }
                pen = p;
            }
            "D" => {
                let v = nums(&mut i, 2, cmd)?;
                finish(&mut cur, &mut strokes);
                strokes.push(Stroke { start: [v[0], v[1] - 0.5], segs: vec![Seg::Line([v[0], v[1] + 0.5])] });
            }
            "/" => finish(&mut cur, &mut strokes),
            other => return Err(format!("unknown command {other:?}")),
        }
    }
    finish(&mut cur, &mut strokes);
    Ok(strokes)
}

// ---------------------------------------------------------------------------
// Glyph data (design units: 1/100 em, y up, baseline 0)
// ---------------------------------------------------------------------------

const MISSING_ADVANCE: f64 = 56.0;
const MISSING_BOX: &str = "M 10 0 L 10 70 L 46 70 L 46 0 L 10 0";

/// (character, advance, path).
#[rustfmt::skip]
const GLYPHS: &[(char, f64, &str)] = &[
    // --- space and punctuation ---------------------------------------------
    (' ', 28.0, ""),
    ('\u{A0}', 28.0, ""),
    ('\u{AD}', 0.0, ""),
    ('!', 24.0, "M 12 70 L 12 20 D 12 0"),
    ('"', 36.0, "M 11 70 L 11 54 / M 25 70 L 25 54"),
    ('#', 68.0, "M 23 4 L 29 66 / M 43 4 L 49 66 / M 9 24 L 57 24 / M 11 46 L 59 46"),
    ('$', 70.0, "A 35 53 21 18 15 270 A 35 17 23 18 90 -160 / M 35 80 L 35 -10"),
    ('%', 78.0, "A 19 56 11 14 0 360 / A 59 14 11 14 0 360 / M 63 70 L 15 0"),
    ('&', 74.0, "M 64 0 T 30 55 12 14 -40 -1 T 30 19 21 20 40 1"),
    ('\'', 22.0, "M 11 70 L 11 54"),
    ('(', 38.0, "A 38 30 22 48 115 245"),
    (')', 38.0, "A 0 30 22 48 65 -65"),
    ('*', 52.0, "M 26 44 L 26 68 / M 15.61 50 L 36.39 62 / M 15.61 62 L 36.39 50"),
    ('+', 60.0, "M 8 30 L 52 30 / M 30 8 L 30 52"),
    (',', 24.0, "M 12 3 L 7 -12"),
    ('-', 46.0, "M 8 28 L 38 28"),
    ('.', 24.0, "D 12 0"),
    ('/', 46.0, "M 40 74 L 6 -8"),
    (':', 24.0, "D 12 0 D 12 44"),
    (';', 24.0, "D 12 44 M 12 3 L 7 -12"),
    ('<', 62.0, "M 52 54 L 10 30 L 52 6"),
    ('=', 62.0, "M 10 38 L 52 38 / M 10 20 L 52 20"),
    ('>', 62.0, "M 10 54 L 52 30 L 10 6"),
    ('?', 58.0, "U 30 51 19 19 160 -1 30 26 L 30 18 D 30 0"),
    ('@', 96.0, "A 45 31 13 16 0 360 / M 58 47 L 58 23 A 71 23 13 10 180 360 L 84 31 A 48 31 36 38 0 300"),
    ('[', 36.0, "M 30 74 L 14 74 L 14 -14 L 30 -14"),
    ('\\', 46.0, "M 6 74 L 40 -8"),
    (']', 36.0, "M 6 74 L 22 74 L 22 -14 L 6 -14"),
    ('^', 58.0, "M 10 44 L 29 70 L 48 44"),
    ('_', 56.0, "M 2 -14 L 54 -14"),
    ('`', 38.0, "M 14.5 76 L 23 67.5"),
    ('{', 42.0, "M 34 74 A 34 66 10 8 90 180 L 24 38 A 14 38 10 8 0 -90 A 14 22 10 8 90 0 L 24 -6 A 34 -6 10 8 180 270"),
    ('|', 28.0, "M 14 76 L 14 -16"),
    ('}', 42.0, "M 8 74 A 8 66 10 8 90 0 L 18 38 A 28 38 10 8 180 270 A 28 22 10 8 90 180 L 18 -6 A 8 -6 10 8 0 -90"),
    ('~', 54.0, "A 18 30 9 6 180 0 A 36 30 9 6 180 360"),

    // --- figures -------------------------------------------------------------
    ('0', 64.0, "A 32 35 23 36 0 360"),
    ('1', 48.0, "M 14 56 L 32 70 L 32 0"),
    ('2', 64.0, "U 32 50 21 21 155 -1 10 0 L 56 0"),
    ('3', 64.0, "M 22 36 L 32 36 A 32 53.5 19 17.5 -90 150 / A 32 17.5 22 18.5 90 -150"),
    ('4', 64.0, "M 44 0 L 44 70 L 8 20 L 58 20"),
    ('5', 64.0, "M 52 70 L 16 70 L 13.38 36.78 A 31 22 23 23 140 -150"),
    ('6', 64.0, "A 32 23 22 24 0 360 / M 46 70 T 32 23 22 24 200 1"),
    ('7', 62.0, "M 10 70 L 54 70 L 24 0"),
    ('8', 64.0, "A 32 53 18 18 0 360 / A 32 17.5 22 18.5 0 360"),
    ('9', 64.0, "A 32 47 22 24 0 360 / M 18 0 T 32 47 22 24 20 1"),

    // --- capitals ------------------------------------------------------------
    ('A', 74.0, "M 6 0 L 37 70 L 68 0 / M 15.74 22 L 58.26 22"),
    ('B', 66.0, "M 12 0 L 12 70 L 32 70 A 32 53.5 18 16.5 90 -90 L 35 37 A 35 18.5 20 18.5 90 -90 L 12 0 / M 12 37 L 33 37"),
    ('C', 75.0, "A 43 35 33 36 45 315"),
    ('D', 76.0, "M 12 0 L 12 70 L 32 70 A 32 35 34 35 90 -90 L 12 0"),
    ('E', 62.0, "M 52 70 L 12 70 L 12 0 L 52 0 / M 12 36 L 47 36"),
    ('F', 58.0, "M 52 70 L 12 70 L 12 0 / M 12 36 L 47 36"),
    ('G', 86.0, "A 43 35 33 36 45 360 L 50 35"),
    ('H', 74.0, "M 12 0 L 12 70 / M 62 0 L 62 70 / M 12 36 L 62 36"),
    ('I', 24.0, "M 12 0 L 12 70"),
    ('J', 56.0, "M 44 70 L 44 22 A 26 22 18 23 0 -150"),
    ('K', 64.0, "M 12 0 L 12 70 / M 56 70 L 12 24 / M 27.7 40.4 L 58 0"),
    ('L', 54.0, "M 12 70 L 12 0 L 50 0"),
    ('M', 90.0, "M 12 0 L 12 70 L 45 14 L 78 70 L 78 0"),
    ('N', 74.0, "M 12 0 L 12 70 L 62 0 L 62 70"),
    ('O', 86.0, "A 43 35 33 36 0 360"),
    ('P', 64.0, "M 12 0 L 12 70 L 32 70 A 32 51.5 20 18.5 90 -90 L 12 33"),
    ('Q', 86.0, "A 43 35 33 36 0 360 / M 56 16 L 76 -4"),
    ('R', 66.0, "M 12 0 L 12 70 L 32 70 A 32 51.5 20 18.5 90 -90 L 12 33 / M 34 33 L 56 0"),
    ('S', 74.0, "A 38 53 24 18 15 270 A 38 17 26 18 90 -160"),
    ('T', 68.0, "M 6 70 L 62 70 / M 34 70 L 34 0"),
    ('U', 74.0, "M 12 70 L 12 25 A 37 25 25 26 180 360 L 62 70"),
    ('V', 74.0, "M 6 70 L 37 0 L 68 70"),
    ('W', 100.0, "M 6 70 L 28 0 L 50 70 L 72 0 L 94 70"),
    ('X', 72.0, "M 9 70 L 63 0 / M 63 70 L 9 0"),
    ('Y', 72.0, "M 6 70 L 36 34 L 66 70 / M 36 34 L 36 0"),
    ('Z', 70.0, "M 10 70 L 60 70 L 10 0 L 62 0"),

    // --- lower case ----------------------------------------------------------
    ('a', 70.0, "A 34 25 24 26 0 360 / M 58 50 L 58 0"),
    ('b', 70.0, "M 12 74 L 12 0 / A 36 25 24 26 0 360"),
    ('c', 63.0, "A 34 25 24 26 45 315"),
    ('d', 70.0, "A 34 25 24 26 0 360 / M 58 74 L 58 0"),
    ('e', 68.0, "M 10 25 L 58 25 A 34 25 24 26 0 315"),
    ('f', 40.0, "M 18 0 L 18 58 A 32 58 14 16 180 45 / M 6 50 L 34 50"),
    ('g', 70.0, "A 34 25 24 26 0 360 / M 58 50 L 58 -6 A 34 -6 24 16 0 -150"),
    ('h', 68.0, "M 12 74 L 12 0 / A 34 28 22 23 180 0 L 56 0"),
    ('i', 24.0, "M 12 0 L 12 50 D 12 67"),
    ('j', 26.0, "M 14 50 L 14 -6 A 2 -6 12 16 0 -150 D 14 67"),
    ('k', 60.0, "M 12 74 L 12 0 / M 50 50 L 12 18 / M 26 29.79 L 52 0"),
    ('l', 24.0, "M 12 74 L 12 0"),
    ('m', 90.0, "M 12 0 L 12 50 / A 28.5 31 16.5 20 180 0 L 45 0 / A 61.5 31 16.5 20 180 0 L 78 0"),
    ('n', 68.0, "M 12 0 L 12 50 / A 34 28 22 23 180 0 L 56 0"),
    ('o', 68.0, "A 34 25 24 26 0 360"),
    ('p', 70.0, "M 12 50 L 12 -22 / A 36 25 24 26 0 360"),
    ('q', 70.0, "A 34 25 24 26 0 360 / M 58 50 L 58 -22"),
    ('r', 46.0, "M 12 0 L 12 50 / A 32 28 20 23 180 75"),
    ('s', 62.0, "A 31 38 19 13 15 270 A 31 12 21 13 90 -160"),
    ('t', 44.0, "M 20 64 L 20 12 A 32 12 12 12 180 270 L 38 0 / M 6 50 L 36 50"),
    ('u', 68.0, "M 12 50 L 12 22 A 34 22 22 23 180 360 / M 56 50 L 56 0"),
    ('v', 60.0, "M 7 50 L 30 0 L 53 50"),
    ('w', 82.0, "M 7 50 L 24 0 L 41 50 L 58 0 L 75 50"),
    ('x', 60.0, "M 9 50 L 51 0 / M 51 50 L 9 0"),
    ('y', 60.0, "M 7 50 L 30 0 / M 53 50 L 19.88 -22"),
    ('z', 60.0, "M 9 50 L 51 50 L 9 0 L 51 0"),
    ('\u{131}', 24.0, "M 12 0 L 12 50"), // dotless i, the base of ì í î ï

    // --- Latin-1 letters that are not simply accented ------------------------
    ('Æ', 90.0, "M 6 0 L 40 70 L 82 70 / M 40 70 L 40 0 L 82 0 / M 40 36 L 76 36 / M 16.69 22 L 40 22"),
    ('Ð', 80.0, "M 16 0 L 16 70 L 36 70 A 36 35 34 35 90 -90 L 16 0 / M 4 36 L 30 36"),
    ('Ø', 86.0, "A 43 35 33 36 0 360 / M 14 -4 L 72 74"),
    ('Þ', 64.0, "M 12 0 L 12 70 / M 12 56 L 32 56 A 32 38.5 20 17.5 90 -90 L 12 21"),
    ('ß', 64.0, "M 12 0 L 12 56.5 A 29 56.5 17 17.5 180 -90 L 31 39 A 31 19 21 20 90 -125"),
    ('æ', 100.0, "A 30 25 20 26 0 360 / M 50 50 L 50 0 / M 50 25 L 90 25 A 70 25 20 26 0 315"),
    ('ð', 68.0, "A 34 25 24 26 0 360 / M 58 25 A 10 25 48 49 0 58 / M 28 56 L 52 66"),
    ('ø', 68.0, "A 34 25 24 26 0 360 / M 10 -4 L 58 54"),
    ('þ', 70.0, "M 12 74 L 12 -22 / A 36 25 24 26 0 360"),

    // --- Latin-1 signs -------------------------------------------------------
    ('¡', 24.0, "D 12 50 M 12 30 L 12 -20"),
    ('¢', 62.0, "A 34 25 22 26 45 315 / M 34 60 L 34 -10"),
    ('£', 62.0, "M 51.77 55.95 A 37 53 15 17 10 180 L 22 18 A 10 18 12 18 0 -90 L 54 0 / M 8 34 L 42 34"),
    ('¤', 60.0, "A 30 32 14 14 0 360 / M 10 12 L 20.1 22.1 / M 50 12 L 39.9 22.1 / M 10 52 L 20.1 41.9 / M 50 52 L 39.9 41.9"),
    ('¥', 68.0, "M 6 70 L 34 36 L 62 70 / M 34 36 L 34 0 / M 14 28 L 54 28 / M 14 14 L 54 14"),
    ('¦', 28.0, "M 14 76 L 14 36 / M 14 24 L 14 -16"),
    ('§', 60.0, "A 30 58 13 11 20 270 / A 30 36 15 11 0 360 / A 30 14 13 11 90 -160"),
    ('¨', 44.0, "D 13 67 D 31 67"),
    ('©', 84.0, "A 42 35 36 36 0 360 / A 42 35 15 16 45 315"),
    ('ª', 40.0, "A 18 56 10 12 0 360 / M 28 68 L 28 44 / M 8 34 L 30 34"),
    ('«', 56.0, "M 27 44 L 12 26 L 27 8 / M 45 44 L 30 26 L 45 8"),
    ('¬', 60.0, "M 8 36 L 52 36 L 52 20"),
    ('®', 84.0, "A 42 35 36 36 0 360 / M 33 16 L 33 54 L 43 54 A 43 46.5 9 7.5 90 -90 L 33 39 / M 43 39 L 53 16"),
    ('¯', 48.0, "M 8 74 L 40 74"),
    ('°', 36.0, "A 18 61 9 9 0 360"),
    ('±', 60.0, "M 8 38 L 52 38 / M 30 16 L 30 60 / M 8 4 L 52 4"),
    ('´', 38.0, "M 15 67.5 L 23.5 76"),
    ('µ', 68.0, "M 12 50 L 12 -22 / A 34 22 22 23 180 360 / M 56 50 L 56 0"),
    ('¶', 62.0, "M 52 -14 L 52 70 L 28 70 A 28 52 18 18 90 270 L 40 34 / M 40 70 L 40 -14"),
    ('·', 24.0, "D 12 30"),
    ('¸', 30.0, "M 15 -1 L 15 -6 A 15 -12.5 7 6.5 90 -150"),
    ('º', 40.0, "A 20 56 11 12 0 360 / M 8 34 L 32 34"),
    ('»', 56.0, "M 11 44 L 26 26 L 11 8 / M 29 44 L 44 26 L 29 8"),
    ('¿', 58.0, "D 28 50 M 28 32 L 28 24 T 28 -1 19 19 340 1"),
    ('×', 60.0, "M 12 12 L 48 48 / M 48 12 L 12 48"),
    ('÷', 60.0, "M 8 30 L 52 30 D 30 48 D 30 12"),

    // --- general punctuation and symbols ---------------------------------------
    ('–', 56.0, "M 6 28 L 50 28"),
    ('—', 100.0, "M 6 28 L 94 28"),
    ('‘', 26.0, "M 10 54 L 10 60 A 19 60 9 11 180 110"),
    ('’', 26.0, "M 15 72 L 15 66 A 6 66 9 11 0 -70"),
    ('“', 42.0, "M 10 54 L 10 60 A 19 60 9 11 180 110 / M 26 54 L 26 60 A 35 60 9 11 180 110"),
    ('”', 42.0, "M 15 72 L 15 66 A 6 66 9 11 0 -70 / M 31 72 L 31 66 A 22 66 9 11 0 -70"),
    ('•', 48.0, "A 24 32 5 5 0 360 D 24 32"),
    ('…', 84.0, "D 14 0 D 42 0 D 70 0"),
    ('€', 72.0, "A 42 35 28 36 50 310 / M 6 42 L 46 42 / M 6 28 L 42 28"),
    ('™', 68.0, "M 6 70 L 30 70 / M 18 70 L 18 46 / M 36 46 L 36 70 L 48 54 L 60 70 L 60 46"),
    ('←', 92.0, "M 82 30 L 10 30 / M 30 48 L 10 30 L 30 12"),
    ('↑', 72.0, "M 36 0 L 36 70 / M 18 52 L 36 70 L 54 52"),
    ('→', 92.0, "M 10 30 L 82 30 / M 62 48 L 82 30 L 62 12"),
    ('↓', 72.0, "M 36 70 L 36 0 / M 18 18 L 36 0 L 54 18"),
    ('★', 84.0, "M 42 70 L 33.18 45.14 L 6.81 44.43 L 27.73 28.36 L 20.25 3.07 L 42 18 L 63.75 3.07 L 56.27 28.36 L 77.19 44.43 L 50.82 45.14 L 42 70 \
                 / M 42 53.35 L 37.15 39.67 L 22.65 39.29 L 34.15 30.45 L 30.04 16.54 L 42 24.75 L 53.96 16.54 L 49.85 30.45 L 61.35 39.29 L 46.85 39.67 L 42 53.35 \
                 / M 42 33 L 42 70 / M 42 33 L 6.81 44.43 / M 42 33 L 20.25 3.07 / M 42 33 L 63.75 3.07 / M 42 33 L 77.19 44.43 D 42 33"),
    // Solid shapes are filled with strokes no more than 7 apart, so they stay
    // solid down to a weight of 0.08 em.
    ('♥', 84.0, "A 27 48 15 15 0 360 / A 57 48 15 15 0 360 / A 27 48 8 8 0 360 / A 57 48 8 8 0 360 D 27 48 D 57 48 \
                 / M 14.88 39.16 L 42 2 L 69.12 39.16 / M 38.9 9 L 45.1 9 / M 33.8 16 L 50.2 16 / M 28.7 23 L 55.3 23 \
                 / M 23.6 30 L 60.4 30 / M 18.5 37 L 65.5 37"),
    ('✓', 70.0, "M 8 32 L 26 10 L 62 66"),
    ('\u{FFFD}', MISSING_ADVANCE, MISSING_BOX),
];

/// Accents, centred on x = 0 with their foot at y = 0 (drawn for lower case;
/// capitals get them flattened a little and raised).
#[rustfmt::skip]
const ACCENTS: &[(&str, &str)] = &[
    ("grave", "M -4.5 10 L 4 1.5"),
    ("acute", "M -4 1.5 L 4.5 10"),
    ("circumflex", "M -9.5 1 L 0 10 L 9.5 1"),
    ("tilde", "A -6.5 5.5 6.5 3.5 180 0 A 6.5 5.5 6.5 3.5 180 360"),
    ("diaeresis", "D -9 1 D 9 1"),
    ("ring", "A 0 7 6 6 0 360"),
    ("cedilla", "M 0 -1 L 0 -6 A 0 -12.5 7 6.5 90 -150"),
];

/// Foot of accents above lower case (puts a diaeresis level with the i dot),
/// and above capitals, where accents are also flattened to `CAP_ACCENT_SCALE`.
const LOWER_ACCENT_Y: f64 = 66.0;
const CAP_ACCENT_Y: f64 = 84.0;
const CAP_ACCENT_SCALE: f64 = 0.8;

/// Where accents centre on a base, when not the middle of its extent.
const ANCHORS: &[(char, f64)] = &[('c', 34.0), ('C', 43.0)];

/// (character, base, accent).
#[rustfmt::skip]
const ACCENTED: &[(char, char, &str)] = &[
    ('À', 'A', "grave"), ('Á', 'A', "acute"), ('Â', 'A', "circumflex"), ('Ã', 'A', "tilde"), ('Ä', 'A', "diaeresis"), ('Å', 'A', "ring"),
    ('Ç', 'C', "cedilla"),
    ('È', 'E', "grave"), ('É', 'E', "acute"), ('Ê', 'E', "circumflex"), ('Ë', 'E', "diaeresis"),
    ('Ì', 'I', "grave"), ('Í', 'I', "acute"), ('Î', 'I', "circumflex"), ('Ï', 'I', "diaeresis"),
    ('Ñ', 'N', "tilde"),
    ('Ò', 'O', "grave"), ('Ó', 'O', "acute"), ('Ô', 'O', "circumflex"), ('Õ', 'O', "tilde"), ('Ö', 'O', "diaeresis"),
    ('Ù', 'U', "grave"), ('Ú', 'U', "acute"), ('Û', 'U', "circumflex"), ('Ü', 'U', "diaeresis"),
    ('Ý', 'Y', "acute"),
    ('à', 'a', "grave"), ('á', 'a', "acute"), ('â', 'a', "circumflex"), ('ã', 'a', "tilde"), ('ä', 'a', "diaeresis"), ('å', 'a', "ring"),
    ('ç', 'c', "cedilla"),
    ('è', 'e', "grave"), ('é', 'e', "acute"), ('ê', 'e', "circumflex"), ('ë', 'e', "diaeresis"),
    ('ì', '\u{131}', "grave"), ('í', '\u{131}', "acute"), ('î', '\u{131}', "circumflex"), ('ï', '\u{131}', "diaeresis"),
    ('ñ', 'n', "tilde"),
    ('ò', 'o', "grave"), ('ó', 'o', "acute"), ('ô', 'o', "circumflex"), ('õ', 'o', "tilde"), ('ö', 'o', "diaeresis"),
    ('ù', 'u', "grave"), ('ú', 'u', "acute"), ('û', 'u', "circumflex"), ('ü', 'u', "diaeresis"),
    ('ý', 'y', "acute"), ('ÿ', 'y', "diaeresis"),
];

/// (character, advance, parts): glyphs built from scaled copies of others,
/// each part `(glyph, scale, dx, dy)`.
#[rustfmt::skip]
const COMPOUND: &[(char, f64, &[(char, f64, f64, f64)])] = &[
    ('¹', 34.0, &[('1', 0.5, 6.0, 30.0)]),
    ('²', 40.0, &[('2', 0.5, 4.0, 30.0)]),
    ('³', 40.0, &[('3', 0.5, 4.0, 30.0)]),
    ('¼', 92.0, &[('1', 0.5, 6.0, 30.0), ('/', 1.0, 22.0, -2.0), ('4', 0.5, 56.0, 0.0)]),
    ('½', 92.0, &[('1', 0.5, 6.0, 30.0), ('/', 1.0, 22.0, -2.0), ('2', 0.5, 56.0, 0.0)]),
    ('¾', 96.0, &[('3', 0.5, 4.0, 30.0), ('/', 1.0, 26.0, -2.0), ('4', 0.5, 60.0, 0.0)]),
];

/// Kerning pairs in design units (accented letters follow their base).
#[rustfmt::skip]
const KERNING: &[(&str, f64)] = &[
    ("AV", -7.0), ("VA", -7.0), ("AW", -5.0), ("WA", -5.0), ("AY", -7.0), ("YA", -7.0),
    ("AT", -6.0), ("TA", -6.0), ("Av", -4.0), ("Aw", -3.0), ("Ay", -4.0),
    ("LT", -8.0), ("LV", -8.0), ("LW", -6.0), ("LY", -8.0), ("Ly", -4.0),
    ("To", -9.0), ("Ta", -9.0), ("Te", -9.0), ("Tc", -9.0), ("Ts", -8.0), ("Tu", -7.0), ("Tr", -7.0),
    ("Ty", -7.0), ("Tw", -7.0), ("Tv", -7.0), ("Tz", -6.0), ("Tx", -6.0), ("T.", -9.0), ("T,", -9.0), ("T-", -6.0),
    ("Vo", -6.0), ("Va", -6.0), ("Ve", -6.0), ("V.", -9.0), ("V,", -9.0),
    ("Wo", -4.0), ("Wa", -4.0), ("We", -4.0), ("W.", -7.0), ("W,", -7.0),
    ("Yo", -8.0), ("Ya", -8.0), ("Ye", -8.0), ("Yu", -6.0), ("Y.", -10.0), ("Y,", -10.0), ("Y-", -6.0),
    ("Fa", -4.0), ("Fo", -4.0), ("Fe", -4.0), ("F.", -10.0), ("F,", -10.0),
    ("Pa", -3.0), ("Po", -3.0), ("Pe", -3.0), ("P.", -11.0), ("P,", -11.0), ("PA", -5.0),
    ("r.", -7.0), ("r,", -7.0), ("v.", -6.0), ("v,", -6.0), ("w.", -4.0), ("w,", -4.0), ("y.", -6.0), ("y,", -6.0),
    ("L'", -8.0), ("L’", -8.0), ("L\"", -8.0), ("L”", -8.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_tables_are_clean() {
        let f = font();
        assert!(f.errors.is_empty(), "{:#?}", f.errors);
    }

    #[test]
    fn tangent_helpers() {
        // Tangent from (0, 2) to the unit circle touches at +-30 degrees from
        // the top: 150 when arriving counter-clockwise, 30 clockwise.
        let (ccw, cw) = tangent_angles([0.0, 0.0], [1.0, 1.0], [0.0, 2.0]).unwrap();
        assert!((ccw - 150.0).abs() < 1e-9 && (cw - 30.0).abs() < 1e-9, "{ccw} {cw}");
        assert_eq!(directed_sweep(350.0, 10.0, 1.0), 20.0);
        assert_eq!(directed_sweep(10.0, 350.0, -1.0), -20.0);
    }
}
