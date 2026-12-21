// Pencil-style anime portrait (p5.js 2.x, global mode)
// All geometry is written in the reference photo's pixel space (paper spans x 316..980)
// and mapped onto the 640 x 720 canvas.
const SX = 640 / 664, OX = 316;

function setup() {
  createCanvas(640, 720);
  pixelDensity(1);
  randomSeed(11);
  noiseSeed(11);
  background(250);
  strokeCap(ROUND);
  push();
  scale(SX, 1);
  translate(-OX, 0);
  drawHairShading();
  drawNeckShading();
  drawHairLines();
  drawFace();
  drawEyes();
  drawCollar();
  pop();
  grain();
  noLoop();
}

// ---------- helpers ----------
function cr(p0, p1, p2, p3, t) {
  const t2 = t * t, t3 = t2 * t;
  const f = (a, b, c, d) => 0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3);
  return [f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])];
}

function spl(pts, closed = false, step = 1.5) {
  const out = [], n = pts.length;
  const P = i => closed ? pts[(i + n) % n] : pts[constrain(i, 0, n - 1)];
  const segs = closed ? n : n - 1;
  for (let i = 0; i < segs; i++) {
    const p1 = P(i), p2 = P(i + 1);
    const steps = max(2, ceil(dist(p1[0], p1[1], p2[0], p2[1]) / step));
    for (let s = 0; s < steps; s++) out.push(cr(P(i - 1), p1, p2, P(i + 2), s / steps));
  }
  if (!closed) out.push(pts[n - 1]);
  return out;
}

function normals(sp) {
  const ns = [];
  for (let i = 0; i < sp.length; i++) {
    const a = sp[max(0, i - 1)], b = sp[min(sp.length - 1, i + 1)];
    let tx = b[0] - a[0], ty = b[1] - a[1];
    const L = sqrt(tx * tx + ty * ty) || 1;
    ns.push([-ty / L, tx / L]);
  }
  return ns;
}

function taperK(t, t0, t1) {
  let k = 1;
  if (t0 > 0 && t < t0) k = t / t0;
  if (t1 > 0 && t > 1 - t1) k = min(k, (1 - t) / t1);
  return 0.12 + 0.88 * sqrt(max(0, k));
}

// graphite line through points
function pen(pts, o = {}) {
  const w = (o.w ?? 1.5) * 1.18, g = (o.g ?? 55) - 8, a = o.a ?? 210;
  const t0 = o.t0 ?? 0.12, t1 = o.t1 ?? 0.12, passes = o.passes ?? 3, jit = o.jit ?? 0.35;
  const sp = spl(pts);
  const ns = normals(sp);
  const N = sp.length;
  const wob = o.wob ?? 0.9;
  const wseed = random(1000);
  // shared hand wobble for all passes + tiny per-pass drift
  const q = sp.map((p, i) => {
    const m = (noise(wseed + i * 0.025) - 0.5) * 2 * wob;
    return [p[0] + ns[i][0] * m, p[1] + ns[i][1] * m];
  });
  for (let p = 0; p < passes; p++) {
    const ox = random(-jit, jit), oy = random(-jit, jit);
    const seed = random(1000);
    for (let i = 0; i < N - 1; i++) {
      const t = i / (N - 1);
      const k = o.prof ? o.prof(t) : taperK(t, t0, t1);
      const nz = noise(seed + i * 0.07);
      const ww = w * k * (0.7 + 0.6 * nz);
      if (ww < 0.08) continue;
      const dr = (noise(seed + 50 + i * 0.03) - 0.5) * 0.8;
      stroke(g, min(255, (a * (0.45 + 0.7 * nz)) / (passes * 0.75)));
      strokeWeight(ww);
      line(q[i][0] + ox + ns[i][0] * dr, q[i][1] + oy + ns[i][1] * dr,
           q[i + 1][0] + ox + ns[i + 1][0] * dr, q[i + 1][1] + oy + ns[i + 1][1] * dr);
    }
  }
}

// filled tapered ribbon (lash bands, brows)
function ribbon(pts, wfn, g = 25, a = 235) {
  const sp = spl(pts, false, 1);
  const ns = normals(sp);
  const N = sp.length;
  noStroke();
  fill(g, a);
  beginShape();
  for (let i = 0; i < N; i++) {
    const h = wfn(i / (N - 1)) / 2;
    vertex(sp[i][0] + ns[i][0] * h, sp[i][1] + ns[i][1] * h);
  }
  for (let i = N - 1; i >= 0; i--) {
    const h = wfn(i / (N - 1)) / 2;
    vertex(sp[i][0] - ns[i][0] * h, sp[i][1] - ns[i][1] * h);
  }
  endShape(CLOSE);
  // ragged graphite edge
  for (let p = 0; p < 2; p++) {
    for (let i = 0; i < N - 1; i += 1) {
      const h = wfn(i / (N - 1)) / 2;
      for (const s of [1, -1]) {
        stroke(g, 70);
        strokeWeight(random(0.6, 1.3));
        const j = random(-0.5, 0.5);
        line(sp[i][0] + ns[i][0] * (h * s + j), sp[i][1] + ns[i][1] * (h * s + j),
             sp[i + 1][0] + ns[i + 1][0] * (h * s + j), sp[i + 1][1] + ns[i + 1][1] * (h * s + j));
      }
    }
  }
}

function clipTo(poly, closedSpline = true) {
  const sp = closedSpline ? spl(poly, true, 2) : poly;
  const ctx = drawingContext;
  ctx.beginPath();
  ctx.moveTo(sp[0][0], sp[0][1]);
  for (let i = 1; i < sp.length; i++) ctx.lineTo(sp[i][0], sp[i][1]);
  ctx.closePath();
  ctx.clip();
  return sp;
}

function bbox(sp) {
  let x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
  for (const p of sp) { x0 = min(x0, p[0]); y0 = min(y0, p[1]); x1 = max(x1, p[0]); y1 = max(y1, p[1]); }
  return [x0, y0, x1, y1];
}

// hatch/shade a region with short strokes. o.d(x,y) -> 0..1 darkness, o.ang angle or fn
function shade(poly, o) {
  push();
  const sp = clipTo(poly, o.smooth ?? true);
  const [x0, y0, x1, y1] = bbox(sp);
  const n = o.n ?? 2000, g = o.g ?? 70, a = o.a ?? 40, len = o.len ?? 18, w = o.w ?? 1.0;
  for (let i = 0; i < n; i++) {
    const x = random(x0 - 5, x1 + 5), y = random(y0 - 5, y1 + 5);
    const d = o.d ? o.d(x, y) : 1;
    if (d <= 0.01) continue;
    const ang = (typeof o.ang === 'function' ? o.ang(x, y) : o.ang) + random(-(o.ja ?? 0.06), o.ja ?? 0.06);
    const L = len * random(0.5, 1.3);
    stroke(g, a * d * random(0.55, 1.1));
    strokeWeight(w * random(0.6, 1.3));
    const cx = cos(ang) * L / 2, cy = sin(ang) * L / 2;
    line(x - cx, y - cy, x + cx, y + cy);
  }
  pop();
}

// hair strands running parallel to a guide curve (offset along its normal)
function strands(pts, o) {
  const sp = spl(pts, false, 2);
  const ns = normals(sp);
  const N = sp.length;
  const n = o.n ?? 30, g = o.g ?? 80, a = o.a ?? 60, w = o.w ?? 0.9;
  for (let k = 0; k < n; k++) {
    const off = random(o.off0, o.off1);
    const s0 = floor(random(o.s0 ?? 0, o.s1 ?? 0.6) * N);
    const s1 = min(N - 1, s0 + floor(random(o.l0 ?? 0.2, o.l1 ?? 0.6) * N));
    const fade = o.fade ? o.fade(off) : 1;
    const drift = random(-0.03, 0.03);
    for (let i = s0; i < s1; i++) {
      const t = (i - s0) / max(1, s1 - s0);
      const kk = taperK(t, 0.3, 0.3);
      const of2 = off + drift * (i - s0);
      stroke(g, a * fade * kk);
      strokeWeight(w * (0.5 + 0.5 * kk));
      line(sp[i][0] + ns[i][0] * of2, sp[i][1] + ns[i][1] * of2,
           sp[i + 1][0] + ns[i + 1][0] * of2, sp[i + 1][1] + ns[i + 1][1] * of2);
    }
  }
}

function sstep(e0, e1, x) { const t = constrain((x - e0) / (e1 - e0), 0, 1); return t * t * (3 - 2 * t); }

// ---------- geometry ----------
const outerL = [[411, 445], [413, 380], [413, 320], [416, 260], [423, 210], [433, 165], [451, 115], [481, 70], [516, 37], [551, 17], [596, 7], [641, 3]];
const outerR = [[641, 3], [685, 3], [740, 15], [780, 40], [805, 65], [825, 90], [845, 130], [860, 175], [870, 210], [877, 250], [882, 300], [887, 360], [895, 435], [902, 495], [912, 530], [935, 585], [955, 635], [970, 680], [986, 694]];
const lineB = [[594, 27], [588, 27], [556, 35], [526, 60], [501, 100], [481, 150], [466, 210], [456, 260], [446, 320], [441, 360], [428, 405], [405, 455], [383, 515], [367, 570], [353, 622]];
const lockR = [[499, 315], [494, 345], [481, 378], [458, 412], [432, 447], [410, 487], [392, 527], [374, 575], [360, 605], [353, 622]];
const lineC = [[548, 128], [540, 170], [530, 222], [522, 270], [516, 315], [511, 352]];
const backC = [[498, 390], [501, 460], [506, 525], [521, 585], [536, 630]];
const dLeft = [[616, 111], [608, 135], [601, 160], [591, 187], [581, 210], [568, 232], [556, 250], [545, 267], [536, 282]];
const dRight = [[616, 111], [624, 135], [630, 160], [634, 190], [636, 225], [634, 262], [626, 290], [615, 310], [604, 322]];
const lineE = [[626, 78], [634, 100], [641, 125], [647, 160], [651, 200], [650, 240], [645, 272], [636, 292]];
const lineI = [[641, 120], [655, 145], [678, 168], [712, 197], [748, 228], [778, 258], [795, 278]];
const lineH = [[712, 115], [726, 132], [742, 155], [760, 185], [777, 220], [790, 250], [798, 280], [803, 310], [810, 340], [820, 372], [828, 420], [834, 470], [835, 505], [829, 535], [820, 560]];
const lineG = [[657, 15], [700, 25], [740, 47], [770, 85], [795, 125], [810, 165], [822, 210], [832, 250], [840, 290], [846, 330], [852, 365], [851, 410], [846, 470], [840, 510], [830, 540], [820, 560]];
const faceL = [[507, 392], [511, 414], [521, 432], [540, 448], [566, 468], [595, 488], [625, 505], [648, 518], [664, 523]];
const faceR = [[664, 523], [682, 519], [703, 508], [737, 482], [768, 452], [788, 418], [799, 388]];
const neckL = [[604, 497], [606, 530], [606, 560], [602, 588], [599, 598]];
const neckR = [[737, 483], [735, 520], [736, 555], [745, 600]];

// ---------- hair shading ----------
function drawHairShading() {
  // band along outer silhouette (left + right)
  strands(outerL, { n: 200, off0: 1, off1: 22, g: 95, a: 34, w: 1.1, s0: 0, s1: 0.85, l0: 0.06, l1: 0.25, fade: o => pow(1 - o / 24, 1.5) });
  strands(outerR, { n: 220, off0: 1, off1: 26, g: 95, a: 34, w: 1.1, s0: 0.05, s1: 0.62, l0: 0.05, l1: 0.22, fade: o => pow(1 - o / 28, 1.5) });

  // bang strand X: between line C and D-left (darker toward lower left)
  shade([[552, 110], [616, 108], [608, 135], [591, 187], [568, 232], [545, 267], [530, 288], [518, 300], [522, 270], [530, 222], [540, 170]], {
    n: 2600, g: 70, a: 45, len: 26, ang: 1.92, ja: 0.08,
    d: (x, y) => sstep(110, 280, y) * (0.35 + 0.65 * sstep(600, 525, x)) * (0.6 + 0.6 * noise(x * 0.15, y * 0.02))
  });
  // narrow strand Y between D-right and E
  shade([[616, 111], [626, 80], [641, 125], [647, 160], [651, 200], [650, 240], [645, 272], [636, 292], [615, 310], [626, 290], [634, 262], [636, 225], [634, 190], [630, 160], [624, 135]], {
    smooth: false, n: 900, g: 70, a: 50, len: 22, ang: 1.62, ja: 0.06,
    d: (x, y) => (0.35 + 0.65 * sstep(130, 260, y)) * (0.6 + 0.5 * noise(x * 0.2, y * 0.02))
  });
  // bang strand Z: between I and H (right)
  shade([[641, 120], [712, 112], [726, 132], [742, 155], [760, 185], [777, 220], [790, 250], [798, 280], [778, 258], [748, 228], [712, 197], [678, 168], [655, 145]], {
    n: 2600, g: 70, a: 45, len: 26, ang: 0.95, ja: 0.1,
    d: (x, y) => sstep(140, 270, y) * (0.3 + 0.7 * sstep(690, 790, x)) * (0.6 + 0.6 * noise(x * 0.03, y * 0.15))
  });
  // left long lock
  shade([[446, 300], [441, 360], [428, 405], [405, 455], [383, 515], [367, 570], [353, 622], [374, 575], [392, 527], [410, 487], [432, 447], [458, 412], [481, 378], [494, 345], [499, 300]], {
    smooth: true, n: 4800, g: 62, a: 46, len: 34, ang: 2.02, ja: 0.07,
    d: (x, y) => sstep(300, 400, y) * (1 - 0.55 * sstep(540, 625, y)) * (0.5 + 0.7 * noise(x * 0.12, y * 0.04))
  });
  // lock between face and long lock (light)
  shade([[499, 300], [494, 345], [481, 378], [458, 412], [470, 430], [500, 400], [510, 360], [512, 320]], {
    n: 500, g: 80, a: 30, len: 24, ang: 1.9, ja: 0.1, d: (x, y) => sstep(320, 380, y) * 0.7
  });
  // right lock J (over the ear) - darker downward, soft top
  shade([[810, 300], [848, 300], [855, 360], [851, 410], [846, 470], [840, 510], [830, 540], [820, 560], [829, 535], [835, 505], [834, 470], [828, 420], [818, 372]], {
    smooth: false, n: 2400, g: 50, a: 62, len: 28, ang: 1.62, ja: 0.06,
    d: (x, y) => sstep(300, 430, y) * (0.55 + 0.6 * noise(x * 0.2, y * 0.03))
  });
  // left back panel, dark toward the ends
  shade([[421, 470], [500, 470], [540, 500], [570, 560], [578, 600], [556, 622], [536, 632], [496, 638], [451, 648], [421, 653], [418, 600]], {
    n: 6000, g: 55, a: 50, len: 40, ang: 1.58, ja: 0.05,
    d: (x, y) => pow(sstep(500, 646, y), 1.6) * (0.45 + 0.75 * noise(x * 0.22, y * 0.008))
  });
  // right back panel
  shade([[742, 500], [790, 490], [835, 520], [870, 500], [900, 540], [925, 620], [940, 668], [890, 657], [840, 646], [790, 622], [765, 584], [742, 560]], {
    n: 6400, g: 55, a: 50, len: 40, ang: 1.5, ja: 0.06,
    d: (x, y) => pow(sstep(500, 655, y), 1.6) * (0.45 + 0.75 * noise(x * 0.22, y * 0.008))
  });
  // hair shadow at neck sides (soft)
  shade([[566, 530], [606, 530], [606, 560], [602, 592], [590, 600], [570, 600], [562, 575]], {
    n: 1200, g: 50, a: 45, len: 22, ang: 1.45, ja: 0.12, d: (x, y) => sstep(530, 575, y) * sstep(560, 590, x) * 0.9
  });
  shade([[735, 520], [750, 540], [764, 572], [772, 594], [757, 604], [745, 600], [736, 570]], {
    n: 900, g: 50, a: 45, len: 20, ang: 1.75, ja: 0.12, d: (x, y) => sstep(525, 570, y) * 0.9
  });
  // right ear lobe
  shade([[822, 350], [818, 376], [806, 392], [792, 405], [796, 385], [808, 362]], {
    smooth: false, n: 500, g: 60, a: 55, len: 12, ang: 1.0, ja: 0.25, d: (x, y) => 0.9
  });
  // hair behind the right ear / beside the cheek
  shade([[803, 300], [812, 300], [820, 360], [808, 368], [800, 340]], {
    smooth: false, n: 300, g: 70, a: 40, len: 16, ang: 1.4, ja: 0.15, d: () => 0.6
  });
  // left ear and the shadow behind it
  shade([[503, 362], [494, 374], [488, 394], [492, 410], [506, 420], [516, 424], [512, 404], [508, 380]], {
    smooth: false, n: 500, g: 70, a: 45, len: 12, ang: 1.3, ja: 0.3, d: (x, y) => 0.5 + 0.4 * sstep(395, 420, y)
  });
}

function drawNeckShading() {
  const poly = [[604, 497], [625, 506], [648, 518], [664, 523], [682, 519], [703, 508], [737, 483], [735, 520], [736, 555], [746, 604], [720, 612], [690, 614], [660, 612], [630, 606], [600, 600], [606, 560]];
  // rounded lower edge of the neck shadow
  const yb = x => 588 + 18 * sin(PI * constrain((x - 598) / 150, 0, 1));
  shade(poly, {
    smooth: false, n: 4600, g: 85, a: 27, len: 24, ang: 0.62, ja: 0.1,
    d: (x, y) => (0.25 + 0.75 * sstep(615, 735, x)) * (1 - 0.4 * sstep(540, 600, y)) * (1 - sstep(yb(x) - 8, yb(x) + 2, y)) * (0.6 + 0.5 * noise(x * 0.05, y * 0.05))
  });
  // faint graphite contour of that edge
  pen([[606, 588], [625, 598], [660, 606], [700, 605], [733, 597]], { w: 0.9, g: 120, a: 90, t0: 0.3, t1: 0.3, passes: 2 });
  // soft darker band right under the chin
  shade(poly, {
    smooth: false, n: 1500, g: 70, a: 22, len: 18, ang: 0.62, ja: 0.15,
    d: (x, y) => {
      const jy = x < 664 ? 497 + (x - 604) * 0.43 : 523 - (x - 664) * 0.55;
      return (1 - sstep(0, 28, y - jy)) * (0.4 + 0.6 * sstep(620, 720, x));
    }
  });
}

// ---------- hair lines ----------
function drawHairLines() {
  pen(outerL, { w: 2.0, g: 50, t0: 0.05, t1: 0.03 });
  pen(outerR, { w: 2.0, g: 50, t0: 0.02, t1: 0.03 });
  // faint double contour near the top-left
  pen([[440, 140], [458, 108], [486, 75], [520, 45], [556, 26], [600, 15]], { w: 1.0, g: 90, a: 120, t0: 0.3, t1: 0.3, passes: 2 });

  pen(lineB, { w: 1.8, g: 50, t0: 0.03, t1: 0.08 });
  pen(lockR, { w: 1.6, g: 55, t0: 0.15, t1: 0.08 });
  pen(lineC, { w: 1.6, g: 55, t0: 0.15, t1: 0.25 });
  pen(backC, { w: 1.5, g: 55, t0: 0.15, t1: 0.25 });
  pen(dLeft, { w: 1.8, g: 50, t0: 0.05, t1: 0.25 });
  pen(dRight, { w: 1.8, g: 45, t0: 0.05, t1: 0.15 });
  pen(lineE, { w: 2.2, g: 40, t0: 0.15, t1: 0.2 });
  pen(lineI, { w: 1.6, g: 55, t0: 0.12, t1: 0.2 });
  pen(lineH, { w: 1.9, g: 45, t0: 0.1, t1: 0.04 });
  pen(lineG, { w: 1.8, g: 50, t0: 0.1, t1: 0.04 });

  // left back panel
  pen([[418, 470], [421, 520], [421, 560], [416, 620], [406, 660]], { w: 1.5, g: 55, t0: 0.15, t1: 0.05 });
  pen([[453, 447], [455, 490], [456, 525], [462, 570], [468, 605]], { w: 1.4, g: 55, t0: 0.2, t1: 0.4 });
  pen([[477, 462], [479, 500], [481, 535], [488, 570], [496, 600]], { w: 1.4, g: 55, t0: 0.2, t1: 0.4 });
  pen([[533, 480], [537, 520], [541, 560], [551, 595]], { w: 1.4, g: 55, t0: 0.2, t1: 0.4 });
  pen([[558, 492], [565, 525], [573, 560]], { w: 1.3, g: 60, t0: 0.2, t1: 0.4 });
  pen([[406, 660], [431, 651], [451, 647], [496, 638], [536, 632], [556, 620], [575, 600], [592, 590], [601, 594]], { w: 1.7, g: 45, t0: 0.05, t1: 0.1 });
  pen([[550, 612], [544, 645], [537, 670], [531, 686]], { w: 1.4, g: 55, t0: 0.05, t1: 0.5 });

  // right side strands
  pen([[862, 370], [872, 430], [884, 495], [898, 550], [916, 605], [935, 655]], { w: 1.4, g: 55, t0: 0.2, t1: 0.2 });
  pen([[893, 505], [908, 548], [928, 600], [950, 650], [966, 680]], { w: 1.3, g: 60, t0: 0.3, t1: 0.2 });
  pen([[812, 442], [817, 470], [822, 498]], { w: 1.3, g: 60, t0: 0.3, t1: 0.4 });
  pen([[780, 462], [785, 495], [790, 525]], { w: 1.3, g: 60, t0: 0.3, t1: 0.4 });
  pen([[755, 490], [758, 510], [760, 528]], { w: 1.2, g: 60, t0: 0.3, t1: 0.4 });
  pen([[860, 500], [868, 530], [875, 560], [888, 600], [900, 640]], { w: 1.3, g: 60, t0: 0.3, t1: 0.3 });
  pen([[835, 550], [840, 575], [845, 600]], { w: 1.2, g: 60, t0: 0.3, t1: 0.4 });
  pen([[740, 555], [752, 568], [765, 582], [779, 603], [790, 620], [815, 634], [840, 644], [890, 655], [930, 664], [965, 676], [986, 690]], { w: 1.8, g: 45, t0: 0.05, t1: 0.05 });

  // ears
  pen([[503, 368], [494, 378], [490, 394], [494, 407], [506, 416], [516, 420]], { w: 1.4, g: 60, t0: 0.2, t1: 0.2 });
  pen([[499, 386], [500, 398], [506, 406]], { w: 1.0, g: 80, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[511, 428], [524, 436], [538, 442]], { w: 1.2, g: 60, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[843, 287], [853, 289], [861, 300], [862, 320], [857, 342], [852, 356]], { w: 1.5, g: 55, t0: 0.1, t1: 0.2 });
  pen([[849, 300], [854, 315], [851, 332]], { w: 1.0, g: 80, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[821, 362], [812, 376], [800, 390], [792, 405]], { w: 1.3, g: 60, t0: 0.2, t1: 0.2 });
  pen([[796, 382], [806, 376], [817, 370]], { w: 1.0, g: 80, t0: 0.3, t1: 0.3, passes: 2 });
}

// ---------- face ----------
function drawFace() {
  pen(faceL, { w: 1.7, g: 45, t0: 0.08, t1: 0.0 });
  pen(faceR, { w: 1.7, g: 45, t0: 0.0, t1: 0.1 });
  pen(neckL, { w: 1.5, g: 50, t0: 0.05, t1: 0.1 });
  pen(neckR, { w: 1.5, g: 50, t0: 0.05, t1: 0.05 });
  // nose
  pen([[655, 379], [655.5, 386], [656, 393]], { w: 1.6, g: 60, t0: 0.3, t1: 0.3 });
  // mouth
  pen([[635, 447], [647, 448.5], [660, 447.5]], { w: 1.6, g: 45, t0: 0.25, t1: 0.3 });
  pen([[677, 446], [687, 442], [697, 434]], { w: 1.6, g: 45, t0: 0.3, t1: 0.25 });
  // eyebrows
  ribbon([[536, 287], [550, 280], [566, 275], [582, 270], [596, 272]], t => 1.2 + 4.2 * sin(PI * min(1, t * 1.15)) , 35, 220);
  ribbon([[682, 254], [698, 248], [714, 246], [730, 247], [746, 251]], t => 1 + 4.5 * pow(sin(PI * (0.15 + t * 0.85)), 0.8) * (1 - 0.6 * t), 35, 220);
  // eyelid creases
  pen([[562, 310], [580, 312], [599, 320]], { w: 1.2, g: 70, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[578, 300], [594, 302], [608, 307]], { w: 1.2, g: 75, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[686, 283], [700, 280], [718, 279]], { w: 1.2, g: 70, t0: 0.3, t1: 0.3, passes: 2 });
  pen([[694, 300], [712, 291], [738, 285]], { w: 1.2, g: 75, t0: 0.3, t1: 0.3, passes: 2 });
  // blush dots
  for (const p of [[544, 372], [553, 376], [764, 338], [771, 339]]) pen([[p[0], p[1]], [p[0] + 1, p[1] + 2.5]], { w: 1.6, g: 60, t0: 0.3, t1: 0.3, passes: 2 });
}

// ---------- eyes ----------
function iris(poly, pupil, hl, topY) {
  push();
  const sp = clipTo(poly, false);
  const [x0, y0, x1, y1] = bbox(sp);
  noStroke();
  fill(190);
  rect(x0 - 2, y0 - 2, x1 - x0 + 4, y1 - y0 + 4);
  const cx0 = (x0 + x1) / 2;
  // graphite strokes radiating from the pupil, dark at top
  for (let i = 0; i < 1600; i++) {
    const x = random(x0, x1), y = random(y0, y1);
    const t = (y - topY) / (y1 - topY);
    const d = constrain(1.05 - 0.95 * t, 0.15, 1) * (0.6 + 0.6 * noise(x * 0.35, y * 0.35));
    stroke(25, 85 * d);
    strokeWeight(random(0.6, 1.3));
    const ang = HALF_PI + (x - cx0) * 0.02 + random(-0.25, 0.25);
    const L = random(3, 8);
    line(x, y, x + cos(ang) * L, y + sin(ang) * L);
  }
  // dark band right under the lid
  fill(30, 150);
  rect(x0 - 2, topY - 2, x1 - x0 + 4, 9);
  fill(30, 70);
  rect(x0 - 2, topY + 7, x1 - x0 + 4, 6);
  // lighter lower crescent
  fill(245, 75);
  ellipse(cx0 + 3, y1 - 7, (x1 - x0) * 0.62, 11);
  // pupil
  fill(20, 240);
  ellipse(pupil[0], pupil[1], pupil[2], pupil[3]);
  pop();
  // outline (sides + bottom)
  pen(poly, { w: 1.7, g: 30, t0: 0.02, t1: 0.02 });
  // highlight
  noStroke();
  fill(252);
  ellipse(hl[0], hl[1], hl[2], hl[3]);
  noFill();
  stroke(60, 160);
  strokeWeight(0.9);
  ellipse(hl[0], hl[1], hl[2], hl[3]);
}

function drawEyes() {
  // LEFT eye (viewer's left)
  iris([[547, 322], [547, 345], [548, 360], [553, 370], [562, 375], [580, 375], [591, 371], [596, 362], [597, 345], [597, 324]],
       [571, 347, 7, 18], [554, 339, 13, 19], 322);
  ribbon([[510, 339], [518, 330], [532, 322], [550, 317.5], [568, 317], [584, 320], [596, 326], [604, 335]],
         t => t < 0.1 ? 5 + 50 * t : (t < 0.65 ? 10 - 3 * t : max(1.2, 8 * (1 - t) / 0.35)), 22, 245);
  // outer lower wing + spikes
  ribbon([[511, 338], [517, 348], [523, 358], [530, 368]], t => 6 * (1 - t) + 0.8, 22, 240);
  ribbon([[516, 344], [513, 352], [512, 358]], t => 2.5 * (1 - t) + 0.3, 22, 200);
  ribbon([[514, 336], [508, 338], [503, 342]], t => 3.5 * (1 - t) + 0.4, 22, 220);
  ribbon([[523, 327], [517, 322], [512, 320]], t => 3 * (1 - t) + 0.3, 22, 220);
  ribbon([[534, 320], [530, 314], [526, 311]], t => 2.8 * (1 - t) + 0.3, 22, 215);
  ribbon([[552, 315], [553, 310], [555, 307]], t => 2.0 * (1 - t) + 0.3, 22, 190);
  ribbon([[580, 316], [584, 312], [588, 311]], t => 2.0 * (1 - t) + 0.3, 22, 190);
  ribbon([[598, 330], [604, 330], [608, 333]], t => 2.0 * (1 - t) + 0.3, 22, 200);

  // RIGHT eye
  iris([[716, 296], [716, 320], [717, 333], [721, 342], [729, 347], [752, 347], [760, 342], [764, 332], [764, 318], [764, 296]],
       [740, 317, 7, 18], [725, 311, 12, 17], 296);
  ribbon([[696, 322], [701, 311], [710, 302], [725, 296], [745, 293], [767, 292.5], [786, 295], [800, 302], [807, 310]],
         t => t < 0.2 ? 1.5 + 40 * t : 9.5 + 2 * sstep(0.7, 1, t), 22, 245);
  // outer wing
  noStroke();
  fill(22, 235);
  beginShape();
  vertex(786, 296); vertex(800, 300); vertex(809, 309); vertex(800, 316); vertex(792, 324); vertex(786, 331); vertex(784, 316); vertex(780, 304);
  endShape(CLOSE);
  ribbon([[728, 293], [729, 287], [731, 283]], t => 2.4 * (1 - t) + 0.3, 22, 205);
  ribbon([[744, 291], [746, 284], [749, 280]], t => 2.8 * (1 - t) + 0.3, 22, 215);
  ribbon([[759, 290], [762, 283], [766, 279]], t => 2.8 * (1 - t) + 0.3, 22, 215);
  ribbon([[773, 290], [778, 284], [783, 281]], t => 2.8 * (1 - t) + 0.3, 22, 215);
  ribbon([[787, 294], [793, 289], [799, 287]], t => 2.8 * (1 - t) + 0.3, 22, 215);
  ribbon([[700, 314], [695, 311], [691, 310]], t => 2.0 * (1 - t) + 0.3, 22, 200);
  ribbon([[805, 309], [812, 308], [817, 309]], t => 2.4 * (1 - t) + 0.3, 22, 210);
}

// ---------- collar & shoulders ----------
function drawCollar() {
  pen([[599, 598], [606, 618], [616, 642], [628, 665], [642, 690], [658, 722]], { w: 1.6, g: 45, t0: 0.05, t1: 0.0 });
  pen([[745, 600], [735, 622], [720, 645], [705, 668], [692, 690], [681, 722]], { w: 1.6, g: 45, t0: 0.05, t1: 0.0 });
  pen([[552, 722], [580, 702], [604, 686], [620, 674], [630, 671], [638, 684], [646, 702], [652, 722]], { w: 1.5, g: 45, t0: 0.0, t1: 0.0 });
  pen([[688, 722], [694, 695], [702, 680], [712, 675], [724, 681], [736, 700], [745, 722]], { w: 1.5, g: 45, t0: 0.0, t1: 0.0 });
  pen([[795, 630], [790, 655], [784, 680], [772, 722]], { w: 1.4, g: 50, t0: 0.1, t1: 0.0 });
  // left shoulder
  pen([[364, 722], [370, 695], [380, 671], [394, 658], [420, 652], [451, 647]], { w: 1.6, g: 45, t0: 0.0, t1: 0.1 });
  pen([[388, 668], [405, 676], [418, 690], [431, 722]], { w: 1.4, g: 50, t0: 0.15, t1: 0.0 });
  // right shoulder
  pen([[926, 722], [945, 702], [965, 692], [986, 688]], { w: 1.4, g: 50, t0: 0.0, t1: 0.0 });
}

function grain() {
  loadPixels();
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = 4 * (y * width + x);
      const n = (random() - 0.5) * 7 + (noise(x * 0.03, y * 0.03, 5) - 0.5) * 6;
      pixels[i] = constrain(pixels[i] + n, 0, 255);
      pixels[i + 1] = constrain(pixels[i + 1] + n, 0, 255);
      pixels[i + 2] = constrain(pixels[i + 2] + n, 0, 255);
    }
  }
  updatePixels();
}
