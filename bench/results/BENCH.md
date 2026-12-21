# Benchmark results

20 pictures, 5 runs each after a warm-up (median), on AMD Ryzen 5 3600 (6 cores), Windows 11. Method: [bench/README.md](../README.md).

| | Plume | Chrome + SVG | Inkscape | p5.js | Manim |
|---|---|---|---|---|---|
| Whole run (start, draw, save PNG) | **20.9 ms** | 1048 ms (50.2x) | 1356 ms (65.0x) | 1158 ms (55.6x) | 1400 ms (67.2x) |
| Start-up (empty picture) | **13.7 ms** | 1001 ms (73.3x) | 1396 ms (102x) | 1188 ms (87.0x) | 1350 ms (98.8x) |
| Peak memory | **6.99 MB** | 152 MB (21.7x) | 106 MB (15.1x) | 180 MB (25.7x) | 812 MB (116x) |
| Program size | **1.34 MB** | 531 MB (396x) | 636 MB (475x) | 532 MB (397x) | 510 MB (380x) |
| Script size (words and symbols) | **96.8 ** | 243  (2.51x) | 243  (2.51x) | 133  (1.37x) | 187  (1.94x) |
| Same picture as Plume (95%+ pixels) | 20 of 20 | 19 of 20 | 19 of 20 | 20 of 20 | 20 of 20 |
| Planted mistakes reported | 8 of 8 | 1 of 8 | 1 of 8 | 1 of 8 | 1 of 8 |

Times, memory and script size are geometric means over the pictures. The ratio is to Plume (above 1: Plume is ahead).

## Per picture

Whole run in ms, then script size, then match with Plume's picture.

| picture | Plume | Chrome + SVG | Inkscape | p5.js | Manim |
|---|---|---|---|---|---|
| 01_badge | 25.6 ms · 91 · 100% | 1049 ms · 162 · 100% | 1362 ms · 162 · 100% | 1193 ms · 183 · 100% | 1398 ms · 177 · 100% |
| 02_ring | 19.1 ms · 66 · 100% | 1215 ms · 132 · 100% | 1343 ms · 132 · 100% | 1180 ms · 142 · 100% | 1442 ms · 142 · 100% |
| 03_moon | 19.2 ms · 98 · 100% | 1129 ms · 261 · 100% | 1357 ms · 261 · 100% | 1166 ms · 125 · 100% | 1360 ms · 197 · 100% |
| 04_card | 23.9 ms · 181 · 100% | 1063 ms · 356 · 100% | 1359 ms · 356 · 100% | 1190 ms · 173 · 100% | 1440 ms · 322 · 100% |
| 05_sky | 25.8 ms · 198 · 100% | 1052 ms · 494 · 100% | 1359 ms · 494 · 100% | 1159 ms · 239 · 100% | 1380 ms · 324 · 100% |
| 06_flower | 19.8 ms · 72 · 100% | 1043 ms · 278 · 100% | 1345 ms · 278 · 100% | 1190 ms · 109 · 100% | 1335 ms · 175 · 100% |
| 07_bolt | 21.2 ms · 101 · 100% | 1091 ms · 202 · 100% | 1373 ms · 202 · 100% | 1169 ms · 140 · 100% | 1373 ms · 202 · 100% |
| 08_gear | 17.7 ms · 74 · 100% | 971 ms · 415 · 100% | 1357 ms · 415 · 100% | 1074 ms · 116 · 100% | 1363 ms · 179 · 100% |
| 09_keyhole | 16.8 ms · 86 · 100% | 1055 ms · 189 · 100% | 1360 ms · 189 · 100% | 1158 ms · 86 · 100% | 1466 ms · 179 · 100% |
| 10_dots | 25.0 ms · 52 · 100% | 1024 ms · 159 · 100% | 1346 ms · 159 · 100% | 1181 ms · 85 · 100% | 1460 ms · 125 · 100% |
| 11_checker | 16.9 ms · 67 · 100% | 1051 ms · 164 · 100% | 1348 ms · 164 · 100% | 1181 ms · 99 · 100% | 1388 ms · 131 · 100% |
| 12_pie | 21.6 ms · 111 · 100% | 1031 ms · 161 · 100% | 1359 ms · 161 · 100% | 1204 ms · 120 · 100% | 1371 ms · 185 · 100% |
| 13_traffic | 21.2 ms · 137 · 100% | 936 ms · 198 · 100% | 1354 ms · 198 · 100% | 1147 ms · 129 · 100% | 1373 ms · 236 · 100% |
| 14_house | 22.5 ms · 195 · 100% | 1013 ms · 229 · 100% | 1360 ms · 229 · 100% | 1323 ms · 136 · 100% | 1349 ms · 261 · 100% |
| 15_bubble | 18.4 ms · 69 · 100% | 1080 ms · 131 · 100% | 1358 ms · 131 · 100% | 1181 ms · 188 · 100% | 1369 ms · 152 · 100% |
| 16_dashed | 23.7 ms · 123 · 100% | 1039 ms · 203 · 100% | 1345 ms · 203 · 100% | 1058 ms · 101 · 99% | 1374 ms · 199 · 98% |
| 17_spiral | 18.4 ms · 69 · 100% | 1055 ms · 1330 · 100% | 1362 ms · 1330 · 100% | 1072 ms · 196 · 98% | 1385 ms · 183 · 100% |
| 18_xor | 17.1 ms · 44 · 100% | 1027 ms · 112 · 100% | 1346 ms · 112 · 100% | 1143 ms · 125 · 100% | 1375 ms · 119 · 100% |
| 19_waves | 20.9 ms · 206 · 100% | 1068 ms · 847 · 100% | 1357 ms · 847 · 100% | 1117 ms · 161 · 100% | 1339 ms · 216 · 100% |
| 20_poster | 26.8 ms · 97 · 100% | 991 ms · 185 · 94% | 1374 ms · 185 · 95% | 1110 ms · 105 · 96% | 1705 ms · 183 · 96% |

## Planted mistakes

What each tool told the agent, word for word ("nothing": it drew the picture and said nothing).

**m1_off_canvas**

- Plume: `warning: part 'ball' is mostly off the canvas (89% outside, box (380, 140)..(500, 260))`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m2_hidden**

- Plume: `warning: part 'badge' is hidden (0% visible): 'card' drawn after it covers it; move it later in the script or give it z=1`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m3_gap**

- Plume: `warning: parts 'left' and 'right' almost touch (gap 0.4): a hairline of background shows between them; overlap them or move one away`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m4_contrast**

- Plume: `warning: text 'label' is hard to read: contrast 1.2:1 against what is behind it (#ffffff), under the 3.0:1 it needs; darken or lighten one`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m5_typo**

- Plume: `error: line 2 col 8: unknown function 'cirle'; did you mean 'circle'?`
- Chrome + SVG: nothing
- Inkscape: `WARNING: unknown type: svg:cirle`
- p5.js: `Uncaught (in promise) ReferenceError: cirle is not defined`
- Manim: `NameError: name 'Cirle' is not defined`

**m6_negative**

- Plume: `error: line 2 col 8: circle: r must be above 0, not -60`
- Chrome + SVG: `Error: <circle> attribute r: A negative value is not valid. ("-60")`
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m7_cut_misses**

- Plume: `warning: line 2: cut removed nothing: the cutter (440, 140)..(560, 260) misses the part (80, 80)..(320, 320)`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

**m8_text_overflow**

- Plume: `warning: text 'title' runs off the canvas (41% outside); move it in or make it smaller`
- Chrome + SVG: nothing
- Inkscape: nothing
- p5.js: nothing
- Manim: nothing

