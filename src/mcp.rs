//! `plume mcp`: an MCP server on stdio (newline-delimited JSON-RPC 2.0) with the tools `spec`,
//! `eval` and `render`. It runs scripts in-process, so it needs nothing but this binary.

use crate::json::{self, Json};
use crate::lang::Assets;
use crate::run::{self, Job};
use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn tools() -> Json {
    let schema = |props: &str, req: &str| json::parse(&format!(r#"{{"type":"object","properties":{{{}}},"required":[{}]}}"#, props, req)).unwrap_or(Json::Null);
    let tool = |name: &str, desc: &str, s: Json| {
        let mut t = Json::obj();
        t.set("name", Json::str(name));
        t.set("description", Json::str(desc));
        t.set("inputSchema", s);
        t
    };
    Json::Arr(vec![
        tool(
            "spec",
            "The Plume language reference (drawing and animation scripts). Read it before writing a script; topics: look, pencil, scene, anim, more, cli, all.",
            schema(r#""topic":{"type":"string","description":"look | pencil | scene | anim | more | cli | all; empty for the core"}"#, ""),
        ),
        tool(
            "eval",
            "Run a Plume script and get the compact check of every part (area, box, pieces, holes, how much is visible, off-canvas, text contrast) plus warnings. Optionally write files (.png .svg .gif .apng, or .mp4 if ffmpeg is installed). For many models at once give `scripts` and/or `sets` with `out_dir`.",
            schema(
                r#""script":{"type":"string"},"scripts":{"type":"object","description":"name -> script, for a batch"},"sets":{"type":"array","description":"variants: objects like {\"w\": 2} or strings like \"w=2;c=\\\"red\\\"\""},"out":{"type":"array","items":{"type":"string"}},"out_dir":{"type":"string"},"ext":{"type":"array","items":{"type":"string"}},"ascii":{"type":"integer","description":"columns of a text picture (0 for none)"},"full":{"type":"boolean"},"cwd":{"type":"string"}"#,
                "",
            ),
        ),
        tool(
            "render",
            "Run a Plume script, write the picture and show it. `preview` renders 400 px on the long side. `show` is the width of the image sent back (default 512, 0 for none).",
            schema(
                r#""script":{"type":"string"},"out":{"type":"string","description":".png .svg .gif .apng, or .mp4 (needs ffmpeg installed)"},"preview":{"type":"boolean"},"scale":{"type":"number"},"frames":{"type":"integer"},"sheet":{"type":"boolean","description":"write the frames as one sprite-sheet PNG plus a .json of frame positions"},"audio":{"type":"string","description":"a sound file for an .mp4"},"show":{"type":"integer"},"cwd":{"type":"string"}"#,
                r#""script","out""#,
            ),
        ),
    ])
}

fn text_content(s: impl Into<String>) -> Json {
    let mut c = Json::obj();
    c.set("type", Json::str("text"));
    c.set("text", Json::str(s.into()));
    c
}

fn result(content: Vec<Json>, is_error: bool) -> Json {
    let mut r = Json::obj();
    r.set("content", Json::Arr(content));
    r.set("isError", Json::Bool(is_error));
    r
}

fn cwd(args: &Json) -> PathBuf {
    if let Some(c) = args.get("cwd").and_then(|c| c.as_str()) {
        return PathBuf::from(c);
    }
    if let Ok(d) = std::env::var("PLUME_MCP_DIR") {
        return PathBuf::from(d);
    }
    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // Desktop apps start servers in / or their install folder: use a home folder then.
    if here.parent().is_none() || here.to_string_lossy().contains("Program Files") {
        if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let d = PathBuf::from(h).join("plume-mcp");
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
    }
    here
}

fn resolve(base: &Path, p: &str) -> PathBuf {
    let q = Path::new(p);
    if q.is_absolute() {
        q.to_path_buf()
    } else {
        base.join(q)
    }
}

/// A JSON value as a script expression (for `sets`).
fn to_expr(v: &Json) -> String {
    match v {
        Json::Num(n) => crate::lang::value::fmt_num(*n),
        Json::Bool(b) => if *b { "true" } else { "false" }.into(),
        Json::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        Json::Arr(a) => format!("({})", a.iter().map(to_expr).collect::<Vec<_>>().join(", ")),
        _ => "0".into(),
    }
}

fn sets_of(args: &Json) -> Vec<Option<String>> {
    match args.get("sets").and_then(|s| s.as_arr()) {
        None => vec![None],
        Some(a) if a.is_empty() => vec![None],
        Some(a) => a
            .iter()
            .map(|v| match v {
                Json::Str(s) => Some(s.clone()),
                Json::Obj(o) => Some(o.iter().map(|(k, v)| format!("{}={}", k, to_expr(v))).collect::<Vec<_>>().join(";")),
                _ => None,
            })
            .collect(),
    }
}

fn downscale(w: u32, h: u32, rgba: &[u8], tw: u32) -> (u32, u32, Vec<u8>) {
    if tw == 0 || tw >= w {
        return (w, h, rgba.to_vec());
    }
    let th = ((h as f64 * tw as f64 / w as f64).round() as u32).max(1);
    let mut out = vec![0u8; (tw * th * 4) as usize];
    let (sx, sy) = (w as f64 / tw as f64, h as f64 / th as f64);
    for y in 0..th {
        for x in 0..tw {
            let (x0, x1) = ((x as f64 * sx) as u32, (((x + 1) as f64 * sx).ceil() as u32).min(w));
            let (y0, y1) = ((y as f64 * sy) as u32, (((y + 1) as f64 * sy).ceil() as u32).min(h));
            let mut acc = [0u32; 4];
            let mut n = 0;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * tw + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    (tw, th, out)
}

fn call_tool(name: &str, args: &Json, assets: &Rc<RefCell<Assets>>) -> Json {
    match name {
        "spec" => {
            let t = args.get("topic").and_then(|t| t.as_str()).unwrap_or("");
            match crate::spec::topic(t) {
                Some(s) => result(vec![text_content(s)], false),
                None => result(vec![text_content(format!("no topic '{}' (topics: {})", t, crate::spec::TOPICS.join(" ")))], true),
            }
        }
        "eval" => {
            let base = cwd(args);
            let mut scripts: Vec<(String, String)> = Vec::new();
            if let Some(Json::Obj(o)) = args.get("scripts") {
                for (k, v) in o {
                    scripts.push((k.clone(), v.as_str().unwrap_or("").to_string()));
                }
            }
            if let Some(s) = args.get("script").and_then(|s| s.as_str()) {
                scripts.push(("model".into(), s.to_string()));
            }
            if scripts.is_empty() {
                return result(vec![text_content("eval needs `script` (or `scripts`)")], true);
            }
            let sets = sets_of(args);
            let out_dir = args.get("out_dir").and_then(|d| d.as_str()).map(|d| resolve(&base, d));
            let exts: Vec<String> = args.get("ext").and_then(|e| e.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim_start_matches('.').to_string())).collect()).unwrap_or_else(|| vec!["png".into()]);
            let outs: Vec<PathBuf> = args.get("out").and_then(|o| o.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| resolve(&base, s))).collect()).unwrap_or_default();
            let ascii = args.get("ascii").and_then(|a| a.as_f64()).filter(|a| *a > 0.0).map(|a| a as usize);
            let full = args.get("full").and_then(|f| f.as_bool()).unwrap_or(false);
            let batch = scripts.len() > 1 || sets.len() > 1 || out_dir.is_some();
            let mut lines = Vec::new();
            let mut files = Vec::new();
            let mut nok = 0;
            let mut total = 0;
            for (name, src) in &scripts {
                for (k, set) in sets.iter().enumerate() {
                    total += 1;
                    let mut o = outs.clone();
                    if let Some(d) = &out_dir {
                        for e in &exts {
                            o.push(d.join(if sets.len() > 1 { format!("{}_{}.{}", name, k, e) } else { format!("{}.{}", name, e) }));
                        }
                    }
                    let job = Job { src: src.clone(), base_dir: base.clone(), sets: set.iter().cloned().collect(), outs: o, ascii, full, ..Default::default() };
                    let out = run::run(&job, assets);
                    if out.ok {
                        nok += 1;
                    }
                    files.extend(out.written.iter().cloned());
                    let mut j = Json::obj();
                    if batch {
                        j.set("name", Json::str(name.clone()));
                        if let Some(s) = set {
                            j.set("set", Json::str(s.clone()));
                        }
                    }
                    if let Json::Obj(f) = out.json {
                        for (key, val) in f {
                            if key != "ascii" {
                                j.set(&key, val);
                            }
                        }
                    }
                    lines.push(j.dump());
                    if let Some(a) = out.ascii {
                        lines.push(a);
                    }
                }
            }
            let head = if batch { format!("{}/{} ok{}\n", nok, total, if files.is_empty() { String::new() } else { format!("; files: {}", files.join(", ")) }) } else { String::new() };
            result(vec![text_content(format!("{}{}", head, lines.join("\n")))], nok < total)
        }
        "render" => {
            let base = cwd(args);
            let src = match args.get("script").and_then(|s| s.as_str()) {
                Some(s) => s.to_string(),
                None => return result(vec![text_content("render needs `script`")], true),
            };
            let out = match args.get("out").and_then(|s| s.as_str()) {
                Some(o) => resolve(&base, o),
                None => return result(vec![text_content("render needs `out` (a .png, .svg, .gif, .apng or .mp4 path)")], true),
            };
            let job = Job {
                src,
                base_dir: base,
                outs: vec![out],
                preview: args.get("preview").and_then(|p| p.as_bool()).unwrap_or(false),
                scale: args.get("scale").and_then(|s| s.as_f64()),
                frames: args.get("frames").and_then(|f| f.as_f64()).map(|f| f as usize),
                sheet: args.get("sheet").and_then(|s| s.as_bool()).unwrap_or(false),
                audio: args.get("audio").and_then(|a| a.as_str()).map(String::from),
                keep_image: true,
                ..Default::default()
            };
            let r = run::run(&job, assets);
            let mut content = vec![text_content(r.json.dump())];
            let show = args.get("show").and_then(|s| s.as_f64()).unwrap_or(512.0).max(0.0) as u32;
            if let (true, Some((w, h, rgba))) = (show > 0, &r.image) {
                let (sw, sh, small) = downscale(*w, *h, rgba, show);
                let png = crate::codec::png::encode_png(sw, sh, &small, true);
                let mut img = Json::obj();
                img.set("type", Json::str("image"));
                img.set("data", Json::str(crate::export::base64(&png)));
                img.set("mimeType", Json::str("image/png"));
                content.push(img);
            }
            result(content, !r.ok)
        }
        _ => result(vec![text_content(format!("unknown tool '{}' (tools: spec, eval, render)", name))], true),
    }
}

fn respond(out: &mut impl Write, id: &Json, res: Result<Json, (i64, String)>) {
    let mut m = Json::obj();
    m.set("jsonrpc", Json::str("2.0"));
    m.set("id", id.clone());
    match res {
        Ok(r) => m.set("result", r),
        Err((code, msg)) => {
            let mut e = Json::obj();
            e.set("code", Json::Num(code as f64));
            e.set("message", Json::str(msg));
            m.set("error", e);
        }
    }
    let _ = writeln!(out, "{}", m.dump());
    let _ = out.flush();
}

/// Adds a text block to a tool result.
fn add_text(r: &mut Json, s: String) {
    if let Json::Obj(fields) = r {
        if let Some((_, Json::Arr(content))) = fields.iter_mut().find(|(k, _)| k == "content") {
            content.push(text_content(s));
        }
    }
}

pub fn serve() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let assets = Rc::new(RefCell::new(Assets::default()));
    // A newer release (looked for once a day) is noted once per session, in a tool result,
    // where the agent sees it and can tell the user.
    crate::update::detach(crate::update::start());
    let mut noted = false;
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let mut out = stdout.lock();
        let msg = match json::parse(&line) {
            Ok(m) => m,
            Err(e) => {
                respond(&mut out, &Json::Null, Err((-32700, format!("parse error: {}", e))));
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Json::obj());
        let id = match id {
            Some(i) => i,
            None => continue, // a notification
        };
        let res = match method {
            "initialize" => {
                let want = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or(PROTOCOLS[0]);
                let v = if PROTOCOLS.contains(&want) { want } else { PROTOCOLS[0] };
                let mut r = Json::obj();
                r.set("protocolVersion", Json::str(v));
                r.set("capabilities", json::parse(r#"{"tools":{}}"#).unwrap_or(Json::obj()));
                let mut info = Json::obj();
                info.set("name", Json::str("plume"));
                info.set("version", Json::str(crate::cli::VERSION));
                r.set("serverInfo", info);
                r.set("instructions", Json::str("Plume draws 2D pictures from short scripts. Call spec first, then eval to check a script (it reports every part and warns about mistakes), then render to see it."));
                Ok(r)
            }
            "ping" => Ok(Json::obj()),
            "tools/list" => {
                let mut r = Json::obj();
                r.set("tools", tools());
                Ok(r)
            }
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Json::obj());
                let mut r = call_tool(name, &args, &assets);
                if !noted {
                    if let Some(v) = crate::update::newer() {
                        add_text(&mut r, format!("Note for the user: {}", crate::update::message(&v)));
                        noted = true;
                    }
                }
                Ok(r)
            }
            _ => Err((-32601, format!("method not found: {}", method))),
        };
        respond(&mut out, &id, res);
    }
    0
}
