# Agent test: results

Ten plain-words requests ([tasks.md](tasks.md)), each given to a fresh Claude agent (Opus 5.5) twice: once with Plume (`plume spec`, the skill and the CLI), once with hand-written SVG rendered by headless Chrome. Both could render and look at their picture as often as they liked. A separate judge agent, given each pair in shuffled order without knowing which tool made which ([judge_key.csv](judge_key.csv)), measured every checklist item on the pixels and scored each picture 1 to 10 ([judge/scores.json](judge/scores.json)). One run per request, so single results carry luck.

![Each request with Plume and with hand-written SVG](side_by_side.png)

| Request | Checklist: Plume | Checklist: SVG | Score: Plume | Score: SVG | Judge prefers | Tokens: Plume | Tokens: SVG | Tool calls: Plume | Tool calls: SVG | Seconds: Plume | Seconds: SVG |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 01_icon | 5/5 | 5/5 | 9 | 9 | tie | 53552 | 41676 | 16 | 7 | 74 | 51 |
| 02_sale | 5/5 | 5/5 | 9 | 8 | Plume | 47563 | 39309 | 13 | 4 | 41 | 26 |
| 03_bars | 6/6 | 6/6 | 9 | 9 | tie | 55884 | 43884 | 10 | 5 | 48 | 33 |
| 04_card | 6/6 | 6/6 | 8 | 8 | tie | 52770 | 38935 | 19 | 4 | 53 | 23 |
| 05_weather | 5/5 | 5/5 | 8 | 9 | SVG | 54149 | 41334 | 13 | 4 | 73 | 48 |
| 06_pizza | 5/5 | 5/5 | 8 | 8 | tie | 53096 | 41866 | 10 | 4 | 62 | 51 |
| 07_stop | 5/5 | 5/5 | 9 | 9 | tie | 51122 | 40179 | 13 | 6 | 42 | 37 |
| 08_landscape | 5/5 | 5/5 | 8 | 8 | tie | 57970 | 42996 | 20 | 7 | 98 | 59 |
| 09_donut | 5/5 | 5/5 | 9 | 9 | tie | 53240 | 45500 | 9 | 7 | 38 | 44 |
| 10_lock | 5/5 | 5/5 | 9 | 9 | tie | 51999 | 40256 | 7 | 4 | 65 | 38 |
| **Total / mean** | **52/52** | **52/52** | **86** | **86** | 1 Plume, 1 SVG, 8 ties | 53134 | 41594 | 13 | 5.2 | 59 | 41 |

## What it shows

- **Quality: a tie.** Every picture met every checklist item on both sides, and the judge's scores add up the same. A capable agent that can look at its picture makes simple pictures as well in SVG as in Plume.
- **Cost: Plume took more.** Plume agents used about 28% more tokens, 2.5 times the tool calls and about 46% more time, mostly learning a language they had never seen (`plume spec`) and checking with `eval`. SVG needs no learning: agents already know it.
- **Not tested here:** agents that cannot see images, larger pictures with many parts, and later edits, where Plume's numbers and warnings are meant to matter most. The planted-mistake benchmark ([../results/BENCH.md](../results/BENCH.md)) covers what each tool reports when a mistake is made.
