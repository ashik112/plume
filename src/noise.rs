//! Deterministic hashing and noise: the same seed gives the same picture on every machine.

/// SplitMix64 finalizer.
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A uniform number in [0, 1) for an index and a seed.
pub fn rand(i: f64, seed: f64) -> f64 {
    let a = (i * 1000.0).round() as i64 as u64;
    let b = (seed * 1000.0).round() as i64 as u64;
    (mix64(a ^ mix64(b.wrapping_add(0x51A3))) >> 11) as f64 / (1u64 << 53) as f64
}

fn hash2(x: i64, y: i64, seed: u64) -> u64 {
    hash2_mixed(x, y, mix64(seed))
}

/// `hash2` with `mix64(seed)` already computed, so a caller hashing many
/// points with one seed pays for the seed's mix once.
#[inline]
fn hash2_mixed(x: i64, y: i64, mixed_seed: u64) -> u64 {
    mix64((x as u64).wrapping_mul(0x8DA6_B343) ^ (y as u64).wrapping_mul(0xD816_3841) ^ mixed_seed)
}

/// Exactly `x.floor()` (sign of zero, NaN and infinities included), without
/// the library call that `floor` compiles to on x86-64 targets lacking
/// SSE4.1: truncate through i64, step down for negative non-integers, and
/// copy the sign (floor never changes it). Beyond 2^52 every f64 is an
/// integer already.
#[inline]
fn floor(x: f64) -> f64 {
    if x.abs() < 4_503_599_627_370_496.0 {
        let t = x as i64 as f64;
        (if t > x { t - 1.0 } else { t }).copysign(x)
    } else {
        x
    }
}

#[inline]
fn grad(h: u64, x: f64, y: f64) -> f64 {
    // 8 unit-ish gradient directions. All eight are computed and one is
    // picked by index: the same values as a match, without a branch that
    // random hashes would mispredict.
    // (-x) * s == -(x * s) exactly, so the negated ones reuse the products.
    let (xs, ys) = (x * std::f64::consts::SQRT_2, y * std::f64::consts::SQRT_2);
    let g = [x + y, x - y, -x + y, -x - y, xs, -xs, ys, -ys];
    g[(h & 7) as usize]
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Gradient (Perlin) noise, roughly in [-1, 1].
pub fn perlin(x: f64, y: f64, seed: u64) -> f64 {
    perlin_mixed(x, y, mix64(seed))
}

/// `perlin` with `mix64(seed)` already computed.
#[inline]
fn perlin_mixed(x: f64, y: f64, ms: u64) -> f64 {
    let xf = floor(x);
    let yf = floor(y);
    let (xi, yi) = (xf as i64, yf as i64);
    let (dx, dy) = (x - xf, y - yf);
    let n00 = grad(hash2_mixed(xi, yi, ms), dx, dy);
    let n10 = grad(hash2_mixed(xi + 1, yi, ms), dx - 1.0, dy);
    let n01 = grad(hash2_mixed(xi, yi + 1, ms), dx, dy - 1.0);
    let n11 = grad(hash2_mixed(xi + 1, yi + 1, ms), dx - 1.0, dy - 1.0);
    let (u, v) = (fade(dx), fade(dy));
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * 0.7
}

/// Fractal noise: `octaves` layers of Perlin noise, each twice as fine and half as strong.
pub fn fbm(x: f64, y: f64, seed: u64, octaves: u32) -> f64 {
    fbm_lod(x, y, seed, octaves, 0.0)
}

/// `fbm` that leaves out octaves too fine to show: `footprint` is how many
/// x/y units one pixel spans. An octave whose lattice cell is at least half
/// a pixel counts fully, one under a quarter of a pixel is skipped (it would
/// only alias into speckle), and those between fade out linearly. Skipped
/// octaves count as their mean, 0, so the overall contrast stays the same.
/// A footprint of 0 keeps every octave and equals `fbm`.
pub fn fbm_lod(x: f64, y: f64, seed: u64, octaves: u32, footprint: f64) -> f64 {
    let footprint = footprint.max(0.0);
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves.max(1) {
        // Lattice cell of this octave in pixels.
        let cell = 1.0 / (f * footprint);
        let weight = ((cell - 0.25) * 4.0).min(1.0);
        if weight > 0.0 {
            let n = perlin_mixed(x * f + o as f64 * 17.13, y * f - o as f64 * 9.71, mix64(seed.wrapping_add(o as u64)));
            sum += if weight < 1.0 { amp * weight * n } else { amp * n };
        }
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Cellular noise: the distances to the nearest and second-nearest feature points and the id of
/// the nearest cell.
pub fn worley(x: f64, y: f64, seed: u64) -> (f64, f64, u64) {
    let (xi, yi) = (floor(x) as i64, floor(y) as i64);
    let ms = mix64(seed);
    let mut f1 = f64::INFINITY;
    let mut f2 = f64::INFINITY;
    let mut id = 0;
    for j in -1..=1 {
        for i in -1..=1 {
            let h = hash2_mixed(xi + i, yi + j, ms);
            let px = (xi + i) as f64 + (h & 0xFFFF) as f64 / 65536.0;
            let py = (yi + j) as f64 + ((h >> 16) & 0xFFFF) as f64 / 65536.0;
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
                id = h;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2, id)
}

/// A hash in [0, 1) of a pixel position, for grain and dithering.
pub fn hash01(x: i64, y: i64, seed: u64) -> f64 {
    (hash2(x, y, seed) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    // The formulas as they were before mix64(seed) was hoisted and floor and
    // grad were made branch-free; the fast versions must match them bit for bit.
    fn hash2_ref(x: i64, y: i64, seed: u64) -> u64 {
        mix64((x as u64).wrapping_mul(0x8DA6_B343) ^ (y as u64).wrapping_mul(0xD816_3841) ^ mix64(seed))
    }

    fn grad_ref(h: u64, x: f64, y: f64) -> f64 {
        match h & 7 {
            0 => x + y,
            1 => x - y,
            2 => -x + y,
            3 => -x - y,
            4 => x * std::f64::consts::SQRT_2,
            5 => -x * std::f64::consts::SQRT_2,
            6 => y * std::f64::consts::SQRT_2,
            _ => -y * std::f64::consts::SQRT_2,
        }
    }

    fn perlin_ref(x: f64, y: f64, seed: u64) -> f64 {
        let xf = x.floor();
        let yf = y.floor();
        let (xi, yi) = (xf as i64, yf as i64);
        let (dx, dy) = (x - xf, y - yf);
        let n00 = grad_ref(hash2_ref(xi, yi, seed), dx, dy);
        let n10 = grad_ref(hash2_ref(xi + 1, yi, seed), dx - 1.0, dy);
        let n01 = grad_ref(hash2_ref(xi, yi + 1, seed), dx, dy - 1.0);
        let n11 = grad_ref(hash2_ref(xi + 1, yi + 1, seed), dx - 1.0, dy - 1.0);
        let (u, v) = (fade(dx), fade(dy));
        let a = n00 + (n10 - n00) * u;
        let b = n01 + (n11 - n01) * u;
        (a + (b - a) * v) * 0.7
    }

    fn fbm_ref(x: f64, y: f64, seed: u64, octaves: u32) -> f64 {
        let mut sum = 0.0;
        let mut amp = 0.5;
        let mut f = 1.0;
        let mut norm = 0.0;
        for o in 0..octaves.max(1) {
            sum += amp * perlin_ref(x * f + o as f64 * 17.13, y * f - o as f64 * 9.71, seed.wrapping_add(o as u64));
            norm += amp;
            amp *= 0.5;
            f *= 2.0;
        }
        sum / norm
    }

    fn worley_ref(x: f64, y: f64, seed: u64) -> (f64, f64, u64) {
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        let (mut f1, mut f2, mut id) = (f64::INFINITY, f64::INFINITY, 0);
        for j in -1..=1 {
            for i in -1..=1 {
                let h = hash2_ref(xi + i, yi + j, seed);
                let px = (xi + i) as f64 + (h & 0xFFFF) as f64 / 65536.0;
                let py = (yi + j) as f64 + ((h >> 16) & 0xFFFF) as f64 / 65536.0;
                let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
                if d < f1 {
                    f2 = f1;
                    f1 = d;
                    id = h;
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
        (f1, f2, id)
    }

    fn same(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
    }

    /// Test points: lattice points, halves, -0, tiny, negative and huge
    /// values, and a spread of pseudo-random coordinates.
    fn points() -> Vec<(f64, f64)> {
        let special = [
            0.0, -0.0, 0.5, -0.5, 1.0, -1.0, 2.0, -3.0, 1e-300, -1e-300, 0.999_999_999_999_999_9,
            -0.000_000_1, 17.13, -9.71, 1e6 + 0.25, -1e9 - 0.75, 4_503_599_627_370_495.5, -4_503_599_627_370_495.5,
            4_503_599_627_370_496.0, 9_007_199_254_740_993.0, -1e17,
        ];
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for &a in &special {
            for &b in &special {
                pts.push((a, b));
            }
        }
        let mut s = 12345u64;
        let mut next = || {
            s = mix64(s);
            s
        };
        for i in 0..40_000 {
            let r = next();
            let scale = [0.01, 1.0, 37.0, 1000.0, 1e7][i % 5];
            let x = ((r >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * scale;
            let y = ((next() >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * scale;
            pts.push((x, y));
            // Exact lattice points too, where dx and dy are zero.
            pts.push((x.round(), y.round()));
        }
        pts
    }

    #[test]
    fn floor_matches_std_floor() {
        let mut vals = vec![
            0.0, -0.0, 0.3, -0.3, 1.0, -1.0, 1.5, -1.5, 1e-310, -1e-310, f64::MIN_POSITIVE, -f64::MIN_POSITIVE,
            4_503_599_627_370_495.5, -4_503_599_627_370_495.5, 4_503_599_627_370_496.0, -4_503_599_627_370_497.0,
            9.3e18, -9.3e18, 1e300, -1e300, f64::MAX, f64::MIN, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
        ];
        let mut s = 99u64;
        for _ in 0..100_000 {
            s = mix64(s);
            vals.push(f64::from_bits(s));
            vals.push((s as i64 as f64) / 1e6);
        }
        for v in vals {
            assert!(same(floor(v), v.floor()), "floor({v:e}) = {} but std gives {}", floor(v), v.floor());
        }
    }

    #[test]
    fn noise_is_bit_identical_to_the_old_formulas() {
        let seeds = [0u64, 1, 7, 0x9e37, u64::MAX, 1_000_000_007];
        let pts = points();
        for (k, &(x, y)) in pts.iter().enumerate() {
            let seed = seeds[k % seeds.len()];
            assert_eq!(hash2(x as i64, y as i64, seed), hash2_ref(x as i64, y as i64, seed));
            assert!(same(perlin(x, y, seed), perlin_ref(x, y, seed)), "perlin({x}, {y}, {seed})");
            let oct = 1 + (k % 8) as u32;
            assert!(same(fbm(x, y, seed, oct), fbm_ref(x, y, seed, oct)), "fbm({x}, {y}, {seed}, {oct})");
            let (a, b) = (worley(x, y, seed), worley_ref(x, y, seed));
            assert!(same(a.0, b.0) && same(a.1, b.1) && a.2 == b.2, "worley({x}, {y}, {seed})");
        }
        assert!(same(fbm(0.3, 0.7, 5, 0), fbm_ref(0.3, 0.7, 5, 0)));
    }

    #[test]
    fn fbm_lod_keeps_visible_octaves_and_drops_fine_ones() {
        for &(x, y) in points().iter().take(5000) {
            // No footprint, or a pixel much smaller than the finest octave: plain fbm.
            assert!(same(fbm_lod(x, y, 3, 6, 0.0), fbm(x, y, 3, 6)));
            assert!(same(fbm_lod(x, y, 3, 6, 1e-3), fbm(x, y, 3, 6)));
            // One pixel = 0.5 units: octaves with cells 1, 0.5 and 0.25 units are 2, 1 and 0.5
            // pixels wide and stay; the 3 finer ones are dropped but still count in the norm.
            let mut want = 0.0;
            for o in 0..3u32 {
                let f = (1u32 << o) as f64;
                want += 0.5 / f * perlin(x * f + o as f64 * 17.13, y * f - o as f64 * 9.71, 3 + o as u64);
            }
            let norm = 0.5 + 0.25 + 0.125 + 0.0625 + 0.03125 + 0.015625;
            assert!(same(fbm_lod(x, y, 3, 6, 0.5), want / norm), "fbm_lod({x}, {y})");
        }
        // Between a quarter and half a pixel an octave fades out smoothly.
        let (x, y) = (0.37, 0.61);
        let full = fbm_lod(x, y, 1, 1, 1.0 / 0.5);
        let half = fbm_lod(x, y, 1, 1, 1.0 / 0.375);
        let none = fbm_lod(x, y, 1, 1, 1.0 / 0.25);
        assert!(same(full, fbm(x, y, 1, 1)));
        assert!((half - full * 0.5).abs() < 1e-12);
        assert_eq!(none, 0.0);
    }
}
