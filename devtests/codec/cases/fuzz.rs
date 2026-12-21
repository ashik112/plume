//! Seeded mutation fuzzing: decoders must return Ok or Err, never panic.

use super::util::*;
use crate::codec::deflate::*;
use crate::codec::gif::*;
use crate::codec::png::*;

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut v = base.to_vec();
    let rounds = 1 + rng.below(3);
    for _ in 0..rounds {
        let len = v.len();
        match rng.below(6) {
            0 if len > 0 => {
                let i = rng.below(len);
                v[i] = rng.byte();
            }
            1 if len > 0 => {
                let i = rng.below(len);
                v[i] ^= 1 << rng.below(8);
            }
            2 => v.truncate(rng.below(len + 1)),
            3 => {
                let i = rng.below(len + 1);
                let n = 1 + rng.below(16);
                let ins = rng.bytes(n);
                v.splice(i..i, ins);
            }
            4 if len > 2 => {
                let i = rng.below(len);
                let n = rng.below(len - i).min(64);
                v.drain(i..i + n);
            }
            _ if len > 0 => {
                let i = rng.below(len);
                let n = (1 + rng.below(32)).min(len - i);
                v[i..i + n].iter_mut().for_each(|b| *b = rng.byte());
            }
            _ => {}
        }
    }
    v
}

/// Recomputes chunk CRCs so mutated chunk bodies get past the CRC check and
/// into the parsers behind it.
fn fix_crcs(png: &mut [u8]) {
    let mut p = 8;
    while p + 12 <= png.len() {
        let len = u32::from_be_bytes([png[p], png[p + 1], png[p + 2], png[p + 3]]) as usize;
        if p + 12 + len > png.len() {
            break;
        }
        let crc = crc32_update(crc32(&png[p + 4..p + 8]), &png[p + 8..p + 8 + len]);
        png[p + 8 + len..p + 12 + len].copy_from_slice(&crc.to_be_bytes());
        p += 12 + len;
    }
}

#[test]
fn zlib_decompress_survives_mutations() {
    let mut rng = Rng::new(0xDEF1A7E);
    let text: Vec<u8> = b"Plume draws pictures. ".iter().cycle().take(3000).copied().collect();
    let mut mixed = illustration(64, 64, 5, true);
    mixed.extend(rng.bytes(2000));
    let bases = [
        zlib_compress(&mixed),
        zlib_compress(&text),
        zlib_compress(b"hi"),
        zlib_compress(&rng.bytes(3000)),
        zlib_compress(&[]),
    ];
    let (mut ok, mut err) = (0, 0);
    for i in 0..6000 {
        let input = if i % 5 == 4 {
            // Pure noise behind a valid header.
            let mut v = vec![0x78, 0x9C];
            let n = rng.below(400);
            v.extend(rng.bytes(n));
            v
        } else {
            mutate(&mut rng, &bases[i % bases.len()])
        };
        match zlib_decompress_limited(&input, 1 << 20) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    println!("zlib fuzz: {ok} ok, {err} err");
    assert!(err > 4000);
}

#[test]
fn decode_png_survives_mutations() {
    let mut rng = Rng::new(0x9E57);
    let img = illustration(23, 17, 8, true);
    let bases = [
        encode_png(23, 17, &img, true),
        encode_png(23, 17, &img, false),
        encode_apng(23, 17, &[img.clone(), illustration(23, 17, 9, true)], 10.0, true),
    ];
    let (mut ok, mut err) = (0, 0);
    for i in 0..6000 {
        let mut input = mutate(&mut rng, &bases[i % bases.len()]);
        if i % 2 == 0 {
            fix_crcs(&mut input);
        }
        match decode_png(&input) {
            Ok((w, h, px)) => {
                assert_eq!(px.len(), w as usize * h as usize * 4);
                ok += 1;
            }
            Err(_) => err += 1,
        }
    }
    println!("png fuzz: {ok} ok, {err} err");
    assert!(err > 1000);
}

/// Structurally plausible PNGs with random headers, palettes and pixel data,
/// to reach the unfilter and sample-expansion code with odd sizes.
#[test]
fn decode_png_survives_random_headers_and_data() {
    let mut rng = Rng::new(0x5EED);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..3000 {
        let (w, h) = (1 + rng.below(40) as u32, 1 + rng.below(40) as u32);
        let depth = [1u8, 2, 4, 8, 16, 3][rng.below(6)];
        let color = [0u8, 2, 3, 4, 6, 1][rng.below(6)];
        let interlace = (rng.below(5) == 0) as u8 + (rng.below(20) == 0) as u8;
        let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[depth, color, 0, 0, interlace]);
        chunk(&mut png, b"IHDR", &ihdr);
        if rng.below(4) != 0 {
            let n = rng.below(300) * if rng.below(4) == 0 { 1 } else { 3 };
            chunk(&mut png, b"PLTE", &rng.bytes(n));
        }
        if rng.below(2) == 0 {
            let n = rng.below(10);
            chunk(&mut png, b"tRNS", &rng.bytes(n));
        }
        // Mostly the right amount of data for the (claimed) format, with
        // filter bytes in place; sometimes a bit short or long.
        let ch = match color {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let row = (w as usize * ch * depth as usize).div_ceil(8) + 1;
        let size = match rng.below(4) {
            0 => (row * h as usize).saturating_sub(1 + rng.below(row)),
            1 => row * h as usize + rng.below(5000),
            _ => row * h as usize,
        };
        let mut raw = rng.bytes(size);
        let bad_filters = rng.below(8) == 0;
        raw.iter_mut().step_by(row).for_each(|b| *b %= if bad_filters { 7 } else { 5 });
        chunk(&mut png, b"IDAT", &zlib_compress(&raw));
        chunk(&mut png, b"IEND", &[]);
        match decode_png(&png) {
            Ok((dw, dh, px)) => {
                assert_eq!(px.len(), dw as usize * dh as usize * 4);
                ok += 1;
            }
            Err(_) => err += 1,
        }
    }
    println!("png structured fuzz: {ok} ok, {err} err");
    assert!(ok > 100 && err > 100);
}

#[test]
fn gif_decoder_survives_mutations() {
    let mut rng = Rng::new(0x61F);
    let frames = vec![illustration(30, 20, 1, true), illustration(30, 20, 2, true)];
    let bases = [encode_gif(30, 20, &frames, 10.0), encode_gif(30, 20, &frames[..1], 10.0)];
    for i in 0..3000 {
        let input = mutate(&mut rng, &bases[i % 2]);
        let _ = decode_gif_frames(&input);
    }
}
