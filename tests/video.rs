//! .mp4 output through ffmpeg, a separate program. The tests that need it are skipped where it is
//! not installed (PLUME_FFMPEG or the PATH); the rest run everywhere. Also: slices, and the checks
//! that look at how a video moves.

use std::path::{Path, PathBuf};
use std::process::Command;

use plume::check::{motion_warnings, track};
use plume::lang::interp::RunOpts;
use plume::lang::{eval_frame, Assets};
use plume::run::{run, Job, Outcome};
use std::cell::RefCell;
use std::rc::Rc;

fn out_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("video").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn go(src: &str, outs: Vec<PathBuf>, base: &Path) -> Outcome {
    let job = Job { src: src.into(), base_dir: base.into(), outs, ..Default::default() };
    run(&job, &Rc::new(RefCell::new(Assets::default())))
}

/// The frames of a video as ffmpeg decodes them, RGB, each `w` x `h`.
fn decode(exe: &std::ffi::OsString, f: &Path, w: usize, h: usize) -> Vec<Vec<u8>> {
    let o = Command::new(exe).args(["-v", "error", "-i"]).arg(f).args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.stdout.len() % (w * h * 3), 0, "not whole {} x {} frames", w, h);
    o.stdout.chunks(w * h * 3).map(|c| c.to_vec()).collect()
}

fn near(got: &[u8], want: [i32; 3]) -> bool {
    got.iter().zip(want).all(|(g, w)| (*g as i32 - w).abs() <= 8)
}

/// A second of a 440 Hz tone, as a .wav.
fn tone(p: &Path) {
    let n = 8000u32;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + n * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]);
    b.extend(8000u32.to_le_bytes());
    b.extend(16000u32.to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend((n * 2).to_le_bytes());
    for i in 0..n {
        b.extend((((i as f64 / 8000.0 * 440.0 * std::f64::consts::TAU).sin() * 9000.0) as i16).to_le_bytes());
    }
    std::fs::write(p, b).unwrap();
}

#[test]
fn scenes_keep_their_length_colour_and_order() {
    let Ok(exe) = plume::video::find() else { return eprintln!("skipped: no ffmpeg") };
    let d = out_dir("scenes");
    let f = d.join("a.mp4");
    // Odd sides (H.264 needs even ones), and a second scene at half the frame rate.
    let src = "canvas(61, 41, bg=\"red\" if anim == \"one\" else \"blue\")\nrender(fps=20, anims=[(\"one\", 10), (\"two\", 5, 10)])\n";
    let r = go(src, vec![f.clone()], &d);
    assert!(r.ok, "{}", r.text);
    assert_eq!(r.written, vec![f.display().to_string()]);
    let fr = decode(&exe, &f, 62, 42);
    assert_eq!(fr.len(), 20);
    for (k, p) in fr.iter().enumerate() {
        assert!(near(&p[..3], if k < 10 { [255, 0, 0] } else { [0, 0, 255] }), "frame {}: {:?}", k, &p[..3]);
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "a file was left behind");
}

#[test]
fn a_fade_mixes_two_scenes() {
    let Ok(exe) = plume::video::find() else { return eprintln!("skipped: no ffmpeg") };
    let d = out_dir("fade");
    let f = d.join("a.mp4");
    let src = "canvas(64, 64, bg=\"black\" if anim == \"one\" else \"white\")\nrender(fps=10, fade=0.4, anims=[(\"one\", 6), (\"two\", 10)])\n";
    let r = go(src, vec![f.clone()], &d);
    assert!(r.ok, "{}", r.text);
    let fr = decode(&exe, &f, 64, 64);
    assert_eq!(fr.len(), 16);
    let grey: Vec<i32> = fr.iter().map(|p| p[0] as i32).collect();
    assert!(grey[5] < 8 && grey[10] > 247, "{:?}", grey);
    for (k, want) in [(6, 51), (7, 102), (8, 153), (9, 204)] {
        assert!((grey[k] - want).abs() <= 8, "{:?}", grey);
    }
}

#[test]
fn sound_goes_in_and_does_not_change_the_length() {
    let Ok(exe) = plume::video::find() else { return eprintln!("skipped: no ffmpeg") };
    let d = out_dir("sound");
    tone(&d.join("t.wav"));
    // One picture shorter than the sound, one longer.
    for frames in [5, 25] {
        let f = d.join(format!("{}.mp4", frames));
        let r = go(&format!("canvas(32, 32)\nrender(frames={}, fps=10, audio=\"t.wav\")\nd = circle(9, at=(16, 16))\n", frames), vec![f.clone()], &d);
        assert!(r.ok, "{}", r.text);
        assert_eq!(decode(&exe, &f, 32, 32).len(), frames);
        let o = Command::new(&exe).args(["-v", "error", "-i"]).arg(&f).args(["-map", "0:a:0", "-f", "s16le", "pipe:1"]).output().unwrap();
        assert!(o.status.success() && o.stdout.chunks(2).any(|s| i16::from_le_bytes([s[0], s[1]]).abs() > 2000));
    }
}

#[test]
fn the_frames_are_the_same_however_many_are_drawn_at_once() {
    let Ok(exe) = plume::video::find() else { return eprintln!("skipped: no ffmpeg") };
    let d = out_dir("threads");
    let src = "canvas(96, 64, bg=\"navy\")\nrender(frames=30, fps=30, threads=N)\nd = circle(9, at=(10 + 2 * frame, 32)) | fill(\"gold\")\n";
    let (a, b) = (d.join("a.mp4"), d.join("b.mp4"));
    assert!(go(&src.replace('N', "1"), vec![a.clone()], &d).ok);
    assert!(go(&src.replace('N', "8"), vec![b.clone()], &d).ok);
    assert!(decode(&exe, &a, 96, 64) == decode(&exe, &b, 96, 64));
}

#[test]
fn pixel_art_makes_a_video_too() {
    let Ok(exe) = plume::video::find() else { return eprintln!("skipped: no ffmpeg") };
    let d = out_dir("pixel");
    let f = d.join("a.mp4");
    let r = go("canvas(16, 16, bg=\"black\")\nrender(pixel=true, scale=4, frames=4, fps=8)\nd = square(4, at=(4 + 2 * frame, 8)) | fill(\"white\")\n", vec![f.clone()], &d);
    assert!(r.ok, "{}", r.text);
    let fr = decode(&exe, &f, 64, 64);
    assert_eq!(fr.len(), 4);
    let at = |p: &[u8], x: usize| p[(32 * 64 + x) * 3];
    assert!(at(&fr[0], 16) > 240 && at(&fr[3], 16) < 15 && at(&fr[3], 40) > 240);
}

#[test]
fn what_comes_in_later_is_judged_when_it_shows() {
    if plume::video::find().is_err() {
        return eprintln!("skipped: no ffmpeg");
    }
    let d = out_dir("late");
    let src = "canvas(300, 200, bg=\"white\")\nrender(frames=48, fps=24)\n_a = clamp(t / 0.4, 0, 1)\nball = circle(20, at=(-60 + 6 * frame, 50))\nx = text(\"Hello\", size=40, at=(150, 120)) | fill(\"INK\") | opacity(_a)\n";
    let r = go(&src.replace("INK", "black"), vec![d.join("a.mp4")], &d);
    assert!(r.ok && r.warnings.is_empty(), "{}", r.text);
    // Still fading in mid-way, where it would look too pale: judged once it is up.
    let slow = "canvas(300, 200, bg=\"white\")\nrender(frames=48, fps=24)\nx = text(\"Hello\", size=40, at=(150, 120)) | fill(\"#777777\") | opacity(clamp(t / 1.4, 0, 1))\n";
    let r2 = go(slow, vec![], &d);
    assert!(r2.ok && r2.warnings.is_empty(), "{}", r2.text);
    let r = go(&src.replace("INK", "#eeeeee"), vec![d.join("b.mp4")], &d);
    assert!(r.ok && r.warnings.len() == 1 && r.warnings[0].contains("'x' is hard to read") && r.warnings[0].contains("(frame 24)"), "{}", r.text);
}

#[test]
fn an_animation_is_not_judged_by_its_first_frame() {
    // A black opening over the first of two scenes, a ball that comes in, soft light over the
    // edge and strewn specks: none of it is a mistake, in any animated output.
    let src = "canvas(400, 300, bg=\"navy\")\nrender(anims=[(\"a\", 24), (\"b\", 24)])\nspecks = union([circle(1, at=(400 * rand(i, seed=1), 300 * rand(i, seed=2))) for i in range(200)]) | fill(\"white\")\ndots = union([circle(1, at=(400 * rand(i, seed=3), 300 * rand(i, seed=4))) for i in range(200)]) | fill(\"gold\")\nlamp = circle(150, at=(400, 20)) | fill(radial(alpha(\"gold\", 0.5), alpha(\"gold\", 0)))\nball = circle(20, at=(-60 + 12 * frame, 150)) | fill(\"red\")\ncurtain = (rect(400, 300, at=(200, 150)) | fill(\"black\") | opacity(1 - clamp(t / 0.3, 0, 1))) if anim == \"a\" and t < 0.3 else []\n";
    let r = go(src, vec![], Path::new("."));
    assert!(r.ok && r.warnings.is_empty(), "{}", r.text);
    // What never shows is still told, and so is a hairline between two solid parts.
    let r = go(&format!("{}lost = circle(9, at=(-90, 40))\nl = rect(50, 50, at=(100, 100))\nr = rect(50, 50, at=(150.4, 100))\n", src), vec![], Path::new("."));
    let has = |w: &str| r.warnings.iter().any(|x| x.contains(w));
    assert!(has("'lost' is off the canvas") && has("almost touch"), "{}", r.text);
}

/// Runs the plume program with an ffmpeg that is not there.
fn without_ffmpeg(d: &Path, args: &[&str], set: bool) -> (bool, String) {
    std::fs::write(d.join("a.plume"), "canvas(40, 40)\nrender(frames=3)\nd = circle(9, at=(20, 20))\n").unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_plume"));
    c.current_dir(d).env("PATH", d).env_remove("PLUME_FFMPEG").args(args);
    if set {
        c.env("PLUME_FFMPEG", d.join("nothing-here"));
    }
    let o = c.output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn without_ffmpeg_only_the_mp4_is_missing() {
    let d = out_dir("missing");
    let (ok, said) = without_ffmpeg(&d, &["render", "--out", "a.mp4", "a.plume"], false);
    assert!(!ok && said.contains("needs ffmpeg") && said.contains("install") && said.contains("PLUME_FFMPEG"), "{}", said);
    assert!(!d.join("a.mp4").exists());
    let (ok, said) = without_ffmpeg(&d, &["render", "--out", "a.mp4", "a.plume"], true);
    assert!(!ok && said.contains("PLUME_FFMPEG is set to"), "{}", said);
    let (ok, said) = without_ffmpeg(&d, &["render", "--out", "a.gif", "--out", "a.apng", "--out", "a.svg", "a.plume"], false);
    assert!(ok && d.join("a.gif").exists() && d.join("a.apng").exists(), "{}", said);
}

#[test]
fn bad_video_settings_are_explained() {
    let d = out_dir("bad");
    std::fs::write(d.join("list.m3u8"), "x").unwrap();
    let mp4 = || vec![d.join("a.mp4")];
    let two = "canvas(20, 20)\nrender(frames=2, audio=\"F\")\nd = circle(5, at=(10, 10))\n";
    for (src, want) in [
        ("canvas(20, 20)\nd = circle(5, at=(10, 10))\n".to_string(), "more than one frame"),
        ("render(frames=2, audio=3)".to_string(), "name of a sound file"),
        ("render(frames=2, fade=-1)".to_string(), "from 0 to 10 seconds"),
    ] {
        let r = go(&src, mp4(), &d);
        assert!(!r.ok && r.text.contains(want), "{} -> {}", src, r.text);
    }
    if plume::video::find().is_ok() {
        for (file, want) in [("no.mp3", "cannot find"), ("list.m3u8", "not a sound file"), ("https://x.y/a.mp3", "cannot find")] {
            let r = go(&two.replace('F', file), mp4(), &d);
            assert!(!r.ok && r.text.contains(want), "{} -> {}", file, r.text);
        }
    }
}

/// The warnings about how a script moves, without making a video of it.
fn moves(src: &str) -> Vec<String> {
    let n: usize = 48;
    let stmts = plume::lang::parse::parse(src).unwrap();
    let mut frames = Vec::new();
    for f in 0..n {
        let o = RunOpts { frame: f, frames: n, t: f as f64 / 24.0, ..Default::default() };
        frames.push(track(&eval_frame(&stmts, o, Rc::new(RefCell::new(Assets::default()))).unwrap()));
    }
    motion_warnings(&frames, &vec![("", 24.0); n], 400.0, 300.0)
}

#[test]
fn a_part_that_jumps_is_reported_and_a_fast_one_is_not() {
    let w = moves("canvas(400, 300)\nball = circle(10, at=((40 if frame < 20 else 300) + frame, 100))\n");
    assert!(w.len() == 1 && w[0].contains("'ball' jumps 261 units between frames 19 and 20"), "{:?}", w);
    // Fast all the way, starting over off the canvas, and a cut that moves everything.
    for ok in [
        "ball = circle(10, at=(40 + 80 * abs((frame % 8) - 4), 100))\n",
        "ball = circle(10, at=(-20 + 440 * ((frame % 24) / 23), 100))\n",
        "p = [circle(9, at=(40, 50))] + ([circle(9, at=(380, 250))] if frame > 20 else []) + [circle(9, at=(40, 250))]\n",
        "a = circle(9, at=((40 if frame < 20 else 300), 50))\nb = circle(9, at=((50 if frame < 20 else 310), 90))\nc = circle(9, at=((60 if frame < 20 else 320), 130))\n",
    ] {
        let w = moves(&format!("canvas(400, 300)\n{}", ok));
        assert!(w.is_empty(), "{} -> {:?}", ok, w);
    }
}

#[test]
fn text_gone_too_soon_is_reported() {
    let w = moves("canvas(400, 300)\nx = text(\"one two three four five six\", size=20, at=(200, 100)) | opacity(1 if frame < 12 else 0)\n");
    assert!(w.len() == 1 && w[0].contains("shows for 0.5 s") && w[0].contains("6 words need about 2 s"), "{:?}", w);
    let typed = "canvas(400, 300)\n_s = \"one two three four\"\nx = text(_s[:max(1, frame)], size=20, at=(200, 100))\nn = text(str(frame), size=20, at=(200, 200))\n";
    assert!(moves(typed).is_empty(), "{:?}", moves(typed));
}

#[test]
fn an_op_passes_over_what_is_not_there_yet() {
    let r = go("a = [circle(5, at=(50, 50)), [circle(3, at=(90, 50))] if t > 1 else []] | move(10, 0) | fill(\"red\")\n", vec![], Path::new("."));
    assert!(r.ok, "{}", r.text);
    let r = go("a = [circle(5), 3] | move(10, 0)\n", vec![], Path::new("."));
    assert!(!r.ok && r.text.contains("works on a part"), "{}", r.text);
}

#[test]
fn slices_work_as_in_python() {
    let src = r#"
xs = [0, 1, 2, 3, 4, 5]
print(xs[0:3], xs[4:], xs[:2], xs[-2:], xs[:-4], xs[::2], xs[::-1], xs[4:1:-2], xs[3:99], xs[5:2], xs[:])
print("plume"[1:3], "plume"[::-1], xs[1:][0], len(xs[2:4]))
"#;
    let r = go(src, vec![], Path::new("."));
    assert!(r.ok, "{}", r.text);
    let flat: String = r.text.chars().filter(|c| !c.is_whitespace()).collect();
    for want in ["0,1,2", "5,4,3,2,1,0", "lu", "emulp"] {
        assert!(flat.contains(want), "no {} in {}", want, r.text);
    }
    for (bad, want) in [("x = [1, 2][::0]", "cannot be 0"), ("x = [1, 2][0:0.5]", "whole numbers"), ("x = 5[1:2]", "cannot slice"), ("x = [1, 2][]", ""), ("x = [1, 2][0:1:1:1]", "")] {
        let r = go(bad, vec![], Path::new("."));
        assert!(!r.ok && r.text.contains(want), "{} -> {}", bad, r.text);
    }
}