//! --under: a tracing picture beside each PNG, the picture's marks in red over a reference in grey.

use plume::codec::png::decode_png;
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn go(src: &str, outs: Vec<PathBuf>, under: Option<String>) -> plume::run::Outcome {
    let job = Job { src: src.into(), base_dir: PathBuf::from("."), outs, under, ..Default::default() };
    run(&job, &Rc::new(RefCell::new(Assets::default())))
}

#[test]
fn tracing_picture_shows_both() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("under");
    std::fs::create_dir_all(&d).unwrap();
    // The reference: a black bar on the left half of a 100 x 100 picture.
    let reference = d.join("ref.png");
    let r = go("canvas(100, 100, bg=\"white\")\nbar = rect(20, 100, anchor=\"top_left\", at=(10, 0)) | fill(\"black\")", vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    // The picture: a thin black line on the right, traced over the reference moved 5 units right.
    let pic = d.join("pic.png");
    let src = "canvas(100, 100, bg=\"#f4f0e6\")\nbar = rect(3, 100, anchor=\"top_left\", at=(78, 0)) | fill(\"black\")";
    let r = go(src, vec![pic.clone()], Some(format!("{}@5,0", reference.display())));
    assert!(r.ok, "{}", r.text);
    let look = |name: &str| {
        let (w, _, px) = decode_png(&std::fs::read(d.join(name)).unwrap()).unwrap();
        move |x: usize, y: usize| -> [u8; 3] {
            let i = (y * w as usize + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        }
    };
    let at = look("pic.under.png");
    let grey = at(25, 50); // the reference's bar, moved to 15..35: grey
    assert!(grey[0] < 160 && (grey[0] as i32 - grey[1] as i32).abs() < 10, "{:?}", grey);
    let red = at(79, 50); // the picture's line: red
    assert!(red[0] > 150 && red[1] < 80, "{:?}", red);
    let paper = at(55, 50); // the picture's paper over the reference's white: light, not red
    assert!(paper[0] > 230 && paper[1] > 230, "{:?}", paper);
    // The difference: blue where the picture is lighter (the reference's bar), red where it is
    // darker (its own line), white where both are paper.
    let at = look("pic.diff.png");
    let (blue, red, same) = (at(25, 50), at(79, 50), at(55, 50));
    assert!(blue[2] > 200 && blue[0] < 120, "{:?}", blue);
    assert!(red[0] > 200 && red[2] < 200, "{:?}", red);
    assert!(same.iter().all(|&c| c > 225), "{:?}", same);
    // The comparison is a report line, not a warning to clear.
    assert!(r.text.contains("lighter than the reference"), "{}", r.text);
    assert!(!r.warnings.iter().any(|w| w.contains("reference")), "{:?}", r.warnings);
    // The picture itself is untouched.
    let (w, _, plain) = decode_png(&std::fs::read(&pic).unwrap()).unwrap();
    let i = (50 * w as usize + 25) * 4;
    assert!(plain[i] > 200, "the picture must not hold the reference");
    // Without a PNG output there is nothing to put it beside.
    let r = go(src, vec![d.join("pic.svg")], Some(format!("{}@5,0", reference.display())));
    assert!(!r.ok && r.text.contains("--under needs --out"), "{}", r.text);
}

#[test]
fn zoom_shows_the_window_big() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("zoom");
    std::fs::create_dir_all(&d).unwrap();
    let reference = d.join("ref.png");
    let r = go("canvas(100, 100, bg=\"white\")\nbar = rect(20, 100, anchor=\"top_left\", at=(10, 0)) | fill(\"black\")", vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    // A dot at (70, 70), seen through a 20 x 10 window from (60, 65): the dot fills the middle.
    let src = "canvas(100, 100, bg=\"white\")\ndot = circle(3, at=(70, 70)) | fill(\"black\")";
    let pic = d.join("pic.png");
    let zjob = |under: Option<String>| Job { src: src.into(), base_dir: PathBuf::from("."), outs: vec![pic.clone()], under, zoom: Some("60,65,20,10".into()), ..Default::default() };
    let r = run(&zjob(None), &Rc::new(RefCell::new(Assets::default())));
    assert!(r.ok, "{}", r.text);
    let (w, h, px) = decode_png(&std::fs::read(d.join("pic.zoom.png")).unwrap()).unwrap();
    assert_eq!((w, h), (480, 240), "the window's long side becomes 480 px");
    let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize];
    assert!(at(240, 120) < 60, "the dot, in the middle");
    assert!(at(20, 20) > 230, "paper around it");
    // With a reference: three panels side by side, the reference first.
    let r = run(&zjob(Some(format!("{}@0,0", reference.display()))), &Rc::new(RefCell::new(Assets::default())));
    assert!(r.ok, "{}", r.text);
    let (w, h, _) = decode_png(&std::fs::read(d.join("pic.zoom.png")).unwrap()).unwrap();
    assert_eq!((w, h), (480 * 3 + 16, 240));
    let mut bad = zjob(None);
    bad.zoom = Some("1,2".into());
    let r = run(&bad, &Rc::new(RefCell::new(Assets::default())));
    assert!(!r.ok && r.text.contains("--zoom"), "{}", r.text);
}

#[test]
fn lines_off_the_reference_are_named_with_how_far() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("lines");
    std::fs::create_dir_all(&d).unwrap();
    // The reference: two thin pencil-dark lines, at x = 30 and along y = 80.
    let reference = d.join("ref.png");
    let r = go("canvas(120, 120, bg=\"white\")\na = line([(30, 10), (30, 110)], w=2) | fill(\"#333\")\nb = line([(10, 80), (110, 80)], w=2) | fill(\"#333\")", vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    // The picture: one line on the reference's (pencilled), one 12 units off the other.
    let src = "canvas(120, 120, bg=\"white\")\non_it = curve([(30, 10), (30, 60), (30, 110)]) | pencil(w=2)\noff_it = line([(10, 92), (110, 92)], w=2) | fill(\"#333\")";
    let r = go(src, vec![d.join("pic.png")], Some(format!("{}@0,0", reference.display())));
    assert!(r.ok, "{}", r.text);
    let line = r.text.lines().find(|l| l.starts_with("under: lines")).unwrap_or_else(|| panic!("{}", r.text));
    assert!(line.contains("1 of 2 line parts"), "{}", line);
    // 12 units off, less where it crosses the reference's other line.
    let n: f64 = line.split("off_it ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    assert!((9.0..=13.0).contains(&n), "{}", line);
    assert!(line.contains("12 near ("), "the worst stretch, 12 off: {}", line);
    assert!(!line.contains("on_it"), "{}", line);
}

#[test]
fn scan_lists_where_the_reference_lines_cross() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scan");
    std::fs::create_dir_all(&d).unwrap();
    // Lines at x = 30 (2 wide) and x = 70 (8 wide), and along y = 80; a broad grey wash is no line.
    let reference = d.join("ref.png");
    let src = "canvas(120, 120, bg=\"white\")\nwash = rect(30, 30, at=(100, 30)) | fill(\"#c8c8c8\")\na = line([(30, 0), (30, 120)], w=2) | fill(\"#333\")\nb = line([(70, 0), (70, 120)], w=8) | fill(\"#333\")\nc = line([(0, 80), (120, 80)], w=2) | fill(\"#333\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    // Placed 10 units right: the lines read 10 more.
    let t = plume::run::scan(&format!("{}@10,0", reference.display()), Some("20,30"), Some("50"), &[], std::path::Path::new(".")).unwrap();
    let row = t.lines().find(|l| l.starts_with("y 20:")).unwrap_or_else(|| panic!("{}", t));
    assert_eq!(row, "y 20: 40 80(8)", "{}", t);
    let col = t.lines().find(|l| l.starts_with("x 50:")).unwrap_or_else(|| panic!("{}", t));
    assert_eq!(col, "x 50: 80", "{}", t);
    // Ranges, and a clear error for nonsense.
    let t = plume::run::scan(&format!("{}@0,0", reference.display()), Some("10..30/10"), None, &[], std::path::Path::new(".")).unwrap();
    assert_eq!(t.lines().filter(|l| l.starts_with("y ")).count(), 3, "{}", t);
    assert!(plume::run::scan(&format!("{}@0,0", reference.display()), Some("a..b"), None, &[], std::path::Path::new(".")).is_err());
}
#[test]
fn scan_follows_one_line_through_a_crossing() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scan_follow");
    std::fs::create_dir_all(&d).unwrap();
    // A circle of radius 50 round (100, 100), crossed by a straight line along y = 100, and a
    // shaded patch that is no line.
    let reference = d.join("ref.png");
    let src = "canvas(220, 220, bg=\"white\")\nring = circle(50, at=(100, 100)) | fill(\"none\") | stroke(\"#333\", 2.5)\nbar = line([(10, 100), (210, 100)], w=2.5) | fill(\"#333\")\nwash = rect(30, 30, at=(190, 190)) | fill(\"#c8c8c8\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    let t = plume::run::scan(&format!("{}@0,0", reference.display()), None, None, &["103,52".into(), "30,101".into(), "190,190".into()], std::path::Path::new(".")).unwrap();
    let pts = |l: &str| -> Vec<(f64, f64)> {
        let s = &l[l.rfind('[').unwrap() + 1..l.rfind(']').unwrap()];
        s.split("), (").map(|p| { let v: Vec<f64> = p.trim_matches(|c| c == '(' || c == ')').split(',').map(|x| x.parse().unwrap()).collect(); (v[0], v[1]) }).collect()
    };
    let ring = t.lines().find(|l| l.starts_with("follow 103,52:")).unwrap_or_else(|| panic!("{}", t));
    assert!(ring.contains("closed"), "{}", ring);
    let p = pts(ring);
    for (x, y) in &p {
        let r = ((x - 100.0).powi(2) + (y - 100.0).powi(2)).sqrt();
        assert!((r - 50.0).abs() <= 2.0, "off the circle at ({}, {}): {}", x, y, ring);
    }
    assert!(p.len() >= 20, "about every 12 units round 314: {}", ring);
    let bar = t.lines().find(|l| l.starts_with("follow 30,101:")).unwrap_or_else(|| panic!("{}", t));
    let p = pts(bar);
    assert!(p.iter().all(|(_, y)| (y - 100.0).abs() <= 1.5), "straight on through both crossings: {}", bar);
    let xs: Vec<f64> = p.iter().map(|q| q.0).collect();
    assert!(xs.iter().cloned().fold(f64::MAX, f64::min) <= 14.0 && xs.iter().cloned().fold(0.0, f64::max) >= 206.0, "end to end: {}", bar);
    assert!(t.contains("follow 190,190: no reference line"), "{}", t);
}
#[test]
fn scan_follow_stops_where_one_line_meets_the_next() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scan_meet");
    std::fs::create_dir_all(&d).unwrap();
    // A T: a bar along y = 60 from x 20 to 200 and a stem down from (110, 60) to (110, 150). A V
    // with a sharp corner at (60, 210). A fork: a line from (150, 280) up to (150, 220), where it
    // splits into two that run on up and out at 30 degrees each side.
    let reference = d.join("ref.png");
    let src = "canvas(240, 300, bg=\"white\")\nbar = line([(20, 60), (200, 60)], w=2.5) | fill(\"#333\")\nstem = line([(110, 60), (110, 150)], w=2.5) | fill(\"#333\")\nvee = line([(20, 170), (60, 210), (100, 170)], w=2.5) | fill(\"#333\")\nroot = line([(150, 290), (150, 220)], w=2.5) | fill(\"#333\")\nfork = line([(115, 159), (150, 220), (185, 159)], w=2.5) | fill(\"#333\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    let t = plume::run::scan(&format!("{}@0,0", reference.display()), None, None, &["110,120".into(), "40,60".into(), "35,185".into(), "150,260".into()], std::path::Path::new(".")).unwrap();
    let line = |seed: &str| t.lines().find(|l| l.starts_with(&format!("follow {}:", seed))).unwrap_or_else(|| panic!("{}", t)).to_string();
    let ends = |l: &str| -> Vec<(f64, f64)> {
        let head = &l[..l.find('[').unwrap()];
        head.split(" from ").nth(1).unwrap().split(" to ").map(|s| { let s = &s[s.find('(').unwrap() + 1..s.find(')').unwrap()]; let v: Vec<f64> = s.split(',').map(|x| x.parse().unwrap()).collect(); (v[0], v[1]) }).collect()
    };
    let near = |p: (f64, f64), q: (f64, f64), r: f64| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= r;
    // Up the stem: it stops at the bar, where 3 lines meet, and does not turn along it.
    let stem = line("110,120");
    let e = ends(&stem);
    assert!(stem.contains("where 3 lines meet") && e.iter().any(|p| near(*p, (110.0, 60.0), 6.0)), "{}", stem);
    assert!(e.iter().any(|p| near(*p, (110.0, 150.0), 4.0)) && stem.contains("where it ends"), "{}", stem);
    // Along the bar: the stem only ends on it, so the trace goes on past, end to end.
    let bar = line("40,60");
    let e = ends(&bar);
    assert!(e.iter().any(|p| p.0 <= 24.0) && e.iter().any(|p| p.0 >= 196.0), "{}", bar);
    // Down one arm of the V: it stops at the corner instead of running up the other arm.
    let vee = line("35,185");
    let e = ends(&vee);
    assert!(vee.contains("at a sharp corner") && e.iter().any(|p| near(*p, (60.0, 210.0), 5.0)), "{}", vee);
    assert!(e.iter().all(|p| p.0 <= 64.0), "{}", vee);
    // Up the root of the fork: it stops where the way on splits.
    let root = line("150,260");
    let e = ends(&root);
    assert!(root.contains("where 3 lines meet") && e.iter().any(|p| near(*p, (150.0, 220.0), 6.0)), "{}", root);
    assert!(e.iter().all(|p| p.1 >= 212.0), "{}", root);
}
#[test]
fn scan_follow_keeps_going_where_a_line_branches_off() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scan_branch");
    std::fs::create_dir_all(&d).unwrap();
    // A long line down x = 60, and another branching off it at (60, 120), leaving at 40 degrees,
    // as a lock's edge leaves the outline of the hair.
    let reference = d.join("ref.png");
    let src = "canvas(200, 300, bg=\"white\")\nmain = line([(60, 20), (60, 280)], w=2.5) | fill(\"#333\")\nbranch = line([(60, 120), (124, 197)], w=2.5) | fill(\"#333\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    let t = plume::run::scan(&format!("{}@0,0", reference.display()), None, None, &["60,40".into(), "60,250".into()], std::path::Path::new(".")).unwrap();
    for seed in ["60,40", "60,250"] {
        let l = t.lines().find(|l| l.starts_with(&format!("follow {}:", seed))).unwrap_or_else(|| panic!("{}", t));
        let len: f64 = l.split(" long").next().and_then(|s| s.rsplit(' ').next()).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        assert!(len >= 250.0, "the main line runs on past the branch, end to end: {}", l);
    }
}
#[test]
fn line_weight_against_the_reference_is_named() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("line_weight");
    std::fs::create_dir_all(&d).unwrap();
    // Reference lines 2 wide; the picture draws one 5 wide, one the same, one thin and grey.
    let reference = d.join("ref.png");
    let src = "canvas(300, 200, bg=\"white\")\na = line([(20, 50), (280, 50)], w=2) | fill(\"#333\")\nb = line([(20, 120), (280, 150)], w=2) | fill(\"#333\")\nc = line([(20, 180), (280, 180)], w=2) | fill(\"#333\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    let src = "canvas(300, 200, bg=\"white\")\nheavy = line([(20, 50), (280, 50)], w=5) | fill(\"#333\")\nsame = curve([(20, 120), (150, 135), (280, 150)], w=2) | pencil(w=2)\nlight = line([(20, 180), (280, 180)], w=1) | fill(\"#999\")";
    let r = go(src, vec![d.join("pic.png")], Some(format!("{}@0,0", reference.display())));
    assert!(r.ok, "{}", r.text);
    let line = r.text.lines().find(|l| l.starts_with("under: line weight")).unwrap_or_else(|| panic!("{}", r.text));
    let ratio = |name: &str| -> f64 { line.split(&format!("{} ", name)).nth(1).and_then(|s| s.split('x').next()).and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("{} in {}", name, line)) };
    assert!((1.8..=3.0).contains(&ratio("heavy")), "{}", line);
    assert!(ratio("light") <= 0.5, "{}", line);
    assert!(!line.contains("same "), "{}", line);
}

#[test]
fn lines_left_out_and_lines_added_are_named_with_where() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("missed_extra");
    std::fs::create_dir_all(&d).unwrap();
    // The reference: a frame of three lines and a faint short tick (under 15 long: not listed).
    let reference = d.join("ref.png");
    let src = "canvas(300, 200, bg=\"white\")\na = line([(20, 40), (280, 40)], w=2) | fill(\"#333\")\nb = line([(20, 100), (280, 100)], w=2) | fill(\"#555\")\nc = line([(150, 130), (150, 190)], w=2) | fill(\"#444\")\ntick = line([(250, 150), (258, 150)], w=2) | fill(\"#444\")";
    let r = go(src, vec![reference.clone()], None);
    assert!(r.ok, "{}", r.text);
    // The picture draws a and b (b as a pencil line), leaves out c, adds a slanted line no
    // reference line is near, and shades a patch (shading is not a line).
    let src = "canvas(300, 200, bg=\"white\")\na = line([(20, 40), (280, 40)], w=2) | fill(\"#333\")\nb = curve([(20, 100), (150, 101), (280, 100)], w=2) | pencil()\nnew = line([(40, 140), (90, 185)], w=2) | fill(\"#333\")\npatch = rect(60, 40, at=(230, 160)) | hatch(tone=0.5)";
    let r = go(src, vec![d.join("pic.png")], Some(format!("{}@0,0", reference.display())));
    assert!(r.ok, "{}", r.text);
    let find = |head: &str| r.text.lines().find(|l| l.starts_with(head)).unwrap_or_else(|| panic!("no {} in {}", head, r.text)).to_string();
    let pts = |l: &str| -> Vec<(f64, f64)> {
        l.split('(').skip(1).filter_map(|s| s.split(')').next()).filter_map(|s| s.split_once(", ")).filter_map(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))).collect()
    };
    // Missed: the vertical line c, from about (150, 130) to (150, 190), and nothing else.
    let missed = find("under: missed:");
    assert!(missed.contains("under: missed: 1 stretches"), "{}", missed);
    let m = pts(&missed);
    assert!(m.len() == 2 && m.iter().all(|p| (p.0 - 150.0).abs() <= 3.0) && m.iter().any(|p| p.1 <= 135.0) && m.iter().any(|p| p.1 >= 185.0), "{}", missed);
    // Extra: the slanted line, and not the hatched patch.
    let extra = find("under: extra:");
    assert!(extra.contains("under: extra: 1 stretches"), "{}", extra);
    let e = pts(&extra);
    assert!(e.len() == 2 && e.iter().all(|p| p.0 >= 35.0 && p.0 <= 95.0 && p.1 >= 135.0 && p.1 <= 190.0), "{}", extra);
    // A faithful copy: both say so.
    let src = "canvas(300, 200, bg=\"white\")\na = line([(20, 40), (280, 40)], w=2) | fill(\"#333\")\nb = line([(20, 100), (280, 100)], w=2) | fill(\"#555\")\nc = line([(150, 130), (150, 190)], w=2) | fill(\"#444\")";
    let r = go(src, vec![d.join("pic2.png")], Some(format!("{}@0,0", reference.display())));
    assert!(r.text.contains("under: missed: every reference line") && r.text.contains("under: extra: every clear line"), "{}", r.text);
}