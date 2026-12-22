---
name: plume
description: Draw 2D illustrations (icons, stickers, posters, logos, scenes, patterns, pencil sketches, pixel art, simple animations) with the Plume engine, checking every part by numbers before rendering. Use when asked to make a picture, icon, illustration, poster, badge, sketch, sprite, pixel art or animated GIF from scratch, and the plume binary or its MCP server is available.
---

# Drawing with Plume

Plume turns a short script into a picture and reports exact numbers for every named part, plus
warnings about likely mistakes. Work in a loop: **write, check, fix, then render**. Look at the
picture last, not first.

## 1. Read the language once

Run `plume spec` (or call the MCP tool `spec`). It fits on one screen. Read `plume spec look` before
styling and `plume spec scene` before using lights. Read the **Pitfalls** lines carefully.

## 2. Plan in canvas units

- Pick the canvas: `canvas(800, 600)`. x goes right, **y goes down**, and (0, 0) is the top-left
  corner.
- Write the key positions down as helpers first: `_c = (W / 2, H / 2)`, `_ground = 520`.
  Derive the other positions from them instead of typing many separate numbers.
- **Shapes are centred on `at=`.** Use `anchor="top_left"` (or another anchor) to place a corner
  or an edge instead.
- `poly()` and `path()` keep the coordinates you write.
- Draw back to front: the background first, details last. Later parts cover earlier ones.

## 3. Write the script

- Give every drawn part a name: `sun = circle(...)`. A part assigned to a name that starts with
  `_` is a helper and is not drawn; use one for cutters and construction shapes.
- A part has **one fill**. Keep differently coloured pieces as separate parts. `add` keeps only
  the first part's fill.
- Build repeated things with `def`, comprehensions, `around(n)` and `at=[points]`, not by copying
  lines.
- Build a radial design (petals, rays, gear teeth) at the origin, use `around(n)`, then `move`
  the result into place.

## 4. Check it

```sh
plume eval f.plume            # or MCP eval
plume eval --ascii f.plume    # a text picture when you can't view images
```

Read every line:

| field | what it should look like |
|---|---|
| `bbox` | where you meant the part to be (y down!) |
| `pieces` | 1 unless you meant separate pieces (a stray piece means a gap you didn't intend) |
| `holes` | the holes you cut, no more |
| `vis=` | present only when a part is partly hidden; low means it is covered |
| `out=` | present when a part is partly off the canvas |
| `contrast=` | for text: 4.5 or more (3 for large text) |

Fix **every warning** unless it is truly intended. Warnings name the cause and usually the fix:
a hidden part, a cut that removed nothing, a near miss that leaves a hairline, unreadable text,
a part off the canvas, a cutter that is also drawn.

An error looks like `line L col C: message; did you mean ...`. Fix it at that position.

## 5. Look, then finish

- `plume eval --preview --out p.png f.plume` (or MCP `render` with `preview: true`) and look at
  it. Judge composition, balance and colour; the numbers already settled positions.
- Final: `plume eval --out f.png --out f.svg f.plume`. Use `render(scale=2)` or `--scale 2` for a
  sharper PNG.
- Animation: add `render(frames=48, fps=24)` and drive the motion with `t` (seconds) or
  `frame / frames`. Check single frames with `--frames 4` before rendering the full GIF.
- Game sprites: `canvas(64, 64)` and `render(scale=2, sheet=true, anims=[("idle", 4, 6), ("walk", 8, 12)])`,
  then `--out hero.png` writes the sheet and `hero.json`. Branch the pose on `anim`; `frame`, `frames`
  and `t` count within the current animation. Keep jumps as poses: the game moves the sprite. See
  `examples/hero.plume`.

## Variants and batches

`--set name=value` replaces the first top-level `name = ...`. The MCP `eval` tool takes
`sets: [{"hue": 20}, {"hue": 200}]` and `out_dir`, so it renders every variant in one call. Use
this to explore a few options, then choose one.

## Style tips

- Use a palette (`palette("sunset")`) or 3–5 related colours. Mix colours in OKLab with `mix()`.
- Depth comes from a soft `shadow(dy=6, blur=16, color=(0, 0, 0, 0.25))`, a gentle
  `linear(...)` gradient, or `bevel()` on icons.
- Use `round(r)` on shapes with sharp corners for a friendly look. Use `wobble(2)` for a
  hand-drawn edge.
- Text: the built-in `font="plume"` looks the same everywhere. `weight=` sets its stroke. Use
  `width=` to wrap a paragraph.
- Lights: `light(at=..., radius=..., size=...)` with `cast()` on the parts that should throw
  shadows, and `unlit()` on lamps and screens.

## More tools

- Pencil: `pencil()` redraws a line as graphite, `hatch()` shades a part with strokes,
  `fill(..., pattern="streak")` fills with pencil streaks and `fill(..., pattern="smudge")` with
  graphite rubbed in (soft tone, no lines: smeared pencil shading such as hair); `feather(r)`
  fades a shading out toward its edge. Arguments: `plume spec look`.
- Pixel art: `render(pixel=true, scale=8, palette="pico8")` draws one art pixel per canvas unit
  with hard edges. Use a small canvas, whole-number positions and strokes at least `w=1`. See
  `examples/pixel_hero.plume`.
- Copying a reference: `plume eval --out p.png --under ref.png@x,y[,w] p.plume` also writes
  `p.under.png` (your marks in red over the reference in grey) and `p.diff.png` (red where yours
  is darker, blue where lighter), and reports the line parts lying farthest from the reference's
  lines, by how many units and where, and those much heavier or lighter than its lines, then
  the reference's lines you left out and lines of yours it does not have, with where. `--zoom x,y,w[,h]` writes `p.zoom.png`, that window
  enlarged beside the reference. `plume scan ref.png@x,y --rows 100..400/10` lists where the
  reference's lines cross each row, in canvas units: draw through those points;
  `plume scan ref.png@x,y --follow 465,400` traces the one line through a point you pick and
  prints its points for `curve()` (cut it where your part ends). Details:
  `plume spec cli`. `curve()` rounds off between its points, so to follow a line closely give it
  a point every 10 to 20 units along it.
