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
    // The picture: a black bar on the right, traced over the reference moved 5 units right.
    let pic = d.join("pic.png");
    let src = "canvas(100, 100, bg=\"#f4f0e6\")\nbar = rect(20, 100, anchor=\"top_left\", at=(70, 0)) | fill(\"black\")";
    let r = go(src, vec![pic.clone()], Some(format!("{}@5,0", reference.display())));
    assert!(r.ok, "{}", r.text);
    let (w, _, px) = decode_png(&std::fs::read(d.join("pic.under.png")).unwrap()).unwrap();
    let at = |x: usize, y: usize| -> [u8; 3] {
        let i = (y * w as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let grey = at(25, 50); // the reference's bar, moved to 15..35: grey
    assert!(grey[0] < 160 && (grey[0] as i32 - grey[1] as i32).abs() < 10, "{:?}", grey);
    let red = at(80, 50); // the picture's bar: red
    assert!(red[0] > 150 && red[1] < 80, "{:?}", red);
    let paper = at(55, 50); // the picture's paper over the reference's white: light, not red
    assert!(paper[0] > 230 && paper[1] > 230, "{:?}", paper);
    // The picture itself is untouched.
    let (_, _, plain) = decode_png(&std::fs::read(&pic).unwrap()).unwrap();
    let i = (50 * w as usize + 25) * 4;
    assert!(plain[i] > 200, "the picture must not hold the reference");
    // Without a PNG output there is nothing to put it beside.
    let r = go(src, vec![d.join("pic.svg")], Some(format!("{}@5,0", reference.display())));
    assert!(!r.ok && r.text.contains("--under needs --out"), "{}", r.text);
}
