# Reference rasters for tests/e2e/third_party/texpaint_corpus.sh: page 1 of
# the corpus reference PDFs (Tectonic/XeTeX, box 0 shipped out raw at
# (1in, 1in)) rendered by macOS CoreGraphics, an independent PDF/CFF
# renderer (antialiased, no font smoothing, no hinting of PDF fonts).
#
# The page is drawn so that the box's reference point (left end of its
# baseline: x = 1in, y = 1in + ht from the top) lands on a pixel corner,
# as texpaint places it. Output per sample: OUT/<id>.pgm, ink as 0..255
# (255 - min(R, G, B), so coloured ink counts fully), cropped to the box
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
# Usage: python3 -E texpaint_reference.py CORPUS_DIR TFM_DIR OUT_DIR PX_PER_PT [ID,ID]
# Example: texpaint_reference.py tex-ref/corpus crates/texbundle/assets/tex/TeXfonts /tmp/ref 8 -> 669 PGMs
import io
import json
import math
import os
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


def exact_widths_pdf(pdf, tfm_dir, cache):
    """PDF file -> PDF bytes whose page-1 fonts have the exact TFM /Widths."""
    writer = PdfWriter(clone_from=PdfReader(pdf))
    fonts = writer.pages[0].get("/Resources", {}).get("/Font", {})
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
    """Page 1 of a PDF -> PGM at ppt pixels per TeX pt around the box (sizes in pt)."""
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
    ink = 255 - rgbx.reshape(-1, 4)[:, :3].min(axis=1)
    with open(out, "wb") as f:
        f.write(b"P5\n# ref %d %d\n%d %d\n255\n" % (rx, ry, width, height))
        f.write(ink.astype(numpy.uint8).tobytes())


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
            render(exact_widths_pdf(pdf, tfm_dir, tfm_cache), os.path.join(out_dir, sid + ".pgm"), ppt,
                   box["wd_sp"] / 65536.0, box["ht_sp"] / 65536.0, box["dp_sp"] / 65536.0)
            n += 1
    print("reference rasters: %d" % n)


main()
