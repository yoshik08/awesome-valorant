"""side-by-side.py <reference.png> <ours.png> <out.png>: SexyVal left, Awesome Valorant right."""
import sys
from PIL import Image
a, b = (Image.open(p).convert("RGB") for p in sys.argv[1:3])
out = Image.new("RGB", (a.width + b.width + 8, max(a.height, b.height)), (90, 90, 90))
out.paste(a, (0, 0)); out.paste(b, (a.width + 8, 0)); out.save(sys.argv[3])
