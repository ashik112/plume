# Plume

**A 2D illustration engine built for AI agents, in pure Rust.** One 1.7 MB program with no
dependencies that turns a short script into checked shapes and finished pictures: PNG, SVG, GIF,
APNG and game sprite sheets.

[![Plume MCP server – quality and maintenance score on Glama](https://glama.ai/mcp/servers/ashik112/plume/badges/score.svg)](https://glama.ai/mcp/servers/ashik112/plume)

![Plume: a short app icon script, drawn in 65 ms and checked, next to pictures made with Plume (pizza, landscape, pencil portrait, pixel art, flower, sunset), and its numbers: 19 ms from start to PNG, 1.7 MB, 8 of 8 planted mistakes caught, scripts up to 2.5 times shorter](docs/plume-banner.png)

You ask your agent (Claude Code, Codex, Cursor) for a picture in plain words. It writes a Plume
script, reads Plume's report on every part, fixes what is wrong and hands you the files.

- **Small:** one file, no dependencies: no GPU, browser, Python, fonts or libraries.
- **Fast:** 19 ms from start to saved PNG, 54 to 73 times faster than the other tools tested.
- **Checked:** reports where every part is, how much of it shows and how readable its text is;
  it caught 8 of 8 planted mistakes, the other tools 1 each.
- **Short scripts:** 1.4 to 2.5 times shorter than the same picture in the other tools.

## Drawn by Claude Opus

Each asked for in a sentence or two, drawn, checked and fixed by the agent, with no touch-ups.

<table>
<tr>
<td><img src="docs/gallery/ramen_alley_lively.gif" width="400" alt="A ramen stall in a rainy alley at night, animated: rain falls, the neon RAMEN sign flickers, the cook stirs a pot, a passer-by walks past with an umbrella, the lantern sways, and a cat looks up at the sign and washes its face, all reflected in the wet ground"></td>
<td><img src="docs/gallery/plume07_escape.gif" width="400" alt="A detailed starship with four blue engines pulls away from a black hole, whose glowing disc is bent over and under its shadow; sparks and scraps tear off the hull"></td>
</tr>
<tr>
<td><b>Ramen alley</b> · 3 min 10 s · <a href="examples/ramen_alley_lively.plume">script</a></td>
<td><b>Black hole escape</b> · 3 min 54 s · <a href="examples/plume07_escape.plume">script</a></td>
</tr>
<tr>
<td><img src="docs/gallery/cozy_room.gif" width="400" alt="An isometric pixel-art developer's room at night: snow falls outside the window, code scrolls on the monitors, coffee steams and a cat sleeps on the bed"></td>
<td><img src="docs/gallery/plume07_doodle.gif" width="400" alt="The spaceship scene as a wobbly pen-and-crayon doodle on lined paper: the black hole has a face and bites its own disc, and a panicking pilot sits in the ship's glass dome"></td>
</tr>
<tr>
<td><b>Developer's room</b> · 3 min 2 s · <a href="examples/cozy_room.plume">script</a></td>
<td><b>The same ship as a doodle</b> · 2 min 39 s · <a href="examples/plume07_doodle.plume">script</a></td>
</tr>
</table>

<details>
<summary><b>The prompts and the times</b></summary>

Times run from the prompt to the finished files.

- **Ramen alley:** a fresh agent drew [the first version](examples/ramen_alley.plume)
  ([full-size still](docs/gallery/ramen_alley.png)) from one prompt in 3 minutes 10 seconds:
  planning 58 s, writing the script 63 s, first draft 23 s, review and fixes 24 s, rendering 12 s,
  final check 10 s. Then it gave the scene more life: the cook, a passer-by, a swaying lantern and
  a cat that washes its face.
- **Black hole escape:** "create a impressively detailed spaceship escaping blackhole". About
  1,000 parts.
- **Developer's room:** "an isometric pixel art of a cozy software developers room. coffee
  computers, plants. bed. cozy lighting. and chill animation". The canvas was widened afterwards
  to fit this page.
- **Doodle:** "can you convert that spaceship one to a doodle art style?" The lines are redrawn
  every frame, so they wobble like an old cartoon.

</details>

## Install

You don't need to learn Plume. Your agent does.

**1. Paste this to your coding agent** (Claude Code, Codex, Cursor, or any agent with a shell):

```text
Install Plume (github.com/ashik112/plume). On Linux or macOS run:
curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | sh
On Windows, in PowerShell:
irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex
Then connect its MCP server and run `plume spec` to learn the language.
```

**2. Ask for a picture.**

```text
Draw a night train crossing a stone bridge in the snow, warm light in every window. Looping GIF.
Make a 64 px pixel-art frog knight: idle, walk, jump, sword swing. One sprite sheet for Phaser.
```

**Or as a Claude Code plugin:** the agent skill and the MCP server in one go. It runs `plume mcp`,
so Plume itself must be installed too; if it is missing, the skill tells Claude how.

```text
/plugin marketplace add ashik112/plume
/plugin install plume@plume
```

**Claude Desktop** (macOS, Windows): download `plume.mcpb` from
[Releases](https://github.com/ashik112/plume/releases/latest) and double-click it. It carries its
own copy of Plume, so there is nothing else to install.

<details>
<summary><b>Install it yourself</b></summary>

The installer downloads Plume for your machine from the latest release, checks it against the
release's checksums, puts it on your PATH and saves the agent skill for Claude Code. No Rust needed.

```sh
curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | sh       # Linux, macOS
irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex           # Windows (PowerShell)
```

Or download the binary yourself from [Releases](https://github.com/ashik112/plume/releases/latest):
Linux (x86_64, ARM64), macOS (Apple Silicon, Intel) and Windows (x86_64). To build from source
instead, with [Rust](https://rustup.rs): clone the repo and run
`PLUME_FROM_SOURCE=1 sh tools/install.sh` (Windows: `$env:PLUME_FROM_SOURCE=1; .\tools\install.ps1`).
Then connect it to your agent, in a new terminal:

```sh
claude mcp add --scope user plume -- plume mcp   # Claude Code
codex mcp add plume -- plume mcp                 # Codex
```

Claude Desktop, Cursor, VS Code, Windsurf: add
`{ "mcpServers": { "plume": { "command": "plume", "args": ["mcp"] } } }` to the client's config.
More in [docs/MCP.md](docs/MCP.md).

</details>

**Updates:** once a day Plume asks GitHub whether a newer release is out (that one request is all
it sends). If one is, it adds a short note with the line that updates it, so your agent can tell
you. `PLUME_NO_UPDATE_CHECK=1` turns this off.

## How an agent uses it

Every `eval` reports each part and warns about likely mistakes, before anyone looks at the
picture:

```text
$ plume eval badge.plume
canvas 400 x 400, 3 parts
- badge: area=70656 bbox=(50, 50)..(350, 350) vis=91%
- label: text="FRESH" area=3868 bbox=(97.6, 172.17)..(302.4, 224.64) pieces=5 holes=1 contrast=2.2
- rim: area=45215 bbox=(80, 85)..(320, 325)
warning: text 'label' is hard to read: contrast 2.2:1 against what is behind it (#ff9142), under the 3.0:1 it needs; darken or lighten one
```

The agent darkens the badge, sees the rim is 5 px low, centres it and checks again (contrast 5.4,
rim at 80..320), then renders. To change the picture later, ask ("make it green"): the agent edits
the script, which is the picture's source, so every change is small and exact.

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

- `name = shape(...) | op(...) | ...` makes a part; parts draw in order, later ones on top. A
  name starting with `_` is a helper and is not drawn.
- Canvas units, x right, **y down**, origin top-left (as in SVG and CSS). Angles in degrees,
  clockwise from 3 o'clock.
- Shapes are centred on `at=`; `anchor="top_left"` and the like pick another point of the box.

</details>

## What it does

- **Shapes:** rect, circle, ellipse, polygon, star, ring, pie, arc, blob, heart, drop; free
  polygons and SVG path data; lines and smooth curves; text in a built-in font, system fonts or
  any `.ttf`; PNG images.
- **Exact geometry:** add, cut, intersect and xor; strokes, offsets, round corners; copies in
  rows, grids and round a point; warps (wobble, wave, bend, taper, twist).
- **Look:** gradients, 14 patterns, dashes, shadows, glows, bevels, blur, grain, blend modes;
  point, spot and sun lights with soft shadows.
- **Pencil:** `| pencil()` redraws lines, curves and text as graphite strokes that taper, wobble
  and catch the paper's grain; `| hatch(tone=(0.1, 0.9))` shades a part with strokes that fade
  across it; a point `(x, y, "corner")` keeps a smooth curve sharp there.
- **Pixel art:** `render(pixel=true, palette="pico8")` draws on a grid of art pixels with hard
  edges, snaps colours to a palette and scales up in whole blocks, for PNG, GIF, SVG and sprite
  sheets.
- **Programming:** functions, loops, conditions, palettes, seeded random and noise.
- **Checks:** each part's area, box, pieces, holes, visible share and text contrast; warnings that
  name the mistake and the fix; errors with line, column and a did-you-mean. `--ascii` draws the
  layout as text for agents that cannot see images.

## Animation and sprites

`render(frames=48, fps=24)` runs the script once per frame with `t` (seconds) set, so
`| rot(360 * t)` spins a part. `--out f.gif` writes a GIF, `f.apng` an animated PNG, `f.png`
numbered frames for video (`ffmpeg -i f_%04d.png f.mp4`).

`render(sheet=true, anims=[("idle", 4, 6), ("walk", 8, 12)])` writes one transparent sprite sheet,
a row per animation, plus the JSON game engines read:

| Engine | How to load it |
|---|---|
| Phaser | `this.load.atlas("hero", "hero.png", "hero.json")` |
| PixiJS | `Assets.load("hero.json")` gives the sheet and its `animations` |
| Godot, Unity, GameMaker | slice by the grid in `meta.grid` |
| Aseprite tools | frame tags in `meta.frameTags` |

Add `pixel=true` to the same `render()` for pixel art: one art pixel per canvas unit, hard edges,
scaled up by `scale=` in whole blocks, and `palette="pico8"` (or `"gameboy"`, `"db16"`, your own
colours, or a number of colours) to snap every frame to a palette. The sheet, GIF and JSON work the
same: [pixel_hero](examples/pixel_hero.plume) is the hero with that one setting.

SVG output opens in browsers, Inkscape, Illustrator, Figma and Affinity.

## Benchmarks

The same 20 pictures, from a badge and a pie chart to a gear and a poster, drawn with Plume and with
what an agent would otherwise use: hand-written SVG in headless Chrome and in Inkscape, a p5.js
sketch in headless Chrome, and a Manim scene. Each was checked against Plume's picture pixel by
pixel.

![Benchmark: time to draw a picture, memory used, size on disk, script length, planted mistakes reported and pictures matching Plume's, for Plume, Chrome + SVG, Inkscape, p5.js and Manim](bench/results/summary.png)

| | Plume | Chrome + SVG | Inkscape | p5.js | Manim |
|---|---|---|---|---|---|
| Whole run (start, draw, save PNG) | **19.2 ms** | 1048 ms | 1356 ms | 1158 ms | 1400 ms |
| Start-up (empty picture) | **12.4 ms** | 1001 ms | 1396 ms | 1188 ms | 1350 ms |
| Peak memory | **6.8 MB** | 152 MB | 106 MB | 180 MB | 812 MB |
| Program size | **1.71 MB** | 531 MB | 636 MB | 532 MB | 510 MB |
| Script size (words and symbols) | **97** | 243 | 243 | 133 | 187 |
| Same picture as Plume (95%+ of pixels) | 20 of 20 | 19 of 20 | 19 of 20 | 20 of 20 | 20 of 20 |
| Planted mistakes reported | **8 of 8** | 1 of 8 | 1 of 8 | 1 of 8 | 1 of 8 |

Geometric means over the 20 pictures, median of 5 runs each. The one picture Chrome and Inkscape
miss by a little is the poster, whose text each tool sets in its own font.

### Agent test: copy a pencil drawing

One fresh **Claude Opus 5.5** agent per tool was given a photo of a pencil drawing and asked to
draw it as a 640 x 720 pencil picture, looking at its work as often as it liked (up to about 40
tool calls).

![The reference pencil drawing and the copies made with Plume, Inkscape, p5.js, Chrome + SVG and Manim](bench/agents/portrait/comparison.png)

| | Plume | Inkscape | p5.js | Chrome + SVG | Manim |
|---|---|---|---|---|---|
| Line match (higher is better) | **0.93** | **0.93** | 0.77 | 0.74 | 0.84 |
| Tone error (lower is better) | 0.029 | **0.023** | 0.040 | 0.043 | 0.035 |
| Agent tokens | 170k | 241k | **126k** | 150k | 185k |
| Agent time | 13.0 min | 26.1 min | **11.9 min** | 14.9 min | 19.0 min |
| Render time | **0.4 s** | 1.9 s | 2.4 s | 1.4 s | 2.7 s |

Line match is how much of the reference's lines the copy's lines lie on; tone error is how far its
shading is from the reference's, on average. Plume's picture is from the latest build; the other
tools' are from the first round, one run each. Details:
[bench/agents/portrait/RESULTS.md](bench/agents/portrait/RESULTS.md).

<details>
<summary><b>Every picture as each tool drew it</b></summary>

![Pictures 1 to 10 as each tool drew them](bench/results/side_by_side_1.png)
![Pictures 11 to 20 as each tool drew them](bench/results/side_by_side_2.png)

</details>

<details>
<summary><b>The planted mistakes</b></summary>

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

</details>

<details>
<summary><b>Agent test: ten everyday pictures</b></summary>

**Ten pictures.** Claude (Opus 5.5) drew ten everyday pictures (an app icon, a sale sticker, a bar
chart, weather icons, a pizza and so on) twice: once with Plume, once with hand-written SVG. A
judge agent, shown each pair in shuffled order, checked every item on the pixels.

| | With Plume | With hand-written SVG |
|---|---|---|
| Checklist items met | 52 of 52 | 52 of 52 |
| Judge's score (10 pictures, 1 to 10 each) | 86 | 86 |
| Tokens per picture | 53k | 42k |

A tie on quality; SVG cost fewer tokens, since the agent already knows SVG and has to learn Plume.
Details: [bench/agents/RESULTS.md](bench/agents/RESULTS.md).

</details>

**Method.** AMD Ryzen 5 3600 (6 cores), Windows 11; Plume 0.1, Chrome 159, Inkscape 1.4.4,
p5.js 2.4.0, Manim 0.22.1. Whole run: start the tool, draw, save the PNG, exit. Peak memory counts
the tool and every process it starts. Program size is what must be on disk to run it. The runner,
every script and full results are in [bench/](bench); run it yourself with
`bench/runner/target/release/bench-runner run` after building both projects.

## Examples

![Examples: two app icons, a sale sticker, a pizza, a poster, a lit room, a landscape, a donut chart, pencil studies, a pixel-art potion and a sunset](docs/gallery/overview.png)

<p align="center"><img src="docs/gallery/weather.gif" width="576" alt="Animated weather icons: turning sun, drifting cloud, falling rain"> <img src="docs/gallery/frog_knight.gif" width="192" alt="A pixel-art frog knight sprite: idle, walk, jump and sword swing"></p>

Every picture is a script in [`examples/`](examples), rendered with no touch-ups:

| Kind | Scripts |
|---|---|
| **Icons, stickers, charts** | [App icon](examples/app_icon.plume) · [paper plane](examples/plane_icon.plume) · [sale sticker](examples/sale.plume) · [pizza](examples/pizza.plume) · [donut chart](examples/donut.plume) |
| **Scenes and posters** | [Poster](examples/poster.plume) · [lit room](examples/night_lamp.plume) · [landscape](examples/landscape.plume) · [sunset](examples/sunset.plume) · [flower](examples/flower.plume) · [ramen alley](examples/ramen_alley.plume) and its [livelier version](examples/ramen_alley_lively.plume) · [black hole escape](examples/plume07_escape.plume) |
| **Pencil and doodle** | [Pencil studies](examples/pencil.plume) · [doodle spaceship](examples/plume07_doodle.plume) |
| **Pixel art** | [Potion](examples/pixel_potion.plume) · [developer's room](examples/cozy_room.plume) |
| **Animation** | [Weather icons](examples/weather.plume) · [bouncing ball](examples/bounce.plume) ([GIF](docs/gallery/bounce.gif)) |
| **Game sprites** | [Frog knight](examples/frog_knight.plume) ([sheet](docs/gallery/frog_knight.png), [JSON](docs/gallery/frog_knight.json)) · [hero](examples/hero.plume) ([JSON](docs/gallery/hero.json)) · [pixel hero](examples/pixel_hero.plume) |
| **Patterns** | [All 14 patterns](examples/patterns.plume) |

The paper plane, sale sticker, pizza, landscape and donut chart were drawn by Claude with Plume from
a one-line request, in the [agent test](bench/agents).

## Limits

- **Not a painting tool:** pictures are built from shapes, with pencil strokes and hatching for
  sketches; no brushes or photos.
- **No editing window:** made for agents; open the SVG in an editor to work by hand.
- **SVG output is flattened:** curves become fine straight segments, exact but larger than
  hand-written SVG.
- **Formats:** writes PNG, SVG, GIF and APNG; reads PNG and TrueType fonts. No PDF, MP4, WebP,
  JPEG or SVG import yet.
- **Size:** up to 16384 px a side and 100 million pixels.
- **Platforms:** developed, tested and benchmarked on Windows; written for Linux and macOS too
  (standard library only), but not yet tested there.

## Building and tests

```sh
cargo build --release      # target/release/plume
cargo test --release
```

Unit tests, 72 regression scripts in [`tests/cases/`](tests/cases) that state exactly what they
must produce, sprite sheet, pencil and pixel-art tests, and a fuzz test of 400 random boolean cases and 1,500 mutated
scripts that must never crash. How it works inside: [docs/FAQ.md](docs/FAQ.md#how-it-works).

## More

[FAQ](docs/FAQ.md) · [MCP setup](docs/MCP.md) · [Agent skill](skills/plume/SKILL.md) ·
[Changelog](CHANGELOG.md) · License: AGPL-3.0-or-later ([LICENSE](LICENSE))
