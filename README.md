<p align="center"><img src="assets/logo.svg" width="112" alt=""></p>
<h1 align="center">Twinphrase</h1>
<p align="center">A translation workspace for Windows that keeps your finished work when the client changes the file.</p>
<p align="center">
  <a href="https://github.com/fabwaseem/twinphrase/actions/workflows/ci.yml"><img src="https://github.com/fabwaseem/twinphrase/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fabwaseem/twinphrase/releases"><img src="https://img.shields.io/github/v/release/fabwaseem/twinphrase" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-AGPL--3.0-blue" alt="Licence: AGPL-3.0"></a>
</p>

![English and French side by side, with the sentences the client changed marked in the margin](docs/screenshots/translate.png)

Translators work on documents, not on boxes of text. A Word file goes in, and the same Word file comes out in
the other language, with its formatting. When a new version of the original arrives, Twinphrase keeps every
translation that still holds and shows only what needs work.

## What it does

* **Takes in new versions.** See what the client changed, word by word, and what the work is worth at your
  rates. Save it as a report to send back.
* **Keeps formatting** in DOCX, XLSX, PPTX, HTML, TXT, SRT, VTT, PO, JSON, XLIFF 1.2 and 2.x, and SDLXLIFF.
* **Remembers.** Exact, context and fuzzy matches from your translation memories, with TMX in and out.
* **Guards terms and numbers.** Each one is tied to its translation across the page, so a missing or
  forbidden word is seen at once. Term bases read and write TBX and CSV.
* **Checks** for missing text, tags, numbers, terms, consistency, punctuation and more.
* **Lines up translations you already have**: a reviewer's corrections, an old document, or an AI draft.
* **Counts words by match level** and writes a quote.
* **Machine translation, only if you want it**, with your own key for DeepL, Google, Microsoft or LibreTranslate.

| A new version from the client | Live preview | Right-to-left and East Asian text |
| --- | --- | --- |
| ![Changes and price](docs/screenshots/new-version.png) | ![Preview beside the text](docs/screenshots/preview.png) | ![Japanese translation](docs/screenshots/japanese.png) |

## Get it

Installers will be on the [releases page](https://github.com/fabwaseem/twinphrase/releases). They are not signed, so Windows shows a warning:
the [guide](docs/GUIDE.md#install) explains it.

| System | State |
| --- | --- |
| Windows 10 and 11, 64-bit | Works |
| Linux, macOS | Not supported yet; contributions are welcome |

This is an early version. Files written by it were checked with Microsoft's Open XML validator and LibreOffice,
but not yet opened in Microsoft Office or Trados Studio. No professional translator has reviewed it yet. Keep your originals.

## First steps

Open the sample project from the first screen. In your own work: New project, choose a document, choose the languages, and type. Ctrl+Enter
confirms a sentence and goes to the next. Ctrl+E exports. The rest is in the [guide](docs/GUIDE.md).

## Privacy

Everything stays on your PC. There is no account and no telemetry. Text leaves the PC only if you turn on
machine translation and allow it for a project.

## Build it

Needs Node 22 or later, pnpm, stable Rust with the MSVC tools, and WebView2.

```powershell
pnpm install
pnpm tauri dev
pnpm tauri build
```

Tests and structure are in the [guide](docs/GUIDE.md#development). See [CONTRIBUTING](CONTRIBUTING.md) before a larger change.

## Licence

Made by [Waseem Anjum](https://fabwaseem.com/). Copyright © 2026 Waseem Anjum. Free software under
[AGPL-3.0-only](LICENSE), without any warranty. Libraries and fonts inside keep their own licences, listed in
[THIRD-PARTY-NOTICES.txt](src-tauri/THIRD-PARTY-NOTICES.txt).
