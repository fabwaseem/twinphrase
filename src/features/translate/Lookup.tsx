// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useInfiniteQuery } from "@tanstack/react-query";
import { useDeferredValue, useEffect, useRef } from "react";
import { create } from "zustand";
import { Button, Empty, Problem, Segmented } from "@/components/ui";
import { date } from "@/lib/format";
import { ipc, type MemoryRow, type Seg } from "@/lib/ipc";
import { dirOf, shortName } from "@/lib/languages";
import { plain } from "@/lib/seg";
import { asError, useProject } from "@/lib/store";
import { toFragment } from "./doc";
import { editor, focusEditor } from "./Editor";
import { Text } from "./Text";

type Side = "both" | "source" | "target";
const useLookup = create<{ text: string; side: Side; asked: number }>(() => ({
  text: "",
  side: "both",
  asked: 0,
}));
export function lookUp(text: string) {
  useLookup.setState((s) => ({ text: text.trim(), asked: s.asked + 1 }));
}

const PAGE = 60;
export function useMemorySearch(
  where: { project?: number; memory?: number },
  query: string,
  side: Side,
  on = true,
) {
  return useInfiniteQuery({
    queryKey: ["search", where, query, side],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => ipc.searchMemory({ ...where, query, side, offset: pageParam, limit: PAGE }),
    getNextPageParam: (last, all) => (last.length === PAGE ? all.length * PAGE : undefined),
    enabled: on,
    staleTime: 0,
    placeholderData: (old) => old,
  });
}
/** Where the words of a search stand in a text. */
export function wordHits(seg: Seg, query: string) {
  const text = plain(seg).toLowerCase();
  const words = query.split('"').flatMap((p, i) => (i % 2 ? [p] : p.split(/\s+/)));
  return words.filter(Boolean).flatMap((w) => {
    const out = [];
    for (let at = text.indexOf(w.toLowerCase()); at >= 0; at = text.indexOf(w.toLowerCase(), at + w.length))
      out.push(at);
    return out.map((from) => ({ from, to: from + w.length, kind: "hit" as const }));
  });
}

/** Concordance: how a word was translated before. */
export function Lookup() {
  const { text, side, asked } = useLookup();
  const project = useProject();
  const box = useRef<HTMLInputElement>(null);
  const query = useDeferredValue(text);
  const q = useMemorySearch({ project: project?.id }, query, side, query.length > 1 && project !== undefined);
  useEffect(() => {
    if (asked) box.current?.select();
  }, [asked]);
  if (!project) return null;
  const rows = query.length > 1 ? (q.data?.pages.flat() ?? []) : [];
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="grid gap-2 border-rule border-b p-3">
        <input
          ref={box}
          className="control"
          aria-label="Look up in memories"
          placeholder="A word or “exact words”"
          value={text}
          onChange={(e) => useLookup.setState({ text: e.target.value })}
          onKeyDown={(e) => e.key === "Escape" && focusEditor()}
        />
        <Segmented
          label="Side to search"
          value={side}
          onChange={(v) => useLookup.setState({ side: v })}
          options={[
            { value: "both", label: "Both" },
            { value: "source", label: shortName(project.src) },
            { value: "target", label: shortName(project.tgt) },
          ]}
        />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {q.error && <Problem className="m-3" error={asError(q.error)} onRetry={() => void q.refetch()} />}
        {!rows.length && !q.error && (
          <Empty title={query.length > 1 && !q.isFetching ? "Not in your memories" : "Look up a word"}>
            {query.length > 1 && !q.isFetching
              ? "Try fewer words or only the beginning of one."
              : "See every sentence where a word was translated before. Select it in the text and press Ctrl+Shift+F."}
          </Empty>
        )}
        <ul>
          {rows.map((r) => (
            <Row key={r.id} row={r} query={query} src={project.src} tgt={project.tgt} />
          ))}
        </ul>
        {q.hasNextPage && rows.length > 0 && (
          <Button kind="quiet" className="m-2" onClick={() => void q.fetchNextPage()}>
            Show more
          </Button>
        )}
      </div>
    </div>
  );
}
function Row({ row, query, src, tgt }: { row: MemoryRow; query: string; src: string; tgt: string }) {
  return (
    <li className="grid gap-1 border-rule border-b px-3 py-2.5">
      <p className="text text-ink-2" lang={src} dir={dirOf(src)}>
        <Text seg={row.source} tags={[]} marks={wordHits(row.source, query)} />
      </p>
      <p className="text" lang={tgt} dir={dirOf(tgt)}>
        <Text seg={row.target} tags={[]} marks={wordHits(row.target, query)} />
      </p>
      <div className="flex items-center justify-between gap-2 text-12 text-ink-3">
        <span className="truncate">{[row.memory, row.by, date(row.changed)].filter(Boolean).join(", ")}</span>
        <Button
          kind="quiet"
          className="h-6! px-1.5!"
          onClick={() => {
            const sel = window.getSelection()?.toString().trim();
            const all = plain(row.target);
            const v = editor.view;
            if (v) {
              const { from, to } = v.state.selection;
              v.dispatch(
                v.state.tr
                  .replaceWith(from, to, toFragment([sel && all.includes(sel) ? sel : all], []))
                  .scrollIntoView(),
              );
            }
            focusEditor();
          }}
        >
          Insert
        </Button>
      </div>
    </li>
  );
}
