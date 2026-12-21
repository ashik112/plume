//! Speed and ratio report. Ignored by default; run with
//! `cargo test --profile perf -- --ignored --nocapture speed_report`.

use super::util::*;
use crate::codec::deflate::*;
use crate::codec::gif::encode_gif;
use crate::codec::png::*;
use std::time::Instant;

fn best_of<T>(runs: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..runs {
        let t = Instant::now();
        let r = f();
        best = best.min(t.elapsed().as_secs_f64());
        out = Some(r);
    }
    (out.expect("runs > 0"), best)
}

#[test]
#[ignore]
fn speed_report() {
    let (w, h) = (1920usize, 1080usize);
    let img = illustration(w, h, 42, false);
    let raw = (w * h * 4) as f64;
    let mb = raw / 1e6;

    let (png, t) = best_of(3, || encode_png(w as u32, h as u32, &img, true));
    println!(
        "encode_png RGBA 1920x1080: {} bytes, ratio {:.1}:1, {:.1} ms, {:.0} MB/s",
        png.len(),
        raw / png.len() as f64,
        t * 1e3,
        mb / t
    );
    let (png_rgb, t) = best_of(3, || encode_png(w as u32, h as u32, &img, false));
    println!(
        "encode_png RGB  1920x1080: {} bytes, ratio {:.1}:1, {:.1} ms, {:.0} MB/s",
        png_rgb.len(),
        raw / png_rgb.len() as f64,
        t * 1e3,
        mb / t
    );
    let (_, t) = best_of(3, || decode_png(&png).expect("decode"));
    println!("decode_png RGBA 1920x1080: {:.1} ms, {:.0} MB/s of pixels", t * 1e3, mb / t);

    // Deflate alone, on the filtered scanlines the PNG encoder produced.
    let idat: Vec<u8> = chunks(&png).into_iter().filter(|(k, _)| k == b"IDAT").flat_map(|(_, d)| d).collect();
    let filtered = zlib_decompress(&idat).expect("inflate");
    let (z, tz) = best_of(3, || zlib_compress(&filtered));
    let (_, ti) = best_of(3, || zlib_decompress(&z).expect("inflate"));
    let fmb = filtered.len() as f64 / 1e6;
    println!(
        "zlib_compress filtered stream: {} -> {} bytes, {:.0} MB/s; inflate {:.0} MB/s",
        filtered.len(),
        z.len(),
        fmb / tz,
        fmb / ti
    );
    let path = out_dir("perf").join("filtered.raw");
    std::fs::write(&path, &filtered).expect("write");
    let reply = python("zlib_ref.py", &["bench".into(), path_arg(&path)]);
    let mut parts = reply.split_whitespace();
    let ref_len: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(f64::NAN);
    let ref_t: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(f64::NAN);
    println!(
        "CPython zlib level 6 on the same stream: {} bytes, {:.0} MB/s (ours is {:+.2}% size)",
        ref_len,
        fmb / ref_t,
        (z.len() as f64 / ref_len - 1.0) * 100.0
    );

    let (gif, t) = best_of(1, || encode_gif(w as u32, h as u32, &[img.clone()], 10.0));
    println!("encode_gif 1920x1080 still: {} bytes, {:.0} ms", gif.len(), t * 1e3);
    let small: Vec<Vec<u8>> = (0..24).map(|i| illustration(480, 270, 50 + (i / 6), false)).collect();
    let (gif, t) = best_of(1, || encode_gif(480, 270, &small, 12.0));
    println!("encode_gif 480x270 x24 frames: {} bytes, {:.0} ms", gif.len(), t * 1e3);
    let (apng, t) = best_of(1, || encode_apng(480, 270, &small, 12.0, false));
    println!("encode_apng 480x270 x24 frames: {} bytes, {:.0} ms", apng.len(), t * 1e3);
}
