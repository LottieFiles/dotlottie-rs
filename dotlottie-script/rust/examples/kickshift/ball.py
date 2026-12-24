"""Draws the ball: a football that rolls, as a Lottie animation.

    python3 ball.py lottie/a/ball.json

It is a truncated icosahedron that turns about an axis through two of its
pentagons. A fifth of a turn brings it back to where it began, so that is as
long as the animation is, and `BALL_TURN` in `draw.rs` is how far it rolls in it.
"""

import json
import math
import sys

SIZE = 128
MIDDLE = 64.0
RADIUS = 60.0
FRAMES = 60
STEPS = 10
FIFTH = 2 * math.pi / 5

NAVY, ORANGE, SEAM, WHITE = 0x1D2A44, 0xFF7A1A, 0xB4BFCD, 0xF8FAFC


def unit(v):
    length = math.sqrt(sum(c * c for c in v))
    return tuple(c / length for c in v)


def between(a, b, t):
    """The point of the ball that is `t` of the way from `a` to `b`."""
    return unit(tuple(x + (y - x) * t for x, y in zip(a, b)))


def ring(up, half):
    """Five of the corners of an icosahedron, above or below its middle."""
    lat = math.atan(0.5)
    turns = [(i + half) * FIFTH for i in range(5)]
    return [(math.cos(lat) * math.sin(t), up * math.sin(lat), math.cos(lat) * math.cos(t)) for t in turns]


# The middles of the pentagons, and which of them are next to which.
CORNERS = [(0, 1, 0), (0, -1, 0)] + ring(1, 0) + ring(-1, 0.5)
EDGE = min(math.dist(CORNERS[0], c) for c in CORNERS[1:]) * 1.01
NEXT = [[j for j in range(12) if j != i and math.dist(CORNERS[i], CORNERS[j]) < EDGE] for i in range(12)]


def around(middle, points):
    """The points in their order around `middle`."""
    up = (0, 1, 0) if abs(middle[1]) < 0.9 else (1, 0, 0)
    a = unit((
        up[1] * middle[2] - up[2] * middle[1],
        up[2] * middle[0] - up[0] * middle[2],
        up[0] * middle[1] - up[1] * middle[0],
    ))
    b = (
        middle[1] * a[2] - middle[2] * a[1],
        middle[2] * a[0] - middle[0] * a[2],
        middle[0] * a[1] - middle[1] * a[0],
    )
    dot = lambda p, q: sum(x * y for x, y in zip(p, q))
    return sorted(points, key=lambda p: math.atan2(dot(p, b), dot(p, a)))


def pentagons():
    """With two more points on each side, as the sides are round on a ball."""
    for i in range(12):
        points = around(CORNERS[i], [between(CORNERS[i], CORNERS[j], 1 / 3) for j in NEXT[i]])
        sides = zip(points, points[1:] + points[:1])
        yield [p for a, b in sides for p in (a, between(a, b, 1 / 3), between(a, b, 2 / 3))]


def seams():
    for i in range(12):
        for j in NEXT[i]:
            if i < j:
                yield between(CORNERS[i], CORNERS[j], 1 / 3), between(CORNERS[i], CORNERS[j], 2 / 3)


def marks():
    """A small hexagon in each of the ten that go round the middle."""
    for i in range(12):
        for j in NEXT[i]:
            for k in NEXT[i]:
                if not (i < j < k and k in NEXT[j]):
                    continue
                face = (i, j, k)
                middle = unit(tuple(sum(CORNERS[c][axis] for c in face) for axis in range(3)))
                if abs(middle[1]) < 0.5:
                    corners = [between(CORNERS[a], CORNERS[b], 1 / 3) for a in face for b in face if a != b]
                    yield around(middle, [between(middle, corner, 0.46) for corner in corners])


def turned(p, by):
    return (p[0] * math.cos(by) + p[2] * math.sin(by), p[1], p[2] * math.cos(by) - p[0] * math.sin(by))


def put(p):
    return [round(MIDDLE + p[0] * RADIUS, 1), round(MIDDLE - p[1] * RADIUS, 1)]


def rim(p):
    """Where the rim of the ball is nearest to `p`."""
    length = math.hypot(p[0], p[1])
    return put((p[0] / length, p[1] / length, 0))


def patch(outline, by):
    """The outline as it is seen, and whether it is.

    What is behind the ball is laid along its rim, between where the outline
    leaves the front and where it comes back.
    """
    points = [turned(p, by) for p in outline]
    count = len(points)
    front = [p[2] >= 0 for p in points]
    if all(front):
        return [put(p) for p in points], True
    if not any(front):
        return [rim(max(points, key=lambda p: p[2]))] * count, False

    def crossing(a, b):
        t = a[2] / (a[2] - b[2])
        return math.atan2(a[1] + (b[1] - a[1]) * t, a[0] + (b[0] - a[0]) * t)

    last = next(i for i in range(count) if front[i] and not front[(i + 1) % count])
    hidden = []
    back = (last + 1) % count
    while not front[back]:
        hidden.append(back)
        back = (back + 1) % count
    start = crossing(points[last], points[hidden[0]])
    end = crossing(points[back], points[hidden[-1]])
    way = (end - start + math.pi) % (2 * math.pi) - math.pi
    seen = [put(p) for p in points]
    for nth, i in enumerate(hidden):
        at = start + way * (nth / (len(hidden) - 1) if len(hidden) > 1 else 0.5)
        seen[i] = put((math.cos(at), math.sin(at), 0))
    return seen, True


def seam(ends, by):
    """The part of a seam that is on the front, and whether there is one."""
    points = [turned(between(*ends, t / 24), by) for t in range(25)]
    front = [p for p in points if p[2] >= 0]
    if not front:
        return [rim(max(points, key=lambda p: p[2]))] * 3, False
    return [put(front[0]), put(front[len(front) // 2]), put(front[-1])], True


def paths(outlines, see, closed):
    """A path that moves for each outline that comes to the front."""
    for outline in outlines:
        keys = []
        is_seen = False
        for step in range(STEPS + 1):
            points, seen = see(outline, step / STEPS * FIFTH)
            is_seen |= seen
            flat = [[0, 0]] * len(points)
            # The last frame is the first one again.
            key = {
                "t": round((FRAMES - 1) * step / STEPS, 3),
                "s": [{"i": flat, "o": flat, "v": points, "c": closed}],
            }
            if step < STEPS:
                key.update({"i": {"x": 1, "y": 1}, "o": {"x": 0, "y": 0}})
            keys.append(key)
        if is_seen:
            yield {"ty": "sh", "ks": {"a": 1, "k": keys}}


def still(value):
    return {"a": 0, "k": value}


def color(rgb):
    return still([round((rgb >> shift & 255) / 255, 4) for shift in (16, 8, 0)] + [1])


def fill(rgb):
    return {"ty": "fl", "c": color(rgb), "o": still(100), "r": 1}


def line(rgb, width):
    return {"ty": "st", "c": color(rgb), "o": still(100), "w": still(width), "lc": 1, "lj": 2}


def layer(shapes):
    place = {"a": still([0, 0]), "p": still([0, 0]), "s": still([100, 100]), "r": still(0), "o": still(100)}
    return {"ty": 4, "ks": place, "ip": 0, "op": FRAMES, "st": 0, "bm": 0, "shapes": shapes}


def ball():
    disc = {"ty": "el", "p": still([64, 64]), "s": still([120, 120]), "d": 1}
    layers = [
        layer([*paths(pentagons(), patch, True), fill(NAVY)]),
        layer([*paths(marks(), patch, True), fill(ORANGE)]),
        layer([*paths(seams(), seam, False), line(SEAM, 2.4)]),
        layer([disc, fill(WHITE)]),
    ]
    size = {"fr": 60, "ip": 0, "op": FRAMES, "w": SIZE, "h": SIZE}
    return {"v": "5.7.0", **size, "layers": layers, "assets": []}


if __name__ == "__main__":
    with open(sys.argv[1], "w") as file:
        file.write(json.dumps(ball(), separators=(",", ":")) + "\n")
