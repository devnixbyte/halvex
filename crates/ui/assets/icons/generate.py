#!/usr/bin/env python3
"""Generates the Halvex icon set (Lucide-style outlines) as GTK symbolic SVGs.

GTK recolours symbolic icons by their *fill*, so strokes are expanded into filled
shapes here. Run: python3 generate.py   (writes nr-<name>-symbolic.svg next to it)
"""
import math, os

W = 1.8  # stroke width on the 24x24 grid

def f(v): return f"{v:.2f}".rstrip("0").rstrip(".")

def stroke(points, closed=False, w=W):
    out = []
    pts = list(points) + ([points[0]] if closed else [])
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        dx, dy = x1 - x0, y1 - y0
        n = math.hypot(dx, dy)
        if n == 0: continue
        nx, ny = -dy / n * w / 2, dx / n * w / 2
        out.append(f'<path d="M{f(x0+nx)} {f(y0+ny)}L{f(x1+nx)} {f(y1+ny)}L{f(x1-nx)} {f(y1-ny)}L{f(x0-nx)} {f(y0-ny)}Z"/>')
    seen = set()
    for x, y in pts:
        if (round(x, 2), round(y, 2)) in seen: continue
        seen.add((round(x, 2), round(y, 2)))
        out.append(f'<circle cx="{f(x)}" cy="{f(y)}" r="{f(w/2)}"/>')
    return out

def arc_pts(cx, cy, r, a0, a1, n=None):
    n = n or max(6, int(abs(a1 - a0) / 12))
    return [(cx + r * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
             cy + r * math.sin(math.radians(a0 + (a1 - a0) * i / n))) for i in range(n + 1)]

def circle_o(cx, cy, r): return stroke(arc_pts(cx, cy, r, 0, 360, 36)[:-1], True)
def arc(cx, cy, r, a0, a1): return stroke(arc_pts(cx, cy, r, a0, a1))
def line(x0, y0, x1, y1): return stroke([(x0, y0), (x1, y1)])
def poly(pts, closed=False): return stroke(pts, closed)
def dot(cx, cy, r=1.1): return [f'<circle cx="{f(cx)}" cy="{f(cy)}" r="{f(r)}"/>']

def rrect_pts(x, y, w, h, r):
    p = []
    for cx, cy, a in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
        p += arc_pts(cx, cy, r, a, a + 90, 5)
    return p
def rrect_o(x, y, w, h, r): return stroke(rrect_pts(x, y, w, h, r), True)
def rrect_f(x, y, w, h, r):
    p = rrect_pts(x, y, w, h, r)
    return ['<path d="M' + "L".join(f"{f(a)} {f(b)}" for a, b in p) + 'Z"/>']
def poly_f(pts, round_w=1.6):
    return ['<path d="M' + "L".join(f"{f(a)} {f(b)}" for a, b in pts) + 'Z"/>'] + stroke(pts, True, round_w)

ICONS = {
 "record": [*dot(12, 12, 7)],
 "stop": rrect_f(6, 6, 12, 12, 2.5),
 "pause": rrect_f(6.5, 5, 3.8, 14, 1.4) + rrect_f(13.7, 5, 3.8, 14, 1.4),
 "play": poly_f([(8, 5.5), (19, 12), (8, 18.5)]),
 "dashboard": rrect_o(3.5, 3.5, 7, 7, 1.8) + rrect_o(13.5, 3.5, 7, 7, 1.8) + rrect_o(3.5, 13.5, 7, 7, 1.8) + rrect_o(13.5, 13.5, 7, 7, 1.8),
 "library": rrect_o(2.8, 6, 12.7, 12, 2.2) + poly([(15.5, 10.5), (21, 7.5), (21, 16.5), (15.5, 13.5)], True),
 "settings": line(4, 7, 20, 7) + line(4, 17, 20, 17) + dot(9, 7, 2.6) + dot(15.5, 17, 2.6),
 "keyboard": rrect_o(2.8, 6, 18.4, 12, 2.2) + dot(7, 10) + dot(10.7, 10) + dot(14.4, 10) + dot(17.5, 10) + line(7.5, 14, 16.5, 14),
 "info": circle_o(12, 12, 9) + dot(12, 7.8, 1.2) + line(12, 11, 12, 16.5),
 "monitor": rrect_o(3, 4, 18, 12, 2) + line(8, 20, 16, 20) + line(12, 16, 12, 20),
 "monitors": rrect_o(1.8, 6.5, 9.8, 8, 1.6) + rrect_o(12.4, 6.5, 9.8, 8, 1.6) + line(4.5, 18.5, 9, 18.5) + line(15, 18.5, 19.5, 18.5),
 "window": rrect_o(3, 4, 18, 16, 2.2) + line(3, 9, 21, 9) + dot(6.3, 6.5, 0.8) + dot(9, 6.5, 0.8),
 "region": poly([(3, 8), (3, 3), (8, 3)]) + poly([(16, 3), (21, 3), (21, 8)]) + poly([(21, 16), (21, 21), (16, 21)]) + poly([(8, 21), (3, 21), (3, 16)]) + dot(12, 12, 1.6),
 "mic": rrect_o(9, 2.8, 6, 11, 3) + arc(12, 11, 7, 0, 180) + line(12, 18, 12, 21) + line(8.5, 21, 15.5, 21),
 "mic-off": rrect_o(9, 2.8, 6, 11, 3) + arc(12, 11, 7, 0, 180) + line(12, 18, 12, 21) + line(8.5, 21, 15.5, 21) + line(3.5, 3.5, 20.5, 20.5),
 "speaker": poly([(4, 9), (8, 9), (13, 5), (13, 19), (8, 15), (4, 15)], True) + arc(13, 12, 5, -48, 48) + arc(13, 12, 8.5, -48, 48),
 "speaker-off": poly([(4, 9), (8, 9), (13, 5), (13, 19), (8, 15), (4, 15)], True) + line(16.5, 9.5, 21.5, 14.5) + line(21.5, 9.5, 16.5, 14.5),
 "camera": rrect_o(2.8, 7, 18.4, 13, 2.2) + poly([(8, 7), (9.6, 4), (14.4, 4), (16, 7)]) + circle_o(12, 13.5, 3.6),
 "webcam": circle_o(12, 9.5, 6.5) + circle_o(12, 9.5, 2.4) + line(12, 16, 12, 20.5) + line(7.5, 20.5, 16.5, 20.5),
 "folder": poly([(3, 5.5), (9, 5.5), (11.3, 8.5), (21, 8.5), (21, 19), (3, 19)], True),
 "trash": line(4, 7, 20, 7) + poly([(6, 7), (7, 20), (17, 20), (18, 7)]) + poly([(9, 7), (9, 4), (15, 4), (15, 7)]) + line(10.2, 11, 10.2, 16) + line(13.8, 11, 13.8, 16),
 "pencil": poly([(16, 4), (20, 8), (8, 20), (4, 20), (4, 16)], True) + line(13, 7, 17, 11),
 "search": circle_o(10.8, 10.8, 6.6) + line(16, 16, 21, 21),
 "list": dot(4.5, 6, 1.3) + dot(4.5, 12, 1.3) + dot(4.5, 18, 1.3) + line(9, 6, 21, 6) + line(9, 12, 21, 12) + line(9, 18, 21, 18),
 "sort": line(7, 4, 7, 20) + poly([(3, 8), (7, 4), (11, 8)]) + line(17, 20, 17, 4) + poly([(13, 16), (17, 20), (21, 16)]),
 "external": poly([(14, 4), (20, 4), (20, 10)]) + line(20, 4, 11, 13) + poly([(18, 14.5), (18, 20), (4, 20), (4, 6), (9.5, 6)]),
 "check": poly([(4.5, 12.5), (9.5, 17.5), (19.5, 7)]),
 "close": line(5, 5, 19, 19) + line(19, 5, 5, 19),
 "more": dot(12, 5, 1.7) + dot(12, 12, 1.7) + dot(12, 19, 1.7),
 "back": poly([(15, 5), (8, 12), (15, 19)]),
 "chevron-down": poly([(6, 9), (12, 15), (18, 9)]),
 "palette": circle_o(12, 12, 9) + dot(7.8, 11.5) + dot(10.5, 7.8) + dot(15, 7.8) + dot(17, 11.8),
 "rotate": arc(12, 12, 8, 30, 330) + poly([(4, 4.5), (4, 9.5), (9, 9.5)]),
 "leaf": poly([(5, 19), (5, 12), (9, 6), (19, 4), (19, 11), (14, 17), (8, 19)], True) + line(5, 19, 13, 11),
 "clock": circle_o(12, 12, 9) + poly([(12, 7), (12, 12), (15.5, 14)]),
 "hard-drive": rrect_o(3, 12, 18, 8, 2.2) + line(3, 12, 6, 5) + line(21, 12, 18, 5) + line(6, 5, 18, 5) + dot(7, 16) + dot(10.5, 16),
 "zap": poly([(13, 3), (5, 13.5), (12, 13.5), (11, 21), (19, 10), (12, 10)], True),
 "sparkles": poly([(12, 3), (13.6, 9.4), (20, 11), (13.6, 12.6), (12, 19), (10.4, 12.6), (4, 11), (10.4, 9.4)], True),
}

here = os.path.dirname(os.path.abspath(__file__))
for name, shapes in ICONS.items():
    svg = ('<?xml version="1.0" encoding="UTF-8"?>\n'
           '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24">\n'
           + "\n".join(shapes) + "\n</svg>\n")
    open(os.path.join(here, f"nr-{name}-symbolic.svg"), "w").write(svg)
print(len(ICONS), "icons")

# Rust registry, so adding an icon is one step.
names = sorted(ICONS)
rows = "\n".join(f'    ("nr-{n}-symbolic", include_str!("../../data/icons/nr-{n}-symbolic.svg")),' for n in names)
rs = os.path.join(here, "..", "..", "src", "ui", "icons.rs")
src = open(rs).read()
start = src.index("const ICONS")
end = src.index("];", start) + 2
src = src[:start] + f"const ICONS: [(&str, &str); {len(names)}] = [\n{rows}\n];" + src[end:]
open(rs, "w").write(src)
