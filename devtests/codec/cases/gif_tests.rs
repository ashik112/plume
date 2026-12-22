use super::util::*;
use crate::codec::gif::*;

/// Flat shapes in five colours, no anti-aliasing.
fn flat_image(w: usize, h: usize, shift: usize) -> Vec<u8> {
    let cols = [[250, 240, 220], [30, 60, 120], [200, 40, 40], [40, 160, 80], [0, 0, 0]];
    let mut img = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let c = if (x + shift) % 40 < 12 && y > h / 4 && y < h * 3 / 4 {
                cols[1]
            } else if (x as i64 - 20 - shift as i64).pow(2) + (y as i64 - 15).pow(2) < 64 {
                cols[2]
            } else if y > h - 6 {
                cols[3]
            } else if x == y {
                cols[4]
            } else {
                cols[0]
            };
            img.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    img
}

fn error_stats(a: &[u8], b: &[u8]) -> (f64, u8) {
    let (mut sum, mut max, mut n) = (0u64, 0u8, 0u64);
    for (pa, pb) in a.chunks(4).zip(b.chunks(4)) {
        for c in 0..3 {
            let d = pa[c].abs_diff(pb[c]);
            sum += d as u64;
            max = max.max(d);
            n += 1;
        }
    }
    (sum as f64 / n as f64, max)
}

#[test]
fn flat_colour_image_is_exact() {
    let (w, h) = (64, 48);
    let img = flat_image(w, h, 0);
    let gif = encode_gif(w as u32, h as u32, &[img.clone()], 10.0);
    std::fs::write(out_dir("gif").join("flat.gif"), &gif).unwrap();
    let (dw, dh, dec) = decode_gif_first_frame(&gif).unwrap();
    assert_eq!((dw, dh), (64, 48));
    assert!(dec == img);
    // Five colours fit an 8-entry table: 24 bytes of palette.
    assert_eq!(gif[10] & 7, 2);
}

#[test]
fn gradient_is_close_and_dithered_not_banded() {
    let (w, h) = (256, 64);
    let mut img = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            img.extend_from_slice(&[x as u8, (y * 4) as u8, (255 - x / 2) as u8, 255]);
        }
    }
    let gif = encode_gif(w as u32, h as u32, &[img.clone()], 10.0);
    std::fs::write(out_dir("gif").join("gradient.gif"), &gif).unwrap();
    let (_, _, dec) = decode_gif_first_frame(&gif).unwrap();
    let (mean, max) = error_stats(&img, &dec);
    // 16384 colours on a 2-D surface into 256 entries is a ~16-level grid,
    // so a per-pixel mean error near 4 is the floor, not a defect.
    println!("gradient: mean error {mean:.2}, max {max}");
    assert!(mean < 6.0 && max <= 48, "mean {mean} max {max}");
    // Averaged over 8x8 tiles the dithered result tracks the source closely,
    // which is what makes dithering hide bands.
    let (mut worst, mut total, mut n) = (0f64, 0f64, 0f64);
    for ty in 0..h / 8 {
        for tx in 0..w / 8 {
            for c in 0..3 {
                let (mut s, mut d) = (0f64, 0f64);
                for y in ty * 8..ty * 8 + 8 {
                    for x in tx * 8..tx * 8 + 8 {
                        s += img[(y * w + x) * 4 + c] as f64;
                        d += dec[(y * w + x) * 4 + c] as f64;
                    }
                }
                let e = (s - d).abs() / 64.0;
                worst = worst.max(e);
                total += e;
                n += 1.0;
            }
        }
    }
    println!("gradient: 8x8 tile mean error {:.2} average, {worst:.2} worst", total / n);
    // The worst tiles are at the gamut's corners, where no palette can
    // bracket every colour.
    assert!(total / n < 1.5 && worst < 6.0, "tile error {} / {worst}", total / n);
}

#[test]
fn ramp_reaches_black_and_white_and_keeps_flat_colours() {
    // A black-to-white ramp with a hue drift (over 256 colours), plus a flat
    // block of an arbitrary colour that must survive untouched.
    let (w, h) = (256, 48);
    let mut img = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let p = if y >= 40 && (100..160).contains(&x) {
                [93, 151, 202]
            } else {
                let tint = (y as i32 - 20) / 4;
                let v = x as i32;
                [v, (v + tint).clamp(0, 255), (v - tint).clamp(0, 255)].map(|c| c as u8)
            };
            img.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
    }
    let (_, _, dec) = decode_gif_first_frame(&encode_gif(w as u32, h as u32, &[img.clone()], 10.0)).unwrap();
    let col_mean = |x: usize| (0..40).map(|y| dec[(y * w + x) * 4] as f64).sum::<f64>() / 40.0;
    println!("ramp ends: {:.1} .. {:.1}", col_mean(0), col_mean(255));
    assert!(col_mean(0) <= 3.0 && col_mean(255) >= 252.0);
    for y in 40..h {
        for x in 100..160 {
            assert_eq!(&dec[(y * w + x) * 4..(y * w + x) * 4 + 3], &[93, 151, 202], "flat block at {x},{y}");
        }
    }
}

#[test]
fn transparency_round_trips() {
    let (w, h) = (50, 30);
    let mut img = flat_image(w, h, 3);
    for (i, p) in img.chunks_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        p[3] = if (x / 5 + y / 5) % 3 == 0 { (x * 3) as u8 % 128 } else { 128 + (y as u8) };
    }
    let gif = encode_gif(w as u32, h as u32, &[img.clone()], 10.0);
    let (_, _, dec) = decode_gif_first_frame(&gif).unwrap();
    for (s, d) in img.chunks(4).zip(dec.chunks(4)) {
        if s[3] < 128 {
            assert_eq!(d[3], 0);
        } else {
            assert_eq!(d, &[s[0], s[1], s[2], 255][..]);
        }
    }
}

#[test]
fn flat_animation_is_exact_with_merged_repeats() {
    let (w, h) = (80, 40);
    let frames = vec![flat_image(w, h, 0), flat_image(w, h, 5), flat_image(w, h, 5), flat_image(w, h, 9)];
    let gif = encode_gif(w as u32, h as u32, &frames, 10.0);
    std::fs::write(out_dir("gif").join("flat_anim.gif"), &gif).unwrap();
    assert!(gif.windows(11).any(|s| s == b"NETSCAPE2.0"));
    let (_, _, dec) = decode_gif_frames(&gif).unwrap();
    assert_eq!(dec.len(), 3, "the repeated frame is merged into its predecessor");
    assert!(dec[0].0 == frames[0] && dec[1].0 == frames[1] && dec[2].0 == frames[3]);
    assert_eq!(dec.iter().map(|f| f.1).collect::<Vec<_>>(), [10, 20, 10]);
}

#[test]
fn many_colour_animation_is_close_and_stable() {
    let (w, h) = (160, 90);
    let base = illustration(w, h, 30, false);
    let frames: Vec<Vec<u8>> = (0..6)
        .map(|f| {
            let mut img = base.clone();
            // A soft disc moving across the right half.
            let (cx, cy) = (90.0 + f as f32 * 8.0, 45.0);
            for y in 0..h {
                for x in 0..w {
                    let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                    let k = (12.0 - d).clamp(0.0, 1.0);
                    let o = (y * w + x) * 4;
                    for c in 0..3 {
                        img[o + c] = (img[o + c] as f32 * (1.0 - k) + [250.0, 120.0, 20.0][c] * k) as u8;
                    }
                }
            }
            img
        })
        .collect();
    let gif = encode_gif(w as u32, h as u32, &frames, 12.0);
    std::fs::write(out_dir("gif").join("illustration_anim.gif"), &gif).unwrap();
    let (_, _, dec) = decode_gif_frames(&gif).unwrap();
    assert_eq!(dec.len(), 6);
    for (i, (d, _)) in dec.iter().enumerate() {
        let (mean, max) = error_stats(&frames[i], d);
        println!("frame {i}: mean error {mean:.2}, max {max}");
        assert!(mean < 4.0 && max < 64, "frame {i}: mean {mean} max {max}");
    }
    // No flicker: the untouched left half is pixel-identical in every frame.
    for (d, _) in &dec[1..] {
        for y in 0..h {
            let row = y * w * 4;
            assert!(d[row..row + 60 * 4] == dec[0].0[row..row + 60 * 4], "row {y} flickers");
        }
    }
    let delays: u32 = dec.iter().map(|f| f.1 as u32).sum();
    assert_eq!(delays, 50, "6 frames at 12 fps last 0.5 s");
}

#[test]
fn rain_over_a_still_picture_is_exact_and_small() {
    // Thin streaks spread over the whole picture move every frame, so the changed rectangle
    // is the full frame; pixels that did not change are stored as "keep" and cost little.
    let (w, h) = (200, 120);
    let base = flat_image(w, h, 3);
    let frames: Vec<Vec<u8>> = (0..8)
        .map(|f| {
            let mut img = base.clone();
            for s in 0..60 {
                let x = (s * 37 + 11) % w;
                let y0 = (s * 53 + f * 9) % h;
                for dy in 0..6 {
                    let o = (((y0 + dy) % h) * w + x) * 4;
                    img[o..o + 3].copy_from_slice(&[200, 210, 255]);
                }
            }
            img
        })
        .collect();
    let gif = encode_gif(w as u32, h as u32, &frames, 12.0);
    std::fs::write(out_dir("gif").join("rain_anim.gif"), &gif).unwrap();
    let (_, _, dec) = decode_gif_frames(&gif).unwrap();
    assert_eq!(dec.len(), 8);
    for (i, (d, _)) in dec.iter().enumerate() {
        assert!(d == &frames[i], "frame {i} is not exact");
    }
    let one = encode_gif(w as u32, h as u32, &frames[..1], 12.0).len();
    println!("8 frames: {} bytes, one frame: {one} bytes", gif.len());
    // Without "keep" pixels each frame costs about a full frame (97% of 8 full frames here).
    assert!(gif.len() * 10 < one * 8 * 7, "8 frames take {} bytes, one frame {one}", gif.len());
}

#[test]
fn transparent_animation_clears_between_frames() {
    let (w, h) = (40, 20);
    let frames: Vec<Vec<u8>> = (0..3)
        .map(|f| {
            let mut img = flat_image(w, h, f * 7);
            for (i, p) in img.chunks_mut(4).enumerate() {
                if (i % w + f * 6) % 20 < 5 {
                    p[3] = 0;
                }
            }
            img
        })
        .collect();
    let gif = encode_gif(w as u32, h as u32, &frames, 10.0);
    let (_, _, dec) = decode_gif_frames(&gif).unwrap();
    assert_eq!(dec.len(), 3);
    for (f, (d, _)) in frames.iter().zip(&dec) {
        for (s, o) in f.chunks(4).zip(d.chunks(4)) {
            if s[3] < 128 {
                assert_eq!(o[3], 0);
            } else {
                assert_eq!(o, &[s[0], s[1], s[2], 255][..]);
            }
        }
    }
}

#[test]
fn delays_keep_the_average_rate() {
    let frames: Vec<Vec<u8>> = (0..30).map(|i| vec![i as u8 * 8, 0, 0, 255]).collect();
    let (_, _, dec) = decode_gif_frames(&encode_gif(1, 1, &frames, 30.0)).unwrap();
    let d: Vec<u16> = dec.iter().map(|f| f.1).collect();
    assert_eq!(d.iter().map(|&x| x as u32).sum::<u32>(), 100);
    assert!(d.iter().all(|&x| x == 3 || x == 4), "{d:?}");
    let (_, _, dec) = decode_gif_frames(&encode_gif(1, 1, &frames[..7], 7.0)).unwrap();
    assert_eq!(dec.iter().map(|f| f.1 as u32).sum::<u32>(), 100);
}

#[test]
fn degenerate_inputs_do_not_panic() {
    for gif in [
        encode_gif(3, 3, &[], 10.0),
        encode_gif(3, 3, &[vec![1, 2, 3]], 10.0),
        encode_gif(2, 2, &[vec![0; 16]], f64::NAN),
        encode_gif(1, 1, &[vec![9, 9, 9, 255]], -1.0),
    ] {
        assert!(decode_gif_frames(&gif).is_ok());
    }
    // Over GIF's size limit: cropped to 65535 columns, rows kept aligned.
    let wide: Vec<u8> = (0..70_000 * 2).flat_map(|i| [(i % 70_000 / 600) as u8,(i / 70_000) as u8 * 200, 0, 255]).collect();
    let (w, h, dec) = decode_gif_first_frame(&encode_gif(70_000, 2, &[wide.clone()], 10.0)).unwrap();
    assert_eq!((w, h), (65_535, 2));
    assert_eq!(&dec[65_535 * 4..65_535 * 4 + 4], &wide[70_000 * 4..70_000 * 4 + 4]);
    // Noise in exactly 256 colours: an exact palette, and an LZW stream that
    // crosses many table resets.
    let mut rng = Rng::new(9);
    let noise: Vec<u8> =
        (0..300 * 200).flat_map(|_| [rng.byte() & 0xE0, rng.byte() & 0xE0, rng.byte() & 0xC0, 255]).collect();
    let gif = encode_gif(300, 200, &[noise.clone()], 10.0);
    let (_, _, dec) = decode_gif_first_frame(&gif).unwrap();
    assert!(dec == noise);
}
