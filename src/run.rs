//! One run of a script: evaluate, check, render and write the outputs. Shared by the command
//! line and the MCP server.

use crate::check::{self, fmt, fmt_pt, PartReport};
use crate::json::Json;
use crate::lang::{self, Assets, RunOpts};
use crate::render;
use crate::scene::Scene;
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
    /// Keep frame 0 as RGBA (for the MCP server to show).
    pub keep_image: bool,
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

pub fn run(job: &Job, assets: &Rc<RefCell<Assets>>) -> Outcome {
    let t0 = Instant::now();
    let mut stmts = match lang::parse(&job.src) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string(), t0),
    };
    if let Err(e) = lang::apply_sets(&mut stmts, &job.sets) {
        return fail(e.to_string(), t0);
    }
    let opts = |t: f64, frame: usize, frames: usize, fps: f64, tol: f64| RunOpts { t, frame, frames, fps, base_dir: job.base_dir.clone(), tol };
    let eval = |o: RunOpts| lang::eval_frame(&stmts, o, assets.clone());
    let mut scene = match eval(opts(0.0, 0, job.frames.unwrap_or(1), job.fps.unwrap_or(24.0), 0.05)) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string(), t0),
    };
    let frames = job.frames.unwrap_or(scene.settings.frames).max(1);
    let fps = job.fps.unwrap_or(scene.settings.fps);
    let mut scale = job.scale.unwrap_or(scene.settings.scale);
    if job.preview {
        scale = scale.min(400.0 / scene.settings.width.max(scene.settings.height));
    }
    let (pw, ph) = render::pixel_size(&scene.settings, scale);
    if pw * ph > 100_000_000 || pw > 16384 || ph > 16384 {
        return fail(format!("the picture would be {} x {} pixels; at most 16384 on a side and 100 million in all (lower canvas size or scale)", pw, ph), t0);
    }
    let tol = if scale > 4.0 { 0.2 / scale } else { 0.05 };
    // Re-run frame 0 when the script needs the real frame count or a finer tolerance.
    if frames != job.frames.unwrap_or(1) || tol != 0.05 {
        scene = match eval(opts(0.0, 0, frames, fps, tol)) {
            Ok(s) => s,
            Err(e) => return fail(e.to_string(), t0),
        };
    }
    let eval_ms = ms(t0);
    let reports = check::check(&mut scene);
    let ascii = job.ascii.map(|c| check::ascii(&scene, c));

    // Outputs.
    let mut written: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut image = None;
    let needs_raster = job.keep_image || job.outs.iter().any(|p| ext(p) != "svg");
    let animated = frames > 1 && job.outs.iter().any(|p| matches!(ext(p).as_str(), "gif" | "apng" | "png" | "svg"));
    if animated && pw * ph * 4 * frames > MAX_FRAME_BYTES && job.outs.iter().any(|p| matches!(ext(p).as_str(), "gif" | "apng")) {
        return fail(format!("{} frames of {} x {} is too much to hold for a GIF or APNG; use fewer frames, a smaller scale, or numbered PNG frames", frames, pw, ph), t0);
    }
    for p in &job.outs {
        if !matches!(ext(p).as_str(), "png" | "svg" | "gif" | "apng") {
            return fail(format!("cannot write {}: outputs are .png, .svg, .gif or .apng", p.display()), t0);
        }
    }
    let transparent = scene.settings.transparent;
    let mut rgba0: Option<Vec<u8>> = None;
    if needs_raster {
        let cv = render::render(&scene, scale);
        rgba0 = Some(render::to_rgba8(&cv, transparent));
    }
    let mut all_frames: Vec<Vec<u8>> = Vec::new();
    let mut scenes: Vec<Scene> = Vec::new();
    if animated {
        for f in 0..frames {
            let sc = if f == 0 {
                scene.clone()
            } else {
                match eval(opts(f as f64 / fps, f, frames, fps, tol)) {
                    Ok(s) => s,
                    Err(e) => return fail(format!("frame {}: {}", f, e), t0),
                }
            };
            if job.outs.iter().any(|p| ext(p) != "svg") {
                let rgba = if f == 0 { rgba0.clone().unwrap_or_default() } else { render::to_rgba8(&render::render(&sc, scale), transparent) };
                all_frames.push(rgba);
            }
            scenes.push(sc);
        }
    }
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
    if job.keep_image {
        image = rgba0.map(|r| (pw as u32, ph as u32, r));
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
    for r in &reports {
        parts.set(&r.name, part_json(r, job.full));
    }
    j.set("parts", parts);
    if !scene.lights.is_empty() {
        j.set("lights", Json::Num(scene.lights.len() as f64));
    }
    if frames > 1 {
        j.set("frames", Json::Num(frames as f64));
        j.set("fps", Json::Num(fps));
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
