//! Pencil tools: pencil() strokes stay along their line and taper, hatch() shades inside its part
//! and fades, and both refuse amounts of strokes that would hang or exhaust memory.

use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Renders `src` (no background, so the canvas is clear where nothing is drawn); the image is
/// 100 x 100 at scale 1 for these scenes.
fn draw(src: &str) -> (u32, u32, Vec<u8>) {
    let job = Job { src: format!("canvas(100, 100)\nrender(transparent=true)\n{}", src), base_dir: PathBuf::from("."), keep_image: true, ..Default::default() };
    let r = run(&job, &Rc::new(RefCell::new(Assets::default())));
    assert!(r.ok, "{}", r.text);
    r.image.expect("an image")
}

fn ink(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> f64 {
    img.2[((y * img.0 + x) * 4 + 3) as usize] as f64 / 255.0
}

/// Total ink in a box of pixels.
fn ink_in(img: &(u32, u32, Vec<u8>), x0: u32, y0: u32, x1: u32, y1: u32) -> f64 {
    let mut s = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            s += ink(img, x, y);
        }
    }
    s
}

#[test]
fn hatching_stays_inside_its_part() {
    let img = draw("h = circle(30, at=(50, 50)) | hatch(tone=0.8, cross=true)");
    let mut total = 0.0;
    for y in 0..100 {
        for x in 0..100 {
            let a = ink(&img, x, y);
            total += a;
            if a > 0.0 {
                let d = ((x as f64 + 0.5 - 50.0).powi(2) + (y as f64 + 0.5 - 50.0).powi(2)).sqrt();
                assert!(d <= 31.0, "ink at ({}, {}), {:.1} from the centre of a circle of 30", x, y, d);
            }
        }
    }
    // Shaded, but not solid: paper shows between the strokes.
    let area = std::f64::consts::PI * 900.0;
    assert!(total > 0.25 * area && total < 0.9 * area, "ink {:.0} over {:.0}", total, area);
}

#[test]
fn a_fade_runs_from_one_tone_to_the_other() {
    // Strokes across the fade and along it: both light on the left and dark on the right.
    for angle in [90, 0] {
        let img = draw(&format!("h = rect(90, 90, at=(50, 50)) | hatch(angle={}, tone=(0.05, 0.9), fade=0)", angle));
        let (l, r) = (ink_in(&img, 5, 5, 35, 95), ink_in(&img, 65, 5, 95, 95));
        assert!(r > 3.0 * l, "angle {}: left {:.0}, right {:.0}", angle, l, r);
    }
}

#[test]
fn more_tone_and_cross_hatching_give_more_ink() {
    let light = ink_in(&draw("h = rect(80, 80, at=(50, 50)) | hatch(tone=0.3)"), 0, 0, 100, 100);
    let dark = ink_in(&draw("h = rect(80, 80, at=(50, 50)) | hatch(tone=0.8)"), 0, 0, 100, 100);
    let cross = ink_in(&draw("h = rect(80, 80, at=(50, 50)) | hatch(tone=0.8, cross=true)"), 0, 0, 100, 100);
    assert!(dark > 1.5 * light && cross > dark, "{:.0} {:.0} {:.0}", light, dark, cross);
}

#[test]
fn a_pencil_line_follows_its_path_and_tapers() {
    let img = draw("l = line([(10, 50), (90, 50)], w=4) | pencil(taper=0.4)");
    for y in 0..100 {
        for x in 0..100 {
            if ink(&img, x, y) > 0.0 {
                assert!((40..60).contains(&y) && (7..93).contains(&x), "ink at ({}, {})", x, y);
            }
        }
    }
    // Thinner near the ends than in the middle.
    let (end, mid) = (ink_in(&img, 12, 40, 16, 60), ink_in(&img, 48, 40, 52, 60));
    assert!(end < 0.7 * mid, "end {:.1}, middle {:.1}", end, mid);
}

#[test]
fn a_lash_comes_to_a_point() {
    // taper=(0, 1): full width at the root, narrowing all the way to the tip.
    let img = draw("l = line([(20, 50), (80, 50)], w=6) | pencil(taper=(0, 1), wobble=0)");
    let (root, tip) = (ink_in(&img, 22, 40, 28, 60), ink_in(&img, 72, 40, 78, 60));
    assert!(tip < 0.45 * root, "root {:.1}, tip {:.1}", root, tip);
}

#[test]
fn pencil_outlines_any_shape_and_writes_text() {
    let ring = draw("c = circle(30, at=(50, 50)) | pencil()");
    // Round the edge, nothing in the middle.
    assert!(ink_in(&ring, 45, 15, 55, 25) > 2.0);
    assert_eq!(ink_in(&ring, 40, 40, 60, 60), 0.0);
    let word = draw("t = text(\"AB\", size=40, at=(50, 50)) | pencil(w=2)");
    assert!(ink_in(&word, 0, 0, 100, 100) > 50.0);
}

#[test]
fn the_seed_changes_the_strokes_and_only_the_seed() {
    let a = draw("h = circle(30, at=(50, 50)) | hatch(seed=1)");
    let b = draw("h = circle(30, at=(50, 50)) | hatch(seed=1)");
    let c = draw("h = circle(30, at=(50, 50)) | hatch(seed=2)");
    assert_eq!(a.2, b.2);
    assert_ne!(a.2, c.2);
}

#[test]
fn too_many_strokes_are_refused() {
    let cases = [
        ("h = rect(4000, 4000) | hatch(gap=0.5)", "at most 50000"),
        ("h = line([(0, 0), (10, 0)]) | pencil() | grid(300, 300, 1, 1)", "at most 50000"),
        ("h = rect(10, 10) | hatch(tone=0.9) | hatch(tone=0.9) | grid(100, 100, 1, 1)", "at most 50000"),
    ];
    for (src, want) in cases {
        let job = Job { src: src.into(), ..Default::default() };
        let r = run(&job, &Rc::new(RefCell::new(Assets::default())));
        assert!(!r.ok && r.text.contains(want), "{} -> {}", src, r.text);
    }
}

#[test]
fn feather_fades_the_edge_and_keeps_the_texture() {
    // A solid square: nothing at its outline, full strength well inside, and a ramp between.
    let plain = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\")");
    let soft = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\") | feather(12)");
    assert!(ink(&plain, 11, 50) > 0.95);
    assert!(ink(&soft, 11, 50) < 0.15, "edge {}", ink(&soft, 11, 50));
    assert!(ink(&soft, 17, 50) > 0.2 && ink(&soft, 17, 50) < 0.9, "ramp {}", ink(&soft, 17, 50));
    assert!(ink(&soft, 50, 50) > 0.95 && ink(&soft, 30, 50) > 0.95);
    // It does not grow past the outline, as a blur would.
    assert_eq!(ink(&soft, 8, 50), 0.0);
    // A streak fill keeps its streaks inside: neighbouring rows still differ as much as unfeathered.
    let rough = |img: &(u32, u32, Vec<u8>)| (30..70).map(|y| (ink(img, 50, y) - ink(img, 50, y + 1)).abs()).sum::<f64>();
    let a = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"streak\")");
    let b = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"streak\") | feather(12)");
    assert!(rough(&b) > 0.9 * rough(&a), "texture kept: {} vs {}", rough(&b), rough(&a));
    // A hatched area fades toward its edge too.
    let h = draw("h = rect(80, 80, at=(50, 50)) | hatch(tone=0.8, cross=true) | feather(15)");
    assert!(ink_in(&h, 11, 20, 15, 80) < 0.4 * ink_in(&h, 45, 20, 49, 80));
}

#[test]
fn a_smudge_is_a_soft_tone_not_lines() {
    // Streaks along x leave bare paper between them; a smudge covers most of the area, and from
    // one row to the next it changes far less than streaks do, while along a row it stays alike.
    let streak = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"streak\", angle=0)");
    let smudge = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"smudge\", angle=0)");
    let bare = |img: &(u32, u32, Vec<u8>)| (20..80).flat_map(|y| (20..80).map(move |x| (x, y))).filter(|&(x, y)| ink(img, x, y) < 0.1).count();
    assert!(bare(&smudge) * 4 < bare(&streak), "bare pixels: smudge {}, streak {}", bare(&smudge), bare(&streak));
    let across = |img: &(u32, u32, Vec<u8>)| (20..80).flat_map(|x| (20..79).map(move |y| (x, y))).map(|(x, y)| (ink(img, x, y) - ink(img, x, y + 1)).abs()).sum::<f64>();
    let along = |img: &(u32, u32, Vec<u8>)| (20..79).flat_map(|x| (20..80).map(move |y| (x, y))).map(|(x, y)| (ink(img, x, y) - ink(img, x + 1, y)).abs()).sum::<f64>();
    assert!(across(&smudge) < 0.6 * across(&streak), "row to row: smudge {:.0}, streak {:.0}", across(&smudge), across(&streak));
    assert!(along(&smudge) < across(&smudge), "faint strands along x: along {:.0}, across {:.0}", along(&smudge), across(&smudge));
    let mean = ink_in(&smudge, 20, 20, 80, 80) / 3600.0;
    assert!(mean > 0.45 && mean < 0.75, "a smudge of black covers {:.2}", mean);
}

#[test]
fn streaks_and_hatching_end_raggedly_where_the_outline_cuts_across_them() {
    // Streaks along x: the left edge cuts across them, the top edge runs along them.
    let cut = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"streak\", angle=0, fray=0)");
    let frayed = draw("s = rect(80, 80, at=(50, 50)) | fill(\"black\", pattern=\"streak\", angle=0)");
    let (c, f) = (ink_in(&cut, 10, 15, 16, 85), ink_in(&frayed, 10, 15, 16, 85));
    assert!(f < 0.75 * c, "left end: {:.0} frayed vs {:.0} cut", f, c);
    // Ragged, not faded: some streaks still reach the outline, others stop short of it.
    let rows: Vec<u32> = (15..85).filter(|&y| ink(&cut, 11, y) > 0.3).collect();
    assert!(rows.len() >= 20, "only {} rows of streak at the cut edge", rows.len());
    let reach = rows.iter().filter(|&&y| ink(&frayed, 11, y) > 0.3).count();
    assert!(reach * 10 >= rows.len() && reach * 10 <= rows.len() * 8, "{} of {} rows reach the edge", reach, rows.len());
    // Along the streaks and inside, nothing changes.
    let (ct, ft) = (ink_in(&cut, 30, 10, 70, 14), ink_in(&frayed, 30, 10, 70, 14));
    assert!((ct - ft).abs() <= 0.02 * ct + 0.5, "top edge: {:.1} vs {:.1}", ft, ct);
    assert_eq!(ink_in(&cut, 30, 20, 70, 80), ink_in(&frayed, 30, 20, 70, 80));
    // Hatching: rows of strokes stop short of the outline by their own amounts.
    let flush = draw("h = rect(80, 80, at=(50, 50)) | hatch(angle=0, tone=0.8, fray=0)");
    let rag = draw("h = rect(80, 80, at=(50, 50)) | hatch(angle=0, tone=0.8)");
    let (a, b) = (ink_in(&flush, 10, 15, 14, 85), ink_in(&rag, 10, 15, 14, 85));
    assert!(b < 0.8 * a, "hatch end: {:.0} frayed vs {:.0} flush", b, a);
    let (ta, tb) = (ink_in(&flush, 0, 0, 100, 100), ink_in(&rag, 0, 0, 100, 100));
    assert!(tb > 0.85 * ta, "hatch keeps its tone: {:.0} vs {:.0}", tb, ta);
}