//! Pixel art: render(pixel=) draws on a grid of art pixels with hard edges, snaps colours to a
//! palette, scales up in whole blocks, and works for PNG, GIF, SVG and sprite sheets.

use plume::codec::png::decode_png;
use plume::json::parse;
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

fn out_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("pixel").join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn go(src: &str, outs: &[PathBuf]) -> plume::run::Outcome {
    let job = Job { src: src.into(), base_dir: PathBuf::from("."), outs: outs.to_vec(), ..Default::default() };
    run(&job, &Rc::new(RefCell::new(Assets::default())))
}

/// Every pixel is fully clear or fully opaque, and each `k` x `k` block is one colour.
fn assert_hard_blocks(px: &[u8], w: u32, h: u32, k: u32) {
    for (i, p) in px.chunks(4).enumerate() {
        assert!(p[3] == 0 || p[3] == 255, "pixel {} has alpha {}", i, p[3]);
    }
    for y in 0..h {
        for x in 0..w {
            let (bx, by) = (x / k * k, y / k * k);
            let a = ((y * w + x) * 4) as usize;
            let b = ((by * w + bx) * 4) as usize;
            assert_eq!(px[a..a + 4], px[b..b + 4], "({}, {}) differs from its block's corner", x, y);
        }
    }
}

const SCENE: &str = r##"
canvas(40, 30)
render(pixel=2, scale=3, palette=["#1d2b53", "#ff004d", "#ffec27", "#fff1e8"], transparent=true)
a = circle(9, at=(14, 15)) | fill(linear("#ff8080", "#a00020")) | stroke("#1d2b53", w=2)
b = rect(14, 10, r=3, rot=30, at=(30, 12)) | fill("gold") | shadow(dx=1, dy=2, blur=3, color="#1d2b53")
c = star(5, 6, at=(30, 24)) | fill("#fff")
"##;

#[test]
fn shadows_and_glows_are_flat() {
    // A soft shadow and glow would add dozens of shades; flat ones add a few.
    let src = "canvas(32, 32, bg=\"#102030\")\nrender(pixel=true, scale=2)\ns = circle(8, at=(16, 16)) | fill(\"#ffcc00\") | glow(6, color=\"#ff6600\") | shadow(dx=2, dy=3, blur=4, color=\"black\")\n";
    let png = out_dir("flat").join("art.png");
    let r = go(src, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    assert_hard_blocks(&px, w, h, 2);
    let used: HashSet<[u8; 3]> = px.chunks(4).map(|p| [p[0], p[1], p[2]]).collect();
    assert!(used.len() <= 6, "{} colours: {:?}", used.len(), used);
}

#[test]
fn edges_are_hard_and_colours_come_from_the_palette() {
    let png = out_dir("hard").join("art.png");
    let r = go(SCENE, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    // A 20 x 15 grid (2 canvas units per art pixel), each art pixel 6 x 6 (2 x scale 3).
    assert_eq!((w, h), (120, 90));
    assert_hard_blocks(&px, w, h, 6);
    let pal: HashSet<[u8; 3]> = [[0x1d, 0x2b, 0x53], [0xff, 0x00, 0x4d], [0xff, 0xec, 0x27], [0xff, 0xf1, 0xe8]].into_iter().collect();
    let used: HashSet<[u8; 3]> = px.chunks(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect();
    assert!(used.is_subset(&pal), "colours outside the palette: {:?}", used.difference(&pal).collect::<Vec<_>>());
    assert!(used.len() >= 3, "{:?}", used);
    assert!(r.text.contains("pixel art: 20 x 15 art pixels, each 6 x 6 px, 4 colours"), "{}", r.text);
}

#[test]
fn without_a_palette_edges_are_still_hard() {
    let src = "canvas(16, 16)\nrender(pixel=true, scale=4)\nd = circle(5.3, at=(8, 8), rot=17) | fill(\"teal\")\nl = line([(1, 1), (15, 9)], w=1.4)\n";
    let png = out_dir("nopal").join("art.png");
    let r = go(src, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    assert_eq!((w, h), (64, 64));
    assert_hard_blocks(&px, w, h, 4);
    // No blends at the edges and no dither: only the background, the fill and the line's ink.
    let used: HashSet<[u8; 3]> = px.chunks(4).map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(used.len(), 3, "{:?}", used);
    assert!(used.contains(&[0, 128, 128]) && used.contains(&[255, 255, 255]), "{:?}", used);
}

#[test]
fn a_counted_palette_is_chosen_from_the_picture() {
    let src = SCENE.replace("palette=[\"#1d2b53\", \"#ff004d\", \"#ffec27\", \"#fff1e8\"]", "palette=3");
    let png = out_dir("count").join("art.png");
    let r = go(&src, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    let (_, _, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    let used: HashSet<[u8; 3]> = px.chunks(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect();
    assert!(used.len() <= 3, "{:?}", used);
}

#[test]
fn a_sprite_sheet_in_pixel_art() {
    let src = r##"
canvas(16, 16)
render(pixel=true, scale=2, sheet=true, anims=[("idle", 2), ("run", 3, 12)])
body = rect(6 + 2 * frame, 8, at=(8, 9)) | fill("#3d7dd8") | stroke("#222", w=1)
"##;
    let png = out_dir("sheet").join("hero.png");
    let r = go(src, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    // Three columns (the longest animation), two rows, cells of 16 x 16 art pixels at 2 x 2.
    assert_eq!((w, h), (96, 64));
    assert_hard_blocks(&px, w, h, 2);
    let j = parse(&std::fs::read_to_string(png.with_extension("json")).unwrap()).unwrap();
    let x = j.get("frames").and_then(|f| f.get("run_2")).and_then(|f| f.get("frame")).and_then(|f| f.get("x")).and_then(|x| x.as_f64());
    assert_eq!(x, Some(64.0));
}

#[test]
fn gif_and_svg_outputs() {
    let d = out_dir("formats");
    let (gif, svg) = (d.join("art.gif"), d.join("art.svg"));
    let r = go(SCENE, &[gif.clone(), svg.clone()]);
    assert!(r.ok, "{}", r.text);
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));
    let s = std::fs::read_to_string(&svg).unwrap();
    // The grid as squares, one path per colour, drawn with crisp edges at the canvas size.
    assert!(s.contains("viewBox=\"0 0 20 15\"") && s.contains("crispEdges") && s.contains("width=\"40\""), "{}", &s[..200.min(s.len())]);
    assert!(s.matches("<path").count() <= 4);
}

#[test]
fn animated_numbered_frames_are_pixel_art_too() {
    let src = "canvas(10, 10)\nrender(pixel=true, scale=3, frames=3)\nd = circle(2 + frame, at=(5, 5))\n";
    let png = out_dir("frames").join("dot.png");
    let r = go(src, &[png.clone()]);
    assert!(r.ok, "{}", r.text);
    for f in 0..3 {
        let fp = out_dir("frames").join(format!("dot_{:04}.png", f));
        let (w, h, px) = decode_png(&std::fs::read(&fp).unwrap()).unwrap();
        assert_eq!((w, h), (30, 30));
        assert_hard_blocks(&px, w, h, 3);
    }
}

#[test]
fn bad_pixel_settings_are_explained() {
    let cases = [
        ("render(pixel=0)", "pixel= is true"),
        ("render(pixel=\"big\")", "pixel= is true"),
        ("render(palette=\"pico8\")", "add pixel=true"),
        ("render(pixel=true, palette=\"pico9\")", "did you mean \"pico8\""),
        ("render(pixel=true, palette=1)", "a number of colours from 2 to 256"),
        ("render(pixel=true, palette=[\"red\"])", "from 2 to 256 colours"),
        ("render(pixel=true, palette=[\"red\", \"nope\"])", "palette="),
        ("render(pixel=true, dither=\"yes\")", "dither must be true or false"),
        ("canvas(4000, 4000)\nrender(pixel=0.1)", "raise pixel="),
    ];
    for (src, want) in cases {
        let r = go(src, &[]);
        assert!(!r.ok && r.text.contains(want), "{} -> {}", src, r.text);
    }
}
