from manim import *
import numpy as np
from collections import defaultdict

# 640 x 720 picture: 1 unit = 100 px
config.frame_width = 6.4
config.frame_height = 7.2
config.pixel_width = 640
config.pixel_height = 720
PAPER = "#fbfbfa"
config.background_color = PAPER

# All drawing coordinates below are measured on the reference photo
# (the sheet spans x 315..980, y 0..720) and mapped onto the 640 x 720 frame.
SX = 640 / 665


def P(x, y):
    return np.array([(x - 315) * SX / 100 - 3.2, 3.6 - y / 100, 0.0])


INK = "#262626"
LEAD = "#3a3a3a"
DARK = "#101010"
RNG = np.random.default_rng(11)
HATCH = defaultdict(list)


# ---------------------------------------------------------------- geometry
def catmull(pts, n=14):
    pts = np.asarray(pts, float)
    if len(pts) == 2:
        return np.linspace(pts[0], pts[1], n)
    Q = np.vstack([2 * pts[0] - pts[1], pts, 2 * pts[-1] - pts[-2]])
    out = []
    for i in range(1, len(Q) - 2):
        p0, p1, p2, p3 = Q[i - 1], Q[i], Q[i + 1], Q[i + 2]
        for t in np.linspace(0, 1, n, endpoint=False):
            t2, t3 = t * t, t * t * t
            out.append(0.5 * (2 * p1 + (-p0 + p2) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t2
                              + (-p0 + 3 * p1 - 3 * p2 + p3) * t3))
    out.append(pts[-1])
    return np.array(out)


def resample(pts, m):
    c = catmull(pts, 12)
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(c, axis=0), axis=1))])
    t = np.linspace(0, s[-1], m)
    return np.stack([np.interp(t, s, c[:, 0]), np.interp(t, s, c[:, 1])], 1)


def interp_rows(a, idx):
    i0 = np.clip(np.floor(idx).astype(int), 0, len(a) - 1)
    i1 = np.clip(i0 + 1, 0, len(a) - 1)
    f = (idx - i0)[:, None]
    return a[i0] * (1 - f) + a[i1] * f


def inside(poly, pts):
    poly = np.asarray(poly, float)
    x, y = pts[:, 0], pts[:, 1]
    res = np.zeros(len(pts), bool)
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        cond = ((yi > y) != (yj > y)) & (x < (xj - xi) * (y - yi) / (yj - yi + 1e-12) + xi)
        res ^= cond
        j = i
    return res


# ---------------------------------------------------------------- marks
def add_stroke(pts, op, width=0.9, col=LEAD, fade=True):
    pts = np.asarray(pts, float)
    if len(pts) < 2 or op < 0.015:
        return
    if fade and len(pts) >= 4:
        k = len(pts)
        a, b = max(1, k // 4), max(2, k - k // 4)
        parts = [(pts[:a + 1], op * 0.55), (pts[a:b + 1], op), (pts[b - 1:], op * 0.55)]
    else:
        parts = [(pts, op)]
    for seg, o in parts:
        if len(seg) < 2:
            continue
        q = round(min(o, 1.0) * 30) / 30
        if q <= 0:
            continue
        HATCH[(col, round(width * 4) / 4, q)].append(seg)


def hatch_mobjects():
    mobs = []
    for (col, w, q), lines in sorted(HATCH.items(), key=lambda kv: kv[0][2]):
        pts = []
        for ln in lines:
            for p0, p1 in zip(ln[:-1], ln[1:]):
                a, b = P(*p0), P(*p1)
                pts.extend([a, a + (b - a) / 3, a + 2 * (b - a) / 3, b])
        vm = VMobject()
        vm.set_points(np.array(pts))
        vm.set_fill(opacity=0)
        vm.set_stroke(col, width=w, opacity=q)
        mobs.append(vm)
    return mobs


def ribbon(pts, w, col=INK, op=0.92, taper=(0.15, 0.25), wmin=0.25, n=12):
    c = catmull(pts, n)
    seg = np.linalg.norm(np.diff(c, axis=0), axis=1)
    s = np.concatenate([[0], np.cumsum(seg)])
    u = s / max(s[-1], 1e-6)
    tang = np.gradient(c, axis=0)
    tang /= np.linalg.norm(tang, axis=1)[:, None] + 1e-9
    nrm = np.stack([-tang[:, 1], tang[:, 0]], 1)
    prof = np.ones_like(u)
    a, b = taper
    if a > 0:
        prof = np.minimum(prof, u / a)
    if b > 0:
        prof = np.minimum(prof, (1 - u) / b)
    prof = wmin + (1 - wmin) * np.clip(prof, 0, 1) ** 0.7
    hw = (w * prof / 2)[:, None]
    poly = np.vstack([c + nrm * hw, (c - nrm * hw)[::-1]])
    vm = VMobject()
    vm.set_points_as_corners([P(*p) for p in poly] + [P(*poly[0])])
    vm.set_fill(col, op)
    vm.set_stroke(width=0)
    return vm


def fill_poly(pts, col=LEAD, op=0.5, stroke=0.0, scol=INK, sop=0.9):
    vm = VMobject()
    vm.set_points_as_corners([P(*p) for p in pts] + [P(*pts[0])])
    vm.set_fill(col, op)
    vm.set_stroke(scol, width=stroke, opacity=sop if stroke else 0)
    return vm


def hatch_poly(poly, dirv, spacing, op, width=0.85, dens=None, seg=(14, 40), col=LEAD):
    poly = np.asarray(poly, float)
    d = np.asarray(dirv, float)
    d /= np.linalg.norm(d)
    nv = np.array([-d[1], d[0]])
    pn, pd = poly @ nv, poly @ d
    off = pn.min() + RNG.uniform(0, spacing)
    while off < pn.max():
        o2 = off + RNG.uniform(-0.35, 0.35) * spacing
        ts = np.arange(pd.min(), pd.max(), 1.5)
        pts = o2 * nv[None, :] + ts[:, None] * d[None, :]
        m = inside(poly, pts)
        i = 0
        while i < len(m):
            if not m[i]:
                i += 1
                continue
            j = i
            while j < len(m) and m[j]:
                j += 1
            k = i + int(RNG.integers(0, 3))
            while k < j - 2:
                L = int(RNG.uniform(*seg) / 1.5)
                e = min(j - 1, k + L)
                sp = pts[k:e + 1]
                mid = sp[len(sp) // 2]
                o = op * RNG.uniform(0.55, 1.1) * (dens(*mid) if dens else 1.0)
                add_stroke(sp[:: max(1, len(sp) // 6)] if len(sp) > 6 else sp, o,
                           width * RNG.uniform(0.8, 1.2), col)
                k = e + int(RNG.integers(1, 4))
            i = j
        off += spacing


def hatch_band(A, B, n, op, width=0.85, t_rng=(0, 1), L_rng=(0.15, 0.5), ufn=None, dens=None,
               col=LEAD):
    a, b = resample(A, 240), resample(B, 240)
    for _ in range(n):
        u = ufn() if ufn else RNG.random()
        L = RNG.uniform(*L_rng)
        t0 = RNG.uniform(t_rng[0], max(t_rng[0], t_rng[1] - L))
        ts = np.linspace(t0, min(1.0, t0 + L), 9) * 239
        pts = (1 - u) * interp_rows(a, ts) + u * interp_rows(b, ts)
        o = op * RNG.uniform(0.5, 1.1) * (dens(u, t0 + L / 2) if dens else 1.0)
        add_stroke(pts, o, width * RNG.uniform(0.8, 1.2), col)


def hair_tips(bottom, n, len_rng, dirv, op, width=0.85, spread=0.12, col=LEAD):
    bc = resample(bottom, 300)
    d0 = np.asarray(dirv, float)
    d0 /= np.linalg.norm(d0)
    for _ in range(n):
        b = bc[int(RNG.integers(0, len(bc)))]
        ang = RNG.normal(0, spread)
        R = np.array([[np.cos(ang), -np.sin(ang)], [np.sin(ang), np.cos(ang)]])
        d = R @ d0
        L = RNG.uniform(*len_rng)
        start = b + d * RNG.uniform(0.5, 4)
        ts = np.linspace(0, L, 10)
        pts = start[None, :] + ts[:, None] * d[None, :]
        w = width * RNG.uniform(0.8, 1.25)
        o = op * RNG.uniform(0.6, 1.1)
        # darker at the hair ends, fading upwards
        for k, f in enumerate([1.0, 0.8, 0.55, 0.3, 0.12]):
            seg = pts[k * 2: k * 2 + 3]
            add_stroke(seg, o * f, w, col, fade=False)


def ellipse_pts(cx, cy, rx, ry, n=90, lid=None):
    th = np.linspace(0, 2 * np.pi, n, endpoint=False)
    pts = np.stack([cx + rx * np.cos(th), cy + ry * np.sin(th)], 1)
    if lid is not None:
        lx, ly = lid
        top = np.interp(pts[:, 0], lx, ly)
        pts[:, 1] = np.maximum(pts[:, 1], top)
    return pts


# ---------------------------------------------------------------- picture data
# hair outlines -------------------------------------------------------------
OUTER = [(418, 405), (414, 360), (412, 320), (414, 280), (420, 240), (427, 200), (438, 160),
         (454, 120), (478, 80), (500, 58), (522, 40), (555, 22), (590, 10), (630, 4), (670, 4),
         (710, 10), (750, 26), (788, 52), (816, 80), (841, 120), (857, 160), (870, 200),
         (878, 240), (882, 280), (885, 320), (888, 360), (892, 400), (898, 440), (902, 480),
         (910, 520), (918, 560), (934, 600), (956, 640), (980, 678)]
L_INNER = [(590, 25), (560, 40), (530, 62), (510, 90), (495, 120), (480, 160), (470, 200),
           (464, 240), (456, 280), (447, 320), (436, 360), (424, 392), (414, 418), (402, 440),
           (394, 460), (387, 480), (378, 520), (369, 560), (359, 598), (352, 615)]
LOCK_IN = [(500, 322), (494, 342), (487, 360), (471, 400), (456, 420), (442, 440), (429, 460),
           (416, 480), (404, 500), (392, 520), (382, 540), (372, 560), (362, 590), (352, 615)]
T1 = [(548, 127), (541, 160), (530, 200), (522, 240), (519, 280), (515, 320), (515, 360),
      (513, 400), (511, 440)]
FL = [(514, 250), (509, 300), (507, 360), (505, 430), (502, 480), (504, 540), (507, 600),
      (509, 640)]
S0 = [(514, 450), (517, 480), (522, 520), (527, 560)]
T2 = [(615, 112), (606, 130), (598, 150), (591, 170), (586, 190), (581, 205), (570, 225),
      (560, 245), (550, 262), (538, 282), (527, 302), (518, 325)]
T3 = [(625, 77), (637, 110), (644, 140), (648, 170), (649, 200), (646, 230), (640, 258),
      (630, 285), (617, 305), (602, 322)]
T4 = [(615, 112), (624, 135), (628, 160), (630, 200), (627, 240), (620, 280), (609, 303),
      (600, 320)]
T5 = [(644, 148), (656, 160), (673, 180), (692, 200), (714, 220), (736, 240), (760, 258),
      (782, 273), (801, 288)]
T6 = [(711, 111), (728, 132), (743, 154), (756, 177), (767, 200), (777, 222), (785, 243),
      (793, 268), (800, 288), (806, 320), (810, 355), (806, 383), (798, 404)]
R_INNER = [(659, 16), (700, 30), (730, 55), (758, 80), (785, 120), (806, 160), (822, 200),
           (832, 240), (844, 280), (853, 320), (856, 360), (857, 400), (856, 440), (851, 480),
           (844, 510), (834, 537), (818, 563)]
LB_L = [(806, 322), (812, 345), (818, 362), (826, 400), (832, 440), (836, 480), (836, 505),
        (830, 530), (818, 563)]
R_EAR = [(853, 284), (861, 287), (867, 297), (870, 316), (866, 334), (858, 345), (854, 346)]
R_EAR_IN = [(857, 298), (861, 312), (858, 330)]
L_EAR = [(492, 374), (484, 388), (484, 403), (492, 414), (505, 419)]
SR5 = [(860, 498), (873, 525), (887, 552), (899, 577), (909, 600), (918, 625), (925, 648)]
SR6 = [(868, 470), (880, 505), (897, 537), (912, 572), (930, 612), (950, 648), (970, 676)]
SR1 = [(785, 465), (788, 495), (792, 525), (797, 560)]
SR2 = [(812, 442), (816, 470), (822, 497)]
SR3 = [(858, 430), (861, 480), (864, 520), (867, 550)]
SR4 = [(842, 502), (848, 520), (856, 537)]
NR = [(755, 470), (760, 500), (761, 530), (758, 560), (764, 585), (778, 600), (800, 617),
      (830, 635), (862, 647), (900, 657), (938, 668)]
NR2 = [(741, 484), (737, 505), (735, 530), (735, 560), (738, 580), (744, 598)]
NL = [(606, 495), (609, 520), (610, 550), (606, 575), (600, 598)]
LO = [(421, 485), (419, 540), (414, 600), (408, 650)]
LM = [(456, 447), (454, 500), (452, 560), (450, 610), (447, 646)]
S1 = [(476, 465), (478, 500), (480, 540), (484, 600)]
S2 = [(536, 485), (539, 530), (543, 575)]
S3 = [(557, 492), (561, 530), (567, 565)]
S4 = [(566, 505), (572, 540), (577, 566)]
BL = [(447, 647), (480, 643), (515, 637), (545, 628), (570, 615), (590, 604), (600, 600)]
# face ---------------------------------------------------------------------
JL = [(511, 383), (518, 405), (530, 428), (548, 452), (570, 474), (592, 489), (612, 500),
      (640, 513), (667, 524)]
JR = [(667, 524), (690, 516), (715, 502), (740, 481), (758, 461), (778, 440), (790, 420),
      (800, 400)]
# shirt ---------------------------------------------------------------------
CL = [(600, 600), (610, 620), (620, 640), (630, 656), (637, 668), (643, 682), (648, 697),
      (651, 712), (656, 718)]
CR = [(744, 598), (735, 613), (724, 630), (712, 646), (702, 660), (694, 675), (688, 690),
      (685, 705), (684, 718)]
VEE = [(651, 712), (658, 719), (668, 720), (678, 716), (684, 709)]
SHL = [(544, 628), (546, 650), (549, 675), (553, 700), (557, 720)]
SHR = [(795, 627), (792, 650), (787, 670), (782, 690), (778, 705), (774, 720)]
FLAP_L = [(583, 720), (592, 708), (603, 695), (614, 683), (625, 674), (632, 676), (638, 687),
          (643, 700), (647, 712)]
FLAP_R = [(686, 697), (692, 686), (700, 678), (710, 675), (720, 679), (730, 689), (740, 701),
          (748, 713), (752, 720)]
SHOULDER_L = [(358, 720), (364, 710), (369, 695), (376, 681), (390, 668), (410, 660), (447, 648)]
SLEEVE_L = [(388, 667), (405, 674), (418, 690), (426, 705), (432, 720)]
SHOULDER_R = [(926, 720), (933, 710), (945, 700), (962, 691), (980, 686)]


class Task(Scene):
    def construct(self):
        self.camera.background_color = PAPER
        U = lambda: RNG.random()

        # ----------------------------------------------------------- shading
        # outer left band of hair
        hatch_band(OUTER[:8][::-1], L_INNER[3:11][::-1] + [(404, 430)], 130, 0.16,
                   ufn=lambda: RNG.beta(1.1, 2.4), dens=lambda u, t: 0.5 + 0.7 * t)
        # top band between outer arc and inner arcs
        hatch_band([(456, 108), (483, 75), (516, 44), (552, 22), (590, 10), (640, 4)],
                   [(472, 137), (494, 94), (521, 62), (556, 37), (590, 25), (630, 20)], 40, 0.12)
        # sweeping left lock
        hatch_band(L_INNER[8:], LOCK_IN[1:], 200, 0.22, 0.85,
                   L_rng=(0.2, 0.6), ufn=lambda: RNG.beta(1.1, 1.8),
                   dens=lambda u, t: 0.55 + 0.6 * t)
        # right outer band (between inner and outer arcs)
        hatch_band([(712, 10), (750, 26), (791, 52), (825, 88), (851, 131), (867, 180),
                    (877, 237), (882, 300), (884, 350), (887, 410), (893, 450)],
                   [(715, 31), (752, 56), (784, 94), (806, 137), (821, 187), (831, 240),
                    (837, 290), (843, 340), (850, 390), (856, 440), (857, 460)],
                   170, 0.13, ufn=lambda: RNG.beta(1.3, 1.6),
                   dens=lambda u, t: 0.45 + 0.8 * t)
        # right lock in front of ear (darker along its right edge)
        hatch_band(LB_L, [(838, 312), (843, 345), (850, 390), (856, 440), (855, 480),
                          (848, 510), (836, 537), (826, 552), (818, 563)],
                   150, 0.22, L_rng=(0.2, 0.55), ufn=lambda: RNG.beta(2.6, 1.0))
        # lower right outer hair
        hatch_poly([(857, 440), (888, 420), (896, 455), (905, 500), (917, 550), (935, 600),
                    (958, 648), (975, 676), (938, 668), (900, 657), (862, 647), (845, 640),
                    (845, 600), (836, 537), (852, 495)],
                   (0.32, 1), 3.6, 0.18, dens=lambda x, y: np.clip((y - 450) / 200, 0.12, 1.0))
        # right fringe wedge (T5/T6)
        wedge_r = T6[:9] + T5[::-1]
        hatch_poly(wedge_r, (157, 138), 2.1, 0.34,
                   dens=lambda x, y: np.clip((x - 690) / 90, 0.08, 1.0), seg=(18, 50))
        # left fringe wedge (T1/T2)
        wedge_l = T1[:6] + T2[::-1]
        hatch_poly(wedge_l, (-85, 169), 2.2, 0.3,
                   dens=lambda x, y: np.clip(1.15 - abs(y - 235) / 110, 0.1, 1.0), seg=(18, 50))
        # central spike
        hatch_poly(T4 + T3[::-1], (0.1, 1), 1.8, 0.22,
                   dens=lambda x, y: np.clip(0.3 + (x - 625) / 25, 0.15, 1.0))
        # narrow lock at the left cheek
        hatch_poly([(522, 240), (519, 280), (515, 320), (515, 360), (513, 400), (505, 430),
                    (507, 360), (509, 300), (514, 250)], (0, 1), 1.4, 0.45)
        hatch_poly([(496, 322), (504, 330), (502, 430), (502, 500), (504, 570), (497, 560),
                    (490, 470), (483, 352)], (0, 1), 3.0, 0.1)
        # neck shadow
        neck = [(606, 497), (640, 513), (667, 524), (690, 516), (715, 502), (740, 482),
                (737, 505), (735, 530), (735, 560), (738, 580), (725, 591), (700, 602),
                (670, 605), (640, 598), (620, 590), (608, 582), (610, 550), (609, 520)]
        hatch_poly(neck, (1, 0.45), 1.9, 0.27, seg=(25, 70),
                   dens=lambda x, y: 0.75 + 0.5 * np.clip((x - 640) / 100, 0, 1))
        hatch_poly(neck, (1, 0.7), 4.5, 0.12, seg=(25, 70))
        hatch_poly([(606, 497), (640, 513), (667, 524), (690, 516), (715, 502), (740, 482),
                    (737, 505), (735, 520), (705, 532), (670, 542), (640, 532),
                    (609, 518)], (1, 0.45), 2.4, 0.2, seg=(20, 50))
        # hair shadows beside the neck
        hatch_poly([(560, 498), (583, 490), (606, 496), (609, 520), (610, 550), (606, 575),
                    (600, 598), (588, 604), (573, 598), (563, 575), (558, 540)],
                   (0.12, 1), 1.6, 0.45,
                   dens=lambda x, y: 0.45 + 0.7 * np.clip((x - 565) / 40, 0, 1))
        hatch_poly([(740, 482), (755, 470), (760, 500), (761, 530), (758, 560), (764, 585),
                    (778, 600), (744, 598), (738, 580), (735, 560), (735, 530), (737, 505)],
                   (0.1, 1), 1.4, 0.55)
        hatch_poly([(755, 470), (768, 478), (776, 520), (780, 560), (790, 600), (800, 617),
                    (778, 600), (764, 585), (758, 560), (761, 530), (760, 500)],
                   (0.2, 1), 2.0, 0.35)
        # hair ends, bottom left and bottom right
        hair_tips(BL, 380, (25, 100), (0.04, -1), 0.48)
        hair_tips(BL, 140, (8, 30), (0.04, -1), 0.6)
        hair_tips([(408, 650), (428, 648), (447, 646)], 50, (20, 70), (0.05, -1), 0.3)
        hair_tips(NR[4:], 400, (30, 110), (-0.3, -1), 0.36)
        hair_tips(NR[5:], 150, (8, 30), (-0.3, -1), 0.45)
        hatch_band(SR6[2:], OUTER[-5:], 80, 0.3, L_rng=(0.2, 0.6))
        # the little lock tip at the right cheek
        tip = [(801, 358), (811, 370), (820, 388), (807, 398), (793, 406), (797, 384)]
        hatch_poly(tip, (-0.3, 1), 2.2, 0.22)

        self.add(*hatch_mobjects())

        # ----------------------------------------------------------- outlines
        lines = [
            (OUTER, 2.6, (0.02, 0.05)), (L_INNER, 2.3, (0.05, 0.05)), (LOCK_IN, 2.4, (0.05, 0.05)),
            (T1, 2.1, (0.08, 0.15)), (S0, 1.5, (0.3, 0.3)), (T2, 2.0, (0.1, 0.2)),
            (T3, 2.2, (0.08, 0.25)), (T4, 1.8, (0.1, 0.3)), (T5, 2.2, (0.1, 0.15)),
            (T6, 2.3, (0.1, 0.1)), (R_INNER, 2.3, (0.03, 0.08)), (LB_L, 2.2, (0.08, 0.1)),
            (R_EAR, 1.9, (0.1, 0.2)), (R_EAR_IN, 1.2, (0.3, 0.3)), (L_EAR, 1.9, (0.2, 0.2)),
            (SR5, 1.9, (0.15, 0.15)), (SR6, 2.0, (0.1, 0.1)), (SR1, 1.6, (0.25, 0.3)),
            (SR2, 1.5, (0.3, 0.3)), (SR3, 1.6, (0.25, 0.3)), (SR4, 1.4, (0.3, 0.3)),
            (NR, 2.3, (0.05, 0.05)), (NL, 2.4, (0.1, 0.1)), (NR2, 2.3, (0.1, 0.05)), (LO, 2.0, (0.2, 0.1)),
            (LM, 2.1, (0.15, 0.05)), (S1, 1.6, (0.25, 0.3)), (S2, 1.6, (0.25, 0.3)),
            (S3, 1.5, (0.25, 0.3)), (S4, 1.3, (0.3, 0.3)), (BL, 2.0, (0.05, 0.05)),
            (JL, 2.2, (0.15, 0.05)), (JR, 2.2, (0.05, 0.15)),
            (CL, 2.2, (0.05, 0.02)), (CR, 2.2, (0.05, 0.02)), (VEE, 2.0, (0.1, 0.1)), (SHL, 2.0, (0.1, 0.02)),
            (SHR, 2.0, (0.1, 0.02)), (FLAP_L, 2.0, (0.02, 0.1)), (FLAP_R, 2.0, (0.1, 0.1)),
            (SHOULDER_L, 2.0, (0.02, 0.1)), (SLEEVE_L, 1.8, (0.1, 0.02)),
            (SHOULDER_R, 1.8, (0.02, 0.02)),
        ]
        for pts, w, tp in lines:
            self.add(ribbon(pts, w, INK, 0.84, taper=tp, wmin=0.3))
        self.add(ribbon(FL, 1.8, INK, 0.55, (0.1, 0.1), wmin=0.3))
        self.add(fill_poly(tip, LEAD, 0.06, stroke=1.3, scol=INK, sop=0.7))

        # ----------------------------------------------------------- face
        self.add(ribbon([(655, 380), (655.5, 386), (656, 392)], 1.8, INK, 0.75, (0.3, 0.3)))
        self.add(ribbon([(636, 448), (648, 449.3), (661, 448)], 2.0, INK, 0.85, (0.3, 0.35)))
        self.add(ribbon([(676, 446.5), (688, 442), (698, 434.5)], 2.1, INK, 0.85, (0.35, 0.3)))
        # eyebrows
        self.add(ribbon([(531, 289), (545, 281), (562, 274), (580, 270), (597, 271)], 4.2, DARK,
                        0.9, (0.1, 0.5), wmin=0.2))
        self.add(ribbon([(681, 255), (700, 249.5), (720, 247), (740, 249), (757, 255)], 3.6, DARK,
                        0.9, (0.45, 0.2), wmin=0.25))

        self.draw_eye(
            lid=[(512, 338), (522, 332), (535, 326), (550, 321), (566, 318), (582, 318),
                 (594, 322), (601, 330), (604, 340)],
            iris=(573, 347, 23, 28), pupil=(571, 346, 4.6, 11), hi=(556.5, 341, 5.6, 8),
            lower=[(549, 356), (553, 366), (560, 373), (570, 376), (582, 373), (592, 366),
                   (598, 355)],
            wings=[([(496, 338), (510, 335), (527, 330)], 6.8, (0.7, 0.0)),
                   ([(516, 339), (519, 350), (525, 361), (533, 369)], 6.2, (0.05, 0.7))],
            lashes=[[(539, 322), (535, 314)], [(552, 319), (550, 311)]],
            creases=[([(559, 309), (572, 307), (587, 310), (599, 317)], 1.5),
                     ([(577, 299), (592, 299.5), (607, 305)], 1.3)],
            ticks=[[(543, 372), (545, 378)], [(551, 375), (552.5, 380)]])
        self.draw_eye(
            lid=[(700, 318), (704, 307), (712, 299), (724, 294), (740, 292), (756, 292),
                 (772, 295), (787, 300), (798, 306), (806, 313)],
            iris=(738, 320, 21, 27), pupil=(742, 316, 4.6, 11), hi=(725, 312, 5.6, 8.5),
            lower=[(718, 328), (724, 340), (735, 347), (748, 347.5), (758, 340), (763, 328)],
            wings=[([(784, 297), (797, 302), (809, 311)], 6.0, (0.0, 0.6)),
                   ([(804, 313), (795, 321), (787, 328), (780, 334)], 6.0, (0.05, 0.7)),
                   ([(703, 305), (699, 313), (701, 321), (705, 326)], 4.0, (0.2, 0.5))],
            lashes=[[(722, 294), (719, 285)], [(737, 292), (736, 283)], [(752, 292), (754, 283)],
                    [(767, 294), (771, 286)], [(781, 298), (788, 290)]],
            creases=[([(686, 294), (698, 287), (714, 282), (732, 283)], 1.6)],
            ticks=[[(764, 337), (766, 341)], [(770, 339), (772.5, 342)]])

    def draw_eye(self, lid, iris, pupil, hi, lower, wings, lashes, creases, ticks):
        lc = catmull(lid, 10)
        lidf = (lc[:, 0], lc[:, 1] + 1.0)
        cx, cy, rx, ry = iris
        ir = ellipse_pts(cx, cy, rx, ry, lid=lidf)
        self.add(fill_poly(ir, "#5a5a5a", 0.66))
        # shadow cast by the upper lid
        sh = ir.copy()
        top = np.interp(sh[:, 0], *lidf)
        sh[:, 1] = np.minimum(sh[:, 1], top + 18)
        self.add(fill_poly(sh, DARK, 0.62))
        sh2 = ir.copy()
        sh2[:, 1] = np.minimum(sh2[:, 1], top + 7)
        self.add(fill_poly(sh2, DARK, 0.5))
        # radial texture in the lower iris
        for a in np.linspace(0.15 * np.pi, 0.85 * np.pi, 16):
            r0, r1 = RNG.uniform(0.35, 0.5), RNG.uniform(0.75, 0.95)
            p0 = (cx + rx * r0 * np.cos(a), cy + ry * r0 * np.sin(a))
            p1 = (cx + rx * r1 * np.cos(a), cy + ry * r1 * np.sin(a))
            self.add(ribbon([p0, p1], 1.0, DARK, RNG.uniform(0.15, 0.3), (0.3, 0.3)))
        # lighter crescent near the bottom
        cres = ellipse_pts(cx + 1, cy + ry * 0.52, rx * 0.62, ry * 0.28)
        self.add(fill_poly(cres, WHITE, 0.18))
        pcx, pcy, prx, pry = pupil
        self.add(fill_poly(ellipse_pts(pcx, pcy, prx, pry, lid=lidf), DARK, 0.95))
        # iris rim
        self.add(fill_poly(ir, DARK, 0.0, stroke=1.8, scol=DARK, sop=0.85))
        hx, hy, hrx, hry = hi
        self.add(fill_poly(ellipse_pts(hx, hy, hrx, hry, 40), WHITE, 1.0, stroke=0.8,
                           scol=LEAD, sop=0.5))
        self.add(fill_poly(ellipse_pts(cx + rx * 0.45, cy + ry * 0.35, 2.0, 2.4, 20), WHITE, 0.9))
        self.add(ribbon(lower, 2.4, DARK, 0.85, (0.3, 0.3), wmin=0.25))
        for pts, w in creases:
            self.add(ribbon(pts, w, INK, 0.75, (0.3, 0.3)))
        self.add(ribbon(lid, 8.0, DARK, 0.95, (0.05, 0.12), wmin=0.45))
        for pts, w, tp in wings:
            self.add(ribbon(pts, w, DARK, 0.95, tp, wmin=0.15))
        for pts in lashes:
            self.add(ribbon(pts, 2.2, DARK, 0.9, (0.0, 0.9), wmin=0.1))
        for pts in ticks:
            self.add(ribbon(pts, 1.4, INK, 0.7, (0.3, 0.3)))
