//! Regression cases: every `tests/cases/*.plume` runs through the engine, and its `# check:`
//! lines are tested against the full JSON report.
//!
//!   # check: parts.c.area ~ 11309.7          within 0.1 % (or `~ 100 ±0.5`, `~ 100 ±2%`)
//!   # check: parts.c.pieces == 1             equal (numbers, "strings", true/false)
//!   # check: parts.c.visible < 0.5           also > <= >=
//!   # check: parts.c.holes missing           the field is absent
//!   # check: warning ~ "cuts nothing"        some warning contains the text
//!   # check: no warning ~ "hidden"           no warning contains it
//!   # check: no warnings                     there are none at all
//!   # check: error ~ "line 3 col 5"          the script fails, with this in the message
//!   # set: w=3                               run with --set w=3
//!
//! Paths are dot-separated; array items by index (parts.c.bbox_min.0).

use plume::json::Json;
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn lookup<'a>(j: &'a Json, path: &str) -> Option<&'a Json> {
    let mut cur = j;
    for key in path.split('.') {
        cur = match cur {
            Json::Obj(_) => cur.get(key)?,
            Json::Arr(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(s)
}

fn check(line: &str, j: &Json) -> Result<(), String> {
    let warnings: Vec<String> = lookup(j, "warnings").and_then(|w| w.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let ok = j.get("ok").and_then(|o| o.as_bool()).unwrap_or(false);
    let err = j.get("error").and_then(|e| e.as_str()).unwrap_or("");
    if let Some(t) = line.strip_prefix("error ~") {
        let t = unquote(t);
        return if !ok && err.contains(t) { Ok(()) } else if ok { Err(format!("expected an error with {:?}, but the script ran", t)) } else { Err(format!("error {:?} lacks {:?}", err, t)) };
    }
    if !ok {
        return Err(format!("the script failed: {}", err));
    }
    if line == "no warnings" {
        return if warnings.is_empty() { Ok(()) } else { Err(format!("expected no warnings, got {:?}", warnings)) };
    }
    if let Some(t) = line.strip_prefix("no warning ~") {
        let t = unquote(t);
        return match warnings.iter().find(|w| w.contains(t)) {
            None => Ok(()),
            Some(w) => Err(format!("unexpected warning: {}", w)),
        };
    }
    if let Some(t) = line.strip_prefix("warning ~") {
        let t = unquote(t);
        return if warnings.iter().any(|w| w.contains(t)) { Ok(()) } else { Err(format!("no warning with {:?}; warnings: {:?}", t, warnings)) };
    }
    if let Some(path) = line.strip_suffix(" missing") {
        return match lookup(j, path.trim()) {
            None => Ok(()),
            Some(v) => Err(format!("{} should be missing, is {}", path.trim(), v.dump())),
        };
    }
    for op in [" == ", " ~ ", " <= ", " >= ", " < ", " > "] {
        if let Some((path, want)) = line.split_once(op) {
            let path = path.trim();
            let got = lookup(j, path).ok_or_else(|| format!("{} is missing", path))?;
            let want = want.trim();
            return match op.trim() {
                "==" => {
                    let w = if want.starts_with('"') { Json::str(unquote(want)) } else if want == "true" || want == "false" { Json::Bool(want == "true") } else { Json::Num(want.parse::<f64>().map_err(|_| format!("bad number {}", want))?) };
                    if &w == got { Ok(()) } else { Err(format!("{} is {}, not {}", path, got.dump(), want)) }
                }
                "~" => {
                    let (v, tol) = match want.split_once('±') {
                        Some((v, t)) => (v.trim(), Some(t.trim())),
                        None => (want, None),
                    };
                    let v: f64 = v.parse().map_err(|_| format!("bad number {}", v))?;
                    let tol = match tol {
                        None => v.abs() * 0.001,
                        Some(t) if t.ends_with('%') => v.abs() * t.trim_end_matches('%').parse::<f64>().map_err(|_| "bad tolerance".to_string())? / 100.0,
                        Some(t) => t.parse::<f64>().map_err(|_| "bad tolerance".to_string())?,
                    };
                    let g = got.as_f64().ok_or_else(|| format!("{} is not a number", path))?;
                    if (g - v).abs() <= tol.max(1e-9) { Ok(()) } else { Err(format!("{} is {}, not {} ± {}", path, g, v, tol)) }
                }
                o => {
                    let v: f64 = want.parse().map_err(|_| format!("bad number {}", want))?;
                    let g = got.as_f64().ok_or_else(|| format!("{} is not a number", path))?;
                    let pass = match o {
                        "<" => g < v,
                        ">" => g > v,
                        "<=" => g <= v,
                        _ => g >= v,
                    };
                    if pass { Ok(()) } else { Err(format!("{} is {}, not {} {}", path, g, o, v)) }
                }
            };
        }
    }
    Err(format!("cannot read the check {:?}", line))
}

#[test]
fn cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("cases");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).expect("tests/cases").filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "plume")).collect();
    files.sort();
    let assets = Rc::new(RefCell::new(Assets::default()));
    let mut failures = Vec::new();
    let mut nchecks = 0;
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        let checks: Vec<&str> = src.lines().filter_map(|l| l.trim().strip_prefix("# check:")).map(str::trim).collect();
        let sets: Vec<String> = src.lines().filter_map(|l| l.trim().strip_prefix("# set:")).map(|s| s.trim().to_string()).collect();
        assert!(!checks.is_empty(), "{} has no # check: lines", f.display());
        let job = Job { src: src.clone(), base_dir: dir.clone(), sets, full: true, ..Default::default() };
        let out = run(&job, &assets);
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        for c in &checks {
            nchecks += 1;
            if let Err(e) = check(c, &out.json) {
                failures.push(format!("{}: {}: {}", name, c, e));
            }
        }
    }
    eprintln!("{} cases, {} checks", files.len(), nchecks);
    assert!(failures.is_empty(), "\n{}\n", failures.join("\n"));
}
