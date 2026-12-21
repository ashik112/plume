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
    mix64((x as u64).wrapping_mul(0x8DA6_B343) ^ (y as u64).wrapping_mul(0xD816_3841) ^ mix64(seed))
}

fn grad(h: u64, x: f64, y: f64) -> f64 {
    // 8 unit-ish gradient directions.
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

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Gradient (Perlin) noise, roughly in [-1, 1].
pub fn perlin(x: f64, y: f64, seed: u64) -> f64 {
    let xf = x.floor();
    let yf = y.floor();
    let (xi, yi) = (xf as i64, yf as i64);
    let (dx, dy) = (x - xf, y - yf);
    let n00 = grad(hash2(xi, yi, seed), dx, dy);
    let n10 = grad(hash2(xi + 1, yi, seed), dx - 1.0, dy);
    let n01 = grad(hash2(xi, yi + 1, seed), dx, dy - 1.0);
    let n11 = grad(hash2(xi + 1, yi + 1, seed), dx - 1.0, dy - 1.0);
    let (u, v) = (fade(dx), fade(dy));
    let a = n00 + (n10 - n00) * u;
    let b = n01 + (n11 - n01) * u;
    (a + (b - a) * v) * 0.7
}

/// Fractal noise: `octaves` layers of Perlin noise, each twice as fine and half as strong.
pub fn fbm(x: f64, y: f64, seed: u64, octaves: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    let mut norm = 0.0;
    for o in 0..octaves.max(1) {
        sum += amp * perlin(x * f + o as f64 * 17.13, y * f - o as f64 * 9.71, seed.wrapping_add(o as u64));
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Cellular noise: the distances to the nearest and second-nearest feature points and the id of
/// the nearest cell.
pub fn worley(x: f64, y: f64, seed: u64) -> (f64, f64, u64) {
    let (xi, yi) = (x.floor() as i64, y.floor() as i64);
    let mut f1 = f64::INFINITY;
    let mut f2 = f64::INFINITY;
    let mut id = 0;
    for j in -1..=1 {
        for i in -1..=1 {
            let h = hash2(xi + i, yi + j, seed);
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
