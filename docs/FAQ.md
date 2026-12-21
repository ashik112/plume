# FAQ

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
6-core desktop, with rows spread over all cores. See the benchmarks in the README.

**How big can a picture be?**
Up to 16384 px on a side and 100 million pixels. Animations held in memory for GIF/APNG are
capped at about 600 MB of frames. Write numbered PNG frames (`--out f.png` with `frames > 1`) for
longer ones.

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
TrueType, JSON and the MCP server are all part of it.
