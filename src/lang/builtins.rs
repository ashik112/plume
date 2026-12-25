//! Built-in functions: math, lists, points and curves, colours and paints, scene settings and
//! part queries. Shapes and operations on parts are in `partops`.

use super::interp::{Args, Interp, MAX_LIST};
use super::partops;
use super::value::{fmt_num, to_color, to_paint, Value};
use crate::color::{self, Rgba};
use crate::geom::{curve, measure, v2, Affine, V2};
use crate::noise;
use crate::scene::{Light, LightKind, Paint, PaintKind, Part, Space};
use std::rc::Rc;

/// Every built-in name, for "did you mean" hints and the spec.
pub const NAMES: &[&str] = &[
    // math and lists
    "sqrt", "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "log", "pow", "abs", "floor", "ceil", "round", "sign",
    "hypot", "min", "max", "sum", "len", "range", "linspace", "zip", "str", "int", "float", "radians", "degrees", "clamp",
    "lerp", "ease", "smoothstep", "rand", "noise", "reversed", "enumerate", "any", "all", "print", "sorted",
    // points and curves
    "polar", "dist", "angle", "mid", "shift", "rotate", "spline", "bezier", "resample", "arc_pts", "circle_pts",
    // colours and paints
    "rgb", "hsl", "mix", "lighten", "darken", "saturate", "alpha", "hue", "gray", "palette", "linear", "radial", "conic",
    // scene
    "canvas", "background", "light", "ambient", "render",
    // queries
    "area", "bbox", "center", "width", "height", "left", "right", "top", "bottom", "pieces", "holes", "gap", "contains",
    // shapes
    "rect", "square", "circle", "ellipse", "ngon", "star", "ring", "pie", "arc", "poly", "path", "line", "curve", "blob",
    "heart", "drop", "text", "image", "union", "empty", "backing",
    // geometry ops
    "add", "cut", "intersect", "xor", "clip", "move", "place", "align", "on", "rot", "scale", "skew", "flip", "mirror",
    "array", "grid", "around", "offset", "round_corners", "outline", "smooth", "wobble", "wave", "bend", "taper", "twist",
    "hull",
    // look
    "fill", "stroke", "opacity", "blend", "shadow", "glow", "inner", "blur", "feather", "bevel", "grain", "z", "cast", "unlit",
    // pencil
    "pencil", "hatch",
];

pub fn is_builtin(n: &str) -> bool {
    NAMES.contains(&n)
}

/// Operations whose first argument is a part (they map over a list of parts in a pipe).
pub fn is_part_op(n: &str) -> bool {
    partops::PART_OPS.contains(&n)
}

pub fn boolean_op(it: &mut Interp, op: &str, a: &Rc<Part>, others: &[Rc<Part>]) -> Result<Value, String> {
    partops::boolean(it, op, a, others, None)
}

fn num1(a: &mut Args, f: impl Fn(f64) -> f64) -> Result<Value, String> {
    let x = a.req_num(Some(0), "x")?;
    let r = f(x);
    if r.is_nan() {
        return Err(format!("{}({}) is not a real number", a.f, fmt_num(x)));
    }
    Ok(Value::Num(r))
}

fn list_arg(a: &mut Args, idx: usize, name: &'static str) -> Result<Rc<Vec<Value>>, String> {
    match a.req(Some(idx), name)? {
        Value::List(l) => Ok(l),
        v => Err(format!("{}: {} must be a list, not a {}", a.f, name, v.kind())),
    }
}

/// `anims=[("idle", 4), ("walk", 8, 12)]`: a name, a frame count and an optional fps each.
fn parse_anims(v: &Value) -> Result<Vec<crate::scene::Anim>, String> {
    const SHAPE: &str = "render: anims= is a list like [(\"idle\", 4), (\"walk\", 8, 12)]: a name, a frame count and an optional fps each";
    let items = match v {
        Value::List(l) if !l.is_empty() => l.clone(),
        _ => return Err(SHAPE.into()),
    };
    let mut out: Vec<crate::scene::Anim> = Vec::new();
    for it in items.iter() {
        let f = match it {
            Value::List(f) if (2..=3).contains(&f.len()) => f.clone(),
            _ => return Err(format!("{}; got {}", SHAPE, it.show())),
        };
        let name = match &f[0] {
            Value::Str(s) if !s.trim().is_empty() => s.to_string(),
            other => return Err(format!("render: an animation's name is a string, not {}", other.show())),
        };
        if out.iter().any(|a| a.name == name) {
            return Err(format!("render: two animations are called '{}'", name));
        }
        let n = match f[1].num() {
            Some(n) if n >= 1.0 && n == n.trunc() => n as usize,
            _ => return Err(format!("render: animation '{}' needs a whole number of frames, at least 1, not {}", name, f[1].show())),
        };
        let fps = match f.get(2) {
            None => None,
            Some(x) => match x.num() {
                Some(r) if (0.1..=120.0).contains(&r) => Some(r),
                _ => return Err(format!("render: animation '{}' has fps {}; it must be from 0.1 to 120", name, x.show())),
            },
        };
        out.push(crate::scene::Anim { name, frames: n, fps });
    }
    Ok(out)
}

/// The numbers of a call like min(a, b, c) or min([a, b, c]).
fn varnums(a: &mut Args) -> Result<Vec<f64>, String> {
    let vals: Vec<Value> = if a.npos() == 1 {
        match a.req(Some(0), "xs")? {
            Value::List(l) => l.to_vec(),
            v => vec![v],
        }
    } else {
        let n = a.npos();
        let mut v = Vec::new();
        for i in 0..n {
            v.push(a.req(Some(i), "x")?);
        }
        v
    };
    vals.iter().map(|v| v.num().ok_or_else(|| format!("{}: expects numbers, got a {}", a.f, v.kind()))).collect()
}

fn lerp_values(a: &Value, b: &Value, t: f64) -> Result<Value, String> {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => Ok(Value::Num(x + (y - x) * t)),
        (Value::List(x), Value::List(y)) if x.len() == y.len() => {
            Ok(Value::list(x.iter().zip(y.iter()).map(|(p, q)| lerp_values(p, q, t)).collect::<Result<Vec<_>, _>>()?))
        }
        _ => Err(format!("lerp: cannot blend a {} and a {}", a.kind(), b.kind())),
    }
}

fn color_value(c: Rgba) -> Value {
    if c.a >= 1.0 {
        Value::Str(c.hex().into())
    } else {
        Value::list(vec![Value::Num(c.r), Value::Num(c.g), Value::Num(c.b), Value::Num(c.a)])
    }
}

/// Transforms a point or a list of points.
fn map_points(v: &Value, f: &dyn Fn(V2) -> V2) -> Option<Value> {
    if let Some(p) = v.as_point() {
        return Some(Value::point(f(p)));
    }
    if let Value::List(l) = v {
        let out: Option<Vec<Value>> = l.iter().map(|x| map_points(x, f)).collect();
        return out.map(Value::list);
    }
    None
}

/// Colour stops from gradient arguments: colours spread evenly, or (position, colour) pairs.
fn stops(a: &mut Args) -> Result<Vec<(f64, Rgba)>, String> {
    let mut vals: Vec<Value> = Vec::new();
    if let Some(v) = a.get(None, "stops")? {
        match v {
            Value::List(l) => vals.extend(l.iter().cloned()),
            v => return Err(format!("{}: stops must be a list, not a {}", a.f, v.kind())),
        }
    }
    let n = a.npos();
    for i in 0..n {
        let v = a.req(Some(i), "color")?;
        // A single list of colours or stops.
        if n == 1 {
            if let Value::List(l) = &v {
                if l.len() >= 2 && to_color(&v).is_err() {
                    vals.extend(l.iter().cloned());
                    continue;
                }
            }
        }
        vals.push(v);
    }
    if vals.len() < 2 {
        return Err(format!("{}: needs at least two colours", a.f));
    }
    let mut out = Vec::new();
    let k = vals.len();
    for (i, v) in vals.iter().enumerate() {
        let even = i as f64 / (k - 1) as f64;
        // (pos, colour) pair: two items, the second not a number.
        if let Value::List(l) = v {
            if l.len() == 2 && l[0].num().is_some() && l[1].num().is_none() {
                let p = l[0].num().unwrap_or(even);
                out.push((p, to_color(&l[1]).map_err(|e| format!("{}: {}", a.f, e))?));
                continue;
            }
        }
        out.push((even, to_color(v).map_err(|e| format!("{}: {}", a.f, e))?));
    }
    // Positions must not go backwards.
    for i in 1..out.len() {
        if out[i].0 < out[i - 1].0 {
            out[i].0 = out[i - 1].0;
        }
    }
    Ok(out)
}

fn space(a: &mut Args) -> Result<Space, String> {
    Ok(match a.word(None, "space", &["srgb", "oklab"], "srgb")?.as_str() {
        "oklab" => Space::Oklab,
        _ => Space::Srgb,
    })
}

/// A gradient: positions are fractions of the part's box unless `units="canvas"`.
fn gradient(a: &mut Args, which: &str) -> Result<Value, String> {
    let st = stops(a)?;
    let sp = space(a)?;
    let canvas = a.word(None, "units", &["box", "canvas"], "box")? == "canvas";
    let kind = match which {
        "linear" => {
            let from = a.point(None, "from")?;
            let to = a.point(None, "to")?;
            let ang = a.num(None, "angle")?;
            match (from, to) {
                (Some(p0), Some(p1)) => {
                    if ang.is_some() {
                        return Err("linear: give angle= or from= and to=, not both".into());
                    }
                    PaintKind::Linear { stops: st, p0, p1 }
                }
                (None, None) => {
                    // Along `angle` across the box, reaching its corners (as CSS does): resolved
                    // against the box when applied; here in unit-box terms centred at (0.5, 0.5).
                    let ang = ang.unwrap_or(90.0);
                    let d = v2(1.0, 0.0).rot(ang);
                    PaintKind::Linear { stops: st, p0: v2(0.5, 0.5) - d * 0.5, p1: v2(0.5, 0.5) + d * 0.5 }
                }
                _ => return Err("linear: give both from= and to=".into()),
            }
        }
        "radial" => {
            let c = a.point(None, "center")?.unwrap_or(v2(0.5, 0.5));
            let r = a.num(None, "r")?.unwrap_or(0.5);
            PaintKind::Radial { stops: st, c, r }
        }
        _ => {
            let c = a.point(None, "center")?.unwrap_or(v2(0.5, 0.5));
            let angle = a.num_or(None, "angle", -90.0)?;
            PaintKind::Conic { stops: st, c, angle }
        }
    };
    Ok(Value::Paint(Rc::new(Paint { kind, inv: Affine::ID, space: sp, relative: !canvas })))
}

/// Curated palettes, five colours each, dark to light or in harmony order.
pub const PALETTES: &[(&str, [&str; 5])] = &[
    ("sunset", ["#2d1b4e", "#7b2d5b", "#d1495b", "#f08a4b", "#ffd166"]),
    ("ocean", ["#03256c", "#2541b2", "#1768ac", "#06bee1", "#bdeeff"]),
    ("forest", ["#1b2d1f", "#2f5233", "#4f7942", "#94b447", "#d9e4a3"]),
    ("pastel", ["#ffadad", "#ffd6a5", "#fdffb6", "#caffbf", "#a0c4ff"]),
    ("neon", ["#0b0221", "#ff2a6d", "#05d9e8", "#d1f7ff", "#f9f871"]),
    ("earth", ["#3e2c23", "#7f5539", "#b08968", "#ddb892", "#ede0d4"]),
    ("candy", ["#ff595e", "#ffca3a", "#8ac926", "#1982c4", "#6a4c93"]),
    ("retro", ["#264653", "#2a9d8f", "#e9c46a", "#f4a261", "#e76f51"]),
    ("nordic", ["#2e3440", "#4c566a", "#88c0d0", "#d8dee9", "#eceff4"]),
    ("autumn", ["#5f0f40", "#9a031e", "#e36414", "#fb8b24", "#f2cc8f"]),
    ("midnight", ["#0d1b2a", "#1b263b", "#415a77", "#778da9", "#e0e1dd"]),
    ("mono", ["#111111", "#444444", "#888888", "#cccccc", "#f5f5f5"]),
    ("spring", ["#386641", "#6a994e", "#a7c957", "#f2e8cf", "#bc4749"]),
    ("desert", ["#5c3c1e", "#a0522d", "#d9a066", "#edc9a0", "#fff1d6"]),
];

/// A named palette's colours: the curated ones, then the pixel-art ones.
fn named_palette(n: &str) -> Option<Vec<&'static str>> {
    PALETTES
        .iter()
        .find(|(k, _)| *k == n)
        .map(|(_, cs)| cs.to_vec())
        .or_else(|| crate::render::pixel::PIXEL_PALETTES.iter().find(|(k, _)| *k == n).map(|(_, cs)| cs.to_vec()))
}

fn palette_names() -> Vec<&'static str> {
    PALETTES.iter().map(|(k, _)| *k).chain(crate::render::pixel::PIXEL_PALETTES.iter().map(|(k, _)| *k)).collect()
}

/// render(palette=): colours, a palette's name, or how many colours to choose from the picture.
fn pixel_palette(v: &Value) -> Result<crate::scene::PixelPalette, String> {
    use crate::render::pixel::MAX_COLORS;
    use crate::scene::PixelPalette;
    let shape = || format!("render: palette= is a list of colours, a palette name ({}) or a number of colours from 2 to {} to choose from the picture, not {}", palette_names().join(" "), MAX_COLORS, v.show().chars().take(40).collect::<String>());
    match v {
        Value::Str(s) => {
            if let Some(cs) = named_palette(s) {
                return Ok(PixelPalette::Colors(cs.iter().filter_map(|c| color::parse(c)).collect()));
            }
            let names = palette_names();
            let hint = super::value::closest(s, names.iter().copied()).map(|h| format!("; did you mean \"{}\"?", h)).unwrap_or_default();
            Err(format!("render: no palette \"{}\"{} (have: {})", s, hint, names.join(" ")))
        }
        Value::List(l) => {
            if !(2..=MAX_COLORS).contains(&l.len()) {
                return Err(format!("render: palette= needs from 2 to {} colours, not {}", MAX_COLORS, l.len()));
            }
            let cs = l.iter().map(|c| to_color(c).map_err(|e| format!("render: palette=: {}", e))).collect::<Result<Vec<_>, _>>()?;
            Ok(PixelPalette::Colors(cs))
        }
        Value::Num(n) if *n == n.trunc() && (2.0..=MAX_COLORS as f64).contains(n) => Ok(PixelPalette::Count(*n as usize)),
        _ => Err(shape()),
    }
}

pub fn call(it: &mut Interp, name: &str, a: &mut Args) -> Option<Result<Value, String>> {
    Some(match name {
        "sqrt" => num1(a, f64::sqrt),
        "sin" => num1(a, f64::sin),
        "cos" => num1(a, f64::cos),
        "tan" => num1(a, f64::tan),
        "asin" => num1(a, f64::asin),
        "acos" => num1(a, f64::acos),
        "atan" => num1(a, f64::atan),
        "exp" => num1(a, f64::exp),
        "abs" => num1(a, f64::abs),
        "floor" => num1(a, f64::floor),
        "ceil" => num1(a, f64::ceil),
        "sign" => num1(a, |x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }),
        "radians" => num1(a, f64::to_radians),
        "degrees" => num1(a, f64::to_degrees),
        "ease" => num1(a, |x| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        }),
        "atan2" => (|| Ok(Value::Num(a.req_num(Some(0), "y")?.atan2(a.req_num(Some(1), "x")?))))(),
        "hypot" => (|| Ok(Value::Num(a.req_num(Some(0), "x")?.hypot(a.req_num(Some(1), "y")?))))(),
        "pow" => (|| {
            let (x, y) = (a.req_num(Some(0), "x")?, a.req_num(Some(1), "y")?);
            let r = x.powf(y);
            if r.is_nan() {
                Err(format!("pow({}, {}) is not a real number", fmt_num(x), fmt_num(y)))
            } else {
                Ok(Value::Num(r))
            }
        })(),
        "log" => (|| {
            let x = a.req_num(Some(0), "x")?;
            if x <= 0.0 {
                return Err(format!("log({}): needs a number above 0", fmt_num(x)));
            }
            Ok(Value::Num(match a.num(Some(1), "base")? {
                Some(b) => x.ln() / b.ln(),
                None => x.ln(),
            }))
        })(),
        "round" if matches!(a.pos.first(), Some(Value::Part(_))) => return partops::call(it, name, a),
        "round" => (|| {
            let x = a.req_num(Some(0), "x")?;
            let nd = a.num_or(Some(1), "digits", 0.0)?;
            let k = 10f64.powi(nd as i32);
            Ok(Value::Num((x * k).round() / k))
        })(),
        "int" => (|| match a.req(Some(0), "x")? {
            Value::Str(s) => s.trim().parse::<f64>().map(|x| Value::Num(x.trunc())).map_err(|_| format!("int: cannot read \"{}\" as a number", s)),
            v => v.num().map(|x| Value::Num(x.trunc())).ok_or_else(|| format!("int: needs a number, not a {}", v.kind())),
        })(),
        "float" => (|| match a.req(Some(0), "x")? {
            Value::Str(s) => s.trim().parse::<f64>().map(Value::Num).map_err(|_| format!("float: cannot read \"{}\" as a number", s)),
            v => v.num().map(Value::Num).ok_or_else(|| format!("float: needs a number, not a {}", v.kind())),
        })(),
        "str" => (|| Ok(Value::Str(a.req(Some(0), "x")?.show().into())))(),
        "clamp" => (|| {
            let x = a.req_num(Some(0), "x")?;
            let lo = a.req_num(Some(1), "lo")?;
            let hi = a.req_num(Some(2), "hi")?;
            Ok(Value::Num(x.max(lo).min(hi)))
        })(),
        "smoothstep" => (|| {
            let e0 = a.req_num(Some(0), "e0")?;
            let e1 = a.req_num(Some(1), "e1")?;
            let x = a.req_num(Some(2), "x")?;
            let t = if e1 != e0 { ((x - e0) / (e1 - e0)).clamp(0.0, 1.0) } else { 0.0 };
            Ok(Value::Num(t * t * (3.0 - 2.0 * t)))
        })(),
        "lerp" => (|| {
            let x = a.req(Some(0), "a")?;
            let y = a.req(Some(1), "b")?;
            let t = a.req_num(Some(2), "t")?;
            lerp_values(&x, &y, t)
        })(),
        "min" | "max" => (|| {
            let xs = varnums(a)?;
            if xs.is_empty() {
                return Err(format!("{} of nothing", a.f));
            }
            let f = if name == "min" { f64::min } else { f64::max };
            Ok(Value::Num(xs.iter().copied().fold(if name == "min" { f64::INFINITY } else { f64::NEG_INFINITY }, f)))
        })(),
        "sum" => (|| {
            let l = list_arg(a, 0, "xs")?;
            let mut s = 0.0;
            for v in l.iter() {
                s += v.num().ok_or_else(|| format!("sum: needs numbers, got a {}", v.kind()))?;
            }
            Ok(Value::Num(s))
        })(),
        "len" => (|| match a.req(Some(0), "x")? {
            Value::List(l) => Ok(Value::Num(l.len() as f64)),
            Value::Str(s) => Ok(Value::Num(s.chars().count() as f64)),
            v => Err(format!("len: needs a list or a string, not a {}", v.kind())),
        })(),
        "range" => (|| {
            let x = a.req_num(Some(0), "start")?;
            let (start, stop) = match a.num(Some(1), "stop")? {
                Some(y) => (x, y),
                None => (0.0, x),
            };
            let step = a.num_or(Some(2), "step", 1.0)?;
            if step == 0.0 {
                return Err("range: step cannot be 0".into());
            }
            let n = ((stop - start) / step).ceil().max(0.0);
            if n > MAX_LIST as f64 {
                return Err(format!("range: {} items is too many (at most {})", fmt_num(n), MAX_LIST));
            }
            Ok(Value::list((0..n as usize).map(|i| Value::Num(start + step * i as f64)).collect()))
        })(),
        "linspace" => (|| {
            let x = a.req_num(Some(0), "start")?;
            let y = a.req_num(Some(1), "stop")?;
            let n = a.req_num(Some(2), "n")?;
            if !(0.0..=MAX_LIST as f64).contains(&n) || n != n.trunc() {
                return Err(format!("linspace: n must be a whole number from 0 to {}", MAX_LIST));
            }
            let n = n as usize;
            Ok(Value::list((0..n).map(|i| Value::Num(if n == 1 { x } else { x + (y - x) * i as f64 / (n - 1) as f64 })).collect()))
        })(),
        "zip" => (|| {
            let n = a.npos();
            let mut lists = Vec::new();
            for i in 0..n {
                lists.push(list_arg(a, i, "xs")?);
            }
            let m = lists.iter().map(|l| l.len()).min().unwrap_or(0);
            Ok(Value::list((0..m).map(|k| Value::list(lists.iter().map(|l| l[k].clone()).collect())).collect()))
        })(),
        "enumerate" => (|| {
            let l = list_arg(a, 0, "xs")?;
            Ok(Value::list(l.iter().enumerate().map(|(i, v)| Value::list(vec![Value::Num(i as f64), v.clone()])).collect()))
        })(),
        "reversed" => (|| {
            let mut l = list_arg(a, 0, "xs")?.to_vec();
            l.reverse();
            Ok(Value::list(l))
        })(),
        "sorted" => (|| {
            let l = list_arg(a, 0, "xs")?;
            let mut nums: Vec<f64> = l.iter().map(|v| v.num().ok_or_else(|| "sorted: needs numbers".to_string())).collect::<Result<_, _>>()?;
            nums.sort_by(|x, y| x.total_cmp(y));
            Ok(Value::list(nums.into_iter().map(Value::Num).collect()))
        })(),
        "any" | "all" => (|| {
            let l = list_arg(a, 0, "xs")?;
            Ok(Value::Bool(if name == "any" { l.iter().any(|v| v.truthy()) } else { l.iter().all(|v| v.truthy()) }))
        })(),
        "rand" => (|| {
            let i = a.req_num(Some(0), "i")?;
            let seed = a.num_or(None, "seed", 0.0)?;
            let lo = a.num_or(None, "lo", 0.0)?;
            let hi = a.num_or(None, "hi", 1.0)?;
            Ok(Value::Num(lo + (hi - lo) * noise::rand(i, seed)))
        })(),
        "noise" => (|| {
            let x = a.req_num(Some(0), "x")?;
            let y = a.num_or(Some(1), "y", 0.0)?;
            let seed = a.num_or(None, "seed", 0.0)?;
            let oct = a.num_or(None, "octaves", 3.0)?.clamp(1.0, 8.0) as u32;
            Ok(Value::Num(noise::fbm(x, y, (seed * 1000.0) as i64 as u64, oct) * 2.0))
        })(),
        "print" => {
            let n = a.npos();
            let mut parts = Vec::new();
            for i in 0..n {
                match a.req(Some(i), "x") {
                    Ok(v) => parts.push(v.show()),
                    Err(e) => return Some(Err(e)),
                }
            }
            let line = format!("line {}: {}", it.line, parts.join(" "));
            it.scene.log.push(line);
            Ok(Value::Nothing)
        }

        // Points and curves.
        "polar" => (|| {
            let r = a.req_num(Some(0), "r")?;
            let deg = a.req_num(Some(1), "deg")?;
            let c = a.point(Some(2), "c")?.unwrap_or(v2(0.0, 0.0));
            Ok(Value::point(c + v2(r, 0.0).rot(deg)))
        })(),
        "dist" => (|| {
            let p = a.point(Some(0), "a")?.ok_or("dist: missing argument 'a'")?;
            let q = a.point(Some(1), "b")?.ok_or("dist: missing argument 'b'")?;
            Ok(Value::Num(p.dist(q)))
        })(),
        "angle" => (|| {
            let p = a.point(Some(0), "a")?.ok_or("angle: missing argument 'a'")?;
            let q = a.point(Some(1), "b")?.ok_or("angle: missing argument 'b'")?;
            let d = q - p;
            Ok(Value::Num(d.y.atan2(d.x).to_degrees()))
        })(),
        "mid" => (|| {
            let p = a.point(Some(0), "a")?.ok_or("mid: missing argument 'a'")?;
            let q = a.point(Some(1), "b")?.ok_or("mid: missing argument 'b'")?;
            let t = a.num_or(Some(2), "t", 0.5)?;
            Ok(Value::point(p.lerp(q, t)))
        })(),
        "shift" => (|| {
            let v = a.req(Some(0), "p")?;
            let dx = a.req_num(Some(1), "dx")?;
            let dy = a.num_or(Some(2), "dy", 0.0)?;
            map_points(&v, &|p| p + v2(dx, dy)).ok_or_else(|| "shift: needs a point or a list of points".to_string())
        })(),
        "rotate" => (|| {
            let v = a.req(Some(0), "p")?;
            let deg = a.req_num(Some(1), "deg")?;
            let c = a.point(Some(2), "c")?.unwrap_or(v2(0.0, 0.0));
            map_points(&v, &|p| c + (p - c).rot(deg)).ok_or_else(|| "rotate: needs a point or a list of points".to_string())
        })(),
        "spline" => (|| {
            let v = a.req(Some(0), "pts")?;
            let (pts, corners) = partops::corner_points("spline", &v)?.ok_or_else(|| format!("spline: pts must be a list of points [(x, y), ...], not {}", v.show().chars().take(40).collect::<String>()))?;
            let n = a.num_or(Some(1), "n", 8.0)?.clamp(1.0, 256.0) as usize;
            let closed = a.bool_or(None, "closed", false)?;
            Ok(Value::points(&curve::spline_corners(&pts, &corners, n, closed)))
        })(),
        "bezier" => (|| {
            let pts = a.points(Some(0), "pts")?.ok_or("bezier: missing argument 'pts'")?;
            let n = a.num_or(Some(1), "segs", 24.0)?.clamp(1.0, 4096.0) as usize;
            Ok(Value::points(&curve::bezier(&pts, n)))
        })(),
        "resample" => (|| {
            let pts = a.points(Some(0), "pts")?.ok_or("resample: missing argument 'pts'")?;
            let n = a.num_or(Some(1), "n", 24.0)?.clamp(1.0, 100_000.0) as usize;
            let closed = a.bool_or(None, "closed", false)?;
            Ok(Value::points(&curve::resample(&pts, n, closed)))
        })(),
        "arc_pts" => (|| {
            let r = a.req_num(Some(0), "r")?;
            let a0 = a.req_num(Some(1), "start")?;
            let a1 = a.req_num(Some(2), "end")?;
            let n = a.num_or(None, "n", 16.0)?.clamp(1.0, 4096.0) as usize;
            let c = a.point(None, "c")?.unwrap_or(v2(0.0, 0.0));
            Ok(Value::points(&(0..=n).map(|i| c + v2(r, 0.0).rot(a0 + (a1 - a0) * i as f64 / n as f64)).collect::<Vec<_>>()))
        })(),
        "circle_pts" => (|| {
            let n = a.req_num(Some(0), "n")?.clamp(1.0, 100_000.0) as usize;
            let r = a.req_num(Some(1), "r")?;
            let c = a.point(None, "c")?.unwrap_or(v2(0.0, 0.0));
            let start = a.num_or(None, "start", -90.0)?;
            Ok(Value::points(&(0..n).map(|i| c + v2(r, 0.0).rot(start + 360.0 * i as f64 / n as f64)).collect::<Vec<_>>()))
        })(),

        // Colours.
        "rgb" => (|| {
            let r = a.req_num(Some(0), "r")?;
            let g = a.req_num(Some(1), "g")?;
            let b = a.req_num(Some(2), "b")?;
            let al = a.num_or(Some(3), "a", 1.0)?;
            for x in [r, g, b] {
                if !(0.0..=255.0).contains(&x) {
                    return Err(format!("rgb: components go from 0 to 255, not {}", fmt_num(x)));
                }
            }
            Ok(color_value(color::rgba(r / 255.0, g / 255.0, b / 255.0, al.clamp(0.0, 1.0))))
        })(),
        "hsl" => (|| {
            let h = a.req_num(Some(0), "h")?;
            let mut s = a.req_num(Some(1), "s")?;
            let mut l = a.req_num(Some(2), "l")?;
            if s > 1.0 || l > 1.0 {
                s /= 100.0;
                l /= 100.0;
            }
            let al = a.num_or(Some(3), "a", 1.0)?;
            Ok(color_value(Rgba::from_hsl(h, s, l, al)))
        })(),
        "gray" => (|| {
            let l = a.req_num(Some(0), "level")?.clamp(0.0, 1.0);
            Ok(color_value(color::rgba(l, l, l, 1.0)))
        })(),
        "mix" => (|| {
            let c1 = to_color(&a.req(Some(0), "a")?)?;
            let c2 = to_color(&a.req(Some(1), "b")?)?;
            let t = a.num_or(Some(2), "t", 0.5)?;
            let sp = a.word(None, "space", &["oklab", "srgb"], "oklab")?;
            Ok(color_value(if sp == "oklab" { c1.mix_oklab(c2, t) } else { c1.lerp(c2, t) }))
        })(),
        "lighten" | "darken" | "saturate" => (|| {
            let c = to_color(&a.req(Some(0), "color")?)?;
            let k = a.num_or(Some(1), "amount", 0.1)?;
            let (h, s, l) = c.to_hsl();
            Ok(color_value(match name {
                "lighten" => Rgba::from_hsl(h, s, l + k, c.a),
                "darken" => Rgba::from_hsl(h, s, l - k, c.a),
                _ => Rgba::from_hsl(h, s + k, l, c.a),
            }))
        })(),
        "hue" => (|| {
            let c = to_color(&a.req(Some(0), "color")?)?;
            let d = a.req_num(Some(1), "deg")?;
            let (h, s, l) = c.to_hsl();
            Ok(color_value(Rgba::from_hsl(h + d, s, l, c.a)))
        })(),
        "alpha" => (|| {
            let c = to_color(&a.req(Some(0), "color")?)?;
            let al = a.req_num(Some(1), "a")?.clamp(0.0, 1.0);
            Ok(color_value(c.with_alpha(al)))
        })(),
        "palette" => (|| {
            let n = a.str_opt(Some(0), "name")?.ok_or("palette: missing argument 'name'")?;
            match named_palette(&n) {
                Some(cs) => Ok(Value::list(cs.iter().map(|c| Value::Str((*c).into())).collect())),
                None => Err(format!("palette: no palette \"{}\" (have: {})", n, palette_names().join(" "))),
            }
        })(),
        "linear" | "radial" | "conic" => gradient(a, name),

        // Scene.
        "canvas" => (|| {
            let w = a.req_num(Some(0), "w")?;
            let h = a.num(Some(1), "h")?.unwrap_or(w);
            if !(w >= 1.0 && h >= 1.0 && w <= 16384.0 && h <= 16384.0) {
                return Err("canvas: width and height must be from 1 to 16384".into());
            }
            it.scene.settings.width = w;
            it.scene.settings.height = h;
            it.scene.settings.canvas_set = true;
            it.set_global("W", Value::Num(w));
            it.set_global("H", Value::Num(h));
            if let Some(bg) = a.get_any(None, &["bg", "background"])? {
                it.scene.settings.background = Some(resolve_bg(&bg, w, h)?);
            }
            if let Some(s) = a.num(None, "scale")? {
                if !(s > 0.0 && s <= 16.0) {
                    return Err("canvas: scale must be above 0 and at most 16".into());
                }
                it.scene.settings.scale = s;
            }
            Ok(Value::Nothing)
        })(),
        "background" => (|| {
            let bg = a.req(Some(0), "paint")?;
            let (w, h) = (it.scene.settings.width, it.scene.settings.height);
            it.scene.settings.background = Some(resolve_bg(&bg, w, h)?);
            Ok(Value::Nothing)
        })(),
        "light" => (|| {
            let kind = a.word(Some(0), "kind", &["point", "spot", "sun"], "point")?;
            let color = match a.get(None, "color")? {
                Some(v) => to_color(&v)?,
                None => color::WHITE,
            };
            let power = a.num_or(None, "power", 1.0)?;
            let radius = a.num_or(None, "radius", 250.0)?.max(1e-6);
            let size = a.num_or(None, "size", 12.0)?.max(0.0);
            let halo = a.num_or(None, "halo", 0.0)?.max(0.0);
            let shadow = a.num_or(None, "shadow", 0.8)?.clamp(0.0, 1.0);
            let fade = a.num(None, "fade")?.map(|f| f.max(0.0));
            let dir = a.num_or(None, "dir", 90.0)?;
            let angle = a.num_or(None, "angle", 50.0)?.clamp(1.0, 359.0);
            let lk = match kind.as_str() {
                "spot" => LightKind::Spot { dir, angle },
                "sun" => LightKind::Sun { dir },
                _ => LightKind::Point,
            };
            let at = match a.get(None, "at")? {
                None => vec![v2(it.scene.settings.width / 2.0, 0.0)],
                Some(v) => match (v.as_point(), v.as_points()) {
                    (Some(p), _) => vec![p],
                    (None, Some(ps)) => ps,
                    _ => return Err("light: at= must be a point (x, y) or a list of points".into()),
                },
            };
            for p in at {
                it.scene.lights.push(Light { kind: lk, pos: p, color, power, radius, size, halo, shadow, fade: fade.unwrap_or(if matches!(lk, LightKind::Sun { .. }) { 0.0 } else { radius }) });
            }
            Ok(Value::Nothing)
        })(),
        "ambient" => (|| {
            let lvl = a.req_num(Some(0), "level")?.max(0.0);
            it.scene.settings.ambient_level = lvl;
            if let Some(c) = a.get(None, "color")? {
                it.scene.settings.ambient = to_color(&c)?;
            }
            Ok(Value::Nothing)
        })(),
        "render" => (|| {
            let s = &mut it.scene.settings;
            if let Some(x) = a.num(None, "scale")? {
                if !(x > 0.0 && x <= 16.0) {
                    return Err("render: scale must be above 0 and at most 16".into());
                }
                s.scale = x;
            }
            if let Some(f) = a.num(None, "frames")? {
                if !(1.0..=10_000.0).contains(&f) || f != f.trunc() {
                    return Err(format!("render: frames must be a whole number from 1 to 10000, not {}", fmt_num(f)));
                }
                s.frames = f as usize;
            }
            if let Some(f) = a.num(None, "fps")? {
                if !(0.1..=120.0).contains(&f) {
                    return Err("render: fps must be from 0.1 to 120".into());
                }
                s.fps = f;
            }
            s.vignette = a.num_or(None, "vignette", s.vignette)?.clamp(0.0, 1.0);
            s.grain = a.num_or(None, "grain", s.grain)?.clamp(0.0, 1.0);
            s.seed = a.num_or(None, "seed", s.seed as f64)?.max(0.0) as u64;
            s.transparent = a.bool_or(None, "transparent", s.transparent)?;
            s.threads = a.num_or(None, "threads", s.threads as f64)?.clamp(0.0, 256.0) as usize;
            match a.get(None, "sheet")? {
                None => {}
                Some(Value::Bool(b)) => s.sheet = if b { Some(0) } else { None },
                Some(v) => match v.num() {
                    Some(c) if c >= 1.0 && c <= 1000.0 && c == c.trunc() => s.sheet = Some(c as usize),
                    _ => return Err(format!("render: sheet= is true, false or a column count from 1 to 1000, not {}", v.show())),
                },
            }
            match a.get(None, "pixel")? {
                None => {}
                Some(Value::Bool(b)) => s.pixel = if b { Some(1.0) } else { None },
                Some(v) => match v.num() {
                    Some(n) if (0.1..=4096.0).contains(&n) => s.pixel = Some(n),
                    _ => return Err(format!("render: pixel= is true (one art pixel per canvas unit), false, or the size of one art pixel in canvas units from 0.1 to 4096, not {}", v.show())),
                },
            }
            if let Some(v) = a.get(None, "palette")? {
                s.palette = Some(pixel_palette(&v)?);
            }
            s.dither = a.bool_or(None, "dither", s.dither)?;
            if let Some(x) = a.num(None, "fade")? {
                if !(0.0..=10.0).contains(&x) {
                    return Err("render: fade must be from 0 to 10 seconds".into());
                }
                s.fade = x;
            }
            match a.get(None, "audio")? {
                None => {}
                Some(Value::Str(f)) => s.audio = Some(f.to_string()),
                Some(v) => return Err(format!("render: audio= is the name of a sound file, not {}", v.show())),
            }
            if (s.palette.is_some() || s.dither) && s.pixel.is_none() {
                return Err("render: palette= and dither= are for pixel art: add pixel=true".into());
            }
            if let Some(v) = a.get(None, "anims")? {
                s.anims = parse_anims(&v)?;
                let total: usize = s.anims.iter().map(|x| x.frames).sum();
                if total > 10_000 {
                    return Err(format!("render: the anims add up to {} frames; at most 10000", total));
                }
                if let Some(f) = a.num(None, "frames")? {
                    if f as usize != total {
                        return Err(format!("render: frames={} but the anims add up to {}; leave frames= out, the anims set it", fmt_num(f), total));
                    }
                }
                s.frames = total;
                // The first pass runs before the animations are known: from here on it sees frame 0
                // of the first one, as the real frame 0 will.
                if it.opts.anim.is_empty() {
                    let (name, n, fps) = (s.anims[0].name.clone(), s.anims[0].frames, s.anims[0].fps.unwrap_or(s.fps));
                    it.set_global("anim", Value::Str(name.as_str().into()));
                    it.set_global("frames", Value::Num(n as f64));
                    it.set_global("fps", Value::Num(fps));
                }
            }
            Ok(Value::Nothing)
        })(),

        // Queries.
        "area" | "width" | "height" | "left" | "right" | "top" | "bottom" | "bbox" | "center" | "pieces" | "holes" => (|| {
            let p = part_arg(a)?;
            let b = p.region.bbox();
            let empty = b.is_empty();
            if empty && name != "area" && name != "pieces" && name != "holes" {
                return Err(format!("{}: the part is empty", name));
            }
            Ok(match name {
                "area" => Value::Num(p.region.area()),
                "width" => Value::Num(b.w()),
                "height" => Value::Num(b.h()),
                "left" => Value::Num(b.min.x),
                "right" => Value::Num(b.max.x),
                "top" => Value::Num(b.min.y),
                "bottom" => Value::Num(b.max.y),
                "bbox" => Value::list(vec![Value::point(b.min), Value::point(b.max)]),
                "center" => Value::point(b.center()),
                "pieces" => Value::Num(measure::pieces_and_holes(&p.region).0 as f64),
                _ => Value::Num(measure::pieces_and_holes(&p.region).1 as f64),
            })
        })(),
        "gap" => (|| {
            let p = part_arg(a)?;
            let q = match a.req(Some(1), "other")? {
                Value::Part(q) => q,
                v => return Err(format!("gap: other must be a part, not a {}", v.kind())),
            };
            if !p.region.intersection(&q.region).is_empty() {
                return Ok(Value::Num(0.0));
            }
            let lim = p.region.bbox().union(&q.region.bbox()).w().max(1.0) * 4.0;
            Ok(Value::Num(measure::boundary_gap(&p.region, &q.region, lim).unwrap_or(lim)))
        })(),
        "contains" => (|| {
            let p = part_arg(a)?;
            let q = a.point(Some(1), "p")?.ok_or("contains: missing argument 'p'")?;
            Ok(Value::Bool(p.region.contains(q)))
        })(),
        _ => return partops::call(it, name, a),
    })
}

fn part_arg(a: &mut Args) -> Result<Rc<Part>, String> {
    match a.req(Some(0), "part")? {
        Value::Part(p) => Ok(p),
        v => Err(format!("{}: needs a part, not a {}", a.f, v.kind())),
    }
}

/// A background paint, with box-relative positions taken against the whole canvas.
fn resolve_bg(v: &Value, w: f64, h: f64) -> Result<Paint, String> {
    let mut p = to_paint(v)?;
    let b = crate::geom::Rect { min: v2(0.0, 0.0), max: v2(w, h) };
    partops::resolve_relative(&mut p, &b);
    Ok(p)
}
