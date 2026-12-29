"""Static faces for GPUI, cut from the variable fonts SexyVal 3.0.1 ships.

GPUI has no font-stretch, and SexyVal's display type lives on Archivo's width axis (112 % and 122 %), so each
width and weight the CSS uses becomes its own family. It has no letter-spacing either: the CSS tracking is baked into
the advance widths. Families are renamed because these are modified versions
(SIL Open Font License 1.1).

    python tools/make-fonts.py <node_modules/@fontsource-variable> <out dir>
"""
import io, os, sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools import merge

src, out = sys.argv[1], sys.argv[2]
ARCHIVO = [f"{src}/archivo/files/archivo-{s}-wdth-normal.woff2" for s in ("latin", "latin-ext", "vietnamese")]
GEIST = [f"{src}/geist/files/geist-{s}-wght-normal.woff2" for s in ("latin", "latin-ext", "cyrillic", "vietnamese")]

FACES = [
    ("SV Display", 760, ARCHIVO, {"wght": 760, "wdth": 122}, -0.03),  # .t-display
    ("SV Title", 700, ARCHIVO, {"wght": 700, "wdth": 112}, -0.02),  # .t-title
    ("SV Head", 650, ARCHIVO, {"wght": 650, "wdth": 112}, -0.004),  # .t-head
    ("SV Num", 660, ARCHIVO, {"wght": 660, "wdth": 112}, 0),  # .t-num
    ("SV Sans", 400, GEIST, {"wght": 400}, 0),
    ("SV Sans", 500, GEIST, {"wght": 500}, 0),
    ("SV Sans", 600, GEIST, {"wght": 600}, 0),
    ("SV Sans", 700, GEIST, {"wght": 700}, 0),
]
STYLE = {400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold"}

def rename(font, family, style, weight):
    name = font["name"]
    name.names = [n for n in name.names if n.nameID in (0, 13, 14)]
    full = family if style == "Regular" else f"{family} {style}"
    legacy = (family, style) if style in ("Regular", "Bold") else (full, "Regular")
    for nid, text in ((1, legacy[0]), (2, legacy[1]), (3, f"sexyval:{full}"), (4, full), (5, "Version 1.0"), (6, full.replace(" ", "") if style == "Regular" else f"{family.replace(' ', '')}-{style}"), (16, family), (17, style)):
        name.setName(text, nid, 3, 1, 0x409)
    font["OS/2"].usWeightClass = weight
    font["OS/2"].usWidthClass = 5
    font["OS/2"].fsSelection = (font["OS/2"].fsSelection & ~0x61) | (0x20 if style == "Bold" else 0x40 if style == "Regular" else 0)
    font["head"].macStyle = 1 if style == "Bold" else 0

os.makedirs(out, exist_ok=True)
for family, weight, files, axes, tracking in FACES:
    parts = []
    for i, f in enumerate(files):
        font = instantiateVariableFont(TTFont(f), axes)
        for table in ("STAT", "DSIG", "MVAR", "HVAR", "avar"):
            if table in font:
                del font[table]
        font.flavor = None
        path = os.path.join(out, f".part{i}.ttf")
        font.save(path)
        parts.append(path)
    merged = merge.Merger().merge(parts)
    if tracking:
        # em -> font units; combining marks keep their zero advance.
        shift = round(tracking * merged["head"].unitsPerEm)
        merged["hmtx"].metrics = {g: (a + shift if a else a, lsb) for g, (a, lsb) in merged["hmtx"].metrics.items()}
    static_single = family != "SV Sans"
    style = "Regular" if static_single else STYLE[weight]
    # A family with one face is always "Regular", so asking for the family alone finds it.
    rename(merged, family, style, 400 if static_single else weight)
    target = os.path.join(out, f"{family.replace(' ', '')}-{style}.ttf")
    merged.save(target)
    for p in parts:
        os.remove(p)
    check = TTFont(target)
    feats = sorted({r.FeatureTag for r in check["GSUB"].table.FeatureList.FeatureRecord}) if "GSUB" in check else []
    print(f"{os.path.basename(target):28} {os.path.getsize(target)//1024:4} KB  {len(check.getBestCmap())} chars  {' '.join(feats)}")
