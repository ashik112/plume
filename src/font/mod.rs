//! Text as geometry.
//!
//! Plume never rasterises text through a font engine. Text becomes plain
//! geometry that the rest of the engine fills or strokes like any other shape:
//!
//! * [`ttf`] reads TrueType fonts (`.ttf`, `.ttc`) and returns filled outlines
//!   (`TextShape::contours`).
//! * [`builtin`] is "plume", a stroke font compiled into the binary, and
//!   returns centre lines (`TextShape::strokes`) for the caller to thicken.
//!
//! Conventions shared by both: coordinates are y-down (like SVG), the first
//! baseline is at y = 0, x = 0 is the alignment point (see [`Align`]), and all
//! lengths are output units, the em being `LayoutOpts::size`. Curves are
//! flattened to polylines within `LayoutOpts::tolerance`.

pub mod builtin;
pub mod ttf;

/// Horizontal alignment of each line relative to x = 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    /// Lines start at x = 0.
    #[default]
    Left,
    /// Lines are centred on x = 0.
    Center,
    /// Lines end at x = 0.
    Right,
}

/// How to lay out a piece of text.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutOpts {
    /// The em size in output units (a cap height is about 0.7 of it).
    pub size: f64,
    /// Extra space between letters, as a fraction of the em (0.05 = 5 %).
    pub tracking: f64,
    /// Distance between baselines, as a multiple of `size`.
    pub line_height: f64,
    pub align: Align,
    /// Wrap lines at spaces so they stay within this width (output units).
    /// A single word wider than this stays on its own line, overflowing.
    pub max_width: Option<f64>,
    /// Largest distance a flattened curve may stray from the true curve,
    /// in output units.
    pub tolerance: f64,
}

impl Default for LayoutOpts {
    fn default() -> Self {
        LayoutOpts {
            size: 16.0,
            tracking: 0.0,
            line_height: 1.2,
            align: Align::Left,
            max_width: None,
            tolerance: 0.05,
        }
    }
}

/// One laid-out block of text as flattened geometry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextShape {
    /// Closed contours for filled text (TrueType), first point not repeated.
    /// Solid parts have positive shoelace area in these y-down coordinates
    /// (`sum of x[i]*y[i+1] - x[i+1]*y[i] > 0`), holes negative; fill nonzero.
    pub contours: Vec<Vec<[f64; 2]>>,
    /// Open centre-line strokes for the built-in stroke font; the caller
    /// thickens them (round caps and joins). A closed loop repeats its start
    /// point at the end; a dot is a stroke a hundredth of an em long.
    pub strokes: Vec<Vec<[f64; 2]>>,
    /// Advance width of the widest line.
    pub width: f64,
    /// Font ascent: positive distance above the first baseline.
    pub ascent: f64,
    /// Font descent: positive distance below the last baseline.
    pub descent: f64,
    /// Distance between baselines.
    pub line_height: f64,
    /// Number of lines after wrapping (an empty text is one empty line).
    pub lines: usize,
    /// Characters the font could not draw, in order of first appearance.
    /// TrueType draws its notdef glyph for them, the built-in font a box.
    pub missing: Vec<char>,
}

impl TextShape {
    /// Distance from the top of the first line (ascent) to the bottom of the
    /// last (descent).
    pub fn height(&self) -> f64 {
        self.ascent + self.descent + self.line_height * self.lines.saturating_sub(1) as f64
    }

    /// Bounds of all points of the geometry as `[min_x, min_y, max_x, max_y]`,
    /// or `None` when there is nothing to draw. Strokes are measured on their
    /// centre lines, so the caller adds half its stroke width.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in self.contours.iter().chain(self.strokes.iter()).flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        (b[0] <= b[2]).then_some(b)
    }
}

// ---------------------------------------------------------------------------
// Shared machinery: option clean-up, curve flattening and line layout.
// ---------------------------------------------------------------------------

/// Upper bound on the segments one curve may be cut into, so a tiny tolerance
/// or a huge size cannot make the output explode.
const MAX_CURVE_SEGMENTS: usize = 512;

/// `LayoutOpts` with every value made safe to compute with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CleanOpts {
    pub size: f64,
    /// Extra space between letters in output units.
    pub tracking: f64,
    /// Baseline-to-baseline distance in output units.
    pub line_height: f64,
    pub align: Align,
    pub max_width: Option<f64>,
    /// Flattening tolerance in output units, never zero.
    pub tolerance: f64,
}

impl LayoutOpts {
    /// Replaces non-finite or out-of-range values by safe ones, so layout
    /// never loops, divides by zero or produces NaN.
    pub(crate) fn clean(&self) -> CleanOpts {
        let size = if self.size.is_finite() && self.size > 0.0 { self.size.min(1e7) } else { 0.0 };
        let finite_or = |v: f64, d: f64| if v.is_finite() { v } else { d };
        let line_height = finite_or(self.line_height, 1.2) * size;
        // A tolerance finer than 1/10000 em only multiplies points.
        let min_tol = (size * 1e-4).max(1e-9);
        let tolerance = if self.tolerance.is_finite() && self.tolerance > 0.0 {
            self.tolerance.max(min_tol)
        } else {
            (size * 0.002).max(min_tol)
        };
        CleanOpts {
            size,
            tracking: finite_or(self.tracking, 0.0) * size,
            line_height,
            align: self.align,
            max_width: self.max_width.filter(|w| w.is_finite()),
            tolerance,
        }
    }
}

/// Appends the flattened quadratic Bézier `p0 p1 p2` to `out`, excluding
/// `p0` (already there) and including `p2` unless `skip_end`.
pub(crate) fn flatten_quad(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], tol: f64, skip_end: bool, out: &mut Vec<[f64; 2]>) {
    // The second derivative of a quadratic is the constant 2(p0 - 2p1 + p2),
    // so a uniform parameter step h strays at most h^2 |p0 - 2p1 + p2| / 4
    // from the chord. Solve for the step that keeps that within `tol`.
    let dx = p0[0] - 2.0 * p1[0] + p2[0];
    let dy = p0[1] - 2.0 * p1[1] + p2[1];
    let dd = (dx * dx + dy * dy).sqrt();
    let n = segments_for((dd / (4.0 * tol)).sqrt());
    for i in 1..=n {
        if skip_end && i == n {
            break;
        }
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        out.push([
            u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0],
            u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1],
        ]);
    }
}

/// Appends points of the elliptical arc centred on `c` with radii `r` from
/// parametric angle `a0` to `a1` (radians, either direction), excluding the
/// start point. Points are `c + (r.x cos t, r.y sin t)` in the caller's frame.
pub(crate) fn flatten_arc(c: [f64; 2], r: [f64; 2], a0: f64, a1: f64, tol: f64, out: &mut Vec<[f64; 2]>) {
    // |second derivative| <= max radius, so a step h strays at most
    // h^2 R / 8 from the chord (exact to first order for a circle).
    let rmax = r[0].abs().max(r[1].abs());
    let sweep = a1 - a0;
    let n = if rmax <= 0.0 { 1 } else { segments_for(sweep.abs() / (8.0 * tol / rmax).sqrt()) };
    for i in 1..=n {
        let t = a0 + sweep * (i as f64 / n as f64);
        out.push([c[0] + r[0] * t.cos(), c[1] + r[1] * t.sin()]);
    }
}

/// Rounds a fractional segment count up, within 1..=MAX_CURVE_SEGMENTS
/// (NaN gives 1).
fn segments_for(x: f64) -> usize {
    if x.is_nan() {
        return 1;
    }
    (x.ceil().max(1.0) as usize).min(MAX_CURVE_SEGMENTS)
}

/// Shoelace sum of a closed polygon: positive for the solid parts of glyphs
/// in Plume's y-down output convention.
pub(crate) fn signed_area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// What the shared line layout needs to know about a font.
pub(crate) trait GlyphSource {
    type Glyph: Copy;
    /// The glyph for `c` and its advance in em, or `None` if the font lacks it.
    fn lookup(&self, c: char) -> Option<(Self::Glyph, f64)>;
    /// The glyph drawn for missing characters, with its advance in em.
    fn fallback(&self) -> (Self::Glyph, f64);
    /// Adjustment of the advance between two neighbours, in em.
    fn kern(&self, left: Self::Glyph, right: Self::Glyph) -> f64;
}

/// A glyph placed on the page: `x` is its pen position, `y` its baseline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed<G> {
    pub glyph: G,
    pub x: f64,
    pub y: f64,
}

/// The result of line layout, before glyphs are turned into geometry.
pub(crate) struct Arranged<G> {
    pub glyphs: Vec<Placed<G>>,
    pub width: f64,
    pub lines: usize,
    pub missing: Vec<char>,
}

#[derive(Clone, Copy)]
struct Item<G> {
    space: bool,
    glyph: G,
    /// Advance in output units.
    adv: f64,
}

/// Breaks `text` into lines (at `\n`, and at spaces when `max_width` is set),
/// aligns them and places every glyph.
///
/// Tabs count as spaces; carriage returns, other control characters and
/// zero-width formatting characters are dropped. Spaces at a wrap point and at the end of a line take no width, so
/// alignment follows the visible text.
pub(crate) fn arrange<S: GlyphSource>(font: &S, text: &str, o: &CleanOpts) -> Arranged<S::Glyph> {
    let mut out = Arranged { glyphs: Vec::new(), width: 0.0, lines: 0, missing: Vec::new() };
    let mut seen_missing = std::collections::HashSet::new();
    for para in text.split('\n') {
        let mut items: Vec<Item<S::Glyph>> = Vec::with_capacity(para.len());
        for c in para.chars() {
            let c = if c == '\t' { ' ' } else { c };
            if c.is_control() || is_zero_width(c) {
                continue;
            }
            let (glyph, adv) = match font.lookup(c) {
                Some(g) => g,
                None => {
                    if seen_missing.insert(c) {
                        out.missing.push(c);
                    }
                    font.fallback()
                }
            };
            items.push(Item { space: c == ' ', glyph, adv: adv * o.size });
        }
        for (start, end) in break_lines(font, &items, o) {
            place_line(font, &items[start..end], o, out.lines, &mut out);
            out.lines += 1;
        }
    }
    out
}

/// Invisible formatting characters (zero-width space and joiners, word
/// joiner, byte-order mark), dropped like control characters.
fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

/// Width of a run of items: advances, kerning and tracking between them.
fn run_width<S: GlyphSource>(font: &S, run: &[Item<S::Glyph>], o: &CleanOpts) -> f64 {
    let mut w = 0.0;
    for (i, it) in run.iter().enumerate() {
        w += it.adv;
        if let Some(next) = run.get(i + 1) {
            w += o.tracking + font.kern(it.glyph, next.glyph) * o.size;
        }
    }
    w
}

/// Greedy line breaking of one paragraph; returns item ranges with trailing
/// spaces removed. Always returns at least one (possibly empty) line.
fn break_lines<S: GlyphSource>(font: &S, items: &[Item<S::Glyph>], o: &CleanOpts) -> Vec<(usize, usize)> {
    let n = items.len();
    let mut lines = Vec::new();
    let mut start = 0;
    // End of the last word placed on the current line, if any.
    let mut end: Option<usize> = None;
    // Leading spaces of the paragraph are kept as indentation.
    let mut i = 0;
    while i < n && items[i].space {
        i += 1;
    }
    while i < n {
        let word_start = i;
        while i < n && !items[i].space {
            i += 1;
        }
        let word_end = i;
        if let (Some(max), Some(e)) = (o.max_width, end) {
            if run_width(font, &items[start..word_end], o) > max {
                lines.push((start, e));
                start = word_start;
            }
        }
        end = Some(word_end);
        while i < n && items[i].space {
            i += 1;
        }
    }
    lines.push((start, end.unwrap_or(start)));
    lines
}

fn place_line<S: GlyphSource>(font: &S, run: &[Item<S::Glyph>], o: &CleanOpts, line: usize, out: &mut Arranged<S::Glyph>) {
    let w = run_width(font, run, o);
    out.width = out.width.max(w);
    let mut x = match o.align {
        Align::Left => 0.0,
        Align::Center => -w / 2.0,
        Align::Right => -w,
    };
    let y = line as f64 * o.line_height;
    for (i, it) in run.iter().enumerate() {
        if !it.space {
            out.glyphs.push(Placed { glyph: it.glyph, x, y });
        }
        x += it.adv;
        if let Some(next) = run.get(i + 1) {
            x += o.tracking + font.kern(it.glyph, next.glyph) * o.size;
        }
    }
}
