# The app's icon for Explorer and shortcuts: the mark from the title bar, as `pixels` in crates/app/src/tray.rs draws it.
#   python tools/make-exe-icon.py crates/app/windows/app.ico
import math, sys
from PIL import Image
LINES = [(5, 18, 12, 6), (12, 6, 19, 18), (8.6, 14, 15.4, 14)]
def draw(n, tile=(0xf5, 0xf5, 0xf7), mark=(0, 0, 0)):
    scale, im = 32 / n, Image.new('RGBA', (n, n))
    cover = lambda d: min(1, max(0, 0.5 - d / scale))
    for y in range(n):
        for x in range(n):
            px, py = (x + .5) * scale, (y + .5) * scale
            qx, qy = abs(px - 16) - 7, abs(py - 16) - 7
            square = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - 9
            gx, gy = (px - 16) / .95 + 12, (py - 16) / .95 + 12
            def line(ax, ay, bx, by):
                dx, dy = bx - ax, by - ay
                t = min(1, max(0, ((gx - ax) * dx + (gy - ay) * dy) / (dx * dx + dy * dy)))
                return math.hypot(gx - ax - t * dx, gy - ay - t * dy) - 1.6
            ink = 1 - cover(min(line(*l) for l in LINES) * .95)
            im.putpixel((x, y), tuple(round(m + (t - m) * ink) for t, m in zip(tile, mark)) + (round(cover(square) * 255),))
    return im
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
all_ = [draw(n) for n in sizes]
all_[-1].save(sys.argv[1], sizes=[(n, n) for n in sizes], append_images=all_[:-1])
print(sys.argv[1], sizes)
