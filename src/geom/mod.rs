//! 2D geometry: points, regions (filled areas bounded by closed contours), and the operations on
//! them. A `Region` is always kept *clean* after any boolean: its contours do not cross, solid
//! contours have positive signed area and holes negative, so the nonzero and even-odd fill rules
//! agree on it and its area is the plain sum of signed contour areas.

pub mod curve;
pub mod measure;
pub mod overlay;
pub mod pencil;
pub mod shapes;
pub mod stroke;
pub mod warp;

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 0.0 {
            v2(self.x / l, self.y / l)
        } else {
            v2(0.0, 0.0)
        }
    }
    /// The left-hand normal in y-up terms: (-y, x).
    pub fn perp(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn lerp(self, o: V2, t: f64) -> V2 {
        v2(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
    pub fn dist(self, o: V2) -> f64 {
        (self - o).len()
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    /// Rotates by `deg` degrees; positive turns +x toward +y (clockwise on a y-down screen).
    pub fn rot(self, deg: f64) -> V2 {
        let (s, c) = deg.to_radians().sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, s: f64) -> V2 {
        v2(self.x * s, self.y * s)
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

/// A 2D affine map: x' = a*x + c*y + e, y' = b*x + d*y + f (the SVG matrix order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    pub const ID: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    pub fn translate(x: f64, y: f64) -> Affine {
        Affine { e: x, f: y, ..Affine::ID }
    }
    pub fn scale(sx: f64, sy: f64) -> Affine {
        Affine { a: sx, d: sy, ..Affine::ID }
    }
    pub fn rotate(deg: f64) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        Affine { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    pub fn skew(ax: f64, ay: f64) -> Affine {
        Affine { a: 1.0, b: ay.to_radians().tan(), c: ax.to_radians().tan(), d: 1.0, e: 0.0, f: 0.0 }
    }
    /// `self` after `o`: apply `o` first, then `self`.
    pub fn after(self, o: Affine) -> Affine {
        Affine {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    /// The same map about `p` instead of the origin.
    pub fn about(self, p: V2) -> Affine {
        Affine::translate(p.x, p.y).after(self).after(Affine::translate(-p.x, -p.y))
    }
    pub fn apply(&self, p: V2) -> V2 {
        v2(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }
    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }
    /// The largest stretch the map applies to any direction.
    pub fn max_scale(&self) -> f64 {
        let p = self.a * self.a + self.b * self.b;
        let q = self.c * self.c + self.d * self.d;
        let r = self.a * self.c + self.b * self.d;
        let m = (p + q) / 2.0;
        let s = (((p - q) / 2.0).powi(2) + r * r).sqrt();
        (m + s).max(0.0).sqrt()
    }
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.det();
        if det.abs() < 1e-300 || !det.is_finite() {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: V2,
    pub max: V2,
}

impl Rect {
    pub const EMPTY: Rect = Rect { min: V2 { x: f64::INFINITY, y: f64::INFINITY }, max: V2 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY } };
    pub fn is_empty(&self) -> bool {
        !(self.min.x <= self.max.x && self.min.y <= self.max.y)
    }
    pub fn add(&mut self, p: V2) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let mut r = *self;
        if !o.is_empty() {
            r.add(o.min);
            r.add(o.max);
        }
        r
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        Rect {
            min: v2(self.min.x.max(o.min.x), self.min.y.max(o.min.y)),
            max: v2(self.max.x.min(o.max.x), self.max.y.min(o.max.y)),
        }
    }
    pub fn w(&self) -> f64 {
        self.max.x - self.min.x
    }
    pub fn h(&self) -> f64 {
        self.max.y - self.min.y
    }
    pub fn center(&self) -> V2 {
        self.min.lerp(self.max, 0.5)
    }
    pub fn area(&self) -> f64 {
        if self.is_empty() {
            0.0
        } else {
            self.w() * self.h()
        }
    }
    pub fn grow(&self, d: f64) -> Rect {
        Rect { min: v2(self.min.x - d, self.min.y - d), max: v2(self.max.x + d, self.max.y + d) }
    }
    /// The gap between two boxes (0 when they overlap or touch).
    pub fn gap(&self, o: &Rect) -> f64 {
        let dx = (o.min.x - self.max.x).max(self.min.x - o.max.x).max(0.0);
        let dy = (o.min.y - self.max.y).max(self.min.y - o.max.y).max(0.0);
        dx.hypot(dy)
    }
}

pub type Contour = Vec<V2>;

/// A filled area. See the module docs for the invariants that hold after `clean`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub contours: Vec<Contour>,
}

pub fn signed_area(c: &[V2]) -> f64 {
    let n = c.len();
    if n < 3 {
        return 0.0;
    }
    // Shoelace about the first point, for precision far from the origin.
    let o = c[0];
    let mut s = 0.0;
    for i in 1..n - 1 {
        s += (c[i] - o).cross(c[i + 1] - o);
    }
    s / 2.0
}

impl Region {
    pub fn new(contours: Vec<Contour>) -> Region {
        Region { contours }
    }
    pub fn empty() -> Region {
        Region { contours: Vec::new() }
    }
    pub fn is_empty(&self) -> bool {
        self.contours.iter().all(|c| c.len() < 3)
    }
    pub fn bbox(&self) -> Rect {
        let mut r = Rect::EMPTY;
        for c in &self.contours {
            for &p in c {
                r.add(p);
            }
        }
        r
    }
    pub fn area(&self) -> f64 {
        self.contours.iter().map(|c| signed_area(c)).sum()
    }
    pub fn perimeter(&self) -> f64 {
        let mut s = 0.0;
        for c in &self.contours {
            for i in 0..c.len() {
                s += c[i].dist(c[(i + 1) % c.len()]);
            }
        }
        s
    }
    pub fn vertex_count(&self) -> usize {
        self.contours.iter().map(|c| c.len()).sum()
    }
    pub fn transform(&self, m: &Affine) -> Region {
        let flip = m.det() < 0.0;
        Region {
            contours: self
                .contours
                .iter()
                .map(|c| {
                    let mut out: Contour = c.iter().map(|&p| m.apply(p)).collect();
                    // A mirror reverses orientation; keep solids positive.
                    if flip {
                        out.reverse();
                    }
                    out
                })
                .collect(),
        }
    }
    pub fn translate(&self, d: V2) -> Region {
        self.transform(&Affine::translate(d.x, d.y))
    }
    /// Normalizes any set of contours under the given fill rule into a clean region.
    pub fn clean(&self, rule: overlay::FillRule) -> Region {
        overlay::normalize(&self.contours, rule)
    }
    pub fn union(&self, o: &Region) -> Region {
        overlay::boolean(self, o, overlay::Op::Union)
    }
    pub fn difference(&self, o: &Region) -> Region {
        overlay::boolean(self, o, overlay::Op::Difference)
    }
    pub fn intersection(&self, o: &Region) -> Region {
        overlay::boolean(self, o, overlay::Op::Intersection)
    }
    pub fn xor(&self, o: &Region) -> Region {
        overlay::boolean(self, o, overlay::Op::Xor)
    }
    /// Whether a point lies inside (nonzero winding).
    pub fn contains(&self, p: V2) -> bool {
        let mut w = 0i32;
        for c in &self.contours {
            let n = c.len();
            for i in 0..n {
                let a = c[i];
                let b = c[(i + 1) % n];
                if a.y <= p.y {
                    if b.y > p.y && (b - a).cross(p - a) > 0.0 {
                        w += 1;
                    }
                } else if b.y <= p.y && (b - a).cross(p - a) < 0.0 {
                    w -= 1;
                }
            }
        }
        w != 0
    }
}
