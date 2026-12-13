# Stroke test sheet for tests/e2e/third_party/texpaint_stroke.sh: the
# cases (PDF content streams), their CoreGraphics reference rasters and
# the comparison with texpaint's rasters. CoreGraphics is the reference
# only (diffing); nothing here ships.
#
# Case file: one case per line, "ID<TAB>WIDTH_BP HEIGHT_BP<TAB>CONTENT
# [<TAB>REFERENCE]", CONTENT a PDF content stream on one line using
# w J j M d m l c v y h re S s n q Q and diagonal cm (texpaint's Transform
# has no rotation). texpaint draws CONTENT; CoreGraphics draws REFERENCE
# when given, else CONTENT. REFERENCE is the same drawing where
# CoreGraphics itself is not exact or differs on purpose:
#   - dashes along curves: CoreGraphics measures arc length on a coarse
#     flattening (measured: dashes up to 0.5 bp late within a quarter
#     circle of radius 14 bp), so the reference strokes the curve as a
#     polyline of chords FLAT_CHORD long (chord error <= 0.02 bp, length
#     error ~1e-4; CoreGraphics itself mis-dashes polylines of chords
#     shorter than ~0.1 bp: gaps shrink);
#   - hairlines (`0 w`): drawn by CoreGraphics as exactly one device pixel
#     (checked here: `0 w` vs the reference at the gate resolution); the
#     reference is that pixel-wide line, so it can be supersampled;
#   - degenerate subpath with square caps: ISO 32000-1 §8.5.3.2 paints a
#     degenerate subpath only with round caps; CoreGraphics deviates and
#     draws a square turned 45°. texpaint follows the spec (no ink), so
#     the reference is the same subpath with butt caps, which CoreGraphics
#     does not paint either: no ink expected.
# Rasters: 8-bit PGM (P5), coverage (255 = ink), PX_PER_BP pixels per bp,
# y down, page origin at the bottom-left as PDF. The reference is drawn
# at SUPERSAMPLE x the resolution and box-averaged: CoreGraphics'
# antialiasing is not exact area for sub-pixel features (a 0.4 px line
# at 45° measured [0.098, 0.369, 0.098] down a column, exact area
# [0.04, 0.486, 0.04]); texpaint's rasterizer is exact area.
#
# Usage:
#   python3 -E texpaint_stroke.py cases CASES            -> writes the case file
#   python3 -E texpaint_stroke.py reference CASES DIR PX  -> DIR/<id>.pgm by CoreGraphics
#   python3 -E texpaint_stroke.py compare CASES REF OURS DIFF MIN_IOU MAX_BBOX
#       -> per-case weighted IoU and ink-bbox difference, diff images of
#          failures (red: reference only, blue: ours only); exit 1 on failure.
import math
import os
import sys

import numpy
import Quartz

SUPERSAMPLE = 4
FLAT_CHORD = 0.4


def num(v):
    """A number in PDF syntax (no exponent). Example: 3.55e-15 -> "0"."""
    s = ("%.5f" % v).rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def pt(p):
    """(x, y) -> "x y"."""
    return "%s %s" % (num(p[0]), num(p[1]))


def path(ops, flat=False):
    """Path ops [("m", p), ("l", p), ("c", c1, c2, p), ("h",)] -> content;
    `flat` writes every cubic as straight chords of equal arc length,
    about FLAT_CHORD bp each."""
    out = []
    cur = (0.0, 0.0)
    start = cur
    for op in ops:
        if op[0] == "m":
            out.append(pt(op[1]) + " m")
            cur = start = op[1]
        elif op[0] == "l":
            out.append(pt(op[1]) + " l")
            cur = op[1]
        elif op[0] == "c":
            c1, c2, p3 = op[1], op[2], op[3]
            if flat:
                t = numpy.linspace(0.0, 1.0, 20001)[:, None]
                u = 1 - t
                dense = (u ** 3 * numpy.array(cur) + 3 * u * u * t * numpy.array(c1)
                         + 3 * u * t * t * numpy.array(c2) + t ** 3 * numpy.array(p3))
                cum = numpy.concatenate([[0.0], numpy.cumsum(numpy.hypot(*numpy.diff(dense, axis=0).T))])
                n = max(1, int(round(cum[-1] / FLAT_CHORD)))
                for i in range(1, n + 1):
                    at = cum[-1] * i / n
                    out.append(pt((numpy.interp(at, cum, dense[:, 0]), numpy.interp(at, cum, dense[:, 1]))) + " l")
            else:
                out.append("%s %s %s c" % (pt(c1), pt(c2), pt(p3)))
            cur = p3
        elif op[0] == "h":
            out.append("h")
            cur = start
    return " ".join(out)


def poly(pts):
    """[(x, y), ...] -> "x y m x y l ..." path construction."""
    return path([("m", pts[0])] + [("l", p) for p in pts[1:]])


def circle_ops(cx, cy, r):
    """A circle as four cubics, closed."""
    k = 0.5522847498 * r
    return [
        ("m", (cx + r, cy)),
        ("c", (cx + r, cy + k), (cx + k, cy + r), (cx, cy + r)),
        ("c", (cx - k, cy + r), (cx - r, cy + k), (cx - r, cy)),
        ("c", (cx - r, cy - k), (cx - k, cy - r), (cx, cy - r)),
        ("c", (cx + k, cy - r), (cx + r, cy - k), (cx + r, cy)),
        ("h",),
    ]


def circle(cx, cy, r):
    """A circle as four cubics, closed: "m c c c c h"."""
    return path(circle_ops(cx, cy, r))


def vee(cx, cy, phi_deg, arm):
    """Two arms meeting at (cx, cy) at interior angle phi, opening left."""
    a = math.radians(phi_deg) / 2
    return poly([
        (cx - arm * math.cos(a), cy + arm * math.sin(a)),
        (cx, cy),
        (cx - arm * math.cos(a), cy - arm * math.sin(a)),
    ])


def cases():
    """The sheet: [(id, w, h, content, reference or None)], >= 60 cases."""
    out = []

    def add(cid, content, w=60, h=40, ref=None):
        out.append((cid, w, h, content, ref))

    zig = poly([(8, 8), (22, 32), (34, 10), (52, 30)])
    caps = {"butt": 0, "round": 1, "square": 2}
    joins = {"miter": 0, "round": 1, "bevel": 2}
    # Caps x joins on an open zigzag.
    for cn, c in caps.items():
        for jn, j in joins.items():
            add("zig-%s-%s" % (cn, jn), "6 w %d J %d j %s S" % (c, j, zig))
    # Miter limits around their switch angles (2·asin(1/limit)).
    for limit, angles in [(1, [60, 120]), (2, [50, 70]), (4, [25, 35]), (10, [9, 14]), (30, [3, 5])]:
        for phi in angles:
            add("miter-M%g-%gdeg" % (limit, phi), "4 w 0 j %g M %s S" % (limit, vee(48, 20, phi, 40)))
    # Closed versus open.
    for jn, j in joins.items():
        add("rect-re-%s" % jn, "6 w %d j 10 8 40 24 re S" % j)
        add("tri-h-%s" % jn, "6 w %d j 0 J %s h S" % (j, poly([(10, 8), (50, 12), (24, 34)])))
        add("tri-open-%s" % jn, "6 w %d j 0 J %s S" % (j, poly([(10, 8), (50, 12), (24, 34), (10, 8)])))
    add("tri-s-op", "5 w 0 j %s s" % poly([(10, 8), (50, 12), (24, 34)]))
    add("closed-curve-miter", "6 w 0 j 10 10 m 50 10 l 50 40 10 0 10 30 c h S")
    # Dashes.
    line = poly([(6, 20), (54, 20)])
    add("dash-6-3", "4 w [6 3] 0 d %s S" % line)
    add("dash-6-3-ph4", "4 w [6 3] 4 d %s S" % line)
    add("dash-ph-over-period", "4 w [6 3] 23 d %s S" % line)
    add("dash-odd-1", "4 w [5] 0 d %s S" % line)
    add("dash-odd-3", "4 w [4 2 1] 0 d %s S" % line)
    add("dash-zero-round", "4 w 1 J [0 6] 0 d %s S" % line)
    add("dash-zero-square-diag", "3 w 2 J [0 7] 0 d %s S" % poly([(6, 6), (54, 34)]))
    add("dash-zero-butt", "4 w 0 J [0 6] 1 d 6 30 m 54 30 l S 1 J 6 10 m 54 10 l S")
    add("dash-round-caps", "4 w 1 J [5 5] 0 d %s S" % zig)
    add("dash-corner-miter", "5 w 0 j [20 4] 0 d %s S" % zig)
    add("dash-closed-rect", "4 w 0 j [9 4] 0 d 10 8 40 24 re S")
    add("dash-closed-start", "5 w 0 j 0 J [70 4] 0 d 10 8 m 50 8 l 50 32 l 10 32 l h S")
    circ = circle_ops(30, 20, 14)
    add("dash-circle", "3 w [4 3] 0 d %s S" % path(circ), ref="3 w [4 3] 0 d %s S" % path(circ, True))
    s_ops = [("m", (6, 6)), ("c", (20, 50), (40, -20), (54, 34))]
    for cid, style in [("dash-curve-round", "3 w 1 J [6 4] 2 d"), ("dash-curve-zero", "3 w 1 J [0 5] 0 d"),
                       ("dash-curve-square-zero", "3 w 2 J [0 5] 1 d")]:
        add(cid, "%s %s S" % (style, path(s_ops)), ref="%s %s S" % (style, path(s_ops, True)))
    add("dash-empty-solid", "4 w [] 0 d %s S" % line)
    # Curves.
    add("circle-thin", "1 w %s S" % circle(30, 20, 14))
    add("circle-wide", "8 w %s S" % circle(30, 20, 12))
    add("s-curve-butt", "6 w 0 J 6 6 m 20 50 40 -20 54 34 c S")
    add("s-curve-round", "6 w 1 J 6 6 m 20 50 40 -20 54 34 c S")
    add("s-curve-square", "6 w 2 J 6 6 m 20 50 40 -20 54 34 c S")
    add("loop-cubic", "3 w 10 8 m 60 40 0 40 50 8 c S")
    add("cusp-cubic", "3 w 1 J 8 10 m 52 34 8 34 52 10 c S")
    add("cusp-cubic-wide", "8 w 0 J 8 8 m 52 34 8 34 52 8 c S")
    add("tight-wide", "14 w 0 J 16 12 m 16 26 34 26 34 12 c S")
    add("tight-wide-round", "14 w 1 J 1 j 16 12 m 16 26 34 26 34 12 c 44 12 l S")
    add("curve-line-miter", "5 w 0 j 8 8 m 8 30 30 30 30 20 c 52 8 l S")
    add("curve-line-bevel", "5 w 2 j 8 8 m 8 30 30 30 30 20 c 52 8 l S")
    add("curve-v-y-ops", "4 w 1 J 8 8 m 30 36 52 8 v 30 20 30 20 y S")
    add("curve-coincident-ctrl", "5 w 2 J 10 10 m 10 10 50 30 50 30 c S")
    add("curve-wide-ends", "16 w 0 J 14 6 m 14 30 46 30 46 6 c S", 60, 50)
    # Widths.
    add("w-tiny-0.1", "0.1 w %s S" % zig)
    add("w-quarter-px", "0.0625 w %s S" % zig)
    add("w-zero-hairline", "0 w %s S" % zig, ref="0.25 w %s S" % zig)
    add("w-zero-curve", "0 w %s S" % circle(30, 20, 14), ref="0.25 w %s S" % circle(30, 20, 14))
    add("w-half", "0.5 w 1 j %s S" % zig)
    add("w-huge", "30 w 1 J 1 j 22 20 m 38 20 l S")
    add("w-huge-miter", "24 w 0 j 2 J 14 20 m 30 32 l 46 20 l S", 60, 60)
    # Degenerate subpaths.
    add("deg-round-ml", "10 w 1 J 30 20 m 30 20 l S")
    add("deg-square-ml", "10 w 2 J 30 20 m 30 20 l S", ref="10 w 0 J 30 20 m 30 20 l S")
    add("deg-butt-ml", "10 w 0 J 30 20 m 30 20 l S 1 w 10 10 m 50 10 l S")
    add("deg-round-mh", "10 w 1 J 30 20 m h S")
    add("deg-lone-m", "10 w 1 J 30 20 m S 1 w 10 10 m 50 10 l S")
    add("zero-seg-middle", "6 w 0 j 10 10 m 30 30 l 30 30 l 50 10 l S")
    add("multi-subpath", "3 w 1 J 8 8 m 20 30 l 12 30 m 50 8 l 30 20 m 52 34 l S")
    # Reversals.
    for jn, j in joins.items():
        add("reverse-%s" % jn, "6 w %d j 0 J 10 20 m 46 20 l 20 20 l S" % j)
    # Non-uniform CTM: the pen is an ellipse.
    add("cm-x2-circle", "q 2 0 0 0.5 0 0 cm 2 w %s S Q" % circle(15, 40, 12))
    add("cm-y2-zig", "q 0.5 0 0 2 0 0 cm 3 w 0 j 2 J %s S Q" % poly([(16, 4), (44, 16), (72, 4), (100, 16)]))
    add("cm-dash", "q 1.5 0 0 0.75 0 0 cm 4 w [6 3] 0 d 1 J %s S Q" % poly([(4, 26), (36, 6)]))
    add("cm-hairline", "q 2 0 0 0.5 0 0 cm 0 w %s S Q" % poly([(4, 10), (26, 70)]),
        ref="0.25 w %s S" % poly([(8, 5), (52, 35)]))
    # Stress: a long polyline with dashes.
    pts = [(4 + i * 0.5, 20 + 14 * math.sin(i * 0.37)) for i in range(100)]
    add("stress-polyline", "1.5 w 1 j %s S" % poly(pts))
    add("stress-dashed", "1.5 w 0 j 1 J [3 1.5] 0.7 d %s S" % poly(pts))
    return out


def write_cases(path_):
    """Writes the case file. Example: CASES -> "id\\tw h\\tcontent[\\tref]" lines."""
    with open(path_, "w") as f:
        for cid, w, h, content, ref in cases():
            f.write("%s\t%d %d\t%s%s\n" % (cid, w, h, content, "\t" + ref if ref else ""))


def read_cases(path_):
    """Case file -> [(id, w, h, content, reference or None)]."""
    out = []
    with open(path_) as f:
        for line in f:
            if line.strip():
                fields = line.rstrip("\n").split("\t")
                w, h = fields[1].split()
                out.append((fields[0], int(w), int(h), fields[2], fields[3] if len(fields) > 3 else None))
    return out


def pdf(w, h, content):
    """A one-page PDF (w x h bp) with the content stream -> bytes."""
    c = content.encode()
    objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Contents 4 0 R /Resources << >> >>" % (w, h),
        b"<< /Length %d >>\nstream\n" % len(c) + c + b"\nendstream",
    ]
    out = b"%PDF-1.4\n"
    offs = []
    for i, o in enumerate(objs):
        offs.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + o + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)
    for o in offs:
        out += b"%010d 00000 n \n" % o
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, xref)
    return out


def render(w, h, content, ppb):
    """The content rendered by CoreGraphics -> coverage in [0, 1] (rows top-down)."""
    doc = Quartz.CGPDFDocumentCreateWithProvider(Quartz.CGDataProviderCreateWithCFData(pdf(w, h, content)))
    page = Quartz.CGPDFDocumentGetPage(doc, 1)
    W, H = int(round(w * ppb)), int(round(h * ppb))
    ctx = Quartz.CGBitmapContextCreate(None, W, H, 8, W, Quartz.CGColorSpaceCreateDeviceGray(), Quartz.kCGImageAlphaNone)
    Quartz.CGContextSetGrayFillColor(ctx, 1, 1)
    Quartz.CGContextFillRect(ctx, Quartz.CGRectMake(0, 0, W, H))
    Quartz.CGContextSetShouldAntialias(ctx, True)
    Quartz.CGContextScaleCTM(ctx, ppb, ppb)
    Quartz.CGContextDrawPDFPage(ctx, page)
    gray = numpy.frombuffer(Quartz.CGBitmapContextGetData(ctx).as_buffer(W * H), dtype=numpy.uint8)
    # The bitmap's first row is the top of the page.
    return 1.0 - gray.reshape(H, W).astype(numpy.float64) / 255.0


def reference(w, h, content, ppb):
    """CoreGraphics at SUPERSAMPLE x ppb, box-averaged to ppb -> uint8 coverage."""
    hi = render(w, h, content, ppb * SUPERSAMPLE)
    H, W = hi.shape[0] // SUPERSAMPLE, hi.shape[1] // SUPERSAMPLE
    lo = hi.reshape(H, SUPERSAMPLE, W, SUPERSAMPLE).mean(axis=(1, 3))
    return numpy.round(lo * 255.0).astype(numpy.uint8)


def soft_iou(a, b):
    """Coverage-weighted IoU of two coverage arrays in [0, 1]."""
    hi = numpy.maximum(a, b).sum()
    return numpy.minimum(a, b).sum() / hi if hi > 0 else 1.0


def write_pgm(path_, a):
    """Coverage array (uint8) -> binary PGM."""
    with open(path_, "wb") as f:
        f.write(b"P5\n%d %d\n255\n" % (a.shape[1], a.shape[0]))
        f.write(numpy.ascontiguousarray(a, dtype=numpy.uint8).tobytes())


def read_pgm(path_):
    """Binary PGM -> uint8 array."""
    data = open(path_, "rb").read()
    parts = data.split(maxsplit=4)
    w, h = int(parts[1]), int(parts[2])
    return numpy.frombuffer(parts[4][: w * h], dtype=numpy.uint8).reshape(h, w)


def bbox(a, at):
    """Ink bounding box (coverage >= at) -> (x0, y0, x1, y1) or None."""
    ys, xs = numpy.nonzero(a >= at)
    if len(xs) == 0:
        return None
    return (int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max()))


def write_references(cases_path, out, ppb):
    """DIR/<id>.pgm for every case; checks that CoreGraphics draws each
    hairline case's `0 w` like its 1-device-pixel reference (IoU >= 0.99
    at ppb, no supersampling). Returns False when a check fails."""
    os.makedirs(out, exist_ok=True)
    ok = True
    for cid, w, h, content, ref in read_cases(cases_path):
        write_pgm(os.path.join(out, cid + ".pgm"), reference(w, h, ref or content, ppb))
        if ref and " 0 w " in " " + content:
            iou = soft_iou(render(w, h, content, ppb), render(w, h, ref, ppb))
            print("hairline check %-20s CoreGraphics 0 w vs 1-px line: IoU %.4f" % (cid, iou))
            ok = ok and iou >= 0.99
    return ok


def compare(cases_path, ref_dir, our_dir, diff_dir, min_iou, max_bbox):
    """Gates every case: weighted IoU >= min_iou, ink bbox within max_bbox px."""
    os.makedirs(diff_dir, exist_ok=True)
    bad = []
    rows = []
    for cid, _, _, _, _ in read_cases(cases_path):
        r = read_pgm(os.path.join(ref_dir, cid + ".pgm")).astype(numpy.float64) / 255.0
        o = read_pgm(os.path.join(our_dir, cid + ".pgm")).astype(numpy.float64) / 255.0
        iou = soft_iou(r, o)
        # Ink at 50% coverage; for lines thinner than a pixel at half
        # their peak coverage (the smaller of the two images').
        at = 0.5 * min(1.0, r.max(), o.max())
        br, bo = bbox(r, at), bbox(o, at)
        if br is None or bo is None:
            bdiff = 0 if br == bo else 99
        else:
            bdiff = max(abs(x - y) for x, y in zip(br, bo))
        ok = iou >= min_iou and bdiff <= max_bbox
        rows.append((iou, cid, bdiff, r.sum(), o.sum(), ok))
        if not ok:
            bad.append(cid)
            # Red: reference only; blue: ours only; black: both.
            img = numpy.full(r.shape + (3,), 255.0)
            img[..., 0] -= 255 * o
            img[..., 1] -= 255 * numpy.maximum(r, o)
            img[..., 2] -= 255 * r
            with open(os.path.join(diff_dir, cid + ".ppm"), "wb") as f:
                f.write(b"P6\n%d %d\n255\n" % (r.shape[1], r.shape[0]))
                f.write(numpy.clip(img, 0, 255).astype(numpy.uint8).tobytes())
    rows.sort()
    for iou, cid, bdiff, ri, oi, ok in rows:
        print("%-5s %-26s IoU %.4f  bbox %2d px  ink ref %9.1f ours %9.1f" % ("ok" if ok else "FAIL", cid, iou, bdiff, ri, oi))
    print("cases %d, IoU >= %.3f and bbox <= %d px: %d/%d, min IoU %.4f" % (
        len(rows), min_iou, max_bbox, len(rows) - len(bad), len(rows), rows[0][0]))
    return not bad


def main():
    cmd = sys.argv[1]
    if cmd == "cases":
        write_cases(sys.argv[2])
    elif cmd == "reference":
        sys.exit(0 if write_references(sys.argv[2], sys.argv[3], float(sys.argv[4])) else 1)
    elif cmd == "compare":
        ok = compare(sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5], float(sys.argv[6]), int(sys.argv[7]))
        sys.exit(0 if ok else 1)
    else:
        sys.exit("unknown command " + cmd)


main()
