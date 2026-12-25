# Portrait test

## Latest

![The reference, Plume's latest copy and the first round's copies with the other tools](comparison.png)

| | Plume (latest build) | Inkscape | p5.js | Chrome + SVG | Manim |
|---|---|---|---|---|---|
| Line match (higher is better) | **0.93** | **0.93** | 0.77 | 0.74 | 0.84 |
| Tone error (lower is better) | 0.029 | **0.023** | 0.040 | 0.043 | 0.035 |
| Agent tokens | 170k | 241k | **126k** | 150k | 185k |
| Tool calls | 60 | 52 | 49 | 52 | 46 |
| Agent time | 13.0 min | 26.1 min | **11.9 min** | 14.9 min | 19.0 min |
| Render time | **0.4 s** | 1.9 s | 2.4 s | 1.4 s | 2.7 s |

Every copy was made by a fresh Claude Opus 5.5 agent. Plume's is
[plume_latest/picture.plume](plume_latest/picture.plume), made with the same brief after Plume gained pencil strokes, hatching, smudged and streaked graphite,
and tools for copying a reference (`--under`, `--zoom`, `plume scan`). The other tools' copies
are from the first round below.

Line match: the share of the reference's lines that have a line of the copy within a few pixels,
and the other way round. Tone error: the mean difference in darkness between the two, both
blurred over about 6 px. Each copy is scored with the reference placed as its agent placed it:
1:1 with the sheet's middle for Plume, the whole sheet fitted to the canvas for the others.

## Three runs each

One run says little, so here are three each for the two closest tools. Each picture is scored with
the reference placed where it fits that picture best, found by search, so framing costs nothing.

| | Line match | Tone error |
|---|---|---|
| Plume, last three builds | 0.928, [0.921](repeats/plume_v30.png), [0.867](repeats/plume_v31.png) (mean **0.91**) | 0.029, 0.029, 0.030 (mean 0.029) |
| Inkscape | 0.930, [0.907](repeats/inkscape_2.png), [0.741](repeats/inkscape_3.png) (mean 0.86) | 0.023, 0.029, 0.038 (mean 0.030) |

Best against best is a tie on lines, and Inkscape's best run has the closer shading. Plume is steadier
from run to run. Its three runs are from three successive builds, not one.

## First round

One reference, a pencil drawing of an anime-style girl ([reference.png](reference.png)), given to five fresh Claude agents (Opus 5.5), one per tool, each told to draw it as faithfully as it could as a 640 x 720 pencil-style picture and allowed to render and look at its work as often as it liked (up to about 40 tool calls). One run each.

![The reference and the five pictures](all_five.png)

| Tool | Agent tokens | Tool calls | Agent time | Render time | Script size (tokens) |
|---|---:|---:|---:|---:|---:|
| Plume | 184k ¹ | 48 | 17.4 min | 3.0 s | 9,264 |
| Chrome + SVG | 150k | 52 | 14.9 min | 1.4 s ² | 7,079 |
| Inkscape | 241k | 52 | 26.1 min | 1.9 s ² | 11,789 |
| p5.js | 126k | 49 | 11.9 min | 2.4 s ² | 10,443 |
| Manim | 185k | 46 | 19.0 min | 2.7 s ² | 9,348 |

¹ The Plume agent was stopped once by an account error and resumed; the figures are as reported after the resume.
² Through a PowerShell helper script, which adds a few hundred milliseconds of its own; Plume was called directly. Median of 3.

## What it shows

- **Every tool can draw it.** All five agents traced the pose from the reference and got the layout close; the differences are in the pencil texture, the eyes and the ears.
- **p5.js came closest to real pencil**, because faint random strokes in a loop are what p5 is made for. Plume, the SVG agents and Manim had to build pencil texture by hand, and it shows: even line widths, regular lash spikes, flat or blocky shading.
- **Plume was the slowest to render** this picture (3.0 s): its pencil effects were thousands of exact shapes with blur and grain, where the other tools paint straight to pixels. On the 20 simple benchmark pictures it is 50 to 67 times faster than the others.
- **Plume's weak spots here:** the lashes (a smooth curve with even spikes and a solid wedge at the corner) and the right ear (a guessed grey patch). Its checks catch layout mistakes, not whether a shape looks like an ear.
- **The shirt** came out worst: [Plume's lines over the reference](overlay_plume.png) show the face outline within a few pixels, but the collar 20 to 40 px off and its pointed tips rounded into arches, because every line was a smooth curve through a few points.

What came of it: Plume gets pencil tools (tapered, jittered pencil strokes and hatching) so an agent can draw this kind of picture in a few calls, and a pixel-art mode.