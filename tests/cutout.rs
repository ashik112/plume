//! Shadows, glows, lights, inner shadows and bevels on pictures with see-through parts: they follow
//! what the picture shows, not the box it sits in.

use plume::codec::png::{decode_png, encode_png};
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Draws `body` on a white canvas of 100 x 100 units, a pixel each, with three pictures of 40 x 40 at
/// hand: cut.png, red, solid in its left half, half see-through in the quarter at the top right
/// and clear below it; full.png, all solid red; and faint.png, red at an even alpha of 0.4. Returns the red, green and blue at a point.
fn draw(name: &str, body: &str) -> impl Fn(usize, usize) -> [u8; 3] {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cutout").join(name);
    std::fs::create_dir_all(&d).unwrap();
    let pic = |alpha: &dyn Fn(usize, usize) -> u8| (0..1600).flat_map(|i| [255, 0, 0, alpha(i % 40, i / 40)]).collect::<Vec<u8>>();
    let cut = pic(&|x, y| if x < 20 { 255 } else if y < 20 { 128 } else { 0 });
    std::fs::write(d.join("cut.png"), encode_png(40, 40, &cut, true)).unwrap();
    std::fs::write(d.join("full.png"), encode_png(40, 40, &pic(&|_, _| 255), true)).unwrap();
    std::fs::write(d.join("faint.png"), encode_png(40, 40, &pic(&|_, _| 102), true)).unwrap();
    let out = d.join("out.png");
    let job = Job { src: format!("canvas(100, 100, bg=\"white\")\n{}\n", body), base_dir: d, outs: vec![out.clone()], ..Default::default() };
    let r = run(&job, &Rc::new(RefCell::new(Assets::default())));
    assert!(r.ok, "{}", r.text);
    let (w, _, px) = decode_png(&std::fs::read(&out).unwrap()).unwrap();
    move |x, y| {
        let i = (y * w as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2]]
    }
}

const WHITE: [u8; 3] = [255; 3];
const RED: [u8; 3] = [255, 0, 0];

#[test]
fn a_shadow_falls_where_the_picture_is_solid() {
    // The shadow lies 50 to the right of the picture, clear of it.
    let at = draw("plain", "p = image(\"cut.png\", w=40, at=(25, 50)) | shadow(dx=50, dy=0, blur=0, color=\"black\")");
    assert_eq!(at(65, 50), [0; 3], "under the solid half");
    assert_eq!(at(85, 60), WHITE, "under the clear quarter");
    let half = at(85, 40)[0];
    assert!((half as i32 - 127).abs() <= 1, "under the half see-through quarter: {}", half);
}

#[test]
fn it_turns_and_shrinks_with_the_picture() {
    // Turned a quarter and halved: the solid half is up, the clear quarter down on the left.
    let at = draw("turned", "p = image(\"cut.png\", w=40, at=(25, 50), rot=90) | scale(0.5) | shadow(dx=50, dy=0, blur=0, color=\"black\")");
    assert_eq!(at(75, 45), [0; 3]);
    assert_eq!(at(70, 55), WHITE);
    let half = at(80, 55)[0];
    assert!((half as i32 - 127).abs() <= 1, "{}", half);
}

#[test]
fn every_shadow_and_the_glow_follow_it() {
    let at = draw("many", "p = image(\"cut.png\", w=40, at=(50, 50)) | shadow(dx=0, dy=40, blur=0, color=\"blue\") | shadow(dx=40, dy=0, blur=0, color=\"black\") | glow(4, \"lime\")");
    assert_eq!(at(40, 90), [0, 0, 255], "the first shadow");
    assert_eq!(at(60, 95), WHITE, "the first shadow's clear quarter");
    assert_eq!(at(75, 65), [0; 3], "the second shadow");
    assert_eq!(at(95, 65), WHITE, "the second shadow's clear quarter");
    assert!(at(28, 50)[0] < 200, "a glow beside the solid half: {:?}", at(28, 50));
    assert_eq!(at(62, 64), WHITE, "no glow in the clear quarter's middle");
}

#[test]
fn a_solid_picture_casts_the_shadow_of_its_box() {
    let style = "| shadow(dx=7, dy=9, blur=6) | glow(5, \"orange\")";
    let a = draw("solid", &format!("p = image(\"full.png\", w=40, at=(50, 50), rot=20) {}", style));
    let b = draw("box", &format!("p = rect(40, 40, at=(50, 50), rot=20) | fill(\"#f00\") {}", style));
    for y in 0..100 {
        for x in 0..100 {
            assert_eq!(a(x, y), b(x, y), "({}, {})", x, y);
        }
    }
}

#[test]
fn light_passes_the_clear_parts() {
    // A lamp above the lower half of the picture, which is solid on its left and clear on its right.
    let scene = |pic: &str| format!("bg = rect(100, 100, at=(50, 50)) | fill(\"white\")\nl = light(at=(50, 5), radius=200, size=1, shadow=1, fade=0)\nambient(0.1)\np = image(\"{}\", w=40, at=(50, 40)) | intersect(rect(40, 20, at=(50, 50))) | cast()", pic);
    let (cut, full) = (draw("lit", &scene("cut.png")), draw("unlit", &scene("full.png")));
    assert_eq!(cut(40, 80), full(40, 80), "both solid on the left");
    assert!(full(60, 80)[0] < 100, "behind the solid picture: {:?}", full(60, 80));
    assert!(cut(60, 80)[0] > 200, "behind the clear part: {:?}", cut(60, 80));
}

#[test]
fn an_inner_shadow_follows_the_edge_of_the_solid_part() {
    // The outside, moved 5 to the left, comes in over the last 5 of the solid half (30 to 50) where
    // the clear quarter lies beside it.
    let at = draw("inner", "p = image(\"cut.png\", w=40, at=(50, 50)) | inner(dx=-5, dy=0, blur=0, color=\"black\")");
    assert_eq!(at(47, 60), [0; 3], "beside the clear quarter");
    assert_eq!(at(42, 60), RED, "further in");
    assert_eq!(at(60, 60), WHITE, "the clear quarter");
}

#[test]
fn a_bevel_follows_the_edge_of_the_solid_part() {
    // Lit from the top left, so an edge facing right is dark; (40, 58) is 10 from the nearest edge.
    let at = draw("bevel", "p = image(\"cut.png\", w=40, at=(50, 50)) | bevel(6)");
    assert!(at(48, 58)[0] < 255, "the rim beside the clear quarter: {:?}", at(48, 58));
    assert_eq!(at(40, 58), RED, "flat further in");
    assert_eq!(at(60, 60), WHITE, "the clear quarter");
}

#[test]
fn both_turn_shrink_and_crop_with_the_picture() {
    // Turned a quarter and halved: the solid half is up (40 to 50), the clear quarter down on the
    // left, which is all of the lower half that is kept. The stroke stays on the outline.
    let at = |style: &str| draw("inner_turned", &format!("p = image(\"cut.png\", w=40, at=(25, 50), rot=90) | scale(0.5) | intersect(rect(10, 20, at=(20, 50))) | {} | stroke(\"blue\", 2)", style));
    let inner = at("inner(dx=0, dy=-3, blur=0, color=\"black\")");
    assert_eq!(inner(20, 48), [0; 3]);
    assert_eq!(inner(20, 44), RED);
    assert_eq!(inner(20, 55), WHITE);
    assert_eq!(inner(15, 55), [0, 0, 255]);
    let bevel = at("bevel(3)");
    assert!(bevel(20, 48)[0] < 255, "an edge facing down is dark: {:?}", bevel(20, 48));
    assert_eq!(bevel(20, 55), WHITE);
}

#[test]
fn a_picture_faint_all_over_keeps_the_edges_of_its_box() {
    for style in ["inner(dx=3, dy=4, blur=6)", "bevel(6)"] {
        let a = draw("faint_in", &format!("p = image(\"faint.png\", w=40, at=(50, 50)) | {}", style));
        let b = draw("faint_box", &format!("p = rect(40, 40, at=(50, 50)) | fill((1, 0, 0, 0.4)) | {}", style));
        for y in 0..100 {
            for x in 0..100 {
                assert_eq!(a(x, y), b(x, y), "{} ({}, {})", style, x, y);
            }
        }
    }
}

#[test]
fn a_solid_picture_has_the_inner_shadow_and_bevel_of_its_box() {
    for style in ["inner(dx=3, dy=4, blur=6)", "bevel(6)"] {
        let a = draw("solid_in", &format!("p = image(\"full.png\", w=40, at=(50, 50), rot=20) | {}", style));
        let b = draw("box_in", &format!("p = rect(40, 40, at=(50, 50), rot=20) | fill(\"#f00\") | {}", style));
        for y in 0..100 {
            for x in 0..100 {
                assert_eq!(a(x, y), b(x, y), "{} ({}, {})", style, x, y);
            }
        }
    }
}
