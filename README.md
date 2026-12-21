# Plume

**A 2D illustration engine built for AI agents.** One 1.34 MB program that turns a short script
into checked shapes and finished pictures: PNG, SVG, GIF, APNG and game sprite sheets.

> Plume is made for agents like Claude, Codex and Cursor. You ask for a picture in plain words;
> the agent writes the script, reads Plume's report on every part, fixes what is wrong and hands
> you the files.

- **Small:** one 1.34 MB file with no dependencies: no GPU, browser, Python, fonts or libraries.
- **Fast:** a picture in 21 ms from start to saved PNG: 50x faster than the fastest other tool
  tested (SVG in headless Chrome) and 67x faster than Manim, in 7 MB of memory.
- **Checked:** every part comes back with exact numbers: where it is, how much of it shows, how
  much is off the canvas, how readable its text is. Of 8 planted mistakes Plume reported all 8,
  each with the cause; SVG in Chrome, SVG in Inkscape, p5.js and Manim reported 1 each.
- **Made for agents:** scripts 1.4 to 2.5x shorter than the same picture in the other tools, an
  MCP server built in, and a skill that teaches the loop: write, check, fix, render.

![Benchmark summary: whole run, start-up, peak memory, program size, script size and mistakes reported, for Plume, Chrome + SVG, Inkscape, p5.js and Manim](bench/results/summary.png)

<sub>20 pictures, each drawn by every tool, median of 5 runs; details in
[Benchmarks](#benchmarks).</sub>

## How to use it

**1. Install it.** Clone this repository and ask your agent:

```text
Install Plume from this folder: run tools/install.sh (tools\install.ps1 on Windows), then add
its MCP server and check that it answers.
```

The installer builds Plume, puts it on your PATH, saves the skill where Claude Code finds it and
prints the MCP line for your client. Other clients: [docs/MCP.md](docs/MCP.md).

**2. Ask in plain words.**

```text
Draw a round orange sticker that says FRESH, with a dashed white rim. 400 px, PNG and SVG.
```

```text
Make a 64 px adventurer sprite: idle 4 frames, walk 8, jump 6. One sprite sheet for Phaser.
```

```text
A night scene: a desk lamp lighting a small room, soft shadows, 1000 x 640.
```

| | | |
|---|---|---|
| ![sticker](docs/gallery/sticker.png) | ![sprite sheet](docs/gallery/hero.png) | ![lit room](docs/gallery/night_lamp.png) |

**3. The agent checks its work.** Every `eval` reports each part and warns about likely
mistakes, before anyone looks at the picture:

```text
$ plume eval badge.plume
canvas 400 x 400, 3 parts
- badge: area=70656 bbox=(50, 50)..(350, 350) vis=91%
- label: text="FRESH" area=3868 bbox=(97.6, 172.17)..(302.4, 224.64) pieces=5 holes=1 contrast=2.2
- rim: area=45215 bbox=(80, 85)..(320, 325)
warning: text 'label' is hard to read: contrast 2.2:1 against what is behind it (#ff9142), under the 3.0:1 it needs; darken or lighten one
```

The agent darkens the badge, sees the rim's box is 5 px low and centres it, and checks again:

```text
- label: text="FRESH" area=3868 bbox=(97.6, 172.17)..(302.4, 224.64) pieces=5 holes=1 contrast=5.4
- rim: area=45215 bbox=(80, 80)..(320, 320)
```

**4. Get the files.** PNG (transparent if you like), SVG for Inkscape, Illustrator, Figma and
browsers, GIF or APNG for animation, numbered frames for video, and sprite sheets with the JSON
game engines read.

**5. Change it by asking.** "Make it green and the text bigger" or "add a second walk cycle":
the agent edits the script, checks it and renders again. The script is the picture's source, so
every change is small and exact.

<details>
<summary><b>Install it yourself</b></summary>

You need a Rust toolchain ([rustup](https://rustup.rs)); Plume uses the standard library only.

```sh
# Linux and macOS: builds, installs to ~/.local/bin, saves the skill, prints the MCP line
sh tools/install.sh
# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -File tools\install.ps1
```

Or build it by hand: `cargo build --release` gives `target/release/plume`. Then connect it:

```sh
claude mcp add --scope user plume -- plume mcp
```

or in a client's JSON config: `{ "mcpServers": { "plume": { "command": "plume", "args": ["mcp"] } } }`.

</details>

<details>
<summary><b>Write a script yourself</b></summary>

```text
canvas(400, 400, bg="#f4efe6")
_c = (200, 200)
badge = star(12, 150, 128, at=_c) | round(6) | fill(linear("#f5821f", "#c4380a")) | shadow(dy=8, blur=18)
rim = circle(108, at=_c) | fill("none") | stroke("white", w=6, dash=[2, 10])
label = text("FRESH", size=64, weight=0.14, at=_c) | fill("white")
```

```sh
plume spec                     # the whole language on one screen
plume eval sticker.plume       # check: one line per part, then warnings
plume eval --out sticker.png --out sticker.svg sticker.plume
```

</details>

## Examples

Every picture here is a script in [`examples/`](examples), rendered by Plume with no touch-ups.

| | | |
|---|---|---|
| ![sticker](docs/gallery/sticker.png)<br>[sticker.plume](examples/sticker.plume) | ![app icon](docs/gallery/app_icon.png)<br>[app_icon.plume](examples/app_icon.plume) | ![flower](docs/gallery/flower.png)<br>[flower.plume](examples/flower.plume) |
| ![poster](docs/gallery/poster.png)<br>[poster.plume](examples/poster.plume) | ![night lamp](docs/gallery/night_lamp.png)<br>[night_lamp.plume](examples/night_lamp.plume) | ![bounce](docs/gallery/bounce.gif)<br>[bounce.plume](examples/bounce.plume) |

![sunset](docs/gallery/sunset.png)
[sunset.plume](examples/sunset.plume)

![patterns](docs/gallery/patterns.png)
[patterns.plume](examples/patterns.plume)

![dragon](docs/gallery/dragon.png)
[dragon.plume](examples/dragon.plume)

![hero sprite sheet: idle, walk and jump](docs/gallery/hero.png)
[hero.plume](examples/hero.plume): one sheet with idle, walk and jump, plus
[hero.json](docs/gallery/hero.json).

## What it does

- **Shapes:** rect, circle, ellipse, polygon, star, ring, pie, arc, blob, heart, drop; free
  polygons and SVG path data; lines and smooth curves; text with a built-in font that looks the
  same everywhere, system fonts or any `.ttf`; PNG images.
- **Exact geometry:** add, cut, intersect and xor shapes; strokes, offsets and round corners;
  copies round a point, in rows and in grids; warps (wobble, wave, bend, taper, twist).
- **Look:** colours, linear, radial and conic gradients, 14 patterns, dashed strokes, shadows,
  glows, inner shadows, bevels, blur, grain, opacity and blend modes.
- **Light:** point, spot and sun lights with soft shadows; parts that glow on their own.
- **Programming:** functions, loops, conditions, palettes, seeded random and noise.
- **Checks:** every named part's area, box, pieces, holes, visible share, off-canvas share and text
  contrast; warnings that name the likely mistake and the fix; errors with line, column and a
  did-you-mean. `--ascii` draws a text picture of the layout for agents that cannot see images.

The language in brief:

- `name = shape(...) | op(...) | ...` makes a part. Parts draw in script order, later ones on top.
  A name starting with `_` is a helper and is not drawn.
- Canvas units, x right, **y down**, origin top-left (as in SVG and CSS). Angles in degrees,
  clockwise from 3 o'clock.
- Shapes are centred on `at=`; `anchor="top_left"` and the like pick another point of the box.
  `at=[...]` makes a copy at each point.

`plume spec all` is the complete reference.

## Animation and sprites

`render(frames=48, fps=24)` runs the script once per frame with `t` (seconds) and `frame` set,
so `| rot(360 * t)` spins a part. `--out f.gif` writes a looping GIF, `f.apng` a full-colour
animated PNG, and `f.png` numbered frames for video (`ffmpeg -i f_%04d.png f.mp4`).

`render(sheet=true, anims=[("idle", 4, 6), ("walk", 8, 12)])` writes every frame into one
transparent sprite sheet, one row per animation, plus a JSON file. In each frame, `anim` names the
animation and `frame` counts within it, so one script draws every pose.

## Using files in other tools

| File | Use it in |
|---|---|
| PNG | anywhere; transparent with `render(transparent=true)` |
| SVG | browsers, Inkscape, Illustrator, Figma, Affinity; real shapes, gradients and filters |
| GIF, APNG | chat, docs and web pages |
| Numbered PNG frames | ffmpeg, video editors, compositors |
| Sprite sheet PNG + JSON | **Phaser:** `this.load.atlas("hero", "hero.png", "hero.json")`. **PixiJS:** `Assets.load("hero.json")` gives the sheet and its `animations`. **Godot, Unity, GameMaker:** slice by the grid in `meta.grid` (cell size, columns, rows). **Aseprite tools:** frame tags in `meta.frameTags`. |

## Benchmarks

The same 20 pictures, from a badge and a pie chart to a gear, a spiral of stars and a poster,
drawn with Plume and with what an agent would otherwise use: hand-written SVG rendered by headless
Chrome and by Inkscape, a p5.js sketch in headless Chrome, and a Manim scene. Each picture was
written once per tool and checked against Plume's picture pixel by pixel.

| | Plume | Chrome + SVG | Inkscape | p5.js | Manim |
|---|---|---|---|---|---|
| Whole run (start, draw, save PNG) | **20.9 ms** | 1048 ms (50x) | 1356 ms (65x) | 1158 ms (56x) | 1400 ms (67x) |
| Start-up (empty picture) | **13.7 ms** | 1001 ms (73x) | 1396 ms (102x) | 1188 ms (87x) | 1350 ms (99x) |
| Peak memory | **7.0 MB** | 152 MB (22x) | 106 MB (15x) | 180 MB (26x) | 812 MB (116x) |
| Program size | **1.34 MB** | 531 MB (396x) | 636 MB (475x) | 532 MB (397x) | 510 MB (380x) |
| Script size (words and symbols) | **97** | 243 (2.5x) | 243 (2.5x) | 133 (1.4x) | 187 (1.9x) |
| Same picture as Plume (95%+ of pixels) | 20 of 20 | 19 of 20 | 19 of 20 | 20 of 20 | 20 of 20 |
| Planted mistakes reported | **8 of 8** | 1 of 8 | 1 of 8 | 1 of 8 | 1 of 8 |

Times, memory and script size are geometric means over the 20 pictures; the ratio is to Plume.
The one picture Chrome and Inkscape miss by a little is the poster, whose text each tool sets in
its own font.

![Every picture as each tool drew it, part 1](bench/results/side_by_side_1.png)

<details>
<summary>Pictures 11 to 20</summary>

![Every picture as each tool drew it, part 2](bench/results/side_by_side_2.png)

</details>

**The planted mistakes:** a part off the canvas, a part hidden under another, a 0.4 px gap, pale
text on white, a misspelled shape, a negative radius, a cut that misses, and a headline too long
for the canvas.

| Mistake | Plume | Chrome + SVG | Inkscape | p5.js | Manim |
|---|---|---|---|---|---|
| Part mostly off the canvas | warns, with the box | nothing | nothing | nothing | nothing |
| Part hidden under another | warns, names the part on top | nothing | nothing | nothing | nothing |
| 0.4 px gap between parts | warns, gives the gap | nothing | nothing | nothing | nothing |
| Pale text on white | warns, gives the contrast | nothing | nothing | nothing | nothing |
| Misspelled shape | error, did you mean 'circle' | nothing | warning | error | error |
| Negative radius | error, with line and column | console error | nothing | nothing | nothing |
| Cut that misses | warns, gives both boxes | nothing | nothing | nothing | nothing |
| Headline too long | warns, 41% outside | nothing | nothing | nothing | nothing |

Every message, word for word: [bench/results/BENCH.md](bench/results/BENCH.md#planted-mistakes).

### Agent test

Speed is not the whole story for an agent, so we also asked Claude (Opus 5.5) for ten everyday
pictures (an app icon, a sale sticker, a bar chart, a business card, weather icons, a pizza, a STOP
sign, a landscape, a donut chart, a lock and key), each twice: once with Plume and once with
hand-written SVG in headless Chrome. Both agents could render and look at their picture as often as
they liked. A judge agent, shown each pair in shuffled order, measured every checklist item on the
pixels.

| | With Plume | With hand-written SVG |
|---|---|---|
| Checklist items met | 52 of 52 | 52 of 52 |
| Judge's score (10 pictures, 1 to 10 each) | 86 | 86 |
| Judge preferred | 1 | 1 (8 ties) |
| Tokens per picture | 53k | 42k |
| Tool calls per picture | 13 | 5 |

A capable agent that can see its picture draws simple pictures as well in SVG, and spends less
doing it, since it already knows SVG and has to learn Plume. Plume's advantage shows where the
agent cannot look, where a picture has many parts, and in the mistakes above. Details, every
picture and the judge's notes: [bench/agents/RESULTS.md](bench/agents/RESULTS.md).

**Method.** AMD Ryzen 5 3600 (6 cores), Windows 11; Plume 0.1, Chrome 159, Inkscape 1.4.4,
p5.js 2.4.0 (in Chrome), Manim 0.22.1 (Cairo). Whole run: start the tool, draw, save the PNG, exit; the median of 5 runs
after a warm-up, then the geometric mean over the 20 pictures. Peak memory is the most committed at
once by the tool and every process it starts. Program size is what must be on disk to run it.
Script size counts words, numbers and symbols the same way for every tool. Full results, every
script and the runner: [bench/](bench), [bench/results/BENCH.md](bench/results/BENCH.md).

```sh
cargo build --release
cargo build --release --manifest-path bench/runner/Cargo.toml
bench/runner/target/release/bench-runner run
```

## Limits

- **Not a painting tool.** No brushes, photos or photoreal textures; pictures are built from
  shapes.
- **No editing window.** Plume is driven by scripts, made for agents; open the SVG in an editor to
  work by hand.
- **SVG output is flattened.** Curves become fine straight segments (within 0.05 units), so the
  SVG is exact but larger than hand-written SVG and less pleasant to edit by hand.
- **Formats.** It writes PNG, SVG, GIF and APNG and reads PNG and TrueType fonts; no PDF, MP4,
  WebP or JPEG, no SVG import, and no CFF-flavoured `.otf` fonts yet.
- **Size.** Up to 16384 px on a side and 100 million pixels; GIF and APNG animations up to about
  600 MB of frames (write numbered PNGs for longer ones).
- **Platforms.** Developed, tested and benchmarked on Windows; CI builds and tests it on Linux and
  macOS. The benchmark measures memory on Windows only.

## Building and tests

```sh
cargo build --release      # target/release/plume, about 1.3 MB
cargo test --release
```

- **Unit tests** cover the overlay, curves, strokes, shapes, the rasterizer, effects and JSON.
- **[`tests/cases/`](tests/cases):** 61 regression scripts. Each states what it must produce in
  `# check:` lines: exact areas and boxes, pieces and holes, the warnings expected, error
  messages with line and column.
- **[`tests/sheet.rs`](tests/sheet.rs):** sprite sheets: layout, the JSON, transparency, errors.
- **[`tests/fuzz.rs`](tests/fuzz.rs):** 400 random boolean cases checked by inclusion–exclusion,
  and 1,500 mutated scripts that must run or fail cleanly, never crash.
- **`devtests/codec` and `devtests/font`** test the codecs and fonts in depth.

How it works inside (the snap-rounded boolean overlay, the exact-area rasterizer, the checks):
[docs/FAQ.md](docs/FAQ.md#how-it-works).

## More

- [FAQ](docs/FAQ.md): install, video, sprites, platforms, formats, how it works
- [MCP setup for every client](docs/MCP.md)
- [Agent skill](skills/plume/SKILL.md)
- [Changelog](CHANGELOG.md)

## License

AGPL-3.0-or-later. See [LICENSE](LICENSE).
