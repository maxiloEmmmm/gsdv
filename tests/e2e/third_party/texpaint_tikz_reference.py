# Reference rasters for tests/e2e/third_party/texpaint_tikz.sh: every
# picture of a TikZ corpus (~/.cache/gsdv-work/tex-ref/tikz, tikz-driver)
# typeset by Tectonic (XeTeX) with the corpus's dvipdfmx preamble (texmath's
# TIKZ_PREAMBLE with PGF's pgfsys-dvipdfmx.def) into a PDF, and page 1
# rendered by macOS CoreGraphics, an independent PDF renderer (shadings,
# patterns, soft masks, transparency groups, blend modes, Type 1 fonts).
#
# Placement as texmath's Mode::Text and the corpus reference
# (tools/run_reference.py): \setbox0\hbox{\texmathinput snip
# \texmathfence\unskip}. The box is shipped out with LaTeX's \shipout,
# whose shipout/background hook adds PGF's page boxes (pgfutil-latex.def:
# \pgfutil@abe, \pgfutil@abb, \pgfutil@abc, the page resources and the
# named objects -- patterns, shadings, fadings, ExtGStates -- that
# pgfsys-dvipdfmx.def defines there), on a 150in square page, kerned
# 10in right and down inside the shipped box so that ink far left of or
# above the box is still on the page: its reference point is at
# (1in + 10in, 1in + 10in + ht). \hoffset and \voffset stay 0: PGF
# positions the form XObjects of its shadings in the page boxes by them,
# and with xdvipdfmx a nonzero \hoffset moves radial shadings out of
# their form's BBox (they vanish).
#
# Raster: the box's reference point (left end of its baseline) lands on a
# pixel corner, as texpaint places it; RGB on white, rendered over the box
# plus MARGIN_PT on every side to find the ink, then the ink plus
# CROP_BORDER pixels drawn again at SUPERSAMPLE x the resolution and
# box-averaged, as tests/e2e/third_party/texpaint_stroke.py does:
# CoreGraphics' antialiasing is not exact area for sub-pixel features (a
# 0.4 px line at 45° measured [0.098, 0.369, 0.098] down a column, exact
# area [0.04, 0.486, 0.04]), texpaint's rasterizer is; TikZ's help lines
# are 0.8 px wide at 4 px/pt. `0 w` (the thinnest line, which CoreGraphics
# draws one device pixel wide, as texpaint does) is rewritten as a line
# one gate pixel wide (BP_PER_PT / PX_PER_PT bp; PGF sets line widths in
# the picture's unscaled space), so that supersampling keeps it. Curves
# stroked with a dash pattern are written as chords of FLAT_CHORD bp, as
# texpaint_stroke.py does: CoreGraphics measures dash lengths on a coarse
# flattening (measured there: dashes up to 0.5 bp late within a quarter
# circle of radius 14 bp; tikz-230, a dashed half circle of 1 cm, ends
# 1 px off and scores 0.924 against CoreGraphics' own curve, 0.993
# against the chords; chord error <= 0.02 bp). Header comment "# ref RX RY" giving the
# reference point's pixel corner in the crop (format of
# texpaint_reference.py). Corrections before rendering, as
# texpaint_reference.py explains them: the fonts' /Widths become the exact
# TFM widths, and DeviceCMYK operators (`k`, `K`, in the page and in its
# form XObjects and patterns) become PostScript's RGB. And the page's
# tiling patterns are anchored at the box's reference point: a pattern's
# /Matrix maps to the page's default space, so its tiles' phase depends
# on where the box sits on the page; texmath's model (README, "PGF
# driver") maps it to the space of the box's reference point, which is
# where texpaint anchors the tiles.
#
# Tectonic's PDF is kept per sample under CORPUS/work/pdf-dvipdfmx/<id>
# and reused while its document and snippet are unchanged.
#
# Usage: python3 -E texpaint_tikz_reference.py CORPUS_DIR PGF_FLAT TFM_DIR OUT_DIR PX_PER_PT [--jobs N] [--only ID,ID]
# Example: texpaint_tikz_reference.py tex-ref/tikz tex-ref/tikz/work/pgf-flat tex-ref/latex/TeXfonts /tmp/ref 4
#   -> /tmp/ref/tikz-001.ppm ... and "reference rasters: 241/241"
import concurrent.futures
import io
import json
import math
import os
import pathlib
import re
import shutil
import struct
import subprocess
import sys

import numpy
import Quartz
from pypdf import PdfReader, PdfWriter
from pypdf.generic import ArrayObject, FloatObject, NameObject

# Rendered around the box (ink of overlays and far-reaching arrows lies
# outside it), then cropped to the ink plus CROP_BORDER pixels.
MARGIN_PT = 200.0
CROP_BORDER = 8
# The crop is drawn at SUPERSAMPLE x the resolution and box-averaged.
SUPERSAMPLE = 4
# Chord length (bp) of dashed curves in the reference.
FLAT_CHORD = 0.4
BP_PER_PT = 72.0 / 72.27
# The box's top-left corner on the page: 1in (DVI origin) + OFFSET_IN.
OFFSET_IN = 10.0
PAGE_IN = 150.0

BODY = r"""\begin{document}
\makeatletter
\global\let\texmathinput\@@input
\outer\gdef\texmathfence{}
\makeatother
\setbox0\hbox{\texmathinput snip \texmathfence\unskip}
\immediate\write16{TIKZBOX \number\wd0 \space\number\ht0 \space\number\dp0}
\hoffset=0pt \voffset=0pt
\paperwidth=%(page)sin \paperheight=%(page)sin
\pdfpagewidth=%(page)sin \pdfpageheight=%(page)sin
\shipout\hbox{\kern%(off)sin\vbox{\kern%(off)sin\box0}}
\end{document}
""" % {"off": OFFSET_IN, "page": PAGE_IN}


def tfm_widths(path):
    """TFM file -> {code: width in thousandths of an em} (tftopl §20-§24 layout)."""
    tfm = open(path, "rb").read()
    lf, lh, bc, ec = struct.unpack(">4H", tfm[0:8])
    ci = 24 + lh * 4
    wbase = ci + (ec - bc + 1) * 4
    out = {}
    for code in range(bc, ec + 1):
        wi = tfm[ci + (code - bc) * 4]
        if wi:
            (fw,) = struct.unpack(">i", tfm[wbase + wi * 4: wbase + wi * 4 + 4])
            out[code] = fw / 2.0 ** 20 * 1000.0
    return out


NUM = rb"(-?(?:\d+\.?\d*|\.\d+))"
CMYK_OP = re.compile(rb"(?<![\w.\-])" + rb"\s+".join([NUM] * 4) + rb"\s+([kK])(?![\w])")


def cmyk_as_rgb(m):
    """Regex match of `c m y k k|K` -> PostScript's RGB `r g b rg|RG`."""
    c, mg, y, k = (float(m.group(i)) for i in range(1, 5))
    rgb = [1.0 - min(1.0, v + k) for v in (c, mg, y)]
    op = b"rg" if m.group(5) == b"k" else b"RG"
    return b" ".join(b"%.5g" % v for v in rgb) + b" " + op


HAIRLINE_OP = re.compile(rb"(?<![\w.\-])(?:0+\.?0*|\.0+)\s+w(?![\w])")


DELIMS = b"()<>[]{}/%"


def tokens(data):
    """Content stream bytes -> its tokens as byte strings (numbers,
    operators, names, `[`, `]`, strings, hex strings and dictionaries
    kept whole). Example: b"[1 2] 0 d" -> [b"[", b"1", b"2", b"]", b"0", b"d"]."""
    out, i, n = [], 0, len(data)
    while i < n:
        c = data[i:i + 1]
        if c.isspace():
            i += 1
        elif c == b"(":
            depth, j = 0, i
            while j < n:
                ch = data[j:j + 1]
                if ch == b"\\":
                    j += 2
                    continue
                depth += {b"(": 1, b")": -1}.get(ch, 0)
                j += 1
                if depth == 0:
                    break
            out.append(data[i:j])
            i = j
        elif data[i:i + 2] in (b"<<", b">>"):
            out.append(data[i:i + 2])
            i += 2
        elif c == b"<":
            j = data.index(b">", i) + 1
            out.append(data[i:j])
            i = j
        elif c in (b"[", b"]", b"{", b"}"):
            out.append(c)
            i += 1
        else:
            j = i + 1
            while j < n and not data[j:j + 1].isspace() and data[j:j + 1] not in DELIMS:
                j += 1
            out.append(data[i:j])
            i = j
    return out


def flatten_dashed(data):
    """Content stream bytes -> the same with every curve (`c`, `v`, `y`)
    drawn while a dash pattern is set written as straight chords of about
    FLAT_CHORD bp (see the header); unchanged when nothing is dashed."""
    toks = tokens(data)
    if b"d" not in toks:
        return data
    out, args = [], []
    dashed, saved = False, []
    cur, start = (0.0, 0.0), (0.0, 0.0)
    arr_depth = 0
    for t in toks:
        if t == b"[":
            arr_depth += 1
        if arr_depth or t[:1] in b"(</" or t == b"<<" or t == b">>" or \
                re.fullmatch(rb"[+-]?(\d+\.?\d*|\.\d+)", t):
            args.append(t)
            if t == b"]":
                arr_depth -= 1
            continue
        op = t
        nums = []
        for a in args:
            try:
                nums.append(float(a))
            except ValueError:
                nums = None
                break
        if op == b"q":
            saved.append(dashed)
        elif op == b"Q":
            dashed = saved.pop() if saved else False
        elif op == b"d":
            dashed = len(args) > 3  # `[` a ... `]` phase
        if op in (b"m", b"l") and nums and len(nums) == 2:
            cur = (nums[0], nums[1])
            if op == b"m":
                start = cur
        elif op == b"h":
            cur = start
        elif op in (b"c", b"v", b"y") and nums is not None and len(nums) in (4, 6):
            if op == b"c":
                c1, c2, p3 = nums[0:2], nums[2:4], nums[4:6]
            elif op == b"v":
                c1, c2, p3 = cur, nums[0:2], nums[2:4]
            else:
                c1, c2, p3 = nums[0:2], nums[2:4], nums[2:4]
            if dashed:
                t_ = numpy.linspace(0.0, 1.0, 65)[:, None]
                pts = bezier(cur, c1, c2, p3, t_)
                length = numpy.hypot(*numpy.diff(pts, axis=0).T).sum()
                k = max(1, int(math.ceil(length / FLAT_CHORD)))
                pts = bezier(cur, c1, c2, p3, numpy.linspace(0.0, 1.0, k + 1)[1:, None])
                for x, y in pts:
                    out.append(b"%.5f %.5f l" % (x, y))
                cur = (p3[0], p3[1])
                args = []
                continue
            cur = (p3[0], p3[1])
        out.append(b" ".join(args + [op]))
        args = []
    out.extend(args)
    return b" ".join(out)


def bezier(p0, p1, p2, p3, t):
    """Points of a cubic at parameters t (column) -> (n, 2) array."""
    p0, p1, p2, p3 = (numpy.array(p, dtype=numpy.float64) for p in (p0, p1, p2, p3))
    u = 1.0 - t
    return u ** 3 * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t ** 3 * p3


def rewrite(data, ppt):
    """Content stream bytes -> CMYK operators as RGB, `0 w` (the thinnest
    line) as a line one gate pixel wide, dashed curves as chords (see the
    header)."""
    data = CMYK_OP.sub(cmyk_as_rgb, data)
    data = HAIRLINE_OP.sub(b"%.6f w" % (BP_PER_PT / ppt), data)
    return flatten_dashed(data)


def fix_stream(obj, ppt):
    """A content stream object rewritten in place (`rewrite`)."""
    data = obj.get_data()
    fixed = rewrite(data, ppt)
    if fixed != data:
        obj.set_data(fixed)


def fix_resources(res, seen, ppt):
    """Rewrites CMYK in the form XObjects and patterns of a resource
    dictionary, recursively (each object once)."""
    if res is None:
        return
    res = res.get_object()
    for kind in ("/XObject", "/Pattern"):
        d = res.get(kind)
        if d is None:
            continue
        for ref in d.get_object().values():
            o = ref.get_object()
            key = id(o)
            if key in seen or not hasattr(o, "get_data"):
                continue
            seen.add(key)
            fix_stream(o, ppt)
            fix_resources(o.get("/Resources"), seen, ppt)


def anchor_patterns(res, rx, ry):
    """Moves the /Matrix of the page's patterns by (rx, ry): pattern space
    then maps to the space whose origin is the box's reference point."""
    if res is None:
        return
    pats = res.get_object().get("/Pattern")
    if pats is None:
        return
    for ref in pats.get_object().values():
        pat = ref.get_object()
        m = [float(v) for v in pat.get("/Matrix", [1, 0, 0, 1, 0, 0])]
        m[4] += rx
        m[5] += ry
        pat[NameObject("/Matrix")] = ArrayObject(FloatObject(round(v, 6)) for v in m)


def normalized_pdf(pdf, tfm_dir, cache, ht, ppt):
    """PDF file -> PDF bytes whose page 1 has the exact TFM /Widths,
    CMYK colours as PostScript's RGB and patterns anchored at the box's
    reference point (see the header); `ht` the box's height in pt."""
    writer = PdfWriter(clone_from=PdfReader(pdf))
    page = writer.pages[0]
    media_h = float(page.mediabox.height)
    anchor_patterns(page.get("/Resources"), 72.0 * (1.0 + OFFSET_IN),
                    media_h - (72.0 * (1.0 + OFFSET_IN) + ht * BP_PER_PT))
    contents = page.get_contents()
    if contents is not None:
        data = contents.get_data()
        fixed = rewrite(data, ppt)
        if fixed != data:
            contents.set_data(fixed)
            page.replace_contents(contents)
    fix_resources(page.get("/Resources"), set(), ppt)
    fonts = page.get("/Resources", {}).get("/Font", {})
    for ref in fonts.values():
        font = ref.get_object()
        if "/Widths" not in font:
            continue
        name = str(font["/BaseFont"]).lstrip("/").split("+")[-1].lower()
        path = os.path.join(tfm_dir, name + ".tfm")
        if name not in cache:
            cache[name] = tfm_widths(path) if os.path.exists(path) else None
        widths = cache[name]
        if widths is None:
            continue
        first, last = int(font["/FirstChar"]), int(font["/LastChar"])
        old = list(font["/Widths"])
        font[NameObject("/Widths")] = ArrayObject(
            FloatObject(round(widths.get(c, float(old[c - first])), 5)) for c in range(first, last + 1)
        )
    buf = io.BytesIO()
    writer.write(buf)
    return buf.getvalue()


def draw(page, ref, s, width, height, rx, ry):
    """Page -> RGB array (height, width, 3) at s pixels per bp, the PDF
    point `ref` on the pixel corner (rx, ry) (y down from the top row)."""
    cs = Quartz.CGColorSpaceCreateDeviceRGB()
    ctx = Quartz.CGBitmapContextCreate(
        None, width, height, 8, width * 4, cs, Quartz.kCGImageAlphaNoneSkipLast
    )
    Quartz.CGContextSetRGBFillColor(ctx, 1, 1, 1, 1)
    Quartz.CGContextFillRect(ctx, Quartz.CGRectMake(0, 0, width, height))
    Quartz.CGContextSetShouldAntialias(ctx, True)
    Quartz.CGContextSetAllowsFontSmoothing(ctx, False)
    Quartz.CGContextSetShouldSmoothFonts(ctx, False)
    Quartz.CGContextSetAllowsFontSubpixelPositioning(ctx, True)
    Quartz.CGContextSetShouldSubpixelPositionFonts(ctx, True)
    Quartz.CGContextSetAllowsFontSubpixelQuantization(ctx, False)
    Quartz.CGContextSetShouldSubpixelQuantizeFonts(ctx, False)
    # Bitmap y is up from the bottom row: the point goes to (rx, height - ry).
    Quartz.CGContextTranslateCTM(ctx, rx - ref[0] * s, (height - ry) - ref[1] * s)
    Quartz.CGContextScaleCTM(ctx, s, s)
    Quartz.CGContextDrawPDFPage(ctx, page)
    data = Quartz.CGBitmapContextGetData(ctx)
    rgbx = numpy.frombuffer(data.as_buffer(width * height * 4), dtype=numpy.uint8)
    return rgbx.reshape(height, width, 4)[:, :, :3].copy()


def render(pdf_bytes, out, ppt, wd, ht, dp):
    """Page 1 of a PDF -> PPM (RGB) at ppt pixels per TeX pt around the
    shipped box (sizes in pt, `ht` of the shipped box): the ink found at
    ppt, then drawn at SUPERSAMPLE x ppt and box-averaged (see the header)."""
    provider = Quartz.CGDataProviderCreateWithCFData(pdf_bytes)
    doc = Quartz.CGPDFDocumentCreateWithProvider(provider)
    page = Quartz.CGPDFDocumentGetPage(doc, 1)
    media = Quartz.CGPDFPageGetBoxRect(page, Quartz.kCGPDFMediaBox)
    s = ppt / BP_PER_PT  # pixels per bp
    width = int(math.ceil((max(wd, 0.0) + 2 * MARGIN_PT) * ppt))
    height = int(math.ceil((max(ht + dp, 0.0) + 2 * MARGIN_PT) * ppt))
    rx = int(math.ceil(MARGIN_PT * ppt))
    ry = int(math.ceil((max(ht, 0.0) + MARGIN_PT) * ppt))
    # Reference point in PDF user space (origin bottom-left, y up).
    ref = (72.0 * (1.0 + OFFSET_IN),
           media.size.height - (72.0 * (1.0 + OFFSET_IN) + ht * BP_PER_PT))
    rgb = draw(page, ref, s, width, height, rx, ry)
    # The crop: the ink plus CROP_BORDER pixels (the whole margin when
    # there is no ink).
    ink = numpy.argwhere(rgb.min(axis=2) < 255)
    if len(ink):
        (y0, x0), (y1, x1) = ink.min(axis=0), ink.max(axis=0) + 1
        x0, y0 = max(0, x0 - CROP_BORDER), max(0, y0 - CROP_BORDER)
        x1, y1 = min(width, x1 + CROP_BORDER), min(height, y1 + CROP_BORDER)
        k = SUPERSAMPLE
        w, h = x1 - x0, y1 - y0
        hi = draw(page, ref, s * k, w * k, h * k, (rx - x0) * k, (ry - y0) * k)
        lo = hi.reshape(h, k, w, k, 3).astype(numpy.float64).mean(axis=(1, 3))
        rgb, rx, ry = numpy.rint(lo).astype(numpy.uint8), rx - x0, ry - y0
    with open(out, "wb") as f:
        f.write(b"P6\n# ref %d %d\n%d %d\n255\n" % (rx, ry, rgb.shape[1], rgb.shape[0]))
        f.write(numpy.ascontiguousarray(rgb).tobytes())


def typeset(sample, preamble, pgf, workroot):
    """One sample through Tectonic -> (pdf path, shipped box (wd, ht, dp)
    in sp) or an error text."""
    wd = workroot / sample["id"]
    doc = preamble + BODY
    pdf = wd / "doc.pdf"
    reuse = (pdf.exists() and (wd / "doc.tex").read_text() == doc
             and (wd / "snip.tex").read_text() == sample["tex"])
    if not reuse:
        if wd.exists():
            shutil.rmtree(wd)
        wd.mkdir(parents=True)
        (wd / "snip.tex").write_text(sample["tex"])
        (wd / "doc.tex").write_text(doc)
        proc = subprocess.run(
            ["tectonic", "-X", "compile", "-Z", f"search-path={pgf}",
             "--outfmt", "pdf", "--keep-logs", "--reruns", "0", "doc.tex"],
            cwd=wd, capture_output=True, text=True, timeout=300)
        if proc.returncode != 0 and pdf.exists():
            pdf.unlink()
    log = (wd / "doc.log").read_text(errors="replace") if (wd / "doc.log").exists() else ""
    m = re.search(r"^TIKZBOX (-?\d+) (-?\d+) (-?\d+)$", log, re.M)
    if not pdf.exists() or m is None:
        errs = [l for l in log.splitlines() if l.startswith("! ")]
        return None, errs[0] if errs else "tectonic failed"
    return pdf, tuple(int(g) for g in m.groups())


def main():
    args = sys.argv[1:]
    jobs, only = 8, None
    if "--jobs" in args:
        i = args.index("--jobs")
        jobs = int(args[i + 1])
        del args[i:i + 2]
    if "--only" in args:
        i = args.index("--only")
        only = set(args[i + 1].split(","))
        del args[i:i + 2]
    corpus, pgf, tfm_dir, out_dir, ppt = (pathlib.Path(args[0]), os.path.abspath(args[1]),
                                          args[2], args[3], float(args[4]))
    meta = json.loads((corpus / "reference-dvipdfmx.jsonl").open().readline())
    preamble = meta["preamble"]
    samples = [json.loads(l) for l in (corpus / "corpus.jsonl").read_text().splitlines() if l.strip()]
    if only:
        samples = [s for s in samples if s["id"] in only]
    workroot = corpus / "work" / "pdf-dvipdfmx"
    os.makedirs(out_dir, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        typeset_all = list(ex.map(lambda s: typeset(s, preamble, pgf, workroot), samples))
    tfm_cache = {}
    n, bad = 0, []
    for s, (pdf, dims) in zip(samples, typeset_all):
        if pdf is None:
            bad.append("%s: %s" % (s["id"], dims))
            continue
        w, h, d = (v / 65536.0 for v in dims)
        render(normalized_pdf(str(pdf), tfm_dir, tfm_cache, h, ppt), os.path.join(out_dir, s["id"] + ".ppm"),
               ppt, w, h, d)
        n += 1
    print("reference rasters: %d/%d" % (n, len(samples)))
    for b in bad:
        print("  " + b)


main()
