# Animation benchmark

Three 48-frame scenes at 400 x 400, made from three of the still benchmark's pictures: a spinning
flower, a turning gear and a sun that rises and sets. Each run starts the tool, draws all 48 frames, writes
them as numbered PNGs and stops the clock at the last file.

- **Plume:** `plume eval --out f.png f.plume`, and once more with `f.gif`.
- **Chrome + SVG:** the task's SVG in one headless Chrome, started once and kept open; for each
  frame a line of JavaScript moves the shape and the page is captured over the DevTools protocol.

| Scene | Plume, 48 PNGs | Plume, GIF | Chrome, 48 PNGs | Ratio (PNGs) |
|---|---:|---:|---:|---:|
| Flower | 256 ms | 212 ms | 4805 ms | 18.8x |
| Gear | 251 ms | 195 ms | 4349 ms | 17.3x |
| Sky | 361 ms | 277 ms | 4891 ms | 13.5x |
| Geometric mean | **285 ms** | **225 ms** | 4676 ms | **16.4x** |

Medians of 5 runs after a warm-up; Plume 0.2.6, AMD Ryzen 5 3600, Windows 11. Frames 0, 5 and 31 of
each scene were compared with `bench-runner compare`: all match 100%. Inkscape, p5.js and Manim were
not run in this test.

Run it with Node 22 or later: `node bench/anim/bench.mjs` (`PLUME` and `CHROME` set the tool paths).
