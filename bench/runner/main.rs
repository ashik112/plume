//! The benchmark: every picture in bench/tasks drawn by Plume and by the tools an agent would
//! otherwise use (hand-written SVG in Chrome and in Inkscape, a p5.js sketch in Chrome, a Manim
//! scene), timed, measured, compared with Plume's picture, and the planted mistakes in
//! bench/mistakes run through each to see which tools say something is wrong.
//!
//!   bench-runner render <tool> <name>      one picture, compared with Plume's (for writing tasks)
//!   bench-runner compare a.png b.png       how much two pictures match
//!   bench-runner run [--runs N] [--tools a,b] [--only name]   the whole benchmark
//!
//! Tool paths come from PLUME, CHROME, INKSCAPE, P5 and MANIM_PY (see bench/README.md).

use plume::codec::png::decode_png;
use plume::json::Json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const TOOLS: [&str; 5] = ["plume", "chrome", "inkscape", "p5", "manim"];
const SIZE: u32 = 400;

fn root() -> PathBuf {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").canonicalize().unwrap();
    PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string())
}

fn env_or(k: &str, d: &str) -> PathBuf {
    std::env::var(k).map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(d))
}

struct Paths {
    plume: PathBuf,
    chrome: PathBuf,
    inkscape: PathBuf,
    p5: PathBuf,
    manim_py: PathBuf,
}

fn paths() -> Paths {
    let r = root();
    Paths {
        plume: env_or("PLUME", &r.join("target/release/plume.exe").to_string_lossy()),
        chrome: env_or("CHROME", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        inkscape: env_or("INKSCAPE", r"D:\Work\personal\_ref\inkscape\PFiles64\Inkscape\bin\inkscape.com"),
        p5: env_or("P5", r"D:\Work\personal\_ref\p5-pkg\node_modules\p5\lib\p5.min.js"),
        manim_py: env_or("MANIM_PY", r"D:\Work\personal\_ref\manim-venv\Scripts\python.exe"),
    }
}

/// The source file a tool reads for a task, and the tokens counted for its script size.
fn source(tool: &str, dir: &Path, name: &str) -> PathBuf {
    let ext = match tool {
        "plume" => "plume",
        "chrome" | "inkscape" => "svg",
        "p5" => "p5.js",
        _ => "manim.py",
    };
    dir.join(format!("{}.{}", name, ext))
}

fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_start_matches("//?/");
    format!("file:///{}", s.replace(' ', "%20"))
}

// ---------------------------------------------------------------------------------------------
// Running a program: wall time and the peak memory of its whole process tree.

struct Ran {
    ms: f64,
    peak_mb: Option<f64>,
    code: Option<i32>,
    out: String,
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    pub type Handle = *mut c_void;
    #[repr(C)]
    #[derive(Default)]
    pub struct BasicLimit {
        pub per_process_user_time: i64,
        pub per_job_user_time: i64,
        pub limit_flags: u32,
        pub min_ws: usize,
        pub max_ws: usize,
        pub active_process_limit: u32,
        pub affinity: usize,
        pub priority_class: u32,
        pub scheduling_class: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct ExtendedLimit {
        pub basic: BasicLimit,
        pub io: [u64; 6],
        pub process_memory_limit: usize,
        pub job_memory_limit: usize,
        pub peak_process_memory: usize,
        pub peak_job_memory: usize,
    }
    pub const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    pub const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    extern "system" {
        pub fn CreateJobObjectW(attr: *mut c_void, name: *const u16) -> Handle;
        pub fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        pub fn QueryInformationJobObject(job: Handle, class: i32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
        pub fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        pub fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        pub fn CloseHandle(h: Handle) -> i32;
    }
    #[link(name = "ntdll")]
    extern "system" {
        pub fn NtResumeProcess(h: Handle) -> i32;
    }
}

/// Runs `cmd` to the end (or `timeout`), timing it from spawn to exit. On Windows the program
/// starts suspended inside a job object, so every process it starts is measured too.
fn run_cmd(mut cmd: Command, timeout: Duration) -> Ran {
    use std::io::Read;
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x4); // CREATE_SUSPENDED
        unsafe {
            let job = win::CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            let mut lim = win::ExtendedLimit::default();
            lim.basic.limit_flags = win::KILL_ON_JOB_CLOSE;
            win::SetInformationJobObject(job, win::EXTENDED_LIMIT_INFORMATION, &lim as *const _ as *const _, std::mem::size_of::<win::ExtendedLimit>() as u32);
            let t0 = Instant::now();
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    win::CloseHandle(job);
                    return Ran { ms: 0.0, peak_mb: None, code: None, out: format!("cannot start: {}", e) };
                }
            };
            let h = child.as_raw_handle() as win::Handle;
            win::AssignProcessToJobObject(job, h);
            win::NtResumeProcess(h);
            // Read the pipes on threads so a chatty program cannot block on a full pipe.
            let mut so = child.stdout.take().unwrap();
            let mut se = child.stderr.take().unwrap();
            let ta = std::thread::spawn(move || {
                let mut s = String::new();
                let _ = so.read_to_string(&mut s);
                s
            });
            let tb = std::thread::spawn(move || {
                let mut s = String::new();
                let _ = se.read_to_string(&mut s);
                s
            });
            let w = win::WaitForSingleObject(h, timeout.as_millis() as u32);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let timed_out = w != 0;
            if timed_out {
                let _ = child.kill();
            }
            let code = child.wait().ok().and_then(|s| s.code());
            let mut info = win::ExtendedLimit::default();
            win::QueryInformationJobObject(job, win::EXTENDED_LIMIT_INFORMATION, &mut info as *mut _ as *mut _, std::mem::size_of::<win::ExtendedLimit>() as u32, std::ptr::null_mut());
            win::CloseHandle(job);
            let out = format!("{}{}", ta.join().unwrap_or_default(), tb.join().unwrap_or_default());
            let out = if timed_out { format!("timed out after {} s\n{}", timeout.as_secs(), out) } else { out };
            Ran { ms, peak_mb: Some(info.peak_job_memory as f64 / 1048576.0), code: if timed_out { None } else { code }, out }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = timeout;
        let t0 = Instant::now();
        match cmd.output() {
            Ok(o) => Ran {
                ms: t0.elapsed().as_secs_f64() * 1000.0,
                peak_mb: None,
                code: o.status.code(),
                out: format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
            },
            Err(e) => Ran { ms: 0.0, peak_mb: None, code: None, out: format!("cannot start: {}", e) },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The tools.

fn chrome_cmd(p: &Paths, url: &str, out: &Path, log: bool, extra: &[&str]) -> Command {
    let profile = profile_dir();
    let mut c = Command::new(&p.chrome);
    c.args(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--force-device-scale-factor=1"]);
    c.arg(format!("--window-size={},{}", SIZE, SIZE));
    c.arg(format!("--user-data-dir={}", profile.display()));
    if log {
        c.args(["--enable-logging=stderr", "--v=0"]);
    }
    c.args(extra);
    c.arg(format!("--screenshot={}", out.display()));
    c.arg(url);
    c
}

/// The command that makes `out` (a PNG) from `src` with `tool`, plus a file to copy from when
/// the tool picks its own output path.
fn command(p: &Paths, tool: &str, src: &Path, out: &Path, log: bool) -> (Command, Option<PathBuf>) {
    match tool {
        "plume" => {
            let mut c = Command::new(&p.plume);
            c.args(["eval", "--out"]).arg(out).arg(src);
            (c, None)
        }
        "chrome" => (chrome_cmd(p, &file_url(src), out, log, &[]), None),
        "inkscape" => {
            let mut c = Command::new(&p.inkscape);
            c.arg(src).arg("--export-type=png").arg(format!("--export-filename={}", out.display()));
            (c, None)
        }
        "p5" => {
            // A page holding p5 and the sketch; the screenshot waits for the sketch to draw.
            let html = out.with_extension("html");
            let page = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><style>html,body{{margin:0;padding:0;overflow:hidden;background:#fff}}</style><script src=\"{}\"></script></head><body><script src=\"{}\"></script></body></html>\n",
                file_url(&p.p5),
                file_url(src)
            );
            std::fs::write(&html, page).unwrap();
            (chrome_cmd(p, &file_url(&html), out, log, &["--virtual-time-budget=3000"]), None)
        }
        _ => {
            let media = out.parent().unwrap().join("manim-media");
            let stem = out.file_stem().unwrap().to_string_lossy().to_string();
            let mut c = Command::new(&p.manim_py);
            c.args(["-m", "manim", "render", "-s", "-r", &format!("{},{}", SIZE, SIZE), "--format", "png", "--disable_caching", "-v", "WARNING"]);
            c.arg("--media_dir").arg(&media).arg("-o").arg(&stem).arg(src).arg("Task");
            // Manim writes media/images/<module>/<stem>.png.
            let module = src.file_name().unwrap().to_string_lossy().trim_end_matches(".py").to_string();
            (c, Some(media.join("images").join(module).join(format!("{}.png", stem))))
        }
    }
}

fn render_once(p: &Paths, tool: &str, src: &Path, out: &Path, log: bool) -> Ran {
    let _ = std::fs::remove_file(out);
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let (cmd, copy_from) = command(p, tool, src, out, log);
    let r = run_cmd(cmd, Duration::from_secs(120));
    if let Some(f) = copy_from {
        let _ = std::fs::copy(&f, out);
        let _ = std::fs::remove_file(&f);
    }
    r
}

// ---------------------------------------------------------------------------------------------
// Measures.

/// Words, numbers and symbols, the way Bob counts script size.
fn tokens(s: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        if c.is_alphanumeric() || c == '_' || c == '.' {
            if !in_word {
                n += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if !c.is_whitespace() {
                n += 1;
            }
        }
    }
    n
}

fn load_rgb(p: &Path) -> Option<(u32, u32, Vec<[f64; 3]>)> {
    let (w, h, px) = decode_png(&std::fs::read(p).ok()?).ok()?;
    let rgb = px
        .chunks(4)
        .map(|c| {
            let a = c[3] as f64 / 255.0;
            [0, 1, 2].map(|k| c[k] as f64 * a + 255.0 * (1.0 - a))
        })
        .collect();
    Some((w, h, rgb))
}

/// The share of pixels whose colour is within 40 of 255 in every channel of the other picture's
/// (both composited over white), or None if a picture is missing or the sizes differ.
fn compare(a: &Path, b: &Path) -> Option<f64> {
    let (wa, ha, pa) = load_rgb(a)?;
    let (wb, hb, pb) = load_rgb(b)?;
    if (wa, ha) != (wb, hb) {
        return None;
    }
    let same = pa.iter().zip(&pb).filter(|(x, y)| (0..3).all(|k| (x[k] - y[k]).abs() <= 40.0)).count();
    Some(same as f64 / pa.len() as f64)
}

fn dir_size(p: &Path) -> u64 {
    let Ok(m) = std::fs::metadata(p) else { return 0 };
    if m.is_file() {
        return m.len();
    }
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            n += dir_size(&e.path());
        }
    }
    n
}

/// What each tool needs on disk to make a picture.
fn program_mb(p: &Paths, tool: &str) -> f64 {
    let up = |q: &Path, n: usize| {
        let mut d = q.to_path_buf();
        for _ in 0..n {
            d = d.parent().map(|x| x.to_path_buf()).unwrap_or(d);
        }
        d
    };
    let bytes = match tool {
        "plume" => dir_size(&p.plume),
        "chrome" => dir_size(p.chrome.parent().unwrap()),
        "inkscape" => dir_size(&up(&p.inkscape, 2)),
        "p5" => dir_size(p.chrome.parent().unwrap()) + dir_size(&p.p5),
        _ => {
            // The venv's packages plus the Python it runs on.
            let venv = up(&p.manim_py, 2);
            let base = std::fs::read_to_string(venv.join("pyvenv.cfg"))
                .ok()
                .and_then(|s| s.lines().find(|l| l.starts_with("home")).map(|l| PathBuf::from(l.split('=').nth(1).unwrap_or("").trim())));
            dir_size(&venv) + base.map(|b| dir_size(&b)).unwrap_or(0)
        }
    };
    bytes as f64 / 1048576.0
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".plume")).map(String::from))
        .collect();
    v.sort();
    v
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if v.is_empty() {
        return f64::NAN;
    }
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

fn geomean(v: &[f64]) -> f64 {
    let ok: Vec<f64> = v.iter().copied().filter(|x| *x > 0.0 && x.is_finite()).collect();
    if ok.is_empty() {
        return f64::NAN;
    }
    (ok.iter().map(|x| x.ln()).sum::<f64>() / ok.len() as f64).exp()
}

fn find_task(name: &str) -> (PathBuf, String) {
    let r = root();
    for d in ["bench/tasks", "bench/mistakes", "bench/empty"] {
        if r.join(d).join(format!("{}.plume", name)).exists() {
            return (r.join(d), name.to_string());
        }
    }
    eprintln!("no task '{}' in bench/tasks, bench/mistakes or bench/empty", name);
    std::process::exit(2);
}

// ---------------------------------------------------------------------------------------------

/// Chrome's profile for this run of the runner: its own, so runners side by side do not share
/// one (Chrome hands a second launch on a busy profile to the first).
fn profile_dir() -> PathBuf {
    root().join("bench/out").join(format!("chrome-profile-{}", std::process::id()))
}

fn main() {
    main_inner();
    let _ = std::fs::remove_dir_all(profile_dir());
}

fn main_inner() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let p = paths();
    match args.first().map(|s| s.as_str()) {
        Some("compare") if args.len() == 3 => match compare(Path::new(&args[1]), Path::new(&args[2])) {
            Some(m) => println!("match {:.1}%", m * 100.0),
            None => println!("cannot compare (a picture is missing or the sizes differ)"),
        },
        Some("render") if args.len() == 3 => {
            let tool = args[1].as_str();
            if !TOOLS.contains(&tool) {
                eprintln!("tools: {}", TOOLS.join(" "));
                std::process::exit(2);
            }
            let (dir, name) = find_task(&args[2]);
            let src = source(tool, &dir, &name);
            let out = root().join("bench/out").join(tool).join(format!("{}.png", name));
            let r = render_once(&p, tool, &src, &out, true);
            let msgs = relevant(tool, &r.out);
            println!("{} {} in {:.0} ms, exit {:?}, peak {:.1} MB -> {}", tool, name, r.ms, r.code, r.peak_mb.unwrap_or(f64::NAN), out.display());
            for m in &msgs {
                println!("  says: {}", m);
            }
            let reference = root().join("bench/out/plume").join(format!("{}.png", name));
            if tool != "plume" {
                match compare(&out, &reference) {
                    Some(m) => println!("match with Plume's picture: {:.1}%", m * 100.0),
                    None => println!("no comparison (missing picture, or render the plume version first)"),
                }
            }
        }
        Some("run") => {
            run_all(&p, &args[1..]);
            report(&p);
        }
        Some("report") => report(&p),
        _ => {
            eprintln!("usage: bench-runner render <tool> <name> | compare a.png b.png | run [--runs N] [--tools a,b] [--only name] | report");
            std::process::exit(2);
        }
    }
}

/// The lines of a tool's output an agent would read as a complaint about its script. Chrome's
/// own start-up chatter is left out; its CONSOLE lines carry what the page reported.
fn relevant(tool: &str, out: &str) -> Vec<String> {
    out.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter(|l| match tool {
            // p5 asks for its translation file, which a file:// page may not fetch: not about the sketch.
            "chrome" | "p5" => (l.contains("CONSOLE") || l.contains("Uncaught")) && !l.contains(".json' from origin") && !l.contains("translation"),
            "inkscape" => {
                let low = l.to_ascii_lowercase();
                (low.contains("error") || low.contains("warning") || low.contains("critical")) && !low.contains("gtk") && !low.contains("dbus") && !low.contains("fontconfig")
            }
            "manim" => !l.starts_with("Manim Community") && !l.contains("File ready at") && !l.contains("Rendered "),
            _ => l.starts_with("warning:") || l.starts_with("error:"),
        })
        .map(|l| l.chars().take(240).collect())
        .collect()
}

fn run_all(p: &Paths, args: &[String]) {
    let mut runs = 5usize;
    let mut tools: Vec<String> = TOOLS.iter().map(|s| s.to_string()).collect();
    let mut only: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" => {
                runs = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--tools" => {
                tools = args[i + 1].split(',').map(String::from).collect();
                i += 1;
            }
            "--only" => {
                only = Some(args[i + 1].clone());
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let r = root();
    let tasks: Vec<String> = names(&r.join("bench/tasks")).into_iter().filter(|n| only.as_ref().is_none_or(|o| n.contains(o.as_str()))).collect();
    let mistakes = names(&r.join("bench/mistakes"));
    let mut results = Json::obj();
    let mut per_tool = Json::obj();
    for tool in &tools {
        let tool = tool.as_str();
        eprintln!("== {}", tool);
        let mut t_json = Json::obj();
        let mut times = Vec::new();
        let mut peaks = Vec::new();
        let mut toks = Vec::new();
        let mut matches = Vec::new();
        let mut task_rows = Json::obj();
        for name in &tasks {
            let src = source(tool, &r.join("bench/tasks"), name);
            if !src.exists() {
                eprintln!("  {}: no {}", name, src.display());
                continue;
            }
            let out = r.join("bench/out").join(tool).join(format!("{}.png", name));
            // One warm-up run, then the measured runs.
            let first = render_once(p, tool, &src, &out, false);
            let mut ms = Vec::new();
            let mut mb = Vec::new();
            for _ in 0..runs {
                let x = render_once(p, tool, &src, &out, false);
                ms.push(x.ms);
                if let Some(m) = x.peak_mb {
                    mb.push(m);
                }
            }
            let m = median(ms);
            let pk = median(mb);
            let tk = tokens(&std::fs::read_to_string(&src).unwrap_or_default()) as f64;
            let reference = r.join("bench/out/plume").join(format!("{}.png", name));
            let same = if tool == "plume" { Some(1.0) } else { compare(&out, &reference) };
            eprintln!("  {}: {:.1} ms, {:.1} MB, {} tokens, match {}{}", name, m, pk, tk, same.map(|s| format!("{:.1}%", s * 100.0)).unwrap_or("-".into()), if first.code == Some(0) { "" } else { "  (exit != 0)" });
            times.push(m);
            peaks.push(pk);
            toks.push(tk);
            matches.push(same.unwrap_or(0.0));
            let mut row = Json::obj();
            row.set("ms", Json::Num((m * 100.0).round() / 100.0));
            row.set("peak_mb", Json::Num((pk * 100.0).round() / 100.0));
            row.set("tokens", Json::Num(tk));
            row.set("match", Json::Num((same.unwrap_or(0.0) * 1000.0).round() / 1000.0));
            task_rows.set(name, row);
        }
        // Start-up: the same empty 400 x 400 picture in each tool.
        let empty = r.join("bench/empty");
        let mut cold = Vec::new();
        if source(tool, &empty, "empty").exists() {
            let out = r.join("bench/out").join(tool).join("empty.png");
            render_once(p, tool, &source(tool, &empty, "empty"), &out, false);
            for _ in 0..runs {
                cold.push(render_once(p, tool, &source(tool, &empty, "empty"), &out, false).ms);
            }
        }
        // The planted mistakes: what the tool says about each.
        let mut said = Json::obj();
        for name in &mistakes {
            let src = source(tool, &r.join("bench/mistakes"), name);
            if !src.exists() {
                continue;
            }
            let out = r.join("bench/out").join(tool).join(format!("{}.png", name));
            let x = render_once(p, tool, &src, &out, true);
            let msgs = relevant(tool, &x.out);
            let mut m = Json::obj();
            m.set("exit", x.code.map(|c| Json::Num(c as f64)).unwrap_or(Json::Null));
            m.set("messages", Json::Arr(msgs.into_iter().map(Json::str).collect()));
            said.set(name, m);
        }
        t_json.set("tasks", task_rows);
        t_json.set("whole_run_ms", Json::Num((geomean(&times) * 100.0).round() / 100.0));
        t_json.set("peak_mb", Json::Num((geomean(&peaks) * 100.0).round() / 100.0));
        t_json.set("tokens", Json::Num((geomean(&toks) * 10.0).round() / 10.0));
        t_json.set("cold_start_ms", Json::Num((median(cold) * 100.0).round() / 100.0));
        t_json.set("program_mb", Json::Num((program_mb(p, tool) * 100.0).round() / 100.0));
        t_json.set("same_picture", Json::Num(matches.iter().filter(|m| **m >= 0.95).count() as f64));
        t_json.set("mean_match", Json::Num((matches.iter().sum::<f64>() / matches.len().max(1) as f64 * 1000.0).round() / 1000.0));
        t_json.set("mistakes", said);
        per_tool.set(tool, t_json);
    }
    results.set("runs", Json::Num(runs as f64));
    results.set("tasks", Json::Num(tasks.len() as f64));
    results.set("tools", per_tool);
    let out = r.join("bench/results");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("results.json"), results.dump()).unwrap();
    eprintln!("wrote {}", out.join("results.json").display());
}

// ---------------------------------------------------------------------------------------------
// The report: bench/results/BENCH.md and a summary card drawn by Plume itself.

const LABELS: [(&str, &str); 5] = [("plume", "Plume"), ("chrome", "Chrome + SVG"), ("inkscape", "Inkscape"), ("p5", "p5.js"), ("manim", "Manim")];

fn label(tool: &str) -> &'static str {
    LABELS.iter().find(|(t, _)| *t == tool).map(|(_, l)| *l).unwrap_or("?")
}

/// Three significant digits, as in the charts.
fn sig3(x: f64) -> String {
    if !x.is_finite() {
        return "-".into();
    }
    let a = x.abs();
    if a >= 100.0 {
        format!("{:.0}", x)
    } else if a >= 10.0 {
        format!("{:.1}", x)
    } else if a >= 1.0 {
        format!("{:.2}", x)
    } else {
        format!("{:.3}", x)
    }
}

fn num_at(j: &Json, path: &[&str]) -> f64 {
    let mut v = j;
    for k in path {
        match v.get(k) {
            Some(x) => v = x,
            None => return f64::NAN,
        }
    }
    v.as_f64().unwrap_or(f64::NAN)
}

/// Mistakes a tool told the agent about: an error exit or any message about the script.
fn caught(t: &Json) -> (usize, usize) {
    let Some(Json::Obj(ms)) = t.get("mistakes") else { return (0, 0) };
    let hit = ms
        .iter()
        .filter(|(_, m)| m.get("exit").and_then(|e| e.as_f64()).is_some_and(|e| e != 0.0) || m.get("messages").and_then(|x| x.as_arr()).is_some_and(|a| !a.is_empty()))
        .count();
    (hit, ms.len())
}

/// The line that says what went wrong: a traceback's last "...Error:" line rather than its
/// frame, with Chrome's log prefix and source suffix taken off.
fn key_message(msgs: &[String]) -> String {
    let pick = msgs
        .iter()
        .rev()
        .find(|l| l.contains("Error:") || l.contains("Error ") || l.to_ascii_lowercase().starts_with("error") || l.to_ascii_lowercase().starts_with("warning"))
        .unwrap_or(&msgs[0]);
    let mut s = pick.as_str();
    if let Some(i) = s.find("CONSOLE") {
        s = s[i..].split_once("] ").map(|(_, r)| r).unwrap_or(s);
    }
    let s = s.split(", source:").next().unwrap_or(s);
    s.trim().trim_matches('"').to_string()
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn report(p: &Paths) {
    let r = root();
    let dir = r.join("bench/results");
    let Ok(src) = std::fs::read_to_string(dir.join("results.json")) else {
        eprintln!("no bench/results/results.json: run the benchmark first");
        std::process::exit(1);
    };
    let j = plume::json::parse(&src).unwrap();
    let tools: Vec<&str> = LABELS.iter().map(|(t, _)| *t).filter(|t| j.get("tools").and_then(|x| x.get(t)).is_some()).collect();
    let t = |tool: &str| j.get("tools").unwrap().get(tool).unwrap();
    let ntasks = num_at(&j, &["tasks"]);
    let runs = num_at(&j, &["runs"]);
    let metric = |tool: &str, k: &str| num_at(t(tool), &[k]);
    let ratio = |tool: &str, k: &str| metric(tool, k) / metric("plume", k);

    // BENCH.md
    let mut md = String::new();
    md.push_str(&format!(
        "# Benchmark results\n\n{} pictures, {} runs each after a warm-up (median), on {}. Method: [bench/README.md](../README.md).\n\n",
        ntasks,
        runs,
        machine()
    ));
    md.push_str("| | ");
    md.push_str(&tools.iter().map(|x| label(x)).collect::<Vec<_>>().join(" | "));
    md.push_str(" |\n|---|");
    md.push_str(&"---|".repeat(tools.len()));
    md.push('\n');
    let row = |md: &mut String, name: &str, f: &dyn Fn(&str) -> String| {
        md.push_str(&format!("| {} | ", name));
        md.push_str(&tools.iter().map(|x| f(x)).collect::<Vec<_>>().join(" | "));
        md.push_str(" |\n");
    };
    let with_ratio = |tool: &str, k: &str, unit: &str| {
        let v = metric(tool, k);
        if tool == "plume" {
            format!("**{} {}**", sig3(v), unit)
        } else {
            format!("{} {} ({}x)", sig3(v), unit, sig3(ratio(tool, k)))
        }
    };
    row(&mut md, "Whole run (start, draw, save PNG)", &|x| with_ratio(x, "whole_run_ms", "ms"));
    row(&mut md, "Start-up (empty picture)", &|x| with_ratio(x, "cold_start_ms", "ms"));
    row(&mut md, "Peak memory", &|x| with_ratio(x, "peak_mb", "MB"));
    row(&mut md, "Program size", &|x| with_ratio(x, "program_mb", "MB"));
    row(&mut md, "Script size (words and symbols)", &|x| with_ratio(x, "tokens", ""));
    row(&mut md, "Same picture as Plume (95%+ pixels)", &|x| format!("{} of {}", metric(x, "same_picture"), ntasks));
    row(&mut md, "Planted mistakes reported", &|x| {
        let (a, b) = caught(t(x));
        format!("{} of {}", a, b)
    });
    md.push_str("\nTimes, memory and script size are geometric means over the pictures. The ratio is to Plume (above 1: Plume is ahead).\n\n## Per picture\n\nWhole run in ms, then script size, then match with Plume's picture.\n\n| picture | ");
    md.push_str(&tools.iter().map(|x| label(x)).collect::<Vec<_>>().join(" | "));
    md.push_str(" |\n|---|");
    md.push_str(&"---|".repeat(tools.len()));
    md.push('\n');
    if let Some(Json::Obj(rows)) = t("plume").get("tasks") {
        for (name, _) in rows {
            md.push_str(&format!("| {} | ", name));
            let cells: Vec<String> = tools
                .iter()
                .map(|x| {
                    let tr = t(x).get("tasks").and_then(|a| a.get(name));
                    match tr {
                        Some(tr) => format!("{} ms · {} · {:.0}%", sig3(num_at(tr, &["ms"])), num_at(tr, &["tokens"]), num_at(tr, &["match"]) * 100.0),
                        None => "-".into(),
                    }
                })
                .collect();
            md.push_str(&cells.join(" | "));
            md.push_str(" |\n");
        }
    }
    md.push_str("\n## Planted mistakes\n\nWhat each tool told the agent, word for word (\"nothing\": it drew the picture and said nothing).\n\n");
    if let Some(Json::Obj(ms)) = t("plume").get("mistakes") {
        for (name, _) in ms {
            md.push_str(&format!("**{}**\n\n", name));
            for x in &tools {
                let m = t(x).get("mistakes").and_then(|a| a.get(name));
                let said = match m {
                    Some(m) => {
                        let msgs: Vec<String> = m.get("messages").and_then(|a| a.as_arr()).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
                        let exit = m.get("exit").and_then(|e| e.as_f64()).unwrap_or(0.0);
                        if msgs.is_empty() && exit == 0.0 {
                            "nothing".to_string()
                        } else if msgs.is_empty() {
                            format!("exit code {}", exit)
                        } else {
                            format!("`{}`", key_message(&msgs).replace('`', "'"))
                        }
                    }
                    None => "-".into(),
                };
                md.push_str(&format!("- {}: {}\n", label(x), said));
            }
            md.push('\n');
        }
    }
    std::fs::write(dir.join("BENCH.md"), md).unwrap();

    // The summary card: for each measure, how many times more the other tools need than Plume,
    // on one log scale from 1x to 1000x. Plume is the dot at 1x; the other tools are one band.
    let others: Vec<&str> = tools.iter().copied().filter(|x| *x != "plume").collect();
    let mut s = String::new();
    s.push_str("# Drawn by bench-runner report from bench/results/results.json.\ncanvas(1200, 720, bg=\"#faf8fc\")\nrender(scale=1.25)\n_deep = \"#2e2254\"\n_plume = \"#6a3fd0\"\n_band = \"#c4bad8\"\n_soft = \"#6b6480\"\n_line = \"#e4deee\"\n");
    s.push_str("header = rect(1200, 118, anchor=\"top_left\", at=(0, 0)) | fill(_deep)\n");
    s.push_str("title = text(\"Plume against the tools an agent would otherwise use\", size=32, font=\"sans-bold\", anchor=\"left\", at=(60, 46)) | fill(\"white\")\n");
    s.push_str(&format!(
        "sub = text(\"How many times more each needs than Plume · {} pictures, median of {} runs · Chrome + SVG, Inkscape, p5.js, Manim\", size=18, font=\"sans\", anchor=\"left\", at=(60, 88)) | fill(\"#d6ccf2\")\n",
        ntasks as usize, runs as usize
    ));
    let (x0, x1) = (380.0, 1130.0);
    let pos = |r: f64| x0 + (r.max(1.0).log10() / 3.0).clamp(0.0, 1.0) * (x1 - x0);
    for (q, (tv, tl)) in [(1.0, "1×"), (10.0, "10×"), (100.0, "100×"), (1000.0, "1000×")].iter().enumerate() {
        let x = pos(*tv);
        s.push_str(&format!("grid_{q} = rect(1.5, 470, anchor=\"top\", at=({:.1}, 168)) | fill(_line)\n", x));
        s.push_str(&format!("tick_{q} = text(\"{}\", size=17, font=\"sans-bold\", at=({:.1}, 152)) | fill(_soft)\n", tl, x));
    }
    let unit = |k: &str, v: f64| match k {
        "whole_run_ms" | "cold_start_ms" => format!("{} ms", sig3(v)),
        "peak_mb" | "program_mb" => format!("{} MB", sig3(v)),
        _ => format!("{}", v.round()),
    };
    let rows: [(&str, &str, &str); 5] = [
        ("whole_run_ms", "Time per picture", "start, draw, save PNG"),
        ("cold_start_ms", "Start-up", "an empty picture"),
        ("peak_mb", "Peak memory", "whole process tree"),
        ("program_mb", "Program size", "what must be on disk"),
        ("tokens", "Script size", "words and symbols"),
    ];
    for (i, (k, name, note)) in rows.iter().enumerate() {
        let y = 205.0 + i as f64 * 80.0;
        let rs: Vec<f64> = others.iter().map(|x| ratio(x, k)).collect();
        let (lo, hi) = (rs.iter().copied().fold(f64::INFINITY, f64::min), rs.iter().copied().fold(0.0, f64::max));
        s.push_str(&format!("name_{i} = text(\"{}\", size=23, font=\"sans-bold\", anchor=\"left\", at=(60, {})) | fill(_deep)\n", name, y - 11.0));
        s.push_str(&format!(
            "note_{i} = text(\"Plume {} · {}\", size=16, font=\"sans\", anchor=\"left\", at=(60, {})) | fill(_soft)\n",
            esc(&unit(k, metric("plume", k))),
            note,
            y + 16.0
        ));
        s.push_str(&format!("track_{i} = rect({}, 2, anchor=\"left\", at=({}, {})) | fill(_line)\n", x1 - x0, x0, y));
        let (bl, bh) = (pos(lo), pos(hi).max(pos(lo) + 22.0));
        s.push_str(&format!("band_{i} = rect({:.1}, 22, r=11, anchor=\"left\", at=({:.1}, {})) | fill(_band)\n", bh - bl, bl, y));
        s.push_str(&format!("dot_{i} = circle(12, at=({}, {})) | fill(_plume) | stroke(\"white\", w=3)\n", x0, y));
        let times = |r: f64| if r >= 10.0 { format!("{:.0}", r) } else { format!("{:.1}", r) };
        let txt = if hi / lo < 1.05 { format!("{}× more", times(lo)) } else { format!("{}–{}× more", times(lo), times(hi)) };
        if bh > 960.0 {
            s.push_str(&format!("val_{i} = text(\"{}\", size=20, font=\"sans-bold\", anchor=\"right\", at=({:.1}, {})) | fill(_deep)\n", txt, bl - 14.0, y));
        } else {
            s.push_str(&format!("val_{i} = text(\"{}\", size=20, font=\"sans-bold\", anchor=\"left\", at=({:.1}, {})) | fill(_deep)\n", txt, bh + 14.0, y));
        }
    }
    // Planted mistakes: one square per mistake, filled when the tool said something about it.
    let (hit, of) = caught(t("plume"));
    let best_other = others.iter().map(|x| caught(t(x)).0).max().unwrap_or(0);
    let my = 615.0;
    s.push_str(&format!("name_m = text(\"Mistakes reported\", size=23, font=\"sans-bold\", anchor=\"left\", at=(60, {})) | fill(_deep)\n", my - 11.0));
    s.push_str(&format!("note_m = text(\"{} planted, e.g. a part off the canvas\", size=16, font=\"sans\", anchor=\"left\", at=(60, {})) | fill(_soft)\n", of, my + 16.0));
    for (r, (who, n, col)) in [("Plume", hit, "_plume"), ("best of the others", best_other, "\"#8f84a8\"")].iter().enumerate() {
        let yy = my - 14.0 + r as f64 * 30.0;
        for q in 0..of {
            let x = x0 + q as f64 * 30.0;
            if q < *n {
                s.push_str(&format!("m_{r}_{q} = rect(22, 22, r=4, at=({:.1}, {})) | fill({})\n", x + 11.0, yy, col));
            } else {
                s.push_str(&format!("m_{r}_{q} = rect(20, 20, r=4, at=({:.1}, {})) | fill(\"none\") | stroke(_band, w=2)\n", x + 11.0, yy));
            }
        }
        s.push_str(&format!("mw_{r} = text(\"{} of {}  {}\", size=18, font=\"sans-bold\", anchor=\"left\", at=({:.1}, {})) | fill(_deep)\n", n, of, who, x0 + of as f64 * 30.0 + 14.0, yy));
    }
    let versions = "Plume 0.1 · Chrome 159 · Inkscape 1.4.4 · p5.js 2.4.0 · Manim 0.22.1 · AMD Ryzen 5 3600, Windows 11";
    s.push_str(&format!("foot = text(\"{}\", size=15, font=\"sans\", anchor=\"left\", at=(60, 700)) | fill(_soft)\n", versions));
    std::fs::write(dir.join("summary.plume"), &s).unwrap();
    let st = Command::new(&p.plume).arg("eval").arg("--out").arg(dir.join("summary.png")).arg(dir.join("summary.plume")).output();
    match st {
        Ok(o) => {
            let txt = String::from_utf8_lossy(&o.stderr);
            for l in txt.lines().filter(|l| l.starts_with("warning") || l.starts_with("error")) {
                eprintln!("summary: {}", l);
            }
        }
        Err(e) => eprintln!("cannot run plume for the summary: {}", e),
    }
    side_by_side(p, &tools);
    eprintln!("wrote {} and {}", dir.join("BENCH.md").display(), dir.join("summary.png").display());
}

/// Every picture as each tool drew it, side by side: bench/results/side_by_side_N.png, ten rows
/// each. Plume lays the grid out from the PNGs in bench/out.
fn side_by_side(p: &Paths, tools: &[&str]) {
    let r = root();
    let dir = r.join("bench/results");
    let names = names(&r.join("bench/tasks"));
    for (k, page) in names.chunks(10).enumerate() {
        let (cell, left, top) = (180.0, 150.0, 70.0);
        let w = left + cell * tools.len() as f64 + 10.0;
        let h = top + cell * page.len() as f64 + 10.0;
        let mut s = format!("# Drawn by bench-runner report.\ncanvas({}, {}, bg=\"#f2f2f2\")\n", w, h);
        for (c, t) in tools.iter().enumerate() {
            let x = left + cell * c as f64 + cell / 2.0;
            s.push_str(&format!("head_{c} = text(\"{}\", size=22, font=\"sans-bold\", at=({x}, 38)) | fill(\"#222222\")\n", label(t)));
        }
        for (row, n) in page.iter().enumerate() {
            let y = top + cell * row as f64 + cell / 2.0;
            s.push_str(&format!("name_{row} = text(\"{n}\", size=18, font=\"sans\", anchor=\"left\", at=(12, {y})) | fill(\"#222222\")\n"));
            for (c, t) in tools.iter().enumerate() {
                let x = left + cell * c as f64 + cell / 2.0;
                if r.join("bench/out").join(t).join(format!("{}.png", n)).exists() {
                    s.push_str(&format!("img_{row}_{c} = image(\"../out/{t}/{n}.png\", w={}, at=({x}, {y}))\n", cell - 12.0));
                }
            }
        }
        let src = dir.join(format!("side_by_side_{}.plume", k + 1));
        std::fs::write(&src, s).unwrap();
        let _ = Command::new(&p.plume).current_dir(&dir).arg("eval").arg("--out").arg(src.with_extension("png")).arg(&src).output();
    }
}

fn machine() -> String {
    let cpu = std::env::var("BENCH_MACHINE").unwrap_or_else(|_| "AMD Ryzen 5 3600 (6 cores), Windows 11".into());
    cpu
}
