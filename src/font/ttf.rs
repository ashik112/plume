//! TrueType fonts: outlines, metrics, character mapping and kerning.
//!
//! Reads `.ttf` files and `.ttc` collections with TrueType (`glyf`) outlines.
//! Every read is bounds-checked: corrupt or truncated data gives an `Err`
//! from [`Font::parse`], or an empty glyph later, never a panic.
//!
//! Supported tables: `head`, `maxp`, `hhea`, `hmtx`, `loca` (short and long),
//! `glyf` (simple and composite glyphs), `cmap` (formats 0, 4, 6 and 12),
//! `kern` (format 0, Microsoft and Apple headers) and `GPOS` pair kerning
//! (lookup type 2, formats 1 and 2, also behind extension lookups).
//! CFF-flavoured OpenType (`OTTO`) is rejected.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{arrange, flatten_quad, signed_area, GlyphSource, LayoutOpts, TextShape};

// ---------------------------------------------------------------------------
// Bounds-checked big-endian reads.
// ---------------------------------------------------------------------------

fn rd_u8(d: &[u8], off: usize) -> Option<u8> {
    d.get(off).copied()
}

fn rd_u16(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn rd_i16(d: &[u8], off: usize) -> Option<i16> {
    rd_u16(d, off).map(|v| v as i16)
}

fn rd_u32(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// A 2.14 fixed-point number as used by composite glyph transforms.
fn rd_f2dot14(d: &[u8], off: usize) -> Option<f64> {
    rd_i16(d, off).map(|v| v as f64 / 16384.0)
}

const fn tag(t: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*t)
}

/// Where a table lives in the file (already clamped to the file).
#[derive(Clone, Copy, Debug)]
struct Span {
    off: usize,
    len: usize,
}

/// The cmap subtable chosen at parse time.
#[derive(Clone, Copy, Debug)]
struct Cmap {
    /// Absolute offset of the subtable.
    off: usize,
    format: u16,
    kind: CmapKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CmapKind {
    Unicode,
    /// Windows symbol fonts map their characters at U+F000 + byte.
    Symbol,
    /// Mac Roman agrees with Unicode only below 128.
    MacRoman,
}

/// A point of a TrueType outline in font units (y-up).
#[derive(Clone, Copy, Debug)]
struct Pt {
    x: f64,
    y: f64,
    on: bool,
}

/// Composite glyphs may nest at most this deep (also stops reference cycles).
const MAX_COMPONENT_DEPTH: u32 = 8;
/// Components and points one glyph may expand to, so a hostile font cannot
/// make a single glyph cost unbounded time or memory.
const MAX_COMPONENTS: usize = 2048;
const MAX_POINTS: usize = 200_000;

const CFF_ERROR: &str = "CFF fonts are not supported; use a .ttf";

/// A parsed TrueType font. Cheap to query; holds the file bytes.
pub struct Font {
    data: Vec<u8>,
    units_per_em: u16,
    num_glyphs: u16,
    long_loca: bool,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    num_hmetrics: u16,
    loca: Span,
    glyf: Span,
    hmtx: Span,
    cmap: Cmap,
    kern: Option<Span>,
    /// GPOS pair-adjustment subtables (absolute offsets) of the `kern`
    /// feature, grouped by lookup in lookup order.
    gpos_kern: Vec<Vec<usize>>,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("units_per_em", &self.units_per_em)
            .field("num_glyphs", &self.num_glyphs)
            .field("bytes", &self.data.len())
            .finish()
    }
}

impl Font {
    /// Parses a `.ttf`, or the first font of a `.ttc` collection.
    pub fn parse(bytes: Vec<u8>) -> Result<Font, String> {
        Font::parse_index(bytes, 0)
    }

    /// Reads and parses a font file (the first font of a collection).
    pub fn load(path: impl AsRef<Path>) -> Result<Font, String> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read font {}: {e}", path.display()))?;
        Font::parse(bytes)
    }

    /// Number of fonts in `bytes`: the count of a `.ttc` collection, 1 for a
    /// single font, 0 if it is not a font file at all.
    pub fn collection_len(bytes: &[u8]) -> usize {
        match rd_u32(bytes, 0) {
            Some(t) if t == tag(b"ttcf") => rd_u32(bytes, 8).unwrap_or(0) as usize,
            Some(0x0001_0000) | Some(0x7472_7565) | Some(0x4F54_544F) => 1,
            _ => 0,
        }
    }

    /// Parses font number `index` of a `.ttc` collection (index 0 also
    /// accepts a plain `.ttf`).
    pub fn parse_index(bytes: Vec<u8>, index: u32) -> Result<Font, String> {
        let d = &bytes[..];
        let first = rd_u32(d, 0).ok_or("not a font: the file is too short")?;
        let dir = if first == tag(b"ttcf") {
            let count = rd_u32(d, 8).ok_or("truncated font collection header")?;
            if index >= count {
                return Err(format!("font index {index} is out of range: the collection holds {count} fonts"));
            }
            let at = 12usize.checked_add(4 * index as usize).ok_or("bad font index")?;
            rd_u32(d, at).ok_or("truncated font collection header")? as usize
        } else if index != 0 {
            return Err(format!("font index {index} is out of range: the file holds a single font"));
        } else {
            0
        };

        let version = rd_u32(d, dir).ok_or("truncated font header")?;
        if version == tag(b"OTTO") {
            return Err(CFF_ERROR.into());
        }
        if version != 0x0001_0000 && version != tag(b"true") {
            return Err("not a TrueType font (unknown sfnt version)".into());
        }

        let num_tables = rd_u16(d, dir + 4).ok_or("truncated font header")? as usize;
        let mut tables: HashMap<u32, Span> = HashMap::new();
        for i in 0..num_tables {
            let rec = dir + 12 + 16 * i;
            let (t, off, len) = match (rd_u32(d, rec), rd_u32(d, rec + 8), rd_u32(d, rec + 12)) {
                (Some(t), Some(o), Some(l)) => (t, o as usize, l as usize),
                _ => return Err("truncated table directory".into()),
            };
            if off > d.len() {
                return Err(format!("table '{}' starts past the end of the file", tag_name(t)));
            }
            // Clamp slightly-too-long tables (a common harmless defect).
            tables.entry(t).or_insert(Span { off, len: len.min(d.len() - off) });
        }

        let need = |t: &[u8; 4]| -> Result<Span, String> {
            tables.get(&tag(t)).copied().ok_or_else(|| {
                if tables.contains_key(&tag(b"CFF ")) || tables.contains_key(&tag(b"CFF2")) {
                    CFF_ERROR.to_string()
                } else {
                    format!("missing required table '{}'", String::from_utf8_lossy(t))
                }
            })
        };
        let head = need(b"head")?;
        let maxp = need(b"maxp")?;
        let hhea = need(b"hhea")?;
        let hmtx = need(b"hmtx")?;
        let loca = need(b"loca")?;
        let glyf = need(b"glyf")?;
        let cmap_t = need(b"cmap")?;

        let units_per_em = rd_u16(d, head.off + 18).filter(|_| head.len >= 54).ok_or("truncated 'head' table")?;
        if !(16..=16384).contains(&units_per_em) {
            return Err(format!("bad unitsPerEm {units_per_em} in 'head'"));
        }
        let long_loca = match rd_i16(d, head.off + 50) {
            Some(0) => false,
            Some(1) => true,
            _ => return Err("bad indexToLocFormat in 'head'".into()),
        };
        let num_glyphs = rd_u16(d, maxp.off + 4).filter(|_| maxp.len >= 6).ok_or("truncated 'maxp' table")?;
        if num_glyphs == 0 {
            return Err("the font has no glyphs".into());
        }
        if hhea.len < 36 {
            return Err("truncated 'hhea' table".into());
        }
        let ascender = rd_i16(d, hhea.off + 4).unwrap_or(0);
        let descender = rd_i16(d, hhea.off + 6).unwrap_or(0);
        let line_gap = rd_i16(d, hhea.off + 8).unwrap_or(0);
        let declared = rd_u16(d, hhea.off + 34).unwrap_or(0);
        let num_hmetrics = declared.min((hmtx.len / 4).min(u16::MAX as usize) as u16);
        if num_hmetrics == 0 {
            return Err("no horizontal metrics in 'hmtx'".into());
        }

        let cmap = choose_cmap(d, cmap_t).ok_or("no usable Unicode 'cmap' subtable")?;
        let kern = tables.get(&tag(b"kern")).copied();
        let gpos_kern = tables.get(&tag(b"GPOS")).map(|g| gpos_kern_subtables(d, *g)).unwrap_or_default();

        let mut font = Font {
            data: Vec::new(),
            units_per_em,
            num_glyphs,
            long_loca,
            ascender,
            descender,
            line_gap,
            num_hmetrics,
            loca,
            glyf,
            hmtx,
            cmap,
            kern,
            gpos_kern,
        };
        // A font with no vertical metrics in 'hhea' falls back on its bounds.
        if font.ascender == 0 && font.descender == 0 {
            font.ascender = rd_i16(d, head.off + 42).unwrap_or(units_per_em as i16);
            font.descender = rd_i16(d, head.off + 38).unwrap_or(0);
        }
        font.data = bytes;
        Ok(font)
    }

    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    pub fn num_glyphs(&self) -> u16 {
        self.num_glyphs
    }

    /// Typographic ascender, line gap and descender in font units
    /// (descender negative, as stored in 'hhea').
    pub fn vertical_metrics(&self) -> (i16, i16, i16) {
        (self.ascender, self.line_gap, self.descender)
    }

    /// The glyph for a character, 0 (notdef) when the font lacks it.
    pub fn glyph_index(&self, c: char) -> u16 {
        let cp = c as u32;
        let g = match self.cmap.kind {
            CmapKind::Unicode => self.cmap_lookup(cp),
            CmapKind::Symbol => match self.cmap_lookup(cp) {
                0 if cp < 0x100 => self.cmap_lookup(0xF000 + cp),
                g => g,
            },
            CmapKind::MacRoman if cp < 0x80 => self.cmap_lookup(cp),
            CmapKind::MacRoman => 0,
        };
        if g < self.num_glyphs {
            g
        } else {
            0
        }
    }

    /// Advance width of a glyph in font units.
    pub fn advance(&self, gid: u16) -> u16 {
        let i = gid.min(self.num_hmetrics - 1) as usize;
        rd_u16(&self.data, self.hmtx.off + 4 * i).unwrap_or(0)
    }

    /// Kerning between two glyphs in font units (negative pulls them
    /// together): GPOS pair adjustment when the font has it, else 'kern'.
    pub fn kerning(&self, left: u16, right: u16) -> i32 {
        if !self.gpos_kern.is_empty() {
            self.gpos_kerning(left, right)
        } else {
            self.kern_table(left, right).unwrap_or(0)
        }
    }

    /// The flattened outline of one glyph: contours in output units for an
    /// em of `size`, y-down, pen at the origin, baseline at y = 0.
    pub fn glyph_outline(&self, gid: u16, size: f64, tolerance: f64) -> Vec<Vec<[f64; 2]>> {
        let o = LayoutOpts { size, tolerance, ..LayoutOpts::default() }.clean();
        self.outline_scaled(gid, o.size / self.units_per_em as f64, o.tolerance)
    }

    /// Lays out `text` (see [`LayoutOpts`]) as filled contours.
    pub fn layout(&self, text: &str, opts: &LayoutOpts) -> TextShape {
        let o = opts.clean();
        let laid = arrange(self, text, &o);
        let scale = o.size / self.units_per_em as f64;
        let mut cache: HashMap<u16, Vec<Vec<[f64; 2]>>> = HashMap::new();
        let mut contours = Vec::new();
        for g in &laid.glyphs {
            let outline = cache.entry(g.glyph).or_insert_with(|| self.outline_scaled(g.glyph, scale, o.tolerance));
            for c in outline.iter() {
                contours.push(c.iter().map(|p| [p[0] + g.x, p[1] + g.y]).collect());
            }
        }
        TextShape {
            contours,
            strokes: Vec::new(),
            width: laid.width,
            ascent: self.ascender as f64 * scale,
            descent: -(self.descender as f64) * scale,
            line_height: o.line_height,
            lines: laid.lines,
            missing: laid.missing,
        }
    }

    // -----------------------------------------------------------------------
    // Outlines
    // -----------------------------------------------------------------------

    /// Flattened contours of a glyph at `scale` output units per font unit.
    fn outline_scaled(&self, gid: u16, scale: f64, tol: f64) -> Vec<Vec<[f64; 2]>> {
        let mut raw = Vec::new();
        let mut budget = MAX_COMPONENTS;
        if self.glyph_points(gid, 0, &mut budget, &mut raw).is_none() {
            return Vec::new(); // corrupt glyph: draw nothing
        }
        let mut contours: Vec<Vec<[f64; 2]>> = Vec::with_capacity(raw.len());
        for pts in &raw {
            let mut poly = Vec::with_capacity(pts.len() * 2);
            flatten_contour(pts, scale, tol, &mut poly);
            poly.dedup();
            while poly.len() > 1 && poly.first() == poly.last() {
                poly.pop();
            }
            if poly.len() >= 3 {
                contours.push(poly);
            }
        }
        // TrueType draws outer contours clockwise in its y-up space, which is
        // positive shoelace area once y points down, holes the reverse. A
        // glyph whose total is negative was drawn backwards: flip it whole.
        let total: f64 = contours.iter().map(|c| signed_area(c)).sum();
        if total < 0.0 {
            for c in &mut contours {
                c.reverse();
            }
        }
        contours
    }

    /// The bytes of a glyph's 'glyf' entry, or `None` for an empty glyph.
    fn glyph_data(&self, gid: u16) -> Option<&[u8]> {
        if gid >= self.num_glyphs {
            return None;
        }
        let d = &self.data;
        let i = gid as usize;
        if self.loca.len < if self.long_loca { 4 * i + 8 } else { 2 * i + 4 } {
            return None;
        }
        let (start, end) = if self.long_loca {
            (rd_u32(d, self.loca.off + 4 * i)? as usize, rd_u32(d, self.loca.off + 4 * i + 4)? as usize)
        } else {
            (rd_u16(d, self.loca.off + 2 * i)? as usize * 2, rd_u16(d, self.loca.off + 2 * i + 2)? as usize * 2)
        };
        if end <= start || end > self.glyf.len {
            return None;
        }
        d.get(self.glyf.off + start..self.glyf.off + end)
    }

    /// Appends the contours of `gid` (font units, y-up) to `out`.
    /// `None` means the glyph data is corrupt.
    fn glyph_points(&self, gid: u16, depth: u32, budget: &mut usize, out: &mut Vec<Vec<Pt>>) -> Option<()> {
        if depth > MAX_COMPONENT_DEPTH {
            return None;
        }
        let Some(g) = self.glyph_data(gid) else {
            return Some(()); // empty glyph, such as a space
        };
        let n_contours = rd_i16(g, 0)?;
        if n_contours >= 0 {
            simple_glyph(g, n_contours as usize, out)?;
        } else {
            self.composite_glyph(g, depth, budget, out)?;
        }
        let total: usize = out.iter().map(Vec::len).sum();
        (total <= MAX_POINTS).then_some(())
    }

    fn composite_glyph(&self, g: &[u8], depth: u32, budget: &mut usize, out: &mut Vec<Vec<Pt>>) -> Option<()> {
        const ARG_WORDS: u16 = 0x0001;
        const ARGS_ARE_XY: u16 = 0x0002;
        const HAVE_SCALE: u16 = 0x0008;
        const MORE_COMPONENTS: u16 = 0x0020;
        const HAVE_XY_SCALE: u16 = 0x0040;
        const HAVE_2X2: u16 = 0x0080;
        const SCALED_OFFSET: u16 = 0x0800;
        const UNSCALED_OFFSET: u16 = 0x1000;

        let base = out.len(); // this composite's contours start here
        let mut pos = 10;
        loop {
            *budget = budget.checked_sub(1)?;
            let flags = rd_u16(g, pos)?;
            let child = rd_u16(g, pos + 2)?;
            pos += 4;
            // Arguments: an x/y offset (signed) or two point numbers (unsigned).
            let (arg1, arg2) = match (flags & ARG_WORDS != 0, flags & ARGS_ARE_XY != 0) {
                (true, true) => (rd_i16(g, pos)? as i32, rd_i16(g, pos + 2)? as i32),
                (true, false) => (rd_u16(g, pos)? as i32, rd_u16(g, pos + 2)? as i32),
                (false, true) => (rd_u8(g, pos)? as i8 as i32, rd_u8(g, pos + 1)? as i8 as i32),
                (false, false) => (rd_u8(g, pos)? as i32, rd_u8(g, pos + 1)? as i32),
            };
            pos += if flags & ARG_WORDS != 0 { 4 } else { 2 };
            // Transform [a c; b d]: x' = a x + c y, y' = b x + d y.
            let (mut a, mut b, mut c, mut dd) = (1.0, 0.0, 0.0, 1.0);
            if flags & HAVE_SCALE != 0 {
                a = rd_f2dot14(g, pos)?;
                dd = a;
                pos += 2;
            } else if flags & HAVE_XY_SCALE != 0 {
                a = rd_f2dot14(g, pos)?;
                dd = rd_f2dot14(g, pos + 2)?;
                pos += 4;
            } else if flags & HAVE_2X2 != 0 {
                a = rd_f2dot14(g, pos)?;
                b = rd_f2dot14(g, pos + 2)?;
                c = rd_f2dot14(g, pos + 4)?;
                dd = rd_f2dot14(g, pos + 6)?;
                pos += 8;
            }

            let first = out.len();
            self.glyph_points(child, depth + 1, budget, out)?;
            for p in out[first..].iter_mut().flatten() {
                let (x, y) = (p.x, p.y);
                p.x = a * x + c * y;
                p.y = b * x + dd * y;
            }
            let (dx, dy) = if flags & ARGS_ARE_XY != 0 {
                let (x, y) = (arg1 as f64, arg2 as f64);
                // Microsoft's default is an unscaled offset; Apple's is scaled.
                if flags & SCALED_OFFSET != 0 && flags & UNSCALED_OFFSET == 0 {
                    (a * x + c * y, b * x + dd * y)
                } else {
                    (x, y)
                }
            } else {
                // Point matching: move the child so its point `arg2` lands on
                // point `arg1` of the components placed so far.
                let p = nth_point(&out[base..first], arg1 as usize)?;
                let q = nth_point(&out[first..], arg2 as usize)?;
                (p.x - q.x, p.y - q.y)
            };
            let mirrored = a * dd - b * c < 0.0;
            for contour in &mut out[first..] {
                for p in contour.iter_mut() {
                    p.x += dx;
                    p.y += dy;
                }
                // A mirroring transform reverses the winding; undo that.
                if mirrored {
                    contour.reverse();
                }
            }
            if flags & MORE_COMPONENTS == 0 {
                return Some(());
            }
        }
    }

    // -----------------------------------------------------------------------
    // Character mapping
    // -----------------------------------------------------------------------

    fn cmap_lookup(&self, cp: u32) -> u16 {
        let d = &self.data[..];
        let s = self.cmap.off;
        let g = match self.cmap.format {
            0 if cp < 256 => rd_u8(d, s + 6 + cp as usize).map(u16::from),
            4 => cmap_format4(d, s, cp),
            6 => (|| {
                let first = rd_u16(d, s + 6)? as u32;
                let count = rd_u16(d, s + 8)? as u32;
                if cp < first || cp - first >= count {
                    return None;
                }
                rd_u16(d, s + 10 + 2 * (cp - first) as usize)
            })(),
            12 => cmap_format12(d, s, cp),
            _ => None,
        };
        g.unwrap_or(0)
    }

    // -----------------------------------------------------------------------
    // Kerning
    // -----------------------------------------------------------------------

    /// Kerning from the old 'kern' table (format 0 subtables).
    fn kern_table(&self, left: u16, right: u16) -> Option<i32> {
        let t = self.kern?;
        let d = self.data.get(t.off..t.off + t.len)?;
        let mut total = 0i32;
        if rd_u16(d, 0)? == 0 {
            // Microsoft header: u16 version, u16 count; u16 length, u16 coverage.
            let count = rd_u16(d, 2)?;
            let mut pos = 4usize;
            for _ in 0..count {
                let length = rd_u16(d, pos + 2)? as usize;
                let coverage = rd_u16(d, pos + 4)?;
                let horizontal = coverage & 1 != 0;
                let minimum_or_cross = coverage & 0x6 != 0;
                if coverage >> 8 == 0 && horizontal && !minimum_or_cross {
                    if let Some(v) = kern_format0(d, pos + 6, left, right) {
                        if coverage & 0x8 != 0 {
                            total = v; // override
                        } else {
                            total += v;
                        }
                    }
                }
                if length < 6 {
                    break;
                }
                pos += length;
            }
        } else if rd_u32(d, 0)? == 0x0001_0000 {
            // Apple header: u32 version, u32 count; u32 length, u16 coverage, u16 tuple.
            let count = rd_u32(d, 4)?.min(64);
            let mut pos = 8usize;
            for _ in 0..count {
                let length = rd_u32(d, pos)? as usize;
                let coverage = rd_u16(d, pos + 4)?;
                // Low byte: format; high bits: vertical, cross-stream, variation.
                if coverage & 0xFF == 0 && coverage & 0xE000 == 0 {
                    if let Some(v) = kern_format0(d, pos + 8, left, right) {
                        total += v;
                    }
                }
                if length < 8 {
                    break;
                }
                pos = pos.checked_add(length)?;
            }
        }
        Some(total)
    }

    /// Kerning from GPOS pair adjustment: within each lookup the first
    /// subtable that applies wins; lookups add up.
    fn gpos_kerning(&self, left: u16, right: u16) -> i32 {
        let d = &self.data[..];
        let mut total = 0;
        for lookup in &self.gpos_kern {
            for &sub in lookup {
                if let Some(v) = pair_adjustment(d, sub, left, right) {
                    total += v;
                    break;
                }
            }
        }
        total
    }
}

impl GlyphSource for Font {
    type Glyph = u16;

    fn lookup(&self, c: char) -> Option<(u16, f64)> {
        let g = self.glyph_index(c);
        (g != 0).then(|| (g, self.advance(g) as f64 / self.units_per_em as f64))
    }

    fn fallback(&self) -> (u16, f64) {
        (0, self.advance(0) as f64 / self.units_per_em as f64)
    }

    fn kern(&self, left: u16, right: u16) -> f64 {
        self.kerning(left, right) as f64 / self.units_per_em as f64
    }
}

fn tag_name(t: u32) -> String {
    String::from_utf8_lossy(&t.to_be_bytes()).into_owned()
}

/// Reads a simple glyph's contours (font units, y-up).
fn simple_glyph(g: &[u8], n_contours: usize, out: &mut Vec<Vec<Pt>>) -> Option<()> {
    if n_contours == 0 {
        return Some(());
    }
    let mut pos = 10;
    let mut ends = Vec::with_capacity(n_contours);
    for _ in 0..n_contours {
        let e = rd_u16(g, pos)? as usize;
        // End points must increase strictly.
        if ends.last().is_some_and(|&prev| e <= prev) {
            return None;
        }
        ends.push(e);
        pos += 2;
    }
    let n_points = ends.last().map_or(0, |e| e + 1);
    let instructions = rd_u16(g, pos)? as usize;
    pos += 2 + instructions;

    const ON_CURVE: u8 = 0x01;
    const X_SHORT: u8 = 0x02;
    const Y_SHORT: u8 = 0x04;
    const REPEAT: u8 = 0x08;
    const X_SAME_OR_POSITIVE: u8 = 0x10;
    const Y_SAME_OR_POSITIVE: u8 = 0x20;

    let mut flags = Vec::with_capacity(n_points);
    while flags.len() < n_points {
        let f = rd_u8(g, pos)?;
        pos += 1;
        flags.push(f);
        if f & REPEAT != 0 {
            let r = rd_u8(g, pos)? as usize;
            pos += 1;
            for _ in 0..r.min(n_points - flags.len()) {
                flags.push(f);
            }
        }
    }
    let mut read_coords = |short: u8, same_or_pos: u8| -> Option<Vec<f64>> {
        let mut v = 0i64;
        let mut coords = Vec::with_capacity(n_points);
        for &f in &flags {
            if f & short != 0 {
                let b = rd_u8(g, pos)? as i64;
                pos += 1;
                v += if f & same_or_pos != 0 { b } else { -b };
            } else if f & same_or_pos == 0 {
                v += rd_i16(g, pos)? as i64;
                pos += 2;
            }
            coords.push(v as f64);
        }
        Some(coords)
    };
    let xs = read_coords(X_SHORT, X_SAME_OR_POSITIVE)?;
    let ys = read_coords(Y_SHORT, Y_SAME_OR_POSITIVE)?;

    let mut start = 0;
    for &end in &ends {
        out.push((start..=end).map(|k| Pt { x: xs[k], y: ys[k], on: flags[k] & ON_CURVE != 0 }).collect());
        start = end + 1;
    }
    Some(())
}

/// The `n`-th point counting through `contours` in order.
fn nth_point(contours: &[Vec<Pt>], mut n: usize) -> Option<Pt> {
    for c in contours {
        if n < c.len() {
            return Some(c[n]);
        }
        n -= c.len();
    }
    None
}

/// Flattens one quadratic TrueType contour into output units: scaled, y
/// flipped to point down. Implied on-curve points between two consecutive
/// off-curve points are exactly their midpoints.
fn flatten_contour(pts: &[Pt], scale: f64, tol: f64, out: &mut Vec<[f64; 2]>) {
    let n = pts.len();
    if n == 0 {
        return;
    }
    let tp = |p: &Pt| [p.x * scale, -p.y * scale];
    let mid = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // Start on an on-curve point; with none at all, on the implied midpoint
    // between the last and first points.
    let first_on = pts.iter().position(|p| p.on);
    let (start, first_visit, visits) = match first_on {
        Some(i) => (tp(&pts[i]), i + 1, n - 1),
        None => (mid(tp(&pts[n - 1]), tp(&pts[0])), 0, n),
    };
    out.push(start);
    let mut cur = start;
    let mut ctrl: Option<[f64; 2]> = None;
    for k in 0..visits {
        let p = &pts[(first_visit + k) % n];
        let q = tp(p);
        if p.on {
            match ctrl.take() {
                Some(c) => flatten_quad(cur, c, q, tol, false, out),
                None => out.push(q),
            }
            cur = q;
        } else {
            if let Some(c) = ctrl {
                let m = mid(c, q);
                flatten_quad(cur, c, m, tol, false, out);
                cur = m;
            }
            ctrl = Some(q);
        }
    }
    // Close back to the start (the start point itself is not repeated).
    if let Some(c) = ctrl {
        flatten_quad(cur, c, start, tol, true, out);
    }
}

// ---------------------------------------------------------------------------
// cmap
// ---------------------------------------------------------------------------

/// Picks the best supported subtable: Windows full Unicode (3/10), Windows
/// BMP (3/1), any Unicode platform (0/x, newer encodings first), then Windows
/// symbol (3/0) and Mac Roman (1/0) as last resorts.
fn choose_cmap(d: &[u8], t: Span) -> Option<Cmap> {
    let count = rd_u16(d, t.off + 2)? as usize;
    let mut best: Option<(u32, Cmap)> = None;
    for i in 0..count {
        let rec = t.off + 4 + 8 * i;
        let (Some(platform), Some(encoding), Some(offset)) = (rd_u16(d, rec), rd_u16(d, rec + 2), rd_u32(d, rec + 4)) else {
            break;
        };
        let off = t.off.checked_add(offset as usize)?;
        let Some(format) = rd_u16(d, off) else { continue };
        if !matches!(format, 0 | 4 | 6 | 12) {
            continue;
        }
        let (score, kind) = match (platform, encoding) {
            (3, 10) => (100, CmapKind::Unicode),
            (3, 1) => (90, CmapKind::Unicode),
            (0, e) => (50 + e.min(30) as u32, CmapKind::Unicode),
            (3, 0) => (20, CmapKind::Symbol),
            (1, 0) => (10, CmapKind::MacRoman),
            _ => continue,
        };
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, Cmap { off, format, kind }));
        }
    }
    best.map(|(_, c)| c)
}

fn cmap_format4(d: &[u8], s: usize, cp: u32) -> Option<u16> {
    if cp > 0xFFFF {
        return None;
    }
    let seg_x2 = rd_u16(d, s + 6)? as usize;
    let segs = seg_x2 / 2;
    let ends = s + 14;
    let starts = ends + seg_x2 + 2; // skip reservedPad
    let deltas = starts + seg_x2;
    let ranges = deltas + seg_x2;
    // First segment whose end code is >= cp.
    let (mut lo, mut hi) = (0, segs);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if (rd_u16(d, ends + 2 * mid)? as u32) < cp {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= segs {
        return None;
    }
    let start = rd_u16(d, starts + 2 * lo)? as u32;
    if cp < start {
        return None;
    }
    let delta = rd_u16(d, deltas + 2 * lo)?;
    let range_offset = rd_u16(d, ranges + 2 * lo)? as usize;
    if range_offset == 0 {
        return Some((cp as u16).wrapping_add(delta));
    }
    // idRangeOffset is relative to its own position in the array.
    let at = ranges + 2 * lo + range_offset + 2 * (cp - start) as usize;
    match rd_u16(d, at)? {
        0 => None,
        g => Some(g.wrapping_add(delta)),
    }
}

fn cmap_format12(d: &[u8], s: usize, cp: u32) -> Option<u16> {
    let groups = s + 16;
    let n = (rd_u32(d, s + 12)? as usize).min(d.len().saturating_sub(groups) / 12);
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let g = groups + 12 * mid;
        let (start, end) = (rd_u32(d, g)?, rd_u32(d, g + 4)?);
        if cp < start {
            hi = mid;
        } else if cp > end {
            lo = mid + 1;
        } else {
            let gid = rd_u32(d, g + 8)?.checked_add(cp - start)?;
            return u16::try_from(gid).ok();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Kerning tables
// ---------------------------------------------------------------------------

/// Binary search of a 'kern' format 0 subtable body starting at `s`.
fn kern_format0(d: &[u8], s: usize, left: u16, right: u16) -> Option<i32> {
    let pairs = s + 8;
    // The stored subtable length overflows in big fonts; trust nPairs,
    // clamped to the bytes actually present.
    let n = (rd_u16(d, s)? as usize).min(d.len().saturating_sub(pairs) / 6);
    let key = (left as u32) << 16 | right as u32;
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let k = rd_u32(d, pairs + 6 * mid)?;
        match k.cmp(&key) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return rd_i16(d, pairs + 6 * mid + 4).map(i32::from),
        }
    }
    None
}

/// Finds the pair-adjustment subtables of the GPOS 'kern' feature, for the
/// Latin script (else the default script, else any script). Returns absolute
/// offsets grouped by lookup; empty on any inconsistency.
fn gpos_kern_subtables(d: &[u8], t: Span) -> Vec<Vec<usize>> {
    (|| -> Option<Vec<Vec<usize>>> {
        let g = t.off;
        let scripts = g + rd_u16(d, g + 4)? as usize;
        let features = g + rd_u16(d, g + 6)? as usize;
        let lookups = g + rd_u16(d, g + 8)? as usize;

        // Feature indices of the default language system of 'latn' or 'DFLT'.
        let mut feature_ids: Option<Vec<usize>> = None;
        let script_count = rd_u16(d, scripts)? as usize;
        for want in [tag(b"latn"), tag(b"DFLT")] {
            for i in 0..script_count {
                let rec = scripts + 2 + 6 * i;
                if rd_u32(d, rec)? != want {
                    continue;
                }
                let script = scripts + rd_u16(d, rec + 4)? as usize;
                let default_lang = rd_u16(d, script)? as usize;
                if default_lang == 0 {
                    continue;
                }
                let lang = script + default_lang;
                let n = rd_u16(d, lang + 4)? as usize;
                feature_ids = Some((0..n).filter_map(|k| rd_u16(d, lang + 6 + 2 * k).map(usize::from)).collect());
                break;
            }
            if feature_ids.is_some() {
                break;
            }
        }
        let feature_count = rd_u16(d, features)? as usize;
        let feature_ids = feature_ids.unwrap_or_else(|| (0..feature_count).collect());

        let mut lookup_ids = Vec::new();
        for fi in feature_ids {
            if fi >= feature_count {
                continue;
            }
            let rec = features + 2 + 6 * fi;
            if rd_u32(d, rec)? != tag(b"kern") {
                continue;
            }
            let feature = features + rd_u16(d, rec + 4)? as usize;
            let n = rd_u16(d, feature + 2)? as usize;
            for k in 0..n {
                lookup_ids.push(rd_u16(d, feature + 4 + 2 * k)? as usize);
            }
        }
        lookup_ids.sort_unstable();
        lookup_ids.dedup();

        let lookup_count = rd_u16(d, lookups)? as usize;
        let mut out = Vec::new();
        let mut total = 0;
        for li in lookup_ids {
            if li >= lookup_count {
                continue;
            }
            let lookup = lookups + rd_u16(d, lookups + 2 + 2 * li)? as usize;
            let kind = rd_u16(d, lookup)?;
            let n = rd_u16(d, lookup + 4)? as usize;
            let mut subs = Vec::new();
            for k in 0..n {
                let mut sub = lookup + rd_u16(d, lookup + 6 + 2 * k)? as usize;
                if kind == 9 {
                    // Extension: format 1, real lookup type, 32-bit offset.
                    if rd_u16(d, sub)? != 1 || rd_u16(d, sub + 2)? != 2 {
                        continue;
                    }
                    sub = sub.checked_add(rd_u32(d, sub + 4)? as usize)?;
                } else if kind != 2 {
                    continue;
                }
                if matches!(rd_u16(d, sub), Some(1) | Some(2)) {
                    subs.push(sub);
                }
            }
            total += subs.len();
            if total > 4096 {
                break;
            }
            if !subs.is_empty() {
                out.push(subs);
            }
        }
        Some(out)
    })()
    .unwrap_or_default()
}

/// Size in bytes of a GPOS value record with this format.
fn value_record_size(format: u16) -> usize {
    2 * (format & 0xFF).count_ones() as usize
}

/// X advance adjustment stored in the value record at `at`.
fn value_x_advance(d: &[u8], at: usize, format: u16) -> Option<i32> {
    if format & 0x4 == 0 {
        return Some(0);
    }
    let skip = 2 * (format & 0x3).count_ones() as usize;
    rd_i16(d, at + skip).map(i32::from)
}

/// The first glyph's x-advance adjustment if this PairPos subtable applies
/// to the pair, `None` if it does not (so the next subtable is tried).
fn pair_adjustment(d: &[u8], sub: usize, left: u16, right: u16) -> Option<i32> {
    let format = rd_u16(d, sub)?;
    let coverage = sub + rd_u16(d, sub + 2)? as usize;
    let vf1 = rd_u16(d, sub + 4)?;
    let vf2 = rd_u16(d, sub + 6)?;
    let ci = coverage_index(d, coverage, left)?;
    let rec_size = value_record_size(vf1) + value_record_size(vf2);
    match format {
        1 => {
            let count = rd_u16(d, sub + 8)? as usize;
            if ci >= count {
                return None;
            }
            let set = sub + rd_u16(d, sub + 10 + 2 * ci)? as usize;
            let n = rd_u16(d, set)? as usize;
            let stride = 2 + rec_size;
            let (mut lo, mut hi) = (0, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = set + 2 + stride * mid;
                let second = rd_u16(d, rec)?;
                match second.cmp(&right) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => return value_x_advance(d, rec + 2, vf1),
                }
            }
            None
        }
        2 => {
            let class1 = class_of(d, sub + rd_u16(d, sub + 8)? as usize, left) as usize;
            let class2 = class_of(d, sub + rd_u16(d, sub + 10)? as usize, right) as usize;
            let (n1, n2) = (rd_u16(d, sub + 12)? as usize, rd_u16(d, sub + 14)? as usize);
            if class1 >= n1 || class2 >= n2 {
                return None;
            }
            value_x_advance(d, sub + 16 + (class1 * n2 + class2) * rec_size, vf1)
        }
        _ => None,
    }
}

/// Index of `g` in an OpenType coverage table.
fn coverage_index(d: &[u8], cov: usize, g: u16) -> Option<usize> {
    let count = rd_u16(d, cov + 2)? as usize;
    match rd_u16(d, cov)? {
        1 => {
            let (mut lo, mut hi) = (0, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                match rd_u16(d, cov + 4 + 2 * mid)?.cmp(&g) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => return Some(mid),
                }
            }
            None
        }
        2 => {
            let (mut lo, mut hi) = (0, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let r = cov + 4 + 6 * mid;
                let (start, end) = (rd_u16(d, r)?, rd_u16(d, r + 2)?);
                if g < start {
                    hi = mid;
                } else if g > end {
                    lo = mid + 1;
                } else {
                    return Some(rd_u16(d, r + 4)? as usize + (g - start) as usize);
                }
            }
            None
        }
        _ => None,
    }
}

/// Class of `g` in an OpenType class definition table (0 when unlisted).
fn class_of(d: &[u8], cd: usize, g: u16) -> u16 {
    (|| -> Option<u16> {
        match rd_u16(d, cd)? {
            1 => {
                let start = rd_u16(d, cd + 2)?;
                let count = rd_u16(d, cd + 4)?;
                let i = g.checked_sub(start)?;
                if i >= count {
                    return None;
                }
                rd_u16(d, cd + 6 + 2 * i as usize)
            }
            2 => {
                let count = rd_u16(d, cd + 2)? as usize;
                let (mut lo, mut hi) = (0, count);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let r = cd + 4 + 6 * mid;
                    let (start, end) = (rd_u16(d, r)?, rd_u16(d, r + 2)?);
                    if g < start {
                        hi = mid;
                    } else if g > end {
                        lo = mid + 1;
                    } else {
                        return rd_u16(d, r + 4);
                    }
                }
                None
            }
            _ => None,
        }
    })()
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_font(name: &str) -> Option<Font> {
        let dir = std::env::var_os("WINDIR").map(PathBuf::from)?.join("Fonts");
        Font::load(dir.join(name)).ok()
    }

    /// GPOS pair kerning agrees with the independent 'kern' table where a
    /// font carries both (Arial does), and works alone (Georgia has no 'kern').
    #[test]
    fn gpos_matches_kern_table() {
        let Some(arial) = system_font("arial.ttf") else { return };
        assert!(!arial.gpos_kern.is_empty(), "arial has GPOS kern lookups");
        let mut kerned = 0;
        for pair in ["AV", "VA", "To", "Ty", "LT", "Yo", "P.", "AT", "Wa", "rn"] {
            let mut cs = pair.chars().map(|c| arial.glyph_index(c));
            let (l, r) = (cs.next().unwrap(), cs.next().unwrap());
            let (gpos, kern) = (arial.gpos_kerning(l, r), arial.kern_table(l, r).unwrap_or(0));
            assert_eq!(gpos, kern, "{pair}: GPOS {gpos} vs kern {kern}");
            kerned += (gpos != 0) as usize;
        }
        assert!(kerned >= 8, "only {kerned} pairs kerned");

        let Some(georgia) = system_font("georgia.ttf") else { return };
        assert!(georgia.kern.is_none());
        // Georgia's only kerning is a format 1 PairPos for non-Latin glyphs;
        // e.g. 'T' (glyph 55) against glyph 643 is -123, 'T' + 'o' unkerned.
        let t = georgia.glyph_index('T');
        assert_eq!(t, 55);
        assert_eq!(georgia.kerning(t, 643), -123);
        assert_eq!(georgia.kerning(t, georgia.glyph_index('o')), 0);

        // Between them the fonts exercise both PairPos formats.
        let mut formats = std::collections::BTreeSet::new();
        for f in [arial, georgia].iter().chain(system_font("segoeui.ttf").iter()) {
            for &sub in f.gpos_kern.iter().flatten() {
                formats.insert(rd_u16(&f.data, sub).unwrap_or(0));
            }
        }
        assert_eq!(formats.into_iter().collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn flatten_contour_handles_implied_points() {
        // Off-off-off-off: start on the implied midpoint of the last and first.
        let pts: Vec<Pt> = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)].iter().map(|&(x, y)| Pt { x, y, on: false }).collect();
        let mut out = Vec::new();
        flatten_contour(&pts, 1.0, 0.001, &mut out);
        assert_eq!(out[0], [-0.5, -0.5]);
        // No repeated closing point, and the four implied midpoints all present.
        assert_ne!(out.first(), out.last());
        for m in [[0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]] {
            assert!(out.contains(&m), "{m:?}");
        }
        // A single on-curve point followed by off-curve ones.
        let pts = [Pt { x: 0.0, y: 0.0, on: true }, Pt { x: 1.0, y: 1.0, on: false }, Pt { x: 2.0, y: 0.0, on: false }];
        let mut out = Vec::new();
        flatten_contour(&pts, 1.0, 0.01, &mut out);
        assert_eq!(out[0], [0.0, 0.0]);
        assert!(out.contains(&[1.5, -0.5]));
    }
}

// ---------------------------------------------------------------------------
// Finding fonts on this machine
// ---------------------------------------------------------------------------

/// Finds an installed TrueType font file.
///
/// `family` is a generic name, `"sans"`, `"serif"` or `"mono"`, or a family
/// name such as `"Arial"` or `"DejaVu Sans"`; append `"-bold"` (or `" bold"`)
/// for the bold face. Looks in the Windows, Linux and macOS font folders and
/// the user's own (`~/.fonts`, `~/.local/share/fonts`, `~/Library/Fonts`).
pub fn find_system_font(family: &str) -> Option<PathBuf> {
    let lower = family.trim().to_ascii_lowercase();
    let (name, bold) = match lower.strip_suffix("-bold").or_else(|| lower.strip_suffix(" bold")) {
        Some(n) => (n.trim().to_string(), true),
        None => (lower.clone(), false),
    };
    let candidates = candidate_files(&name, bold);
    if candidates.is_empty() {
        return None;
    }
    let wanted: std::collections::HashSet<&str> = candidates.iter().map(String::as_str).collect();
    let mut found: HashMap<String, PathBuf> = HashMap::new();
    for dir in font_dirs() {
        walk_fonts(&dir, 0, &wanted, &mut found);
    }
    candidates.iter().find_map(|c| found.get(c).cloned())
}

/// File names (lower case) that may hold `family`, best first.
fn candidate_files(family: &str, bold: bool) -> Vec<String> {
    // (regular files, bold files) for generic and well-known families.
    let known: Option<(&[&str], &[&str])> = match family {
        "sans" | "sans-serif" => Some((
            &["arial.ttf", "segoeui.ttf", "dejavusans.ttf", "liberationsans-regular.ttf", "notosans-regular.ttf", "helvetica.ttc", "arial unicode.ttf"],
            &["arialbd.ttf", "segoeuib.ttf", "dejavusans-bold.ttf", "liberationsans-bold.ttf", "notosans-bold.ttf", "arial bold.ttf", "helvetica.ttc"],
        )),
        "serif" => Some((
            &["times.ttf", "georgia.ttf", "dejavuserif.ttf", "liberationserif-regular.ttf", "notoserif-regular.ttf", "times.ttc", "times new roman.ttf"],
            &["timesbd.ttf", "georgiab.ttf", "dejavuserif-bold.ttf", "liberationserif-bold.ttf", "notoserif-bold.ttf", "times new roman bold.ttf", "times.ttc"],
        )),
        "mono" | "monospace" => Some((
            &["consola.ttf", "cour.ttf", "dejavusansmono.ttf", "liberationmono-regular.ttf", "notosansmono-regular.ttf", "menlo.ttc", "courier new.ttf"],
            &["consolab.ttf", "courbd.ttf", "dejavusansmono-bold.ttf", "liberationmono-bold.ttf", "notosansmono-bold.ttf", "courier new bold.ttf", "menlo.ttc"],
        )),
        "arial" => Some((&["arial.ttf"], &["arialbd.ttf", "arial bold.ttf"])),
        "segoe ui" => Some((&["segoeui.ttf"], &["segoeuib.ttf"])),
        "times" | "times new roman" => Some((&["times.ttf", "times new roman.ttf", "times.ttc"], &["timesbd.ttf", "times new roman bold.ttf", "times.ttc"])),
        "georgia" => Some((&["georgia.ttf"], &["georgiab.ttf", "georgia bold.ttf"])),
        "consolas" => Some((&["consola.ttf"], &["consolab.ttf"])),
        "courier" | "courier new" => Some((&["cour.ttf", "courier new.ttf"], &["courbd.ttf", "courier new bold.ttf"])),
        "verdana" => Some((&["verdana.ttf"], &["verdanab.ttf", "verdana bold.ttf"])),
        "tahoma" => Some((&["tahoma.ttf"], &["tahomabd.ttf", "tahoma bold.ttf"])),
        "calibri" => Some((&["calibri.ttf"], &["calibrib.ttf"])),
        "cambria" => Some((&["cambria.ttc"], &["cambriab.ttf"])),
        "helvetica" => Some((&["helvetica.ttc"], &["helvetica.ttc"])),
        "menlo" => Some((&["menlo.ttc"], &["menlo.ttc"])),
        _ => None,
    };
    let mut out: Vec<String> = match known {
        Some((regular, boldface)) => (if bold { boldface } else { regular }).iter().map(|s| s.to_string()).collect(),
        None => Vec::new(),
    };
    // Generic guesses from the family name itself: "DejaVu Sans" ->
    // dejavusans.ttf, dejavusans-bold.ttf, "dejavu sans bold.ttf" ...
    let compact: String = family.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
    if !compact.is_empty() && !matches!(family, "sans" | "sans-serif" | "serif" | "mono" | "monospace") {
        let guesses = if bold {
            vec![
                format!("{compact}-bold.ttf"),
                format!("{compact}bd.ttf"),
                format!("{compact}b.ttf"),
                format!("{compact}bold.ttf"),
                format!("{family} bold.ttf"),
                format!("{compact}.ttc"),
            ]
        } else {
            vec![
                format!("{compact}.ttf"),
                format!("{compact}-regular.ttf"),
                format!("{family}.ttf"),
                format!("{family} regular.ttf"),
                format!("{compact}.ttc"),
            ]
        };
        for g in guesses {
            if !out.contains(&g) {
                out.push(g);
            }
        }
    }
    out
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let windir = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"));
    dirs.push(windir.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("Fonts"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
    }
    for d in ["/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"] {
        dirs.push(PathBuf::from(d));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".fonts"));
        dirs.push(home.join(".local").join("share").join("fonts"));
        dirs.push(home.join("Library").join("Fonts"));
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// Records files under `dir` whose lower-case name is wanted (first wins).
fn walk_fonts(dir: &Path, depth: u32, wanted: &std::collections::HashSet<&str>, found: &mut HashMap<String, PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            walk_fonts(&path, depth + 1, wanted, found);
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if wanted.contains(lower.as_str()) {
                found.entry(lower).or_insert(path);
            }
        }
    }
}
