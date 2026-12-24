# Design

Twinphrase is a working tool for freelance translators who spend whole days in it. It takes its
form from the bilingual dictionary: an open book on a desk, two languages facing each other across
a fold, thumb-index tabs cut into the edge, guide words over the page, entries set in one family
with many weights and widths.

## Plan, and what was changed

First plan: cream paper, serif headwords, a red accent. That is the picture everyone has of a
"dictionary app", and cream with a serif is also the most common default look of generated pages.
Changed to:

* **Neutral paper white, not cream.** Good dictionaries print on thin, slightly grey white paper.
* **One family, Noto Sans, in every script.** Real dictionaries carry the hierarchy with weight and
  width in one face. The width axis (62.5 to 100) does what a second typeface would: condensed bold
  for guide words and scores, normal for text.
* **The fold is structure, not decoration.** Every screen is a spread: something on the left page
  answers something on the right page, on both sides of the same gutter.
* **The accent has one job.** Vermilion marks what is matched or where you are. Errors are ink with
  a sign, never red, so a line of colour always means "these two belong together".

## Colour

| Name | Light | Dark | Used for |
| --- | --- | --- | --- |
| desk | `#ECEDEA` | `#161618` | Around the book, title bar, status bar |
| page | `#FCFCFA` | `#1F1F22` | The spread |
| ink | `#1A1C20` | `#ECEBE6` | Text, primary buttons |
| ink-2 | `#54575E` | `#B5B4AF` | Secondary text |
| ink-3 | `#6B6E75` | `#95938F` | Numbers, hints |
| rule | `#DCDDD8` | `#36363B` | Hairlines between entries |
| edge | `#8A8D92` | `#717176` | Borders of controls (3:1) |
| vermilion | `#C8341A` | `#FF7256` | Matches, active row, active tab, focus |

Text passes WCAG AA on every ground it is used on. State is never carried by colour alone.

## Type

Noto Sans variable, bundled. 13 px for the interface, 15 px (adjustable) with 1.75 leading for
segments, because the lines between the languages run in the space under the words. Condensed 650 for
guide words, scores and column heads. Arabic, Hebrew, Thai, Devanagari, Japanese, Korean, Simplified
and Traditional Chinese each have their own Noto cut, chosen by the `lang` attribute, so a Japanese
text never shows Chinese forms. Arabic script is set 12 % larger. Numbers are tabular in tables.

## Layout

```
 title bar   Twinphrase   Velora One launch / quick start.docx      Find a command   _ □ ×
┌────────────────────────────────────────────────────────────────┬───────────────────┐
│  English            guide words        fold        French      │ Matches  Look up  │ P
│ 12  Fill the water tank ───────────────╮   ╭── Remplissez …    │ 99  …             │ T
│                                        ╰───╯                   │ 87  …             │ M
│ 13  Place the machine …                    Placez la machine … │ Terms             │ T
└────────────────────────────────────────────────────────────────┴───────────────────┘ S
 status bar  what just happened, counts, spelling
```

* The fold is a soft shade down the middle, 64 px wide, unbroken by the hairlines.
* Thumb-index tabs sit on the outer right edge. The active one is part of the page.
* Left aligned throughout; RTL languages align to their own start.
* Dense: controls 28 px, rows as tall as their text.

## Signature

In the active segment every term and number of the source is tied to its counterpart by a line that
runs under the word, dips across the fold and arrives under the translation. Found: vermilion.
Missing: a dashed ink line that ends in an open ring in the fold. Forbidden: ink, ending in a cross.
You see at a glance what is still untied. Nothing else on the screen competes with it.

## The two versions

When the client sends a new version, the same spread shows before and now instead of source and target.
What is gone is struck through on the left, what is new is underlined on the right, in ink. Vermilion stays
out, because nothing here is a match. One sentence says how much work there is, one bar shows its share,
one number is the price. In the editor a bar in the margin marks each passage that changed, the way technical
manuals mark revisions.

## Contrast themes

Windows contrast themes remove fills and shadows. What was said by a fill is then said by an outline in the
system's highlight colour: the active row, the selected tab, the open place, tags, and progress.

## Motion

120 to 180 ms, only when something opens or a line is newly tied. Nothing moves on confirm, next,
or typing. `prefers-reduced-motion` turns all of it off.

## Words

Plain sentences, sentence case. "Confirm", "Fill", "Export" keep their names from button to notice.
Notices appear in the status bar, which is their own place, and never cover the text.
