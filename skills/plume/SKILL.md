---
name: plume
description: Draw 2D pictures with Plume, a headless illustration engine: icons, stickers, posters, scenes, pencil sketches, pixel art, sprite sheets and animated GIFs, from a short script. Use when asked to make a picture, icon, illustration, sketch, sprite or animation, or to copy a reference picture. If the plume binary is missing, this skill says how to install it.
---

# Drawing with Plume

Run `plume spec` first: the grammar, the shapes and operations with their arguments, the look,
pencil, the pitfalls and an example that runs as is. Read `plume spec look`, `pencil`, `scene`,
`anim`, `more` (curves, text, warps, queries) or `cli` only when you need them. Through MCP the
same steps are the tools `spec`, `eval` and `render` (it shows you the picture).

If `plume` is not found and there are no Plume MCP tools, install it, after telling the user
(one file, no Rust needed; `PLUME_NO_SKILL=1` skips saving a second copy of this skill):

- Linux, macOS: `curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | PLUME_NO_SKILL=1 sh`
- Windows, in PowerShell: `$env:PLUME_NO_SKILL=1; irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex`

Until a new terminal has `plume` on PATH, use the full path the installer prints. Plume's MCP
tools (the Claude Code plugin sets them up) come after the user restarts the agent, on Windows
from a new terminal; if `/mcp` still shows plume as failed, Reconnect it there.

If Plume adds a note that a newer version is out, pass it on to the user, and update only if
they say so.

## The loop

1. Write the script (`.plume`). Canvas units, **y down**, degrees clockwise. Shapes are centred
   on `at=`: use `anchor="top_left"` to place a corner. Name every drawn part; a `_name` is a
   helper that is not drawn (cutters, construction shapes).
2. `plume eval f.plume` (milliseconds). Each part reports `area` and `bbox`, plus `pieces` when it
   is not in one piece, `holes`, `vis=` when it is partly covered, `out=` when it is partly off the
   canvas and `contrast=` for text. Warnings name likely mistakes: a hidden part, a cut that
   removed nothing, a near miss that leaves a hairline, unreadable text, a cutter that is also drawn.
3. Fix until every part is where you meant (smaller y is higher), in as many pieces as you meant,
   with no warnings. A part that does not show is never a style choice: make it show or delete it.
   Layout and contact come from the boxes: no render needed for that.
4. Look: `plume eval --preview --out p.png f.plume` (400 px) and judge composition, balance and
   colour. `--ascii` gives a text picture when you cannot view images.
5. Final: `plume eval --out f.png f.plume` (or `.svg`, `.gif`, `.apng`; `--scale 2` for a sharper PNG).

An error gives the line and column and what is wrong: fix exactly that and rerun.

## Copying a picture

When asked to draw from a reference image, put it under your canvas and let Plume measure:

- `plume eval --out p.png --under ref.png@x,y p.plume` places the reference's top-left at canvas
  (x, y) (`@x,y,w`: w units wide). It writes `p.under.png` (your marks red over the reference grey)
  and `p.diff.png` (red where yours is darker, blue lighter), and an `under:` report: the areas off
  most in tone, line parts lying off the reference's lines and by how much, lines much heavier or
  lighter than its lines, then `missed:` reference lines you left out and `extra:` lines of yours
  it does not have, each from (x, y) to (x, y). It is a guide, not warnings to clear.
- `--zoom x,y,w` writes `p.zoom.png`: that window enlarged beside the reference (an eye, an ear).
- `plume scan ref.png@x,y --rows 100..400/10` lists where the reference's lines cross each row, in
  canvas units; `--follow x,y` traces one line through a point and prints points for `curve()`. It
  stops where that line ends, turns a sharp corner or runs into another line, and says which, and
  names where other lines meet it on the way: where many things overlap, cut the list at the meeting
  where your part ends. Follow a point past a stop for the next line.
  `curve()` rounds off between points: give it one every 10 to 20 units.

## Many pictures at once

Keep the knobs as top-level variables (`hue = 20`), then:

- `--set hue=200` replaces the value of `hue = ...` for any run.
- `plume eval --out-dir out --variant hue=20 --variant hue=200 badge.plume` writes
  `out/badge_0.png` and `out/badge_1.png`; several scripts write `out/<name>.png` each. A failing
  one does not stop the rest.
- Through MCP: `eval` with `sets: [{"hue": 20}, {"hue": 200}]` and `out_dir`.

## Two more examples

```
canvas(300, 300)
_l = [(150, 30), (100, 140), (104, 250)]
_r = [(150, 30), (186, 140), (150, 250)]
lock = poly(spline(_l) + reversed(spline(_r))) | fill(alpha("#333", 0.5), pattern="smudge", angle=95)
edges = union([curve(s, w=1.6) | pencil(taper=(0.3, 0.6)) for s in [_l, _r]])
strands = union([curve([(146 + 2 * i, 40), (118 + 18 * i, 140), (116 + 12 * i, 236)], w=1) | pencil(tone=0.5, seed=i) for i in range(3)])
```

```
canvas(64, 64)
render(scale=2, sheet=true, anims=[("idle", 4, 6), ("hop", 6, 12)])
_y = -8 * abs(sin(pi * frame / frames)) if anim == "hop" else sin(2 * pi * frame / frames)
slime = ellipse(20, 16 - _y / 4, at=(32, 44 + _y)) | fill(linear("#9be27f", "#4f9e43")) | stroke("#2f5d2a", w=2)
eyes = circle(3, at=[(25, 40 + _y), (39, 40 + _y)]) | fill("#1d2a1a")
```

The first is a lock of pencil hair: rubbed-in graphite, its outline and strands pencilled over
it. The second is a game sprite: `--out slime.png` writes the sheet and `slime.json`.

Colours are CSS: `"#rrggbb"`, names, `rgb(255, 99, 71)`, `hsl(h, s, l)`, or `(r, g, b)` from 0 to
1. A part has one fill: keep differently coloured pieces as separate parts (`add` keeps the first
part's look). Later parts cover earlier ones: draw the background first.

## Tips

- Write key positions as helpers first (`_c = (W / 2, H / 2)`, `_ground = 520`) and derive the rest.
- Radial designs (petals, rays, teeth): build at the origin, `around(n)`, then `move` into place.
  `at=` takes a list of points, so one shape makes a whole row; `def` and comprehensions keep
  repeated parts short.
- Depth: a soft `shadow(dy=6, blur=16, color=(0, 0, 0, 0.25))`, a gentle `linear()` gradient, or
  `bevel()` on icons. `round(r)` softens sharp corners; `wobble(2)` gives a hand-drawn edge.
- Use a `palette("sunset")` or 3 to 5 related colours; `mix()` blends them in OKLab.
- Text: the built-in `font="plume"` looks the same everywhere; `width=` wraps a paragraph.
- Lights: `light(at=, radius=, size=)`, `cast()` on the parts that throw shadows, `unlit()` on
  lamps and screens.
- `examples/` has an app icon, a pizza, a landscape, a night lamp, a poster, pencil studies, a hero
  sprite and pixel art.

## Pencil, pixel art and sprites

- Pencil: `pencil()` redraws a line as graphite that tapers and catches the paper; `taper=(0, 1)`
  makes a lash or a flick. Shade with `fill(alpha("#333", a), pattern="smudge")` (rubbed in, no
  lines: smeared shading such as hair and skin), `pattern="streak"` (dragged in visible lines) or
  `hatch()` (rows of strokes; `hatch(along=[...])` bends them along a lock). `feather(r)` fades a
  shading toward its edge. Lay the tone first and pencil the lines over it. How grey each alpha
  and tone comes out: `plume spec pencil`.
- Pixel art: `render(pixel=true, scale=8, palette="pico8")` draws one art pixel per canvas unit
  with hard edges. Use a small canvas, whole-number positions and strokes at least `w=1`. See
  `examples/pixel_hero.plume`.
- Sprites: `render(sheet=true, anims=[("idle", 4, 6), ("walk", 8, 12)])` writes one sheet plus a
  TexturePacker/Aseprite JSON. Branch the pose on `anim`; `frame`, `frames` and `t` count within
  the current animation. Keep jumps as poses: the game moves the sprite. See `examples/hero.plume`.
- Animation: `render(frames=48, fps=24)` reruns the script with `t` (seconds); check
  `--frames 4` first.

## Other tools

`--out f.svg` writes SVG for browsers and editors (pencil parts are embedded as pictures).
Phaser and PixiJS read a sprite sheet's JSON directly. `plume mcp` serves `spec`, `eval` and
`render` over stdio for Claude Code, Codex and other MCP clients.
