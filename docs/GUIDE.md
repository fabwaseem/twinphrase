# Guide

## Install

Download the setup file from the [releases page](https://github.com/fabwaseem/twinphrase/releases) and run it. It
installs for your Windows account and needs no administrator. The file is not signed, so SmartScreen may say that it protected your PC. If the
file came from that page, choose More info, then Run anyway. To check it first, compare its checksum with the one in the release:

```powershell
Get-FileHash .\Twinphrase_0.1.0_x64-setup.exe
```

If the PC has no WebView2, the setup fetches it from Microsoft.

## Use

**Translate.** Make a project from one or more documents. The original is on the left page, your translation on the
right. Ctrl+Enter confirms and moves on, Ctrl+1 to Ctrl+9 insert a match, Ctrl+, inserts the next tag. Ctrl+/ lists every shortcut.

**A new version from the client.** In the file menu, choose New version from the client, or press Ctrl+Shift+U. You see what
changed and its price before anything happens. After the update, a bar in the margin marks each changed passage. The version before is kept, and you can go back.

**Corrections and existing translations.** The file menu also takes corrections back from a document your reviewer changed, and lines up a translation that
exists already. Pairs that may be wrong carry a comment. Read them.

**Memories and terms.** Each project gets a memory. Import TMX, or learn from pairs of old documents. Term bases hold preferred and forbidden words.

**Before you deliver.** F9 checks the project. Ctrl+E exports, and says if anything is still open.

**Limits.** Text in pictures and embedded files is not read. Comments in Word are kept but not translated. PDF is not supported. Files over 300 MB are refused.

## Privacy

Projects, memories and terms are in one SQLite file in `%APPDATA%\com.twinphrase.desktop`. Settings, Data shows it, moves it, and makes
backups. It is not encrypted.

Machine translation is off. If you turn it on and allow it for a project, the sentences you send go to the service you
chose: `api.deepl.com` or `api-free.deepl.com`, `translation.googleapis.com`,
`api.cognitive.microsofttranslator.com`, or your own LibreTranslate address. Your key is kept in Windows Credential Manager. Check your
confidentiality agreement first. These services were tested only against a stand-in server so far.

The preview of a document cannot run scripts or load anything from the internet.

## Questions

**Can I go on in another program?** Yes. Export TMX, TBX or CSV, and the document itself at any time.

**Spelling is not checked.** Add the language in the Windows settings under Time and language, or add a Hunspell dictionary in Settings, Spelling.
None is included.

**A file is refused.** It is damaged, has a password, or is not what its name says. Save it again in the program it came from.

**The data file is damaged.** Rename `twinphrase.db`, start again, and restore a backup in Settings, Data. After an update of the app, `before-update.db`
beside it holds the data as it was.

## Development

| Place | What |
| --- | --- |
| `src-tauri/engine` | File formats, matching, alignment, terms, checks. No window, no database |
| `src-tauri/src/service` | Projects, memories, versions, corrections, translation services, backup |
| `src-tauri/src/commands` | What the window may ask for |
| `src-tauri/src/platform` | What depends on the operating system |
| `src` | The window: React, ProseMirror, Tailwind. The look is explained in [DESIGN.md](DESIGN.md) |
| `e2e` | Tests that drive the real app |

Formats are never rebuilt. The original bytes are kept, and translations are put in their place.

```powershell
pnpm typecheck; pnpm lint; pnpm test
cd src-tauri; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace
pnpm e2e    # after a debug build with cargo build
```

The corpus tests look for test files of Apache POI and Okapi in `.fixtures/ext` and pass over what is missing. `node tools/notices.mjs` writes the
third-party notices again and stops at a licence that does not go with the AGPL. `src-tauri/.cargo/config.toml` limits Rust to one job; raise it for faster builds.
