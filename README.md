# Plume

**A 2D illustration engine built for AI agents.** A short script goes in; checked shapes and
finished pictures come out: PNG, SVG, GIF and APNG. One 1.3 MB binary, no dependencies, no GPU,
no fonts or libraries to install.

```
canvas(400, 400, bg="#f4efe6")
_c = (200, 200)
badge = star(12, 150, 128, at=_c) | round(6) | fill(linear("#f5821f", "#c4380a")) | shadow(dy=8, blur=18)
rim = circle(108, at=_c) | fill("none") | stroke("white", w=6, dash=[2, 10])
label = text("FRESH", size=64, weight=0.14, at=_c) | fill("white")
```

```
$ plume eval sticker.plume --out sticker.png
canvas 400 x 400, 3 parts
- badge: area=59587 bbox=(51.71, 51.71)..(348.29, 348.29) vis=87%
- rim: area=36621 bbox=(92, 92)..(308, 308) vis=99%
- label: text="FRESH" area=5466 bbox=(96.32, 170.89)..(303.68, 225.91) pieces=5 holes=1 contrast=3.7
wrote sticker.png
```

| | | |
|---|---|---|
| ![sticker](docs/gallery/sticker.png) | ![icon](docs/gallery/app_icon.png) | ![flower](docs/gallery/flower.png) |
| ![poster](docs/gallery/poster.png) | ![lamp](docs/gallery/night_lamp.png) | ![bounce](docs/gallery/bounce.gif) |

![sunset](docs/gallery/sunset.png)
![patterns](docs/gallery/patterns.png)
![dragon](docs/gallery/dragon.png)
![hero sprite sheet: idle, walk and jump](docs/gallery/hero.png)

Every picture above is one of the scripts in [`examples/`](examples), rendered by Plume with no
touch-ups.

## Why

An agent drawing with SVG or a canvas API works blind. It writes coordinates and hopes. It cannot
see that a label runs off the edge, that a shape hides behind another, or that white text on
pale orange can't be read. Plume gives it a language made for this work, and **numbers it can
check**, so a mistake shows up in the report before anyone looks at the picture:

- **Every named part is reported:** exact area, box, number of pieces and holes, how much of it
  is actually visible, how much is off the canvas, and, for text, its contrast against what is
  behind it.
- **Warnings name the likely mistake and the fix:**
  - *part 'small' is hidden (0% visible): 'big' drawn after it covers it; move it later in the script or give it z=1*
  - *line 2: cut removed nothing: the cutter (140, 140)..(160, 160) misses the part (25, 25)..(75, 75)*
  - *text 'label' is hard to read: contrast 2.2:1 against what is behind it (#ff9142), under the 3.0:1 it needs; darken or lighten one*
  - *part 'c' is mostly off the canvas (75% outside, box (-10, -10)..(10, 10)); it sits round (0, 0): shapes are centred on at=, so give it at=(x, y)*
  - *parts 'a' and 'b' almost touch (gap 0.3): a hairline of background shows between them; overlap them or move one away*
- **Errors point at the line and column, with a suggestion:**
  `line 2 col 5: unknown function 'circel'; did you mean 'circle'?`
- **`--ascii` draws a text picture** of the layout (one letter per part) for an agent that can't
  see images. `--preview` writes a quick 400 px PNG for one that can.

## Install

You need a Rust toolchain ([rustup](https://rustup.rs)); Plume uses the standard library only.

```sh
# Linux / macOS
sh tools/install.sh          # builds, installs to ~/.local/bin, prints the MCP config
# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -File tools\install.ps1
```

Or build it by hand: `cargo build --release` gives `target/release/plume`.

## Use

```sh
plume spec                    # the language on one screen (plume spec look|scene|anim|more|cli|all)
plume eval f.plume            # run and check: one line per part, then warnings
plume eval --json f.plume     # the same as JSON, for programs
plume eval --ascii f.plume    # plus a text picture of the layout
plume eval --preview --out p.png f.plume   # a quick 400 px look
plume eval --out f.png --out f.svg f.plume  # the finished picture
plume eval --out f.gif f.plume              # an animation (render(frames=48) in the script)
plume eval --out hero.png hero.plume        # a sprite sheet plus hero.json (render(sheet=true) in the script)
plume eval --set w=3 --set 'c="red"' f.plume # override the script's first w = ... and c = ...
plume eval --out-dir out --ext png --ext svg --variant n=3 --variant n=5 a.plume b.plume
                              # batch: each script and variant, one JSON line each
plume mcp                     # an MCP server on stdio (tools: spec, eval, render)
```

### With an agent

**MCP (Claude Code, Claude Desktop and other MCP clients).** Plume is its own MCP server:

```sh
claude mcp add plume -- plume mcp
```

or in a client's JSON config:

```json
{ "mcpServers": { "plume": { "command": "plume", "args": ["mcp"] } } }
```

The server has three tools:
- **`spec`**: the language reference.
- **`eval`**: run and check; it also runs batches of scripts and variants.
- **`render`**: write the picture, and send a small copy back so the agent can see it.

**Skill.** [`skills/plume/SKILL.md`](skills/plume/SKILL.md) teaches an agent the loop: write,
`eval`, read the report, fix, then render. Copy the folder into your agent's skills directory,
for example `~/.claude/skills/plume/`.

## The language in brief

`plume spec` is the full reference; it fits on one screen. In brief:

- **Parts and pipes.** `name = shape(...) | op(...) | ...` makes a part. Parts draw in script
  order, later ones on top. A name starting with `_` is a helper and is not drawn.
- **Coordinates.** Canvas units, x to the right, **y down**, origin top-left. Angles are in
  degrees, clockwise from 3 o'clock.
- **Placement.** Shapes are centred on `at=` (default `(0, 0)`). `anchor="top_left"` and the
  like pick another point of the box. `at=[...]` makes a copy at each point.
- **Shapes:**
  - `rect`, `square`, `circle`, `ellipse`, `ngon`, `star`, `ring`, `pie`, `arc`, `blob`,
    `heart`, `drop`;
  - `poly` and `path` (SVG path data), which keep the coordinates you write;
  - `line` and `curve`, which make strokes;
  - `text`, with a built-in font that looks the same on every machine, or any `.ttf`;
  - `image` (PNG).
- **Booleans and transforms:**
  - booleans: `add`/`cut`/`intersect`/`xor` (or `+ - *`);
  - transforms: `move`, `place`, `align`, `on`, `rot`, `scale`, `skew`, `flip`, `mirror`;
  - copies: `around`, `array`, `grid`;
  - reshaping: `offset`, `round` (rounds the corners), `outline`, `smooth`, `hull`;
  - warps: `wobble`, `wave`, `bend`, `taper`, `twist`.
- **Look:**
  - paint: `fill` with a colour, a `linear`/`radial`/`conic` gradient, or one of 14 procedural
    patterns; `stroke` (dashes, joins, caps, inside/outside);
  - effects: `shadow`, `glow`, `inner` shadow, `bevel`, `blur`, `grain`;
  - compositing: `opacity`, nine blend modes, `z` order.
- **Light:**
  - point, spot and sun lights; ambient light;
  - soft shadows from `cast()` parts;
  - halos, and `unlit()` parts that stay at full colour (lamps, screens, neon).
- **Programming:** `def`, comprehensions, `a if c else b`, lists, 14 palettes, and noise and
  random functions with seeds.
- **Animation:** `render(frames=48, fps=24)` runs the script once per frame with `t` set to the
  time in seconds.
- **Game sprites:** `render(sheet=true, anims=[("idle", 4), ("walk", 8, 12)])` writes every frame
  into one transparent PNG plus a JSON file in the TexturePacker/Aseprite format that Phaser, PixiJS
  and most engine importers read: frame positions, durations, tags and a grid for Godot or Unity.
  Each frame knows its animation (`anim`) and its frame within it.

## How it works

- **Exact geometry.** Every shape is a polygon region; curves are flattened to 0.05 units.
  Booleans, strokes and offsets go through one overlay:
  - points are snapped to a 2^26 integer grid;
  - edges are snap-rounded through hot pixels (Hobby; Guibas–Marimont), then cut where they
    touch;
  - winding numbers come from an exact i128 ray cast, and edges are linked by sharpest left
    turn.

  Touching, overlapping and coincident edges are the cases that break floating-point clippers,
  and they come out right here. Two boxes sharing an edge union into one contour. The fuzz suite
  checks `A + B = (A ∪ B) + (A ∩ B)` and its relatives on random shapes, strokes and
  self-crossing polygons.
- **Strokes and offsets** are unions of convex pieces: a quad per edge, a wedge per join, and
  caps. A shape shrinks by boolean difference with that band.
- **Rendering:**
  - an exact-area coverage rasterizer (anti-aliasing with no supersampling, and no seams between
    abutting shapes);
  - premultiplied sRGB compositing that matches browsers;
  - CSS-style Gaussian shadows;
  - bevels lit from a height field built from a distance transform;
  - lights shaded by soft shadows traced through a distance field.
- **Checks** rasterize every part's silhouette at low resolution. A part's visible share is
  measured against everything drawn after it, text contrast against the colour behind the
  text, and off-canvas area exactly by intersection.
- **Everything is built in:** DEFLATE, PNG/APNG, GIF with an Oklab palette and dithering that
  stays still between frames, a TrueType reader with kerning, a stroke font, JSON, and the MCP
  server. There are no crates.

## Benchmarks

AMD Ryzen 5 3600 (6 cores), Windows 11, release build; best of three runs, as reported in
`elapsed_ms`.

| example | parts | check only | check + render | output |
|---|---:|---:|---:|---|
| sticker | 3 | 17 ms | 45 ms | 400×400 PNG |
| app_icon | 4 | 10 ms | 84 ms | 512×512 PNG |
| flower | 5 | 13 ms | 86 ms | 600×800 PNG |
| sunset | 17 | 8 ms | 261 ms | 1200×700 PNG |
| night_lamp (lit, soft shadows) | 12 | 7 ms | 449 ms | 1000×640 PNG |
| patterns | 28 | 40 ms | 162 ms | 1000×760 PNG |
| poster (wrapped text) | 19 | 71 ms | 164 ms | 800×1100 PNG |
| bounce (36 frames) | 3 | 2 ms | 340 ms | 480×360 GIF |

Run `pwsh bench/bench.ps1` or `sh bench/bench.sh` to measure your machine.

## Tests

```sh
cargo test --release
```

- **Unit tests** cover the overlay, curves, strokes, shapes, the rasterizer, effects and JSON.
- **[`tests/cases/`](tests/cases):** 57 regression scripts. Each states what it must produce in
  `# check:` lines: exact areas and boxes, pieces and holes, the warnings expected, error
  messages with line and column, and `--set`.
- **[`tests/fuzz.rs`](tests/fuzz.rs):**
  - 400 random boolean cases checked by inclusion–exclusion;
  - 1,500 mutated scripts that must run or fail cleanly, never crash.
- **`devtests/codec` and `devtests/font`** test the codecs and fonts in depth: round trips
  checked by Python's zlib and an independent PNG checker, 18,000 fuzzed images, and real
  system fonts.

## More

- [FAQ](docs/FAQ.md)
- [Agent skill](skills/plume/SKILL.md)
- `plume spec all`, the complete reference
