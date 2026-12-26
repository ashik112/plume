//! `plume spec`: the language on one screen, with topics for the rest.

pub const TOPICS: [&str; 7] = ["look", "pencil", "scene", "anim", "more", "cli", "all"];

pub fn topic(t: &str) -> Option<&'static str> {
    if t.is_empty() {
        let end = SPEC.find("\n@").map(|i| i + 1).unwrap_or(SPEC.len());
        return Some(&SPEC[..end]);
    }
    if t == "all" {
        return Some(SPEC);
    }
    let key = format!("\n@{}\n", t);
    let start = SPEC.find(&key)? + key.len();
    let end = SPEC[start..].find("\n@").map(|i| start + i + 1).unwrap_or(SPEC.len());
    Some(&SPEC[start..end])
}

pub const SPEC: &str = r##"Plume: 2D pictures from a script. Canvas units (pixels at scale 1), x right, y DOWN, origin top-left, degrees clockwise from 3 o'clock, # comments. More: plume spec look|pencil|scene|anim|more|cli|all
name = shape(...) | op(...) | ...  (a line starting with | continues; _name: a helper, not drawn; parts draw in script order, later on top)
 x = 5; def f(a, b=a*2) = expr; [e for i in range(n) if c]; a if c else b; points (x, y); W, H: the canvas size
 + - * / // % ** sqrt sin cos tan (radians) atan2 abs floor ceil round min max len sum range linspace zip str int clamp lerp ease rand(i,seed=) noise(x,y) polar(r,deg,c=) radians degrees pi
Args go by position or name. Shapes are centred on (0, 0); all take at=(x,y)|[points] (a copy at each), anchor=top_left|top|top_right|left|right|bottom_left|bottom|bottom_right, rot=deg
 rect(w,h=w,r=radius|[tl,tr,br,bl]) square(s) circle(r) ellipse(rx,ry) ngon(n,r) star(n,r,ri=0.45*r) ring(r,ri) pie(r,start,end) arc(r,start,end,w=4) (pie, arc: at= is the circle's centre)
 poly([(x,y),...]) path("M10 10 C 20 0, 40 0, 50 10 Z") (SVG path data; both kept where written) line(pts,w=2,dash=[8,4],taper=) curve(pts,w=2) (smooth through pts; to follow a line, a point every 10-20 units; (x,y,"corner") stays sharp)
 blob(r,n=7,wobble=0.25,seed=0) heart(size) drop(r,h) text("Hi",size=40,font="plume"|"sans"|"serif"|"mono"|"f.ttf",width=wrap) image("f.png",w=)
Ops: add(b,at=) cut(b,at=) intersect(b) xor(b) (or a+b a-b a*b) move(dx,dy) place(x,y,anchor=) align(left=|right=|cx=, top=|bottom=|cy=) on(base)
 rot(deg) scale(s|sx,sy) skew(ax,ay) flip(x|y): about the part's centre (origin=(x,y) for another point); mirror(x|y,at=0) reflects and adds
 array(n,dx,dy) grid(nx,ny,dx,dy) around(n,center=(0,0)) offset(d) round(r) outline(w) smooth() wobble(amp) wave(amp,len) bend(deg) taper(f) twist(deg) hull() backing(color,w=1)
 More: spline bezier resample polar shift text warps queries lists (more); canvas light pixel art (scene); frames sprite sheets (anim); --under scan (cli)
Look: fill(colour|gradient,pattern=) stroke(colour,w=2,dash=,align=inside|center|outside) opacity(a) blend("multiply") z(n) (more: look)
 shadow(dx=4,dy=6,blur=10,color=) glow(blur,color) inner(dy=3,blur=6) blur(r) feather(r) bevel(w) grain(a). Colours: "#rrggbb", CSS names, (r,g,b) from 0 to 1, rgb(255,99,71), hsl(h,s,l)
 linear(c1,c2,...,angle=90) radial(c1,c2,center=(0.5,0.5)) conic(...): gradient positions are fractions of the part's box; palette("sunset") gives 5 colours
Pencil: | pencil() redraws a line as graphite; fill(..., pattern="smudge") rubbed-in graphite, a soft tone with no lines (smeared shading, as hair usually is);
 | hatch() rows of strokes; fill(..., pattern="streak") graphite dragged in visible lines (more: pencil)
Scene: canvas(w,h,bg=) light(at=,color=,power=,radius=) ambient(level) render(scale=,frames=,fps=,pixel=true,palette=) (more: scene, anim)
Check: plume eval --json f.plume (per part: area, bbox; pieces if not 1; holes; visible if partly hidden; outside if off the canvas; text contrast; warnings)
 Look: --preview --out f.png (400 px) or --ascii (a text picture). Final: --out f.png|.svg|.gif|.apng|.mp4. Copying a picture: --under ref.png@x,y (more: cli)
Pitfalls: shapes are centred: circle(20, at=(100,100)) is centred there; rect(200, 80, anchor="top_left", at=(10,10)) puts its corner there.
 y grows DOWN: "above" means smaller y. Stand a part on another with | on(base) or | align(bottom=top(base)). Later parts cover earlier ones: background first.
 rot and scale turn about the part's centre, but around() turns about (0,0): build at the origin, then move.
 A part used only to cut or to build another must be named _name, or it is drawn too. A part has one fill: keep differently coloured pieces as separate parts.
Example (a sticker):
 canvas(400, 400, bg="#f4efe6")
 _c = (200, 200)
 badge = star(12, 150, 128, at=_c) | round(6) | fill(linear("#ffb347", "#ff6f3c")) | shadow(dy=8, blur=18)
 rim = circle(108, at=_c) | fill("none") | stroke("white", w=6, dash=[2, 10])
 label = text("FRESH", size=64, weight=0.14, at=_c) | fill("white")

@look
fill(paint, pattern=, color2=, scale=20, angle=0, seed=0, amount=1, opacity=): paint is a colour or a gradient; fill("none") leaves only the stroke
 linear(c1, c2, ..., angle=90 (0: left to right, 90: top to bottom), from=(x,y), to=(x,y), space=srgb|oklab, units=box|canvas)
 radial(c1, c2, ..., center=(0.5,0.5), r=0.5) conic(c1, ..., center=, angle=-90). A stop is a colour or (position, colour); box units are fractions 0..1 of the part's box
 pattern=noise|grain|stripes|checker|dots|hatch|cross|waves|wood|marble|cells|paper|brick|scales mixes the paint with color2 (default a lighter or darker shade); scale= feature size, angle= turns it; streak, smudge (pencil)
 mix(a,b,t=0.5) lighten(c,0.1) darken(c,0.1) saturate(c,x) hue(c,deg) alpha(c,a) gray(level)
 palette(name): sunset ocean forest pastel neon earth candy retro nordic autumn midnight mono spring desert (5 colours, dark to light or in harmony order)
stroke(paint="#222", w=2, join=round|miter|bevel, cap=round|butt|square, dash=[on,off,...], align=center|inside|outside); stroke("none") removes it
shadow(dx=4, dy=6, blur=10, color=(0,0,0,0.35), spread=0, opacity=): up to 4, under the part (a see-through image's: under what shows of it). glow(blur=12, color=the fill, spread=0)
inner(dx=0, dy=3, blur=6, color=): a shadow inside the fill. bevel(w=6, depth=1, angle=-135): a rounded raised rim lit from angle (or from the brightest light)
blur(r) softens the whole part; feather(r) fades a fill or hatch out over r units inside its outline (texture stays sharp); grain(0.1) speckles it; opacity(a)
blend(normal|multiply|screen|overlay|darken|lighten|add|soft_light|difference); z(n): drawing order (default 0, higher on top, equal z keeps script order)
 add keeps the first part's look. text(...) is a part: fill, stroke and shadow it like any other

@pencil
pencil(w=, taper=(start,end), wobble=, tone=0.85, grain=0.5, passes=1, seed=): redraws a line, curve or "plume"-font text along its centreline (any other part round its outline)
 as graphite that swells, tapers to points and catches the paper's tooth; by default each end thins over at most 6 widths and a closed outline keeps its weight
 taper=(0, 1): a lash or hair flick; wobble= roughens the course; passes=2 goes over it twice
fill(alpha("#333", a), pattern="smudge", angle=, scale=3, fray=12): graphite rubbed in with a finger: a soft continuous tone with the paper's grain and faint strands along angle=,
 no separate lines (hair, skin, cloth); pencil the strand lines over it. A gradient paint fades it. Covers about 57%: alpha("#333", 0.5) greys white paper about 23%
fill(alpha("#333", a), pattern="streak", angle=, scale=3, fray=12): graphite dragged along angle= (90: downward) in visible lines, paper between; about 45%: alpha 0.5 greys about 18%
 fray= (both): where the outline cuts across the strokes they stop raggedly, each up to fray= units short (default 4 x scale; 0: a clean cut), as hair tips do
hatch(angle=45, tone=0.5, fade=90, cross=false|deg, w=1, gap=, len=, grain=0.5, fray=6, seed=0): rows of strokes clipped to the part; tone 0..1 (on white 0.3 greys about 7%,
 0.5 about 15%, 1 about 43%; light tones use lighter strokes kept close); tone=(a, b) fades toward fade= degrees (90: top to bottom); cross= adds a layer; hatch again for another
 each row stops up to fray= units short of the outline (0: flush). hatch(along=[(x,y), ...]): the strokes follow this line, bending with it (a lock of hair)
feather(r) fades any shading out over r units inside its outline. Graphite is grey unless the part has its own fill. SVG output embeds pencil parts as pictures

@scene
canvas(w=800, h=600, bg=paint, scale=1): the drawing space in canvas units; scale= pixels per unit in the output; W and H hold the size
background(paint): the same as bg=. With no background the picture is white (render(transparent=true) leaves it clear)
light(kind=point|spot|sun, at=(x,y)|[points], color=, power=1, radius=250 (where it fades to half), size=12 (bigger: softer shadows; a sun's size is degrees), halo=0 (a visible glow), shadow=0.8 (how dark shadows get), fade=radius (shadows fade out over this distance behind their caster; 0: never), dir=deg (spot, sun), angle=50 (spot cone))
 With any light the whole picture is lit: ambient(level=0.25, color=) is the light everywhere; | cast() makes a part cast shadows; | unlit() keeps a part at full colour (lamps, screens, neon)
render(scale=, frames=1, fps=24, vignette=0..1, grain=0..1, transparent=false, seed=, threads=, sheet=false|columns, anims=[("idle", 4), ("walk", 8, 12)], pixel=, palette=, dither=false, audio="f.mp3", fade=0)
Pixel art: render(pixel=true) draws one art pixel per canvas unit (pixel=N: N units each) with hard edges (a pixel is in a shape if half covered), scaled up by scale= in whole
 blocks. palette="pico8"|"gameboy"|"db16"|a palette() name|["#hex", ...]|N (N colours chosen from the picture) snaps every colour to it; dither=true mixes neighbours
 Works for PNG, GIF, APNG, numbered frames and sprite sheets; SVG is the grid as squares (crispEdges). Shadows become flat shapes, glows two flat rings, blur a grown shape;
 translucent paint stays translucent. Draw on the grid: strokes at least one art pixel wide; a warning names parts too small or thin to show
 An outline round a whole sprite: hero = [body, head, sword] | backing("#1d1a2f") adds one part under them all, one pixel out (w=2: two),
 taking the pixels beside the shape, not across its corners; it comes first in the list (hero_0). Outside pixel art it is the shapes grown by w

@anim
render(frames=48, fps=24) reruns the script for each frame with t (seconds), frame (0..frames-1), frames and fps set (a still has t=0)
 e.g. | rot(360 * t), | move(0, 20 * sin(2 * pi * t)), | opacity(ease(t)), at=(lerp(50, 350, frame / (frames - 1)), 200)
 --out f.gif loops (256 colours); f.apng full colour; f.png writes f_0000.png f_0001.png ...; f.svg one SVG per frame
Video: --out f.mp4 (H.264) needs the ffmpeg program: on the PATH, or PLUME_FFMPEG=its path; the error says how to install it, and nothing else in Plume needs it
 Scenes: render(fps=30, fade=0.5, anims=[("intro", 60), ("rain", 90), ("end", 75)]): each is a scene with its own length; branch on anim, t starts at 0 in each;
 fade= seconds each scene dissolves in over the last picture of the one before (0: a cut). Sound: render(audio="f.mp3") or --audio f.mp3; the picture sets the length
 Warnings from every frame: a part that jumps between two frames, text gone before it can be read, text hard to read in mid-scene. Give text 0.5 s plus 0.25 s a word
 each frame is a full render: try --preview --frames 4 first
Sprites: render(sheet=true) writes --out f.png as one sprite sheet plus f.json (TexturePacker/Aseprite JSON hash: frames with x, y, w, h and duration,
 meta.frameTags, PixiJS animations, meta.grid with columns, rows and cell size); with no background the sheet is transparent. sheet=N: N columns
 anims=[("idle", 4), ("walk", 8, 12)]: named animations in turn (frames name, count, optional fps); each starts a new sheet row. Inside one,
 anim is its name and frame, frames, fps and t count within it: e.g. _step = sin(2 * pi * frame / frames) if anim == "walk" else 0
 Frames are named <anim>_<k> (<file stem>_<k> without anims). A game sprite: canvas(64, 64), render(scale=2, sheet=true, anims=...), draw it centred
 Every frame of a sheet is checked: a warning names parts the frame edge cuts (a raised sword) and the frames where it does

@more
Curves: spline(pts,n=8,closed=false) passes through pts (a point (x,y,"corner") stays sharp, as in curve()); bezier(pts,segs=24) one Bézier through control points; resample(pts,n=24) even spacing; arc_pts(r,start,end,n=16,c=) circle_pts(n,r,c=,start=-90)
Points: polar(r,deg,c=(0,0)) dist(a,b) angle(a,b) mid(a,b,t=0.5) shift(p|pts,dx,dy) rotate(p|pts,deg,c=). Lists are not vectors: write (p[0] + dx, p[1] + dy)
Text: text(s, size=40, font="plume", weight=0.1, align=center|left|right, width= (wraps at spaces), tracking=0, line_height=1.2, anchor=, at=, rot=); "\n" breaks lines
 font: "plume" (built in, the same on every machine; weight= is its stroke in em), "sans" "serif" "mono" "sans-bold" (system fonts), or a .ttf path (weight= thickens it)
 text is centred on its layout box (cap height to descender), so lines with and without descenders line up
Warps: wobble(amp=2, scale=30, seed=0) hand-drawn edges; wave(amp, len, axis=y, phase=0); bend(deg, axis=x); taper(factor, axis=y); twist(deg); smooth(passes=2) rounds corners
 round(r, corners=all|convex|concave); offset(d, join=round|miter|bevel): grow or shrink; outline(w, align=center|inside|outside): the ring along the edge
Copies: around(n, center=(0,0), angle=360) for petals, rays and teeth; array(n, dx, dy); grid(nx, ny, dx, dy); at=[points] on any shape; union([parts]) one part from a list
Queries: area(p) bbox(p) center(p) width(p) height(p) left(p) right(p) top(p) bottom(p) pieces(p) holes(p) gap(a,b) contains(p,(x,y)); print(...) writes to "log"
Lists: a list of parts assigned to a name draws as name_0, name_1, ...; | op on a list applies to each, lists inside it too ([top, legs] | move(10, 0)); enumerate reversed sorted any all; slices as in Python: xs[:8] xs[-3:] xs[::2] xs[::-1]; no dicts

@cli
plume eval [--json|--full] [--out f.png|.svg|.gif|.apng|.mp4]... [--audio f.mp3] [--preview] [--ascii[=COLS]] [--scale S] [--frames N] [--fps F] [--sheet] [--set name=value]... [--under ref.png[@x,y[,w]]] [--zoom x,y,w[,h]] [script|-]
plume eval [options] --out-dir DIR [--ext png|svg|gif|apng|mp4]... [--variant "a=1;b=2"]... a.plume b.plume ...   plume render --out f.png script   plume scan ref.png@x,y   plume spec [topic]   plume mcp   plume version
 --json: {"ok","elapsed_ms","canvas","parts":{name:{area,bbox_min,bbox_max}}} to 4 digits; a part adds pieces if not 1, holes if any, visible (0..1) if partly hidden,
  outside (0..1) if partly off the canvas, text and contrast for text; then lights, warnings, log, written. Error: {"ok":false,"error":"line L col C: ..."}
 --full: every field, exact (verts, perimeter, fill, eval_ms). --preview: 400 px on the long side. --ascii: a text picture, one letter per part, top part wins
 --set w=2 (or "w=2;c=\"red\""): the value, any expression, replaces the script's first top-level w = ...; an unknown name is an error
 Batch: several scripts, --out-dir, --ext or --variant run each script (and each variant, on top of --set) in one process, writing DIR/<stem>.<ext>
  (DIR/<stem>_<k>.<ext> for variant k; --ext defaults to png) and one JSON line each with "script" (and "set") first. A failing one does not stop the rest; any failure exits 1
Copying a picture: --under ref.png@x,y,w places the reference's top-left at canvas (x, y), w units wide (default 1 unit per pixel); never part of the picture. Each --out NAME.png
 also writes NAME.under.png (your marks red over the reference grey: a line that misses shows red beside grey) and NAME.diff.png (red: yours darker, blue: lighter), and an
 "under:" report (a guide, not warnings to clear): the areas off most in tone; line parts lying off the reference's lines (units, where); parts much heavier or lighter than
 its lines ("jaw 2.2x": fix w= or tone=); "missed:" reference lines with nothing of yours on them and "extra:" lines of yours with no reference line under them, (x, y)-(x, y)
 --zoom x,y,w[,h]: NAME.zoom.png, that window about 480 px on its long side (with --under: reference, picture, both); the report averages big areas, zoom to judge an eye or ear
 plume scan ref.png@x,y[,w] [--rows 100..400/10] [--cols 200,320]: the x of every reference line crossing each row and the y crossing each column, in canvas units
  ("475(10)": a line 10 wide; default every 20 units). --follow x,y (repeat it): traces the line nearest that point both ways, its points every 12 units, smoothed
  for curve(). Where one line clearly goes on it keeps going, through crossings and past lines that branch off or end on it, and names where they meet it
  ("other lines meet it on the way at (x, y)": cut the list there if your part ends there); it stops where it ends, turns a sharp corner, forks or runs into
  another line (the stem of a T), and says which ("from (x, y) where 3 lines meet"). --follow a point past a stop to trace the next line
 plume mcp: an MCP server on stdio with the tools spec, eval and render (render shows the picture)
"##;
