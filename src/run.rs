//! One run of a script: evaluate, check, render and write the outputs. Shared by the command
//! line and the MCP server.

use crate::check::{self, fmt, fmt_pt, PartReport};
use crate::json::Json;
use crate::lang::{self, Assets, RunOpts};
use crate::render;
use crate::scene::{Anim, Scene};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Default)]
pub struct Job {
    pub src: String,
    pub base_dir: PathBuf,
    pub sets: Vec<String>,
    pub outs: Vec<PathBuf>,
    pub preview: bool,
    pub scale: Option<f64>,
    pub frames: Option<usize>,
    pub fps: Option<f64>,
    pub full: bool,
    pub ascii: Option<usize>,
    /// Keep frame 0 as RGBA (for the MCP server to show); with a sprite sheet, the sheet.
    pub keep_image: bool,
    /// Write .png outputs as a sprite sheet even if the script does not ask for one.
    pub sheet: bool,
    /// A reference picture to trace over: `FILE[@x,y[,w]]`. Each .png output gets a
    /// `<name>.under.png` beside it, the picture's marks in red over the reference in grey.
    pub under: Option<String>,
    /// A window to see up close: `x,y,w[,h]` in canvas units. Each .png output gets a
    /// `<name>.zoom.png` beside it: the window enlarged, with the reference beside it under --under.
    pub zoom: Option<String>,
    /// The sound of an .mp4, over the script's own render(audio=).
    pub audio: Option<String>,
}

/// Where `--under` puts the reference: its top-left at canvas (x, y), w canvas units wide.
struct Under {
    file: PathBuf,
    x: f64,
    y: f64,
    w: Option<f64>,
}

fn parse_under(s: &str, base: &Path) -> Result<Under, String> {
    let (file, at) = match s.rsplit_once('@') {
        Some((f, a)) => (f, Some(a)),
        None => (s, None),
    };
    if !file.to_ascii_lowercase().ends_with(".png") {
        return Err(format!("--under takes a PNG picture, FILE.png[@x,y[,w]], not {}", s));
    }
    let p = Path::new(file);
    let file = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
    let (mut x, mut y, mut w) = (0.0, 0.0, None);
    if let Some(a) = at {
        let n: Vec<f64> = a.split(',').map(|v| v.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("--under {}: after @ come numbers: x,y or x,y,w (canvas units)", s))?;
        match n.as_slice() {
            [a, b] => (x, y) = (*a, *b),
            [a, b, c] if *c > 0.0 => (x, y, w) = (*a, *b, Some(*c)),
            _ => return Err(format!("--under {}: after @ come x,y or x,y,w (w above 0)", s)),
        }
        if !(x.is_finite() && y.is_finite()) {
            return Err(format!("--under {}: x and y must be finite", s));
        }
    }
    Ok(Under { file, x, y, w })
}

/// `--zoom x,y,w[,h]`: a window of the canvas, its top-left at (x, y), w by h canvas units.
struct Zoom {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn parse_zoom(s: &str) -> Result<Zoom, String> {
    let n: Vec<f64> = s.split(',').map(|v| v.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("--zoom {}: give x,y,w or x,y,w,h (canvas units)", s))?;
    let (x, y, w, h) = match n.as_slice() {
        [x, y, w] => (*x, *y, *w, *w),
        [x, y, w, h] => (*x, *y, *w, *h),
        _ => return Err(format!("--zoom {}: give x,y,w or x,y,w,h (canvas units)", s)),
    };
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Err(format!("--zoom {}: x and y must be finite, w and h above 0", s));
    }
    Ok(Zoom { x, y, w, h })
}

/// What `--under` makes: the tracing picture, the darkness-difference picture, the areas that
/// differ most, as sentences for the report, and the two papers' lightness.
struct Traced {
    over: Vec<u8>,
    diff: Vec<u8>,
    notes: Vec<String>,
    ppaper: f64,
    rpaper: f64,
}

/// Lightness, 0 (black) to 1 (white), over white.
fn lum_of(p: &[u8]) -> f64 {
    let a = p[3] as f64 / 255.0;
    let l = (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64) / 255.0;
    l * a + (1.0 - a)
}

fn to8(v: f64) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The paper's lightness: the most common lightness among the pixels that count, so a tinted
/// paper or a grey photo of white paper is not taken for graphite.
fn paper_of(lums: &[f64], counts: &[bool]) -> f64 {
    let mut hist = [0usize; 64];
    for (l, c) in lums.iter().zip(counts) {
        if *c {
            hist[((l * 63.0).round() as usize).min(63)] += 1;
        }
    }
    (hist.iter().enumerate().max_by_key(|(_, n)| **n).map(|(i, _)| i).unwrap_or(63) as f64 / 63.0).max(0.3)
}

/// How dark each pixel is against the paper, 0 (paper) to 1 (black).
fn darkness(lums: &[f64], paper: f64) -> Vec<f32> {
    lums.iter().map(|l| ((paper - l) / paper).clamp(0.0, 1.0) as f32).collect()
}

/// The reference as lightness, and where it sits: its top-left at canvas (x, y), k of its pixels
/// per canvas unit.
struct RefPic {
    w: usize,
    h: usize,
    lum: Vec<f64>,
    k: f64,
    x: f64,
    y: f64,
}

fn load_ref(u: &Under) -> Result<RefPic, String> {
    let bytes = std::fs::read(&u.file).map_err(|e| format!("--under: cannot read {}: {}", u.file.display(), e))?;
    let (w, h, rgba) = crate::codec::png::decode_png(&bytes).map_err(|e| format!("--under: {}: {}", u.file.display(), e))?;
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 {
        return Err(format!("--under: {} is empty", u.file.display()));
    }
    Ok(RefPic { w, h, lum: rgba.chunks_exact(4).map(lum_of).collect(), k: w as f64 / u.w.unwrap_or(w as f64), x: u.x, y: u.y })
}

impl RefPic {
    /// The reference's lightness at a canvas point, smooth between its pixels; None off it.
    fn at(&self, cx: f64, cy: f64) -> Option<f64> {
        let (rx, ry) = ((cx - self.x) * self.k - 0.5, (cy - self.y) * self.k - 0.5);
        if rx < -0.5 || ry < -0.5 || rx > self.w as f64 - 0.5 || ry > self.h as f64 - 0.5 {
            return None;
        }
        let (x0, y0) = (rx.max(0.0).floor() as usize, ry.max(0.0).floor() as usize);
        let (x0, y0) = (x0.min(self.w - 1), y0.min(self.h - 1));
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = ((rx - x0 as f64).clamp(0.0, 1.0), (ry - y0 as f64).clamp(0.0, 1.0));
        let l = |x: usize, y: usize| self.lum[y * self.w + x];
        Some((l(x0, y0) * (1.0 - fx) + l(x1, y0) * fx) * (1.0 - fy) + (l(x0, y1) * (1.0 - fx) + l(x1, y1) * fx) * fy)
    }
}

/// The tracing look: the reference (darkness `rd`) faded to grey, and the picture's marks
/// (darkness `pd`) over it in red. Lines are strong whatever their darkness (what stands out
/// from its surroundings), shading pale; multiplied, so the grey still shows under the red.
fn tint(pd: &[f32], rd: &[f32], w: usize, h: usize, s: f64) -> Vec<u8> {
    let mut near = pd.to_vec();
    crate::render::fx::blur_buf(&mut near, w, h, 2.0 * s);
    let mut out = vec![0u8; w * h * 4];
    let red = [0.92, 0.1, 0.1];
    for i in 0..w * h {
        let g = 1.0 - 0.55 * rd[i] as f64;
        let line = ((pd[i] - near[i]).max(0.0) as f64 * 4.0).min(1.0);
        let m = line.max(pd[i] as f64 * 0.45).min(1.0);
        for ch in 0..3 {
            out[i * 4 + ch] = to8(g * (1.0 - m + red[ch] * m));
        }
        out[i * 4 + 3] = 255;
    }
    out
}

/// The window, big enough to see detail in: the reference, the picture, and both in the
/// tracing look, side by side (only the picture when there is no reference). The scene is
/// moved so the window's corner is at the origin and rendered at the window's size only.
fn zoom_view(scene: &Scene, z: &Zoom, ppaper: f64, r: Option<(&RefPic, f64)>) -> (usize, usize, Vec<u8>) {
    let k = (480.0 / z.w.max(z.h)).min(64.0);
    let mut zs = scene.clone();
    let m = crate::geom::Affine::translate(-z.x, -z.y);
    for (_, p) in zs.parts.iter_mut() {
        p.transform(&m);
    }
    for l in zs.lights.iter_mut() {
        l.pos = m.apply(l.pos);
    }
    zs.settings.width = z.w;
    zs.settings.height = z.h;
    let (w, h) = render::pixel_size(&zs.settings, k);
    let pic = render::rgba8(&render::render(&zs, k), false, true);
    let Some((r, rpaper)) = r else { return (w, h, pic) };
    let n = w * h;
    let plum: Vec<f64> = pic.chunks_exact(4).map(lum_of).collect();
    let mut rlum = vec![1.0f64; n];
    let mut has = vec![false; n];
    for py in 0..h {
        for px in 0..w {
            if let Some(l) = r.at(z.x + (px as f64 + 0.5) / k, z.y + (py as f64 + 0.5) / k) {
                rlum[py * w + px] = l;
                has[py * w + px] = true;
            }
        }
    }
    let over = tint(&darkness(&plum, ppaper), &darkness(&rlum, rpaper), w, h, k);
    let gap = 8;
    let tw = w * 3 + gap * 2;
    let mut out = vec![0u8; tw * h * 4];
    for y in 0..h {
        for x in 0..tw {
            let (panel, px) = (x / (w + gap), x % (w + gap));
            let i = y * w + px;
            let c = if px >= w {
                [136, 136, 136]
            } else if panel == 0 {
                if has[i] {
                    [to8(rlum[i]); 3]
                } else {
                    [217, 217, 217]
                }
            } else if panel == 1 {
                [pic[i * 4], pic[i * 4 + 1], pic[i * 4 + 2]]
            } else {
                [over[i * 4], over[i * 4 + 1], over[i * 4 + 2]]
            };
            let o = (y * tw + x) * 4;
            out[o..o + 3].copy_from_slice(&c);
            out[o + 3] = 255;
        }
    }
    (tw, h, out)
}

/// Compares the picture with the reference under it (`s` pixels per canvas unit):
/// - the tracing picture: the reference faded to grey and the picture's marks over it in red,
///   lines strong and shading pale, so a line that misses shows as red beside grey;
/// - the difference picture: both softened a little (tone, not exact lines), red where the
///   picture is darker than the reference, blue where it is lighter, white where they match;
/// - the cells of a grid where they differ most.
fn trace_over(r: &RefPic, pic: &[u8], pw: usize, ph: usize, s: f64) -> Result<Traced, String> {
    let n = pw * ph;
    let plum: Vec<f64> = pic.chunks_exact(4).map(lum_of).collect();
    let mut rlum = vec![1.0f64; n];
    let mut has_ref = vec![false; n];
    for py in 0..ph {
        for px in 0..pw {
            if let Some(l) = r.at((px as f64 + 0.5) / s, (py as f64 + 0.5) / s) {
                rlum[py * pw + px] = l;
                has_ref[py * pw + px] = true;
            }
        }
    }
    if !has_ref.iter().any(|&h| h) {
        return Err(format!("--under: the reference ({} x {} pixels at {}, {}) misses the canvas; check @x,y", r.w, r.h, fmt(r.x), fmt(r.y)));
    }
    let ppaper = paper_of(&plum, &vec![true; n]);
    let rpaper = paper_of(&rlum, &has_ref);
    let pd = darkness(&plum, ppaper);
    let rd = darkness(&rlum, rpaper);
    let blurred = |d: &[f32], sigma: f64| {
        let mut b = d.to_vec();
        crate::render::fx::blur_buf(&mut b, pw, ph, sigma);
        b
    };
    let over = tint(&pd, &rd, pw, ph, s);
    // Tone: both softened over a few canvas units.
    let (pt, rt) = (blurred(&pd, 3.0 * s), blurred(&rd, 3.0 * s));
    let mut diff = vec![0u8; n * 4];
    let put = |buf: &mut Vec<u8>, i: usize, c: [f64; 3]| {
        for ch in 0..3 {
            buf[i * 4 + ch] = to8(c[ch]);
        }
        buf[i * 4 + 3] = 255;
    };
    for i in 0..n {
        let base = 1.0 - 0.18 * rd[i] as f64; // a faint copy of the reference, to see where you are
        if !has_ref[i] {
            put(&mut diff, i, [0.85, 0.85, 0.85]);
            continue;
        }
        let d = (pt[i] - rt[i]) as f64;
        let a = (d.abs() * 2.5).min(1.0);
        let c = if d > 0.0 { [1.0, 1.0 - a * 0.85, 1.0 - a * 0.85] } else { [1.0 - a * 0.85, 1.0 - a * 0.55, 1.0] };
        put(&mut diff, i, [c[0] * base, c[1] * base, c[2] * base]);
    }
    // The grid: twenty cells along the long side, about the size of an eye or an ear in a
    // portrait, so a wrong small thing is not averaged away; the cells that differ most.
    let cell = (pw.max(ph) as f64 / 20.0).ceil().max(1.0) as usize;
    let (gx, gy) = (pw.div_ceil(cell), ph.div_ceil(cell));
    let mut cells: Vec<(f64, usize, usize)> = Vec::new();
    let (mut tot_p, mut tot_r, mut cnt) = (0.0f64, 0.0f64, 0usize);
    for cy in 0..gy {
        for cx in 0..gx {
            let (mut sp, mut sr, mut c) = (0.0f64, 0.0f64, 0usize);
            for y in cy * cell..((cy + 1) * cell).min(ph) {
                for x in cx * cell..((cx + 1) * cell).min(pw) {
                    let i = y * pw + x;
                    if has_ref[i] {
                        sp += pt[i] as f64;
                        sr += rt[i] as f64;
                        c += 1;
                    }
                }
            }
            if c * 2 >= cell * cell {
                cells.push(((sp - sr) / c as f64, cx, cy));
            }
            tot_p += sp;
            tot_r += sr;
            cnt += c;
        }
    }
    let area = |cx: usize, cy: usize| {
        let (x0, y0) = (cx * cell, cy * cell);
        let (x1, y1) = (((cx + 1) * cell).min(pw), ((cy + 1) * cell).min(ph));
        format!("x {}..{}, y {}..{}", fmt(x0 as f64 / s), fmt(x1 as f64 / s), fmt(y0 as f64 / s), fmt(y1 as f64 / s))
    };
    let mut notes = Vec::new();
    if cnt > 0 {
        let (mp, mr) = (tot_p / cnt as f64, tot_r / cnt as f64);
        let rel = if mr > 1e-6 { (mp - mr) / mr * 100.0 } else { 0.0 };
        notes.push(format!(
            "under: overall the picture holds {}% {} graphite than the reference; the cells off most are in {} (red: too dark, blue: too light)",
            rel.abs().round(),
            if rel >= 0.0 { "more" } else { "less" },
            "the .diff.png"
        ));
        let mut any = false;
        for (dark, word) in [(true, "darker"), (false, "lighter")] {
            let mut list: Vec<&(f64, usize, usize)> = cells.iter().filter(|c| if dark { c.0 > 0.05 } else { c.0 < -0.05 }).collect();
            list.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
            if !list.is_empty() {
                any = true;
                let items: Vec<String> = list.iter().take(6).map(|c| format!("{} (by {} points of 100)", area(c.1, c.2), (c.0.abs() * 100.0).round())).collect();
                notes.push(format!("under: {} than the reference at {}", word, items.join("; ")));
            }
        }
        if any {
            notes.push("under: a line a few units off shows here too; look at each area in the .under.png or with --zoom x,y,w before changing its shading".into());
        } else {
            notes.push("under: no area is off by more than 5 points of 100 in tone; use --zoom x,y,w to judge small shapes".into());
        }
    }
    Ok(Traced { over, diff, notes, ppaper, rpaper })
}

/// How far each line of the picture lies from the reference's lines, in canvas units: the shape
/// check that tone cannot give (a jaw drawn 6 units wide of the reference's is the same grey).
/// The reference's lines are its pixels clearly darker than their surroundings; a line part is a
/// pencil line or a part thin enough to be a stroke. Each is measured along its length to the
/// nearest reference line, so a part that follows some other line nearby reads as close.
/// The reference's lines on a grid of `w` x `h` cells `c` canvas units across, from canvas (0, 0):
/// for each cell, whether the reference is there and whether a line is. A line is graphite clearly
/// darker than what is round it (so broad shading is not one), or graphite nearly black.
fn ref_lines(r: &RefPic, rpaper: f64, c: f64, w: usize, h: usize) -> (Vec<bool>, Vec<bool>) {
    let mut dark = vec![0.0f32; w * h];
    let mut known = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = r.at((x as f64 + 0.5) * c, (y as f64 + 0.5) * c) {
                dark[y * w + x] = ((rpaper - l) / rpaper.max(1e-9)).clamp(0.0, 1.0) as f32;
                known[y * w + x] = true;
            }
        }
    }
    let mut soft = dark.clone();
    crate::render::fx::blur_buf(&mut soft, w, h, 2.0 / c);
    let line = (0..w * h).map(|i| known[i] && (dark[i] > 0.25 && dark[i] - soft[i] > 0.12 || dark[i] > 0.6)).collect();
    (line, known)
}

/// Why a followed line stops where it does, at one end.
#[derive(Clone, Copy, PartialEq, Debug)]
enum LineEnd {
    /// The line ends.
    Ends,
    /// It runs into other lines: a fork, or the stem of a T meeting its bar; n lines meet there.
    Meets(usize),
    /// It turns a sharp corner, where one line usually meets the next.
    Corner,
    /// It runs off the reference.
    Edge,
    /// The trace was cut short at its longest.
    Long,
}

struct Followed {
    pts: Vec<crate::geom::V2>,
    /// Why it stops at its first and at its last point.
    ends: [LineEnd; 2],
    closed: bool,
    /// Where other lines cross, join or branch off it on the way, in order along it.
    joins: Vec<crate::geom::V2>,
}

/// Follows one line of the reference from the point nearest `seed`, both ways, along the middle of
/// the line: straight on through crossings and past lines that join it from the side, across gaps
/// of up to a few units, until it ends, closes, turns a sharp corner or runs into other lines (a
/// fork, or a T met along its stem): there one object's line usually meets another's, so it stops
/// and says why. Points in canvas units, about every `every` units. None when no line is near.
fn follow_line(line: &[bool], w: usize, h: usize, c: f64, seed: crate::geom::V2, every: f64) -> Option<Followed> {
    use crate::geom::{v2, V2};
    let on = |p: V2| -> bool {
        let (x, y) = ((p.x / c).floor(), (p.y / c).floor());
        x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h && line[y as usize * w + x as usize]
    };
    // The line point nearest the seed, within 8 units.
    let mut start: Option<(f64, V2)> = None;
    let r = (8.0 / c).ceil() as i64;
    for dy in -r..=r {
        for dx in -r..=r {
            let p = seed + v2(dx as f64 * c, dy as f64 * c);
            let d = p.dist(seed);
            if d <= 8.0 && on(p) && start.is_none_or(|s| d < s.0) {
                start = Some((d, p));
            }
        }
    }
    let mut p0 = start?.1;
    // Run length of line cells from p along d, both ways (no gaps).
    let run = |p: V2, d: V2| -> (f64, f64) {
        let (mut a, mut b) = (0.0, 0.0);
        while a < 60.0 && on(p + d * (a + c * 0.5)) { a += c * 0.5; }
        while b < 60.0 && on(p - d * (b + c * 0.5)) { b += c * 0.5; }
        (a, b)
    };
    // Its direction: the angle along which the line runs longest through it.
    let dir0 = (0..36).map(|k| v2(1.0, 0.0).rot(k as f64 * 5.0)).max_by(|a, b| { let (x, y) = run(p0, *a); let (u, v) = run(p0, *b); (x + y).total_cmp(&(u + v)) })?;
    // Into the middle of the line, across it.
    let centre = |p: V2, d: V2| -> V2 {
        let n = v2(-d.y, d.x);
        let (a, b) = run(p, n);
        if a + b > 12.0 { p } else { p + n * ((a - b) * 0.5) }
    };
    p0 = centre(p0, dir0);
    let step = (c * 3.0).max(1.5);
    let trace = |d0: V2| -> (Vec<V2>, LineEnd) {
        let (mut p, mut d) = (p0, d0);
        let mut pts = Vec::new();
        let mut gone = 0.0;
        let mut end = LineEnd::Long;
        while gone < 3000.0 {
            // The way on: the run of open angles ahead nearest straight on, looking a little
            // further when the line breaks off.
            let mut next = None;
            for look in [step, step * 2.0, step * 3.5] {
                let angles: Vec<f64> = (-10..=10).map(|k| k as f64 * 5.0).collect();
                let open: Vec<bool> = angles.iter().map(|a| on(p + d.rot(*a) * look)).collect();
                let mut best: Option<(f64, f64)> = None; // (|centre angle|, centre angle)
                let mut i = 0;
                while i < open.len() {
                    if open[i] {
                        let j0 = i;
                        while i < open.len() && open[i] { i += 1; }
                        let mid = (angles[j0] + angles[i - 1]) * 0.5;
                        if best.is_none_or(|b| mid.abs() < b.0) {
                            best = Some((mid.abs(), mid));
                        }
                    } else {
                        i += 1;
                    }
                }
                if let Some((_, a)) = best {
                    next = Some((d.rot(a), look));
                    break;
                }
            }
            let Some((nd, look)) = next else {
                end = LineEnd::Ends;
                break;
            };
            d = (d * 0.4 + nd * 0.6) * (1.0 / (d * 0.4 + nd * 0.6).len().max(1e-9));
            p = centre(p + nd * look, d);
            gone += look;
            // Within 2 units of the reference's edge the line runs off it: a trace that ran on would
            // slip along the border into the next line.
            if p.x < 2.0 || p.y < 2.0 || p.x > w as f64 * c - 2.0 || p.y > h as f64 * c - 2.0 {
                end = LineEnd::Edge;
                break;
            }
            pts.push(p);
            // Closed: back where it began.
            if gone > 30.0 && p.dist(p0) < step * 1.2 {
                break;
            }
        }
        (pts, end)
    };
    let (fwd, fwd_end) = trace(dir0);
    let closed = fwd.last().is_some_and(|q| q.dist(p0) < step * 1.2) && fwd.len() > 10;
    let (back, back_end) = if closed { (Vec::new(), LineEnd::Ends) } else { trace(dir0 * -1.0) };
    let mut all: Vec<V2> = back.into_iter().rev().collect();
    let i0 = all.len();
    all.push(p0);
    all.extend(fwd);
    let n = all.len();
    let mut s = vec![0.0; n];
    for i in 1..n {
        s[i] = s[i - 1] + all[i].dist(all[i - 1]);
    }
    // The point about `dist` units from i along the path, one way (dir -1 or 1), or the end.
    let reach = |i: usize, dir: i64, dist: f64| -> usize {
        let mut j = i as i64;
        while j + dir >= 0 && j + dir < n as i64 && (s[(j + dir) as usize] - s[i]).abs() < dist {
            j += dir;
        }
        (j + dir).clamp(0, n as i64 - 1) as usize
    };
    // How far the path turns at i, in degrees, between the 6 units before and the 6 after.
    let turn = |i: usize| -> f64 {
        let (a, b) = (reach(i, -1, 6.0), reach(i, 1, 6.0));
        if a == i || b == i {
            return 0.0;
        }
        let (u, v) = ((all[i] - all[a]).norm(), (all[b] - all[i]).norm());
        (u.x * v.x + u.y * v.y).clamp(-1.0, 1.0).acos().to_degrees()
    };
    // The lines leaving a circle 9 units round p that reach in to p: two on a plain line, three at
    // a fork or a T, four at a crossing. None inside a dark patch, where there is no telling.
    let branches = |p: V2| -> Option<Vec<V2>> {
        const N: usize = 72;
        let ring: Vec<bool> = (0..N).map(|k| on(p + v2(9.0, 0.0).rot(k as f64 * 5.0))).collect();
        if ring.iter().filter(|b| **b).count() * 100 > N * 40 {
            return None;
        }
        let gap = (0..N).find(|&k| !ring[k])?;
        let mut angles = Vec::new();
        let mut k = 0;
        while k < N {
            if ring[(gap + k) % N] {
                let s0 = k;
                while k < N && ring[(gap + k) % N] {
                    k += 1;
                }
                let a = ((gap as f64 + (s0 + k - 1) as f64 * 0.5) * 5.0).rem_euclid(360.0);
                let d = v2(1.0, 0.0).rot(a);
                if (2..=8).filter(|r| !on(p + d * *r as f64)).count() <= 1 {
                    angles.push(a);
                }
            } else {
                k += 1;
            }
        }
        // Arcs closer than 25 degrees are one line broken by a speck (a pencil line's ragged tip).
        angles.sort_by(|a, b| a.total_cmp(b));
        let mut merged: Vec<f64> = Vec::new();
        for a in angles {
            match merged.last_mut() {
                Some(l) if a - *l < 25.0 => *l = (*l + a) * 0.5,
                _ => merged.push(a),
            }
        }
        if merged.len() > 1 && merged[0] + 360.0 - merged[merged.len() - 1] < 25.0 {
            let l = merged.pop().unwrap_or(0.0);
            merged[0] = ((merged[0] + 360.0 + l) * 0.5).rem_euclid(360.0);
        }
        Some(merged.into_iter().map(|a| v2(1.0, 0.0).rot(a)).collect())
    };
    // Whether the path, going the way `dir`, runs into other lines at i: the way on forks, or no
    // line goes on straight while others leave to the side (the stem of a T). Where one line
    // clearly goes on straight, the others crossing, joining or branching off are passed.
    // Some(Some(n)): n lines meet and the trace should stop; Some(None): lines meet but one clearly
    // goes on; None: no meeting here.
    let verdict = |i: usize, dir: i64| -> Option<Option<usize>> {
        let (a, b) = (reach(i, -dir, 4.0), reach(i, dir, 4.0));
        if a == b {
            return None;
        }
        let d = (all[b] - all[a]).norm();
        let mut br = branches(all[i])?;
        if br.len() < 3 {
            return None;
        }
        let count = br.len();
        let along = |q: &V2| (q.x * d.x + q.y * d.y).clamp(-1.0, 1.0).acos().to_degrees();
        let back = (0..br.len()).max_by(|x, y| along(&br[*x]).total_cmp(&along(&br[*y])))?;
        br.remove(back);
        let mut angles: Vec<f64> = br.iter().map(along).collect();
        angles.sort_by(|a, b| a.total_cmp(b));
        // Passed: one line clearly goes on, nearly straight and straighter by far than any other way
        // (a crossing, a line ending on this one, a lock branching off a longer line). Stopped: no
        // way goes on straight (the stem of a T, a bend into the next line), or two are about as
        // straight (a fork).
        let straight = angles.first().copied().unwrap_or(180.0);
        let next = angles.get(1).copied().unwrap_or(180.0);
        Some(if straight <= 25.0 && next - straight >= 20.0 { None } else { Some(count) })
    };
    // Whether to stop at i. Seen from a point just before or after a meeting, the angles lean (the
    // heading bends toward a branch, a branch reads narrower than it leaves): so a meeting is passed
    // when any point within 3 units of it sees one line clearly going on.
    let meets = |i: usize, dir: i64| -> Option<usize> {
        let lines = verdict(i, dir)??;
        let (a, b) = (reach(i, -1, 3.0), reach(i, 1, 3.0));
        if (a..=b).any(|k| verdict(k, dir) == Some(None)) { None } else { Some(lines) }
    };
    // From the seed, the first stop each way, a few units out so a seed near one still gives a line.
    let stop = |dir: i64| -> Option<(usize, LineEnd)> {
        if closed {
            return None;
        }
        let mut j = i0 as i64 + dir;
        while j >= 0 && j < n as i64 {
            let ju = j as usize;
            if (s[ju] - s[i0]).abs() >= 6.0 && (turn(ju) > 60.0 || meets(ju, dir).is_some()) {
                // The run of points that say so. Where other lines meet there, that is the reason
                // (a trace that turned along a T's bar turns a corner too): stop in the middle of
                // the meeting; otherwise at the sharpest point of the corner.
                let (mut k, mut sharpest) = (j, ju);
                let mut met: Option<(usize, usize, usize)> = None; // (first, last, lines)
                while k >= 0 && k < n as i64 {
                    let ku = k as usize;
                    let m = meets(ku, dir);
                    let t = turn(ku);
                    if m.is_none() && t <= 60.0 {
                        break;
                    }
                    if t > turn(sharpest) {
                        sharpest = ku;
                    }
                    if let Some(lines) = m {
                        met = Some(match met {
                            None => (ku, ku, lines),
                            Some((f, _, l)) => (f, ku, l.max(lines)),
                        });
                    }
                    k += dir;
                }
                return Some(match met {
                    Some((f, l, lines)) => ((f + l) / 2, LineEnd::Meets(lines)),
                    None => (sharpest, LineEnd::Corner),
                });
            }
            j += dir;
        }
        None
    };
    // Where the trace found no way on, a line may still go on round a corner too sharp to look
    // round, or several may meet: the lines that leave the end other than the one it came along.
    let refine = |i: usize, dir: i64, e: LineEnd| -> LineEnd {
        if e != LineEnd::Ends {
            return e;
        }
        let back = all[reach(i, -dir, 4.0)];
        let Some(br) = branches(all[i]) else { return e };
        let b = (back - all[i]).norm();
        let others = br.iter().filter(|q| q.x * b.x + q.y * b.y < 0.9).count();
        match others {
            0 => e,
            1 => LineEnd::Corner,
            _ => LineEnd::Meets(others + 1),
        }
    };
    let (first, first_end) = stop(-1).unwrap_or_else(|| (0, refine(0, -1, back_end)));
    let (last, last_end) = stop(1).unwrap_or_else(|| (n - 1, refine(n - 1, 1, fwd_end)));
    // The meetings it passed on the way (where one object's line may end and the next begin): the
    // middle of each run of points where other lines leave, clear of the two ends.
    let mut joins = Vec::new();
    let mut k = first;
    while k <= last {
        if verdict(k, 1).is_some() {
            let f = k;
            while k <= last && verdict(k, 1).is_some() {
                k += 1;
            }
            let m = (f + k - 1) / 2;
            if s[m] - s[first] > 6.0 && s[last] - s[m] > 6.0 {
                joins.push(all[m]);
            }
        }
        k += 1;
    }
    let all = &all[first..=last];
    // The centre found from pixel to pixel wavers by a unit or so, and a curve through such points
    // bends at every one of them: smooth along the line first, so the points keep its course.
    let all = smooth_along(all, 3.0, closed);
    // Thin to about one point every `every` units, keeping both ends.
    let mut out = vec![all[0]];
    let mut acc = 0.0;
    for k in 1..all.len() {
        acc += all[k].dist(all[k - 1]);
        if acc >= every || k == all.len() - 1 {
            out.push(all[k]);
            acc = 0.0;
        }
    }
    (out.len() >= 2).then_some(Followed { pts: out, ends: [first_end, last_end], closed, joins })
}

/// Points averaged with their neighbours along the path, weighted by a Gaussian of the distance
/// along it (`sigma` units). An open path keeps its ends: near them the window narrows so it stays
/// even on both sides.
fn smooth_along(p: &[crate::geom::V2], sigma: f64, closed: bool) -> Vec<crate::geom::V2> {
    let n = p.len();
    if n < 3 || !(sigma > 0.0) {
        return p.to_vec();
    }
    let mut s = vec![0.0; n];
    for i in 1..n {
        s[i] = s[i - 1] + p[i].dist(p[i - 1]);
    }
    let ni = n as i64;
    (0..n)
        .map(|i| {
            let reach = if closed { 3.0 * sigma } else { (3.0 * sigma).min(s[i]).min(s[n - 1] - s[i]) };
            if reach <= 1e-9 {
                return p[i];
            }
            let sg = reach / 3.0;
            let (mut acc, mut wsum) = (p[i], 1.0);
            for dir in [-1i64, 1] {
                let (mut j, mut d) = (i as i64, 0.0);
                for _ in 0..n {
                    let k = j + dir;
                    if !closed && (k < 0 || k >= ni) {
                        break;
                    }
                    let k = k.rem_euclid(ni);
                    d += p[j as usize].dist(p[k as usize]);
                    if d > reach || k as usize == i {
                        break;
                    }
                    let wgt = (-0.5 * (d / sg) * (d / sg)).exp();
                    acc = acc + p[k as usize] * wgt;
                    wsum += wgt;
                    j = k;
                }
            }
            acc * (1.0 / wsum)
        })
        .collect()
}

/// `plume scan ref.png@x,y[,w]`: where the reference's lines cross rows and columns of the canvas,
/// in canvas units, placed as `--under` places it: measured positions to draw through instead of
/// guessed ones. `rows` and `cols` are "a,b,c" or "a..b/step"; with neither, every 20 units.
/// Each `follow` "x,y" traces the line nearest that point and lists its points for `curve()`.
pub fn scan(under: &str, rows: Option<&str>, cols: Option<&str>, follow: &[String], base: &Path) -> Result<String, String> {
    let u = parse_under(&format!("{}", under), base).map_err(|e| e.replace("--under", "scan"))?;
    let r = load_ref(&u).map_err(|e| e.replace("--under", "scan"))?;
    // The reference's extent on the canvas, from canvas (0, 0).
    let (x1, y1) = (r.x + r.w as f64 / r.k, r.y + r.h as f64 / r.k);
    if x1 <= 0.0 || y1 <= 0.0 {
        return Err(format!("scan: the reference lies left of or above the canvas (it ends at {}, {}); check @x,y", fmt(x1), fmt(y1)));
    }
    let c = (x1.max(y1) / 2400.0).max(0.5);
    let (w, h) = ((x1 / c).ceil() as usize, (y1 / c).ceil() as usize);
    let lums: Vec<f64> = r.lum.clone();
    let rpaper = paper_of(&lums, &vec![true; lums.len()]);
    let (line, _) = ref_lines(&r, rpaper, c, w, h);
    let list = |s: Option<&str>, end: f64, what: &str| -> Result<Vec<f64>, String> {
        let s = match s {
            Some(s) => s.trim(),
            None => return Ok((0..).map(|k| k as f64 * 20.0).take_while(|v| *v < end).collect()),
        };
        if let Some((a, rest)) = s.split_once("..") {
            let (b, step) = rest.split_once('/').unwrap_or((rest, "10"));
            let p = |v: &str| v.trim().parse::<f64>().map_err(|_| format!("scan: --{} {}: give a,b,c or a..b/step", what, s));
            let (a, b, step) = (p(a)?, p(b)?, p(step)?);
            if !(step > 0.0) || !(b >= a) || (b - a) / step > 2000.0 {
                return Err(format!("scan: --{} {}: a..b/step needs a <= b and a step above 0, at most 2000 lines", what, s));
            }
            return Ok((0..).map(|k| a + k as f64 * step).take_while(|v| *v <= b + 1e-9).collect());
        }
        s.split(',').map(|v| v.trim().parse::<f64>().map_err(|_| format!("scan: --{} {}: give a,b,c or a..b/step", what, s))).collect()
    };
    let mut seeds = Vec::new();
    for f in follow {
        let v: Vec<f64> = f.split(',').filter_map(|s| s.trim().parse::<f64>().ok()).collect();
        if v.len() != 2 {
            return Err(format!("scan: --follow {}: give a point on the line as x,y", f));
        }
        seeds.push(crate::geom::v2(v[0], v[1]));
    }
    let (rs, cs) = match (rows, cols) {
        (None, None) if !seeds.is_empty() => (Vec::new(), Vec::new()),
        (None, None) => (list(None, y1, "rows")?, list(None, x1, "cols")?),
        _ => (if rows.is_some() { list(rows, y1, "rows")? } else { Vec::new() }, if cols.is_some() { list(cols, x1, "cols")? } else { Vec::new() }),
    };
    // The centres of the line runs along one row (or column) of cells.
    let runs = |n: usize, cell: &dyn Fn(usize) -> bool| -> String {
        let mut out = Vec::new();
        let mut start: Option<usize> = None;
        for i in 0..=n {
            let on = i < n && cell(i);
            match (on, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    let (centre, width) = ((s + i) as f64 * 0.5 * c, (i - s) as f64 * c);
                    out.push(if width > 3.0 { format!("{}({})", fmt(centre.round()), fmt(width.round())) } else { fmt(centre.round()) });
                    start = None;
                }
                _ => {}
            }
        }
        if out.is_empty() { "-".into() } else { out.join(" ") }
    };
    let mut text = format!(
        "reference lines in canvas units ({} at {}, {}): each row lists the x of every line crossing it, each column the y; (n) is a line's width when over 3\n",
        u.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
        fmt(u.x),
        fmt(u.y)
    );
    for y in rs {
        let cy = (y / c).floor();
        if cy < 0.0 || cy >= h as f64 {
            continue;
        }
        let cy = cy as usize;
        text.push_str(&format!("y {}: {}\n", fmt(y), runs(w, &|i| line[cy * w + i])));
    }
    for x in cs {
        let cx = (x / c).floor();
        if cx < 0.0 || cx >= w as f64 {
            continue;
        }
        let cx = cx as usize;
        text.push_str(&format!("x {}: {}\n", fmt(x), runs(h, &|i| line[i * w + cx])));
    }
    for s in seeds {
        match follow_line(&line, w, h, c, s, 12.0) {
            Some(Followed { pts, ends, closed, joins }) => {
                // A tenth of a unit: whole units would put back the kinks the smoothing took out.
                let list: Vec<String> = pts.iter().map(|p| format!("({},{})", fmt((p.x * 10.0).round() / 10.0), fmt((p.y * 10.0).round() / 10.0))).collect();
                let len: f64 = pts.windows(2).map(|q| q[0].dist(q[1])).sum();
                // Sharp turns: often where one line meets the next and the trace ran on into it.
                let turns: Vec<String> = (1..pts.len().saturating_sub(1))
                    .filter(|&k| {
                        let (a, b) = ((pts[k] - pts[k - 1]).norm(), (pts[k + 1] - pts[k]).norm());
                        a.x * b.x + a.y * b.y < 0.6
                    })
                    .map(|k| list[k].clone())
                    .collect();
                let why = |e: LineEnd| match e {
                    LineEnd::Ends => "where it ends".to_string(),
                    LineEnd::Meets(k) => format!("where {} lines meet", k),
                    LineEnd::Corner => "at a sharp corner".to_string(),
                    LineEnd::Edge => "at the edge of the reference".to_string(),
                    LineEnd::Long => "where the trace was cut short".to_string(),
                };
                let span = if closed {
                    ", closed".to_string()
                } else {
                    format!(", from {} {} to {} {}", list[0], why(ends[0]), list[list.len() - 1], why(ends[1]))
                };
                // The meetings passed: where another object's line may take over (cut there if your
                // part ends there).
                let met = if joins.is_empty() {
                    String::new()
                } else {
                    let shown: Vec<String> = joins.iter().take(8).map(|p| format!("({},{})", fmt(p.x.round()), fmt(p.y.round()))).collect();
                    let more = if joins.len() > 8 { format!(" and {} more", joins.len() - 8) } else { String::new() };
                    format!(", other lines meet it on the way at {}{}", shown.join(" "), more)
                };
                text.push_str(&format!(
                    "follow {},{}: a line {} long{}{}{}: [{}]\n",
                    fmt(s.x),
                    fmt(s.y),
                    fmt(len.round()),
                    span,
                    if turns.is_empty() { String::new() } else { format!(", turning sharply at {}", turns.join(" ")) },
                    met,
                    list.join(", ")
                ));
            }
            None => text.push_str(&format!("follow {},{}: no reference line within 8 units\n", fmt(s.x), fmt(s.y))),
        }
    }
    Ok(text)
}

/// The graphite lying across a line at `p`, in units of fully dark width: darkness summed over
/// 4 units each side along `n`, above what lies just beyond (the lighter side, so a line along
/// the edge of a shading still counts as a line).
fn ink_across(dark: &dyn Fn(crate::geom::V2) -> Option<f64>, p: crate::geom::V2, n: crate::geom::V2) -> Option<f64> {
    let side = |a: f64, b: f64| -> Option<f64> {
        let v: Option<Vec<f64>> = [a, (a + b) * 0.5, b].iter().map(|t| dark(p + n * *t)).collect();
        v.map(|v| v.iter().sum::<f64>() / 3.0)
    };
    let base = side(-7.0, -5.0)?.min(side(5.0, 7.0)?);
    let mut ink = 0.0;
    for k in -8..=8 {
        ink += (dark(p + n * (k as f64 * 0.5))? - base).max(0.0) * 0.5;
    }
    Some(ink)
}

/// Distance in cells from each cell to the nearest set cell of `mask` (two chamfer passes), at
/// most `far`.
fn chamfer(mask: &[bool], w: usize, h: usize, far: f32) -> Vec<f32> {
    let mut dist: Vec<f32> = mask.iter().map(|&m| if m { 0.0 } else { far }).collect();
    let d2 = std::f32::consts::SQRT_2;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = dist[i];
            if x > 0 { v = v.min(dist[i - 1] + 1.0); }
            if y > 0 {
                v = v.min(dist[i - w] + 1.0);
                if x > 0 { v = v.min(dist[i - w - 1] + d2); }
                if x + 1 < w { v = v.min(dist[i - w + 1] + d2); }
            }
            dist[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = dist[i];
            if x + 1 < w { v = v.min(dist[i + 1] + 1.0); }
            if y + 1 < h {
                v = v.min(dist[i + w] + 1.0);
                if x + 1 < w { v = v.min(dist[i + w + 1] + d2); }
                if x > 0 { v = v.min(dist[i + w - 1] + d2); }
            }
            dist[i] = v;
        }
    }
    dist
}

/// The stretches of line one picture has and the other lacks, both ways, read from the pixels
/// alone (any picture, however it was drawn): reference lines with nothing of the picture's drawn
/// within 3 units (a collar edge left out), and strong lines of the picture with no reference line
/// within 3 units (a shape the reference does not have). Each stretch at least 15 units long and
/// thin (so a patch of shading is not a line), longest first.
/// `rline` and `known` are the reference's lines on a grid of `w` x `h` cells `c` units across.
fn missed_and_extra(rline: &[bool], known: &[bool], c: f64, w: usize, h: usize, pic: (&[f32], usize, usize, f64)) -> Vec<String> {
    // The picture on the same grid, and its lines by the reference's rule (any mark that reads as
    // a line) and by a strict one (a clear dark line, not shading).
    let (pd, pw, ph, s) = pic;
    let mut dark = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (((x as f64 + 0.5) * c * s) as usize, ((y as f64 + 0.5) * c * s) as usize);
            if px < pw && py < ph {
                dark[y * w + x] = pd[py * pw + px];
            }
        }
    }
    let mut soft = dark.clone();
    crate::render::fx::blur_buf(&mut soft, w, h, 2.0 / c);
    let pline: Vec<bool> = (0..w * h).map(|i| dark[i] > 0.25 && dark[i] - soft[i] > 0.12 || dark[i] > 0.6).collect();
    let strong: Vec<bool> = (0..w * h).map(|i| known[i] && dark[i] > 0.45 && dark[i] - soft[i] > 0.2).collect();
    let near = 3.0 / c as f32;
    let (to_pic, to_ref) = (chamfer(&pline, w, h, 64.0), chamfer(rline, w, h, 64.0));
    let missed: Vec<bool> = (0..w * h).map(|i| rline[i] && to_pic[i] > near).collect();
    let extra: Vec<bool> = (0..w * h).map(|i| strong[i] && to_ref[i] > near).collect();
    // The joined stretches of a mask: (length, one end, the other end), in canvas units.
    let stretches = |m: &[bool]| -> Vec<(f64, crate::geom::V2, crate::geom::V2)> {
        let mut seen = vec![false; w * h];
        let mut out = Vec::new();
        let pt = |i: usize| crate::geom::v2(((i % w) as f64 + 0.5) * c, ((i / w) as f64 + 0.5) * c);
        for s0 in 0..w * h {
            if !m[s0] || seen[s0] {
                continue;
            }
            let (mut comp, mut stack) = (Vec::new(), vec![s0]);
            seen[s0] = true;
            while let Some(i) = stack.pop() {
                comp.push(i);
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        let j = ny as usize * w + nx as usize;
                        if m[j] && !seen[j] {
                            seen[j] = true;
                            stack.push(j);
                        }
                    }
                }
            }
            // Its two ends: the point farthest from where it was found, then the one farthest
            // from that.
            let far_from = |p: crate::geom::V2| comp.iter().map(|&i| pt(i)).max_by(|a, b| a.dist(p).total_cmp(&b.dist(p))).unwrap_or(p);
            let a = far_from(pt(s0));
            let b = far_from(a);
            let len = a.dist(b) + c;
            let width = comp.len() as f64 * c * c / len;
            if len >= 15.0 && width <= 5.0 {
                out.push((len, a, b));
            }
        }
        out.sort_by(|x, y| y.0.total_cmp(&x.0));
        out
    };
    let say = |list: &[(f64, crate::geom::V2, crate::geom::V2)]| -> String {
        list.iter()
            .take(6)
            .map(|(l, a, b)| format!("({}, {})-({}, {}) {} long", fmt(a.x.round()), fmt(a.y.round()), fmt(b.x.round()), fmt(b.y.round()), fmt(l.round())))
            .collect::<Vec<_>>()
            .join("; ")
    };
    let (m, e) = (stretches(&missed), stretches(&extra));
    let mut notes = Vec::new();
    if m.is_empty() {
        notes.push("under: missed: every reference line 15 units or longer has a mark of yours on it".into());
    } else {
        notes.push(format!("under: missed: {} stretches of reference line with nothing of yours within 3 units, longest: {}", m.len(), say(&m)));
    }
    if e.is_empty() {
        notes.push("under: extra: every clear line of yours 15 units or longer lies on a reference line".into());
    } else {
        notes.push(format!("under: extra: {} stretches of your lines with no reference line within 3 units, longest: {} (--zoom there to see what the reference has)", e.len(), say(&e)));
    }
    notes
}

fn line_offsets(r: &RefPic, scene: &Scene, rpaper: f64, pic: Option<(&[f32], usize, usize, f64)>) -> Vec<String> {
    const FAR: f32 = 40.0;
    let (cw, ch) = (scene.settings.width, scene.settings.height);
    // One cell per canvas unit, coarser for a huge canvas.
    let c = (cw.max(ch) / 1200.0).max(1.0);
    let (w, h) = ((cw / c).ceil().max(1.0) as usize, (ch / c).ceil().max(1.0) as usize);
    let (line, known) = ref_lines(r, rpaper, c, w, h);
    // Lines left out and lines added, read from the pixels (whatever the parts are).
    let both_ways = pic.map(|p| missed_and_extra(&line, &known, c, w, h, p)).unwrap_or_default();
    // Distance to the nearest line cell.
    let dist = chamfer(&line, w, h, FAR);
    let at = |p: crate::geom::V2| -> Option<f32> {
        let (x, y) = ((p.x / c).floor(), (p.y / c).floor());
        if x < 0.0 || y < 0.0 || x >= w as f64 || y >= h as f64 {
            return None;
        }
        let i = y as usize * w + x as usize;
        known[i].then(|| dist[i] * c as f32)
    };
    // Points every unit along a polyline.
    let along = |pts: &[crate::geom::V2], out: &mut Vec<crate::geom::V2>| {
        for s in pts.windows(2) {
            let n = (s[0].dist(s[1]).ceil() as usize).clamp(1, 10_000);
            for k in 0..n {
                out.push(s[0] + (s[1] - s[0]) * (k as f64 / n as f64));
            }
        }
    };
    let mut rows: Vec<(String, f32, f32, crate::geom::V2)> = Vec::new();
    // Line weight against the reference's: (name, picture ink / reference ink, length).
    let mut weights: Vec<(String, f64, f64)> = Vec::new();
    let rdark = |p: crate::geom::V2| r.at(p.x, p.y).map(|l| ((rpaper - l) / rpaper.max(1e-9)).clamp(0.0, 1.0));
    let pdark = |p: crate::geom::V2| -> Option<f64> {
        let (pd, pw, ph, s) = pic?;
        let (x, y) = ((p.x * s).floor(), (p.y * s).floor());
        (x >= 0.0 && y >= 0.0 && (x as usize) < pw && (y as usize) < ph).then(|| pd[y as usize * pw + x as usize] as f64)
    };
    let mut lines = 0;
    for (name, part) in &scene.parts {
        if name.starts_with('_') {
            continue;
        }
        let mut pts = Vec::new();
        let mut half = 0.0f32;
        match &part.sketch {
            Some(sk) if sk.clip => continue,
            Some(sk) => sk.marks.iter().for_each(|m| along(&m.pts, &mut pts)),
            None => {
                let (area, per) = (part.region.area(), part.region.contours.iter().map(|k| (0..k.len()).map(|i| k[i].dist(k[(i + 1) % k.len()])).sum::<f64>()).sum::<f64>());
                if per <= 0.0 || area / per > 2.5 {
                    continue;
                }
                half = (area / per) as f32;
                for k in &part.region.contours {
                    let mut closed = k.clone();
                    if let Some(f) = k.first() {
                        closed.push(*f);
                    }
                    along(&closed, &mut pts);
                }
            }
        }
        let ds: Vec<(f32, crate::geom::V2)> = pts.iter().filter_map(|p| at(*p).map(|d| ((d - half).max(0.0), *p))).collect();
        if ds.len() < 4 {
            continue;
        }
        lines += 1;
        let mut sorted: Vec<f32> = ds.iter().map(|d| d.0).collect();
        sorted.sort_by(f32::total_cmp);
        let mid = sorted[sorted.len() / 2];
        // The worst stretch about 9 units long, so one crossing or gap does not count.
        let k = 9.min(ds.len());
        let (mut worst, mut where_) = (0.0f32, ds[0].1);
        for win in ds.windows(k) {
            let m = win.iter().map(|d| d.0).sum::<f32>() / k as f32;
            if m > worst {
                worst = m;
                where_ = win[k / 2].1;
            }
        }
        if mid > 3.0 || worst > 8.0 {
            rows.push((name.to_string(), mid, worst, where_));
        } else if pic.is_some() {
            // Placed right: is it as heavy as the reference's line? Every 3 units where the
            // reference has a clear line, the ink across both.
            let mut ratios = Vec::new();
            for k in (1..pts.len().saturating_sub(1)).step_by(3) {
                let t = pts[k + 1] - pts[k - 1];
                if t.len() < 1e-6 || t.len() > 4.0 {
                    continue;
                }
                let n = crate::geom::v2(-t.y, t.x).norm();
                if let (Some(ri), Some(pi)) = (ink_across(&rdark, pts[k], n), ink_across(&pdark, pts[k], n)) {
                    if ri >= 0.4 {
                        ratios.push(pi / ri);
                    }
                }
            }
            if ratios.len() >= 6 {
                ratios.sort_by(f64::total_cmp);
                weights.push((name.to_string(), ratios[ratios.len() / 2], ratios.len() as f64 * 3.0));
            }
        }
    }
    if lines == 0 {
        return both_ways;
    }
    rows.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut notes = Vec::new();
    if rows.is_empty() {
        notes.push(format!("under: lines: all {} line parts lie within 3 units of the reference's lines", lines));
    } else {
        let items: Vec<String> = rows
            .iter()
            .take(8)
            .map(|(n, m, wst, p)| {
                if *m >= FAR - 1.0 {
                    format!("{} (no reference line within {} units)", n, FAR)
                } else {
                    format!("{} {} on average, {} near ({}, {})", n, m.round(), wst.round(), fmt(p.x.round()), fmt(p.y.round()))
                }
            })
            .collect();
        notes.push(format!(
            "under: lines: {} of {} line parts lie within 3 units of the reference's lines; off most (units from the nearest reference line): {}",
            lines - rows.len(),
            lines,
            items.join("; ")
        ));
    }
    if !weights.is_empty() {
        // The parts off most in weight, longest first among equals: a long heavy outline shows
        // more than a short one.
        let mut off: Vec<&(String, f64, f64)> = weights.iter().filter(|w| w.1 > 1.5 || w.1 < 0.6).collect();
        off.sort_by(|a, b| (b.1.ln().abs() * b.2.sqrt()).total_cmp(&(a.1.ln().abs() * a.2.sqrt())));
        let list = |heavy: bool| -> Vec<String> { off.iter().filter(|w| (w.1 > 1.0) == heavy).take(6).map(|w| format!("{} {}x", w.0, fmt((w.1 * 10.0).round() / 10.0))).collect() };
        let (h, l) = (list(true), list(false));
        if h.is_empty() && l.is_empty() {
            notes.push(format!("under: line weight: all {} line parts on the reference's lines carry about its weight of graphite", weights.len()));
        } else {
            let mut parts = Vec::new();
            if !h.is_empty() {
                parts.push(format!("heavier than the reference's line: {}", h.join(", ")));
            }
            if !l.is_empty() {
                parts.push(format!("lighter: {}", l.join(", ")));
            }
            notes.push(format!("under: line weight (graphite across the line, picture / reference): {}; w= and tone= set it", parts.join("; ")));
        }
    }
    notes.extend(both_ways);
    notes
}

/// Frame `f` of a run as the script sees it: its animation, and its frame, frame count and fps
/// within that animation (the whole run when there are no animations).
fn frame_ctx(anims: &[Anim], f: usize, frames: usize, fps: f64) -> (Rc<str>, usize, usize, f64) {
    let mut start = 0;
    for a in anims {
        if f < start + a.frames {
            return (a.name.as_str().into(), f - start, a.frames, a.fps.unwrap_or(fps));
        }
        start += a.frames;
    }
    ("".into(), f, frames, fps)
}

/// Where each frame goes in a sprite sheet: every animation starts a new row.
struct SheetLayout {
    cols: usize,
    rows: usize,
    cells: Vec<(usize, usize)>,
}

fn sheet_layout(anims: &[Anim], frames: usize, cols: usize, cell_w: usize) -> SheetLayout {
    let groups: Vec<usize> = if anims.is_empty() { vec![frames] } else { anims.iter().map(|a| a.frames).collect() };
    let longest = groups.iter().copied().max().unwrap_or(1);
    // Automatic columns: the longest animation on one row, wrapped at about 4096 pixels.
    let cols = if cols > 0 { cols } else { longest.min((4096 / cell_w.max(1)).max(1)) };
    let mut cells = Vec::with_capacity(frames);
    let mut row = 0;
    for n in groups {
        for k in 0..n {
            cells.push((k % cols, row + k / cols));
        }
        row += n.div_ceil(cols);
    }
    SheetLayout { cols, rows: row.max(1), cells }
}

fn compose_sheet(l: &SheetLayout, pw: usize, ph: usize, frames: &[&[u8]]) -> Vec<u8> {
    let sw = l.cols * pw;
    let mut out = vec![0u8; sw * l.rows * ph * 4];
    for (fr, &(c, r)) in frames.iter().zip(&l.cells) {
        for y in 0..ph {
            let d = ((r * ph + y) * sw + c * pw) * 4;
            out[d..d + pw * 4].copy_from_slice(&fr[y * pw * 4..(y + 1) * pw * 4]);
        }
    }
    out
}

/// The sheet's frame data in the TexturePacker / Aseprite JSON-hash form that Phaser, PixiJS and
/// most engine importers read, with per-frame durations, frame tags and PixiJS animations.
fn sheet_json(l: &SheetLayout, pw: usize, ph: usize, groups: &[(String, usize, usize, f64)], image: &str) -> Json {
    let rect = |x: usize, y: usize| {
        let mut r = Json::obj();
        r.set("x", Json::Num(x as f64));
        r.set("y", Json::Num(y as f64));
        r.set("w", Json::Num(pw as f64));
        r.set("h", Json::Num(ph as f64));
        r
    };
    let size = |w: usize, h: usize| {
        let mut s = Json::obj();
        s.set("w", Json::Num(w as f64));
        s.set("h", Json::Num(h as f64));
        s
    };
    let mut frames = Json::obj();
    let mut animations = Json::obj();
    let mut tags = Vec::new();
    for (name, from, n, fps) in groups {
        let mut names = Vec::new();
        for k in 0..*n {
            let (c, r) = l.cells[from + k];
            let mut f = Json::obj();
            f.set("frame", rect(c * pw, r * ph));
            f.set("rotated", Json::Bool(false));
            f.set("trimmed", Json::Bool(false));
            f.set("spriteSourceSize", rect(0, 0));
            f.set("sourceSize", size(pw, ph));
            f.set("duration", Json::Num((1000.0 / fps).round()));
            let id = format!("{}_{}", name, k);
            frames.set(&id, f);
            names.push(Json::str(id));
        }
        animations.set(name, Json::Arr(names));
        let mut t = Json::obj();
        t.set("name", Json::str(name.clone()));
        t.set("from", Json::Num(*from as f64));
        t.set("to", Json::Num((from + n - 1) as f64));
        t.set("direction", Json::str("forward"));
        tags.push(t);
    }
    let mut grid = Json::obj();
    grid.set("columns", Json::Num(l.cols as f64));
    grid.set("rows", Json::Num(l.rows as f64));
    grid.set("cellWidth", Json::Num(pw as f64));
    grid.set("cellHeight", Json::Num(ph as f64));
    let mut meta = Json::obj();
    meta.set("app", Json::str("plume"));
    meta.set("version", Json::str(crate::cli::VERSION));
    meta.set("image", Json::str(image));
    meta.set("format", Json::str("RGBA8888"));
    meta.set("size", size(l.cols * pw, l.rows * ph));
    meta.set("scale", Json::str("1"));
    meta.set("frameTags", Json::Arr(tags));
    meta.set("grid", grid);
    let mut j = Json::obj();
    j.set("frames", frames);
    j.set("animations", animations);
    j.set("meta", meta);
    j
}

pub struct Outcome {
    pub ok: bool,
    pub json: Json,
    pub text: String,
    pub warnings: Vec<String>,
    pub ascii: Option<String>,
    pub image: Option<(u32, u32, Vec<u8>)>,
    pub written: Vec<String>,
}

fn fail(msg: String, t0: Instant) -> Outcome {
    let mut j = Json::obj();
    j.set("ok", Json::Bool(false));
    j.set("elapsed_ms", Json::Num(ms(t0)));
    j.set("error", Json::str(msg.clone()));
    Outcome { ok: false, json: j, text: format!("error: {}\n", msg), warnings: Vec::new(), ascii: None, image: None, written: Vec::new() }
}

fn ms(t0: Instant) -> f64 {
    (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}

/// A number to 4 significant digits (whole numbers stay whole).
pub fn sig(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return 0.0;
    }
    let d = 4 - (x.abs().log10().floor() as i32 + 1);
    if d <= 0 {
        return x.round();
    }
    let k = 10f64.powi(d);
    (x * k).round() / k
}

fn num(x: f64, full: bool) -> Json {
    Json::Num(if full { x } else { sig(x) })
}

fn pt(p: crate::geom::V2, full: bool) -> Json {
    Json::Arr(vec![num(p.x, full), num(p.y, full)])
}

const MAX_FRAME_BYTES: usize = 600_000_000;

/// How frames are drawn: the same for every frame of a run.
#[derive(Clone, Copy)]
struct FrameDraw {
    transparent: bool,
    rscale: f64,
    /// Anti-aliased (false for pixel art, which snaps to its grid).
    aa: bool,
}

/// The stack of every thread that runs scripts: the whole command line and MCP server (see
/// `on_big_stack`) and each frame worker. Within the language's limits (160 calls deep, 200 levels
/// of nesting) a script needs up to about 50 MiB, where a main thread gets 1 to 8 MiB; past that
/// the stack guard (`lang::guard_stack`) stops it with an error. Only the pages used take memory.
pub const EVAL_STACK: usize = 256 << 20;

/// Runs `f` on a thread with an `EVAL_STACK` stack and its stack guard set, so a deep script ends
/// in the language's own error on every system instead of crashing; runs it here if no such
/// thread can be started.
pub fn on_big_stack<T: Send, F: FnOnce() -> T + Send>(f: F) -> T {
    let slot = std::sync::Mutex::new(Some(f));
    let run = || {
        let f = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
        f.map(|f| f())
    };
    let mode = crate::fpmode::current();
    let done = std::thread::scope(|s| {
        let big = std::thread::Builder::new().stack_size(EVAL_STACK).spawn_scoped(s, || {
            mode.apply();
            lang::guard_stack(EVAL_STACK);
            run()
        });
        match big {
            Ok(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
            Err(_) => None,
        }
    });
    match done {
        Some(v) => v,
        None => run().expect("on_big_stack runs its function once"),
    }
}
/// Memory the frames drawn at once may take between them, counting `FRAME_BYTES_PER_PX` for each
/// pixel of a frame: big frames are drawn fewer at a time.
const PARALLEL_BUDGET: usize = 1 << 30;
const FRAME_BYTES_PER_PX: usize = 64;

/// The fonts and images one frame loaded that the cache did not have yet.
type Loaded = (Vec<(String, std::sync::Arc<crate::font::ttf::Font>)>, Vec<(String, std::sync::Arc<crate::scene::Image>)>);

/// What every frame of a video shows and where, by frame (see `check::Track`).
type Tracks = std::sync::Mutex<Vec<(usize, Vec<check::Track>)>>;

/// Frames 1.. of an animation, run and drawn on `workers` threads at once, each drawing with
/// `share` threads of its own. A script's parsed form cannot cross threads, so each worker parses
/// the script itself, and starts from a copy of the font and image cache as frame 0 left it.
/// A frame comes out exactly as the one-thread loop in `run` draws it, and the first frame that
/// fails is reported as that loop reports it. Also gives what each frame added to the cache (up
/// to the first failure), so the shared cache ends up as that loop leaves it. None when no
/// thread could be started: then nothing was drawn. `ctx` may be a stretch of a longer run that
/// begins at frame `first`; `tracks` collects where each frame's parts are.
/// The parts each frame's edge cuts (see `check::cut_by_edge`), frames 1 on, on `workers`
/// threads; it stops after `budget` seconds. (frame, part, share outside).
fn cuts_in_parallel(job: &Job, ctx: &[(String, usize, usize, f64)], tol: f64, shared: &Assets, cell: f64, workers: usize, budget: f64) -> Vec<(usize, String, f64)> {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Mutex;
    let next = AtomicUsize::new(1);
    let out: Mutex<Vec<(usize, String, f64)>> = Mutex::new(Vec::new());
    let started = Instant::now();
    let mode = crate::fpmode::current();
    let worker = || {
        mode.apply();
        lang::guard_stack(EVAL_STACK);
        render::fx::set_share(1);
        let Ok(mut stmts) = lang::parse(&job.src) else { return };
        if lang::apply_sets(&mut stmts, &job.sets).is_err() {
            return;
        }
        let assets = Rc::new(RefCell::new(shared.clone()));
        loop {
            let f = next.fetch_add(1, SeqCst);
            if f >= ctx.len() || started.elapsed().as_secs_f64() > budget {
                break;
            }
            let (anim, frame, frames, fps) = &ctx[f];
            let o = RunOpts { t: *frame as f64 / fps, frame: *frame, frames: *frames, fps: *fps, anim: Rc::from(anim.as_str()), base_dir: job.base_dir.clone(), tol, stop: None };
            if let Ok(sc) = lang::eval_frame(&stmts, o, assets.clone()) {
                let cuts = check::cut_by_edge(&sc, cell);
                out.lock().unwrap_or_else(|p| p.into_inner()).extend(cuts.into_iter().map(|(n, s)| (f, n, s)));
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            let _ = std::thread::Builder::new().stack_size(EVAL_STACK).spawn_scoped(s, &worker);
        }
    });
    out.into_inner().unwrap_or_else(|p| p.into_inner())
}

fn frames_in_parallel(job: &Job, ctx: &[(String, usize, usize, f64)], tol: f64, shared: &Assets, draw: FrameDraw, workers: usize, share: usize, first: usize, tracks: Option<&Tracks>) -> Option<(Result<Vec<Vec<u8>>, String>, Vec<(usize, Loaded)>)> {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Mutex;
    let n = ctx.len();
    let next = AtomicUsize::new(1);
    // The earliest frame that failed: frames after it are not started.
    let failed = std::sync::Arc::new(AtomicUsize::new(usize::MAX));
    // Memory taken by the frames being drawn (see `Room`).
    let room = (Mutex::new(0usize), std::sync::Condvar::new());
    let out: Vec<Mutex<Option<Result<Vec<u8>, String>>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let loaded: Mutex<Vec<(usize, Loaded)>> = Mutex::new(Vec::new());
    let mode = crate::fpmode::current();
    let worker = || {
        mode.apply();
        lang::guard_stack(EVAL_STACK);
        render::fx::set_share(share);
        let mut stmts = match lang::parse(&job.src) {
            Ok(s) => s,
            Err(e) => return failed_at(&out, &failed, 1, e.to_string()),
        };
        if let Err(e) = lang::apply_sets(&mut stmts, &job.sets) {
            return failed_at(&out, &failed, 1, e.to_string());
        }
        let assets = Rc::new(RefCell::new(shared.clone()));
        let mut known: (HashSet<String>, HashSet<String>) = (shared.fonts.keys().cloned().collect(), shared.images.keys().cloned().collect());
        loop {
            let f = next.fetch_add(1, SeqCst);
            if f >= n || f > failed.load(SeqCst) {
                break;
            }
            let (anim, frame, frames, fps) = &ctx[f];
            let o = RunOpts { t: *frame as f64 / fps, frame: *frame, frames: *frames, fps: *fps, anim: Rc::from(anim.as_str()), base_dir: job.base_dir.clone(), tol, stop: Some((failed.clone(), f)) };
            let res = lang::eval_frame(&stmts, o, assets.clone());
            {
                // The cache only grows: anything not known yet came in with this frame.
                let a = assets.borrow();
                if a.fonts.len() != known.0.len() || a.images.len() != known.1.len() {
                    let fonts: Vec<_> = a.fonts.iter().filter(|(k, _)| !known.0.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
                    let images: Vec<_> = a.images.iter().filter(|(k, _)| !known.1.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
                    known.0.extend(fonts.iter().map(|(k, _)| k.clone()));
                    known.1.extend(images.iter().map(|(k, _)| k.clone()));
                    loaded.lock().unwrap_or_else(|p| p.into_inner()).push((f, (fonts, images)));
                }
            }
            match res {
                Ok(mut sc) => {
                    // A frame after one that failed is never shown.
                    if f > failed.load(SeqCst) {
                        continue;
                    }
                    if let Some(t) = tracks {
                        let seen = check::track(&sc);
                        t.lock().unwrap_or_else(|p| p.into_inner()).push((f + first, seen));
                    }
                    sc.settings.transparent = draw.transparent;
                    // render(threads=n) is shared out between the workers.
                    sc.settings.threads = share;
                    let (w, h) = render::pixel_size(&sc.settings, draw.rscale);
                    let _room = Room::take(&room, w.saturating_mul(h).saturating_mul(FRAME_BYTES_PER_PX));
                    let rgba = render::rgba8(&render::render(&sc, draw.rscale), draw.transparent, draw.aa);
                    *out[f].lock().unwrap_or_else(|p| p.into_inner()) = Some(Ok(rgba));
                }
                Err(e) => {
                    let at = if anim.is_empty() { format!("frame {}", f + first) } else { format!("frame {} ({} frame {})", f + first, anim, frame) };
                    failed_at(&out, &failed, f, format!("{}: {}", at, e));
                }
            }
        }
    };
    let started = std::thread::scope(|s| (0..workers).filter(|_| std::thread::Builder::new().stack_size(EVAL_STACK).spawn_scoped(s, &worker).is_ok()).count());
    if started == 0 {
        return None;
    }
    let first_fail = failed.load(SeqCst);
    let mut loaded = loaded.into_inner().unwrap_or_else(|p| p.into_inner());
    loaded.retain(|(f, _)| *f <= first_fail);
    loaded.sort_by_key(|(f, _)| *f);
    // Every frame before the first failure was drawn, so this meets the failure in frame order.
    let mut frames = Vec::with_capacity(n.saturating_sub(1));
    for slot in out.into_iter().skip(1) {
        match slot.into_inner().unwrap_or_else(|p| p.into_inner()) {
            Some(Ok(rgba)) => frames.push(rgba),
            Some(Err(e)) => return Some((Err(e), loaded)),
            None => return Some((Err("a frame was not drawn".into()), loaded)),
        }
    }
    Some((Ok(frames), loaded))
}

/// A frame's share of `PARALLEL_BUDGET`, held while it is drawn, from its own size (frames can
/// differ). A frame that does not fit waits for others to finish; one bigger than the whole budget
/// is drawn alone.
struct Room<'a> {
    pool: &'a (std::sync::Mutex<usize>, std::sync::Condvar),
    bytes: usize,
}

impl<'a> Room<'a> {
    fn take(pool: &'a (std::sync::Mutex<usize>, std::sync::Condvar), bytes: usize) -> Room<'a> {
        let mut used = pool.0.lock().unwrap_or_else(|p| p.into_inner());
        while *used > 0 && used.saturating_add(bytes) > PARALLEL_BUDGET {
            used = pool.1.wait(used).unwrap_or_else(|p| p.into_inner());
        }
        *used += bytes;
        Room { pool, bytes }
    }
}

impl Drop for Room<'_> {
    fn drop(&mut self) {
        *self.pool.0.lock().unwrap_or_else(|p| p.into_inner()) -= self.bytes;
        self.pool.1.notify_all();
    }
}

fn failed_at(out: &[std::sync::Mutex<Option<Result<Vec<u8>, String>>>], failed: &std::sync::atomic::AtomicUsize, f: usize, msg: String) {
    failed.fetch_min(f, std::sync::atomic::Ordering::SeqCst);
    let mut slot = out[f].lock().unwrap_or_else(|p| p.into_inner());
    if slot.is_none() {
        *slot = Some(Err(msg));
    }
}

pub fn run(job: &Job, assets: &Rc<RefCell<Assets>>) -> Outcome {
    let t0 = Instant::now();
    let mut stmts = match lang::parse(&job.src) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string(), t0),
    };
    if let Err(e) = lang::apply_sets(&mut stmts, &job.sets) {
        return fail(e.to_string(), t0);
    }
    let base = |tol: f64| RunOpts { base_dir: job.base_dir.clone(), tol, ..Default::default() };
    let eval = |o: RunOpts| lang::eval_frame(&stmts, o, assets.clone());
    let mut scene = match eval(RunOpts { frames: job.frames.unwrap_or(1), fps: job.fps.unwrap_or(24.0), ..base(0.05) }) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string(), t0),
    };
    let anims = scene.settings.anims.clone();
    if !anims.is_empty() && job.frames.is_some() {
        return fail("--frames does not go with render(anims=), which sets the frame count; for a quick look use --preview".into(), t0);
    }
    let frames = job.frames.unwrap_or(scene.settings.frames).max(1);
    let fps = job.fps.unwrap_or(scene.settings.fps);
    let frame_opts = |f: usize, tol: f64| {
        let (anim, frame, n, fps) = frame_ctx(&anims, f, frames, fps);
        RunOpts { t: frame as f64 / fps, frame, frames: n, fps, anim, ..base(tol) }
    };
    let mut scale = job.scale.unwrap_or(scene.settings.scale);
    if job.preview {
        scale = scale.min(400.0 / scene.settings.width.max(scene.settings.height));
    }
    // Pixel art renders on its own grid, one pixel per art pixel, then scales up in whole blocks.
    let pixel = scene.settings.pixel;
    let (rscale, block) = match pixel {
        Some(n) => (1.0 / n, ((n * scale).round() as usize).max(1)),
        None => (scale, 1),
    };
    let (gw, gh) = render::pixel_size(&scene.settings, rscale);
    let (pw, ph) = (gw.saturating_mul(block), gh.saturating_mul(block));
    if pw.saturating_mul(ph) > 100_000_000 || pw > 16384 || ph > 16384 {
        if pixel.is_some() {
            return fail(format!("the pixel art would be {} x {} pixels ({} x {} art pixels, each {} x {}); at most 16384 on a side and 100 million in all (lower scale, or raise pixel=)", pw, ph, gw, gh, block, block), t0);
        }
        return fail(format!("the picture would be {} x {} pixels; at most 16384 on a side and 100 million in all (lower canvas size or scale)", pw, ph), t0);
    }
    let tol = if rscale > 4.0 { 0.2 / rscale } else { 0.05 };
    // Re-run frame 0 when the script needs the real frame count, its animation or a finer tolerance.
    if frames != job.frames.unwrap_or(1) || tol != 0.05 || !anims.is_empty() {
        scene = match eval(frame_opts(0, tol)) {
            Ok(s) => s,
            Err(e) => return fail(e.to_string(), t0),
        };
    }
    let eval_ms = ms(t0);
    let first = scene.warnings.len();
    // A few other frames of an animation, for what its first one cannot tell: the middle first, as
    // it differs most from frame 0; with several anims the middle of each, then their quarters.
    let mut samples: Vec<usize> = Vec::new();
    if frames > 1 {
        let runs: Vec<usize> = if anims.is_empty() { vec![frames] } else { anims.iter().map(|a| a.frames).collect() };
        for quarter in [2, 1, 3] {
            let mut start = 0;
            for n in &runs {
                let f = start + n * quarter / 4;
                if f > 0 && samples.len() < 12 && !samples.contains(&f) {
                    samples.push(f);
                }
                start += n;
            }
        }
    }
    let mut sampled: std::collections::HashMap<usize, Scene> = std::collections::HashMap::new();
    let mut later = std::collections::HashSet::new();
    let start: Vec<check::Track> = if frames > 1 { check::track(&scene) } else { Vec::new() };
    if start.iter().any(|t| !t.shows()) {
        for &f in &samples {
            let Ok(sc) = eval(frame_opts(f, tol)) else { break };
            later.extend(check::track(&sc).iter().filter(|t| t.shows() && start.iter().any(|s| s.name() == t.name() && !s.shows())).map(|t| t.name().to_string()));
            sampled.insert(f, sc);
            if start.iter().all(|s| s.shows() || later.contains(s.name())) {
                break;
            }
        }
    }
    let (reports, mut hidden) = check::check_first(&mut scene, &later);
    // A part hidden in frame 0 of an animation may come into view later: look at a few more
    // frames, and warn only about the parts that show in none of them.
    let mut looked = vec![0];
    if frames > 1 && !hidden.is_empty() {
        for &f in &samples {
            if !sampled.contains_key(&f) {
                let Ok(sc) = eval(frame_opts(f, tol)) else { break };
                sampled.insert(f, sc);
            }
            let sc = &sampled[&f];
            let h = check::hidden(sc);
            hidden.retain_mut(|x| match h.iter().find(|y| y.name == x.name) {
                Some(y) => {
                    x.visible = x.visible.max(y.visible);
                    true
                }
                // Gone from this frame: it still does not show.
                None => !sc.parts.iter().any(|(n, _)| **n == *x.name),
            });
            looked.push(f);
            if hidden.is_empty() {
                break;
            }
        }
    }
    looked.sort_unstable();
    // Text that is not up in frame 0 is judged in a frame where it is: one where it is not still
    // fading, if there is one.
    let mut judged: Vec<(String, String)> = Vec::new();
    for (full, &f) in [true, false].iter().flat_map(|full| samples.iter().map(move |f| (*full, f))) {
        if !sampled.contains_key(&f) {
            let Ok(sc) = eval(frame_opts(f, tol)) else { break };
            sampled.insert(f, sc);
        }
        let Some(sc) = sampled.get_mut(&f) else { break };
        let mut now: Vec<(String, String)> = Vec::new();
        for t in check::track(sc) {
            let Some(text) = t.text().filter(|_| t.shows() && (t.full() || !full)) else { continue };
            let key = (t.name().to_string(), text.to_string());
            let first = start.iter().any(|s| s.shows() && s.name() == t.name() && s.text() == t.text());
            // Text that is typed out is judged once, not letter by letter.
            if !first && !judged.iter().any(|j| j.0 == key.0 && (key.1.starts_with(&j.1) || j.1.starts_with(&key.1))) {
                now.push(key);
            }
        }
        if now.is_empty() {
            continue;
        }
        check::check(sc);
        for (name, _) in &now {
            if let Some(w) = sc.warnings.iter().find(|w| w.starts_with(&format!("text '{}' is hard to read", name))) {
                scene.warnings.push(format!("{} (frame {})", w, f));
            }
        }
        judged.extend(now);
    }
    drop(sampled);
    // These lead: a whole part nobody sees is the likeliest mistake.
    let shows: Vec<(&str, f64)> = reports.iter().map(|r| (r.name.as_str(), r.visible)).collect();
    let hw: Vec<String> = check::hidden_warnings(&hidden, &shows, frames > 1, &looked, job.full).into_iter().filter(|w| !scene.warnings.contains(w)).collect();
    scene.warnings.splice(first..first, hw);
    // A sprite sheet shows every frame as it is, in a game: look at each for parts its edge cuts
    // (a sword raised out of the cell), on all threads; at most 512 frames or two seconds.
    if job.sheet || scene.settings.sheet.is_some() {
        let cell = pixel.unwrap_or(1.0);
        let label = |f: usize| {
            let (anim, k, _, _) = frame_ctx(&anims, f, frames, fps);
            if anims.is_empty() { format!("frame {k}") } else { format!("{anim}_{k}") }
        };
        let mut found: Vec<(usize, String, f64)> = check::cut_by_edge(&scene, cell).into_iter().map(|(n, s)| (0, n, s)).collect();
        if frames > 1 {
            let ctx: Vec<(String, usize, usize, f64)> = (0..frames.min(512))
                .map(|f| {
                    let (anim, frame, n, fps) = frame_ctx(&anims, f, frames, fps);
                    (anim.to_string(), frame, n, fps)
                })
                .collect();
            let shared = assets.borrow().clone();
            let threads = if scene.settings.threads > 0 { scene.settings.threads } else { render::fx::threads() };
            found.extend(cuts_in_parallel(job, &ctx, tol, &shared, cell, threads.min(frames - 1), 2.0));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let cuts: Vec<(String, String, f64)> = found.into_iter().map(|(f, n, s)| (n, label(f), s)).collect();
        let (w, h) = (scene.settings.width, scene.settings.height);
        let cw = check::cut_warnings(&cuts, w, h);
        // These lines name every part frame 0's check finds off or mostly off the canvas; keep
        // only its hint about shapes left round (0, 0).
        scene.warnings.retain(|x| !(x.contains(" off the canvas") && !x.contains("round (0, 0)")));
        scene.warnings.extend(cw);
    }
    if let Some(n) = pixel {
        check::pixel_check(&mut scene, n);
    }
    let ascii = job.ascii.map(|c| check::ascii(&scene, c));

    // Outputs.
    let mut written: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut under_notes: Vec<String> = Vec::new();
    let mut image = None;
    // Pixel art's SVG is made from the rendered grid too.
    let under = match &job.under {
        Some(s) => {
            if !job.outs.iter().any(|p| ext(p) == "png") {
                return fail("--under needs --out NAME.png: it writes NAME.under.png beside it".into(), t0);
            }
            match parse_under(s, &job.base_dir) {
                Ok(u) => Some(u),
                Err(e) => return fail(e, t0),
            }
        }
        None => None,
    };
    let zoom = match &job.zoom {
        Some(s) => {
            if !job.outs.iter().any(|p| ext(p) == "png") {
                return fail("--zoom needs --out NAME.png: it writes NAME.zoom.png beside it".into(), t0);
            }
            if pixel.is_some() {
                return fail("--zoom is for drawings; pixel art shows every pixel already (raise render(scale=) to see it bigger)".into(), t0);
            }
            match parse_zoom(s) {
                Ok(z) => Some(z),
                Err(e) => return fail(e, t0),
            }
        }
        None => None,
    };
    let needs_raster = job.keep_image || job.outs.iter().any(|p| ext(p) != "svg") || (pixel.is_some() && !job.outs.is_empty());
    let animated = frames > 1 && job.outs.iter().any(|p| matches!(ext(p).as_str(), "gif" | "apng" | "png" | "svg"));
    if animated && pw * ph * 4 * frames > MAX_FRAME_BYTES && job.outs.iter().any(|p| matches!(ext(p).as_str(), "gif" | "apng")) {
        return fail(format!("{} frames of {} x {} is too much to hold for a GIF or APNG; use fewer frames, a smaller scale, or numbered PNG frames", frames, pw, ph), t0);
    }
    for p in &job.outs {
        if !matches!(ext(p).as_str(), "png" | "svg" | "gif" | "apng" | "mp4") {
            return fail(format!("cannot write {}: outputs are .png, .svg, .gif, .apng or .mp4", p.display()), t0);
        }
    }
    // What a video needs, looked for before anything is drawn.
    let videos: Vec<&PathBuf> = job.outs.iter().filter(|p| ext(p) == "mp4").collect();
    let mut ffmpeg = None;
    let mut audio = None;
    if !videos.is_empty() {
        if frames < 2 {
            return fail("an .mp4 needs more than one frame: set render(frames=72, fps=24) for three seconds, or name its scenes with anims=".into(), t0);
        }
        let sound = match (&job.audio, &scene.settings.audio) {
            (Some(a), _) | (None, Some(a)) => crate::video::sound(a, &job.base_dir).map(Some),
            _ => Ok(None),
        };
        match (crate::video::find(), sound) {
            (Ok(f), Ok(s)) => (ffmpeg, audio) = (Some(f), s),
            (Err(e), _) | (_, Err(e)) => return fail(e, t0),
        }
    } else if job.audio.is_some() {
        return fail("--audio needs --out NAME.mp4: the other outputs have no sound".into(), t0);
    } else if !job.outs.is_empty() && (scene.settings.audio.is_some() || scene.settings.fade > 0.0) {
        notes.push("render: audio= and fade= are for an .mp4; the other outputs leave them out".into());
    }
    // A sprite sheet: every frame in one PNG, plus a JSON file of where each frame is.
    let sheet_cols = if job.sheet { Some(scene.settings.sheet.unwrap_or(0)) } else { scene.settings.sheet };
    let sheet = sheet_cols.filter(|_| job.outs.iter().any(|p| ext(p) == "png")).map(|c| sheet_layout(&anims, frames, c, pw));
    if let Some(l) = &sheet {
        let (sw, sh) = (l.cols * pw, l.rows * ph);
        if sw > 16384 || sh > 16384 || sw * sh > 100_000_000 || pw * ph * 4 * frames > MAX_FRAME_BYTES {
            return fail(format!("the sprite sheet would be {} x {} pixels ({} columns, {} rows of {} x {}); at most 16384 on a side and 100 million in all: set render(sheet=columns), use fewer frames or a smaller scale", sw, sh, l.cols, l.rows, pw, ph), t0);
        }
    }
    // Sprites need clear pixels around them: a sheet with no background is transparent.
    let transparent = scene.settings.transparent || (sheet.is_some() && scene.settings.background.is_none());
    scene.settings.transparent = transparent;
    let mut rgba0: Option<Vec<u8>> = None;
    let raster = |sc: &Scene| render::rgba8(&render::render(sc, rscale), transparent, pixel.is_none());
    if needs_raster {
        rgba0 = Some(raster(&scene));
    }
    let mut all_frames: Vec<Vec<u8>> = Vec::new();
    let mut scenes: Vec<Scene> = Vec::new();
    // Frames are independent: draw several at once, the threads shared out between them, unless
    // an animated SVG needs every frame's scene or the script pins one thread (render(threads=1)).
    // A video's frames are drawn on their own, further down.
    let held = |p: &PathBuf| !matches!(ext(p).as_str(), "svg" | "mp4");
    let want_rgba = job.outs.iter().any(held) || pixel.is_some();
    let want_scenes = job.outs.iter().any(|p| ext(p) == "svg");
    let threads = if scene.settings.threads > 0 { scene.settings.threads } else { render::fx::threads() };
    let (fw, fh) = render::pixel_size(&scene.settings, rscale);
    let fit = (PARALLEL_BUDGET / fw.saturating_mul(fh).saturating_mul(FRAME_BYTES_PER_PX).max(1)).max(1);
    let workers = threads.min(frames.saturating_sub(1)).min(fit);
    let parallel = if animated && want_rgba && !want_scenes && workers > 1 {
        let ctx: Vec<(String, usize, usize, f64)> = (0..frames)
            .map(|f| {
                let (anim, frame, n, fps) = frame_ctx(&anims, f, frames, fps);
                (anim.to_string(), frame, n, fps)
            })
            .collect();
        let shared = assets.borrow().clone();
        let draw = FrameDraw { transparent, rscale, aa: pixel.is_none() };
        frames_in_parallel(job, &ctx, tol, &shared, draw, workers, (threads / workers).max(1), 0, None)
    } else {
        None
    };
    // The cache as the one-thread loop leaves it: what each frame loaded, in frame order.
    let keep = |loaded: Vec<(usize, Loaded)>| {
        let mut a = assets.borrow_mut();
        for (_, (fonts, images)) in loaded {
            for (k, v) in fonts {
                a.fonts.entry(k).or_insert(v);
            }
            for (k, v) in images {
                a.images.entry(k).or_insert(v);
            }
        }
    };
    if let Some((res, loaded)) = parallel {
        keep(loaded);
        match res {
            Ok(rest) => {
                all_frames.push(rgba0.clone().unwrap_or_default());
                all_frames.extend(rest);
            }
            Err(e) => return fail(e, t0),
        }
    } else if animated {
        for f in 0..frames {
            let mut sc = if f == 0 {
                scene.clone()
            } else {
                let o = frame_opts(f, tol);
                let at = if o.anim.is_empty() { format!("frame {}", f) } else { format!("frame {} ({} frame {})", f, o.anim, o.frame) };
                match eval(o) {
                    Ok(s) => s,
                    Err(e) => return fail(format!("{}: {}", at, e), t0),
                }
            };
            sc.settings.transparent = transparent;
            if want_rgba {
                let rgba = if f == 0 { rgba0.clone().unwrap_or_default() } else { raster(&sc) };
                all_frames.push(rgba);
            }
            scenes.push(sc);
        }
    }
    // A video: its frames are drawn a batch at a time and handed to ffmpeg, so its length is not
    // held in memory. Pixel art's small grids are all kept: its palette is chosen over every frame.
    if let Some(exe) = &ffmpeg {
        let ctx: Vec<(String, usize, usize, f64)> = (0..frames)
            .map(|f| {
                let (anim, frame, n, fps) = frame_ctx(&anims, f, frames, fps);
                (anim.to_string(), frame, n, fps)
            })
            .collect();
        // Scenes may each have their own fps; the video has the fastest, and slower frames repeat.
        let vfps = ctx.iter().map(|c| c.3).fold(0.1, f64::max);
        let mut time = 0.0;
        let ends: Vec<usize> = ctx.iter().map(|c| { time += 1.0 / c.3; (time * vfps).round() as usize }).collect();
        let times = |f: usize| ends[f] - if f == 0 { 0 } else { ends[f - 1] };
        if pixel.is_some() && gw * gh * 4 * frames > MAX_FRAME_BYTES {
            return fail(format!("{} frames of {} x {} art pixels is too much to hold; use fewer frames", frames, gw, gh), t0);
        }
        let mut encoders = Vec::new();
        for p in &videos {
            if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    return fail(format!("cannot create {}: {}", dir.display(), e), t0);
                }
            }
            match crate::video::Encoder::start(exe, p, pw, ph, vfps, ends[frames - 1], audio.as_deref()) {
                Ok(e) => encoders.push(e),
                Err(e) => return fail(e, t0),
            }
        }
        // The last picture of the scene before, while the next one fades in over it.
        let (fade, mut before, mut mixed) = (scene.settings.fade, Vec::new(), Vec::new());
        let mut send = |f: usize, rgba: &[u8]| -> Result<(), String> {
            if rgba.len() != pw * ph * 4 {
                return Err(format!("frame {} is not {} x {} pixels like the first: every frame of a video is the same size", f, pw, ph));
            }
            let (_, k, n, rate) = &ctx[f];
            let part = (*k as f64 + 1.0) / (fade * rate + 1.0);
            let shown = if f > *k && part < 1.0 {
                let p = (part * 256.0).round() as u32;
                mixed.clear();
                mixed.extend(rgba.iter().zip(&before).map(|(new, old): (&u8, &u8)| ((*new as u32 * p + *old as u32 * (256 - p) + 128) >> 8) as u8));
                &mixed[..]
            } else {
                rgba
            };
            for e in encoders.iter_mut() {
                for _ in 0..times(f) {
                    e.push(shown)?;
                }
            }
            if fade > 0.0 && k + 1 == *n && f + 1 < frames {
                before = shown.to_vec();
            }
            Ok(())
        };
        let mut small: Vec<Vec<u8>> = Vec::new();
        let mut take = |f: usize, rgba: Vec<u8>| if pixel.is_some() { small.push(rgba); Ok(()) } else { send(f, &rgba) };
        let opaque = |sc: &mut Scene| {
            sc.settings.transparent = false;
            render::rgba8(&render::render(sc, rscale), false, pixel.is_none())
        };
        let tracks: Tracks = std::sync::Mutex::new(vec![(0, check::track(&scene))]);
        let follow = scene.parts.len().saturating_mul(frames) <= 400_000;
        if let Err(e) = take(0, opaque(&mut scene.clone())) {
            return fail(e, t0);
        }
        let batch = (256_000_000 / (gw * gh * 4).max(1)).clamp(workers.max(1), 512);
        let mut from = 1;
        while from < frames {
            let to = (from + batch).min(frames);
            let workers = workers.min(to - from);
            let drawn = if workers > 1 {
                let shared = assets.borrow().clone();
                let draw = FrameDraw { transparent: false, rscale, aa: pixel.is_none() };
                frames_in_parallel(job, &ctx[from - 1..to], tol, &shared, draw, workers, (threads / workers).max(1), from - 1, follow.then_some(&tracks))
            } else {
                None
            };
            let done = if let Some((res, loaded)) = drawn {
                keep(loaded);
                res.and_then(|fr| fr.into_iter().enumerate().try_for_each(|(k, rgba)| take(from + k, rgba)))
            } else {
                (from..to).try_for_each(|f| {
                    let mut sc = eval(frame_opts(f, tol)).map_err(|e| format!("frame {}: {}", f, e))?;
                    if follow {
                        tracks.lock().unwrap_or_else(|p| p.into_inner()).push((f, check::track(&sc)));
                    }
                    take(f, opaque(&mut sc))
                })
            };
            if let Err(e) = done {
                return fail(e, t0);
            }
            from = to;
        }
        if pixel.is_some() {
            let pal = scene.settings.palette.as_ref().map(|p| render::pixel::resolve(p, &small.iter().map(|f| f.as_slice()).collect::<Vec<_>>()));
            for (f, g) in small.iter_mut().enumerate() {
                if let Some(p) = &pal {
                    render::pixel::snap(g, gw, p, scene.settings.dither);
                }
                if let Err(e) = send(f, &render::pixel::upscale(g, gw, gh, block)) {
                    return fail(e, t0);
                }
            }
        }
        for e in encoders {
            if let Err(e) = e.finish() {
                return fail(e, t0);
            }
        }
        if scene.settings.transparent {
            notes.push("an .mp4 has no transparency: what is clear is white in it (.apng keeps it clear)".into());
        }
        if follow {
            let mut seen = tracks.into_inner().unwrap_or_else(|p| p.into_inner());
            seen.sort_by_key(|(f, _)| *f);
            let seen: Vec<Vec<check::Track>> = seen.into_iter().map(|(_, t)| t).collect();
            let shots: Vec<(&str, f64)> = ctx.iter().map(|c| (c.0.as_str(), c.3)).collect();
            scene.warnings.extend(check::motion_warnings(&seen, &shots, scene.settings.width, scene.settings.height));
        }
    }
    // Pixel art: snap to the palette (chosen over every frame), keep the grid for SVG, and scale
    // the rest up in blocks.
    let mut grids: Vec<Vec<u8>> = Vec::new();
    // The palette's size: as given until the picture chooses one (it may need fewer colours).
    let mut palette_len = scene.settings.palette.as_ref().map(|p| match p {
        crate::scene::PixelPalette::Colors(cs) => cs.len(),
        crate::scene::PixelPalette::Count(n) => *n,
    });
    if pixel.is_some() && rgba0.is_some() {
        let pal = scene.settings.palette.as_ref().map(|p| {
            let fr: Vec<&[u8]> = if animated { all_frames.iter().map(|f| f.as_slice()).collect() } else { vec![rgba0.as_deref().unwrap_or(&[])] };
            render::pixel::resolve(p, &fr)
        });
        palette_len = pal.as_ref().map(|p| p.len()).or(palette_len);
        let finish = |f: &mut Vec<u8>, grids: &mut Vec<Vec<u8>>| {
            if let Some(p) = &pal {
                render::pixel::snap(f, gw, p, scene.settings.dither);
            }
            grids.push(f.clone());
            *f = render::pixel::upscale(f, gw, gh, block);
        };
        if animated {
            for f in all_frames.iter_mut() {
                finish(f, &mut grids);
            }
            rgba0 = all_frames.first().cloned();
        } else if let Some(f) = rgba0.as_mut() {
            finish(f, &mut grids);
        }
    }
    let sheet_rgba = sheet.as_ref().map(|l| {
        let fr: Vec<&[u8]> = if animated { all_frames.iter().map(|f| f.as_slice()).collect() } else { vec![rgba0.as_deref().unwrap_or(&[])] };
        compose_sheet(l, pw, ph, &fr)
    });
    for p in &job.outs {
        if let Some(dir) = p.parent() {
            if !dir.as_os_str().is_empty() && !dir.exists() {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    return fail(format!("cannot create {}: {}", dir.display(), e), t0);
                }
            }
        }
        let e = ext(p);
        let res: Result<(), String> = (|| {
            match e.as_str() {
                "png" if sheet.is_some() => {
                    let l = sheet.as_ref().unwrap();
                    let (sw, sh) = (l.cols * pw, l.rows * ph);
                    write(p, &crate::codec::png::encode_png(sw as u32, sh as u32, sheet_rgba.as_deref().unwrap_or(&[]), true))?;
                    written.push(p.display().to_string());
                    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "sprite".into());
                    let groups: Vec<(String, usize, usize, f64)> = if anims.is_empty() {
                        vec![(stem, 0, frames, fps)]
                    } else {
                        let mut from = 0;
                        anims
                            .iter()
                            .map(|a| {
                                from += a.frames;
                                (a.name.clone(), from - a.frames, a.frames, a.fps.unwrap_or(fps))
                            })
                            .collect()
                    };
                    let image = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let jp = p.with_extension("json");
                    write(&jp, sheet_json(l, pw, ph, &groups, &image).dump().as_bytes())?;
                    written.push(jp.display().to_string());
                }
                "png" if animated => {
                    for (f, fr) in all_frames.iter().enumerate() {
                        let fp = numbered(p, f);
                        write(&fp, &crate::codec::png::encode_png(pw as u32, ph as u32, fr, transparent))?;
                        if f == 0 || f + 1 == all_frames.len() {
                            written.push(fp.display().to_string());
                        }
                    }
                }
                "png" => {
                    write(p, &crate::codec::png::encode_png(pw as u32, ph as u32, rgba0.as_deref().unwrap_or(&[]), transparent))?;
                    written.push(p.display().to_string());
                }
                "svg" if pixel.is_some() => {
                    let cell = pixel.unwrap_or(1.0);
                    for (f, g) in grids.iter().enumerate() {
                        let fp = if animated { numbered(p, f) } else { p.clone() };
                        write(&fp, render::pixel::svg(g, gw, gh, cell).as_bytes())?;
                        if f == 0 || f + 1 == grids.len() {
                            written.push(fp.display().to_string());
                        }
                    }
                }
                "svg" if animated => {
                    for (f, sc) in scenes.iter().enumerate() {
                        let fp = numbered(p, f);
                        write(&fp, crate::export::svg(sc, &mut notes).as_bytes())?;
                        if f == 0 || f + 1 == scenes.len() {
                            written.push(fp.display().to_string());
                        }
                    }
                }
                "svg" => {
                    write(p, crate::export::svg(&scene, &mut notes).as_bytes())?;
                    written.push(p.display().to_string());
                }
                "gif" => {
                    let fr = if animated { all_frames.clone() } else { vec![rgba0.clone().unwrap_or_default()] };
                    write(p, &crate::codec::gif::encode_gif(pw as u32, ph as u32, &fr, fps))?;
                    written.push(p.display().to_string());
                }
                // Written above, frame by frame.
                "mp4" => written.push(p.display().to_string()),
                _ => {
                    let fr = if animated { all_frames.clone() } else { vec![rgba0.clone().unwrap_or_default()] };
                    write(p, &crate::codec::png::encode_apng(pw as u32, ph as u32, &fr, fps, transparent))?;
                    written.push(p.display().to_string());
                }
            }
            Ok(())
        })();
        if let Err(m) = res {
            return fail(m, t0);
        }
    }
    // Tracing pictures and the zoomed window, beside each PNG: frame 0 against the reference.
    if let (true, Some(pic)) = (under.is_some() || zoom.is_some(), &rgba0) {
        let refpic = match &under {
            Some(u) => match load_ref(u) {
                Ok(r) => Some(r),
                Err(e) => return fail(e, t0),
            },
            None => None,
        };
        let mut imgs: Vec<(&str, usize, usize, Vec<u8>)> = Vec::new();
        let (mut ppaper, mut rpaper) = (1.0, 1.0);
        if let Some(r) = &refpic {
            let s = pw as f64 / scene.settings.width.max(1e-9);
            let tr = match trace_over(r, pic, pw, ph, s) {
                Ok(t) => t,
                Err(e) => return fail(e, t0),
            };
            imgs.push(("under.png", pw, ph, tr.over));
            imgs.push(("diff.png", pw, ph, tr.diff));
            under_notes = tr.notes;
            let pd = darkness(&pic.chunks_exact(4).map(lum_of).collect::<Vec<f64>>(), tr.ppaper);
            under_notes.extend(line_offsets(r, &scene, tr.rpaper, Some((&pd, pw, ph, s))));
            (ppaper, rpaper) = (tr.ppaper, tr.rpaper);
        } else if zoom.is_some() {
            let lums: Vec<f64> = pic.chunks_exact(4).map(lum_of).collect();
            ppaper = paper_of(&lums, &vec![true; lums.len()]);
        }
        if let Some(z) = &zoom {
            let (w, h, img) = zoom_view(&scene, z, ppaper, refpic.as_ref().map(|r| (r, rpaper)));
            imgs.push(("zoom.png", w, h, img));
        }
        for p in job.outs.iter().filter(|p| ext(p) == "png") {
            for (suffix, w, h, img) in &imgs {
                let up = p.with_extension(suffix);
                if let Err(e) = write(&up, &crate::codec::png::encode_png(*w as u32, *h as u32, img, false)) {
                    return fail(e, t0);
                }
                written.push(up.display().to_string());
            }
        }
    }
    if job.keep_image {
        image = match (&sheet, sheet_rgba) {
            (Some(l), Some(s)) => Some(((l.cols * pw) as u32, (l.rows * ph) as u32, s)),
            _ => rgba0.map(|r| (pw as u32, ph as u32, r)),
        };
    }
    notes.dedup();
    for n in notes {
        scene.warnings.push(n);
    }

    // The report.
    let mut j = Json::obj();
    j.set("ok", Json::Bool(true));
    j.set("elapsed_ms", Json::Num(ms(t0)));
    if job.full {
        j.set("eval_ms", Json::Num(eval_ms));
    }
    j.set("canvas", Json::Arr(vec![num(scene.settings.width, true), num(scene.settings.height, true)]));
    if needs_raster || !job.outs.is_empty() {
        j.set("pixels", Json::Arr(vec![Json::Num(pw as f64), Json::Num(ph as f64)]));
    }
    let mut parts = Json::obj();
    // Part names are unique.
    for r in &reports {
        parts.push(&r.name, part_json(r, job.full));
    }
    j.set("parts", parts);
    if !scene.lights.is_empty() {
        j.set("lights", Json::Num(scene.lights.len() as f64));
    }
    if frames > 1 {
        j.set("frames", Json::Num(frames as f64));
        j.set("fps", Json::Num(fps));
    }
    if !anims.is_empty() {
        j.set(
            "anims",
            Json::Arr(
                anims
                    .iter()
                    .map(|a| {
                        let mut o = Json::obj();
                        o.set("name", Json::str(a.name.clone()));
                        o.set("frames", Json::Num(a.frames as f64));
                        o.set("fps", Json::Num(a.fps.unwrap_or(fps)));
                        o
                    })
                    .collect(),
            ),
        );
    }
    if let Some(n) = pixel {
        let mut o = Json::obj();
        o.set("grid", Json::Arr(vec![Json::Num(gw as f64), Json::Num(gh as f64)]));
        o.set("cell", num(n, true));
        o.set("block", Json::Num(block as f64));
        if let Some(k) = palette_len {
            o.set("palette", Json::Num(k as f64));
        }
        j.set("pixel", o);
    }
    if let Some(l) = &sheet {
        let mut o = Json::obj();
        o.set("columns", Json::Num(l.cols as f64));
        o.set("rows", Json::Num(l.rows as f64));
        o.set("cell", Json::Arr(vec![Json::Num(pw as f64), Json::Num(ph as f64)]));
        o.set("size", Json::Arr(vec![Json::Num((l.cols * pw) as f64), Json::Num((l.rows * ph) as f64)]));
        j.set("sheet", o);
    }
    if !scene.warnings.is_empty() {
        j.set("warnings", Json::Arr(scene.warnings.iter().map(|w| Json::str(w.clone())).collect()));
    }
    if !scene.log.is_empty() {
        j.set("log", Json::Arr(scene.log.iter().map(|w| Json::str(w.clone())).collect()));
    }
    if !written.is_empty() {
        j.set("written", Json::Arr(written.iter().map(|w| Json::str(w.clone())).collect()));
    }
    if let Some(a) = &ascii {
        j.set("ascii", Json::str(a.clone()));
    }

    let mut text = format!(
        "canvas {} x {}, {} part{}{}{}\n",
        fmt(scene.settings.width),
        fmt(scene.settings.height),
        reports.len(),
        if reports.len() == 1 { "" } else { "s" },
        if scene.lights.is_empty() { String::new() } else { format!(", {} light{}", scene.lights.len(), if scene.lights.len() == 1 { "" } else { "s" }) },
        if frames > 1 { format!(", {} frames at {} fps", frames, fmt(fps)) } else { String::new() }
    );
    if !anims.is_empty() {
        let list: Vec<String> = anims.iter().map(|a| format!("{} {}{}", a.name, a.frames, a.fps.map(|f| format!(" at {} fps", fmt(f))).unwrap_or_default())).collect();
        text.push_str(&format!("anims: {}\n", list.join(", ")));
    }
    if pixel.is_some() {
        text.push_str(&format!(
            "pixel art: {} x {} art pixels, each {} x {} px{}\n",
            gw,
            gh,
            block,
            block,
            palette_len.map(|k| format!(", {} colours", k)).unwrap_or_default()
        ));
    }
    if let Some(l) = &sheet {
        text.push_str(&format!("sheet: {} x {} cells of {} x {} px ({} x {})\n", l.cols, l.rows, pw, ph, l.cols * pw, l.rows * ph));
    }
    for r in &reports {
        text.push_str(&part_line(r));
        text.push('\n');
    }
    for l in &scene.log {
        text.push_str(&format!("log: {}\n", l));
    }
    if let Some(a) = &ascii {
        text.push_str(a);
    }
    for w in &written {
        text.push_str(&format!("wrote {}\n", w));
    }
    // The comparison with the reference: a guide to where to look, not warnings to clear (two
    // drawings never match pixel for pixel, so it never goes quiet).
    for n in &under_notes {
        text.push_str(&format!("{}\n", n));
    }
    if !under_notes.is_empty() {
        j.set("under", Json::Arr(under_notes.iter().map(|w| Json::str(w.clone())).collect()));
    }
    Outcome { ok: true, json: j, text, warnings: scene.warnings.clone(), ascii, image, written }
}

fn part_json(r: &PartReport, full: bool) -> Json {
    let mut p = Json::obj();
    if let Some(t) = &r.text {
        p.set("text", Json::str(t.clone()));
    }
    p.set("area", num(r.area, full));
    if r.bbox.is_empty() {
        p.set("empty", Json::Bool(true));
    } else {
        p.set("bbox_min", pt(r.bbox.min, full));
        p.set("bbox_max", pt(r.bbox.max, full));
    }
    if r.pieces != 1 || full {
        p.set("pieces", Json::Num(r.pieces as f64));
    }
    if r.holes > 0 || full {
        p.set("holes", Json::Num(r.holes as f64));
    }
    if r.visible < 0.995 || full {
        p.set("visible", Json::Num((r.visible * 100.0).round() / 100.0));
    }
    if r.outside > 0.005 || full {
        p.set("outside", Json::Num((r.outside * 100.0).round() / 100.0));
    }
    if let Some(c) = r.contrast {
        p.set("contrast", Json::Num((c * 10.0).round() / 10.0));
    }
    if full {
        if let Some(f) = &r.fill {
            p.set("fill", Json::str(f.clone()));
        }
        p.set("verts", Json::Num(r.verts as f64));
        p.set("perimeter", Json::Num(r.perimeter));
    }
    p
}

fn part_line(r: &PartReport) -> String {
    let mut s = format!("- {}:", r.name);
    if let Some(t) = &r.text {
        let short: String = t.chars().take(32).collect();
        s.push_str(&format!(" text={:?}", if t.chars().count() > 32 { format!("{}...", short) } else { short }));
    }
    if r.bbox.is_empty() {
        s.push_str(" empty");
        return s;
    }
    s.push_str(&format!(" area={} bbox={}..{}", fmt(sig(r.area)), fmt_pt(r.bbox.min), fmt_pt(r.bbox.max)));
    if r.pieces != 1 {
        s.push_str(&format!(" pieces={}", r.pieces));
    }
    if r.holes > 0 {
        s.push_str(&format!(" holes={}", r.holes));
    }
    if r.visible < 0.995 {
        s.push_str(&format!(" vis={}%", (r.visible * 100.0).round()));
    }
    if r.outside > 0.005 {
        s.push_str(&format!(" out={}%", (r.outside * 100.0).round()));
    }
    if let Some(c) = r.contrast {
        s.push_str(&format!(" contrast={:.1}", c));
    }
    s
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn numbered(p: &Path, f: usize) -> PathBuf {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let e = ext(p);
    p.with_file_name(format!("{}_{:04}.{}", stem, f, e))
}

fn write(p: &Path, data: &[u8]) -> Result<(), String> {
    std::fs::write(p, data).map_err(|e| format!("cannot write {}: {}", p.display(), e))
}
