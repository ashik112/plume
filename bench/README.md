# Benchmarks

Plume against the other ways an agent can make a 2D picture today:

| Tool | What the agent writes | How it becomes a PNG |
|---|---|---|
| **Plume** | a `.plume` script | `plume eval --out f.png f.plume` |
| **Chrome + SVG** | hand-written SVG | headless Chrome screenshot |
| **Inkscape** 1.4.4 | the same SVG | `inkscape f.svg --export-type=png` |
| **p5.js** 2.4.0 | a p5 sketch | the sketch in headless Chrome, screenshot |
| **Manim** 0.22.1 | a Manim scene | `manim render -s` (Cairo) |

## The pictures

`tasks/NN_name.plume` is the reference picture for each task: a 400 x 400 canvas, plain geometry,
nothing a competitor cannot draw. Each task has one file per format next to it:
`NN_name.svg` (Chrome and Inkscape), `NN_name.p5.js` and `NN_name.manim.py`. Every version draws
the same picture: same canvas, colours, geometry and stacking. Each is written the way a capable
agent would write it in that tool: idiomatic, with loops and functions where the tool has them
(SVG has none, so its elements are written out, or repeated with `<pattern>` where that is the
natural way), no comments and no minifying.

`mistakes/` holds eight planted mistakes, each in every format: a part mostly off the canvas, a
part hidden under another, a 0.4 px gap between parts meant to touch, pale text on white, a
misspelled shape name, a negative radius, a cut whose cutter misses, and a headline too long for
the canvas. They are written faithfully, with no checks added: the question is what each tool
tells the agent on its own.

`empty/` is an empty 400 x 400 picture in each format, for start-up time.

## What is measured

- **Whole run:** start the tool, build the picture, write the PNG, exit. Median of 5 runs after
  one warm-up, geometric mean over the tasks.
- **Peak memory:** the most memory committed at once by the tool and every process it starts
  (a Windows job object holds the whole process tree, so Chrome's helper processes count).
- **Start-up:** the whole run for the empty picture.
- **Program size:** what must be on disk: Plume's binary; Chrome's folder; Inkscape's folder;
  Chrome plus p5.min.js; Manim's virtual environment plus the Python it runs on.
- **Script size:** words, numbers and symbols in the agent's file, counted the same way for all.
- **Same picture:** each output compared with Plume's, pixel by pixel (both over white); a pixel
  matches when each of its channels is within 40 of Plume's. A task counts as the same picture
  when 95% of its pixels match. The text task uses each tool's system font, so it matches less.
- **Mistakes reported:** whether the tool tells the agent anything about each planted mistake: an
  error exit, or any message about the script (errors, warnings, Chrome's console). Saying
  something counts even when it is not the cause; the messages are listed word for word in
  [results/BENCH.md](results/BENCH.md).

## Where a tool lacks a feature

Each version uses what an agent would reach for in that tool:

- **Shadow (04_card):** SVG uses the classic blur, offset and merge filter chain, because
  Inkscape 1.4 drops `feDropShadow`; p5 sets the canvas's shadow through `drawingContext`;
  Manim has no blur, so it stacks 15 faint rounded rectangles.
- **Radial gradient (05_sky):** Manim's Cairo renderer has none, so the sun is 35 circles stepping
  through the colours.
- **Cuts:** SVG uses even-odd paths and masks, p5 uses `beginContour`, `erase()` or painting the
  hole in the background colour, Manim uses its boolean operations (`Difference` twice for the
  keyhole: one `Difference` of a `Union` left the overlap filled).
- **Text (20_poster):** each tool's system sans-serif at the same height.

## Running it

```sh
cargo build --release
cargo build --release --manifest-path bench/runner/Cargo.toml
bench/runner/target/release/bench-runner run                 # everything, 5 runs each, then the report
bench/runner/target/release/bench-runner report              # the report again from results/results.json
bench/runner/target/release/bench-runner render p5 05_sky    # one picture, with its match %
bench/runner/target/release/bench-runner compare a.png b.png
```

Tool paths: `PLUME` (default `target/release/plume.exe`), `CHROME`, `INKSCAPE` (the
`inkscape.com` console launcher on Windows), `P5` (`p5.min.js`) and `MANIM_PY` (the Python of a
virtual environment with `manim` installed). The runner measures memory on Windows only.

The report writes `results/results.json`, `results/BENCH.md`, the summary chart
`results/summary.png` and `results/side_by_side_1.png`/`_2.png` (every picture as each tool drew
it). The charts are Plume scripts (`summary.plume`, `side_by_side_N.plume`) drawn by Plume.

## Agent test

[agents/](agents) holds a second kind of test: ten plain-words requests ([agents/tasks.md](agents/tasks.md)),
each given to a fresh Claude agent once with Plume and once with hand-written SVG, the pictures
judged blind against a checklist. Results: [agents/RESULTS.md](agents/RESULTS.md). The render helpers
the agents used are there too: `svg2png.ps1` (Chrome), `inkscape2png.ps1`, `p5png.ps1` and
`manim2png.ps1`.
