# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Writes the sample documents that ship inside the app (src-tauri/sample). Needs python-docx."""
import sys
from docx import Document
from docx.shared import Pt, RGBColor, Cm
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml.ns import qn
from docx.oxml import OxmlElement
from docx.opc.constants import RELATIONSHIP_TYPE as RT

# Usage: make-sample.py <folder of the samples>
folder = sys.argv[1]
out = folder + "/Velora One quick start.docx"
d = Document()
s = d.sections[0]
s.left_margin = s.right_margin = Cm(2.4)
n = d.styles["Normal"]; n.font.name = "Calibri"; n.font.size = Pt(11); n.paragraph_format.space_after = Pt(6)
for name, size, colour in (("Title", 26, "1A1C20"), ("Heading 1", 15, "8A2B1A")):
    st = d.styles[name]; st.font.size = Pt(size); st.font.color.rgb = RGBColor.from_string(colour); st.font.name = "Calibri"

def para(text, style=None):
    """**bold** and _italic_ become runs."""
    import re
    p = d.add_paragraph(style=style)
    for part in re.split(r"(\*\*.+?\*\*|_.+?_)", text):
        if part.startswith("**"): p.add_run(part[2:-2]).bold = True
        elif part.startswith("_") and len(part) > 1: p.add_run(part[1:-1]).italic = True
        elif part: p.add_run(part)
    return p

d.add_heading("Velora One quick start guide", 0)
d.add_heading("Before you begin", 1)
para("Fill the **water tank** with fresh, cold water up to the MAX line. The tank holds 1.8 litres.")
para("Place the machine on a flat, dry surface, at least 15 cm from the wall.")
para("Never use distilled water. It damages the boiler and voids the warranty.")
d.add_heading("Your first espresso", 1)
for t in ("Switch the machine on and wait until the light stops blinking, about 40 seconds.",
          "Insert the **portafilter** and turn it to the right until it locks.",
          "Press _Brew_ once for 30 ml or twice for 60 ml.",
          "Rinse the brew group after every 5 cups."):
    para(t, "List Number")
d.add_heading("Steaming milk", 1)
para("Open the steam valve for 2 seconds to release water from the steam wand. Heat the milk to 65 °C. Above 70 °C, it loses its sweetness.")
d.add_heading("Cleaning and descaling", 1)
rows = (("Part", "How often", "What to use"), ("Water tank", "Every day", "Warm water"), ("Brew group", "Every week", "A soft brush"), ("Boiler", "Every 3 months", "Descaling solution"))
t = d.add_table(rows=0, cols=3); t.style = "Light Grid Accent 1"
for r in rows:
    for c, x in zip(t.add_row().cells, r): c.text = x
d.add_paragraph().paragraph_format.space_after = Pt(2)
para("Descale the boiler when the red light stays on. Use only the **descaling solution** supplied with the machine.")
para("Allow the machine to cool down for 30 minutes before you clean it.")
d.add_heading("Need help?", 1)
p = para("Visit ")
link = OxmlElement("w:hyperlink")
link.set(qn("r:id"), d.part.relate_to("https://velora.example/support", RT.HYPERLINK, is_external=True))
r = OxmlElement("w:r"); pr = OxmlElement("w:rPr")
for tag, val in (("w:color", "8A2B1A"), ("w:u", "single")):
    e = OxmlElement(tag); e.set(qn("w:val"), val); pr.append(e)
x = OxmlElement("w:t"); x.text = "our support page"; r.append(pr); r.append(x); link.append(r); p._p.append(link)
p.add_run(" or call +44 20 7946 0958 from Monday to Friday, 9:00 to 17:00.")
f = s.footer.paragraphs[0]; f.text = "Velora One quick start guide"; f.alignment = WD_ALIGN_PARAGRAPH.CENTER
d.core_properties.author = "Velora (sample)"; d.core_properties.title = "Velora One quick start guide"
d.save(out)

# A leaflet that is translated already, and the version the client sent afterwards.
def leaflet(name, new):
    global d
    d = Document()
    n = d.styles["Normal"]; n.font.name = "Calibri"; n.font.size = Pt(11); n.paragraph_format.space_after = Pt(6)
    for h, size, colour in (("Title", 24, "1A1C20"), ("Heading 1", 14, "8A2B1A")):
        st = d.styles[h]; st.font.size = Pt(size); st.font.color.rgb = RGBColor.from_string(colour); st.font.name = "Calibri"
    d.add_heading("Caring for your Velora One", 0)
    para("A clean machine makes better coffee and lasts longer.")
    if new: para("Keep this leaflet with the machine.")
    d.add_heading("Every day", 1)
    if not new: para("Empty the drip tray.")
    para("Wash the **water tank** with warm water and a little soap.")
    para("Do not put any part except the drip tray in the dishwasher." if new else "Do not put any part in the dishwasher.")
    para("Wipe the steam wand with a damp cloth after every use.")
    d.add_heading("Descaling", 1)
    para("Descale the boiler every %d months." % (2 if new else 3))
    if new: para("Wear gloves when you handle the descaling solution.")
    para("Dissolve %d ml of descaling solution in 1 litre of water. Pour it into the tank and press _Clean_ for 5 seconds." % (125 if new else 100))
    para("Rinse the tank twice before you make coffee.")
    d.add_heading("Storage", 1)
    para("Empty the boiler before you store the machine in a cold room.")
    if not new: para("Keep this leaflet with the machine.")
    d.core_properties.author = "Velora (sample)"
    d.save(folder + "/" + name)
leaflet("Velora care leaflet.docx", False)
leaflet("Velora care leaflet v2.docx", True)
