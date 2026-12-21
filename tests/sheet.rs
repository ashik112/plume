//! Sprite sheets: render(sheet=, anims=) writes every frame into one PNG plus a JSON of where
//! each frame is, and each frame sees its own animation's name, frame, frame count, fps and t.

use plume::codec::png::decode_png;
use plume::json::{parse, Json};
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn out_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sheet").join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn go(src: &str, out: &PathBuf, sheet: bool) -> plume::run::Outcome {
    let job = Job { src: src.into(), base_dir: PathBuf::from("."), outs: vec![out.clone()], sheet, ..Default::default() };
    run(&job, &Rc::new(RefCell::new(Assets::default())))
}

fn num(j: &Json, path: &[&str]) -> f64 {
    let mut v = j;
    for k in path {
        v = v.get(k).unwrap_or_else(|| panic!("no {} in {}", k, v.dump()));
    }
    v.as_f64().unwrap()
}

/// Alpha of the pixel at (x, y) of an RGBA image `w` wide.
fn alpha(rgba: &[u8], w: u32, x: u32, y: u32) -> u8 {
    rgba[((y * w + x) * 4 + 3) as usize]
}

#[test]
fn anims_fill_rows_and_see_their_own_frames() {
    // A bar whose width is the frame within its animation and whose row is the animation.
    let src = r#"
canvas(20, 20)
render(sheet=true, fps=10, anims=[("idle", 2), ("run", 3, 5)])
_y = 2 if anim == "idle" else 12
bar = rect(4 + 4 * frame, 4, anchor="top_left", at=(0, _y)) | fill("red")
"#;
    let png = out_dir("anims").join("hero.png");
    let r = go(src, &png, false);
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    // Longest animation sets the columns; each animation gets its own row.
    assert_eq!((w, h), (60, 40));
    // Cells start clear: no background means a transparent sheet.
    assert_eq!(alpha(&px, w, 1, 9), 0);
    // idle 0: bar 4 wide at y=2 in cell (0, 0); idle 1: 8 wide in cell (1, 0); no third idle frame.
    assert_eq!(alpha(&px, w, 2, 3), 255);
    assert_eq!(alpha(&px, w, 6, 3), 0);
    assert_eq!(alpha(&px, w, 26, 3), 255);
    assert_eq!(alpha(&px, w, 42, 3), 0);
    // run 0..2 in row 1, bars at y=12 within the cell, 4, 8 and 12 wide.
    assert_eq!(alpha(&px, w, 2, 20 + 13), 255);
    assert_eq!(alpha(&px, w, 6, 20 + 13), 0);
    assert_eq!(alpha(&px, w, 26, 20 + 13), 255);
    assert_eq!(alpha(&px, w, 29, 20 + 13), 0);
    assert_eq!(alpha(&px, w, 51, 20 + 13), 255);
    assert_eq!(alpha(&px, w, 53, 20 + 13), 0);
    assert_eq!(alpha(&px, w, 2, 20 + 3), 0);

    let j = parse(&std::fs::read_to_string(png.with_extension("json")).unwrap()).unwrap();
    assert_eq!(num(&j, &["frames", "run_2", "frame", "x"]), 40.0);
    assert_eq!(num(&j, &["frames", "run_2", "frame", "y"]), 20.0);
    assert_eq!(num(&j, &["frames", "idle_1", "duration"]), 100.0);
    assert_eq!(num(&j, &["frames", "run_0", "duration"]), 200.0);
    assert_eq!(num(&j, &["meta", "size", "w"]), 60.0);
    assert_eq!(j.get("meta").unwrap().get("image").unwrap().as_str(), Some("hero.png"));
    let tags = j.get("meta").unwrap().get("frameTags").unwrap().as_arr().unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[1].get("name").unwrap().as_str(), Some("run"));
    assert_eq!((tags[1].get("from").unwrap().as_f64(), tags[1].get("to").unwrap().as_f64()), (Some(2.0), Some(4.0)));
    assert_eq!(j.get("animations").unwrap().get("run").unwrap().as_arr().unwrap().len(), 3);
}

#[test]
fn first_pass_sees_the_first_animation() {
    // The check runs on frame 0: it must already know it is frame 0 of "idle".
    let src = r#"
render(anims=[("idle", 4, 8), ("walk", 6)])
print(anim, frame, frames, fps)
"#;
    let job = Job { src: src.into(), ..Default::default() };
    let r = run(&job, &Rc::new(RefCell::new(Assets::default())));
    assert!(r.ok, "{}", r.text);
    assert!(r.text.contains("idle 0 4 8"), "{}", r.text);
}

#[test]
fn sheet_columns_wrap_and_flag_forces_a_sheet() {
    // Seven frames, three columns: 3 rows; --sheet turns a plain animation into a sheet.
    let src = "canvas(10, 10)\nrender(frames=7)\nd = circle(4, at=(5, 5))\n";
    let png = out_dir("wrap").join("coin.png");
    let r = go(&src.replace("frames=7", "frames=7, sheet=3"), &png, false);
    assert!(r.ok, "{}", r.text);
    let (w, h, _) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    assert_eq!((w, h), (30, 30));

    let png2 = out_dir("flag").join("coin.png");
    let r = go(src, &png2, true);
    assert!(r.ok, "{}", r.text);
    let (w, h, _) = decode_png(&std::fs::read(&png2).unwrap()).unwrap();
    assert_eq!((w, h), (70, 10));
    let j = parse(&std::fs::read_to_string(png2.with_extension("json")).unwrap()).unwrap();
    assert_eq!(num(&j, &["frames", "coin_6", "frame", "x"]), 60.0);
    // No numbered frames were written.
    assert!(!out_dir("flag").join("coin_0000.png").exists());
}

#[test]
fn a_background_keeps_the_sheet_opaque() {
    let src = "canvas(10, 10, bg=\"navy\")\nrender(frames=2, sheet=true)\nd = circle(3, at=(5, 5))\n";
    let png = out_dir("bg").join("tile.png");
    let r = go(src, &png, false);
    assert!(r.ok, "{}", r.text);
    let (w, _, px) = decode_png(&std::fs::read(&png).unwrap()).unwrap();
    assert_eq!(alpha(&px, w, 0, 0), 255);
    assert_eq!(alpha(&px, w, 19, 9), 255);
}

#[test]
fn bad_anims_are_explained() {
    let cases = [
        ("render(anims=[(\"a\", 0)])", "whole number of frames"),
        ("render(anims=[(\"a\", 2), (\"a\", 3)])", "two animations are called 'a'"),
        ("render(anims=[(\"a\", 2)], frames=5)", "the anims add up to 2"),
        ("render(anims=[\"walk\"])", "a name, a frame count"),
        ("render(sheet=0)", "a column count"),
    ];
    for (src, want) in cases {
        let job = Job { src: src.into(), ..Default::default() };
        let r = run(&job, &Rc::new(RefCell::new(Assets::default())));
        assert!(!r.ok && r.text.contains(want), "{} -> {}", src, r.text);
    }
}
