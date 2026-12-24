# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Opens translated files with programs that have nothing to do with Twinphrase.

Usage: python tools/check-outputs.py <folder made by KEEP_IN> <folder with the XLIFF schemas>
"""
import sys, glob, os, warnings
from concurrent.futures import ThreadPoolExecutor
from lxml import etree

warnings.filterwarnings("ignore")
out, xsd = sys.argv[1], sys.argv[2]

class Local(etree.Resolver):
    def resolve(self, url, _id, ctx):
        if url.endswith("xml.xsd"):
            return self.resolve_filename(os.path.join(xsd, "xml.xsd"), ctx)

def schema(name):
    p = etree.XMLParser(); p.resolvers.add(Local())
    return etree.XMLSchema(etree.parse(os.path.join(xsd, name), p))

def errors(s, path):
    try:
        t = etree.parse(path, etree.XMLParser(huge_tree=True, resolve_entities=False))
    except etree.XMLSyntaxError as e:
        return {"not XML: " + str(e)[:80]: 1}
    v = etree.XMLSchema.validate
    s.validate(t)
    r = {}
    for e in s.error_log:
        r[e.message] = r.get(e.message, 0) + 1
    return r

def xliff(kind, name):
    s = schema(name)
    files = sorted(glob.glob(f"{out}/{kind}/after/*"))
    worse = 0; valid = [0, 0]
    for f in files:
        a, b = errors(s, f.replace("/after", "/before")), errors(s, f)
        valid[0] += not a; valid[1] += not b
        new = [m for m, n in b.items() if n > a.get(m, 0)]
        if new:
            worse += 1
            if worse < 6: print("  ", os.path.basename(f), new[0][:260])
    print(f"{kind}: {len(files)} files, {valid[0]} valid before, {valid[1]} valid after, {worse} with new schema errors")

def opens(kind, load):
    files = sorted(glob.glob(f"{out}/{kind}/after/*")); worse = 0; ok = 0
    for f in files:
        def tryit(p):
            try: load(p); return None
            except Exception as e: return type(e).__name__ + " " + str(e)[:120]
        a, b = tryit(f.replace("/after", "/before")), tryit(f)
        ok += b is None
        if b and not a: worse += 1; print("  ", os.path.basename(f), b)
    print(f"{kind}: {ok} of {len(files)} open in an unrelated library, {worse} that opened before no longer do")

which = sys.argv[3:]
if "xliff" in which: xliff("xliff", "xliff-core-1.2-transitional.xsd")
if "sdlxliff" in which: xliff("sdlxliff", "xliff-core-1.2-transitional.xsd")
if "xliff2" in which: xliff("xliff2", "xliff_core_2.0.xsd")
if "docx" in which:
    import docx; opens("docx", lambda p: docx.Document(p))
if "xlsx" in which:
    import openpyxl; opens("xlsx", lambda p: openpyxl.load_workbook(p))
if "pptx" in which:
    import pptx; opens("pptx", lambda p: pptx.Presentation(p))
if "po" in which:
    from translate.storage import pypo; opens("po", lambda p: pypo.pofile.parsefile(p))
if "json" in which:
    import json; opens("json", lambda p: json.load(open(p, encoding="utf-8-sig")))
if "srt" in which:
    from translate.storage import subtitles; opens("srt", lambda p: open(p,encoding="utf8").read())
