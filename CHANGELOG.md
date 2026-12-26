# Changelog

## 0.3.2 (2026-12-26)

- **Growing and stroking a finely rounded shape far is quick:** `offset`, `outline` and wide `stroke`
  drew a piece per edge, each crossing every other; after `round(20)` that took from seconds to
  minutes. Now milliseconds, and ordinary strokes are quicker too.
- **No more ticks across tapered lines:** `line(taper=)` left thin cracks inside itself, which a
  stroke drew and `offset` grew into bites, alone or joined with `union` or `+`.
- **Shadows and glows follow a see-through picture:** on `image()` they had the shape of its box, and
  `cast()` blocked light with the whole box. Solid pictures are as before; SVG already did this.
- **`inner()` and `bevel()` follow a see-through picture too,** in PNG and SVG, not the edge of its box.
- **A line that turns right back on itself gets its round join** whichever way it runs.

## 0.3.1 (2026-12-26)

- **Rounded corners are no longer bitten out:** `round`, `offset` and outlines could leave a crack
  of no width at a corner, which the next step grew into a round hole (blunt peaks, arrow tips).
- **A tiny shape with holes, grown far, takes under a second:** `offset` on very small text took
  minutes.
- **Nested unpacking in loops:** `for i, (x, y) in enumerate(points)`.

## 0.3.0 (2026-12-26)

- **MP4 output:** `--out f.mp4` draws the frames and hands them to `ffmpeg`, a separate program.
  Plume still has no dependencies, and every other output works without it; when it is missing the
  error says how to install it. Frames go over in batches, so a long video is not held in memory.
- **Scenes, fades and sound:** each of `anims=` is a scene, `fade=0.5` dissolves from one to the
  next, and `audio="f.mp3"` or `--audio` adds one sound file.
- **Videos are checked in every frame:** warnings for a part that jumps between two frames and for
  text gone before it can be read; text contrast is checked in the middle of each scene.
- **Fewer wrong warnings:** an animation is no longer judged by its first frame, so parts that come
  in later, a scene under a black opening and text that fades in are left alone. Soft light, stars
  and spray no longer count as parts that "almost touch" or hang off the canvas.
- **An operation on a list passes over empty lists in it,** so `[boat, whale if t > 2 else []] | move(9, 0)`
  works in every frame.
- **Slices:** `xs[:8]`, `xs[-3:]`, `xs[::2]` and `xs[::-1]` on lists and strings, as in Python.

## 0.2.6 (2026-12-23)

- **`backing(color, w=1)`: an outline round a whole character.** On a list of parts it adds one
  part under them all, their shapes together grown by w, first in the list and at their lowest
  z. In pixel art it takes the pixels beside the shape and not those across its corners, as
  pixel artists draw outlines, whether the shapes sit on the grid or not.
- **Sprite sheets are checked in every frame:** a warning names parts the frame edge cuts (a
  sword raised out of the cell) and the frames where it does. Frames are checked on all threads
  (about 70 ms for a 24-frame sprite).
- **A blurred or glowing part that shows round what covers it no longer counts as hidden:** the
  hidden-part check measures it over its shape grown by its blur or glow.
- **Faster on huge scenes:** the near-miss check compares only parts whose boxes are near, and the
  report adds parts without a lookup each. 100,000 parts went from about 34 s to 1.5 s.
## 0.2.5 (2026-12-22)

- **Hidden-part warnings by object:** the parts of a list share a line ("2 of the 4 parts of
  'bars' do not show: 'bars_2', 'bars_3'; 'pc' drawn after them covers them"). Whole objects
  that do not show come first; then objects that lose some parts, by the share lost times how
  well the rest shows, so gaps in something that otherwise shows clearly rank above a face of
  something mostly covered anyway. The last line names every remaining object, and `--full`
  lists them all one by one.
- **The other warnings group the same way:** empty parts, parts off the canvas or mostly off
  it get one line per object ("16 of the 70 parts of 'dust' are off the canvas"), and parts
  that almost touch get one line per object that almost touches several ("parts of 'nebula'
  almost touch other parts in 7 places"). A 1,000-part scene went from 122 lines to 29.
- **Updating while an agent runs Plume works:** on Windows the installer sets the running
  `plume.exe` aside (as `plume-<version>.old.exe`, deleted by the next update) instead of
  failing; on macOS and Linux it moves the new file into place instead of copying over the
  running one.

## 0.2.4 (2026-12-22)

- **Update notes:** once a day Plume asks GitHub, in the background, whether a newer release is
  out. If one is, the command line says so on stderr (at most once a day; `plume version`
  always) and the MCP server adds the note to its first tool result of a session, with the one
  line that updates it, so the agent can tell its user. Nothing is sent but that request.
  `PLUME_NO_UPDATE_CHECK=1` or a CI environment turns it off.
- **Hidden-part warnings are grouped and ranked:** parts that the same part covers share one
  line ("4 parts do not show at all: ...; 'front' drawn after them covers them"), the group with
  the biggest part comes first, and past six lines the smallest share a last one. They now lead
  the warnings. A room with 29 such lines now has 6, the biggest hidden things on top.
- **Animations are checked beyond frame 0:** a part hidden in frame 0 is looked for in the
  middle and quarter frames too, and warned about only if it shows in none of them. The busy
  black-hole film went from 147 hidden-part warnings to none (its eval takes about 2 s longer);
  a part that never shows is still caught.
- **An op on a list reaches lists inside it:** `[top, legs] | move(10, 0)` moves the top and
  every leg, where it used to fail with "works on a part, not a list".

## 0.2.3 (2026-12-22)

- **Faster animations:** several frames are drawn at once, the cores shared out between them
  (fewer at a time when frames are big). A 72-frame piece of a busy space film went from 107 s
  to 24 s, the 90-frame ramen alley GIF from 24 s to 9 s; every file comes out byte for byte
  the same.
- **Faster checks on busy pictures:** the hairline-seam check looks only at the edges near
  each seam instead of whole outlines (a star field, a crowd of streaks). A busy film frame
  went from 10 s to under 2 s, with the same warnings on every example and test.
- **The seam check depends only on what is near the seam:** a piece far away (even off the
  canvas) can no longer hide or add an "almost touch" warning between two parts.
- **Deep scripts no longer crash:** scripts run on a big stack, so calls nested deep inside
  lists that used to kill the program now draw, and nesting past what the stack holds stops
  with a plain error instead of a crash.
- **Animations stay inside a memory budget:** frames drawn at once share about 1 GB, so a film
  of huge frames draws fewer at a time; if a frame fails, the frames after it stop early.
- **Claude Code plugin:** `/plugin marketplace add ashik112/plume`, then
  `/plugin install plume@plume`, adds the agent skill and the MCP server in one go. The plugin
  runs `plume mcp`, so Plume itself is still installed as before.
- **One-click install for Claude Desktop:** each release now carries `plume.mcpb`. Double-click
  it to add Plume's MCP server to Claude Desktop on macOS (one binary for Apple Silicon and
  Intel) or Windows, with no terminal and nothing else to install.
- **The skill says how to install Plume:** when the `plume` binary is missing, the skill gives
  the agent the install line (and leaves itself in place).

## 0.2.2 (2026-12-22)

- **Smaller animated GIFs:** inside the changed area of each frame, pixels that did not change
  are stored as "keep what is there", which costs almost nothing. A 2 s rainy night scene went
  from 21.0 MB to 4.9 MB, frame for frame the same picture.
- **Hidden parts read as mistakes:** a part that does not show now says so plainly ("does not
  show at all ... so it adds nothing to the picture") and says to delete it if that was meant,
  so an agent cannot wave it off as layering.
- **New example:** `ramen_alley`, a rainy night alley drawn by a fresh Claude Opus agent from
  one prompt.

## 0.2.0 (2026-12-22)

- **AGPL-3.0-or-later:** Plume is licensed under the GNU Affero General Public License, version
  3 or later.
- **Release builds:** every push to the `release` branch builds Plume for Linux (x86_64,
  ARM64), macOS (Apple Silicon, Intel) and Windows and publishes them as a GitHub release.
- **Spec and skill laid out like Bob's:** `plume spec` is the core on one screen, ending in the
  pitfalls and an example that runs; a new `plume spec pencil` topic holds pencil, smudge, streak
  and hatch with how grey each comes out. The skill is run spec first, the loop, copying a
  picture, batches, two more examples, tips, then pencil, pixel art and sprites.
- **Pencil:** `| pencil(w=, taper=, wobble=, tone=, grain=, passes=, seed=)` redraws a line, curve
  or built-in-font text along its centreline, and any other part round its outline, as graphite:
  the stroke swells and tapers to points, keeps a steady course (`wobble=` roughens it), varies
  in darkness and catches the paper's tooth. `taper=(0.05, 0.95)` makes lashes and hair flicks. One part can hold thousands of
  marks, so a pencil drawing stays a few parts.
- **Hatching:** `| hatch(angle=, tone=, fade=, cross=, w=, gap=, len=, grain=, seed=)` shades a
  part with rows of pencil strokes clipped to it. The strokes vary slightly in length, angle and
  darkness. `tone=(a, b)` fades across the part in one call; strokes that run into the fade lift
  off there. `cross=` adds a second layer, and a second `hatch()` adds another. `along=[points]`
  makes the strokes run alongside a curve and bend with it, as hair strands follow a lock.
  Light tones use lighter strokes kept close together, so light shading greys the paper evenly
  instead of leaving sparse dark scratches. Each row of strokes stops short of the outline by
  its own amount, up to `fray=` units (default 6), so a patch ends raggedly instead of on a ruled
  edge.
- **Tracing preview:** `--under ref.png@x,y[,w]` writes `NAME.under.png` beside each PNG: the
  picture's marks in red over the reference in grey, so a line that misses shows as red beside
  grey. It also writes `NAME.diff.png` (red where the picture is darker than the reference, blue
  where lighter), and reports the areas off most in tone and the line parts lying farthest from
  the reference's lines: how many units off on average, and where the worst stretch is. Line
  parts on the reference's lines but carrying far more or less graphite across them than its
  lines do are named too, with the ratio ("jaw 2.2x"), since line weight is most of the tone
  difference in a pencil copy. Read from the pixels alone, so it works however the picture was
  drawn, it also lists stretches of reference line with nothing drawn within 3 units ("missed")
  and clear lines of the picture with no reference line within 3 units ("extra"), each from where
  to where, longest first: a collar edge left out, or a shape the reference does not have. The
  picture itself never includes the reference. `--zoom x,y,w[,h]` writes `NAME.zoom.png`, that window enlarged. With `--under` it
  shows three panels side by side: the reference, the picture and both together.
- **Pencil streaks:** `fill(..., pattern="streak", angle=)` fills a shape with graphite dragged
  along a direction, with the paper showing between the streaks. Fade it with a gradient for
  pencil hair. Where the outline cuts across the streaks they end raggedly, each up to `fray=`
  units short of it (default 4 x scale), as hair tips do.
- **Smudged pencil:** `fill(..., pattern="smudge", angle=)` fills with graphite rubbed in with a
  finger or a stump: a soft continuous tone with the paper's grain and faint strands along the
  direction, and no separate lines. This is how pencil hair, skin and cloth are often shaded;
  strand lines go over it. It takes the same options as `streak`, and its ends fray in soft tongues.
- **Scan:** `plume scan ref.png@x,y[,w] [--rows a..b/step] [--cols a,b]` lists where the reference's
  lines cross each row and column, in canvas units, with the reference placed as `--under` places
  it. An agent copying a picture draws through measured points instead of guessed ones.
  `--follow x,y` traces the one line through a point the agent picks, both ways and straight on
  through crossings, and prints its points every 12 units, ready for `curve()`. It stops where
  that line ends, turns a sharp corner, forks or runs into another line (the stem of a T), and
  says which; where one line clearly goes on it keeps going past lines that branch off or end on
  it, and names where they meet it, so the agent can cut there where one object ends and the next
  begins (hair, neck and collar) without losing long lines such as a lock's edge.
- **Feather:** `| feather(r)` fades a fill or a hatch out over `r` units inside its outline, so a
  patch of shading has no hard edge. Unlike `blur()`, the texture inside stays sharp and nothing
  spreads past the outline.
- **Corners and tapers:** a point written `(x, y, "corner")` in `curve()` or `spline()` stays
  sharp while the rest stays smooth. `line()` and `curve()` take `taper=`.
- **Pixel art:** `render(pixel=true|N, palette=, dither=)` renders on a grid of art pixels with
  hard edges, snaps colours to a palette (`"pico8"`, `"gameboy"`, `"db16"`, any `palette()` name, a
  list, or a count chosen by median cut over every frame) and scales up in whole blocks. It works
  for PNG, GIF, APNG, numbered frames and sprite sheets. SVG output is the grid as crisp squares,
  one path per colour. Shadows and blur get hard edges, and glows become two flat rings. A new
  warning names parts too small or thin to show at the art-pixel size, and the report gives the
  grid, block and palette size.
- **Limits:** hatching, copies of pencil parts and pencil paths are capped at 50,000 strokes. Pixel
  output has the same 16384-pixel limit as other output. All of these fail with an error that says
  what to change.
- **Examples:** `pencil.plume` (pencil studies), `pixel_hero.plume` (the hero sheet as pixel art)
  and `pixel_potion.plume` (a 32 x 32 icon).
- **Tests:** 11 more regression scripts (72 in all), and tests for pencil and hatch rendering, pixel
  edges, palettes, sheets, GIF and SVG.
- **Fixed:** small blurs. `blur(r)` under about 1.5, and soft edges as small (`feather(2)`, small
  shadows and glows), did nothing or less than asked: three box passes of whole pixels rounded to
  none. They now use a true Gaussian kernel.

## 0.1.0 (2026-12-21)

First release: a 2D illustration engine for AI agents. One static binary built from Rust's
standard library alone.

- **Language:** parts and pipes (`name = shape(...) | op(...)`), `def`, comprehensions,
  conditionals, lists, seeded random and noise, 14 palettes. Errors give the line, the column and
  a did-you-mean. `plume spec` is the whole language in about a screen.
- **Shapes:** rect, circle, ellipse, ngon, star, ring, pie, arc, blob, heart, drop, poly, SVG
  path data, lines and smooth curves, text (a built-in font that looks the same everywhere, system
  fonts or any `.ttf`, with kerning and wrapping) and PNG images.
- **Geometry:** exact booleans on a snap-rounded integer grid (add, cut, intersect, xor), strokes
  and offsets, round corners, warps (wobble, wave, bend, taper, twist), copies (around, array,
  grid, mirror) and placement (anchor, align, on).
- **Look:** colours, linear, radial and conic gradients (sRGB or OKLab), 14 procedural patterns,
  strokes with dashes, shadows, glows, inner shadows, bevels, blur, grain, opacity and 9 blend
  modes. 2D lights (point, spot, sun) with soft shadows from `cast()` parts.
- **Checks:** every part's area, box, pieces, holes, visible share, off-canvas share and text
  contrast; warnings for hidden parts, parts off the canvas, hairline gaps, unreadable text, cuts
  that remove nothing and more. A seam covered by a later part or closed by outlines is not
  reported.
- **Output:** PNG, SVG, GIF and APNG, numbered frames, and sprite sheets: `render(sheet=true,
  anims=[...])` writes one transparent PNG plus TexturePacker/Aseprite JSON (frames, durations,
  tags, grid).
- **Agents:** `--json` reports, `--ascii` text pictures, `--preview`, batches with `--set` and
  `--variant`, an MCP server (`plume mcp`: spec, eval, render) and an agent skill.
- **Tests:** unit tests, 61 regression scripts with `# check:` lines, sprite-sheet tests, and a fuzz
  suite (boolean identities on random shapes; 1,500 mutated scripts that must never crash).
- **Benchmark:** 20 pictures against hand-written SVG in Chrome and in Inkscape, p5.js and Manim,
  plus 8 planted mistakes ([bench/](bench)), and an agent test: Claude drawing ten everyday
  pictures with Plume and with hand-written SVG, judged blind ([bench/agents/](bench/agents)).
