// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { PageHead, Spread } from "@/components/Spread";
import {
  Button,
  Check,
  Cross,
  cx,
  Field,
  IconButton,
  Problem,
  Segmented,
  Select,
  Switch,
} from "@/components/ui";
import { CHECKS } from "@/features/translate/Checks";
import { n } from "@/lib/format";
import { type AppError, ipc, type Check as Kind } from "@/lib/ipc";
import { languageName } from "@/lib/languages";
import { asError, attempt, saveSettings, say, setUi, show, useSettings, useStore, worked } from "@/lib/store";

const PAGES: [string, string, () => ReactNode][] = [
  ["editor", "Editor", Editor],
  ["memory", "Memory and matches", Matching],
  ["checks", "Checks", ChecksPage],
  ["spelling", "Spelling", Spelling],
  ["mt", "Machine translation", Machine],
  ["data", "Data", Data],
  ["about", "About", About],
];

export function Settings() {
  const at = useStore((s) => s.ui.settings);
  const [key, title, Page] = PAGES.find((p) => p[0] === at) ?? PAGES[0] ?? ["", "", () => null];
  return (
    <Spread
      label="Settings"
      list={
        <>
          <PageHead>
            <h1 className="font-semibold">Settings</h1>
          </PageHead>
          <nav aria-label="Settings" className="min-h-0 flex-1 overflow-y-auto">
            {PAGES.map(([k, label]) => (
              <button
                key={k}
                type="button"
                aria-current={k === key || undefined}
                onClick={() => setUi({ settings: k })}
                className={cx(
                  "block w-full border-rule border-b px-4 py-2 text-left text-14",
                  k === key
                    ? "bg-hover font-semibold shadow-[inset_3px_0_0_var(--vermilion)]"
                    : "hover:bg-hover",
                )}
              >
                {label}
              </button>
            ))}
          </nav>
        </>
      }
    >
      <div key={key} className="min-h-0 flex-1 overflow-y-auto px-10 py-7">
        <div className="max-w-2xl">
          <h2 className="mb-5 text-22 font-semibold leading-tight">{title}</h2>
          <Page />
        </div>
      </div>
    </Spread>
  );
}

function Row({ title, hint, children }: { title: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-start justify-between gap-8 border-rule border-b py-3">
      <div className="min-w-0">
        <p className="font-medium">{title}</p>
        {hint && <p className="max-w-[52ch] text-ink-2">{hint}</p>}
      </div>
      <div className="shrink-0 pt-px">{children}</div>
    </div>
  );
}

function Editor() {
  const s = useSettings();
  return (
    <>
      <Row title="Appearance">
        <Segmented
          label="Appearance"
          value={s.theme}
          onChange={(theme) => saveSettings({ theme })}
          options={[
            { value: "system", label: "Like Windows" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
        />
      </Row>
      <Row title="Text size of segments">
        <Select
          label="Text size"
          className="w-28"
          value={s.textSize}
          options={[13, 14, 15, 16, 18, 20, 24].map((v) => ({ value: v, label: `${v} px` }))}
          onChange={(textSize) => saveSettings({ textSize })}
        />
      </Row>
      <Row
        title="Skip confirmed segments"
        hint="After Ctrl+Enter, go to the next segment that still needs work."
      >
        <Switch
          label="Skip confirmed segments"
          checked={s.skipConfirmed}
          onChange={(skipConfirmed) => saveSettings({ skipConfirmed })}
        />
      </Row>
      <Row
        title="Fill identical segments"
        hint="When you confirm a segment, give the same translation to every identical one that is still empty. They stay drafts."
      >
        <Switch
          label="Fill identical segments"
          checked={s.propagate}
          onChange={(propagate) => saveSettings({ propagate })}
        />
      </Row>
      <div className="border-rule border-b py-3">
        <Field
          label="Abbreviations that do not end a sentence"
          hint="One on each line, such as “approx”. Used when files are added from now on. The usual ones of each language are known already."
        >
          {(id) => (
            <Lazy
              id={id}
              value={s.abbreviations}
              onSave={(abbreviations) => saveSettings({ abbreviations })}
              area
            />
          )}
        </Field>
      </div>
    </>
  );
}
/** Saves when the field is left, not at every key. */
function Lazy({
  id,
  value,
  onSave,
  area,
  ...p
}: {
  id: string;
  value: string;
  onSave: (v: string) => void;
  area?: boolean;
  placeholder?: string;
}) {
  const [v, setV] = useState(value);
  const common = { id, value: v, onBlur: () => v !== value && onSave(v), ...p };
  return area ? (
    <textarea
      {...common}
      className="control h-24! w-full resize-y py-1.5"
      onChange={(e) => setV(e.target.value)}
    />
  ) : (
    <input {...common} className="control w-full" onChange={(e) => setV(e.target.value)} />
  );
}

function Matching() {
  const s = useSettings();
  return (
    <>
      <Row title="Show matches from" hint="Lower values find more sentences that are only a little alike.">
        <Select
          label="Show matches from"
          className="w-28"
          value={s.leastMatch}
          options={[50, 60, 65, 70, 75, 80, 85, 90].map((v) => ({ value: v, label: `${v} %` }))}
          onChange={(leastMatch) => saveSettings({ leastMatch })}
        />
      </Row>
      <Row
        title="Insert the best match by itself"
        hint="When you open an empty segment. It stays a draft until you confirm it."
      >
        <Select
          label="Insert the best match"
          className="w-36"
          value={s.insertMatch}
          options={[
            { value: 0, label: "Never" },
            ...[75, 85, 95, 100, 101].map((v) => ({
              value: v,
              label: v === 101 ? "Only in context" : `From ${v} %`,
            })),
          ]}
          onChange={(insertMatch) => saveSettings({ insertMatch })}
        />
      </Row>
      <div className="py-3">
        <Field
          label="Your name in memories"
          hint="Written beside every unit you confirm, and into TMX files you export. Leave it empty if you do not want that."
        >
          {(id) => (
            <Lazy id={id} value={s.author} onSave={(author) => saveSettings({ author: author.trim() })} />
          )}
        </Field>
      </div>
    </>
  );
}

function ChecksPage() {
  const s = useSettings();
  const set = (k: Kind, on: boolean) =>
    saveSettings({ checks: on ? [...s.checks, k] : s.checks.filter((c) => c !== k) });
  return (
    <>
      <p className="mb-3 text-ink-2">These are looked at while you type and when you check the project.</p>
      <div className="grid grid-cols-2 gap-y-1.5 border-rule border-b pb-4">
        {(Object.keys(CHECKS) as Kind[]).map((k) => (
          <Check key={k} checked={s.checks.includes(k)} onChange={(on) => set(k, on)}>
            {CHECKS[k]}
          </Check>
        ))}
      </div>
      <Row title="Longest translation" hint="Point out translations longer than this share of the source.">
        <Select
          label="Longest translation"
          className="w-28"
          value={s.longest}
          options={[130, 150, 175, 200, 250, 300].map((v) => ({ value: v, label: `${v} %` }))}
          onChange={(longest) => saveSettings({ longest })}
        />
      </Row>
    </>
  );
}

function Spelling() {
  const s = useSettings();
  const langs = useQuery({ queryKey: ["spelling"], queryFn: ipc.spellingLanguages, staleTime: 0 });
  const words = useQuery({ queryKey: ["learned"], queryFn: ipc.learnedWords, staleTime: 0 });
  const add = async () => {
    const [path] = (await attempt(ipc.pickOpen("dictionary"))) ?? [];
    if (!path) return;
    const l = await attempt(ipc.addDictionary(path));
    if (l) say(`Added the dictionary for ${languageName(l)}.`);
    await langs.refetch();
  };
  return (
    <>
      <Row title="Check spelling while typing">
        <Switch
          label="Check spelling while typing"
          checked={s.spelling}
          onChange={(spelling) => saveSettings({ spelling })}
        />
      </Row>
      <Row
        title="Languages of Windows"
        hint={langs.data?.windows.map(languageName).join(", ") || "None are installed."}
      >
        {null}
      </Row>
      <p className="mt-2 text-ink-2">
        More come with Windows: open its settings, choose Time and language, then Language, and add the
        language with Basic typing.
      </p>
      <div className="mt-6 flex items-center justify-between border-rule border-b pb-2">
        <h3 className="font-medium">Added dictionaries</h3>
        <Button onClick={() => void add()}>Add a Hunspell dictionary…</Button>
      </div>
      {langs.data?.added.map((l) => (
        <div key={l} className="flex items-center justify-between border-rule border-b py-1.5">
          {languageName(l)}
          <Button
            kind="quiet"
            onClick={async () => {
              if (await worked(ipc.removeDictionary(l)))
                say(`Removed the dictionary for ${languageName(l)}.`);
              await langs.refetch();
            }}
          >
            Remove
          </Button>
        </div>
      ))}
      {!langs.data?.added.length && (
        <p className="py-2 text-ink-2">
          None. The dictionaries of LibreOffice and Firefox work: choose the .dic file that has an .aff file
          beside it.
        </p>
      )}
      <h3 className="mt-6 border-rule border-b pb-2 font-medium">Your own words</h3>
      {words.data?.length ? (
        <ul className="flex flex-wrap gap-1.5 py-3">
          {words.data.map(([l, w]) => (
            <li
              key={`${l} ${w}`}
              className="flex items-center rounded-m bg-press pl-2"
              title={languageName(l)}
            >
              <span lang={l}>{w}</span>
              <IconButton
                label={`Forget ${w}`}
                className="size-6!"
                onClick={async () => {
                  await attempt(ipc.learnWord(l, w, false));
                  await words.refetch();
                }}
              >
                <Cross />
              </IconButton>
            </li>
          ))}
        </ul>
      ) : (
        <p className="py-2 text-ink-2">
          None yet. Right-click a marked word and choose Add to my dictionary.
        </p>
      )}
    </>
  );
}

const PROVIDERS = [
  { value: "deepl", label: "DeepL" },
  { value: "google", label: "Google Cloud Translation" },
  { value: "microsoft", label: "Microsoft Translator" },
  { value: "libretranslate", label: "LibreTranslate (own server)" },
];
function Machine() {
  const s = useSettings();
  const status = useQuery({ queryKey: ["mt"], queryFn: ipc.mtStatus, staleTime: 0 });
  const [key, setKey] = useState("");
  const [result, setResult] = useState<{ text?: string; error?: AppError } | null>(null);
  const [busy, setBusy] = useState(false);
  const saved = status.data?.keys.includes(s.mtProvider);
  const turn = (on: boolean) => {
    if (!on) return saveSettings({ mtOn: false });
    show({
      type: "confirm",
      title: "Send text to a translation service?",
      body: "With machine translation on, segments you ask for leave this PC and go to the service you choose, under your own account and its terms. Many client agreements forbid this. It stays off in every project until you allow it there.",
      action: "Turn on",
      run: () => saveSettings({ mtOn: true }),
    });
  };
  const store = async (k: string) => {
    if (!(await worked(ipc.setMtKey(s.mtProvider, k)))) return;
    setKey("");
    setResult(null);
    await status.refetch();
    say(k ? "Saved the key in Windows Credential Manager." : "Removed the key.");
  };
  return (
    <>
      <Row
        title="Machine translation"
        hint="Off unless you turn it on. Results are marked MT, never confirmed by themselves, and never put into a memory before you confirm them."
      >
        <Switch label="Machine translation" checked={s.mtOn} onChange={turn} />
      </Row>
      {s.mtOn && (
        <div className="grid max-w-md gap-4 py-4">
          <Field label="Service">
            {(id) => (
              <Select
                id={id}
                label="Service"
                value={s.mtProvider}
                options={PROVIDERS}
                onChange={(mtProvider) => {
                  saveSettings({ mtProvider });
                  setResult(null);
                }}
              />
            )}
          </Field>
          {s.mtProvider === "libretranslate" && (
            <Field label="Address of the server">
              {(id) => (
                <Lazy
                  id={id}
                  value={s.mtUrl}
                  placeholder="https://translate.example.com"
                  onSave={(mtUrl) => saveSettings({ mtUrl })}
                />
              )}
            </Field>
          )}
          {s.mtProvider === "microsoft" && (
            <Field label="Region" hint="Needed for regional resources, such as westeurope.">
              {(id) => <Lazy id={id} value={s.mtRegion} onSave={(mtRegion) => saveSettings({ mtRegion })} />}
            </Field>
          )}
          <Field
            label="Your key"
            hint="Kept in Windows Credential Manager, not in the data file, backups or logs."
          >
            {(id) => (
              <span className="flex gap-2">
                <input
                  id={id}
                  type="password"
                  autoComplete="off"
                  className="control flex-1"
                  placeholder={
                    saved
                      ? "A key is saved"
                      : s.mtProvider === "libretranslate"
                        ? "Only if your server asks for one"
                        : ""
                  }
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                />
                {saved && !key ? (
                  <Button onClick={() => void store("")}>Remove key</Button>
                ) : (
                  <Button disabled={!key.trim()} onClick={() => void store(key)}>
                    Save key
                  </Button>
                )}
              </span>
            )}
          </Field>
          <div>
            <Button
              disabled={busy || (!saved && s.mtProvider !== "libretranslate")}
              onClick={async () => {
                setBusy(true);
                setResult(
                  await ipc.mtTest().then(
                    (text) => ({ text }),
                    (e) => ({ error: asError(e) }),
                  ),
                );
                setBusy(false);
              }}
            >
              {busy ? "Asking…" : "Try the key"}
            </Button>
            <span className="ml-3 text-12 text-ink-3">Sends “This key works.”</span>
          </div>
          {result?.text && <p>It answered: “{result.text}”</p>}
          {result?.error && <Problem error={result.error} />}
        </div>
      )}
    </>
  );
}

function Data() {
  const dir = useStore((s) => s.boot?.dataDir);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState("");
  const [restart, setRestart] = useState("");
  const run = async (label: string, f: () => Promise<void>) => {
    setError(null);
    setBusy(label);
    try {
      await f();
    } catch (e) {
      setError(asError(e));
    } finally {
      setBusy("");
    }
  };
  return (
    <>
      <Row title="Where your data is" hint={<span className="select-text break-all">{dir}</span>}>
        <span className="flex gap-2">
          <Button onClick={() => void attempt(ipc.openDataFolder())}>Show</Button>
          <Button
            disabled={busy !== ""}
            onClick={() =>
              void run("Copying your data", async () => {
                const folder = await ipc.pickFolder();
                if (!folder) return;
                await ipc.moveData(folder);
                setRestart(
                  "Your data was copied. Twinphrase uses the new folder after a restart. The old copy stays where it is.",
                );
              })
            }
          >
            Move…
          </Button>
        </span>
      </Row>
      <Row
        title="Export everything"
        hint="One ZIP with every project, original document, memory, term base and setting. Keys for machine translation are not in it."
      >
        <Button
          disabled={busy !== ""}
          onClick={() =>
            void run("Writing the backup", async () => {
              const path = await ipc.pickSave(
                "zip",
                `Twinphrase ${new Date().toLocaleDateString("en-CA")}.zip`,
              );
              if (!path) return;
              const bytes = await ipc.exportData(path);
              say(`Saved everything (${n(Math.ceil(bytes / 1024))} KB).`, {
                action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
              });
            })
          }
        >
          Export…
        </Button>
      </Row>
      <Row
        title="Restore a backup"
        hint="Replaces what is here now. The present data is kept beside it as before-restore.db."
      >
        <Button
          disabled={busy !== ""}
          onClick={() =>
            void run("Reading the backup", async () => {
              const [path] = await ipc.pickOpen("zip");
              if (!path) return;
              await ipc.restoreData(path);
              setRestart("The backup is ready and takes its place after a restart.");
            })
          }
        >
          Restore…
        </Button>
      </Row>
      {busy && <p className="py-3 text-ink-2">{busy}…</p>}
      {error && <Problem className="mt-4" error={error} />}
      {restart && (
        <div
          role="status"
          className="mt-4 flex items-center justify-between gap-4 rounded-m border border-ink px-3 py-2.5"
        >
          {restart}
          <Button kind="solid" onClick={() => void ipc.restart()}>
            Restart now
          </Button>
        </div>
      )}
    </>
  );
}

function About() {
  const boot = useStore((s) => s.boot);
  const [news, setNews] = useState("");
  const [version, setVersion] = useState<string | null>(null);
  if (!boot) return null;
  return (
    <>
      <Row
        title={`Twinphrase ${boot.version}`}
        hint={
          news ||
          (boot.updatesEnabled
            ? "Updates are looked for only when you ask."
            : "This copy does not look for updates.")
        }
      >
        {boot.updatesEnabled &&
          (version ? (
            <Button kind="solid" onClick={() => void attempt(ipc.installUpdate())}>
              Install {version}
            </Button>
          ) : (
            <Button
              onClick={async () => {
                const u = await attempt(ipc.checkUpdate());
                if (u === undefined) return;
                setVersion(u?.version ?? null);
                setNews(
                  u ? `Version ${u.version} is ready. ${u.notes ?? ""}` : "You have the latest version.",
                );
              }}
            >
              Look for updates
            </Button>
          ))}
      </Row>
      <Row
        title="Privacy"
        hint="Your documents, memories and terms stay on this PC. Twinphrase connects to the internet only for machine translation, if you turn it on, and for updates, if you ask for them. It collects nothing."
      >
        {null}
      </Row>
      <Row
        title="Free and open source"
        hint="Under the GNU Affero General Public License, version 3. You may use, study, share and change Twinphrase. It comes without any warranty."
      >
        <Button onClick={() => void attempt(ipc.openPage(true))}>Source code</Button>
      </Row>
      <Row
        title="Other people's work"
        hint="The Noto Sans fonts, under the SIL Open Font License 1.1, and the libraries inside Twinphrase, each under its own licence."
      >
        <Button onClick={() => void attempt(ipc.openNotices())}>Show licences</Button>
      </Row>
      <Row title="Keyboard shortcuts" hint="Everything can be done without the mouse.">
        <Button onClick={() => show({ type: "shortcuts" })}>Show</Button>
      </Row>
      <p className="pt-4 text-ink-2">
        Made by Waseem Anjum,{" "}
        <button
          type="button"
          className="underline decoration-edge underline-offset-3 hover:decoration-ink"
          onClick={() => void attempt(ipc.openPage(false))}
        >
          fabwaseem.com
        </button>
      </p>
      <p className="text-ink-2">Copyright © 2026 Waseem Anjum</p>
    </>
  );
}
