# Reference rasters for tests/e2e/third_party/texpaint_corpus.sh: page 1 of
# the corpus reference PDFs (Tectonic/XeTeX, box 0 shipped out raw at
# (1in, 1in)) rendered by macOS CoreGraphics, an independent PDF/CFF
# renderer (antialiased, no font smoothing, no hinting of PDF fonts).
#
# The page is drawn so that the box's reference point (left end of its
# baseline: x = 1in, y = 1in + ht from the top) lands on a pixel corner,
# as texpaint places it. Output per sample: OUT/<id>.ppm, RGB on white
# (device RGB as CoreGraphics blends it, colours kept), cropped to the box
# plus MARGIN_PT on every side, with a header comment "# ref RX RY" giving
# the reference point's pixel corner in the crop.
#
# Width correction: xdvipdfmx writes each font's /Widths as whole
# thousandths of an em (cmmi10 comma: TFM 277.779 -> 277) but computes
# its TJ kerns as if the advances were the exact TFM widths, so within a
# text run the PDF's glyphs fall behind TeX's positions by the truncated
# fractions (llm-0246: 0.089pt = 0.25 px at 2.8 px/pt by its last glyph).
# Before rendering, page 1's /Widths are replaced by the exact TFM widths
# (TFM_DIR/<font>.tfm, font from /BaseFont); the TJ arrays are kept.
#
# CMYK correction: dvips colour specials in CMYK (xcolor's yellow is
# `cmyk 0 0 1 0`) become DeviceCMYK operators (`k`/`K`) in the PDF, which
# CoreGraphics colour-manages through a CMYK profile (yellow -> 255 241 1).
# TeX's colour semantics are PostScript's on an RGB device (PLRM
# setcmykcolor: r = 1 - min(1, c + k), …; xcolor converts cmyk -> rgb the
# same way), so page 1's `c m y k k`/`K` are rewritten to that `rg`/`RG`.
#
# Usage: python3 -E texpaint_reference.py CORPUS_DIR TFM_DIR OUT_DIR PX_PER_PT [ID,ID]
# Example: texpaint_reference.py tex-ref/corpus crates/texbundle/assets/tex/TeXfonts /tmp/ref 8 -> 669 PPMs
import io
import json
import math
import os
import re
import struct
import sys

import numpy
import Quartz
from pypdf import PdfReader, PdfWriter
from pypdf.generic import ArrayObject, FloatObject, NameObject

MARGIN_PT = 30.0
BP_PER_PT = 72.0 / 72.27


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


def normalized_pdf(pdf, tfm_dir, cache):
    """PDF file -> PDF bytes whose page 1 has the exact TFM /Widths and
    CMYK colours as PostScript's RGB (see the header)."""
    writer = PdfWriter(clone_from=PdfReader(pdf))
    page = writer.pages[0]
    contents = page.get_contents()
    if contents is not None:
        data = contents.get_data()
        fixed = CMYK_OP.sub(cmyk_as_rgb, data)
        if fixed != data:
            contents.set_data(fixed)
            page.replace_contents(contents)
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


def render(pdf_bytes, out, ppt, wd, ht, dp):
    """Page 1 of a PDF -> PPM (RGB) at ppt pixels per TeX pt around the box (sizes in pt)."""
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
    ref_x = 72.0
    ref_y = media.size.height - (72.0 + ht * BP_PER_PT)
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
    # Bitmap y is up from the bottom row: the reference point goes to
    # (rx, height - ry).
    Quartz.CGContextTranslateCTM(ctx, rx - ref_x * s, (height - ry) - ref_y * s)
    Quartz.CGContextScaleCTM(ctx, s, s)
    Quartz.CGContextDrawPDFPage(ctx, page)
    data = Quartz.CGBitmapContextGetData(ctx)
    rgbx = numpy.frombuffer(data.as_buffer(width * height * 4), dtype=numpy.uint8)
    rgb = rgbx.reshape(-1, 4)[:, :3]
    with open(out, "wb") as f:
        f.write(b"P6\n# ref %d %d\n%d %d\n255\n" % (rx, ry, width, height))
        f.write(numpy.ascontiguousarray(rgb).tobytes())


def main():
    corpus, tfm_dir, out_dir, ppt = sys.argv[1], sys.argv[2], sys.argv[3], float(sys.argv[4])
    only = set(sys.argv[5].split(",")) if len(sys.argv) > 5 else None
    tfm_cache = {}
    os.makedirs(out_dir, exist_ok=True)
    styles = {}
    with open(os.path.join(corpus, "corpus.jsonl")) as f:
        for line in f:
            if line.strip():
                v = json.loads(line)
                styles[v["id"]] = v["source_style"]
    n = 0
    with open(os.path.join(corpus, "reference.jsonl")) as f:
        for line in f:
            if not line.strip():
                continue
            v = json.loads(line)
            sid = v["id"]
            if styles.get(sid) not in ("llm", "paper") or not v.get("ok"):
                continue
            if only and sid not in only:
                continue
            pdf = os.path.join(corpus, "ref", "pdf", sid + ".pdf")
            if not os.path.exists(pdf):
                continue
            box = v["box"]
            render(normalized_pdf(pdf, tfm_dir, tfm_cache), os.path.join(out_dir, sid + ".ppm"), ppt,
                   box["wd_sp"] / 65536.0, box["ht_sp"] / 65536.0, box["dp_sp"] / 65536.0)
            n += 1
    print("reference rasters: %d" % n)


main()
