"""Rebuild every README figure from the crate's own output.

    python3 docs/figures/make_figures.py

Runs `cargo run --release --example proving_ground -- json` (about a second after
the build) and draws the SVGs next to this file. Standard library only; svgkit.py
is the drawing helper.
"""

import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from svgkit import (AXIS, CRITICAL, GRID, INK, INK2, PANEL, SERIES, Svg, nice_ticks)  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(HERE))
out = subprocess.run(
    ["cargo", "run", "--quiet", "--release", "--example", "proving_ground", "--", "json"],
    cwd=ROOT, check=True, capture_output=True, text=True).stdout
D = json.loads(out)
BLUE, ORANGE, AQUA = SERIES[0], SERIES[1], SERIES[2]


def save(svg, name):
    svg.save(os.path.join(HERE, name))
    print("wrote", name)


def clamp(d, floor, cap):
    f = d if d > floor else floor
    return cap if f > cap else f


def steps(m, xs, ys):
    """Points for a step line that holds each value until the next x."""
    pts = []
    for i, (x, y) in enumerate(zip(xs, ys)):
        if i:
            pts.append(m(x - 0.5, ys[i - 1]))
        pts.append(m(x - 0.5, y))
    pts.append(m(xs[-1] + 0.5, ys[-1]))
    return pts


# ------------------------------------------------------------- 1. the rule
s = Svg(760, 300, "One tick of the governor, and how an auditor replays it",
        "Demand is clamped into [floor, cap] to give a target. If any resource's target is more "
        "than deadband times cap away from its current allocation, every resource snaps to its "
        "target; otherwise nothing moves. Demand above cap is counted as a refusal either way. "
        "The tick's certificate is hashed onto the chain, and the verifier runs the same rule "
        "on the recorded demand.")
s.text(24, 28, "One tick: clamp, compare with the allocation already given, snap or hold, certify",
       size=14, weight=600)
s.box(24, 48, 160, 104, "demand d[r]", ["one value per", "resource, finite", "(try_tick checks)"],
      accent=BLUE)
s.box(206, 48, 170, 104, "target", ["clamp(d, floor, cap)", "rule::target", "refused[r] = d > cap"],
      accent=BLUE, mono_lines=False)
s.box(398, 48, 170, 104, "deadband test", ["|target − alloc|", "  > deadband × cap", "for some r?"],
      accent=ORANGE)
s.box(590, 48, 146, 46, "yes: snap", [], accent=ORANGE)
s.text(604, 86, "alloc ← target, all r", size=11, fill=INK2)
s.box(590, 106, 146, 46, "no: hold", [], accent=ORANGE)
s.text(604, 144, "alloc unchanged", size=11, fill=INK2)
s.arrow(186, 100, 204, 100)
s.arrow(378, 100, 396, 100)
s.arrow(570, 90, 588, 72)
s.arrow(570, 110, 588, 128)
s.box(206, 186, 362, 92, "Certificate (SPEC.md format 3)",
      ["hash = H(prev ‖ tick ‖ demand ‖ allocation", "        ‖ refused ‖ reallocated ‖ totals)"],
      accent=AQUA, mono_lines=True)
s.box(590, 186, 146, 92, "Verifier::push", ["recompute hash,", "check link, bounds,", "replay rule::decide"],
      accent=AQUA)
s.arrow(662, 154, 662, 184)
s.arrow(570, 232, 588, 232)
s.box(24, 186, 160, 92, "genesis G", ["H(caps, floors,", "deadband): the", "chain's first prev"], accent=AQUA)
s.arrow(186, 232, 204, 232)
save(s, "rule.svg")

# ------------------------------------------------- 2. a window of real demand
W = D["window"]
cap, floor = W["cap"], W["floor"]
n = len(W["demand"])
t0 = W["start"]
xs = [t0 + i + 1 for i in range(n)]
dem = W["demand"]
tgt = [clamp(d, floor, cap) for d in dem]
s = Svg(760, 490, "Allocation follows the clamped target in steps",
        f"Resource 1 (cap {cap:g}, floor {floor:g}) of the measured harness, ticks {xs[0]} to {xs[-1]}. "
        "Grey: demand. Blue: allocation at deadband 0.1 times cap. Orange: allocation at 0.25 times "
        "cap. The shaded band is the deadband around the allocation. Red marks are ticks whose demand "
        "exceeded the cap, each counted as a refusal.")
s.text(24, 28, "The allocation holds until the target leaves the band around it, then snaps",
       size=14, weight=600)
panels = [(0.1, W["alloc_01"], BLUE, 52), (0.25, W["alloc_025"], ORANGE, 252)]
for db, alloc, col, top in panels:
    x0, x1, y0, y1 = 70, 670, top + 18, top + 170
    yt = [0, 1, 2, 3, 4, 5]
    m = s.frame(x0, y0, x1, y1, (xs[0] - 0.5, xs[-1] + 0.5), (0, 5.4),
                nice_ticks(xs[0], xs[-1], 6) if top > 100 else [], yt,
                xlabel="tick" if top > 100 else "", ylabel="units")
    # deadband band around the held allocation
    band_hi = [min(a + db * cap, 5.4) for a in alloc]
    band_lo = [max(a - db * cap, 0) for a in alloc]
    up = steps(m, xs, band_hi)
    lo = steps(m, xs, band_lo)
    s.poly(up + lo[::-1], stroke="none", fill="#dfe9f7" if col == BLUE else "#fde3d6", closed=True)
    px0, py = m(xs[0] - 0.5, cap)
    px1, _ = m(xs[-1] + 0.5, cap)
    s.line(px0, py, px1, py, stroke=INK2, dash="5 4")
    s.text(px1 + 8, py + 4, f"cap {cap:g}", size=11, fill=INK2)
    _, pf = m(0, floor)
    s.line(px0, pf, px1, pf, stroke=INK2, dash="2 4")
    s.text(px1 + 8, pf + 4, f"floor {floor:g}", size=11, fill=INK2)
    s.poly([m(x, d) for x, d in zip(xs, dem)], stroke="#9aa3ad", sw=1.2)
    s.poly(steps(m, xs, alloc), stroke=col, sw=2)
    for x, d in zip(xs, dem):
        if d > cap:
            px, py = m(x, d)
            s.line(px, py - 7, px, py + 7, stroke=CRITICAL, sw=2)
    moves = sum(1 for i in range(1, n) if alloc[i] != alloc[i - 1])
    s.text(x0 + 6, y0 - 4, f"deadband {db:g} × cap: band ±{db * cap:g}, allocation changed on "
           f"{moves} of {n - 1} ticks", size=12, weight=600)
refused = sum(1 for d in dem if d > cap)
s.text(70, 478, f"grey: demand · red ticks: demand above cap, counted as a refusal ({refused} here) · "
       "shaded: the deadband around the allocation", size=11, fill=INK2)
save(s, "window.svg")

# ------------------------------------------------------------ 3. slow drift
R = D["drift"]
t, dm, an, co = R["t"], R["demand"], R["anchored"], R["consecutive"]
s = Svg(760, 330, "Anchored against consecutive deadband under slow drift",
        "One resource, cap 10, deadband 1. Demand rises 0.04 per tick. The governor compares the "
        "target with the allocation it last set and moves every 26 ticks, never more than 1 behind. "
        "A rule that compares each demand with the previous demand never sees a change above 1 and "
        "never moves, so its error grows to 10.")
s.text(24, 28, "Compare with the last value set, not the last sample: drift below the band is still caught",
       size=14, weight=600)
x0, x1, y0, y1 = 70, 570, 52, 270
m = s.frame(x0, y0, x1, y1, (0, 300), (0, 10.5), [0, 50, 100, 150, 200, 250, 300], [0, 2, 4, 6, 8, 10],
            xlabel="tick", ylabel="units")
up = steps(m, t, [a + 1 for a in an])
lo = steps(m, t, [max(a - 1, 0) for a in an])
s.poly(up + lo[::-1], stroke="none", fill="#dfe9f7", closed=True)
s.poly([m(a, b) for a, b in zip(t, dm)], stroke="#9aa3ad", sw=1.5)
s.poly(steps(m, t, an), stroke=BLUE, sw=2)
s.poly(steps(m, t, co), stroke=ORANGE, sw=2)
lx = 590
s.line(lx, 70, lx + 18, 70, stroke="#9aa3ad", sw=1.5)
s.text(lx + 24, 74, "demand = target", size=12)
s.line(lx, 96, lx + 18, 96, stroke=BLUE, sw=2)
s.text(lx + 24, 100, "this crate:", size=12)
s.text(lx + 24, 115, "target vs allocation", size=11, fill=INK2)
s.line(lx, 140, lx + 18, 140, stroke=ORANGE, sw=2)
s.text(lx + 24, 144, "baseline:", size=12)
s.text(lx + 24, 159, "demand vs last demand", size=11, fill=INK2)
s.rect(lx, 176, 18, 12, fill="#dfe9f7", rx=2)
s.text(lx + 24, 186, "allocation ± 1", size=12)
ax, ay0 = m(285, 0)
_, ay1 = m(285, 10)
s.arrow(ax, ay0 - 4, ax, ay1 + 4, stroke=ORANGE, sw=1.5)
s.arrow(ax, ay1 + 4, ax, ay0 - 4, stroke=ORANGE, sw=1.5)
s.text(ax - 8, (ay0 + ay1) / 2, "baseline error 10", size=12, fill=INK, anchor="end")
bx, by = m(150, 7.8)
s.text(bx - 20, by, "this crate: error ≤ 1", size=12, fill=INK, anchor="end")
px, py = m(150, 0.4)
s.text(px, py - 6, "baseline never moves: every step is 0.04 < 1", size=12, fill=INK2, anchor="middle")
save(s, "drift.svg")

# -------------------------------------------------------- 4. the trade-off
T1 = D["table1"]
rows = T1["rows"]
dbs = [r["deadband"] for r in rows]
s = Svg(900, 330, "What the deadband buys and costs",
        "Three panels against the deadband (0.05, 0.1, 0.25, 0.5 times cap) on the 100,000-tick "
        "harness: utility against the oracle, reallocations, and the worst shortfall per "
        "resource-tick in units of cap, which equals the deadband exactly at each setting.")
s.text(24, 28, "Wider deadband: fewer reallocations, less served, and a shortfall bounded by the deadband",
       size=14, weight=600)
panel_w, gap, top, bot = 240, 52, 70, 260
xr = (0, 0.55)
xt = [0, 0.1, 0.25, 0.5]
specs = [
    ("utility vs oracle", [r["utility"] for r in rows], (0.7, 1.02), [0.7, 0.8, 0.9, 1.0],
     lambda v: f"{v:.1f}", BLUE, 1.0, "greedy 1.0"),
    ("reallocations per 100,000 ticks", [r["reallocations"] / 1000 for r in rows], (0, 105),
     [0, 25, 50, 75, 100], lambda v: f"{v:g}k", ORANGE, 100, "greedy: every tick"),
    ("worst shortfall ÷ cap", [r["worst_short"] for r in rows], (0, 0.55), [0, 0.1, 0.2, 0.3, 0.4, 0.5],
     lambda v: f"{v:g}", AQUA, None, ""),
]
for i, (title, ys, yr, yt, fmt, col, ref, reflab) in enumerate(specs):
    px0 = 70 + i * (panel_w + gap)
    px1 = px0 + panel_w - 30
    m = s.frame(px0, top, px1, bot, xr, yr, xt, yt, xlabel="deadband (× cap)", yfmt=fmt,
                xfmt=lambda v: f"{v:g}")
    s.text(px0, top - 14, title, size=12, weight=600)
    if ref is not None:
        a, b = m(xr[0], ref)
        c, _ = m(xr[1], ref)
        s.line(a, b, c, b, stroke=INK2, dash="5 4")
        s.text(c, b - 6, reflab, size=11, fill=INK2, anchor="end")
    else:
        s.line(*m(0, 0), *m(0.55, 0.55), stroke=INK2, dash="5 4")
        a, b = m(0.36, 0.36)
        s.text(a - 6, b - 8, "bound: shortfall ≤ deadband", size=11, fill=INK2, anchor="end")
    s.poly([m(x, y) for x, y in zip(dbs, ys)], stroke=col)
    for x, y in zip(dbs, ys):
        s.circle(*m(x, y), r=5, fill=col)
save(s, "tradeoff.svg")

# ---------------------------------------------------------- 5. the chain
C = D["campaign"]
s = Svg(760, 380, "The certificate chain and what the verifier catches",
        "Certificates are hashed in a chain from a genesis digest that commits to the "
        "configuration; the head is anchored outside the governor. Bars: the tamper campaign on a "
        "40-certificate chain. Every change was rejected, at the changed position or, for a "
        "recomputed demand change that the rule would have decided the same way, at the next link.")
s.text(24, 28, "Chained from the configuration, anchored outside: every tampered log is rejected", size=14,
       weight=600)
bx = [24, 150, 276, 402, 528]
labels = [("genesis G", "H(config)"), ("tick 1", "prev = G"), ("tick 2", "prev = h1"),
          ("…", ""), ("tick T", "prev = h(T−1)")]
for x, (a, b) in zip(bx, labels):
    s.rect(x, 50, 108, 52, fill=PANEL, stroke=AXIS)
    s.text(x + 54, 72, a, size=13, weight=600, anchor="middle")
    if b:
        s.text(x + 54, 90, b, size=11, fill=INK2, anchor="middle", mono=True)
for x in bx[:-1]:
    s.arrow(x + 110, 76, x + 124, 76)
s.rect(656, 50, 80, 52, fill="#ffffff", stroke=INK, extra='stroke-dasharray="4 3"')
s.text(696, 72, "anchor", size=13, weight=600, anchor="middle")
s.text(696, 90, "T:hash", size=11, fill=INK2, anchor="middle", mono=True)
s.arrow(638, 76, 654, 76)
s.text(24, 128, "Tamper campaign (Table 3): share of cases by where verify_chain reported the first failure",
       size=12, weight=600)
y = 150
bar_x0, bar_w = 300, 300
for row in C:
    tot = row["cases"]
    s.text(bar_x0 - 10, y + 15, row["name"], size=11, fill=INK, anchor="end")
    w1 = bar_w * row["at_k"] / tot
    w2 = bar_w * row["at_next"] / tot
    s.rect(bar_x0, y, w1, 20, fill=BLUE, rx=4)
    if w2:
        s.rect(bar_x0 + w1, y, w2, 20, fill=ORANGE, rx=4)
    s.text(bar_x0 + bar_w + 8, y + 15, f"{tot:,} cases, {row['accepted']} accepted", size=11, fill=INK2)
    y += 34
s.rect(bar_x0, y + 4, 12, 12, fill=BLUE, rx=2)
s.text(bar_x0 + 18, y + 14, "at the changed position", size=11, fill=INK2)
s.rect(bar_x0 + 170, y + 4, 12, 12, fill=ORANGE, rx=2)
s.text(bar_x0 + 188, y + 14, "at the next link (or the anchor check)", size=11, fill=INK2)
save(s, "chain.svg")
