<p align="center"><img src="docs/plume-icon.png" width="96" alt="Plume's feather"></p>
<h1 align="center">Plume</h1>
<h3 align="center">A drawing and animation engine for AI agents</h3>

<table>
<tr>
<td width="50%"><img src="docs/gallery/ramen_hero.gif" width="400" alt="A ramen stall in a rainy alley at night, animated: rain falls, the neon RAMEN sign flickers, the cook stirs a pot, a passer-by walks past with an umbrella, the lantern sways, and a cat looks up at the sign and washes its face, all reflected in the wet ground"></td>
<td width="50%"><a href="https://cdn.jsdelivr.net/gh/ashik112/plume@main/docs/gallery/whale.mp4"><img src="docs/gallery/whale.webp" width="400" alt="A whale leaps out of the sea in front of a full moon beside a child in a small wooden boat, then floats overhead through the northern lights, filled with stars. Click to watch the whole film"></a></td>
</tr>
<tr>
<td align="center">Looping GIF · <a href="examples/ramen_alley_lively.plume">script</a></td>
<td align="center"><a href="https://cdn.jsdelivr.net/gh/ashik112/plume@main/docs/gallery/whale.mp4"><b>Watch the whole film</b></a> (32 s, with sound) · <a href="docs/gallery/whale.plume">script</a></td>
</tr>
</table>

<p align="center">Drawn by Claude Opus with Plume.</p>

<p align="center"><a href="#why-plume">Why Plume</a> · <a href="#install">Install</a> · <a href="#gallery">Gallery</a> · <a href="#checks">Checks</a> · <a href="#benchmarks">Benchmarks</a> · <a href="docs/FAQ.md">FAQ</a></p>

You ask **Claude Code, Codex or Cursor** for a picture. The agent writes a short script, Plume draws it
and lists what looks wrong, and the agent fixes that before you see it.

## Why Plume

- **It finds the agent's mistakes.** Agents writing SVG get almost no feedback. Plume reports hidden
  parts, unreadable text and shapes off the canvas. It caught **all 8 mistakes** planted in the
  benchmark; Chrome, Inkscape, p5.js and Manim caught 1 each.
- **It is fast.** A picture takes about **20 ms**, **54 to 73 times faster** than those tools, so the
  agent can redraw after every fix. A 48-frame animation takes about **0.3 s**.
- **You can edit the result.** An image model gives you pixels. Plume keeps the script, so "make the
  sign green" changes the sign and leaves the rest as it was.
- **It handles detailed scenes.** The [spaceship](#gallery) below has about **1,000 parts** and took
  under 4 minutes from one sentence.
- **It animates.** The same kind of script makes a **GIF, APNG or sprite sheet**, with the JSON that
  Phaser and PixiJS load, or an **MP4** if ffmpeg is installed.
- **It is small.** One **2 MB** program in **Rust** with **no dependencies**. The other tools need
  over 500 MB each.

## Install

**Paste this to your agent** (Claude Code, Codex, Cursor, or any agent with a shell):

```text
Install Plume (github.com/ashik112/plume). On Linux or macOS run:
curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | sh
On Windows, in PowerShell:
irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex
Then connect its MCP server and run `plume spec` to learn the language.
```

The agent learns the language from `plume spec`, about one screen of text.

## Gallery

All drawn by Claude Opus, with no edits by hand. Times are from prompt to finished files.

<p align="center"><img src="docs/gallery/night_train.gif" width="720" alt="A steam train with four lit red coaches crosses a snowy stone viaduct at night, under a full moon and mountains, smoke trailing and snow falling"></p>

*"Draw a night train crossing a stone bridge in the snow, warm light in every window. Looping GIF."*
([script](examples/night_train.plume), 150 lines)

<table>
<tr>
<td width="50%"><img src="docs/gallery/plume07_escape.gif" width="380" alt="A detailed starship with four blue engines pulls away from a black hole, whose glowing disc is bent over and under its shadow; sparks and scraps tear off the hull"></td>
<td width="50%"><img src="docs/gallery/cozy_room.gif" width="380" alt="An isometric pixel-art developer's room at night: snow falls outside the window, code scrolls on the monitors, coffee steams and a cat sleeps on the bed"></td>
</tr>
<tr>
<td><i>"create a impressively detailed spaceship escaping blackhole"</i><br><b>3 min 54 s</b>, about 1,000 parts · <a href="examples/plume07_escape.plume">script</a></td>
<td><i>"an isometric pixel art of a cozy software developers room. coffee computers, plants. bed. cozy lighting. and chill animation"</i><br><b>3 min 2 s</b> · <a href="examples/cozy_room.plume">script</a></td>
</tr>
<tr>
<td width="50%"><img src="docs/gallery/plume07_doodle.gif" width="380" alt="The spaceship scene as a wobbly pen-and-crayon doodle on lined paper: the black hole has a face and bites its own disc, and a panicking pilot sits in the ship's glass dome"></td>
<td width="50%" align="center"><img src="docs/gallery/frog_knight.gif" width="224" alt="A pixel-art frog knight sprite: idle, walk, jump and sword swing"></td>
</tr>
<tr>
<td><i>"can you convert that spaceship one to a doodle art style?"</i><br><b>2 min 39 s</b> · <a href="examples/plume07_doodle.plume">script</a></td>
<td><i>"Make a 64 px pixel-art frog knight: idle, walk, jump, sword swing. One sprite sheet for Phaser."</i><br><a href="examples/frog_knight.plume">script</a> · <a href="docs/gallery/frog_knight.png">sheet</a> · <a href="docs/gallery/frog_knight.json">JSON</a></td>
</tr>
</table>

<details>
<summary><b>More about the times</b></summary>

- **Ramen alley:** a fresh agent drew [the first version](examples/ramen_alley.plume)
  ([full-size still](docs/gallery/ramen_alley.png)) from one prompt in 3 minutes 10 seconds:
  planning 58 s, writing the script 63 s, first draft 23 s, review and fixes 24 s, rendering 12 s,
  final check 10 s. Then it gave the scene [more life](examples/ramen_alley_lively.plume): the cook,
  a passer-by, a swaying lantern and a cat that washes its face.
- **Developer's room:** the canvas was widened afterwards to fit this page.
- **Doodle:** the lines are redrawn every frame, so they wobble like an old cartoon.

</details>

## Checks

Plume measures every part and warns about likely mistakes. Here is the ramen alley with two added on
purpose: the cat is behind the counter, and the sign is dark on dark.

<table>
<tr>
<td width="50%"><img src="docs/gallery/mistakes.png" width="400" alt="The ramen alley with a dark, unreadable sign and no cat"></td>
<td width="50%"><img src="docs/gallery/mistakes_fixed.png" width="400" alt="The ramen alley with its pink neon RAMEN sign and the cat sitting in front of the counter"></td>
</tr>
<tr>
<td align="center">With the mistakes · <a href="docs/gallery/mistakes.plume">script</a></td>
<td align="center">Original · <a href="examples/ramen_alley.plume">script</a></td>
</tr>
</table>

Two of the warnings:

```text
warning: part 'head' does not show at all: 'counter', 'head_patch' drawn after it cover all
of it, so it adds nothing to the picture. If it should show, move it later in the script or
give it z=1; if not, delete it
warning: text 'neon' is hard to read: contrast 1.3:1 against what is behind it (#151a35), under the
3.0:1 it needs; darken or lighten one
```

It also reports each part's size, position, visible share and text contrast ([full list](docs/FAQ.md#how-it-works)).

## Copying a drawing

![The reference pencil drawing, Claude's copy with Plume in 13 minutes and Claude's copy with Inkscape in 26 minutes](bench/agents/portrait/vs_inkscape.png)

Plume reports which lines are off from the reference, and by how much. Claude took **13 minutes** with
Plume and 26 with Inkscape. Average line match over three runs each: **0.91** for Plume, 0.86 for
Inkscape. Their best runs tied at 0.93. [Full results](#agent-test-copy-a-pencil-drawing).

## More ways to install

**Claude Code plugin:** installs the agent skill and the MCP server together. It runs `plume mcp`,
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

<details>
<summary><b>Write a script yourself</b></summary>

```text
canvas(480, 270, bg="#12173a")
moon = circle(46, at=(372, 78)) | fill(radial("#fff6d8", "#ffd98a"))
sign = rect(210, 64, r=14, at=(138, 140)) | fill("#e0457b")
word = text("OPEN LATE", size=32, weight=0.14, at=(138, 140)) | fill("white")
```

```sh
plume spec                     # the whole language on one screen
plume eval night.plume         # check: one line per part, then warnings
plume eval --out night.png --out night.svg night.plume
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
numbered frames.

`--out f.mp4` writes a video. This is the one output that needs another program, `ffmpeg`; if it is
missing, Plume says how to install it. One script can hold several scenes, with fades and sound:

```
render(fps=30, fade=0.5, audio="music.mp3", anims=[("seed", 80), ("rain", 80), ("bloom", 110)])
```

Plume looks at every frame of the video and warns when a part jumps, or when text goes before it
can be read.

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
| Program size | **2.0 MB** | 531 MB | 636 MB | 532 MB | 510 MB |
| Script size (words and symbols) | **97** | 243 | 243 | 133 | 187 |
| Same picture as Plume (95%+ of pixels) | 20 of 20 | 19 of 20 | 19 of 20 | 20 of 20 | 20 of 20 |
| Planted mistakes reported | **8 of 8** | 1 of 8 | 1 of 8 | 1 of 8 | 1 of 8 |

Geometric means over the 20 pictures, median of 5 runs each. The one picture Chrome and Inkscape
miss by a little is the poster, whose text each tool sets in its own font.

### Animation

The same three 48-frame scenes (a spinning flower, a turning gear, a rising sun), start to finish, as
numbered PNGs. Chrome is started once and kept open for all 48 frames.

| | Plume | Chrome + SVG |
|---|---|---|
| 48 frames, 400 x 400 | **285 ms** | 4676 ms |

Plume was 16 times faster. Nine of the frames were compared and all matched. Writing a GIF instead
took Plume 225 ms. Medians of 5 runs, geometric mean of the scenes: [bench/anim](bench/anim).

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
tools' are from the first round. That table is one run each. Plume and Inkscape were run three times:
line match 0.93, 0.92 and 0.87 for Plume (its last three builds), 0.93, 0.91 and 0.74 for Inkscape. Details:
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

The two scored the same. SVG used fewer tokens, because the agent already knows SVG and has to learn
Plume. Details: [bench/agents/RESULTS.md](bench/agents/RESULTS.md).

</details>

**Method.** AMD Ryzen 5 3600 (6 cores), Windows 11; Plume 0.1 (0.2.6 takes 22 ms and is 2 MB), Chrome 159, Inkscape 1.4.4,
p5.js 2.4.0, Manim 0.22.1. Whole run: start the tool, draw, save the PNG, exit. Peak memory counts
the tool and every process it starts. Program size is what must be on disk to run it. The runner,
every script and full results are in [bench/](bench); run it yourself with
`bench/runner/target/release/bench-runner run` after building both projects.

## Examples

![Examples: two app icons, a sale sticker, a pizza, a poster, a lit room, a landscape, a donut chart, pencil studies, a pixel-art potion and a sunset](docs/gallery/overview.png)

<p align="center"><img src="docs/gallery/weather.gif" width="576" alt="Animated weather icons: turning sun, drifting cloud, falling rain"></p>

Every picture is a script in [`examples/`](examples), rendered with no touch-ups:

| Kind | Scripts |
|---|---|
| **Icons, stickers, charts** | [App icon](examples/app_icon.plume) · [paper plane](examples/plane_icon.plume) · [sale sticker](examples/sale.plume) · [pizza](examples/pizza.plume) · [donut chart](examples/donut.plume) |
| **Scenes and posters** | [Poster](examples/poster.plume) · [lit room](examples/night_lamp.plume) · [landscape](examples/landscape.plume) · [sunset](examples/sunset.plume) · [flower](examples/flower.plume) · [night train](examples/night_train.plume) · [ramen alley](examples/ramen_alley.plume) and its [livelier version](examples/ramen_alley_lively.plume) · [black hole escape](examples/plume07_escape.plume) |
| **Pencil and doodle** | [Pencil studies](examples/pencil.plume) · [doodle spaceship](examples/plume07_doodle.plume) |
| **Pixel art** | [Potion](examples/pixel_potion.plume) · [developer's room](examples/cozy_room.plume) |
| **Animation** | [Weather icons](examples/weather.plume) · [bouncing ball](examples/bounce.plume) ([GIF](docs/gallery/bounce.gif)) · [whale film](docs/gallery/whale.plume) ([MP4](https://cdn.jsdelivr.net/gh/ashik112/plume@main/docs/gallery/whale.mp4)) |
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
- **Formats:** writes PNG, SVG, GIF and APNG, and MP4 through ffmpeg; reads PNG and TrueType
  fonts. No PDF, WebP, JPEG or SVG import yet.
- **Size:** up to 16384 px a side and 100 million pixels.
- **Platforms:** Windows, Linux and macOS; the tests run on all three for every change. Developed and
  benchmarked on Windows.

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

[![Plume on Glama](https://glama.ai/mcp/servers/ashik112/plume/badges/score.svg)](https://glama.ai/mcp/servers/ashik112/plume)
