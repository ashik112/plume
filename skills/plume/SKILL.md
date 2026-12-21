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

## Drawings and portraits

Build a drawing, such as a pencil portrait or a copy of a reference, in three layers, the way an
artist works. Each layer does one job; none of them alone looks like a real drawing.

1. **Lines:** clean, dark, tapered filled curves, such as
   `curve(pts, w=2.5, taper=(0.15, 0.3)) | fill("#2a2a2a")`. Vary `w=` as a real line does:
   heavier for the outline of the face and hair, lighter for strands and creases. Lids are filled
   bands that thicken toward the outer corner. Lashes are short curves with
   `taper=(0.05, 0.95)`, each with its own length and angle. Do not draw these lines with
   `pencil()`, which makes them thin, grey and wobbly.
2. **Soft tone**, the rubbed-in graphite. Use a shape that follows the form, such as a lock of
   hair, the shadow under the chin or behind an ear. Fill it with a grey `linear()` or `radial()`
   that fades to the paper, and add `| blur(3)` so it blends into the white with no edge. Shade
   only where the reference is dark, and leave the rest of the paper white.
   **Hair** is best shaded with pencil streaks, which give soft tone and strand texture in one:
   `lock | fill(linear("#3a3a3a00", "#3a3a3aee", angle=90), pattern="streak", angle=90)`. The
   gradient makes it clear at the root and dense at the tips, and `angle=` on `fill` is the
   direction the hair runs. Split a curving lock into pieces, each with its own angle.
3. **Strokes on top**, for texture. Over the soft tone, add a light layer of strokes that follow
   the form, such as hair strands:
   `lock | hatch(along=[(x, y), ...], tone=(0.05, 0.5), fade=90, w=0.8)`. `along=` is the lock's
   flow line, and the tone fades in from almost nothing, so the strokes blend into the tone
   below. Keep them light, and always over the soft tone, never instead of it.

**Draw back to front, one thing at a time.** Give each thing its own three layers, in depth
order: the hair behind the head, then the face and ears, then the locks in front. Something in
front hides what is behind it. Cut every line, tone and stroke behind a front lock out of that
lock's shape, for example `ear_line = curve(ear, w=1.9) | fill("#333") | cut(_front_lock)`. Do
not draw all the tone, then all the strokes, then all the lines for the whole picture: then
nothing hides anything, lines behind a lock show through it, overlapping grey shapes stack into
dark slabs, and hair and ears come out tangled.

- A smooth curve rounds every point. Mark a point `(x, y, "corner")` to keep it sharp, such as a
  collar tip or the outer corner of an eye.
- Put paper under everything: `rect(W, H, anchor="top_left") | fill("#f4f0e6", pattern="paper", color2="#e6dfcf", scale=6)`.
- Copying a reference? Check yourself with `--under` (see "Copying a reference" below).

`pencil()` is for a loose sketch only: it redraws a line as a wobbly graphite stroke. See
`plume spec look` and `examples/pencil.plume`.

## Copying a reference

Judging two pictures side by side hides offsets of 20 or 30 pixels. Lay yours over the
reference instead:

```sh
plume eval --out picture.png --under reference.png@-326,0 picture.plume
```

That writes `picture.png` and `picture.under.png`. In the second, your marks are red and the
reference is grey underneath. `@x,y` puts the reference's top-left corner at canvas (x, y), so a
negative x shifts it left to frame the part you are copying. `@x,y,w` also scales it to w canvas
units wide. Where red runs beside grey instead of on it, that line is off: move its points by the
gap you see and render again. Check the small things this way first: the eyes and lids, the
ears, the collar tips.

It also writes `picture.diff.png`, which compares tone instead of lines. Red means your picture
is darker than the reference there, and blue means lighter. The report warns about the areas
that are off most, for example "darker than the reference at x 72..144, y 216..288 (by 9 points
of 100)". A red block over the hair means you shaded too much. Blue along the outlines means your
lines are too faint. A red and blue pair round an eye means the lid or iris is the wrong size or
shape. Keep the style of the reference, not your own idea of the subject. Aim for a mostly white
diff.

The whole picture is too small to judge an eye or an ear. Add `--zoom x,y,w[,h]` to also write
`picture.zoom.png`: that window of the canvas, enlarged, as three panels side by side (the
reference, your picture, and both in red over grey). Zoom into each eye, each ear and the
collar, and make them match the reference's shapes: the iris's real outline and how much of it the
lid hides, the lid's thickness, and how the hair passes in front of the ear. The tone warnings
average big areas, so a wrong eye can pass them; the zoom shows it.

## Pixel art

Add `render(pixel=true, scale=8)` to draw one art pixel per canvas unit with hard edges, scaled
up 8 times. Add `palette="pico8"` (or `"gameboy"`, `"db16"`, a list of colours, or a count) to
snap every colour to that palette. It works for sprite sheets, GIFs and SVG.

- Plan on the grid: use a small canvas (16 to 64 units), whole-number positions, and strokes at
  least `w=1` wide. A warning names any part too small or thin to show.
- Shade with flat bands of colour rather than gradients, which snap to stray colours.
- Shadows become flat shapes and glows become rings. Use them sparingly.
- See `examples/pixel_hero.plume` (the hero sheet plus `pixel=true`) and
  `examples/pixel_potion.plume`.
