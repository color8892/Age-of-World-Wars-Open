"""Rasterize a single SVG path (Material Symbols style) with Pillow.

Supports M L H V C S Q T A Z in absolute and relative form. Sub-paths are
filled with even-odd XOR, which is right for icons whose holes are separate
non-overlapping sub-paths.
"""
import math
import re

from PIL import Image, ImageChops, ImageDraw

NUMBER = re.compile(r'[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?')
ARGS = {'m': 2, 'l': 2, 'h': 1, 'v': 1, 'c': 6, 's': 4, 'q': 4, 't': 2, 'a': 7, 'z': 0}


def tokens(d):
    """Yield (command, [numbers]) groups; arc flags may be written without separators."""
    pos, n = 0, len(d)
    while pos < n:
        ch = d[pos]
        if ch.isspace() or ch == ',':
            pos += 1
            continue
        if ch.lower() not in ARGS:
            raise ValueError(f'unexpected {ch!r} at {pos}')
        cmd = ch
        pos += 1
        need = ARGS[cmd.lower()]
        if need == 0:
            yield cmd, []
            continue
        first = True
        while True:
            while pos < n and (d[pos].isspace() or d[pos] == ','):
                pos += 1
            if pos >= n or d[pos].isalpha() and not NUMBER.match(d, pos):
                break
            nums = []
            for index in range(need):
                while pos < n and (d[pos].isspace() or d[pos] == ','):
                    pos += 1
                if cmd.lower() == 'a' and index in (3, 4):
                    if d[pos] not in '01':
                        raise ValueError('bad arc flag')
                    nums.append(float(d[pos]))
                    pos += 1
                    continue
                match = NUMBER.match(d, pos)
                if not match:
                    raise ValueError(f'number expected at {pos}')
                nums.append(float(match.group()))
                pos = match.end()
            yield cmd, nums
            if first and cmd in 'mM':
                cmd = 'l' if cmd == 'm' else 'L'
            first = False


def cubic(p0, p1, p2, p3, steps=16):
    out = []
    for i in range(1, steps + 1):
        t = i / steps
        u = 1 - t
        out.append((u ** 3 * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t ** 3 * p3[0],
                    u ** 3 * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t ** 3 * p3[1]))
    return out


def arc(p0, rx, ry, rot, large, sweep, p1, steps=24):
    if rx == 0 or ry == 0 or p0 == p1:
        return [p1]
    phi = math.radians(rot)
    cp, sp = math.cos(phi), math.sin(phi)
    dx, dy = (p0[0] - p1[0]) / 2, (p0[1] - p1[1]) / 2
    x1, y1 = cp * dx + sp * dy, -sp * dx + cp * dy
    rx, ry = abs(rx), abs(ry)
    lam = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry)
    if lam > 1:
        rx, ry = rx * math.sqrt(lam), ry * math.sqrt(lam)
    num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
    den = rx * rx * y1 * y1 + ry * ry * x1 * x1
    coef = math.sqrt(max(num / den, 0)) * (-1 if bool(large) == bool(sweep) else 1)
    cx1, cy1 = coef * rx * y1 / ry, -coef * ry * x1 / rx
    cx, cy = cp * cx1 - sp * cy1 + (p0[0] + p1[0]) / 2, sp * cx1 + cp * cy1 + (p0[1] + p1[1]) / 2

    def angle(ux, uy, vx, vy):
        a = math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)
        return a

    t1 = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
    dt = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
    if not sweep and dt > 0:
        dt -= 2 * math.pi
    elif sweep and dt < 0:
        dt += 2 * math.pi
    out = []
    for i in range(1, steps + 1):
        a = t1 + dt * i / steps
        out.append((cp * rx * math.cos(a) - sp * ry * math.sin(a) + cx, sp * rx * math.cos(a) + cp * ry * math.sin(a) + cy))
    out[-1] = p1
    return out


def subpaths(d):
    """Flatten the path into a list of point lists (each closed implicitly)."""
    paths, cur = [], []
    x = y = sx = sy = 0.0
    last_c = last_q = None
    for cmd, a in tokens(d):
        rel = cmd.islower()
        c = cmd.lower()
        ox, oy = (x, y) if rel else (0.0, 0.0)
        if c == 'm':
            if len(cur) > 1:
                paths.append(cur)
            x, y = ox + a[0], oy + a[1]
            sx, sy = x, y
            cur = [(x, y)]
            last_c = last_q = None
        elif c == 'l':
            x, y = ox + a[0], oy + a[1]
            cur.append((x, y))
            last_c = last_q = None
        elif c == 'h':
            x = (x if rel else 0.0) + a[0]
            cur.append((x, y))
            last_c = last_q = None
        elif c == 'v':
            y = (y if rel else 0.0) + a[0]
            cur.append((x, y))
            last_c = last_q = None
        elif c in 'cs':
            if c == 'c':
                p1 = (ox + a[0], oy + a[1])
                p2 = (ox + a[2], oy + a[3])
                p3 = (ox + a[4], oy + a[5])
            else:
                p1 = (2 * x - last_c[0], 2 * y - last_c[1]) if last_c else (x, y)
                p2 = (ox + a[0], oy + a[1])
                p3 = (ox + a[2], oy + a[3])
            cur.extend(cubic((x, y), p1, p2, p3))
            last_c, last_q = p2, None
            x, y = p3
        elif c in 'qt':
            if c == 'q':
                q1 = (ox + a[0], oy + a[1])
                p3 = (ox + a[2], oy + a[3])
            else:
                q1 = (2 * x - last_q[0], 2 * y - last_q[1]) if last_q else (x, y)
                p3 = (ox + a[0], oy + a[1])
            p1 = (x + 2 / 3 * (q1[0] - x), y + 2 / 3 * (q1[1] - y))
            p2 = (p3[0] + 2 / 3 * (q1[0] - p3[0]), p3[1] + 2 / 3 * (q1[1] - p3[1]))
            cur.extend(cubic((x, y), p1, p2, p3))
            last_q, last_c = q1, None
            x, y = p3
        elif c == 'a':
            p3 = (ox + a[5], oy + a[6])
            cur.extend(arc((x, y), a[0], a[1], a[2], a[3], a[4], p3))
            x, y = p3
            last_c = last_q = None
        elif c == 'z':
            if len(cur) > 1:
                paths.append(cur)
            cur = []
            x, y = sx, sy
            last_c = last_q = None
    if len(cur) > 1:
        paths.append(cur)
    return paths


def coverage(d, box, size, supersample=4):
    """8-bit coverage mask of `d` drawn from `box` (minx, miny, w, h) onto size x size pixels."""
    s = size * supersample
    minx, miny, w, h = box
    scale = s / max(w, h)
    mask = Image.new('1', (s, s), 0)
    for points in subpaths(d):
        layer = Image.new('1', (s, s), 0)
        ImageDraw.Draw(layer).polygon([((px - minx) * scale, (py - miny) * scale) for px, py in points], fill=1)
        mask = ImageChops.logical_xor(mask, layer)
    return mask.convert('L').resize((size, size), Image.BOX)


def icon(svg_text, size, color):
    """RGBA icon of a one-path Material Symbols SVG, tinted `color` (r, g, b)."""
    d = re.search(r'<path[^>]*\sd="([^"]+)"', svg_text).group(1)
    view = [float(v) for v in re.search(r'viewBox="([^"]+)"', svg_text).group(1).split()]
    alpha = coverage(d, view, size)
    out = Image.new('RGBA', (size, size), tuple(color) + (0,))
    out.putalpha(alpha)
    return out
