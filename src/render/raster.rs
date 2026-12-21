//! Exact-area anti-aliased rasterization. Each edge adds its signed area to an accumulation
//! buffer and a running sum along each row gives every pixel's covered fraction, so edges are
//! smooth without supersampling and abutting shapes leave no seams.

use crate::geom::{Region, V2};

/// An integer pixel rectangle [x0, x1) x [y0, y1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl IRect {
    pub fn w(&self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }
    pub fn h(&self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        IRect { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }
    pub fn grow(&self, d: i32) -> IRect {
        IRect { x0: self.x0 - d, y0: self.y0 - d, x1: self.x1 + d, y1: self.y1 + d }
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
}

/// Coverage (0 to 1) over a pixel rectangle.
#[derive(Clone, Debug)]
pub struct Mask {
    pub r: IRect,
    pub a: Vec<f32>,
}

impl Mask {
    pub fn empty(r: IRect) -> Mask {
        Mask { r, a: vec![0.0; r.w() * r.h()] }
    }
    pub fn get(&self, x: i32, y: i32) -> f32 {
        if x < self.r.x0 || y < self.r.y0 || x >= self.r.x1 || y >= self.r.y1 {
            return 0.0;
        }
        self.a[(y - self.r.y0) as usize * self.r.w() + (x - self.r.x0) as usize]
    }
    /// The same mask over a different rectangle (zero where it did not reach).
    pub fn reframe(&self, r: IRect) -> Mask {
        let mut m = Mask::empty(r);
        let i = self.r.intersect(&r);
        for y in i.y0..i.y1 {
            let src = (y - self.r.y0) as usize * self.r.w() + (i.x0 - self.r.x0) as usize;
            let dst = (y - r.y0) as usize * r.w() + (i.x0 - r.x0) as usize;
            m.a[dst..dst + i.w()].copy_from_slice(&self.a[src..src + i.w()]);
        }
        m
    }
    pub fn sum(&self) -> f64 {
        self.a.iter().map(|&x| x as f64).sum()
    }
    /// The union of two masks' coverage (as if independent).
    pub fn max_with(&mut self, o: &Mask) {
        let i = self.r.intersect(&o.r);
        for y in i.y0..i.y1 {
            for x in i.x0..i.x1 {
                let k = (y - self.r.y0) as usize * self.r.w() + (x - self.r.x0) as usize;
                self.a[k] = self.a[k].max(o.get(x, y));
            }
        }
    }
}

/// The pixel bounds of a region at `scale` pixels per unit.
pub fn bounds(region: &Region, scale: f64) -> IRect {
    let b = region.bbox();
    if b.is_empty() {
        return IRect { x0: 0, y0: 0, x1: 0, y1: 0 };
    }
    let c = |v: f64| v.clamp(-1e8, 1e8);
    IRect {
        x0: c((b.min.x * scale).floor()) as i32,
        y0: c((b.min.y * scale).floor()) as i32,
        x1: c((b.max.x * scale).ceil()) as i32 + 1,
        y1: c((b.max.y * scale).ceil()) as i32 + 1,
    }
}

struct Acc {
    w: usize,
    h: usize,
    stride: usize,
    a: Vec<f64>,
}

impl Acc {
    /// Adds one edge, already in mask pixel coordinates.
    fn line(&mut self, p: V2, q: V2) {
        // Split where the edge leaves [0, w] horizontally; the parts outside count as vertical
        // edges on the border, which is exactly their effect on the pixels inside.
        let w = self.w as f64;
        let mut ts = [0.0, 1.0, 2.0, 2.0];
        let mut n = 2;
        for xb in [0.0, w] {
            if (p.x - xb) * (q.x - xb) < 0.0 {
                ts[n] = (xb - p.x) / (q.x - p.x);
                n += 1;
            }
        }
        let ts = &mut ts[..n];
        ts.sort_by(|a, b| a.total_cmp(b));
        for k in 0..n - 1 {
            let (a, b) = (p.lerp(q, ts[k]), p.lerp(q, ts[k + 1]));
            self.seg(V2 { x: a.x.clamp(0.0, w), y: a.y }, V2 { x: b.x.clamp(0.0, w), y: b.y });
        }
    }

    fn seg(&mut self, p0: V2, p1: V2) {
        if p0.y == p1.y || !p0.is_finite() || !p1.is_finite() {
            return;
        }
        let (dir, mut p0, mut p1) = if p0.y < p1.y { (1.0, p0, p1) } else { (-1.0, p1, p0) };
        let h = self.h as f64;
        if p1.y <= 0.0 || p0.y >= h {
            return;
        }
        let dxdy = (p1.x - p0.x) / (p1.y - p0.y);
        if p0.y < 0.0 {
            p0.x -= p0.y * dxdy;
            p0.y = 0.0;
        }
        if p1.y > h {
            p1.x -= (p1.y - h) * dxdy;
            p1.y = h;
        }
        let wmax = self.w as f64;
        let mut x = p0.x.clamp(0.0, wmax);
        let y0 = p0.y.floor() as usize;
        let y1 = (p1.y.ceil() as usize).min(self.h);
        for y in y0..y1 {
            let row = y * self.stride;
            let dy = ((y + 1) as f64).min(p1.y) - (y as f64).max(p0.y);
            let xnext = (x + dxdy * dy).clamp(0.0, wmax);
            let d = dy * dir;
            let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
            let x0f = xa.floor();
            let x0i = x0f as usize;
            let x1c = xb.ceil();
            let x1i = x1c as usize;
            if x1i <= x0i + 1 {
                let xm = 0.5 * (x + xnext) - x0f;
                self.a[row + x0i] += d - d * xm;
                self.a[row + x0i + 1] += d * xm;
            } else {
                let s = 1.0 / (xb - xa);
                let x0frac = xa - x0f;
                let a0 = 0.5 * s * (1.0 - x0frac) * (1.0 - x0frac);
                let x1frac = xb - x1c + 1.0;
                let am = 0.5 * s * x1frac * x1frac;
                self.a[row + x0i] += d * a0;
                if x1i == x0i + 2 {
                    self.a[row + x0i + 1] += d * (1.0 - a0 - am);
                } else {
                    let a1 = s * (1.5 - x0frac);
                    self.a[row + x0i + 1] += d * (a1 - a0);
                    for xi in x0i + 2..x1i - 1 {
                        self.a[row + xi] += d * s;
                    }
                    let a2 = a1 + (x1i - x0i - 3) as f64 * s;
                    self.a[row + x1i - 1] += d * (1.0 - a2 - am);
                }
                self.a[row + x1i] += d * am;
            }
            x = xnext;
        }
    }
}

/// Rasterizes a region (nonzero rule) at `scale` pixels per unit, over `clip`.
pub fn rasterize(region: &Region, scale: f64, clip: IRect) -> Mask {
    let r = bounds(region, scale).intersect(&clip);
    if r.is_empty() {
        return Mask::empty(IRect { x0: clip.x0, y0: clip.y0, x1: clip.x0, y1: clip.y0 });
    }
    let (w, h) = (r.w(), r.h());
    let mut acc = Acc { w, h, stride: w + 2, a: vec![0.0; (w + 2) * h] };
    let off = V2 { x: r.x0 as f64, y: r.y0 as f64 };
    for c in &region.contours {
        let n = c.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let p = c[i] * scale - off;
            let q = c[(i + 1) % n] * scale - off;
            acc.line(p, q);
        }
    }
    let mut m = Mask::empty(r);
    for y in 0..h {
        let mut s = 0.0f64;
        let row = y * acc.stride;
        for x in 0..w {
            s += acc.a[row + x];
            m.a[y * w + x] = s.abs().min(1.0) as f32;
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{shapes, v2};

    #[test]
    fn coverage_matches_area() {
        let r = shapes::ellipse(10.3, 7.7, 0.01).translate(v2(20.25, 15.5));
        let m = rasterize(&r, 1.0, IRect { x0: 0, y0: 0, x1: 64, y1: 64 });
        assert!((m.sum() - r.area()).abs() < 0.01 * r.area(), "{} vs {}", m.sum(), r.area());
        // A pixel-aligned square covers whole pixels exactly.
        let sq = shapes::rect(4.0, 4.0, [0.0; 4], 0.01).translate(v2(10.0, 10.0));
        let m = rasterize(&sq, 1.0, IRect { x0: 0, y0: 0, x1: 32, y1: 32 });
        assert_eq!(m.get(8, 8), 1.0);
        assert_eq!(m.get(7, 8), 0.0);
        assert!((m.sum() - 16.0).abs() < 1e-6);
        // Clipped on the left: the visible part still counts right.
        let big = shapes::rect(40.0, 4.0, [0.0; 4], 0.01).translate(v2(0.0, 10.0));
        let m = rasterize(&big, 1.0, IRect { x0: 0, y0: 0, x1: 32, y1: 32 });
        assert!((m.sum() - 80.0).abs() < 1e-6, "{}", m.sum());
    }
}
