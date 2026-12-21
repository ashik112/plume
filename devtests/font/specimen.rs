//! Writes an SVG specimen of the built-in stroke font (with an Arial line
//! for comparison), to look at the glyphs.
//!
//! usage: specimen [out.svg] [size] [weight] [row ...]

use std::fmt::Write as _;

use plume_font_devtests::font::{builtin, ttf::Font, LayoutOpts, TextShape};
use plume_font_devtests::util::read_font;

const PAGE_W: f64 = 1600.0;
const MARGIN: f64 = 40.0;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "specimen.svg".into());
    let size: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(52.0);
    let weight: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(builtin::WEIGHT);
    // Rows come from the command line, or from a UTF-8 file given as @path.
    // A row starting "w0.08:" is drawn at that stroke weight.
    let mut custom: Vec<String> = args.iter().skip(4).cloned().collect();
    if let Some(path) = custom.first().and_then(|a| a.strip_prefix('@')) {
        let text = std::fs::read_to_string(path).expect("rows file");
        custom = text.trim_start_matches('\u{feff}').lines().map(String::from).collect();
    }
    let rows: Vec<String> = if custom.is_empty() {
        [
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "abcdefghijklmnopqrstuvwxyz",
            "0123456789 !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
            "° · • – — ‘ ’ “ ” … × ÷ ± € £ ¥ © ® ™ ✓ ← → ↑ ↓ ★ ♥",
            "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖØÙÚÛÜÝÞß",
            "àáâãäåæçèéêëìíîïðñòóôõöøùúûüýþÿ",
            "¡¢£¤¥¦§¨©ª«¬®¯±²³´µ¶·¸¹º»¼½¾¿",
            "w0.08:Light 0.08 — Typography ★ ♥ ‘quoted’ “quoted” @plume",
            "w0.16:Heavy 0.16 — Typography ★ ♥ ‘quoted’ “quoted” @plume",
            "The quick brown fox jumps over the lazy dog. AVATAR Today, 1984!",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    } else {
        custom
    };

    let mut body = String::new();
    let mut y = MARGIN;
    let opts = LayoutOpts { size, tolerance: 0.1, max_width: Some(PAGE_W - 2.0 * MARGIN), ..LayoutOpts::default() };
    for row in &rows {
        let (row, w) = match row.strip_prefix('w').and_then(|r| r.split_once(':')) {
            Some((num, text)) if num.parse::<f64>().is_ok() => (text, num.parse::<f64>().unwrap_or(weight)),
            _ => (row.as_str(), weight),
        };
        let shape = builtin::layout(row, &opts);
        y += shape.ascent;
        guides(&mut body, &shape, y, size);
        strokes(&mut body, &shape, MARGIN, y, w * size);
        if !shape.missing.is_empty() {
            eprintln!("missing in {row:?}: {:?}", shape.missing);
        }
        y += shape.height() - shape.ascent + size * 0.25;
    }
    // Arial comparison of the last row.
    if let Some(bytes) = read_font("arial.ttf") {
        if let Ok(font) = Font::parse(bytes) {
            let last = rows.last().map(String::as_str).unwrap_or("");
            let last = last.split_once(':').filter(|(w, _)| w.starts_with('w')).map_or(last, |(_, t)| t);
            let shape = font.layout(last, &opts);
            y += shape.ascent;
            guides(&mut body, &shape, y, size);
            fills(&mut body, &shape, MARGIN, y);
            y += shape.height() - shape.ascent + size * 0.25;
        }
    }
    let h = (y + MARGIN).ceil();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{PAGE_W}\" height=\"{h}\" viewBox=\"0 0 {PAGE_W} {h}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n{body}</svg>\n"
    );
    std::fs::write(&out, svg).expect("write svg");
    println!("{out} {PAGE_W}x{h}");
}

/// Light guide lines: baseline, x-height and cap height of every line.
fn guides(out: &mut String, shape: &TextShape, y0: f64, size: f64) {
    for line in 0..shape.lines {
        let y = y0 + line as f64 * shape.line_height;
        for (frac, color) in [(0.0, "#9bd"), (0.5, "#dde8f0"), (0.7, "#dde8f0")] {
            let yy = y - frac * size;
            let _ = writeln!(out, "<line x1=\"{MARGIN}\" x2=\"{}\" y1=\"{yy:.2}\" y2=\"{yy:.2}\" stroke=\"{color}\" stroke-width=\"1\"/>", PAGE_W - MARGIN);
        }
    }
}

fn strokes(out: &mut String, shape: &TextShape, dx: f64, dy: f64, width: f64) {
    let mut d = String::new();
    for s in &shape.strokes {
        for (i, p) in s.iter().enumerate() {
            let _ = write!(d, "{}{:.2} {:.2} ", if i == 0 { "M" } else { "L" }, p[0] + dx, p[1] + dy);
        }
    }
    let _ = writeln!(out, "<path d=\"{d}\" fill=\"none\" stroke=\"#111\" stroke-width=\"{width:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>");
}

fn fills(out: &mut String, shape: &TextShape, dx: f64, dy: f64) {
    let mut d = String::new();
    for c in &shape.contours {
        for (i, p) in c.iter().enumerate() {
            let _ = write!(d, "{}{:.2} {:.2} ", if i == 0 { "M" } else { "L" }, p[0] + dx, p[1] + dy);
        }
        d.push_str("Z ");
    }
    let _ = writeln!(out, "<path d=\"{d}\" fill=\"#333\" fill-rule=\"nonzero\"/>");
}
