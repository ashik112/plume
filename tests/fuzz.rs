//! Fuzzing. Geometry: random shapes, strokes and transforms must satisfy the inclusion-exclusion
//! identities exactly (to rounding). Scripts: mutated example and case scripts must never panic,
//! only run or report an error.

use plume::geom::overlay::{normalize, FillRule};
use plume::geom::shapes;
use plume::geom::stroke::{self, Cap, Join, StrokeStyle};
use plume::geom::{v2, Affine, Region, V2};
use plume::lang::Assets;
use plume::run::{run, Job};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() % 1_000_000) as f64 / 1_000_000.0
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn random_shape(r: &mut Rng) -> Region {
    let tol = 0.05;
    let s = r.range(10.0, 60.0);
    let base = match r.pick(9) {
        0 => shapes::ellipse(s, s * r.range(0.3, 1.0), tol),
        1 => shapes::rect(s * 2.0, s * r.range(0.2, 1.5), [r.range(0.0, s * 0.3); 4], tol),
        2 => shapes::star(3 + r.pick(9), s, s * r.range(0.2, 0.8)),
        3 => shapes::ring(s, s * r.range(0.3, 0.9), tol),
        4 => shapes::blob(s, 4 + r.pick(8), r.range(0.0, 0.5), r.range(0.0, 100.0), tol),
        5 => shapes::heart(s * 2.0, tol),
        6 => shapes::ngon(3 + r.pick(8), s),
        7 => {
            // A stroked random polyline: many overlapping convex pieces.
            let pts: Vec<V2> = (0..3 + r.pick(6)).map(|_| v2(r.range(-s, s), r.range(-s, s))).collect();
            let st = StrokeStyle { width: r.range(1.0, 20.0), join: [Join::Round, Join::Miter, Join::Bevel][r.pick(3)], cap: [Cap::Round, Cap::Butt, Cap::Square][r.pick(3)], miter_limit: 4.0, tol };
            stroke::stroke(&[(pts, r.f() < 0.3)], &st)
        }
        _ => {
            // A random, probably self-crossing polygon, by either fill rule.
            let pts: Vec<V2> = (0..3 + r.pick(10)).map(|_| v2(r.range(-s, s), r.range(-s, s))).collect();
            normalize(&[pts], if r.f() < 0.5 { FillRule::NonZero } else { FillRule::EvenOdd })
        }
    };
    let m = Affine::translate(r.range(-40.0, 40.0), r.range(-40.0, 40.0)).after(Affine::rotate(r.range(0.0, 360.0)));
    // Sometimes snap to whole numbers: shared edges and touching corners are the hard cases.
    let mut out = base.transform(&m);
    if r.f() < 0.3 {
        for c in out.contours.iter_mut() {
            for p in c.iter_mut() {
                *p = v2(p.x.round(), p.y.round());
            }
        }
        out = normalize(&out.contours, FillRule::NonZero);
    }
    out
}

#[test]
fn boolean_identities() {
    let mut r = Rng(0x5eed_1234_abcd);
    for case in 0..400 {
        let a = random_shape(&mut r);
        let b = if r.f() < 0.15 { a.transform(&Affine::translate(r.range(-1.0, 1.0).round(), 0.0)) } else { random_shape(&mut r) };
        let (u, i, d, x) = (a.union(&b), a.intersection(&b), a.difference(&b), a.xor(&b));
        let (aa, ab) = (a.area(), b.area());
        let tol = 1e-6 * (aa + ab).max(1.0);
        assert!((aa + ab - u.area() - i.area()).abs() < tol, "case {}: A+B={} U+I={}", case, aa + ab, u.area() + i.area());
        assert!((aa - i.area() - d.area()).abs() < tol, "case {}: A-I={} D={}", case, aa - i.area(), d.area());
        assert!((u.area() - i.area() - x.area()).abs() < tol, "case {}: U-I={} X={}", case, u.area() - i.area(), x.area());
        // Results are already clean: normalizing again changes nothing.
        for (name, g) in [("union", &u), ("intersection", &i), ("difference", &d), ("xor", &x)] {
            assert!(g.area() >= -tol, "case {}: {} has negative area {}", case, name, g.area());
            let again = normalize(&g.contours, FillRule::NonZero).area();
            assert!((again - g.area()).abs() < tol, "case {}: {} not clean ({} vs {})", case, name, g.area(), again);
        }
    }
}

const TOKENS: &[&str] = &[
    "circle(", "rect(", ")", "(", ",", "|", "+", "-", "*", "/", "0", "-1", "1e9", "1e-9", "360", "\"", "\"red\"", "[", "]", "=", "\n", " at=", " w=", "for", " in ", "if", "else", "def ", "_x", "t", "W", "fill(", "stroke(", "around(", "offset(", "text(\"ab\"", "linear(", "light(", "render(frames=2)", "#", ":", ".", "**", "//", "%", "not ", "and ", "or ",
];

fn mutate(src: &str, r: &mut Rng) -> String {
    let mut s: Vec<char> = src.chars().collect();
    for _ in 0..1 + r.pick(4) {
        if s.is_empty() {
            break;
        }
        let at = r.pick(s.len() + 1).min(s.len());
        match r.pick(5) {
            0 => {
                let end = (at + 1 + r.pick(12)).min(s.len());
                s.drain(at..end);
            }
            1 | 2 => {
                let tok: Vec<char> = TOKENS[r.pick(TOKENS.len())].chars().collect();
                s.splice(at..at, tok);
            }
            3 => {
                // Replace a number with an extreme one.
                if let Some(k) = (at..s.len()).find(|&k| s[k].is_ascii_digit()) {
                    let end = (k..s.len()).find(|&e| !s[e].is_ascii_digit() && s[e] != '.').unwrap_or(s.len());
                    let v = ["0", "-0", "1e300", "-5", "0.0001", "99999", "nan", "3"][r.pick(8)];
                    s.splice(k..end, v.chars());
                }
            }
            _ => {
                // Duplicate a line.
                let lines: Vec<String> = s.iter().collect::<String>().lines().map(String::from).collect();
                if !lines.is_empty() {
                    let k = r.pick(lines.len());
                    let mut l2 = lines.clone();
                    l2.insert(k, lines[k].clone());
                    s = l2.join("\n").chars().collect();
                }
            }
        }
    }
    s.into_iter().collect()
}

#[test]
fn scripts_never_panic() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut seeds: Vec<String> = Vec::new();
    for dir in ["examples", "tests/cases"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "plume") {
                seeds.push(std::fs::read_to_string(e.path()).unwrap());
            }
        }
    }
    assert!(!seeds.is_empty());
    let assets = Rc::new(RefCell::new(Assets::default()));
    let mut r = Rng(0xfeed_f00d);
    let (mut ok, mut err) = (0, 0);
    let t0 = std::time::Instant::now();
    for case in 0..1500 {
        let src = mutate(&seeds[r.pick(seeds.len())], &mut r);
        // An allocation failure aborts without unwinding: PLUME_FUZZ_LAST=file keeps the case.
        if let Ok(p) = std::env::var("PLUME_FUZZ_LAST") {
            let _ = std::fs::write(&p, format!("# case {}\n{}", case, src));
        }
        let job = Job { src: src.clone(), base_dir: root.join("examples"), ..Default::default() };
        let tc = std::time::Instant::now();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&job, &assets)));
        if tc.elapsed().as_secs_f64() > 1.0 {
            eprintln!("slow case {} ({:.1}s):\n{}\n", case, tc.elapsed().as_secs_f64(), src);
        }
        match res {
            Ok(o) if o.ok => ok += 1,
            Ok(_) => err += 1,
            Err(_) => panic!("case {} panicked on:\n{}", case, src),
        }
    }
    eprintln!("{} ran, {} errors, {:.1}s", ok, err, t0.elapsed().as_secs_f64());
}
