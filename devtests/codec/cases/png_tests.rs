use super::util::*;
use crate::codec::deflate::zlib_compress;
use crate::codec::png::*;

/// Writes an RGBA buffer for the Python checker.
fn write_rgba(name: &str, rgba: &[u8]) -> String {
    let p = out_dir("png").join(name);
    std::fs::write(&p, rgba).unwrap();
    path_arg(&p)
}

fn check_with_python(name: &str, png: &[u8], w: usize, h: usize, frames: &[Vec<u8>]) {
    let p = out_dir("png").join(name);
    std::fs::write(&p, png).unwrap();
    let mut args = vec![path_arg(&p), w.to_string(), h.to_string()];
    for (i, f) in frames.iter().enumerate() {
        args.push(write_rgba(&format!("{name}.{i}.rgba"), f));
    }
    let out = python("check_png.py", &args);
    assert!(out.starts_with(&format!("ok {}", frames.len())), "{out}");
}

#[test]
fn rgba_and_rgb_round_trip() {
    for (w, h) in [(1, 1), (2, 3), (97, 61), (256, 9)] {
        let img = illustration(w, h, 11, true);
        let (dw, dh, dec) = decode_png(&encode_png(w as u32, h as u32, &img, true)).unwrap();
        assert_eq!((dw, dh), (w as u32, h as u32));
        assert!(dec == img, "RGBA {w}x{h} differs");

        let (_, _, dec) = decode_png(&encode_png(w as u32, h as u32, &img, false)).unwrap();
        let opaque: Vec<u8> = img.chunks(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        assert!(dec == opaque, "RGB {w}x{h} differs");
    }
}

#[test]
fn encoder_output_passes_python_validator() {
    let (w, h) = (120, 80);
    let img = illustration(w, h, 12, true);
    check_with_python("rgba.png", &encode_png(w as u32, h as u32, &img, true), w, h, &[img.clone()]);
    check_with_python("rgb.png", &encode_png(w as u32, h as u32, &img, false), w, h, &[img]);
}

#[test]
fn short_input_is_padded_not_panicking() {
    // Two whole pixels and half of a third: the rest reads as transparent.
    let png = encode_png(4, 4, &[255; 10], true);
    let (_, _, dec) = decode_png(&png).unwrap();
    assert!(dec[..8].iter().all(|&b| b == 255) && dec[8..].iter().all(|&b| b == 0));
}

// --- APNG -----------------------------------------------------------------

struct Fctl {
    seq: u32,
    w: u32,
    h: u32,
    x: u32,
    y: u32,
    num: u16,
    den: u16,
}

fn fctls(png: &[u8]) -> Vec<Fctl> {
    chunks(png)
        .into_iter()
        .filter(|(k, _)| k == b"fcTL")
        .map(|(_, b)| {
            let u = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            Fctl {
                seq: u(0),
                w: u(4),
                h: u(8),
                x: u(12),
                y: u(16),
                num: u16::from_be_bytes([b[20], b[21]]),
                den: u16::from_be_bytes([b[22], b[23]]),
            }
        })
        .collect()
}

#[test]
fn apng_chunks_sequence_and_frames_are_valid() {
    let (w, h) = (64, 40);
    let f0 = illustration(w, h, 20, true);
    let mut f1 = f0.clone();
    for y in 10..16 {
        for x in 20..30 {
            f1[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 200]);
        }
    }
    let f2 = f1.clone(); // unchanged frame
    let f3 = illustration(w, h, 21, true);
    let frames = vec![f0, f1, f2, f3];

    for keep_alpha in [true, false] {
        let apng = encode_apng(w as u32, h as u32, &frames, 24.0, keep_alpha);
        let name = if keep_alpha { "anim_rgba.png" } else { "anim_rgb.png" };
        check_with_python(name, &apng, w, h, &frames);

        let order: Vec<[u8; 4]> = chunks(&apng).into_iter().map(|(k, _)| k).collect();
        let pos = |k: &[u8; 4]| order.iter().position(|c| c == k).unwrap();
        assert!(pos(b"IHDR") == 0 && pos(b"acTL") < pos(b"IDAT") && pos(b"fcTL") < pos(b"IDAT"));
        assert_eq!(order.last(), Some(b"IEND"));

        let fc = fctls(&apng);
        assert_eq!(fc.len(), 4);
        assert_eq!((fc[0].w, fc[0].h, fc[0].x, fc[0].y), (64, 40, 0, 0));
        assert_eq!((fc[1].w, fc[1].h, fc[1].x, fc[1].y), (10, 6, 20, 10), "changed rect");
        assert_eq!((fc[2].w, fc[2].h), (1, 1), "identical frame is a 1x1 no-op");
        assert!(fc.iter().all(|f| (f.num, f.den) == (1, 24)));
        // Sequence numbers are shared by fcTL and fdAT and strictly increase.
        assert!(fc.windows(2).all(|p| p[1].seq > p[0].seq));

        // A plain PNG decoder shows frame 0.
        let (_, _, first) = decode_png(&apng).unwrap();
        let want: Vec<u8> =
            frames[0].chunks(4).flat_map(|p| [p[0], p[1], p[2], if keep_alpha { p[3] } else { 255 }]).collect();
        assert!(first == want);
    }
}

#[test]
fn apng_delay_fractions() {
    let frames = vec![vec![0u8; 16]; 2];
    for (fps, want) in [(24.0, (1, 24)), (30000.0 / 1001.0, (1001, 30000)), (0.5, (2, 1)), (12.5, (2, 25))] {
        let f = fctls(&encode_apng(2, 2, &frames, fps, true));
        assert_eq!((f[0].num, f[0].den), want, "fps {fps}");
    }
    // Nonsense rates fall back to a default instead of panicking.
    for fps in [0.0, -3.0, f64::NAN, f64::INFINITY, 1e9] {
        let f = fctls(&encode_apng(2, 2, &frames, fps, true));
        assert!(f[0].num >= 1 && f[0].den >= 1);
    }
}

// --- Hand-built PNGs (every colour type, depth, tRNS, Adam7) -------------

const ADAM7: [(usize, usize, usize, usize); 7] =
    [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

fn pack(samples: &[u16], depth: u8) -> Vec<u8> {
    match depth {
        8 => samples.iter().map(|&s| s as u8).collect(),
        16 => samples.iter().flat_map(|&s| s.to_be_bytes()).collect(),
        d => {
            let d = d as usize;
            let mut out = vec![0u8; (samples.len() * d).div_ceil(8)];
            for (i, &s) in samples.iter().enumerate() {
                let bit = i * d;
                out[bit / 8] |= (s as u8) << (8 - d - bit % 8);
            }
            out
        }
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let (pa, pb, pc) = ((p - a as i32).abs(), (p - b as i32).abs(), (p - c as i32).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn filter(ft: u8, cur: &[u8], prev: &[u8], bpp: usize) -> Vec<u8> {
    (0..cur.len())
        .map(|i| {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            let b = prev[i];
            let p = match ft {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((a as u16 + b as u16) / 2) as u8,
                _ => paeth(a, b, c),
            };
            cur[i].wrapping_sub(p)
        })
        .collect()
}

/// Builds a PNG from random samples and returns it with the RGBA the decoder
/// must produce. Rows use random filter types; IDAT is split in two and an
/// ancillary chunk is mixed in.
fn handmade(w: usize, h: usize, depth: u8, color: u8, interlace: bool, trns: bool, seed: u64) -> (Vec<u8>, Vec<u8>) {
    let mut rng = Rng::new(seed);
    let ch = match color {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        _ => 4,
    };
    let maxv = ((1u32 << depth) - 1) as u16;
    let plte_len = if color == 3 { 1 + rng.below(maxv as usize + 1) } else { 0 };
    let palette: Vec<[u8; 3]> = (0..plte_len).map(|_| [rng.byte(), rng.byte(), rng.byte()]).collect();
    let pal_alpha: Vec<u8> = (0..rng.below(plte_len + 1)).map(|_| rng.byte()).collect();
    let key: Vec<u16> = (0..ch).map(|_| rng.next_u64() as u16 & maxv).collect();

    let mut samples = vec![0u16; w * h * ch];
    for p in 0..w * h {
        let use_key = trns && rng.below(5) == 0;
        for c in 0..ch {
            samples[p * ch + c] = if color == 3 {
                rng.below(plte_len) as u16
            } else if use_key && (color == 0 || color == 2) {
                key[c]
            } else {
                rng.next_u64() as u16 & maxv
            };
        }
    }
    let to8 = |v: u16| -> u8 {
        match depth {
            16 => (v as f64 / 257.0).round() as u8,
            8 => v as u8,
            _ => (v as u32 * (255 / maxv as u32)) as u8,
        }
    };
    let mut expected = Vec::with_capacity(w * h * 4);
    for p in 0..w * h {
        let s = &samples[p * ch..p * ch + ch];
        let keyed = trns && s == &key[..];
        let px = match color {
            0 => [to8(s[0]), to8(s[0]), to8(s[0]), if keyed { 0 } else { 255 }],
            2 => [to8(s[0]), to8(s[1]), to8(s[2]), if keyed { 0 } else { 255 }],
            3 => {
                let i = s[0] as usize;
                let c = palette[i];
                [c[0], c[1], c[2], if trns { pal_alpha.get(i).copied().unwrap_or(255) } else { 255 }]
            }
            4 => [to8(s[0]), to8(s[0]), to8(s[0]), to8(s[1])],
            _ => [to8(s[0]), to8(s[1]), to8(s[2]), to8(s[3])],
        };
        expected.extend_from_slice(&px);
    }

    let passes: Vec<(usize, usize, usize, usize)> = if interlace { ADAM7.to_vec() } else { vec![(0, 0, 1, 1)] };
    let bpp = (ch * depth as usize).div_ceil(8);
    let mut raw = Vec::new();
    for (x0, y0, dx, dy) in passes {
        let xs: Vec<usize> = (x0..w).step_by(dx).collect();
        let ys: Vec<usize> = (y0..h).step_by(dy).collect();
        if xs.is_empty() || ys.is_empty() {
            continue;
        }
        let mut prev = vec![0u8; pack(&vec![0; xs.len() * ch], depth).len()];
        for &y in &ys {
            let row: Vec<u16> = xs.iter().flat_map(|&x| samples[(y * w + x) * ch..(y * w + x) * ch + ch].to_vec()).collect();
            let cur = pack(&row, depth);
            let ft = rng.below(5) as u8;
            raw.push(ft);
            raw.extend(filter(ft, &cur, &prev, bpp));
            prev = cur;
        }
    }
    let z = zlib_compress(&raw);
    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[depth, color, 0, 0, interlace as u8]);
    chunk(&mut png, b"IHDR", &ihdr);
    if color == 3 {
        chunk(&mut png, b"PLTE", &palette.concat());
    }
    if trns {
        let t: Vec<u8> = match color {
            3 => pal_alpha.clone(),
            0 | 2 => key.iter().flat_map(|k| k.to_be_bytes()).collect(),
            _ => Vec::new(),
        };
        chunk(&mut png, b"tRNS", &t);
    }
    chunk(&mut png, b"tEXt", b"Comment\0hand-made test image");
    let mid = z.len() / 2;
    chunk(&mut png, b"IDAT", &z[..mid]);
    chunk(&mut png, b"IDAT", &z[mid..]);
    chunk(&mut png, b"IEND", &[]);
    (png, expected)
}

#[test]
fn decodes_every_colour_type_depth_and_interlace() {
    let combos: &[(u8, &[u8])] =
        &[(0, &[1, 2, 4, 8, 16]), (2, &[8, 16]), (3, &[1, 2, 4, 8]), (4, &[8, 16]), (6, &[8, 16])];
    let mut seed = 100;
    let mut count = 0;
    for &(color, depths) in combos {
        for &depth in depths {
            for interlace in [false, true] {
                for trns in [false, true] {
                    if trns && (color == 4 || color == 6) {
                        continue;
                    }
                    for (w, h) in [(1, 1), (3, 2), (7, 5), (33, 17), (9, 64)] {
                        seed += 1;
                        let (png, want) = handmade(w, h, depth, color, interlace, trns, seed);
                        let (dw, dh, got) = decode_png(&png).unwrap_or_else(|e| {
                            panic!("type {color} depth {depth} interlace {interlace} {w}x{h}: {e}")
                        });
                        assert_eq!((dw as usize, dh as usize), (w, h));
                        assert!(
                            got == want,
                            "pixels differ: type {color} depth {depth} interlace {interlace} trns {trns} {w}x{h}"
                        );
                        count += 1;
                    }
                }
            }
        }
    }
    println!("decoded {count} hand-built PNGs");
}

#[test]
fn rejects_oversized_and_malformed_files() {
    let make = |w: u32, h: u32| {
        let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        chunk(&mut png, b"IDAT", &zlib_compress(&[0; 64]));
        chunk(&mut png, b"IEND", &[]);
        png
    };
    for (w, h) in [(16385, 1), (1, 16385), (10_001, 10_000), (0, 5), (5, 0), (u32::MAX, u32::MAX)] {
        let e = decode_png(&make(w, h)).unwrap_err();
        assert!(e.contains("large") || e.contains("zero"), "{w}x{h}: {e}");
    }
    // 10000 x 10000 is allowed by the limits; the data here is just too short.
    assert!(decode_png(&make(10_000, 10_000)).unwrap_err().contains("short"));

    let good = encode_png(20, 10, &illustration(20, 10, 3, true), true);
    assert!(decode_png(&good).is_ok());
    assert!(decode_png(&[]).is_err());
    assert!(decode_png(&good[..8]).is_err());
    let idat_end = {
        let mut p = 8;
        let mut end = 0;
        while p + 12 <= good.len() {
            let len = u32::from_be_bytes([good[p], good[p + 1], good[p + 2], good[p + 3]]) as usize;
            if &good[p + 4..p + 8] == b"IDAT" {
                end = p + 8 + len;
            }
            p += 12 + len;
        }
        end
    };
    for cut in [9, 20, 40, idat_end - 30, idat_end - 1, idat_end + 2] {
        assert!(decode_png(&good[..cut]).is_err(), "truncated at {cut} accepted");
    }
    let mut bad_crc = good.clone();
    bad_crc[30] ^= 0x40; // inside IHDR
    assert!(decode_png(&bad_crc).unwrap_err().contains("CRC"));
}
