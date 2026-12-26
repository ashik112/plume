//! The scene a script builds: parts (a region plus its look), the canvas, lights and render
//! settings.

use crate::color::Rgba;
use crate::geom::pencil::{Mark, MAX_MARKS};
use crate::geom::stroke::{Cap, Join};
use crate::geom::{Affine, Region, V2};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Srgb,
    Oklab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternKind {
    Noise,
    Grain,
    Stripes,
    Checker,
    Dots,
    Hatch,
    Cross,
    Waves,
    Wood,
    Marble,
    Cells,
    Paper,
    Brick,
    Scales,
    Streak,
    Smudge,
}

impl PatternKind {
    pub const ALL: [(&'static str, PatternKind); 16] = [
        ("noise", PatternKind::Noise),
        ("grain", PatternKind::Grain),
        ("stripes", PatternKind::Stripes),
        ("checker", PatternKind::Checker),
        ("dots", PatternKind::Dots),
        ("hatch", PatternKind::Hatch),
        ("cross", PatternKind::Cross),
        ("waves", PatternKind::Waves),
        ("wood", PatternKind::Wood),
        ("marble", PatternKind::Marble),
        ("cells", PatternKind::Cells),
        ("paper", PatternKind::Paper),
        ("brick", PatternKind::Brick),
        ("scales", PatternKind::Scales),
        ("streak", PatternKind::Streak),
        ("smudge", PatternKind::Smudge),
    ];
    pub fn name(self) -> &'static str {
        PatternKind::ALL.iter().find(|(_, k)| *k == self).map(|(n, _)| *n).unwrap_or("noise")
    }
}

/// An RGBA8 image loaded from a PNG.
#[derive(Debug)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// Whether any pixel is less than solid.
    pub see_through: bool,
    pub path: String,
}

#[derive(Clone, Debug)]
pub enum PaintKind {
    Solid(Rgba),
    /// Colour runs from p0 to p1 (paint space).
    Linear { stops: Vec<(f64, Rgba)>, p0: V2, p1: V2 },
    Radial { stops: Vec<(f64, Rgba)>, c: V2, r: f64 },
    /// Colour turns about c, starting at `angle` degrees.
    Conic { stops: Vec<(f64, Rgba)>, c: V2, angle: f64 },
    /// A procedural pattern mixing two paints.
    Pattern { kind: PatternKind, a: Box<Paint>, b: Box<Paint>, scale: f64, angle: f64, seed: u64, amount: f64 },
    /// An image stretched over the rectangle at `min` of size `size` (paint space).
    Image { img: std::sync::Arc<Image>, min: V2, size: V2 },
}

/// A paint and where it sits: `inv` maps canvas coordinates into the paint's own space, so a
/// gradient or pattern moves, turns and scales with its part.
#[derive(Clone, Debug)]
pub struct Paint {
    pub kind: PaintKind,
    pub inv: Affine,
    pub space: Space,
    /// Positions given as fractions of the part's box, resolved when the paint is applied.
    pub relative: bool,
}

impl Paint {
    pub fn solid(c: Rgba) -> Paint {
        Paint { kind: PaintKind::Solid(c), inv: Affine::ID, space: Space::Srgb, relative: false }
    }
    /// Whether this is a picture with see-through parts, which cast no shadow.
    pub fn is_cutout(&self) -> bool {
        matches!(&self.kind, PaintKind::Image { img, .. } if img.see_through)
    }
    pub fn as_solid(&self) -> Option<Rgba> {
        match self.kind {
            PaintKind::Solid(c) => Some(c),
            _ => None,
        }
    }
    /// Moves the paint with a part transformed by `m`.
    pub fn transform(&mut self, m: &Affine) {
        if let Some(mi) = m.inverse() {
            self.inv = self.inv.after(mi);
        }
        if let PaintKind::Pattern { a, b, .. } = &mut self.kind {
            a.transform(m);
            b.transform(m);
        }
    }
    /// A representative flat colour (for reports, contrast checks and flat exports).
    pub fn average(&self) -> Rgba {
        fn avg(stops: &[(f64, Rgba)]) -> Rgba {
            if stops.is_empty() {
                return crate::color::CLEAR;
            }
            let n = stops.len() as f64;
            let s = stops.iter().fold([0.0; 4], |acc, (_, c)| [acc[0] + c.r, acc[1] + c.g, acc[2] + c.b, acc[3] + c.a]);
            crate::color::rgba(s[0] / n, s[1] / n, s[2] / n, s[3] / n)
        }
        match &self.kind {
            PaintKind::Solid(c) => *c,
            PaintKind::Linear { stops, .. } | PaintKind::Radial { stops, .. } | PaintKind::Conic { stops, .. } => avg(stops),
            PaintKind::Pattern { a, b, .. } => a.average().lerp(b.average(), 0.35),
            PaintKind::Image { img, .. } => {
                let mut s = [0.0f64; 4];
                let n = (img.w as usize * img.h as usize).max(1);
                let step = (n / 4096).max(1);
                let mut k = 0.0;
                for px in img.rgba.chunks_exact(4).step_by(step) {
                    for c in 0..4 {
                        s[c] += px[c] as f64 / 255.0;
                    }
                    k += 1.0;
                }
                let k = f64::max(k, 1.0);
                crate::color::rgba(s[0] / k, s[1] / k, s[2] / k, s[3] / k)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
    SoftLight,
    Difference,
}

impl Blend {
    pub const ALL: [(&'static str, Blend); 9] = [
        ("normal", Blend::Normal),
        ("multiply", Blend::Multiply),
        ("screen", Blend::Screen),
        ("overlay", Blend::Overlay),
        ("darken", Blend::Darken),
        ("lighten", Blend::Lighten),
        ("add", Blend::Add),
        ("soft_light", Blend::SoftLight),
        ("difference", Blend::Difference),
    ];
    pub fn name(self) -> &'static str {
        Blend::ALL.iter().find(|(_, k)| *k == self).map(|(n, _)| *n).unwrap_or("normal")
    }
    /// The CSS mix-blend-mode keyword.
    pub fn css(self) -> &'static str {
        match self {
            Blend::Add => "plus-lighter",
            Blend::SoftLight => "soft-light",
            b => b.name(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct StrokeSpec {
    pub paint: Paint,
    pub width: f64,
    pub join: Join,
    pub cap: Cap,
    pub dash: Vec<f64>,
    /// -1 inside the outline, 0 centred on it, 1 outside.
    pub align: f64,
}

#[derive(Clone, Debug)]
pub struct Shadow {
    pub offset: V2,
    pub blur: f64,
    pub spread: f64,
    pub color: Rgba,
}

#[derive(Clone, Debug)]
pub struct Bevel {
    pub width: f64,
    pub depth: f64,
    /// Where the light comes from when the scene has no lights, degrees (screen, clockwise from +x).
    pub angle: f64,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub fill: Option<Paint>,
    pub stroke: Option<StrokeSpec>,
    pub opacity: f64,
    pub blend: Blend,
    pub shadows: Vec<Shadow>,
    pub glow: Option<Shadow>,
    pub inner: Option<Shadow>,
    pub blur: f64,
    /// How far in from its outline the fill fades out, canvas units (0: a sharp edge).
    pub feather: f64,
    /// A streak fill: how far in from where the outline cuts across the streaks they may stop,
    /// canvas units, each streak at its own point, so the shading ends raggedly as strokes do
    /// (0: cut clean at the outline).
    pub fray: f64,
    pub bevel: Option<Bevel>,
    pub grain: f64,
    pub z: f64,
    pub cast: bool,
    pub unlit: bool,
}

pub const DEFAULT_FILL: Rgba = crate::color::rgba(0.5, 0.5, 0.5, 1.0);

impl Default for Style {
    fn default() -> Style {
        Style {
            fill: Some(Paint::solid(DEFAULT_FILL)),
            stroke: None,
            opacity: 1.0,
            blend: Blend::Normal,
            shadows: Vec::new(),
            glow: None,
            inner: None,
            blur: 0.0,
            feather: 0.0,
            fray: 0.0,
            bevel: None,
            grain: 0.0,
            z: 0.0,
            cast: false,
            unlit: false,
        }
    }
}

impl Style {
    /// How far the part's look reaches past its outline (stroke, shadows, glow, blur).
    pub fn reach(&self) -> f64 {
        let mut r = 0.0f64;
        if let Some(s) = &self.stroke {
            r = r.max(s.width * if s.align > 0.0 { 1.0 } else { 0.5 } * if s.join == Join::Miter { 4.0 } else { 1.0 });
        }
        for s in self.shadows.iter().chain(self.glow.iter()) {
            r = r.max(s.offset.len() + s.blur * 3.0 + s.spread.max(0.0));
        }
        r + self.blur * 3.0
    }
    /// Scales the sizes in the look along with a part scaled by `k`.
    pub fn scale(&mut self, k: f64) {
        if let Some(s) = &mut self.stroke {
            s.width *= k;
            for d in &mut s.dash {
                *d *= k;
            }
        }
        for s in self.shadows.iter_mut().chain(self.glow.iter_mut()).chain(self.inner.iter_mut()) {
            s.offset = s.offset * k;
            s.blur *= k;
            s.spread *= k;
        }
        self.blur *= k;
        self.feather *= k;
        self.fray *= k;
        if let Some(b) = &mut self.bevel {
            b.width *= k;
        }
    }
    pub fn transform(&mut self, m: &Affine) {
        if let Some(p) = &mut self.fill {
            p.transform(m);
        }
        if let Some(s) = &mut self.stroke {
            s.paint.transform(m);
        }
        // Shadow offsets stay screen-aligned (the light does not turn with the part).
        let k = m.det().abs().sqrt();
        if (k - 1.0).abs() > 1e-12 && k > 0.0 {
            self.scale(k);
        }
    }
}

/// What a text part was made from, for the legibility checks.
#[derive(Clone, Debug)]
pub struct TextInfo {
    pub text: String,
    pub size: f64,
}

/// The centrelines a line(), curve() or built-in-font text() part was stroked along, so
/// pencil() can draw along them again.
#[derive(Clone, Debug)]
pub struct Spine {
    pub paths: Vec<(Vec<V2>, bool)>,
    pub width: f64,
    /// line(taper=): the fractions of the length over which the start and the end narrow.
    pub taper: Option<(f64, f64)>,
}

/// Pencil marks (pencil(), hatch()): a part that has them is drawn as these strokes, in its fill
/// colour, instead of as a filled area.
#[derive(Clone, Debug)]
pub struct Sketch {
    pub marks: Vec<Mark>,
    /// How much of the paper's tooth shows through the graphite, 0 to 1.
    pub grain: f64,
    /// Clip the marks to the part's region (hatching, or a pencil part reshaped later).
    pub clip: bool,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub region: Region,
    pub style: Style,
    pub text: Option<TextInfo>,
    /// The script name this part was last bound to (for warnings about reuse).
    pub src: Option<Rc<str>>,
    pub spine: Option<Rc<Spine>>,
    pub sketch: Option<Rc<Sketch>>,
}

impl Part {
    pub fn new(region: Region) -> Part {
        Part { region, style: Style::default(), text: None, src: None, spine: None, sketch: None }
    }
    pub fn transform(&mut self, m: &Affine) {
        self.region = self.region.transform(m);
        self.style.transform(m);
        if let Some(s) = &mut self.spine {
            let s = Rc::make_mut(s);
            for (pts, _) in &mut s.paths {
                for p in pts.iter_mut() {
                    *p = m.apply(*p);
                }
            }
            s.width *= m.det().abs().sqrt();
        }
        if let Some(s) = &mut self.sketch {
            for mk in &mut Rc::make_mut(s).marks {
                mk.transform(m);
            }
        }
    }
    /// Gives the part a new outline from an operation that reshapes it: its centrelines no
    /// longer describe it, and its pencil marks are clipped to the new outline.
    pub fn reshape(&mut self, r: Region) {
        self.region = r;
        self.spine = None;
        if let Some(s) = &mut self.sketch {
            Rc::make_mut(s).clip = true;
        }
    }
    /// Adds copies of `o`'s centrelines and pencil marks, moved by each of `ms`, to this part
    /// (for copies, unions and mirrors). When either part lacks them, the joined part has none
    /// either: it is drawn as a plain fill, and pencil() outlines it.
    /// Fails when `n` copies of this part would hold too many pencil marks; ops that copy check
    /// it before the copies' shapes are joined, which takes long for many copies.
    pub fn copies_fit(&self, n: usize) -> Result<(), String> {
        match &self.sketch {
            Some(s) if s.marks.len().saturating_mul(n) > MAX_MARKS => {
                Err(format!("the copies would hold {} pencil marks; at most {}: make fewer copies, or pencil or hatch after copying", s.marks.len().saturating_mul(n), MAX_MARKS))
            }
            _ => Ok(()),
        }
    }

    pub fn join_extras(&mut self, o: &Part, ms: &[Affine]) -> Result<(), String> {
        let too_many = self.spine.as_ref().map_or(0, |s| s.paths.len()) + o.spine.as_ref().map_or(0, |s| s.paths.len()).saturating_mul(ms.len()) > MAX_MARKS;
        match (&mut self.spine, &o.spine) {
            (Some(s), Some(os)) if !too_many => {
                let s = Rc::make_mut(s);
                for m in ms {
                    for (pts, closed) in &os.paths {
                        s.paths.push((pts.iter().map(|p| m.apply(*p)).collect(), *closed));
                    }
                }
            }
            _ => self.spine = None,
        }
        match (&mut self.sketch, &o.sketch) {
            (Some(s), Some(os)) => {
                if s.marks.len() + os.marks.len() * ms.len() > MAX_MARKS {
                    return Err(format!("the copies would hold {} pencil marks; at most {}: make fewer copies, or pencil or hatch after copying", s.marks.len() + os.marks.len() * ms.len(), MAX_MARKS));
                }
                let s = Rc::make_mut(s);
                s.clip |= os.clip;
                for m in ms {
                    for mk in &os.marks {
                        let mut mk = mk.clone();
                        mk.transform(m);
                        s.marks.push(mk);
                    }
                }
            }
            _ => self.sketch = None,
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    Point,
    /// A cone pointing along `dir` degrees, `angle` wide.
    Spot { dir: f64, angle: f64 },
    /// Parallel light travelling along `dir` degrees (the sun).
    Sun { dir: f64 },
}

#[derive(Clone, Debug)]
pub struct Light {
    pub kind: LightKind,
    pub pos: V2,
    pub color: Rgba,
    /// Brightness at the light's centre (1 = full white).
    pub power: f64,
    /// Distance at which a point light has faded to half.
    pub radius: f64,
    /// The light's own size: larger gives softer shadows.
    pub size: f64,
    /// Whether the light itself shows as a soft glow.
    pub halo: f64,
    /// How dark the shadows of cast() parts get, 0 to 1.
    pub shadow: f64,
    /// Distance behind a caster over which its shadow fades out (0: never).
    pub fade: f64,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub width: f64,
    pub height: f64,
    pub background: Option<Paint>,
    /// Pixels per canvas unit.
    pub scale: f64,
    pub frames: usize,
    pub fps: f64,
    pub ambient: Rgba,
    pub ambient_level: f64,
    pub vignette: f64,
    pub grain: f64,
    pub seed: u64,
    pub transparent: bool,
    pub threads: usize,
    pub canvas_set: bool,
    /// Write .png outputs as one sprite sheet: Some(columns), Some(0) for automatic columns.
    pub sheet: Option<usize>,
    /// Named animations, played one after another; their frames add up to `frames`.
    pub anims: Vec<Anim>,
    /// Pixel art: the size of one art pixel in canvas units. Shapes are rendered without
    /// anti-aliasing on that grid and scaled up with nearest neighbour.
    pub pixel: Option<f64>,
    /// Pixel art: the colours every pixel snaps to.
    pub palette: Option<PixelPalette>,
    /// Pixel art: ordered dithering between palette colours.
    pub dither: bool,
    /// The sound of an .mp4, as the script names the file.
    pub audio: Option<String>,
    /// An .mp4 with several anims: each one after the first fades in over the last picture of the
    /// one before, for this many seconds (0: a cut).
    pub fade: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PixelPalette {
    Colors(Vec<Rgba>),
    /// This many colours, chosen from the picture.
    Count(usize),
}

/// One named animation of a sprite: `frames` frames at its own fps (None: the render fps).
#[derive(Clone, Debug)]
pub struct Anim {
    pub name: String,
    pub frames: usize,
    pub fps: Option<f64>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            width: 800.0,
            height: 600.0,
            background: None,
            scale: 1.0,
            frames: 1,
            fps: 24.0,
            ambient: crate::color::WHITE,
            ambient_level: 0.25,
            vignette: 0.0,
            grain: 0.0,
            seed: 0,
            transparent: false,
            threads: 0,
            canvas_set: false,
            sheet: None,
            anims: Vec::new(),
            pixel: None,
            palette: None,
            dither: false,
            audio: None,
            fade: 0.0,
        }
    }
}

/// One evaluated frame: parts in drawing order plus everything else the script set.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub parts: Vec<(Rc<str>, Part)>,
    pub lights: Vec<Light>,
    pub settings: Settings,
    pub warnings: Vec<String>,
    pub log: Vec<String>,
}
