# Changelog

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
