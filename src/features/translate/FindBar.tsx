// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useRef, useState } from "react";
import { Button, Check, Cross, IconButton, Segmented } from "@/components/ui";
import { plural } from "@/lib/format";
import { ipc, type Query } from "@/lib/ipc";
import { shortName } from "@/lib/languages";
import { useProject } from "@/lib/store";
import { focusEditor } from "./Editor";
import { patch, replace, search, step, useSession, visit } from "./session";

let last: Query = { text: "", side: "target", regex: false, case: false, whole: false };
let lastWith = "";
export function presetFind(text: string) {
  if (text) last = { ...last, text };
}

export function FindBar() {
  const project = useProject();
  const [q, setQ] = useState(last);
  const [w, setWith] = useState(lastWith);
  const [scope, setScope] = useState<"file" | "project">("file");
  const find = useSession((s) => s.find);
  const active = useSession((s) => s.active);
  const list = useSession((s) => s.list);
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => box.current?.select(), []);
  useEffect(() => {
    last = q;
    lastWith = w;
    const t = setTimeout(() => void search(q, scope), 250);
    return () => clearTimeout(t);
  }, [q, scope, w]);
  const close = () => {
    patch({ finding: false, find: null });
    requestAnimationFrame(focusEditor);
  };
  const total = [...(find?.hits.values() ?? [])].reduce((a, b) => a + b, 0);
  const here = list.filter((s) => find?.hits.has(s.id)).length;
  const elsewhere = (find?.hits.size ?? 0) - here;
  const set = (c: Partial<Query>) => setQ({ ...q, ...c });
  return (
    <form
      aria-label="Find and replace"
      className="grid shrink-0 gap-2 border-rule border-b bg-hover px-3 py-2"
      onSubmit={(e) => {
        e.preventDefault();
        step(1);
        requestAnimationFrame(() => box.current?.focus());
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <div className="flex flex-wrap items-center gap-2">
        <input
          ref={box}
          aria-label="Find"
          placeholder="Find"
          className="control w-56 flex-1"
          value={q.text}
          onChange={(e) => set({ text: e.target.value })}
        />
        <Segmented
          label="Where to look"
          value={q.side}
          onChange={(side) => set({ side })}
          options={[
            { value: "source", label: shortName(project?.src ?? "") },
            { value: "target", label: shortName(project?.tgt ?? "") },
          ]}
        />
        <Segmented
          label="How far to look"
          value={scope}
          onChange={setScope}
          options={[
            { value: "file", label: "This file" },
            { value: "project", label: "Project" },
          ]}
        />
        <span className="num min-w-24 text-12 text-ink-2" aria-live="polite">
          {q.text && find
            ? total
              ? `${plural(total, "place")}${elsewhere ? `, ${elsewhere} in other files` : ""}`
              : "Not found"
            : ""}
        </span>
        <IconButton label="Close" keys="Esc" onClick={close}>
          <Cross />
        </IconButton>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <input
          aria-label="Replace with"
          placeholder="Replace with"
          className="control w-56 flex-1"
          disabled={q.side === "source"}
          value={w}
          onChange={(e) => setWith(e.target.value)}
        />
        <Button
          disabled={q.side === "source" || active === null || !find?.hits.has(active)}
          onClick={() => void replace(q, w, scope, active)}
        >
          Replace here
        </Button>
        <Button disabled={q.side === "source" || !total} onClick={() => void replace(q, w, scope, null)}>
          Replace all
        </Button>
        {elsewhere > 0 && (
          <Button
            kind="quiet"
            onClick={() => {
              const other = project?.files.find((f) => f.id !== useSession.getState().file);
              const id = [...(find?.hits.keys() ?? [])].find((i) => !list.some((s) => s.id === i));
              if (other && id !== undefined) void nextFile(id, q, scope);
            }}
          >
            Next file
          </Button>
        )}
        <span className="flex items-center gap-4 text-12">
          <Check checked={q.case} onChange={(v) => set({ case: v })}>
            Match case
          </Check>
          <Check checked={q.whole} onChange={(v) => set({ whole: v })}>
            Whole words
          </Check>
          <Check checked={q.regex} onChange={(v) => set({ regex: v })}>
            Regular expression
          </Check>
        </span>
      </div>
    </form>
  );
}
async function nextFile(segment: number, q: Query, scope: "file" | "project") {
  const p = useSession.getState().project;
  const hit = p === null ? undefined : (await ipc.find(p, null, q)).find((h) => h.segment === segment);
  if (!hit) return;
  await visit(hit.file, segment);
  await search(q, scope);
}
