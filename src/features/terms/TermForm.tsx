// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { IconPlus } from "@tabler/icons-react";
import { useState } from "react";
import { Button, Cross, Field, IconButton, Select } from "@/components/ui";
import { type Concept, ipc, type Term, type Termbase } from "@/lib/ipc";
import { dirOf, languageName } from "@/lib/languages";
import { attempt, say, show, worked } from "@/lib/store";
import { inLang } from "./TermsPlace";

type Line = Term & { key: number };
let keys = 0;
const line = (lang: string, text = "", status: Term["status"] = "preferred"): Line => ({
  lang,
  text,
  status,
  pos: "",
  key: ++keys,
});

export function useTermForm(
  base: Termbase | undefined,
  concept?: Concept,
  preset?: { source: string; target: string },
) {
  const [src, tgt] = [base?.src ?? "", base?.tgt ?? ""];
  const at = (lang: string, text = "") => {
    const l = concept ? inLang(concept, lang).map((t) => ({ ...t, key: ++keys })) : [];
    return l.length ? l : [line(lang, text)];
  };
  const [from, setFrom] = useState(() => at(src, preset?.source));
  const [to, setTo] = useState(() => at(tgt, preset?.target));
  const [definition, setDefinition] = useState(concept?.definition ?? "");
  const [domain, setDomain] = useState(concept?.domain ?? "");
  const [note, setNote] = useState(concept?.note ?? "");
  const save = async (): Promise<number | undefined> => {
    if (!base) return;
    const strip = (l: Line[], lang: string): Term[] =>
      l.map(({ key: _, ...t }) => ({ ...t, lang: concept ? t.lang : lang }));
    const others =
      concept?.terms.filter((t) => !inLang(concept, src).includes(t) && !inLang(concept, tgt).includes(t)) ??
      [];
    const id = await attempt(
      ipc.saveConcept(base.id, {
        id: concept?.id ?? 0,
        terms: [...strip(from, src), ...strip(to, tgt), ...others],
        definition,
        domain,
        note,
      }),
    );
    if (id !== undefined) say(`Saved “${from[0]?.text.trim()}”.`);
    return id;
  };
  return {
    src,
    tgt,
    from,
    setFrom,
    to,
    setTo,
    definition,
    setDefinition,
    domain,
    setDomain,
    note,
    setNote,
    save,
  };
}

export function TermFields({ f }: { f: ReturnType<typeof useTermForm> }) {
  return (
    <div className="grid gap-5">
      <Lines lang={f.src} list={f.from} set={f.setFrom} />
      <Lines lang={f.tgt} list={f.to} set={f.setTo} status />
      <Field label="Definition">
        {(id) => (
          <textarea
            id={id}
            className="control h-16! resize-y py-1.5"
            value={f.definition}
            onChange={(e) => f.setDefinition(e.target.value)}
          />
        )}
      </Field>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Subject">
          {(id) => (
            <input
              id={id}
              className="control"
              value={f.domain}
              onChange={(e) => f.setDomain(e.target.value)}
            />
          )}
        </Field>
        <Field label="Note">
          {(id) => (
            <input id={id} className="control" value={f.note} onChange={(e) => f.setNote(e.target.value)} />
          )}
        </Field>
      </div>
    </div>
  );
}

function Lines({
  lang,
  list,
  set,
  status,
}: {
  lang: string;
  list: Line[];
  set: (l: Line[]) => void;
  status?: boolean;
}) {
  const change = (key: number, c: Partial<Term>) =>
    set(list.map((l) => (l.key === key ? { ...l, ...c } : l)));
  return (
    <fieldset className="grid gap-1.5">
      <legend className="mb-1 text-12 font-medium text-ink-2">{languageName(lang)}</legend>
      {list.map((l, i) => (
        <div key={l.key} className="flex gap-1.5">
          <input
            lang={lang}
            dir={dirOf(lang)}
            aria-label={`${languageName(lang)} ${i + 1}`}
            className="control flex-1 text-14"
            value={l.text}
            onChange={(e) => change(l.key, { text: e.target.value })}
          />
          {status && (
            <Select
              label="Use"
              className="w-28"
              value={l.status}
              onChange={(v) => change(l.key, { status: v })}
              options={[
                { value: "preferred", label: "Preferred" },
                { value: "allowed", label: "Allowed" },
                { value: "forbidden", label: "Forbidden" },
              ]}
            />
          )}
          <IconButton
            label="Remove this word"
            disabled={list.length === 1}
            onClick={() => set(list.filter((x) => x !== l))}
          >
            <Cross />
          </IconButton>
        </div>
      ))}
      <Button
        kind="quiet"
        className="-ml-2.5 justify-self-start"
        onClick={() => set([...list, line(lang, "", status ? "allowed" : "preferred")])}
      >
        <IconPlus size={13} stroke={1.6} />
        {status ? "Another translation" : "Another word for it"}
      </Button>
    </fieldset>
  );
}

/** The right page: one entry, ready to be changed. */
export function TermForm({
  base,
  concept,
  onSaved,
  onDeleted,
}: {
  base: Termbase;
  concept?: Concept;
  onSaved: (id: number) => void;
  onDeleted: () => void;
}) {
  const f = useTermForm(base, concept);
  const head = f.from[0]?.text;
  return (
    <form
      className="max-w-xl"
      onSubmit={async (e) => {
        e.preventDefault();
        const id = await f.save();
        if (id !== undefined) onSaved(id);
      }}
    >
      <h2 lang={base.src} className="mb-5 min-h-8 truncate text-22 font-semibold">
        {head || (concept ? "" : "New term")}
      </h2>
      <TermFields f={f} />
      <div className="mt-6 flex gap-2">
        <Button kind="solid" type="submit">
          Save
        </Button>
        {concept && (
          <Button
            kind="quiet"
            onClick={() =>
              show({
                type: "confirm",
                title: `Delete “${head}”?`,
                body: "The entry and its translations are removed from this term base. This cannot be undone.",
                action: "Delete entry",
                run: async () => {
                  if (await worked(ipc.deleteConcepts(base.id, [concept.id]))) {
                    say(`Deleted “${head}”.`);
                    onDeleted();
                  }
                },
              })
            }
          >
            Delete
          </Button>
        )}
      </div>
    </form>
  );
}
