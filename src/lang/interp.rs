//! The evaluator: runs a parsed script into a `Scene`.

use super::builtins;
use super::parse::{Arg, Clause, Error, Expr, Param, Pos, Stmt};
use super::value::{closest, fmt_num, Value};
use crate::scene::{Image, Part, Scene};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// Fonts and images loaded once and shared by every frame.
#[derive(Default, Clone)]
pub struct Assets {
    pub fonts: HashMap<String, std::sync::Arc<crate::font::ttf::Font>>,
    pub images: HashMap<String, std::sync::Arc<Image>>,
}

#[derive(Clone)]
pub struct RunOpts {
    pub t: f64,
    pub frame: usize,
    pub frames: usize,
    pub fps: f64,
    pub base_dir: PathBuf,
    /// Largest allowed error when curves become straight edges, in canvas units.
    pub tol: f64,
    /// The animation this frame belongs to (render(anims=)); "" when there are none.
    pub anim: Rc<str>,
    /// Stop early when the number in the cell drops below the one given: set when frames are run
    /// at once, so a frame after one that failed is not run to the end for nothing.
    pub stop: Option<(std::sync::Arc<std::sync::atomic::AtomicUsize>, usize)>,
}

impl Default for RunOpts {
    fn default() -> RunOpts {
        RunOpts { t: 0.0, frame: 0, frames: 1, fps: 24.0, base_dir: PathBuf::from("."), tol: 0.05, anim: "".into(), stop: None }
    }
}

type Def = (Rc<Vec<Param>>, Rc<Expr>);

pub struct Interp {
    globals: HashMap<Rc<str>, Value>,
    defs: HashMap<Rc<str>, Def>,
    scopes: Vec<HashMap<Rc<str>, Value>>,
    order: Vec<Rc<str>>,
    pub scene: Scene,
    pub opts: RunOpts,
    pub assets: Rc<RefCell<Assets>>,
    depth: usize,
    steps: u64,
    /// The lowest stack address evaluation may reach (0: no limit); see guard_stack.
    stack_floor: usize,
    /// The line of the statement being run, for warnings.
    pub line: u32,
}

const MAX_CALL_DEPTH: usize = 160;

thread_local! {
    /// The lowest stack address a script may reach on this thread; 0 when its stack size is not
    /// known (a thread Plume did not start), and then there is no limit.
    static STACK_FLOOR: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Call first thing on a thread started with a size-byte stack: a script run on it then stops
/// with an error a quarter of the stack short of the end, instead of crashing the program. The
/// language's own limits (call depth, nesting) stay far inside that on the stacks Plume gives
/// its threads; this holds even for a mix of constructs nobody measured.
pub fn guard_stack(size: usize) {
    let here = 0u8;
    let top = std::hint::black_box(&here) as *const u8 as usize;
    STACK_FLOOR.with(|f| f.set(top.saturating_sub(size - size / 4)));
}
const MAX_STEPS: u64 = 200_000_000;
pub const MAX_LIST: usize = 1_000_000;

/// A call's arguments, with bookkeeping so unknown keywords and stray positionals are errors.
pub struct Args {
    pub f: Rc<str>,
    pub pos: Vec<Value>,
    pub kw: Vec<(Rc<str>, Value)>,
    used: Vec<bool>,
    asked: Vec<&'static str>,
    max_pos: usize,
    pub at: Pos,
}

impl Args {
    pub fn new(f: &str, pos: Vec<Value>, kw: Vec<(Rc<str>, Value)>, at: Pos) -> Args {
        let n = kw.len();
        Args { f: f.into(), pos, kw, used: vec![false; n], asked: Vec::new(), max_pos: 0, at }
    }
    /// The argument at position `idx` (if any) or keyword `name`.
    pub fn get(&mut self, idx: Option<usize>, name: &'static str) -> Result<Option<Value>, String> {
        self.asked.push(name);
        let by_kw = self.kw.iter().position(|(k, _)| &**k == name);
        if let Some(i) = idx {
            self.max_pos = self.max_pos.max(i + 1);
            if i < self.pos.len() {
                if by_kw.is_some() {
                    return Err(format!("{}: '{}' is given both by position and by name", self.f, name));
                }
                return Ok(Some(self.pos[i].clone()));
            }
        }
        if let Some(k) = by_kw {
            self.used[k] = true;
            return Ok(Some(self.kw[k].1.clone()));
        }
        Ok(None)
    }
    /// Like `get`, also accepting other names for the keyword.
    pub fn get_any(&mut self, idx: Option<usize>, names: &[&'static str]) -> Result<Option<Value>, String> {
        let mut found = self.get(idx, names[0])?;
        for &n in &names[1..] {
            let v = self.get(None, n)?;
            if v.is_some() {
                if found.is_some() {
                    return Err(format!("{}: '{}' and '{}' mean the same; give one", self.f, names[0], n));
                }
                found = v;
            }
        }
        Ok(found)
    }
    pub fn has(&self, name: &str) -> bool {
        self.kw.iter().any(|(k, _)| &**k == name)
    }
    pub fn npos(&self) -> usize {
        self.pos.len()
    }
    pub fn num(&mut self, idx: Option<usize>, name: &'static str) -> Result<Option<f64>, String> {
        match self.get(idx, name)? {
            None => Ok(None),
            Some(v) => match v.num() {
                Some(n) if n.is_finite() => Ok(Some(n)),
                Some(_) => Err(format!("{}: {} must be a finite number", self.f, name)),
                None => Err(format!("{}: {} must be a number, not a {}", self.f, name, v.kind())),
            },
        }
    }
    pub fn num_or(&mut self, idx: Option<usize>, name: &'static str, d: f64) -> Result<f64, String> {
        Ok(self.num(idx, name)?.unwrap_or(d))
    }
    pub fn req_num(&mut self, idx: Option<usize>, name: &'static str) -> Result<f64, String> {
        self.num(idx, name)?.ok_or_else(|| format!("{}: missing argument '{}'", self.f, name))
    }
    pub fn req(&mut self, idx: Option<usize>, name: &'static str) -> Result<Value, String> {
        self.get(idx, name)?.ok_or_else(|| format!("{}: missing argument '{}'", self.f, name))
    }
    pub fn str_opt(&mut self, idx: Option<usize>, name: &'static str) -> Result<Option<Rc<str>>, String> {
        match self.get(idx, name)? {
            None => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s)),
            Some(v) => Err(format!("{}: {} must be a string, not a {}", self.f, name, v.kind())),
        }
    }
    pub fn bool_or(&mut self, idx: Option<usize>, name: &'static str, d: bool) -> Result<bool, String> {
        match self.get(idx, name)? {
            None => Ok(d),
            Some(Value::Bool(b)) => Ok(b),
            Some(Value::Num(n)) => Ok(n != 0.0),
            Some(v) => Err(format!("{}: {} must be true or false, not a {}", self.f, name, v.kind())),
        }
    }
    pub fn point(&mut self, idx: Option<usize>, name: &'static str) -> Result<Option<crate::geom::V2>, String> {
        match self.get(idx, name)? {
            None => Ok(None),
            Some(v) => v.as_point().map(Some).ok_or_else(|| format!("{}: {} must be a point (x, y), not {}", self.f, name, short(&v))),
        }
    }
    pub fn points(&mut self, idx: Option<usize>, name: &'static str) -> Result<Option<Vec<crate::geom::V2>>, String> {
        match self.get(idx, name)? {
            None => Ok(None),
            Some(v) => v.as_points().map(Some).ok_or_else(|| format!("{}: {} must be a list of points [(x, y), ...], not {}", self.f, name, short(&v))),
        }
    }
    /// One of a fixed set of words.
    pub fn word(&mut self, idx: Option<usize>, name: &'static str, words: &[&str], d: &'static str) -> Result<String, String> {
        let v = match self.get(idx, name)? {
            None => return Ok(d.to_string()),
            Some(Value::Str(s)) => s.to_string(),
            Some(v) => return Err(format!("{}: {} must be one of {} (in quotes), not a {}", self.f, name, words.join(" "), v.kind())),
        };
        if words.contains(&v.as_str()) {
            Ok(v)
        } else {
            let hint = closest(&v, words.iter().copied()).map(|h| format!("; did you mean \"{}\"?", h)).unwrap_or_default();
            Err(format!("{}: {}=\"{}\" is not one of {}{}", self.f, name, v, words.join(" "), hint))
        }
    }
    /// Fails on keywords nothing asked for and on positionals past the last one asked for.
    pub fn finish(&self) -> Result<(), String> {
        if self.pos.len() > self.max_pos {
            return Err(format!("{}: takes {} positional argument{}, got {}; name the others", self.f, self.max_pos, if self.max_pos == 1 { "" } else { "s" }, self.pos.len()));
        }
        for (i, (k, _)) in self.kw.iter().enumerate() {
            if !self.used[i] && !self.asked.contains(&&**k) {
                let mut valid: Vec<&str> = self.asked.clone();
                valid.dedup();
                let mut seen = Vec::new();
                valid.retain(|w| {
                    if seen.contains(w) {
                        false
                    } else {
                        seen.push(*w);
                        true
                    }
                });
                let hint = closest(k, valid.iter().copied()).map(|h| format!("; did you mean '{}'?", h)).unwrap_or_default();
                return Err(format!("{}: unknown keyword '{}'{} (valid: {})", self.f, k, hint, valid.join(" ")));
            }
        }
        Ok(())
    }
}

fn short(v: &Value) -> String {
    let s = v.show();
    if s.chars().count() > 40 {
        format!("{}...", s.chars().take(40).collect::<String>())
    } else {
        s
    }
}

impl Interp {
    pub fn new(opts: RunOpts, assets: Rc<RefCell<Assets>>) -> Interp {
        let mut it = Interp {
            globals: HashMap::new(),
            defs: HashMap::new(),
            scopes: Vec::new(),
            order: Vec::new(),
            scene: Scene::default(),
            opts,
            assets,
            depth: 0,
            steps: 0,
            stack_floor: STACK_FLOOR.with(|f| f.get()),
            line: 0,
        };
        let o = it.opts.clone();
        for (k, v) in [
            ("t", o.t),
            ("frame", o.frame as f64),
            ("frames", o.frames as f64),
            ("fps", o.fps),
            ("pi", std::f64::consts::PI),
            ("tau", std::f64::consts::TAU),
            ("W", 800.0),
            ("H", 600.0),
        ] {
            it.globals.insert(k.into(), Value::Num(v));
        }
        it.globals.insert("anim".into(), Value::Str(o.anim.clone()));
        it
    }

    pub fn warn(&mut self, msg: impl AsRef<str>) {
        let m = if self.line > 0 { format!("line {}: {}", self.line, msg.as_ref()) } else { msg.as_ref().to_string() };
        if !self.scene.warnings.contains(&m) {
            self.scene.warnings.push(m);
        }
    }

    pub fn set_global(&mut self, k: &str, v: Value) {
        self.globals.insert(k.into(), v);
    }

    /// Runs the statements and returns the finished scene.
    pub fn run(mut self, stmts: &[Stmt]) -> Result<Scene, Error> {
        for s in stmts {
            self.stmt(s)?;
        }
        // Collect the parts in the order their names were first bound.
        let mut parts: Vec<(Rc<str>, Part)> = Vec::new();
        for name in &self.order {
            let v = match self.globals.get(name) {
                Some(v) => v.clone(),
                None => continue,
            };
            let mut ps = Vec::new();
            v.parts(&mut ps);
            if let Value::Part(p) = &v {
                parts.push((name.clone(), (**p).clone()));
            } else {
                for (i, p) in ps.iter().enumerate() {
                    parts.push((format!("{}_{}", name, i).into(), (**p).clone()));
                }
            }
        }
        // Stable sort by z: equal z keeps script order.
        parts.sort_by(|a, b| a.1.style.z.total_cmp(&b.1.style.z));
        self.scene.parts = parts;
        Ok(self.scene)
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), Error> {
        match s {
            Stmt::Def(name, params, body, pos) => {
                self.line = pos.line;
                if builtins::is_builtin(name) {
                    self.warn(format!("def {} hides the built-in {}()", name, name));
                }
                self.defs.insert(name.clone(), (params.clone(), body.clone()));
            }
            Stmt::Assign(name, e, pos) => {
                self.line = pos.line;
                let mut v = self.eval(e)?;
                if let Value::Part(p) = &v {
                    let mut p = (**p).clone();
                    p.src = Some(name.clone());
                    v = Value::Part(Rc::new(p));
                }
                if !name.starts_with('_') && v.has_parts() && !self.order.contains(name) {
                    self.order.push(name.clone());
                }
                self.globals.insert(name.clone(), v);
            }
            Stmt::Expr(e, pos) => {
                self.line = pos.line;
                let v = self.eval(e)?;
                if v.has_parts() {
                    self.warn("this part is built but not named, so it is not drawn: write name = ...");
                }
            }
        }
        Ok(())
    }

    fn lookup(&self, n: &str) -> Option<Value> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(n) {
                return Some(v.clone());
            }
        }
        self.globals.get(n).cloned()
    }

    fn unknown_name(&self, n: &str) -> String {
        let mut names: Vec<&str> = self.globals.keys().map(|k| &**k).collect();
        for s in &self.scopes {
            names.extend(s.keys().map(|k| &**k));
        }
        let hint = closest(n, names.into_iter()).map(|h| format!(" (did you mean '{}'?)", h)).unwrap_or_default();
        if builtins::is_builtin(n) {
            return format!("'{}' is a function: call it as {}(...)", n, n);
        }
        if ["x", "y", "z", "left", "right", "top", "bottom", "center", "round", "miter", "bevel", "butt", "square"].contains(&n) {
            return format!("unknown name '{}'{}; if you meant the word, put it in quotes: \"{}\"", n, hint, n);
        }
        format!("unknown name '{}'{}", n, hint)
    }

    fn tick(&mut self, pos: Pos) -> Result<(), Error> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(Error::at(pos, "the script does too much work (over 200 million steps); make lists or loops smaller"));
        }
        if self.steps % 4096 == 0 {
            if let Some((cell, me)) = &self.opts.stop {
                if cell.load(std::sync::atomic::Ordering::Relaxed) < *me {
                    return Err(Error::at(pos, "stopped: an earlier frame failed"));
                }
            }
        }
        Ok(())
    }

    pub fn eval(&mut self, e: &Expr) -> Result<Value, Error> {
        if self.stack_floor != 0 {
            let here = 0u8;
            if (std::hint::black_box(&here) as *const u8 as usize) < self.stack_floor {
                let msg = "expressions nested too deeply to run (calls inside calls inside lists); make the script flatter";
                return Err(match e {
                    Expr::Name(_, p) | Expr::Call(_, _, p) | Expr::Pipe(_, _, _, p) | Expr::Bin(_, _, _, p) | Expr::Neg(_, p) | Expr::Not(_, p) | Expr::Index(_, _, p) | Expr::Slice(_, _, p) | Expr::Comp(_, _, p) => Error::at(*p, msg),
                    _ => Error::new(msg),
                });
            }
        }
        match e {
            Expr::Num(n) => Ok(Value::Num(*n)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Name(n, pos) => self.lookup(n).ok_or_else(|| Error::at(*pos, self.unknown_name(n))),
            Expr::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    out.push(self.eval(i)?);
                }
                Ok(Value::list(out))
            }
            Expr::Cond(c, a, b) => {
                if self.eval(c)?.truthy() {
                    self.eval(a)
                } else {
                    self.eval(b)
                }
            }
            Expr::Neg(x, pos) => match self.eval(x)? {
                Value::Num(n) => Ok(Value::Num(-n)),
                Value::List(l) => {
                    let mut out = Vec::with_capacity(l.len());
                    for v in l.iter() {
                        match v {
                            Value::Num(n) => out.push(Value::Num(-n)),
                            _ => return Err(Error::at(*pos, format!("cannot negate a list holding a {}", v.kind()))),
                        }
                    }
                    Ok(Value::list(out))
                }
                v => Err(Error::at(*pos, format!("cannot negate a {}", v.kind()))),
            },
            Expr::Not(x, _) => Ok(Value::Bool(!self.eval(x)?.truthy())),
            Expr::Bin(op, a, b, pos) => {
                self.tick(*pos)?;
                if *op == "and" {
                    let l = self.eval(a)?;
                    return if l.truthy() { self.eval(b) } else { Ok(l) };
                }
                if *op == "or" {
                    let l = self.eval(a)?;
                    return if l.truthy() { Ok(l) } else { self.eval(b) };
                }
                let l = self.eval(a)?;
                let r = self.eval(b)?;
                self.binop(op, l, r).map_err(|m| Error::at(*pos, m))
            }
            Expr::Index(x, i, pos) => {
                let v = self.eval(x)?;
                let i = self.eval(i)?;
                index(&v, &i).map_err(|m| Error::at(*pos, m))
            }
            Expr::Slice(x, at, pos) => {
                let v = self.eval(x)?;
                let mut n = [None; 3];
                for (n, e) in n.iter_mut().zip(at) {
                    if let Some(e) = e {
                        let i = self.eval(e)?;
                        *n = Some(i.num().filter(|n| *n == n.trunc()).ok_or_else(|| Error::at(*pos, format!("a slice takes whole numbers, [from:to:step], not {}", i.show())))?);
                    }
                }
                slice(&v, n).map_err(|m| Error::at(*pos, m))
            }
            Expr::Comp(body, clauses, pos) => {
                let mut out = Vec::new();
                self.scopes.push(HashMap::new());
                let r = self.comp(body, clauses, 0, &mut out, *pos);
                self.scopes.pop();
                r?;
                Ok(Value::list(out))
            }
            Expr::Call(name, args, pos) => {
                self.tick(*pos)?;
                let (p, k) = self.eval_args(args)?;
                self.call(name, p, k, *pos)
            }
            Expr::Pipe(base, name, args, pos) => {
                self.tick(*pos)?;
                let b = self.eval(base)?;
                let (mut p, k) = self.eval_args(args)?;
                // Ops apply to each part of a list, and of lists inside it (a table and its legs),
                // keeping the nesting.
                if matches!(b, Value::List(_)) && all_parts(&b) && builtins::is_part_op(name) {
                    return self.each_part(&b, name, &p, &k, *pos);
                }
                p.insert(0, b);
                self.call(name, p, k, *pos)
            }
        }
    }

    /// Applies op `name` to every part in `v`, a part or a list (of lists) of parts.
    fn each_part(&mut self, v: &Value, name: &Rc<str>, p: &[Value], k: &[(Rc<str>, Value)], pos: Pos) -> Result<Value, Error> {
        match v {
            Value::List(l) => {
                let mut out = Vec::with_capacity(l.len());
                for x in l.iter() {
                    out.push(self.each_part(x, name, p, k, pos)?);
                }
                Ok(Value::list(out))
            }
            _ => {
                let mut pp = vec![v.clone()];
                pp.extend(p.iter().cloned());
                self.call(name, pp, k.to_vec(), pos)
            }
        }
    }

    fn eval_args(&mut self, args: &[Arg]) -> Result<(Vec<Value>, Vec<(Rc<str>, Value)>), Error> {
        let mut p = Vec::new();
        let mut k: Vec<(Rc<str>, Value)> = Vec::new();
        for a in args {
            let v = self.eval(&a.value)?;
            match &a.name {
                Some(n) => {
                    if k.iter().any(|(x, _)| x == n) {
                        return Err(Error::at(a.pos, format!("keyword '{}' is given twice", n)));
                    }
                    k.push((n.clone(), v));
                }
                None => p.push(v),
            }
        }
        Ok((p, k))
    }

    fn comp(&mut self, body: &Expr, clauses: &[Clause], k: usize, out: &mut Vec<Value>, pos: Pos) -> Result<(), Error> {
        if k == clauses.len() {
            if out.len() >= MAX_LIST {
                return Err(Error::at(pos, format!("a list longer than {} items", MAX_LIST)));
            }
            let v = self.eval(body)?;
            out.push(v);
            return Ok(());
        }
        match &clauses[k] {
            Clause::If(c) => {
                if self.eval(c)?.truthy() {
                    self.comp(body, clauses, k + 1, out, pos)?;
                }
            }
            Clause::For(vars, it) => {
                let seq = self.eval(it)?;
                let items: Vec<Value> = match &seq {
                    Value::List(l) => l.to_vec(),
                    Value::Str(s) => s.chars().map(|c| Value::Str(c.to_string().into())).collect(),
                    v => return Err(Error::at(pos, format!("cannot loop over a {}", v.kind()))),
                };
                for item in items {
                    self.tick(pos)?;
                    if vars.len() == 1 {
                        self.bind_local(&vars[0], item);
                    } else {
                        match &item {
                            Value::List(l) if l.len() == vars.len() => {
                                for (n, v) in vars.iter().zip(l.iter()) {
                                    self.bind_local(n, v.clone());
                                }
                            }
                            v => {
                                return Err(Error::at(pos, format!("cannot unpack {} into {} names", v.show(), vars.len())));
                            }
                        }
                    }
                    self.comp(body, clauses, k + 1, out, pos)?;
                }
            }
        }
        Ok(())
    }

    fn bind_local(&mut self, n: &Rc<str>, v: Value) {
        if let Some(s) = self.scopes.last_mut() {
            s.insert(n.clone(), v);
        }
    }

    pub fn call(&mut self, name: &Rc<str>, pos_args: Vec<Value>, kw: Vec<(Rc<str>, Value)>, at: Pos) -> Result<Value, Error> {
        if let Some((params, body)) = self.defs.get(name).cloned() {
            return self.call_def(name, &params, &body, pos_args, kw, at);
        }
        let mut args = Args::new(name, pos_args, kw, at);
        match builtins::call(self, name, &mut args) {
            Some(Ok(v)) => {
                args.finish().map_err(|m| Error::at(at, m))?;
                Ok(v)
            }
            Some(Err(m)) => Err(Error::at(at, m)),
            None => {
                let mut names: Vec<&str> = builtins::NAMES.to_vec();
                names.extend(self.defs.keys().map(|k| &**k));
                let hint = closest(name, names.into_iter()).map(|h| format!("; did you mean '{}'?", h)).unwrap_or_default();
                Err(Error::at(at, format!("unknown function '{}'{}", name, hint)))
            }
        }
    }

    fn call_def(&mut self, name: &str, params: &[Param], body: &Expr, p: Vec<Value>, kw: Vec<(Rc<str>, Value)>, at: Pos) -> Result<Value, Error> {
        if self.depth >= MAX_CALL_DEPTH {
            return Err(Error::at(at, format!("{}: recursion too deep (over {} calls)", name, MAX_CALL_DEPTH)));
        }
        if p.len() > params.len() {
            return Err(Error::at(at, format!("{}: takes {} arguments, got {}", name, params.len(), p.len())));
        }
        for (k, _) in &kw {
            if !params.iter().any(|q| &q.name == k) {
                let hint = closest(k, params.iter().map(|q| &*q.name)).map(|h| format!("; did you mean '{}'?", h)).unwrap_or_default();
                return Err(Error::at(at, format!("{}: unknown keyword '{}'{}", name, k, hint)));
            }
        }
        // A def sees its parameters and the globals, not the caller's loop variables.
        let saved = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        self.depth += 1;
        let r = (|| {
            for (i, q) in params.iter().enumerate() {
                let given = if i < p.len() {
                    if kw.iter().any(|(k, _)| *k == q.name) {
                        return Err(Error::at(at, format!("{}: '{}' is given both by position and by name", name, q.name)));
                    }
                    Some(p[i].clone())
                } else {
                    kw.iter().find(|(k, _)| *k == q.name).map(|(_, v)| v.clone())
                };
                let v = match given {
                    Some(v) => v,
                    None => match &q.default {
                        Some(d) => self.eval(d)?,
                        None => return Err(Error::at(at, format!("{}: missing argument '{}'", name, q.name))),
                    },
                };
                self.bind_local(&q.name, v);
            }
            self.eval(body)
        })();
        self.depth -= 1;
        self.scopes = saved;
        r
    }

    fn binop(&mut self, op: &str, l: Value, r: Value) -> Result<Value, String> {
        use Value::*;
        match (&l, &r) {
            (Num(_) | Bool(_), Num(_) | Bool(_)) if !matches!((&l, &r), (Bool(_), Bool(_))) || !["==", "!="].contains(&op) => {
                let (a, b) = (l.num().unwrap_or(0.0), r.num().unwrap_or(0.0));
                return num_op(op, a, b);
            }
            _ => {}
        }
        match op {
            "==" => return Ok(Bool(equal(&l, &r))),
            "!=" => return Ok(Bool(!equal(&l, &r))),
            "in" => {
                return match (&l, &r) {
                    (_, List(xs)) => Ok(Bool(xs.iter().any(|x| equal(x, &l)))),
                    (Str(a), Str(b)) => Ok(Bool(b.contains(&**a))),
                    _ => Err(format!("cannot test 'in' a {}", r.kind())),
                }
            }
            _ => {}
        }
        match (op, &l, &r) {
            ("+", Str(a), Str(b)) => Ok(Str(format!("{}{}", a, b).into())),
            ("+", Str(a), Num(b)) => Ok(Str(format!("{}{}", a, fmt_num(*b)).into())),
            ("+", Num(a), Str(b)) => Ok(Str(format!("{}{}", fmt_num(*a), b).into())),
            ("+", List(a), List(b)) => {
                let mut v = a.to_vec();
                v.extend(b.iter().cloned());
                Ok(Value::list(v))
            }
            ("*", List(a), Num(n)) | ("*", Num(n), List(a)) => {
                let k = n.max(0.0) as usize;
                if a.len().saturating_mul(k) > MAX_LIST {
                    return Err(format!("a list longer than {} items", MAX_LIST));
                }
                let mut v = Vec::with_capacity(a.len() * k);
                for _ in 0..k {
                    v.extend(a.iter().cloned());
                }
                Ok(Value::list(v))
            }
            ("+" | "-" | "*", Part(a), Part(b)) => {
                let o = match op {
                    "+" => "add",
                    "-" => "cut",
                    _ => "intersect",
                };
                builtins::boolean_op(self, o, a, &[b.clone()])
            }
            ("<" | "<=" | ">" | ">=", Str(a), Str(b)) => Ok(Bool(match op {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                _ => a >= b,
            })),
            _ => {
                let hint = if matches!((&l, &r), (List(_), Num(_)) | (Num(_), List(_))) && op != "*" {
                    "; lists are not vectors: write (p[0] + dx, p[1] + dy)"
                } else if matches!((&l, &r), (List(_), List(_))) && op == "-" {
                    "; for points write (a[0] - b[0], a[1] - b[1])"
                } else {
                    ""
                };
                Err(format!("cannot apply '{}' to a {} and a {}{}", op, l.kind(), r.kind(), hint))
            }
        }
    }
}

fn num_op(op: &str, a: f64, b: f64) -> Result<Value, String> {
    Ok(match op {
        "+" => Value::Num(a + b),
        "-" => Value::Num(a - b),
        "*" => Value::Num(a * b),
        "/" => {
            if b == 0.0 {
                return Err("division by zero".into());
            }
            Value::Num(a / b)
        }
        "//" => {
            if b == 0.0 {
                return Err("division by zero".into());
            }
            Value::Num((a / b).floor())
        }
        "%" => {
            if b == 0.0 {
                return Err("modulo by zero".into());
            }
            Value::Num(a - b * (a / b).floor())
        }
        "**" => {
            let r = a.powf(b);
            if r.is_nan() {
                return Err(format!("{} ** {} is not a real number", fmt_num(a), fmt_num(b)));
            }
            Value::Num(r)
        }
        "==" => Value::Bool(a == b),
        "!=" => Value::Bool(a != b),
        "<" => Value::Bool(a < b),
        "<=" => Value::Bool(a <= b),
        ">" => Value::Bool(a > b),
        ">=" => Value::Bool(a >= b),
        _ => return Err(format!("unknown operator {}", op)),
    })
}

/// A part, or a list (of lists) of parts with at least one in it.
fn all_parts(v: &Value) -> bool {
    // An empty list among the parts is something that is not there in this frame.
    fn only(v: &Value) -> bool {
        match v {
            Value::Part(_) => true,
            Value::List(l) => l.iter().all(only),
            _ => false,
        }
    }
    v.has_parts() && only(v)
}

pub fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| equal(p, q)),
        (Value::Nothing, Value::Nothing) => true,
        (Value::Part(x), Value::Part(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

/// xs[from:to:step] of a list or a string, as Python has it: ends past the list are its ends,
/// negative numbers count from the end.
fn slice(v: &Value, at: [Option<f64>; 3]) -> Result<Value, String> {
    let step = at[2].unwrap_or(1.0);
    if step == 0.0 {
        return Err("a slice's step cannot be 0".into());
    }
    let picks = |len: usize| -> Vec<usize> {
        let n = len as f64;
        let (lo, hi) = if step > 0.0 { (0.0, n) } else { (-1.0, n - 1.0) };
        let end = |x: Option<f64>, d: f64| x.map_or(d, |x| (if x < 0.0 { x + n } else { x }).clamp(lo, hi));
        let (mut i, to) = if step > 0.0 { (end(at[0], lo), end(at[1], hi)) } else { (end(at[0], hi), end(at[1], lo)) };
        let mut out = Vec::new();
        while if step > 0.0 { i < to } else { i > to } {
            out.push(i as usize);
            i += step;
        }
        out
    };
    match v {
        Value::List(l) => Ok(Value::list(picks(l.len()).into_iter().map(|i| l[i].clone()).collect())),
        Value::Str(s) => {
            let cs: Vec<char> = s.chars().collect();
            Ok(Value::Str(picks(cs.len()).into_iter().map(|i| cs[i]).collect::<String>().into()))
        }
        _ => Err(format!("cannot slice a {}", v.kind())),
    }
}

fn index(v: &Value, i: &Value) -> Result<Value, String> {
    let n = i.num().ok_or_else(|| format!("an index must be a number, not a {}", i.kind()))?;
    if n != n.trunc() {
        return Err(format!("an index must be a whole number, not {}", fmt_num(n)));
    }
    let get = |len: usize| -> Result<usize, String> {
        let k = if n < 0.0 { len as f64 + n } else { n };
        if k < 0.0 || k >= len as f64 {
            Err(format!("index {} out of range (length {})", fmt_num(n), len))
        } else {
            Ok(k as usize)
        }
    };
    match v {
        Value::List(l) => Ok(l[get(l.len())?].clone()),
        Value::Str(s) => {
            let cs: Vec<char> = s.chars().collect();
            Ok(Value::Str(cs[get(cs.len())?].to_string().into()))
        }
        _ => Err(format!("cannot index a {}", v.kind())),
    }
}
