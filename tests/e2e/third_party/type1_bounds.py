# Reference outlines for tests/e2e/third_party/type1_amsfonts.sh from an
# independent Type 1 interpreter (fontTools.t1Lib, its own flex / hint
# replacement / seac handling, BoundsPen for exact curve bounds).
# One line per glyph:
#   font glyph advance xmin ymin xmax ymax path
# path: "M x,y;L x,y;C x,y,x,y,x,y;Z" with 3 decimals, one Z per subpath.
# Usage: python3 -E type1_bounds.py FILE.pfb... > reference.txt
import os
import sys

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import RecordingPen
from fontTools.t1Lib import T1Font


def coords(points):
    """((1, 2), (3, 4)) -> '1.000,2.000,3.000,4.000'"""
    return ",".join("%.3f,%.3f" % (x, y) for x, y in points)


def path(ops):
    """Recorded pen operations -> the path string above."""
    out = []
    for op, pts in ops:
        if op == "moveTo":
            out.append("M" + coords(pts))
        elif op == "lineTo":
            out.append("L" + coords(pts))
        elif op == "curveTo":
            out.append("C" + coords(pts))
        elif op in ("closePath", "endPath"):
            out.append("Z")
        else:
            out.append(op)
    return ";".join(out)


for file in sys.argv[1:]:
    stem = os.path.splitext(os.path.basename(file))[0]
    glyphs = T1Font(file).getGlyphSet()
    for name in sorted(glyphs.keys()):
        g = glyphs[name]
        rec, box = RecordingPen(), BoundsPen(glyphs)
        try:
            g.draw(rec)
            g.draw(box)
        except Exception as e:  # reported, then compared as a disagreement
            print(stem, name, "ERROR", repr(e).replace(" ", "_"))
            continue
        b = box.bounds or (0, 0, 0, 0)
        print(stem, name, g.width, *("%.6f" % v for v in b), path(rec.value) or "-")
