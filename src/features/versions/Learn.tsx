// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useMemo, useState } from "react";
import { Button, Check, Dialog, Problem, Segmented } from "@/components/ui";
import { Text } from "@/features/translate/Text";
import { n, plural } from "@/lib/format";
import { type AppError, ipc, type Memory, type Pair } from "@/lib/ipc";
import { dirOf, languageName } from "@/lib/languages";
import { asError, refresh, say } from "@/lib/store";
import { Facing, FEW } from "./Facing";

const last = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** Turns a document and its translation into memory units. */
export function LearnDialog({ memory: m, onClose }: { memory: Memory; onClose: () => void }) {
  const [files, setFiles] = useState<{ source?: string; target?: string }>({});
  const [list, setList] = useState<Pair[] | null>(null);
  const [no, setNo] = useState<ReadonlySet<number>>(new Set());
  const [only, setOnly] = useState<"all" | "unsure">("all");
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  const unsure = useMemo(() => list?.filter((p) => !p.sure).length ?? 0, [list]);
  const rows = useMemo(
    () => (list ?? []).map((p, i) => ({ p, i })).filter((r) => only === "all" || !r.p.sure),
    [list, only],
  );
  const run = async <T,>(f: () => Promise<T>) => {
    setError(null);
    setBusy(true);
    try {
      return await f();
    } catch (e) {
      setError(asError(e));
    } finally {
      setBusy(false);
    }
  };
  const pick = (side: "source" | "target") =>
    run(async () => {
      const [path] = await ipc.pickOpen("document");
      if (path) setFiles((f) => ({ ...f, [side]: path }));
    });
  const line = () =>
    run(async () => {
      const pairs = await ipc.readPairs(files.source ?? "", files.target ?? null, m.src, m.tgt);
      setList(pairs);
      setNo(new Set(pairs.flatMap((p, i) => (p.sure ? [] : [i]))));
    });
  const add = () =>
    run(async () => {
      const r = await ipc.addPairs(
        m.id,
        (list ?? []).filter((_, i) => !no.has(i)),
      );
      await refresh("memories", "search");
      say(`Added ${plural(r.added, "unit")} to ${m.name}.`);
      onClose();
    });
  const one = (side: "source" | "target", lang: string) => (
    <div className="flex items-center justify-between gap-4 border-rule border-b py-2.5">
      <span className="min-w-0">
        <span className="block font-medium">{languageName(lang)}</span>
        <span className="block truncate text-ink-2" title={files[side]}>
          {files[side]
            ? last(files[side] ?? "")
            : side === "source"
              ? "The original document"
              : "Its translation"}
        </span>
      </span>
      <Button onClick={() => void pick(side)}>{files[side] ? "Change…" : "Choose…"}</Button>
    </div>
  );
  const chosen = (list?.length ?? 0) - no.size;
  return (
    <Dialog
      title={`Learn from documents into ${m.name}`}
      onClose={onClose}
      width={list ? 1080 : 520}
      tall={(list?.length ?? 0) > FEW}
      note={list && `${n(chosen)} of ${plural(list.length, "pair")} chosen`}
      actions={
        <>
          <Button onClick={() => (list ? setList(null) : onClose())}>{list ? "Back" : "Cancel"}</Button>
          {list ? (
            <Button kind="solid" disabled={busy || !chosen} onClick={() => void add()}>
              Add {plural(chosen, "unit")}
            </Button>
          ) : (
            <Button kind="solid" disabled={busy || !files.source} onClick={() => void line()}>
              {busy ? "Lining up the sentences…" : "Line up the sentences"}
            </Button>
          )}
        </>
      }
    >
      {error && <Problem className="mb-3" error={error} />}
      {!list && (
        <>
          <p className="mb-3 text-ink-2">
            Work you finished in other programs can help here too. Choose a document and its translation. A
            bilingual file such as XLIFF needs no second one.
          </p>
          {one("source", m.src)}
          {one("target", m.tgt)}
        </>
      )}
      {list && (
        <div className="flex h-full min-h-0 flex-col gap-3">
          <div className="flex shrink-0 items-center gap-4">
            <Segmented
              label="Show"
              value={only}
              onChange={setOnly}
              options={[
                { value: "all", label: `All ${n(list.length)}` },
                { value: "unsure", label: `Not certain ${n(unsure)}` },
              ]}
            />
            <span className="text-ink-2">
              Lengths and numbers agree in {n(list.length - unsure)}. Tick the others after you have read
              them.
            </span>
          </div>
          <Facing
            rows={rows}
            label="Sentence pairs"
            gutter={64}
            total={list.length}
            left={languageName(m.src)}
            right={languageName(m.tgt)}
          >
            {({ p, i }) => [
              <Check
                key="c"
                checked={!no.has(i)}
                onChange={(on) => {
                  const next = new Set(no);
                  if (on) next.delete(i);
                  else next.add(i);
                  setNo(next);
                }}
              >
                <span className="sr-only">Add pair </span>
                <span className="num text-12 text-ink-3">{n(i + 1)}</span>
              </Check>,
              <p key="a" className="text" lang={m.src} dir={dirOf(m.src)}>
                <Text seg={p.source} tags={[]} />
              </p>,
              <p key="b" className="text" lang={m.tgt} dir={dirOf(m.tgt)}>
                <Text seg={p.target} tags={[]} />
              </p>,
            ]}
          </Facing>
        </div>
      )}
    </Dialog>
  );
}
