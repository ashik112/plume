# FAQ

## Using Plume

**How do I install Plume and connect it to Claude, Codex, Cursor or another MCP client?**
Run the installer: `curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | sh`
on Linux and macOS, `irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex`
in PowerShell on Windows. It downloads Plume from the latest release (no Rust needed), puts `plume`
on your PATH, saves the agent skill for Claude Code, and prints the MCP line for your machine. For Claude
Code that line is `claude mcp add --scope user plume -- plume mcp`. Other clients:
[docs/MCP.md](MCP.md). Without MCP, any agent with a shell can run `plume eval` directly.

**Do I need to learn the language?**
No. Your agent does: `plume spec` is the whole language in about a screen, and the skill teaches
the loop. You ask in plain words ("a round badge that says FRESH, orange, with a dashed rim") and
the agent writes and checks the script. To edit by hand, scripts are short and readable, and the
SVG output opens in Inkscape, Illustrator, Figma or a browser.

**Can Plume make animation and video?**
Yes. `render(frames=48, fps=24)` runs the script once per frame with `t` (seconds)
and `frame` set, so `| rot(360 * t)` spins a part. `--out f.gif` writes a looping GIF, `f.apng`
a full-colour animated PNG, and `f.png` numbered frames. `--out f.mp4` writes a video and needs
the `ffmpeg` program (on the PATH, or its path in `PLUME_FFMPEG`). `anims=` names the scenes,
`fade=0.5` dissolves between them and `audio=` adds one sound file. It suits short drawn clips: there
is no voice, no timeline to edit and no filmed footage.

**Can it make game sprites?**
Yes. `render(sheet=true, anims=[("idle", 4, 6), ("walk", 8, 12)])` writes every frame into one
transparent PNG plus a JSON file in the TexturePacker/Aseprite form that Phaser and PixiJS load
directly; it also gives the grid for Godot's and Unity's sprite slicers. Each frame knows its
animation (`anim`) and its frame within it. See [`examples/hero.plume`](../examples/hero.plume).

**Can it draw characters and organic shapes?**
Yes, from shapes: circles swept along a spline make a tapering body, blobs and smooth curves make
leaves and clouds, warps make hand-drawn edges, and booleans join it all into clean outlines.
For sketches, `| pencil()` redraws any line as a graphite stroke that tapers, wobbles slightly and
catches the paper's grain. Short curves with `pencil(taper=(0.05, 0.95))` make lashes and hair
flicks. `| hatch(tone=(0.1, 0.9))` shades a part with pencil strokes that fade across it, such as a
lock of hair dark at the tip. A point written `(x, y, "corner")` keeps a curve sharp there, for
example at a collar tip. The sprite and the pencil studies in the gallery are examples
([`examples/pencil.plume`](../examples/pencil.plume)). It is not a painting tool: there are no
brushes, photos or photoreal textures.

**Can Plume make pixel art?**
Yes. Add `render(pixel=true, scale=8)` and each canvas unit becomes one art pixel. Shapes get hard
edges with no anti-aliasing (a pixel is in a shape when half of it is covered), and the picture is
scaled up in whole blocks. `palette="pico8"` (or `"gameboy"`, `"db16"`, a list of colours, or a
number of colours to pick from the picture) snaps every colour to that palette. Dithering is off
unless you set `dither=true`. It works for PNG, GIF, APNG, numbered frames and sprite sheets. SVG
output is the grid as crisp squares. Shadows become flat shapes and glows become flat rings. A
warning names any part too small or thin to show at that size.
[`examples/pixel_hero.plume`](../examples/pixel_hero.plume) is the hero sprite sheet with
`pixel=true` added, and [`examples/pixel_potion.plume`](../examples/pixel_potion.plume) is a
32 x 32 icon.

**Does it run on Windows, macOS and Linux?**
It is plain Rust with no dependencies, so it builds natively anywhere Rust does. It is developed,
tested and benchmarked on Windows; the CI and release workflows build and test it on Linux, macOS
and Windows.

**What are the system requirements?**
Any 64-bit machine. The binary is about 2 MB and checking a typical picture takes a few
milliseconds and a few megabytes of memory. No GPU, network, fonts or libraries are needed.

**Which formats does Plume write? What is missing?**
PNG (with transparency), SVG, GIF, APNG, numbered PNG frames, sprite sheets with JSON, and
MP4 if ffmpeg is installed. It reads PNG images and TrueType fonts. It does not write PDF or WebP, and does not read SVG or
JPEG.

**Can one part have more than one colour?**
A part has one fill (a colour, gradient or pattern) and one stroke. Keep differently coloured
pieces as separate parts: that is also what lets the checks tell you about each one.

**What is missing compared with Illustrator or Inkscape?**
There is no editing window: Plume is driven by scripts, for agents. It has no brushes, mesh
gradients, raster filters beyond blur and grain, PDF or print colour (CMYK), and it does not
import SVG. What it adds: every part is measured and checked, mistakes come back as warnings, and
a picture is a short script an agent can change by asking.

**How does it compare with the other tools an agent could use?**
See [bench/results/BENCH.md](../bench/results/BENCH.md): the same 20 pictures drawn with
Plume, hand-written SVG in Chrome and in Inkscape, p5.js and Manim, plus 8 planted mistakes.
Plume is 54 to 73 times faster (16 times faster than Chrome kept open, on 48-frame animations), uses 16 to 120 times less memory and reports all 8 mistakes;
the others report 1 each. In a test of Claude drawing ten everyday pictures with Plume and with
hand-written SVG ([bench/agents/RESULTS.md](../bench/agents/RESULTS.md)), the pictures were
equally good, and the SVG agents spent fewer tokens: when an agent can look at its picture,
Plume's checks matter most for larger pictures and for mistakes that are easy to miss by eye.

## How it works

**How does it work inside?**
- **Exact geometry.** Every shape is a polygon region; curves are flattened to 0.05 units.
  Booleans, strokes and offsets go through one overlay:
  - points are snapped to a 2^26 integer grid;
  - edges are snap-rounded through hot pixels (Hobby; Guibas–Marimont), then cut where they
    touch;
  - winding numbers come from an exact i128 ray cast, and edges are linked by sharpest left
    turn.

  Touching, overlapping and coincident edges are the cases that break floating-point clippers,
  and they come out right here. Two boxes sharing an edge union into one contour.
- **Strokes and offsets** are unions of convex pieces: a quad per edge, a wedge per join, and
  caps. A shape shrinks by boolean difference with that band.
- **Rendering:** an exact-area coverage rasterizer (anti-aliasing with no supersampling, and no
  seams between abutting shapes); premultiplied sRGB compositing that matches browsers; CSS-style
  Gaussian shadows; bevels lit from a height field built from a distance transform; lights shaded
  by soft shadows traced through a distance field.
- **Checks** rasterize every part's silhouette at low resolution. A part's visible share is
  measured against everything drawn after it, text contrast against the colour behind the text,
  and off-canvas area exactly by intersection. A gap between parts is reported only where it
  would show: not where a later opaque part covers it.
- **Everything is built in:** DEFLATE, PNG/APNG, GIF with an Oklab palette and dithering that
  stays still between frames, a TrueType reader with kerning, a stroke font, JSON, and the MCP
  server. There are no crates.

**Why a new language instead of SVG?**
SVG describes a picture well but says nothing back. An agent that writes SVG can't tell that a
label runs off the edge, that a shape sits behind another, or that two parts miss each other by
half a pixel. Plume's scripts are shorter than the SVG they produce. Each named part comes back
with exact numbers, and likely mistakes come back as warnings. Plume also writes SVG when you
need it.

**What does "checked" mean exactly?**
For every named part, `plume eval` reports:
- **area:** exact, from the polygon;
- **box:** its bounding box;
- **pieces:** separate pieces;
- **holes:** holes in it;
- **visible:** its share of the area that is not covered by later parts (from a coverage
  raster, longest side 480 px);
- **outside:** its share of the area off the canvas (exact);
- **contrast** (text only): the WCAG contrast ratio against the colour behind it.

Warnings are judgements on top of those numbers:
- hidden parts, with the parts that hide them;
- parts off the canvas;
- near misses (gap under 0.75 units) that leave a hairline;
- unreadable text;
- cuts that remove nothing, intersects that leave nothing;
- cutters that are also drawn;
- self-crossing polygons;
- fills lost to `add`;
- unnamed parts, and functions that hide built-ins;
- a missing `canvas()` when parts reach past the default size.

**How exact is the geometry?**
Curves are flattened to within 0.05 canvas units (finer when you render at high scale). From then
on everything is exact. Booleans, strokes and offsets run on an integer grid of about 2^26 steps
across the input, with exact predicates. Shapes that touch, overlap or share edges therefore come
out clean: two rectangles sharing an edge union into one, and a cut that only grazes removes
nothing. The fuzz suite checks the inclusion–exclusion identities on random input to 1e-6.

**Why are shapes centred on `at=`?**
A shape placed by its centre is easy to rotate, mirror, copy around a point and line up. Use
`anchor=` to place a corner or edge instead. `poly()` and `path()` are the exception: they keep
the coordinates you write, because you wrote them where you wanted them. If a part lands round
(0, 0), the warning tells you to give it `at=`.

**Why is y down?**
SVG, CSS, image files and nearly every 2D API use y down. Agents already think in it, and the SVG
output maps one to one.

**Can it use my fonts?**
- `font="plume"` (the default) is a stroke font built into the binary. It looks the same on every
  machine, and `weight=` sets its thickness.
- `font="sans"`, `"serif"`, `"mono"` and `"sans-bold"` find a system font.
- Any `.ttf` or `.ttc` path works too. TrueType outlines and kerning are read directly.
- CFF-flavoured `.otf` files are not supported yet.

**What do lights do?**
With at least one `light()`, the whole picture is lit:
- Ambient light reaches everywhere.
- Point, spot and sun lights fall off with distance.
- Parts marked `cast()` throw soft shadows: penumbrae grow with the light's `size=` and with
  distance, and shadows fade out over `fade=`.
- `unlit()` parts keep their full colour (lamps, screens, neon).
- `halo=` adds a visible glow round the light.
- `bevel()` on a part is lit from the brightest light.

**Is the SVG the same as the PNG?**
Shapes, gradients, strokes, opacity, blend modes, shadows, glows and blur are all real SVG.
Plume embeds a part as a PNG inside the SVG when SVG can't express what it does: patterns,
conic gradients, bevels, inner shadows and grain. OKLab gradients get extra stops so they look the
same. Lighting, vignette and film grain stay in the PNG only, and
`eval` warns that the SVG leaves them out.

**How fast is it?**
Checking a typical illustration takes 2–70 ms. Rendering a 1000-px picture takes 50–450 ms on a
6-core desktop, with rows spread over all cores. Against other tools: [bench/results/BENCH.md](../bench/results/BENCH.md).

**How big can a picture be?**
Up to 16384 px on a side and 100 million pixels. Animations held in memory for GIF/APNG are
capped at about 600 MB of frames. Write an MP4 or numbered PNG frames (`--out f.png` with
`frames > 1`) for longer ones.

**What stops a runaway script?**
These limits hold however a script misbehaves:
- 200 million evaluation steps;
- 1 million list items;
- call depth 160;
- nesting depth 200.

Each fails with an error that names the line. The fuzz suite runs mutated scripts to check that
nothing crashes the engine.

**Does it need the network, a GPU or anything installed?**
No. It is one static binary built from Rust's standard library alone. DEFLATE, PNG, APNG, GIF,
TrueType, JSON and the MCP server are all part of it. Only MP4 output calls another program, ffmpeg.
