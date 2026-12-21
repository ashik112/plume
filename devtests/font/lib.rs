//! Test bench for Plume's font module, compiled straight from the engine's
//! sources so it runs independently of the rest of the crate.

#[path = "../../src/font/mod.rs"]
pub mod font;

/// Small helpers shared by the tests and the specimen renderer.
pub mod util {
    /// Windows font folder (fonts used by the tests live there).
    pub fn win_font(name: &str) -> std::path::PathBuf {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        std::path::PathBuf::from(windir).join("Fonts").join(name)
    }

    pub fn read_font(name: &str) -> Option<Vec<u8>> {
        std::fs::read(win_font(name)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::font::ttf::{find_system_font, Font};
    use super::font::{builtin, signed_area, Align, LayoutOpts, TextShape};
    use super::util::read_font;

    fn opts(size: f64) -> LayoutOpts {
        LayoutOpts { size, tolerance: 0.05, ..LayoutOpts::default() }
    }

    /// Loads a font from C:\Windows\Fonts, or skips the test when absent.
    macro_rules! font_or_skip {
        ($name:expr) => {
            match read_font($name) {
                Some(b) => Font::parse(b).unwrap_or_else(|e| panic!("{}: {e}", $name)),
                None => {
                    eprintln!("skipped: {} not installed", $name);
                    return;
                }
            }
        };
    }

    fn outline(font: &Font, c: char) -> Vec<Vec<[f64; 2]>> {
        font.glyph_outline(font.glyph_index(c), 100.0, 0.02)
    }

    fn areas(contours: &[Vec<[f64; 2]>]) -> Vec<f64> {
        contours.iter().map(|c| signed_area(c)).collect()
    }

    fn bbox(contours: &[Vec<[f64; 2]>]) -> [f64; 4] {
        TextShape { contours: contours.to_vec(), ..TextShape::default() }.bounds().expect("no geometry")
    }

    // -----------------------------------------------------------------------
    // TrueType on real fonts
    // -----------------------------------------------------------------------

    fn check_real_font(font: &Font) {
        let text = "Hello, World! ÀÉ 0123";
        let shape = font.layout(text, &opts(100.0));
        assert!(shape.missing.is_empty(), "missing {:?}", shape.missing);
        assert!(shape.strokes.is_empty());
        assert_eq!(shape.lines, 1);
        // 'Hello, World! ÀÉ 0123' is roughly 10-12 em wide in a sans.
        assert!(shape.width > 800.0 && shape.width < 1400.0, "width {}", shape.width);
        assert!(shape.ascent > 70.0 && shape.ascent < 120.0, "ascent {}", shape.ascent);
        assert!(shape.descent > 10.0 && shape.descent < 40.0, "descent {}", shape.descent);
        // Every contour is closed-polygon shaped and finite.
        for c in &shape.contours {
            assert!(c.len() >= 3);
            assert!(c.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
            assert_ne!(c.first(), c.last(), "first point must not be repeated");
        }
        // Ink sits where it should: capitals reach about 0.7 em above the
        // baseline (y-down, so negative), nothing far below it.
        let b = shape.bounds().unwrap();
        assert!(b[1] < -65.0 && b[1] > -100.0, "top {}", b[1]);
        assert!(b[3] < 25.0, "bottom {}", b[3]);
        assert!(b[0] > -5.0 && b[2] <= shape.width + 5.0);

        // 'o': outer positive, counter negative.
        let o = areas(&outline(font, 'o'));
        assert_eq!(o.len(), 2, "o: {o:?}");
        assert!(o.iter().any(|&a| a > 0.0) && o.iter().any(|&a| a < 0.0), "o: {o:?}");
        // 'O' outer encloses the hole.
        let mut big_o = areas(&outline(font, 'O'));
        assert_eq!(big_o.len(), 2);
        big_o.sort_by(|a, b| b.abs().total_cmp(&a.abs()));
        assert!(big_o[0] > 0.0 && big_o[1] < 0.0, "O: {big_o:?}");
        // 'i': two solid parts.
        let i = areas(&outline(font, 'i'));
        assert_eq!(i.len(), 2, "i: {i:?}");
        assert!(i.iter().all(|&a| a > 0.0), "i: {i:?}");
        // 'B': one solid, two counters; 'A': one solid, one counter.
        let b_ = areas(&outline(font, 'B'));
        assert_eq!(b_.len(), 3, "B: {b_:?}");
        assert_eq!(b_.iter().filter(|&&a| a > 0.0).count(), 1, "B: {b_:?}");
        let a = areas(&outline(font, 'A'));
        assert_eq!(a.len(), 2, "A: {a:?}");
        assert!(a.iter().any(|&x| x > 0.0) && a.iter().any(|&x| x < 0.0), "A: {a:?}");
        // Total area of a glyph is positive (ink).
        for c in "HelloWorld0123ÀÉ".chars() {
            let total: f64 = areas(&outline(font, c)).iter().sum();
            assert!(total > 0.0, "{c}: {total}");
        }
    }

    #[test]
    fn arial_layout() {
        let font = font_or_skip!("arial.ttf");
        check_real_font(&font);
        // Kerning: "AV" is tighter than A + V.
        let (a, v) = (font.glyph_index('A'), font.glyph_index('V'));
        assert!(font.kerning(a, v) < 0, "AV kern {}", font.kerning(a, v));
        let pair = font.layout("AV", &opts(100.0)).width;
        let apart = font.layout("A", &opts(100.0)).width + font.layout("V", &opts(100.0)).width;
        assert!(pair < apart - 1.0, "AV {pair} vs {apart}");
        // Arial's metrics: ascender 1854, descender -434 per 2048.
        let s = font.layout("x", &opts(2048.0));
        assert_eq!((s.ascent.round(), s.descent.round()), (1854.0, 434.0));
    }

    #[test]
    fn segoe_layout() {
        let font = font_or_skip!("segoeui.ttf");
        check_real_font(&font);
        let (t, o) = (font.glyph_index('T'), font.glyph_index('o'));
        assert!(font.kerning(t, o) < 0, "To kern {}", font.kerning(t, o));
    }

    /// numberOfContours of a glyph, read independently of the parser under
    /// test (negative for composites).
    fn raw_contour_count(bytes: &[u8], gid: u16) -> i16 {
        let rd16 = |o: usize| u16::from_be_bytes([bytes[o], bytes[o + 1]]) as usize;
        let rd32 = |o: usize| u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
        let table = |t: &[u8; 4]| (0..rd16(4)).map(|i| 12 + 16 * i).find(|&r| &bytes[r..r + 4] == t).map(|r| rd32(r + 8)).unwrap();
        let (head, loca, glyf) = (table(b"head"), table(b"loca"), table(b"glyf"));
        let g = gid as usize;
        let start = if rd16(head + 50) == 1 { rd32(loca + 4 * g) } else { rd16(loca + 2 * g) * 2 };
        rd16(glyf + start) as u16 as i16
    }

    #[test]
    fn composite_glyphs_draw_all_parts() {
        let Some(bytes) = read_font("arial.ttf") else { return };
        let font = Font::parse(bytes.clone()).unwrap();
        // Å's ring has a hole of its own.
        for (c, base, parts) in [('Ä', 'A', 4), ('é', 'e', 3), ('Å', 'A', 4), ('ñ', 'n', 2)] {
            let gid = font.glyph_index(c);
            assert!(raw_contour_count(&bytes, gid) < 0, "{c} should be a composite glyph in arial");
            let accented = outline(&font, c);
            let plain = outline(&font, base);
            assert_eq!(accented.len(), parts, "{c} contours");
            // The accent adds ink above the base letter (y-down: smaller y).
            assert!(bbox(&accented)[1] < bbox(&plain)[1] - 5.0, "{c} has no accent above");
            let total: f64 = areas(&accented).iter().sum();
            assert!(total > areas(&plain).iter().sum::<f64>(), "{c}: accent adds area");
        }
    }

    #[test]
    fn ttc_collections() {
        let Some(bytes) = read_font("cambria.ttc") else { return };
        let n = Font::collection_len(&bytes);
        assert!(n >= 2, "cambria.ttc holds {n} fonts");
        let first = Font::parse(bytes.clone()).expect("first font");
        let second = Font::parse_index(bytes.clone(), 1).expect("second font");
        assert!(Font::parse_index(bytes, n as u32).is_err());
        for f in [&first, &second] {
            let s = f.layout("Cambria 123", &opts(50.0));
            assert!(s.missing.is_empty() && s.contours.len() > 10, "{} contours", s.contours.len());
        }
    }

    #[test]
    fn cff_and_garbage_are_errors() {
        // A CFF-flavoured header.
        let mut otto = b"OTTO".to_vec();
        otto.extend([0u8; 60]);
        assert_eq!(Font::parse(otto).unwrap_err(), "CFF fonts are not supported; use a .ttf");
        if let Some(bytes) = read_font("ROGFonts-Regular_0.otf") {
            if &bytes[..4] == b"OTTO" {
                assert!(Font::parse(bytes).unwrap_err().contains("CFF"));
            }
        }
        for bad in [vec![], vec![0u8; 3], b"true".to_vec(), vec![0, 1, 0, 0, 0, 200], b"ttcf\0\0\0\0\0\0\0\x05".to_vec()] {
            assert!(Font::parse(bad).is_err());
        }
    }

    #[test]
    fn find_fonts() {
        if cfg!(windows) {
            let sans = find_system_font("sans").expect("a sans font");
            assert!(sans.to_string_lossy().to_lowercase().ends_with("arial.ttf"), "{sans:?}");
            let bold = find_system_font("sans-bold").expect("a bold sans");
            assert!(bold.to_string_lossy().to_lowercase().ends_with("arialbd.ttf"), "{bold:?}");
            assert!(find_system_font("serif").is_some());
            assert!(find_system_font("mono").is_some());
            let segoe = find_system_font("Segoe UI").expect("Segoe UI");
            assert!(segoe.to_string_lossy().to_lowercase().ends_with("segoeui.ttf"));
            assert!(find_system_font("Georgia Bold").is_some());
            for fam in ["sans", "serif", "mono", "Arial", "Consolas", "Times New Roman"] {
                let p = find_system_font(fam).unwrap();
                Font::load(&p).unwrap_or_else(|e| panic!("{fam} -> {p:?}: {e}"));
            }
        }
        assert!(find_system_font("No Such Family 12345").is_none());
        assert!(find_system_font("").is_none());
    }

    // -----------------------------------------------------------------------
    // TrueType on synthetic fonts: every composite flag variant, both cmap
    // formats, the kern table.
    // -----------------------------------------------------------------------

    fn be16(v: &mut Vec<u8>, x: i32) {
        v.extend((x as u16).to_be_bytes());
    }
    fn be32(v: &mut Vec<u8>, x: u32) {
        v.extend(x.to_be_bytes());
    }

    /// A simple glyph from contours of (x, y, on_curve), coordinates as words.
    fn simple(contours: &[&[(i32, i32, bool)]]) -> Vec<u8> {
        let mut g = Vec::new();
        be16(&mut g, contours.len() as i32);
        g.extend([0u8; 8]); // bbox (unused)
        let mut end = -1;
        for c in contours {
            end += c.len() as i32;
            be16(&mut g, end);
        }
        be16(&mut g, 0); // no instructions
        let pts: Vec<_> = contours.iter().flat_map(|c| c.iter()).collect();
        for p in &pts {
            g.push(if p.2 { 1 } else { 0 });
        }
        let (mut px, mut py) = (0, 0);
        for p in &pts {
            be16(&mut g, p.0 - px);
            px = p.0;
        }
        for p in &pts {
            be16(&mut g, p.1 - py);
            py = p.1;
        }
        g
    }

    /// A composite glyph from raw component records.
    fn composite(records: &[Vec<u8>]) -> Vec<u8> {
        let mut g = Vec::new();
        be16(&mut g, -1);
        g.extend([0u8; 8]);
        for r in records {
            g.extend(r);
        }
        g
    }

    /// One component record; `more` sets MORE_COMPONENTS.
    fn comp(flags: u16, gid: u16, args: &[i32], transform: &[f64], more: bool) -> Vec<u8> {
        let mut r = Vec::new();
        be16(&mut r, (flags | if more { 0x20 } else { 0 }) as i32);
        be16(&mut r, gid as i32);
        for &a in args {
            if flags & 1 != 0 {
                be16(&mut r, a);
            } else {
                r.push(a as u8);
            }
        }
        for &t in transform {
            be16(&mut r, (t * 16384.0).round() as i32);
        }
        r
    }

    /// Assembles an sfnt from tables (sorted by tag as the spec asks).
    fn sfnt(mut tables: Vec<(&[u8; 4], Vec<u8>)>) -> Vec<u8> {
        tables.sort_by_key(|t| *t.0);
        let mut out = Vec::new();
        be32(&mut out, 0x0001_0000);
        be16(&mut out, tables.len() as i32);
        out.extend([0u8; 6]);
        let mut offset = 12 + 16 * tables.len();
        let mut body = Vec::new();
        for (tag, data) in &tables {
            out.extend(*tag);
            be32(&mut out, 0);
            be32(&mut out, offset as u32);
            be32(&mut out, data.len() as u32);
            body.extend(data);
            while body.len() % 4 != 0 {
                body.push(0);
            }
            offset = 12 + 16 * tables.len() + body.len();
        }
        out.extend(body);
        out
    }

    fn synthetic_font(glyphs: &[Vec<u8>], cmap: Vec<u8>, kern: Option<Vec<u8>>) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&1u16.to_be_bytes()); // long loca
        let mut maxp = Vec::new();
        be32(&mut maxp, 0x0000_5000);
        be16(&mut maxp, glyphs.len() as i32);
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&(glyphs.len() as u16).to_be_bytes());
        let mut hmtx = Vec::new();
        let mut loca = Vec::new();
        let mut glyf = Vec::new();
        for g in glyphs {
            be16(&mut hmtx, 500);
            be16(&mut hmtx, 0);
            be32(&mut loca, glyf.len() as u32);
            glyf.extend(g);
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        be32(&mut loca, glyf.len() as u32);
        let mut tables = vec![
            (b"head", head),
            (b"maxp", maxp),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"glyf", glyf),
            (b"cmap", cmap),
        ];
        if let Some(k) = kern {
            tables.push((b"kern", k));
        }
        sfnt(tables)
    }

    /// cmap with a (3,1) format 4 subtable mapping 'A'..'C' through the glyph
    /// array (to glyphs 3, 2, 1) and 'D'..'L' by delta (to 4..12), and,
    /// optionally, a (3,10) format 12 one mapping 'a'..'l' to 1..12.
    fn test_cmap(with_format12: bool) -> Vec<u8> {
        let mut f4 = Vec::new();
        let seg = 3;
        be16(&mut f4, 4);
        be16(&mut f4, 0); // length, patched below
        be16(&mut f4, 0);
        be16(&mut f4, seg * 2);
        f4.extend([0u8; 6]);
        for e in [0x43, 0x4C, 0xFFFF] {
            be16(&mut f4, e);
        }
        be16(&mut f4, 0);
        for s in [0x41, 0x44, 0xFFFF] {
            be16(&mut f4, s);
        }
        for d in [0, 4 - 0x44, 1] {
            be16(&mut f4, d);
        }
        for ro in [2 * seg, 0, 0] {
            be16(&mut f4, ro);
        }
        for g in [3, 2, 1] {
            be16(&mut f4, g);
        }
        let len = f4.len() as u16;
        f4[2..4].copy_from_slice(&len.to_be_bytes());

        let mut f12 = Vec::new();
        be16(&mut f12, 12);
        be16(&mut f12, 0);
        be32(&mut f12, 28);
        be32(&mut f12, 0);
        be32(&mut f12, 1);
        be32(&mut f12, 'a' as u32);
        be32(&mut f12, 'l' as u32);
        be32(&mut f12, 1);

        let n = if with_format12 { 2 } else { 1 };
        let mut c = Vec::new();
        be16(&mut c, 0);
        be16(&mut c, n);
        let mut off = 4 + 8 * n as u32;
        be16(&mut c, 3);
        be16(&mut c, 1);
        be32(&mut c, off);
        off += f4.len() as u32;
        if with_format12 {
            be16(&mut c, 3);
            be16(&mut c, 10);
            be32(&mut c, off);
        }
        c.extend(f4);
        if with_format12 {
            c.extend(f12);
        }
        c
    }

    fn test_glyphs() -> Vec<Vec<u8>> {
        const WORDS: u16 = 0x1;
        const XY: u16 = 0x2;
        const SCALE: u16 = 0x8;
        const XY_SCALE: u16 = 0x40;
        const TWO_BY_TWO: u16 = 0x80;
        const SCALED_OFFSET: u16 = 0x800;
        let square: &[(i32, i32, bool)] = &[(0, 0, true), (0, 100, true), (100, 100, true), (100, 0, true)];
        vec![
            simple(&[&[(0, 0, true), (0, 50, true), (50, 50, true), (50, 0, true)]]), // 0 notdef
            simple(&[square]),                                                       // 1
            composite(&[comp(WORDS | XY, 1, &[200, 50], &[], false)]),                // 2 word offset
            composite(&[comp(XY | SCALE, 1, &[10, -20], &[0.5], false)]),             // 3 byte offset, scale
            composite(&[comp(XY | XY_SCALE, 1, &[0, 0], &[1.5, 0.5], false)]),        // 4 x/y scale
            composite(&[comp(XY | TWO_BY_TWO, 1, &[0, 0], &[0.0, 1.0, -1.0, 0.0], false)]), // 5 rotate 90
            composite(&[comp(XY, 1, &[0, 0], &[], true), comp(0, 1, &[2, 0], &[], false)]), // 6 point match
            composite(&[comp(WORDS | XY | SCALE | SCALED_OFFSET, 1, &[100, 0], &[0.5], false)]), // 7 scaled offset
            composite(&[comp(WORDS | XY | SCALE, 1, &[100, 0], &[0.5], false)]),       // 8 unscaled offset
            composite(&[comp(WORDS | XY | XY_SCALE, 1, &[100, 0], &[-1.0, 1.0], false)]), // 9 mirrored
            composite(&[comp(WORDS | XY, 2, &[0, 100], &[], false)]),                  // 10 nested
            composite(&[comp(WORDS | XY, 11, &[0, 0], &[], false)]),                   // 11 self-reference
            // 12: all off-curve diamond, then on/off/off/on mixed contour.
            simple(&[
                &[(50, 0, false), (0, 50, false), (50, 100, false), (100, 50, false)],
                &[(200, 0, true), (200, 100, false), (300, 100, false), (300, 0, true)],
            ]),
        ]
    }

    fn approx_box(c: &[Vec<[f64; 2]>], want: [f64; 4]) {
        // Glyph outlines at size 1000 (upem 1000): font units, y flipped.
        let b = bbox(c);
        let flipped = [want[0], -want[3], want[2], -want[1]];
        for k in 0..4 {
            assert!((b[k] - flipped[k]).abs() < 1e-6, "bbox {b:?} want {flipped:?}");
        }
    }

    #[test]
    fn synthetic_composites_and_cmaps() {
        let mut kern = Vec::new();
        be16(&mut kern, 0);
        be16(&mut kern, 1);
        be16(&mut kern, 0); // subtable version
        be16(&mut kern, 6 + 8 + 6);
        be16(&mut kern, 0x0001); // horizontal, format 0
        be16(&mut kern, 1);
        kern.extend([0u8; 6]);
        be16(&mut kern, 1);
        be16(&mut kern, 2);
        be16(&mut kern, -50);
        let bytes = synthetic_font(&test_glyphs(), test_cmap(true), Some(kern));
        let font = Font::parse(bytes).expect("synthetic font parses");

        // (3,10) format 12 wins over (3,1) format 4.
        assert_eq!(font.glyph_index('a'), 1);
        assert_eq!(font.glyph_index('l'), 12);
        assert_eq!(font.glyph_index('A'), 0);
        assert_eq!(font.glyph_index('m'), 0);

        let g = |gid: u16| font.glyph_outline(gid, 1000.0, 0.01);
        approx_box(&g(1), [0.0, 0.0, 100.0, 100.0]);
        approx_box(&g(2), [200.0, 50.0, 300.0, 150.0]);
        approx_box(&g(3), [10.0, -20.0, 60.0, 30.0]);
        approx_box(&g(4), [0.0, 0.0, 150.0, 50.0]);
        approx_box(&g(5), [-100.0, 0.0, 0.0, 100.0]);
        assert_eq!(g(6).len(), 2);
        approx_box(&g(6), [0.0, 0.0, 200.0, 200.0]);
        approx_box(&g(7), [50.0, 0.0, 100.0, 50.0]);
        approx_box(&g(8), [100.0, 0.0, 150.0, 50.0]);
        approx_box(&g(9), [0.0, 0.0, 100.0, 100.0]);
        approx_box(&g(10), [200.0, 150.0, 300.0, 250.0]);
        assert!(g(11).is_empty(), "self-referencing composite draws nothing");
        for gid in 1..=10 {
            for c in g(gid) {
                assert!(signed_area(&c) > 0.0, "glyph {gid} must be solid (positive)");
            }
        }

        // Quadratic contours: implied on-curve midpoints are hit exactly and
        // the curve stays within the control polygon.
        let q = g(12);
        assert_eq!(q.len(), 2);
        let diamond = &q[0];
        for mid in [[25.0, -25.0], [25.0, -75.0], [75.0, -75.0], [75.0, -25.0]] {
            assert!(diamond.iter().any(|p| (p[0] - mid[0]).abs() < 1e-9 && (p[1] - mid[1]).abs() < 1e-9), "missing implied point {mid:?}");
        }
        // The all-off diamond is a smooth closed curve through those four
        // points; its points stay within the convex hull of the controls.
        for p in diamond {
            assert!((p[0] - 50.0).abs() + (p[1] + 50.0).abs() <= 50.0 + 1e-9, "{p:?} outside the hull");
        }
        // Mixed contour: on(200,0) off(200,100) off(300,100) on(300,0): two
        // quadratics meeting at (250, 100); peak at y = 75 on each side.
        let mixed = &q[1];
        assert!(mixed.iter().any(|p| (p[0] - 250.0).abs() < 1e-9 && (p[1] + 100.0).abs() < 1e-9));
        // Flattening tolerance holds, without wasting points: every chord
        // midpoint is within tol of the true curve and the worst is close to
        // tol (the first quadratic: B(t) = (200 + 50t^2, 200t - 100t^2)).
        let tol = 0.5;
        let coarse = font.glyph_outline(12, 1000.0, tol);
        let mut worst: f64 = 0.0;
        for w in coarse[1].windows(2) {
            let (a, b) = (w[0], w[1]);
            if a[0] > 250.0 || b[0] > 250.0 || a[1] > -1e-9 && b[1] > -1e-9 {
                continue;
            }
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let dist_at = |t: f64| {
                let p = [200.0 + 50.0 * t * t, -(200.0 * t - 100.0 * t * t)];
                (p[0] - m[0]).hypot(p[1] - m[1])
            };
            // Coarse scan, then a ternary search around the best sample.
            let best = (0..=2000).min_by(|&i, &j| dist_at(i as f64 / 2000.0).total_cmp(&dist_at(j as f64 / 2000.0))).unwrap();
            let (mut lo, mut hi) = ((best as f64 - 1.0) / 2000.0, (best as f64 + 1.0) / 2000.0);
            for _ in 0..100 {
                let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                if dist_at(m1) < dist_at(m2) {
                    hi = m2;
                } else {
                    lo = m1;
                }
            }
            worst = worst.max(dist_at((lo + hi) / 2.0));
        }
        assert!(worst <= tol && worst > tol / 2.0, "worst chord error {worst} for tolerance {tol}");

        // kern table.
        assert_eq!(font.kerning(1, 2), -50);
        assert_eq!(font.kerning(2, 1), 0);
        let ab = font.layout("ab", &opts(1000.0)).width;
        assert!((ab - 950.0).abs() < 1e-9, "ab width {ab}");

        // Format 4 alone: glyph array and delta segments.
        let bytes = synthetic_font(&test_glyphs(), test_cmap(false), None);
        let font = Font::parse(bytes).unwrap();
        let ids: Vec<u16> = "ABCDLM".chars().map(|c| font.glyph_index(c)).collect();
        assert_eq!(ids, [3, 2, 1, 4, 12, 0]);
        let s = font.layout("AZ", &opts(1000.0));
        assert_eq!(s.missing, ['Z']);
    }

    // -----------------------------------------------------------------------
    // Robustness: mutated and truncated fonts never panic.
    // -----------------------------------------------------------------------

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            // xorshift64*
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    /// Byte ranges worth mutating: table directory, small tables, the first
    /// part of big ones, and the glyph data of the text we lay out.
    fn hot_ranges(bytes: &[u8], font: &Font, text: &str) -> Vec<(usize, usize)> {
        let rd16 = |o: usize| u16::from_be_bytes([bytes[o], bytes[o + 1]]) as usize;
        let rd32 = |o: usize| u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
        let n = rd16(4);
        let mut ranges = vec![(0, 12 + 16 * n)];
        let find = |t: &[u8; 4]| -> Option<(usize, usize)> {
            (0..n).map(|i| 12 + 16 * i).find(|&r| &bytes[r..r + 4] == t).map(|r| (rd32(r + 8), rd32(r + 12)))
        };
        let (glyf, loca, head) = (find(b"glyf"), find(b"loca"), find(b"head"));
        for t in [b"head", b"maxp", b"hhea", b"cmap", b"kern", b"GPOS", b"hmtx", b"loca"] {
            if let Some((o, l)) = find(t) {
                ranges.push((o, o + l.min(8192)));
            }
        }
        if let (Some((go, _)), Some((lo, _)), Some((ho, _))) = (glyf, loca, head) {
            let long = rd16(ho + 50) == 1;
            for c in text.chars() {
                let g = font.glyph_index(c) as usize;
                let (s, e) = if long { (rd32(lo + 4 * g), rd32(lo + 4 * g + 4)) } else { (rd16(lo + 2 * g) * 2, rd16(lo + 2 * g + 2) * 2) };
                if e > s {
                    ranges.push((go + s, go + e));
                }
            }
        }
        ranges.retain(|r| r.1 > r.0 && r.1 <= bytes.len());
        ranges
    }

    fn fuzz_font(name: &str, cases: usize, seed: u64) {
        let Some(bytes) = read_font(name) else { return };
        let text = "Hello, World! ÀÉ 0123 AVATAR Tokyo fi ÅÄéñ";
        let font = Font::parse(bytes.clone()).unwrap();
        let hot = hot_ranges(&bytes, &font, text);
        let mut rng = Rng(seed);
        let mut parsed = 0;
        for case in 0..cases {
            let mut b = bytes.clone();
            if case % 8 == 0 {
                // Truncation, biased towards the header area.
                let cut = if rng.below(2) == 0 { rng.below(4096) } else { rng.below(b.len()) };
                b.truncate(cut);
            } else {
                for _ in 0..1 + rng.below(8) {
                    let (s, e) = hot[rng.below(hot.len())];
                    let at = s + rng.below(e - s);
                    match rng.below(4) {
                        0 => b[at] = rng.next() as u8,
                        1 => b[at] ^= 1 << rng.below(8),
                        2 => b[at] = [0x00, 0xFF, 0x7F, 0x80][rng.below(4)],
                        _ => {
                            let v: u16 = [0, 0xFFFF, 0x8000, 0x7FFF, 1][rng.below(5)];
                            if at + 1 < b.len() {
                                b[at..at + 2].copy_from_slice(&v.to_be_bytes());
                            }
                        }
                    }
                }
            }
            if let Ok(f) = Font::parse(b) {
                parsed += 1;
                let s = f.layout(text, &LayoutOpts { size: 40.0, max_width: Some(300.0), ..LayoutOpts::default() });
                assert!(s.contours.iter().flatten().all(|p| p[0].is_finite() && p[1].is_finite()));
                let _ = f.kerning(f.glyph_index('A'), f.glyph_index('V'));
            }
        }
        eprintln!("{name}: {parsed}/{cases} mutated fonts still parsed");
        assert!(parsed > cases / 4, "mutations should mostly hit recoverable data");
    }

    #[test]
    fn fuzz_arial() {
        fuzz_font("arial.ttf", 3000, 0x9E37_79B9_7F4A_7C15);
    }

    #[test]
    fn fuzz_segoe() {
        fuzz_font("segoeui.ttf", 1500, 0xD1B5_4A32_D192_ED03);
    }

    #[test]
    fn fuzz_random_bytes() {
        let mut rng = Rng(12345);
        for _ in 0..3000 {
            let len = rng.below(600);
            let mut b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            if len >= 4 && rng.below(2) == 0 {
                b[..4].copy_from_slice(if rng.below(3) == 0 { b"ttcf" } else { &[0, 1, 0, 0] });
            }
            if let Ok(f) = Font::parse(b) {
                let _ = f.layout("abc", &opts(10.0));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Layout: wrapping, alignment, lines, odd options.
    // -----------------------------------------------------------------------

    #[test]
    fn word_wrap_and_alignment() {
        let text = "the quick brown fox jumps over the lazy dog";
        let one = builtin::layout(text, &opts(10.0));
        assert_eq!(one.lines, 1);
        let wrapped = builtin::layout(text, &LayoutOpts { max_width: Some(100.0), ..opts(10.0) });
        assert!(wrapped.lines >= 3, "{} lines", wrapped.lines);
        assert!(wrapped.width <= 100.0, "widest line {}", wrapped.width);
        assert!(wrapped.width > 60.0, "lines should fill up: {}", wrapped.width);
        // Same glyphs, just moved.
        assert_eq!(wrapped.strokes.len(), one.strokes.len());
        // A word longer than the limit stays whole on its own line.
        let long = builtin::layout("a supercalifragilistic word", &LayoutOpts { max_width: Some(60.0), ..opts(10.0) });
        assert_eq!(long.lines, 3);
        assert!(long.width > 60.0);

        // Explicit newlines, blank lines, CRLF.
        let s = builtin::layout("ab\r\n\ncd", &opts(10.0));
        assert_eq!(s.lines, 3);
        let b = s.bounds().unwrap();
        assert!(b[3] > 2.0 * 12.0 - 3.0, "third line sits two line-heights down");
        assert!((s.height() - (s.ascent + s.descent + 24.0)).abs() < 1e-9);

        // Alignment: Left starts at 0, Right ends at 0, Center straddles 0.
        let left = builtin::layout("Hello", &opts(10.0)).bounds().unwrap();
        let right = builtin::layout("Hello", &LayoutOpts { align: Align::Right, ..opts(10.0) }).bounds().unwrap();
        let center = builtin::layout("Hello", &LayoutOpts { align: Align::Center, ..opts(10.0) }).bounds().unwrap();
        assert!(left[0] >= 0.0 && left[0] < 2.0);
        assert!(right[2] <= 0.0 && right[2] > -2.0);
        assert!(((center[0] + center[2]) / 2.0).abs() < 0.5, "{center:?}");
        // Each line aligns on its own.
        let multi = builtin::layout("a\nwide line", &LayoutOpts { align: Align::Right, ..opts(10.0) });
        for st in &multi.strokes {
            assert!(st.iter().all(|p| p[0] <= 0.0));
        }

        // TrueType wraps the same way.
        if let Some(bytes) = read_font("arial.ttf") {
            let f = Font::parse(bytes).unwrap();
            let w = f.layout(text, &LayoutOpts { max_width: Some(100.0), align: Align::Center, ..opts(10.0) });
            assert!(w.lines >= 3 && w.width <= 100.0);
            let b = w.bounds().unwrap();
            assert!(b[0] >= -50.5 && b[2] <= 50.5, "{b:?}");
        }

        // Tracking widens the line by (n - 1) * tracking * size.
        let plain = builtin::layout("abcd", &opts(10.0)).width;
        let tracked = builtin::layout("abcd", &LayoutOpts { tracking: 0.1, ..opts(10.0) }).width;
        assert!((tracked - plain - 3.0).abs() < 1e-9);
    }

    #[test]
    fn hostile_options_do_not_misbehave() {
        for o in [
            LayoutOpts { size: f64::NAN, ..LayoutOpts::default() },
            LayoutOpts { size: -5.0, ..LayoutOpts::default() },
            LayoutOpts { size: 1e300, tolerance: 1e-300, ..LayoutOpts::default() },
            LayoutOpts { tolerance: 0.0, line_height: f64::INFINITY, tracking: f64::NAN, ..LayoutOpts::default() },
            LayoutOpts { max_width: Some(f64::NAN), ..LayoutOpts::default() },
            LayoutOpts { max_width: Some(-1.0), ..LayoutOpts::default() },
        ] {
            let s = builtin::layout("Hello world\nagain", &o);
            assert!(s.strokes.iter().flatten().all(|p| p[0].is_finite() && p[1].is_finite()), "{o:?}");
            assert!(s.strokes.iter().map(Vec::len).sum::<usize>() < 200_000);
        }
        let empty = builtin::layout("", &opts(10.0));
        assert_eq!((empty.lines, empty.strokes.len(), empty.width), (1, 0, 0.0));
    }

    // -----------------------------------------------------------------------
    // Built-in font
    // -----------------------------------------------------------------------

    /// Every character the built-in font promises.
    pub fn promised_chars() -> Vec<char> {
        let mut v: Vec<char> = (0x20u8..=0x7E).map(char::from).collect();
        v.extend("°·•–—‘’“”…×÷±€£¥©®™✓←→↑↓★♥".chars());
        v.extend((0xC0u32..=0xFF).filter_map(char::from_u32));
        v
    }

    #[test]
    fn builtin_covers_everything() {
        let all: String = promised_chars().into_iter().collect();
        let s = builtin::layout(&all, &opts(100.0));
        assert!(s.missing.is_empty(), "missing {:?}", s.missing);
        assert!(s.contours.is_empty());
        for c in promised_chars() {
            assert!(builtin::has_char(c), "{c:?}");
            if !c.is_whitespace() {
                let g = builtin::layout(&c.to_string(), &opts(100.0));
                assert!(!g.strokes.is_empty(), "{c:?} draws nothing");
                // Ink stays within a sane box around its advance.
                let b = g.bounds().unwrap();
                assert!(b[0] > -15.0 && b[2] < g.width + 15.0, "{c:?} x {b:?} adv {}", g.width);
                assert!(b[1] > -95.0 && b[3] < 25.0, "{c:?} y {b:?}");
            }
        }
        // Unknown characters draw a box and are reported once.
        let s = builtin::layout("a☃b☃", &opts(10.0));
        assert_eq!(s.missing, ['☃']);
        let count = |t: &str| builtin::layout(t, &opts(10.0)).strokes.len();
        assert_eq!(s.strokes.len(), count("a") + count("b") + 2, "one box per unknown character");
    }

    #[test]
    fn builtin_metrics_and_arcs() {
        // Cap height 0.70, x-height 0.50 (plus a hair of overshoot on rounds).
        let h = builtin::layout("H", &opts(100.0)).bounds().unwrap();
        assert!((h[1] + 70.0).abs() < 1e-9 && h[3].abs() < 1e-9);
        let x = builtin::layout("x", &opts(100.0)).bounds().unwrap();
        assert!((x[1] + 50.0).abs() < 1e-9);
        let o = builtin::layout("o", &opts(100.0)).bounds().unwrap();
        assert!(o[1] < -50.0 && o[1] > -52.0 && o[3] > 0.0 && o[3] < 2.0, "{o:?}");
        let d = builtin::layout("d", &opts(100.0)).bounds().unwrap();
        assert!((d[1] + 74.0).abs() < 1e-9);
        let p = builtin::layout("p", &opts(100.0)).bounds().unwrap();
        assert!((p[3] - 22.0).abs() < 1e-9);
        // Arcs are true arcs: finer tolerance, more points, all on the ellipse.
        let coarse = builtin::layout("o", &LayoutOpts { tolerance: 1.0, ..opts(100.0) });
        let fine = builtin::layout("o", &LayoutOpts { tolerance: 0.01, ..opts(100.0) });
        assert!(fine.strokes[0].len() > 3 * coarse.strokes[0].len());
        for pt in &fine.strokes[0] {
            let (u, v) = ((pt[0] - 34.0) / 24.0, (pt[1] + 25.0) / 26.0);
            assert!((u.hypot(v) - 1.0).abs() < 1e-9);
        }
        // Kerning: "AV" and "To" pull together.
        let w = |s: &str| builtin::layout(s, &opts(100.0)).width;
        assert!(w("AV") < w("A") + w("V") - 3.0);
        assert!(w("To") < w("T") + w("o") - 3.0);
        assert!(w("ÀV") < w("À") + w("V") - 3.0, "accented letters kern like their base");
        // Deterministic.
        assert_eq!(builtin::layout("Plume 1.0", &opts(33.0)), builtin::layout("Plume 1.0", &opts(33.0)));
    }
}
