#!/usr/bin/env python3
"""Typeset the formula corpus with rtex + latex.fmt and compare it with the
XeTeX reference (corpus README: same preamble, same boxes, same skips).

Usage: python3 -I rtex_corpus.py --rtex BIN --tree TREE --corpus CORPUS --out OUT [--jobs N] [--only ID,ID]
Example: rtex_corpus.py --rtex target/release/rtex --tree latex-run/tree
         --corpus tex-ref/corpus --out latex-run/corpus -> OUT/summary.txt, OUT/results.jsonl
"""
import argparse
import concurrent.futures as cf
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

# The reference preamble of corpus/tools/run_reference.py, byte for byte.
PREAMBLE = r"""\documentclass{article}
\usepackage{amsmath,amssymb,mathtools,bm,mathrsfs,xcolor,cancel}
% Force traditional OT1 Computer Modern TFM text fonts (XeLaTeX defaults to TU/Latin Modern OpenType).
\renewcommand\encodingdefault{OT1}
\renewcommand\rmdefault{cmr}
\renewcommand\sfdefault{cmss}
\renewcommand\ttdefault{cmtt}
\pagestyle{empty}
\ExplSyntaxOn
\cs_new_eq:NN \gsdvshipout \tex_shipout:D
\ExplSyntaxOff
% Report box 0: dimensions in sp, then a full box dump through a raw (hook-free) \shipout.
\newcommand\gsdvreport[1]{%
  \typeout{GSDVREF #1 wd=\number\wd0 \space ht=\number\ht0 \space dp=\number\dp0 }%
  \begingroup\showboxdepth=1000000 \showboxbreadth=1000000
  \tracingonline=0 \tracingoutput=1 \gsdvshipout\copy0 \endgroup
  \typeout{GSDVEND}}
\newcommand\gsdvzeroskips{\parskip=0pt \abovedisplayskip=0pt \belowdisplayskip=0pt
  \abovedisplayshortskip=0pt \belowdisplayshortskip=0pt}
\begin{document}
"""
NORMAL = ("llm", "paper")
TIMEOUT = 120
# amsmath.sty l.244 builds \genfrac with delimiters (\binom, \tbinom, ...)
# from \atopwithdelims unless \XeTeXcharclass is defined; then (the XeTeX
# reference) it uses \left...\right boxes of the same size. Nothing else in
# the document consults \XeTeXcharclass, so a mismatch that disappears with
# this line before \documentclass is that reference-side branch.
XETEX_GENFRAC = "\\let\\XeTeXcharclass\\relax\n"
CAUSE_GENFRAC = "reference: amsmath's XeTeX \\genfrac branch (amsmath.sty l.244)"


def body_main(tex, wrap):
    """Natural placement plus measurement, as the reference does it.

    Example: ("x^2", "inline") -> "\\setbox0\\hbox{$x^2$}\\gsdvreport{inline-hbox}..."
    """
    if wrap == "inline":
        return "\\setbox0\\hbox{$" + tex + "$}\\gsdvreport{inline-hbox}\\noindent\\box0\n"
    inner = ("\\[" + tex + "\\]") if wrap == "display" else tex
    return ("\\setbox0\\vbox{\\hsize=\\linewidth \\gsdvzeroskips \\noindent " + inner
            + "}\\gsdvreport{display-vbox}\\par\\box0\n")


def body_display_hbox(tex):
    """Natural width of a display formula. Example: "x" -> hbox{$\\displaystyle x$}."""
    return "\\setbox0\\hbox{$\\displaystyle " + tex + "$}\\gsdvreport{display-hbox}\\noindent\\box0\n"


def parse_log(log):
    """Reports, box dumps and errors of one rtex log (reference's parser).

    Example: "GSDVREF inline-hbox wd=65536 ht=0 dp=0" -> {"boxes": [{"kind": "inline-hbox", ...}]}
    """
    lines = log.splitlines()
    res = {"boxes": [], "errors": []}
    i = 0
    while i < len(lines):
        ln = lines[i]
        m = re.match(r"GSDVREF (\S+) wd=(-?\d+) ht=(-?\d+) dp=(-?\d+)", ln)
        if m:
            dump, started, j = [], False, i + 1
            while j < len(lines) and lines[j] != "GSDVEND":
                if started:
                    dump.append(lines[j])
                elif lines[j].startswith("Completed box being shipped out"):
                    started = True
                j += 1
            while dump and not dump[-1].strip():
                dump.pop()
            res["boxes"].append({"kind": m.group(1), "wd_sp": int(m.group(2)),
                                 "ht_sp": int(m.group(3)), "dp_sp": int(m.group(4)), "dump": dump})
            i = j + 1
            continue
        if ln.startswith("! "):
            ctx = [ln]
            for k in range(i + 1, min(i + 12, len(lines))):
                ctx.append(lines[k])
                if re.match(r"l\.\d+", lines[k]):
                    if k + 1 < len(lines):
                        ctx.append(lines[k + 1])
                    break
            res["errors"].append({"message": ln[2:], "context": "\n".join(ctx)})
        i += 1
    return res


def error_class(msg):
    """Error message without its variable parts, for grouping.

    Example: "LaTeX Error: \\begin{align} on input line 3 ended by \\end{document}."
             -> "LaTeX Error: \\begin{…} on input line N ended by \\end{…}."
    """
    if msg is None:
        return None
    s = re.sub(r"\{[^{}]*\}", "{…}", msg)
    s = re.sub(r"`[^']*'", "`…'", s)
    s = re.sub(r"\d+", "N", s)
    return s


def run_doc(rtex, tree, job, body, prefix=""):
    """Compile one document (`prefix` goes before the preamble) in the TeX tree;
    returns (exit code, parsed log).

    Example: run_doc(bin, tree, "c-llm-0001", body) -> (0, {"boxes": [...], "errors": []})
    """
    (tree / f"{job}.tex").write_text(prefix + PREAMBLE + body + "\\end{document}\n", encoding="utf-8")
    try:
        p = subprocess.run([str(rtex), f"&latex {job}"], cwd=tree, stdin=subprocess.DEVNULL,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=TIMEOUT)
        code = p.returncode
    except subprocess.TimeoutExpired:
        code = -9
    log_path = tree / f"{job}.log"
    log = log_path.read_text(encoding="latin-1") if log_path.exists() else ""
    for ext in ("tex", "log", "aux", "dvi"):
        (tree / f"{job}.{ext}").unlink(missing_ok=True)
    parsed = parse_log(log)
    if code == -9:
        parsed["errors"].insert(0, {"message": "timeout", "context": ""})
    return code, parsed


def measure(rtex, tree, rec, prefix=""):
    """rtex's counterpart of one reference record, with dumps.

    Example: {"id": "llm-0001", ...} -> {"ok": True, "box": {...}, "dumps": {...}, ...}
    """
    job = "c-" + rec["id"] + ("-x" if prefix else "")
    code, parsed = run_doc(rtex, tree, job, body_main(rec["tex"], rec["wrap"]), prefix)
    ok = code == 0 and not parsed["errors"] and bool(parsed["boxes"])
    err = parsed["errors"][0] if parsed["errors"] else None
    out = {"id": rec["id"], "ok": ok, "exit_code": code,
           "error": err["message"] if err else (None if ok else f"exit {code}"),
           "error_context": err["context"] if err else None,
           "box": None, "display_hbox": None, "display_hbox_error": None, "dumps": {}}
    if ok:
        b = parsed["boxes"][0]
        out["box"] = {k: b[k] for k in ("kind", "wd_sp", "ht_sp", "dp_sp")}
        out["dumps"][b["kind"]] = b["dump"]
    if ok and rec["wrap"] == "display":
        code2, parsed2 = run_doc(rtex, tree, job + "-h", body_display_hbox(rec["tex"]), prefix)
        if code2 == 0 and not parsed2["errors"] and parsed2["boxes"]:
            b = parsed2["boxes"][0]
            out["display_hbox"] = {k: b[k] for k in ("kind", "wd_sp", "ht_sp", "dp_sp")}
            out["dumps"][b["kind"]] = b["dump"]
        else:
            out["display_hbox_error"] = (parsed2["errors"][0]["message"] if parsed2["errors"]
                                         else f"exit {code2}")
    return out


def same_dims(a, b):
    """Equal width, height and depth in sp. Example: same box -> True; None vs box -> False."""
    return a is not None and b is not None and all(a[k] == b[k] for k in ("wd_sp", "ht_sp", "dp_sp"))


def max_sp_delta(a, b):
    """Largest |difference| of wd/ht/dp in sp. Example: wd off by 1 -> 1."""
    return max(abs(a[k] - b[k]) for k in ("wd_sp", "ht_sp", "dp_sp"))


def first_diff(want, got):
    """First differing dump line as (line number, reference, rtex), or None.

    Example: (["a","b"], ["a","c"]) -> (2, "b", "c")
    """
    for n in range(max(len(want), len(got))):
        w = want[n] if n < len(want) else "<end>"
        g = got[n] if n < len(got) else "<end>"
        if w != g:
            return n + 1, w, g
    return None


def compare(rec, ref, got, corpus):
    """Correctness of one normal sample: dimensions and dumps of every box the reference has.

    Example: identical boxes -> {"dims": True, "dump": True, "diffs": []}
    """
    res = {"dims": True, "dump": True, "diffs": [], "max_sp": 0}
    pairs = [(ref["box"], got["box"])]
    if ref.get("display_hbox") or got.get("display_hbox"):
        pairs.append((ref.get("display_hbox"), got.get("display_hbox")))
    elif (ref.get("display_hbox_error") is None) != (got.get("display_hbox_error") is None):
        res["dims"] = res["dump"] = False
        res["diffs"].append({"kind": "display-hbox", "note": "error in one engine only"})
    for want, have in pairs:
        if not same_dims(want, have):
            res["dims"] = False
            if want and have:
                res["max_sp"] = max(res["max_sp"], max_sp_delta(want, have))
        kind = (want or have)["kind"]
        ref_dump_path = corpus / "ref" / "boxes" / f"{rec['id']}.{kind}.txt"
        ref_dump = ref_dump_path.read_text(encoding="utf-8").splitlines() if ref_dump_path.exists() else []
        d = first_diff(ref_dump, got["dumps"].get(kind, []))
        if d:
            res["dump"] = False
            res["diffs"].append({"kind": kind, "line": d[0], "ref": d[1], "rtex": d[2]})
    return res


def main():
    """Entry point; returns the exit status (0: accepted).

    Example: rtex_corpus.py ... -> summary on stdout and OUT/summary.txt, 0
    """
    ap = argparse.ArgumentParser()
    ap.add_argument("--rtex", required=True)
    ap.add_argument("--tree", required=True)
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--only", default="")
    a = ap.parse_args()
    rtex, tree = Path(a.rtex).resolve(), Path(a.tree).resolve()
    corpus, out = Path(a.corpus).expanduser().resolve(), Path(a.out).expanduser().resolve()
    recs = [json.loads(l) for l in open(corpus / "corpus.jsonl", encoding="utf-8")]
    rec_by_id = {r["id"]: r for r in recs}
    refs = {r["id"]: r for r in map(json.loads, open(corpus / "reference.jsonl", encoding="utf-8"))}
    if a.only:
        want = set(a.only.split(","))
        recs = [r for r in recs if r["id"] in want]
    (out / "boxes").mkdir(parents=True, exist_ok=True)

    results = {}
    with cf.ThreadPoolExecutor(max_workers=a.jobs) as ex:
        futs = {ex.submit(measure, rtex, tree, r): r["id"] for r in recs}
        for fu in cf.as_completed(futs):
            results[futs[fu]] = fu.result()

    lines = []
    normal = [r for r in recs if r["source_style"] in NORMAL]
    by_cat = defaultdict(lambda: [0, 0, 0])  # samples, covered, correct
    mismatches, near, failures = [], [], []
    n_ok = n_dims = n_dump = 0
    for r in normal:
        got, ref = results[r["id"]], refs[r["id"]]
        cat = by_cat[r["category"]]
        cat[0] += 1
        for kind, dump in got["dumps"].items():
            (out / "boxes" / f"{r['id']}.{kind}.txt").write_text("\n".join(dump) + "\n", encoding="utf-8")
        if not got["ok"]:
            failures.append((r["id"], got["error"]))
            continue
        n_ok += 1
        cat[1] += 1
        c = compare(r, ref, got, corpus)
        got["compare"] = c
        n_dims += c["dims"]
        n_dump += c["dump"]
        cat[2] += c["dims"]
        if not c["dims"] and 0 < c["max_sp"] <= 2:
            near.append(r["id"])
        if not (c["dims"] and c["dump"]):
            mismatches.append((r["id"], c))
    # Cross-check: rerun each mismatch with amsmath's XeTeX \genfrac branch.
    with cf.ThreadPoolExecutor(max_workers=a.jobs) as ex:
        futs = {ex.submit(measure, rtex, tree, rec_by_id[i], XETEX_GENFRAC): i for i, _ in mismatches}
        for fu in cf.as_completed(futs):
            i = futs[fu]
            x = fu.result()
            c = compare(rec_by_id[i], refs[i], x, corpus) if x["ok"] else None
            results[i]["mismatch_cause"] = (CAUSE_GENFRAC if c and c["dims"] and c["dump"]
                                            else "unexplained")
    total = len(normal)
    if total:
        lines.append(f"normal samples: {total}")
        lines.append(f"coverage   (no error)          : {n_ok}/{total} = {100 * n_ok / total:.2f}%")
        lines.append(f"correctness (wd/ht/dp, 0 sp)   : {n_dims}/{total} = {100 * n_dims / total:.2f}%"
                     f"  ({n_dims}/{n_ok} of covered)")
        lines.append(f"box dump identical             : {n_dump}/{total} = {100 * n_dump / total:.2f}%")
        lines.append(f"dimension differences of 1-2 sp: {len(near)} {' '.join(near)}")
        lines.append("")
        lines.append("category                     samples covered correct")
        for k in sorted(by_cat):
            s, cv, co = by_cat[k]
            lines.append(f"  {k:<26} {s:7} {cv:7} {co:7}")
        lines.append("")
        lines.append(f"failures ({len(failures)}):")
        for i, e in sorted(failures):
            lines.append(f"  {i}: {e}")
        causes = Counter(results[i]["mismatch_cause"] for i, _ in mismatches)
        lines.append(f"mismatches ({len(mismatches)}): "
                     + "; ".join(f"{n} {k}" for k, n in causes.most_common()))
        for i, c in sorted(mismatches):
            lines.append(f"  {i}: {results[i]['mismatch_cause']}")
            for d in c["diffs"]:
                lines.append(f"  {i} [{d['kind']}] line {d.get('line', '-')}: "
                             f"ref={d.get('ref', d.get('note'))!r} rtex={d.get('rtex', '')!r}")
            if not c["diffs"]:
                lines.append(f"  {i}: dimensions differ, dumps identical")

    for group, styles in (("truncated", ("llm-truncated", "paper-truncated")), ("broken", ("llm-broken",))):
        rs = [r for r in recs if r["source_style"] in styles]
        if not rs:
            continue
        conf = Counter()
        classes = Counter()
        same_class = 0
        n_err = 0
        both_ok = same_ok = 0
        by_cat_cls = defaultdict(Counter)
        for r in rs:
            got, ref = results[r["id"]], refs[r["id"]]
            conf[("ref " + ("ok" if ref["ok"] else "error"), "rtex " + ("ok" if got["ok"] else "error"))] += 1
            if not got["ok"]:
                n_err += 1
                classes[error_class(got["error"])] += 1
                by_cat_cls[r["category"]][error_class(got["error"])] += 1
                if not ref["ok"] and error_class(got["error"]) == error_class(ref["error"]):
                    same_class += 1
            elif ref["ok"]:
                c = compare(r, ref, got, corpus)
                both_ok += 1
                same_ok += c["dims"] and c["dump"]
        lines.append("")
        lines.append(f"{group} samples: {len(rs)}; rtex reports an error for {n_err}"
                     f" ({same_class} with the reference's error class)")
        for (x, y), n in sorted(conf.items()):
            lines.append(f"  {x:9} / {y:10}: {n}")
        if both_ok:
            lines.append(f"  typeset by both: {both_ok}, sizes and dumps identical: {same_ok}")
        lines.append("  rtex error classes:")
        for k, n in classes.most_common():
            lines.append(f"    {n:4}  {k}")
        lines.append("  rtex error classes by category:")
        for k in sorted(by_cat_cls):
            lines.append(f"    {k}: " + "; ".join(f"{n} {c}" for c, n in by_cat_cls[k].most_common()))

    with open(out / "results.jsonl", "w", encoding="utf-8") as fh:
        for r in recs:
            g = dict(results[r["id"]])
            g.pop("dumps", None)
            g.update({"category": r["category"], "source_style": r["source_style"],
                      "error_class": error_class(g["error"]) if not g["ok"] else None})
            fh.write(json.dumps(g, ensure_ascii=False) + "\n")
    text = "\n".join(lines) + "\n"
    (out / "summary.txt").write_text(text, encoding="utf-8")
    print(text, end="")
    # Acceptance: every normal sample typeset, every size equal, every dump
    # difference explained.
    unexplained = [i for i, _ in mismatches if results[i]["mismatch_cause"] == "unexplained"]
    return 0 if n_ok == total and n_dims == total and not unexplained else 1


if __name__ == "__main__":
    sys.exit(main())
