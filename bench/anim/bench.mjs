// The same 48-frame scenes as numbered PNGs: Plume, and SVG in one headless Chrome kept open for all frames.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const dir = path.dirname(fileURLToPath(import.meta.url)).replaceAll("\\", "/");
const tasks = `${dir}/../tasks`;
const chromeExe = process.env.CHROME ?? "C:/Program Files/Google/Chrome/Application/chrome.exe";
const N = 48, RUNS = 5;
const env = { ...process.env, PLUME_NO_UPDATE_CHECK: "1" };
const median = a => [...a].sort((x, y) => x - y)[a.length >> 1];

const scenes = {
  flower: { svg: "06_flower.svg", set: `u=>document.querySelector("svg>g").setAttribute("transform","translate(200 200) rotate("+360*u+")")` },
  gear: { svg: "08_gear.svg", set: `u=>document.querySelector("svg>g").setAttribute("transform","rotate("+360*u+" 200 200)")` },
  sky: { svg: "05_sky.svg", set: `u=>document.querySelector("svg>circle").setAttribute("cy",250-80*Math.sin(2*Math.PI*u))` },
};

function plume(name, ext) {
  const out = `${dir}/out/plume/${name}`;
  fs.mkdirSync(out, { recursive: true });
  const t = performance.now();
  const r = spawnSync(process.env.PLUME ?? "plume", ["eval", "--out", `${out}/${name}.${ext}`, `${dir}/${name}.plume`], { env, encoding: "utf8" });
  const ms = performance.now() - t;
  if (r.status !== 0) throw new Error(r.stdout + r.stderr);
  return ms;
}

async function chrome(name) {
  const out = `${dir}/out/chrome/${name}`;
  fs.mkdirSync(out, { recursive: true });
  const prof = fs.mkdtempSync(`${dir}/out/prof-`);
  const html = `${dir}/out/${name}.html`;
  fs.writeFileSync(html, `<!doctype html><style>body{margin:0}svg{display:block}</style>${fs.readFileSync(`${tasks}/${scenes[name].svg}`, "utf8")}<script>window.setU=${scenes[name].set}</script>`);
  const t = performance.now();
  const p = spawn(chromeExe, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${prof}`, "--no-first-run", "--window-size=400,400", "--force-device-scale-factor=1", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  const url = await new Promise((ok, bad) => { let s = ""; p.stderr.on("data", d => { s += d; const m = s.match(/ws:\/\/[^\s]+/); if (m) ok(m[0]); }); setTimeout(() => bad(new Error("chrome start: " + s)), 20000).unref(); });
  const port = new URL(url).port;
  const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(x => x.type === "page");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise(ok => ws.onopen = ok);
  let id = 0; const wait = new Map(); let loaded; const load = new Promise(ok => loaded = ok);
  ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id) { wait.get(m.id)(m.result ?? m); wait.delete(m.id); } else if (m.method === "Page.loadEventFired") loaded(); };
  const send = (method, params = {}) => new Promise(ok => { wait.set(++id, ok); ws.send(JSON.stringify({ id, method, params })); });
  await send("Page.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: 400, height: 400, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url: "file:///" + html });
  await load;
  for (let i = 0; i < N; i++) {
    await send("Runtime.evaluate", { expression: `setU(${i / N})` });
    const r = await send("Page.captureScreenshot", { format: "png", optimizeForSpeed: true });
    fs.writeFileSync(`${out}/${name}_${String(i).padStart(4, "0")}.png`, Buffer.from(r.data, "base64"));
  }
  const ms = performance.now() - t;
  const gone = new Promise(ok => p.on("exit", ok));
  const bws = new WebSocket(url); await new Promise(ok => bws.onopen = ok);
  bws.send(JSON.stringify({ id: 1, method: "Browser.close" }));
  await gone;
  try { fs.rmSync(prof, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch {}
  return ms;
}

const res = {};
for (const name of Object.keys(scenes)) {
  plume(name, "png"); await chrome(name); // warm-up
  const p = [], g = [], c = [];
  for (let i = 0; i < RUNS; i++) { p.push(plume(name, "png")); g.push(plume(name, "gif")); c.push(await chrome(name)); }
  res[name] = { plume_png: median(p), plume_gif: median(g), chrome_png: median(c), p, g, c };
  console.log(`${name}: Plume 48 PNGs ${median(p).toFixed(0)} ms, Plume GIF ${median(g).toFixed(0)} ms, Chrome 48 PNGs ${median(c).toFixed(0)} ms, ratio ${(median(c) / median(p)).toFixed(1)}x`);
}
const gm = k => Math.exp(Object.values(res).reduce((s, r) => s + Math.log(r[k]), 0) / Object.keys(res).length);
console.log(`geomean: Plume PNG ${gm("plume_png").toFixed(0)}, GIF ${gm("plume_gif").toFixed(0)}, Chrome ${gm("chrome_png").toFixed(0)}, ratio ${(gm("chrome_png") / gm("plume_png")).toFixed(1)}x`);
fs.writeFileSync(`${dir}/results.json`, JSON.stringify(res, null, 1));
