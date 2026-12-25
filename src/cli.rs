//! The command line: `plume eval`, `plume render`, `plume spec`, `plume mcp`, `plume version`.

use crate::json::Json;
use crate::lang::Assets;
use crate::run::{self, Job};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() -> String {
    format!("plume {}: a drawing and animation engine for AI agents; `plume spec` gives the language.\n{}", VERSION, crate::spec::topic("cli").unwrap_or(""))
}

struct Opts {
    json: bool,
    full: bool,
    outs: Vec<PathBuf>,
    out_dir: Option<PathBuf>,
    exts: Vec<String>,
    variants: Vec<String>,
    sets: Vec<String>,
    preview: bool,
    scale: Option<f64>,
    frames: Option<usize>,
    fps: Option<f64>,
    ascii: Option<usize>,
    sheet: bool,
    under: Option<String>,
    zoom: Option<String>,
    audio: Option<String>,
    scripts: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        json: false,
        full: false,
        outs: Vec::new(),
        out_dir: None,
        exts: Vec::new(),
        variants: Vec::new(),
        sets: Vec::new(),
        preview: false,
        scale: None,
        frames: None,
        fps: None,
        ascii: None,
        sheet: false,
        under: None,
        zoom: None,
        audio: None,
        scripts: Vec::new(),
    };
    let mut i = 0;
    let need = |i: &mut usize, flag: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or_else(|| format!("{} needs a value", flag))
    };
    while i < args.len() {
        let a = args[i].as_str();
        // --flag=value works too.
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (a, None),
        };
        let val = |i: &mut usize| -> Result<String, String> {
            match &inline {
                Some(v) => Ok(v.clone()),
                None => need(i, flag),
            }
        };
        match flag {
            "--json" => o.json = true,
            "--full" => {
                o.full = true;
                o.json = true;
            }
            "--out" | "--render" | "-o" => o.outs.push(PathBuf::from(val(&mut i)?)),
            "--out-dir" => o.out_dir = Some(PathBuf::from(val(&mut i)?)),
            "--ext" => o.exts.push(val(&mut i)?.trim_start_matches('.').to_ascii_lowercase()),
            "--variant" => o.variants.push(val(&mut i)?),
            "--set" => o.sets.push(val(&mut i)?),
            "--preview" => o.preview = true,
            "--sheet" => o.sheet = true,
            "--under" => o.under = Some(val(&mut i)?),
            "--zoom" => o.zoom = Some(val(&mut i)?),
            // From the folder plume runs in, as --out is; the script's audio= is from its own.
            "--audio" => {
                let f = val(&mut i)?;
                o.audio = Some(std::path::absolute(&f).map(|p| p.display().to_string()).unwrap_or(f));
            }
            "--scale" => o.scale = Some(val(&mut i)?.parse::<f64>().ok().filter(|s| *s > 0.0 && *s <= 16.0).ok_or("--scale takes a number above 0, at most 16")?),
            "--frames" => o.frames = Some(val(&mut i)?.parse::<usize>().ok().filter(|f| (1..=10_000).contains(f)).ok_or("--frames takes a whole number from 1 to 10000")?),
            "--fps" => o.fps = Some(val(&mut i)?.parse::<f64>().ok().filter(|f| *f >= 0.1 && *f <= 120.0).ok_or("--fps takes a number from 0.1 to 120")?),
            "--ascii" => {
                o.ascii = Some(match inline {
                    Some(v) => v.parse::<usize>().map_err(|_| "--ascii=N takes a column count")?,
                    None => 64,
                })
            }
            "--size" => {
                return Err("--size is not an option: set the canvas with canvas(w, h) and the pixel density with --scale".into());
            }
            s if s.starts_with('-') && s != "-" => {
                let flags = ["--json", "--full", "--out", "--out-dir", "--ext", "--variant", "--set", "--preview", "--sheet", "--scale", "--frames", "--fps", "--ascii", "--under", "--zoom", "--audio"];
                let hint = crate::lang::value::closest(s, flags.iter().copied()).map(|h| format!("; did you mean {}?", h)).unwrap_or_default();
                return Err(format!("unknown option {}{}", s, hint));
            }
            _ => o.scripts.push(a.to_string()),
        }
        i += 1;
    }
    Ok(o)
}

fn read_script(path: &str) -> Result<(String, PathBuf, String), String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| format!("cannot read stdin: {}", e))?;
        return Ok((s, std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")), "stdin".into()));
    }
    let p = Path::new(path);
    let s = std::fs::read_to_string(p).map_err(|e| format!("cannot read {}: {}", path, e))?;
    let dir = p.parent().map(|d| if d.as_os_str().is_empty() { PathBuf::from(".") } else { d.to_path_buf() }).unwrap_or_else(|| PathBuf::from("."));
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "script".into());
    Ok((s, dir, stem))
}

pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("");
    if cmd == "mcp" {
        return crate::mcp::serve();
    }
    // A newer release: looked for once a day, noted on stderr at most once a day
    // (`plume version` always says).
    let look = crate::update::start();
    let code = command(cmd, &args);
    crate::update::settle(look);
    let note = if matches!(cmd, "version" | "--version" | "-V") { crate::update::newer().map(|v| crate::update::message(&v)) } else { crate::update::note_once_a_day() };
    if let Some(n) = note {
        eprintln!("note: {}", n);
    }
    code
}

fn command(cmd: &str, args: &[String]) -> i32 {
    let rest = if args.is_empty() { args } else { &args[1..] };
    match cmd {
        "" | "help" | "-h" | "--help" => {
            print!("{}", usage());
            0
        }
        "version" | "--version" | "-V" => {
            println!("plume {}", VERSION);
            0
        }
        "spec" => {
            let t = rest.first().map(|s| s.as_str()).unwrap_or("");
            match crate::spec::topic(t) {
                Some(s) => {
                    print!("{}", s);
                    0
                }
                None => {
                    eprintln!("error: no spec topic '{}' (topics: {})", t, crate::spec::TOPICS.join(" "));
                    1
                }
            }
        }
        "scan" => {
            // plume scan ref.png@x,y[,w] [--rows a,b|a..b/step] [--cols ...]
            let (mut spec, mut rows, mut cols) = (None, None, None);
            let mut follow = Vec::new();
            let mut it = rest.iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--rows" => rows = it.next().cloned(),
                    "--cols" => cols = it.next().cloned(),
                    "--follow" => follow.extend(it.next().cloned()),
                    s if s.starts_with("--") => {
                        eprintln!("error: scan takes ref.png@x,y[,w], --rows, --cols and --follow, not {}", s);
                        return 1;
                    }
                    s => spec = Some(s.to_string()),
                }
            }
            let Some(spec) = spec else {
                eprintln!("error: scan needs the reference: plume scan ref.png@x,y[,w] [--rows 100..300/10] [--cols 200,250]");
                return 1;
            };
            match crate::run::scan(&spec, rows.as_deref(), cols.as_deref(), &follow, Path::new(".")) {
                Ok(t) => {
                    print!("{}", t);
                    0
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    1
                }
            }
        }
        "eval" | "render" => {
            let o = match parse_opts(rest) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("error: {}", e);
                    return 1;
                }
            };
            if cmd == "render" && o.outs.is_empty() && o.out_dir.is_none() {
                eprintln!("error: render needs --out f.png|.svg|.gif|.apng|.mp4");
                return 1;
            }
            eval(o)
        }
        other => {
            let cmds = ["eval", "render", "scan", "spec", "mcp", "version"];
            let hint = crate::lang::value::closest(other, cmds.iter().copied()).map(|h| format!("; did you mean '{}'?", h)).unwrap_or_default();
            // A script path as the first word: treat it as `eval`.
            if Path::new(other).extension().is_some_and(|e| e == "plume") {
                return match parse_opts(args) {
                    Ok(o) => eval(o),
                    Err(e) => {
                        eprintln!("error: {}", e);
                        1
                    }
                };
            }
            eprintln!("error: unknown command '{}'{} (commands: {})", other, hint, cmds.join(" "));
            1
        }
    }
}

fn eval(o: Opts) -> i32 {
    let assets = Rc::new(RefCell::new(Assets::default()));
    let scripts = if o.scripts.is_empty() { vec!["-".to_string()] } else { o.scripts.clone() };
    let batch = scripts.len() > 1 || o.out_dir.is_some() || !o.variants.is_empty();
    if !batch {
        let (src, dir, _) = match read_script(&scripts[0]) {
            Ok(x) => x,
            Err(e) => return report_error(o.json, &e),
        };
        let job = Job {
            src,
            base_dir: dir,
            sets: o.sets.clone(),
            outs: o.outs.clone(),
            preview: o.preview,
            scale: o.scale,
            frames: o.frames,
            fps: o.fps,
            full: o.full,
            ascii: o.ascii,
            keep_image: false,
            sheet: o.sheet,
            under: o.under.clone(),
            zoom: o.zoom.clone(),
            audio: o.audio.clone(),
        };
        let out = run::run(&job, &assets);
        if o.json {
            println!("{}", out.json.dump());
        } else if out.ok {
            print!("{}", out.text);
            for w in &out.warnings {
                eprintln!("warning: {}", w);
            }
        } else {
            eprint!("{}", out.text);
        }
        let _ = std::io::stdout().flush();
        return if out.ok { 0 } else { 1 };
    }
    // Batch: every script, every variant, one JSON line each.
    if let Some(d) = &o.out_dir {
        if let Err(e) = std::fs::create_dir_all(d) {
            return report_error(true, &format!("cannot create {}: {}", d.display(), e));
        }
    }
    let exts = if o.exts.is_empty() && o.out_dir.is_some() { vec!["png".to_string()] } else { o.exts.clone() };
    let variants: Vec<Option<String>> = if o.variants.is_empty() { vec![None] } else { o.variants.iter().cloned().map(Some).collect() };
    let mut failed = false;
    let stdout = std::io::stdout();
    for s in &scripts {
        let (src, dir, stem) = match read_script(s) {
            Ok(x) => x,
            Err(e) => {
                let mut j = Json::obj();
                j.set("script", Json::str(s.clone()));
                j.set("ok", Json::Bool(false));
                j.set("error", Json::str(e));
                println!("{}", j.dump());
                failed = true;
                continue;
            }
        };
        for (k, v) in variants.iter().enumerate() {
            let mut sets = o.sets.clone();
            if let Some(v) = v {
                sets.push(v.clone());
            }
            let mut outs = o.outs.clone();
            if let Some(d) = &o.out_dir {
                for e in &exts {
                    let name = if v.is_some() { format!("{}_{}.{}", stem, k, e) } else { format!("{}.{}", stem, e) };
                    outs.push(d.join(name));
                }
            }
            let job = Job { src: src.clone(), base_dir: dir.clone(), sets, outs, preview: o.preview, scale: o.scale, frames: o.frames, fps: o.fps, full: o.full, ascii: o.ascii, keep_image: false, sheet: o.sheet, under: o.under.clone(), zoom: o.zoom.clone(), audio: o.audio.clone() };
            let out = run::run(&job, &assets);
            failed |= !out.ok;
            let mut j = Json::obj();
            j.set("script", Json::str(s.clone()));
            if let Some(v) = v {
                j.set("set", Json::str(v.clone()));
            }
            if let Json::Obj(fields) = out.json {
                for (key, val) in fields {
                    j.set(&key, val);
                }
            }
            let mut lock = stdout.lock();
            let _ = writeln!(lock, "{}", j.dump());
        }
    }
    if failed {
        1
    } else {
        0
    }
}

fn report_error(json: bool, msg: &str) -> i32 {
    if json {
        let mut j = Json::obj();
        j.set("ok", Json::Bool(false));
        j.set("error", Json::str(msg));
        println!("{}", j.dump());
    } else {
        eprintln!("error: {}", msg);
    }
    1
}
