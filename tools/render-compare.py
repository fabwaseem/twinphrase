# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Prints original and translated Office files to PDF with LibreOffice and compares them.

Usage: python tools/render-compare.py <folder made by KEEP_IN> <soffice.com> <files per format>
"""
import sys, os, glob, subprocess, shutil
from concurrent.futures import ThreadPoolExecutor
import pymupdf as fitz

out, office, many = sys.argv[1], os.path.abspath(sys.argv[2]), int(sys.argv[3])
pdf = os.path.join(out, "pdf"); shutil.rmtree(pdf, ignore_errors=True)

def convert(job):
    kind, side, files = job
    d = os.path.join(pdf, kind, side); os.makedirs(d)
    prof = os.path.abspath(os.path.join(pdf, f"profile-{kind}-{side}")).replace("\\", "/")
    subprocess.run([office, f"-env:UserInstallation=file:///{prof}", "--headless", "--convert-to", "pdf", "--outdir", d, *files], capture_output=True, timeout=400)

jobs, names = [], {}
for kind in ("docx", "xlsx", "pptx"):
    # Middle-sized real documents, spread evenly over the alphabet.
    fs = [f for f in sorted(glob.glob(f"{out}/{kind}/after/*")) if 15_000 < os.path.getsize(f) < 400_000 and "fuzz" not in f and "crash" not in f]
    fs = fs[:: max(1, len(fs) // many)][:many]
    names[kind] = [os.path.splitext(os.path.basename(f))[0] for f in fs]
    for side in ("before", "after"):
        jobs.append((kind, side, [f"{out}/{kind}/{side}/{os.path.basename(f)}" for f in fs]))
with ThreadPoolExecutor(3) as ex: list(ex.map(convert, jobs))

def look(path):
    if not os.path.exists(path): return None
    d = fitz.open(path)
    fonts = sorted({(s["font"].split("+")[-1], round(s["size"], 1), s["color"], s["flags"]) for p in list(d)[:20] for b in p.get_text("dict")["blocks"] for l in b.get("lines", []) for s in l["spans"] if any(c.isascii() and c.isalpha() for c in s["text"])})
    return len(d), sum(len(p.get_images()) for p in d), sum(len(p.get_drawings()) for p in list(d)[:20]), fonts

for kind, list_ in names.items():
    same = 0
    for n in list_:
        a, b = (look(f"{pdf}/{kind}/{s}/{n}.pdf") for s in ("before", "after"))
        diff = [w for w, x, y in zip(("pages", "pictures", "lines and boxes", "text styles"), a or (), b or ()) if x != y] if a and b else ([] if a == b else ["opens"])
        if diff: print(f"   {kind} {n}: {', '.join(diff)} differ", [(x, y) for x, y in zip((a or ())[:3], (b or ())[:3]) if x != y])
        else: same += 1
    print(f"{kind}: {same} of {len(list_)} look the same in LibreOffice (pages, pictures, lines, fonts, sizes, colours)")
