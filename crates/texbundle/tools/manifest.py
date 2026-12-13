"""Writes MANIFEST.tsv for the bundle's assets.

Usage: python3 -I crates/texbundle/tools/manifest.py ASSETS DL
  ASSETS  crates/texbundle/assets (after populate.sh)
  DL      fetch.sh's directory: every TFM must be sha256-identical to one
          in the CTAN archives there (cm, amsfonts, latex-fonts, rsfs-tl),
          which names its package and upstream.
-> ASSETS/MANIFEST.tsv, "N rows"; exits with a message when a TFM has no
upstream copy.

Package and license facts for the LaTeX sources are the table PKG below
(from TeX Live's tlpdb catalogue-license and the files' headers); a new
source file must be added there. Versions come from the files themselves
(\\Provides... lines, \\ExplFileDate).
"""
import hashlib, os, re, sys

if len(sys.argv) != 3:
    raise SystemExit("usage: manifest.py ASSETS DL")
assets, DL = sys.argv[1], sys.argv[2]
BUNDLE = "TeX Live 2022 svn r62885 (Tectonic default bundle v33)"

# source file -> (package, license, upstream)
LATEX = ("latex-base", "LPPL-1.3c", "https://ctan.org/pkg/latex-base")
PKG = {
    "UnicodeData.txt": ("unicode-data", "Unicode-3.0", "https://ctan.org/pkg/unicode-data"),
    "amsbsy.sty": ("amsmath", "LPPL-1.3c", "https://ctan.org/pkg/amsmath"),
    "amsgen.sty": ("amsmath", "LPPL-1.3c", "https://ctan.org/pkg/amsmath"),
    "amsmath.sty": ("amsmath", "LPPL-1.3c", "https://ctan.org/pkg/amsmath"),
    "amsopn.sty": ("amsmath", "LPPL-1.3c", "https://ctan.org/pkg/amsmath"),
    "amstext.sty": ("amsmath", "LPPL-1.3c", "https://ctan.org/pkg/amsmath"),
    "amsfonts.sty": ("amsfonts", "AMS-unmodified", "https://ctan.org/pkg/amsfonts"),
    "amssymb.sty": ("amsfonts", "AMS-unmodified", "https://ctan.org/pkg/amsfonts"),
    "ueuf.fd": ("amsfonts", "AMS-unmodified", "https://ctan.org/pkg/amsfonts"),
    "umsa.fd": ("amsfonts", "AMS-unmodified", "https://ctan.org/pkg/amsfonts"),
    "umsb.fd": ("amsfonts", "AMS-unmodified", "https://ctan.org/pkg/amsfonts"),
    "bm.sty": ("tools", "LPPL-1.3c", "https://ctan.org/pkg/tools"),
    "calc.sty": ("tools", "LPPL-1.3c", "https://ctan.org/pkg/tools"),
    "cancel.sty": ("cancel", "public-domain (Unlicense fallback)", "https://ctan.org/pkg/cancel"),
    "color.cfg": ("graphics-cfg", "CC0-1.0", "https://ctan.org/pkg/graphics-cfg"),
    "dvips.def": ("graphics-def", "LPPL-1.3c", "https://ctan.org/pkg/graphics-def"),
    "graphics.sty": ("graphics", "LPPL-1.3c", "https://ctan.org/pkg/graphics"),
    "graphicx.sty": ("graphics", "LPPL-1.3c", "https://ctan.org/pkg/graphics"),
    "keyval.sty": ("graphics", "LPPL-1.3c", "https://ctan.org/pkg/graphics"),
    "trig.sty": ("graphics", "LPPL-1.3c", "https://ctan.org/pkg/graphics"),
    "expl3-code.tex": ("l3kernel", "LPPL-1.3c", "https://ctan.org/pkg/l3kernel"),
    "expl3.ltx": ("l3kernel", "LPPL-1.3c", "https://ctan.org/pkg/l3kernel"),
    "l3backend-dvips.def": ("l3backend", "LPPL-1.3c", "https://ctan.org/pkg/l3backend"),
    "hyphen.cfg": ("babel", "LPPL-1.3 or later (1.3c)", "https://ctan.org/pkg/babel"),
    "hyphen.tex": ("hyphen-base", "Knuth", "https://ctan.org/pkg/hyphen-base"),
    "latex2e-first-aid-for-external-files.ltx": ("firstaid", "LPPL-1.3c", "https://ctan.org/pkg/firstaid"),
    "mathtools.sty": ("mathtools", "LPPL-1.3c", "https://ctan.org/pkg/mathtools"),
    "mhsetup.sty": ("mathtools", "LPPL-1.3c", "https://ctan.org/pkg/mathtools"),
    "xcolor.sty": ("xcolor", "LPPL-1.3c", "https://ctan.org/pkg/xcolor"),
}
# TFM group -> (package, version, license, upstream archive)
TFM = {
    "cm": ("cm", "CTAN fonts/cm/tfm", "Knuth", "https://mirrors.ctan.org/fonts/cm/tfm.zip"),
    "amsfonts": ("amsfonts", "3.04", "OFL-1.1", "https://mirrors.ctan.org/install/fonts/amsfonts.tds.zip"),
    "latex-fonts": ("latex-fonts", "2009-06-25", "LPPL-1.3c (latex-fonts legal.txt)", "https://mirrors.ctan.org/fonts/latex.zip"),
    "rsfs": ("rsfs", "1998-04-24", "rsfs (README: use/distribute; rename if modified)", "https://mirrors.ctan.org/systems/texlive/tlnet/archive/rsfs.tar.xz"),
}


def sha(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def version(text, name):
    if name == "latex2e-first-aid-for-external-files.ltx" or name == "hyphen.tex":
        m = None
    else:
        m = re.search(r"\\Provides(?:Package|File|Class)\s*\{[^}]*\}%?\s*\[\s*([^\]]+?)\s*\]", text)
    if m and "#" not in m.group(1):
        return " ".join(m.group(1).split())
    m = re.search(r"\\ProvidesExplFile\s*\{[^}]*\}\s*\{([^}]*)\}\s*\{([^}]*)\}", text)
    if m:
        return f"{m.group(1)} {m.group(2)}".strip()
    m = re.search(r"\\def\\ExplFileDate\{([^}]*)\}", text)
    if m:
        return m.group(1)
    if name == "latex2e-first-aid-for-external-files.ltx":
        d = re.search(r"\\def\\LaTeXFirstAidDate\{([^}]*)\}", text).group(1)
        v = re.search(r"\\def\\LaTeXFirstAidVersion\{([^}]*)\}", text).group(1)
        return f"{d} {v}"
    if name == "hyphen.tex":
        return "plain TeX patterns (Knuth)"
    if name == "UnicodeData.txt":
        return "Unicode 14.0.0"
    if PKG.get(name, LATEX) == LATEX:
        return "LaTeX2e 2021-11-15 PL1"
    return "-"


def tfm_group(name):
    fname = name + ".tfm"
    if os.path.exists(os.path.join(DL, "cm/tfm", fname)) and sha(os.path.join(DL, "cm/tfm", fname)) == sha(tfm_path(name)):
        return "cm"
    for d in ["cmextra", "euler", "symbols"]:
        p = os.path.join(DL, "amsfonts/fonts/tfm/public/amsfonts", d, fname)
        if os.path.exists(p) and sha(p) == sha(tfm_path(name)):
            return "amsfonts"
    p = os.path.join(DL, "latex-fonts/latex/tfm", fname)
    if os.path.exists(p) and sha(p) == sha(tfm_path(name)):
        return "latex-fonts"
    p = os.path.join(DL, "rsfs-tl/fonts/tfm/public/rsfs", fname)
    if os.path.exists(p) and sha(p) == sha(tfm_path(name)):
        return "rsfs"
    raise SystemExit(f"TFM {name}: no upstream with the same sha256")


def tfm_path(name):
    return os.path.join(assets, "tex/TeXfonts", name + ".tfm")


rows = []
tex = os.path.join(assets, "tex")
for name in sorted(os.listdir(tex)):
    p = os.path.join(tex, name)
    if os.path.isdir(p):
        continue
    text = open(p, encoding="latin-1").read()
    pkg, lic, url = PKG.get(name, LATEX)
    rows.append((f"tex/{name}", pkg, version(text, name), lic, url, sha(p)))
for name in sorted(os.listdir(os.path.join(tex, "TeXfonts"))):
    stem = name[:-4]
    pkg, ver, lic, url = TFM[tfm_group(stem)]
    rows.append((f"tex/TeXfonts/{name}", pkg, ver, lic, url, sha(tfm_path(stem))))
for name in sorted(os.listdir(os.path.join(assets, "fonts"))):
    p = os.path.join(assets, "fonts", name)
    head = open(p, "rb").read(3000).decode("latin-1")
    m = re.search(r"/version \(([^)]*)\)", head)
    ver = m.group(1) if m else "-"
    if name.startswith("rsfs"):
        rows.append((f"fonts/{name}", "rsfs", ver, "public-domain (Type 1 conversion; README)", "https://mirrors.ctan.org/fonts/rsfs.zip", sha(p)))
    else:
        rows.append((f"fonts/{name}", "amsfonts", ver, "OFL-1.1", "https://mirrors.ctan.org/install/fonts/amsfonts.tds.zip", sha(p)))

header = f"""# texbundle assets: every file unmodified, under its original name. Paths are relative to assets/.
# tex/: LaTeX sources and TFMs as TeX opens them (keys of texbundle::mem_files); fonts/: Type 1 fonts (texbundle::pfb).
# Sources: {BUNDLE}, via `tectonic -X bundle cat`;
#   the upstream column names the CTAN package (current versions there are newer; sha256 is of the bundled bytes).
# TFMs and pfbs: sha256-identical to the CTAN archive in the upstream column (downloaded 2026-12-13).
# Selection: crates/texbundle/examples/prune.rs (greedy elimination; INITEX format bytes, snapshot, 818 corpus
#   formulas and every declared font shape at 12 sizes must stay identical). License texts: LICENSES/, summary: ../THIRD_PARTY.md.
# Not bundled: mathrsfs.sty, ursfs.fd (jknappen, GPL-2): texmath's DEFAULT_PREAMBLE declares \\mathscr with the same NFSS
#   calls instead (decision 2026-12-13). rsfs fonts are bundled: CTAN other-free, TeX Live collection-fontsrecommended,
#   Debian main; the Type 1 README places the conversion in the public domain (the pfb /Notice line is conversion boilerplate).
# Map: TFM lcircle10 -> fonts/lcircle1.pfb, lcirclew10 -> fonts/lcirclew.pfb (amsfonts latxfont.map); others same stem.
file\tpackage\tversion\tlicense\tupstream\tsha256
"""
with open(os.path.join(assets, "MANIFEST.tsv"), "w") as f:
    f.write(header)
    for r in rows:
        f.write("\t".join(r) + "\n")
print(len(rows), "rows")
