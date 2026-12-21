//! Script values and conversions between them.

use crate::color::{self, Rgba};
use crate::geom::{v2, V2};
use crate::scene::{Paint, Part};
use std::fmt::Write as _;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum Value {
    Num(f64),
    Bool(bool),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Part(Rc<Part>),
    Paint(Rc<Paint>),
    Nothing,
}

impl Value {
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Num(_) => "number",
            Value::Bool(_) => "boolean",
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Part(_) => "part",
            Value::Paint(_) => "paint",
            Value::Nothing => "nothing",
        }
    }
    pub fn list(v: Vec<Value>) -> Value {
        Value::List(Rc::new(v))
    }
    pub fn point(p: V2) -> Value {
        Value::list(vec![Value::Num(p.x), Value::Num(p.y)])
    }
    pub fn points(ps: &[V2]) -> Value {
        Value::list(ps.iter().map(|&p| Value::point(p)).collect())
    }
    pub fn truthy(&self) -> bool {
        match self {
            Value::Num(n) => *n != 0.0,
            Value::Bool(b) => *b,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Part(p) => !p.region.is_empty(),
            Value::Paint(_) => true,
            Value::Nothing => false,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
    pub fn as_point(&self) -> Option<V2> {
        match self {
            Value::List(l) if l.len() == 2 => Some(v2(l[0].num()?, l[1].num()?)),
            _ => None,
        }
    }
    /// A list of points, or None if this is not one.
    pub fn as_points(&self) -> Option<Vec<V2>> {
        match self {
            Value::List(l) => l.iter().map(|v| v.as_point()).collect(),
            _ => None,
        }
    }
    /// Whether this is a list holding parts (directly or nested).
    pub fn has_parts(&self) -> bool {
        match self {
            Value::Part(_) => true,
            Value::List(l) => l.iter().any(|v| v.has_parts()),
            _ => false,
        }
    }
    /// Every part in a value, flattening nested lists.
    pub fn parts(&self, out: &mut Vec<Rc<Part>>) {
        match self {
            Value::Part(p) => out.push(p.clone()),
            Value::List(l) => {
                for v in l.iter() {
                    v.parts(out);
                }
            }
            _ => {}
        }
    }
    pub fn show(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }
    fn write(&self, s: &mut String) {
        match self {
            Value::Num(n) => s.push_str(&fmt_num(*n)),
            Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
            Value::Str(t) => s.push_str(t),
            Value::List(l) => {
                s.push('(');
                for (i, v) in l.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    if let Value::Str(t) = v {
                        let _ = write!(s, "\"{}\"", t);
                    } else {
                        v.write(s);
                    }
                }
                s.push(')');
            }
            Value::Part(p) => {
                let b = p.region.bbox();
                if b.is_empty() {
                    s.push_str("<empty part>");
                } else {
                    let _ = write!(s, "<part {}..{}>", fmt_pt(b.min), fmt_pt(b.max));
                }
            }
            Value::Paint(_) => s.push_str("<paint>"),
            Value::Nothing => s.push_str("nothing"),
        }
    }
}

/// A number to at most 4 decimals, without trailing zeros.
pub fn fmt_num(n: f64) -> String {
    if !n.is_finite() {
        return if n.is_nan() { "nan".into() } else if n > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if n == n.trunc() && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    let s = format!("{:.4}", n);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

pub fn fmt_pt(p: V2) -> String {
    format!("({}, {})", fmt_num(p.x), fmt_num(p.y))
}

/// Reads a colour: a CSS name or hex string, or (r, g, b[, a]) with components 0 to 1.
pub fn to_color(v: &Value) -> Result<Rgba, String> {
    match v {
        Value::Str(s) => color::parse(s).ok_or_else(|| {
            let hint = closest(s, color::names());
            format!("unknown colour \"{}\"{}; use a CSS name, \"#rrggbb\" or (r, g, b) from 0 to 1", s, hint.map(|h| format!(" (did you mean \"{}\"?)", h)).unwrap_or_default())
        }),
        Value::List(l) if l.len() == 3 || l.len() == 4 => {
            let mut c = [1.0; 4];
            for (i, x) in l.iter().enumerate() {
                c[i] = x.num().ok_or_else(|| format!("a colour tuple holds numbers, not a {}", x.kind()))?;
            }
            if c.iter().any(|x| *x > 1.0 + 1e-9 || *x < -1e-9) {
                return Err(format!("colour components go from 0 to 1, not {}; for 0..255 use rgb({}, {}, {})", v.show(), fmt_num(c[0]), fmt_num(c[1]), fmt_num(c[2])));
            }
            Ok(color::rgba(c[0], c[1], c[2], c[3]))
        }
        Value::Paint(p) => p.as_solid().ok_or_else(|| "a gradient or pattern cannot be used here; give a single colour".to_string()),
        _ => Err(format!("expected a colour (\"#rrggbb\", a CSS name or (r, g, b)), got a {}", v.kind())),
    }
}

pub fn to_paint(v: &Value) -> Result<Paint, String> {
    match v {
        Value::Paint(p) => Ok((**p).clone()),
        _ => to_color(v).map(Paint::solid),
    }
}

/// Levenshtein distance, for "did you mean" hints.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let sub = prev[j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The closest word to `w`, when it is close enough to be a likely typo.
pub fn closest<'a>(w: &str, words: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let wl = w.to_ascii_lowercase();
    let mut best: Option<(&str, usize)> = None;
    for c in words {
        let d = edit_distance(&wl, &c.to_ascii_lowercase());
        let prefix = c.len() >= 3 && (wl.starts_with(&c.to_ascii_lowercase()) || c.to_ascii_lowercase().starts_with(&wl)) && wl.len() >= 2;
        let d = if prefix { d.min(1) } else { d };
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((c, d));
        }
    }
    let limit = (wl.chars().count() / 3).clamp(1, 3);
    best.filter(|(_, d)| *d <= limit).map(|(c, _)| c)
}
