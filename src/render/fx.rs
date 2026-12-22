//! Image effects on masks and layers: Gaussian blur, distance fields, threads.

use super::raster::{IRect, Mask};

/// Runs `f(first_row, rows)` over horizontal bands of `data` (rows of `stride` items) on up to
/// `threads` threads.
pub fn par_rows<T: Send>(data: &mut [T], stride: usize, threads: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let h = if stride == 0 { 0 } else { data.len() / stride };
    let n = threads.max(1).min(h.max(1));
    if n <= 1 || h < 16 {
        f(0, data);
        return;
    }
    let rows_per = h.div_ceil(n);
    let mode = crate::fpmode::current();
    std::thread::scope(|s| {
        for (i, chunk) in data.chunks_mut(rows_per * stride).enumerate() {
            let f = &f;
            s.spawn(move || {
                mode.apply();
                f(i * rows_per, chunk)
            });
        }
    });
}

thread_local! {
    /// Set on a thread that is one of several workers (frames drawn at once): its share of the
    /// machine's threads, so the workers together do not ask for more than there are.
    static SHARE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The threads to spread work over: the machine's, or a worker thread's share (see
/// `set_share`). Every user splits work so that the result does not depend on this number.
pub fn threads() -> usize {
    match SHARE.with(|s| s.get()) {
        0 => std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(64),
        n => n,
    }
}

/// Makes `threads()` return `n` on the calling thread from now on.
pub fn set_share(n: usize) {
    SHARE.with(|s| s.set(n.max(1)));
}

/// Box sizes whose three passes approximate a Gaussian of `sigma` (W. Jarosz's method).
fn box_radii(sigma: f64) -> [usize; 3] {
    let n = 3.0;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - n * (wl * wl) as f64 - 4.0 * n * wl as f64 - 3.0 * n) / (-4.0 * wl as f64 - 4.0);
    let m = m_ideal.round() as i64;
    let mut out = [0usize; 3];
    for (i, o) in out.iter_mut().enumerate() {
        let w = if (i as i64) < m { wl } else { wu };
        *o = ((w.max(1) - 1) / 2) as usize;
    }
    out
}

fn box_h(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let out = &mut dst[y * w..(y + 1) * w];
        let mut acc = 0.0f32;
        // Zero outside the buffer.
        for x in 0..=r.min(w - 1) {
            acc += row[x];
        }
        for x in 0..w {
            out[x] = acc * inv;
            if x + r + 1 < w {
                acc += row[x + r + 1];
            }
            if x >= r {
                acc -= row[x - r];
            }
        }
    }
}

fn transpose(src: &[f32], dst: &mut [f32], w: usize, h: usize) {
    const B: usize = 32;
    for by in (0..h).step_by(B) {
        for bx in (0..w).step_by(B) {
            for y in by..(by + B).min(h) {
                for x in bx..(bx + B).min(w) {
                    dst[x * h + y] = src[y * w + x];
                }
            }
        }
    }
}

/// One pass of a true Gaussian kernel along rows (zero outside the buffer): for small sigmas,
/// where boxes of whole pixels round to nothing.
fn gauss_h(src: &[f32], dst: &mut [f32], w: usize, h: usize, k: &[f32]) {
    let r = k.len() / 2;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        for x in 0..w {
            let mut acc = 0.0f32;
            for (i, kv) in k.iter().enumerate() {
                let xx = x as i64 + i as i64 - r as i64;
                if xx >= 0 && (xx as usize) < w {
                    acc += row[xx as usize] * kv;
                }
            }
            dst[y * w + x] = acc;
        }
    }
}

/// Gaussian blur of a single-channel buffer (zero outside it).
pub fn blur_buf(buf: &mut Vec<f32>, w: usize, h: usize, sigma: f64) {
    if sigma < 0.2 || w == 0 || h == 0 {
        return;
    }
    if sigma < 1.5 {
        // Three boxes of whole pixels cannot make a blur this small (they round to none).
        let r = (sigma * 3.0).ceil() as i64;
        let mut k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
        let s: f32 = k.iter().sum();
        k.iter_mut().for_each(|v| *v /= s);
        let mut tmp = vec![0.0f32; buf.len()];
        gauss_h(buf, &mut tmp, w, h, &k);
        transpose(&tmp, buf, w, h);
        gauss_h(buf, &mut tmp, h, w, &k);
        transpose(&tmp, buf, h, w);
        return;
    }
    let radii = box_radii(sigma);
    let mut tmp = vec![0.0f32; buf.len()];
    for &r in &radii {
        box_h(buf, &mut tmp, w, h, r);
        std::mem::swap(buf, &mut tmp);
    }
    transpose(buf, &mut tmp, w, h);
    std::mem::swap(buf, &mut tmp);
    for &r in &radii {
        box_h(buf, &mut tmp, h, w, r);
        std::mem::swap(buf, &mut tmp);
    }
    transpose(buf, &mut tmp, h, w);
    std::mem::swap(buf, &mut tmp);
}

/// A blurred copy of a mask, grown so the blur is not cut off. `sigma` in pixels.
pub fn blur_mask(m: &Mask, sigma: f64) -> Mask {
    if sigma < 0.2 {
        return m.clone();
    }
    let pad = (sigma * 3.0).ceil() as i32 + 1;
    let mut out = m.reframe(m.r.grow(pad));
    let (w, h) = (out.r.w(), out.r.h());
    blur_buf(&mut out.a, w, h, sigma);
    out
}

/// Squared Euclidean distance transform in one dimension (Felzenszwalb and Huttenlocher).
fn edt_1d(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        if f[q] >= 1e19 && f[v[k]] >= 1e19 {
            // Both at infinity: keep the earlier parabola (no information).
            continue;
        }
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0: replace it.
                v[0] = q;
                z[0] = f64::NEG_INFINITY;
                z[1] = f64::INFINITY;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f64::INFINITY;
            break;
        }
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        d[q] = (q as f64 - p as f64).powi(2) + f[p];
    }
}

/// For every pixel of `r`, the distance in pixels to the nearest pixel where `inside` holds
/// (0 on those pixels). Far pixels get a large value.
pub fn distance_field(r: IRect, inside: impl Fn(usize) -> bool) -> Vec<f32> {
    let (w, h) = (r.w(), r.h());
    let big = 1e20f64;
    let mut g: Vec<f64> = (0..w * h).map(|i| if inside(i) { 0.0 } else { big }).collect();
    let n = w.max(h);
    let mut f = vec![0.0f64; n];
    let mut d = vec![0.0f64; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f64; n + 1];
    // Columns, then rows.
    for x in 0..w {
        for y in 0..h {
            f[y] = g[y * w + x];
        }
        edt_1d(&f[..h], &mut d[..h], &mut v, &mut z);
        for y in 0..h {
            g[y * w + x] = d[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&g[y * w..(y + 1) * w]);
        edt_1d(&f[..w], &mut d[..w], &mut v, &mut z);
        for x in 0..w {
            g[y * w + x] = d[x].sqrt();
        }
    }
    g.into_iter().map(|x| x.min(1e9) as f32).collect()
}

/// Grows (d > 0) or shrinks (d < 0) a mask by d pixels, keeping soft edges.
pub fn spread(m: &Mask, d: f64) -> Mask {
    if d.abs() < 0.05 {
        return m.clone();
    }
    if d > 0.0 {
        let pad = d.ceil() as i32 + 1;
        let r = m.r.grow(pad);
        let src = m.reframe(r);
        let dist = distance_field(r, |i| src.a[i] >= 0.5);
        let mut out = Mask::empty(r);
        for i in 0..out.a.len() {
            let e = (d as f32 + 0.5 - dist[i]).clamp(0.0, 1.0);
            out.a[i] = e.max(src.a[i]);
        }
        out
    } else {
        let r = m.r;
        let dist = distance_field(r, |i| m.a[i] < 0.5);
        let mut out = Mask::empty(r);
        for i in 0..out.a.len() {
            out.a[i] = (dist[i] - (-d) as f32 - 0.5 + 1.0).clamp(0.0, 1.0).min(m.a[i]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_mass() {
        let r = IRect { x0: 0, y0: 0, x1: 20, y1: 20 };
        let mut m = Mask::empty(r);
        m.a[10 * 20 + 10] = 1.0;
        let b = blur_mask(&m, 3.0);
        assert!((b.sum() - 1.0).abs() < 1e-3, "{}", b.sum());
    }

    #[test]
    fn small_blurs_blur_too() {
        // blur(0.8) and blur(1.1) did nothing: three boxes of whole pixels rounded to none.
        let r = IRect { x0: 0, y0: 0, x1: 21, y1: 21 };
        let mut m = Mask::empty(r);
        m.a[10 * 21 + 10] = 1.0;
        let mut last = 1.0;
        for sigma in [0.3, 0.4, 0.55, 0.75, 1.0, 1.4, 1.6] {
            let b = blur_mask(&m, sigma);
            assert!((b.sum() - 1.0).abs() < 1e-3, "sigma {}: mass {}", sigma, b.sum());
            let peak = b.a.iter().cloned().fold(0.0f32, f32::max);
            assert!(peak < last - 0.01, "sigma {}: peak {} not below {}: it did not spread more", sigma, peak, last);
            last = peak;
        }
    }

    #[test]
    fn distances() {
        let r = IRect { x0: 0, y0: 0, x1: 10, y1: 1 };
        let d = distance_field(r, |i| i == 0);
        assert_eq!(d[0], 0.0);
        assert!((d[9] - 9.0).abs() < 1e-6);
        let r2 = IRect { x0: 0, y0: 0, x1: 5, y1: 5 };
        let d2 = distance_field(r2, |i| i == 12);
        assert!((d2[0] - (8f32).sqrt()).abs() < 1e-5);
    }
}
