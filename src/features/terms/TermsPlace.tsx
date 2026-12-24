// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { IconDots, IconPlus } from "@tabler/icons-react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { PageHead } from "@/components/Spread";
import { Button, cx, Empty, IconButton, Loading, Menu, Problem, Select } from "@/components/ui";
import { NewResource, RenameDialog } from "@/features/dialogs/Resource";
import { plural } from "@/lib/format";
import { type Concept, type ConceptPage, ipc, type Term, type Termbase } from "@/lib/ipc";
import { dirOf, shortName } from "@/lib/languages";
import { asError, attempt, refresh, say, setUi, show, useStore, useTermbases, worked } from "@/lib/store";
import { TermForm } from "./TermForm";

const PAGE = 100;
export const main = (l: string) => l.split("-")[0]?.toLowerCase() ?? l;
export const inLang = (c: Concept, lang: string) => c.terms.filter((t) => main(t.lang) === main(lang));

async function importTerms(b: Termbase) {
  const [path] = (await attempt(ipc.pickOpen("terms"))) ?? [];
  if (!path) return;
  const r = await attempt(ipc.importTerms(b.id, path));
  await refresh("termbases", "concepts");
  if (!r) return;
  const more = [
    r.known && `${plural(r.known, "was", "were")} already there`,
    r.skipped && `${plural(r.skipped, "has", "have")} no term in both languages`,
  ].filter(Boolean);
  say(`Added ${plural(r.added, "entry", "entries")}.${more.length ? ` ${more.join(", ")}.` : ""}`);
}
async function exportTerms(b: Termbase) {
  const path = await attempt(ipc.pickSave("tbx", `${b.name}.tbx`));
  if (!path) return;
  const c = await attempt(ipc.exportTerms(b.id, path));
  if (c !== undefined)
    say(`Saved ${plural(c, "entry", "entries")}.`, {
      action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
    });
}

export function TermsPlace() {
  const { data, error, refetch } = useTermbases();
  const chosen = useStore((s) => s.ui.termbase);
  const [making, setMaking] = useState(false);
  const [naming, setNaming] = useState<Termbase | null>(null);
  if (error)
    return <Problem className="m-auto max-w-xl" error={asError(error)} onRetry={() => void refetch()} />;
  if (!data) return <Loading />;
  const base = data.find((b) => b.id === chosen) ?? data[0];
  const dialogs = (
    <>
      {making && (
        <NewResource
          what="term base"
          onClose={() => setMaking(false)}
          onMake={async (name, src, tgt) => {
            const id = await ipc.createTermbase(name, src, tgt);
            await refresh("termbases");
            setUi({ termbase: id });
            return id;
          }}
        />
      )}
      {naming && (
        <RenameDialog
          name={naming.name}
          onClose={() => setNaming(null)}
          onRename={async (name) => {
            await ipc.renameTermbase(naming.id, name);
            await refresh("termbases");
          }}
        />
      )}
    </>
  );
  if (!base) {
    return (
      <>
        <Empty
          page
          title="No term base yet"
          action={
            <Button kind="solid" onClick={() => setMaking(true)}>
              New term base
            </Button>
          }
        >
          A term base is your own dictionary for a client or a subject. While you translate, its words are
          tied to their translation, and words the client does not want are pointed out.
        </Empty>
        {dialogs}
      </>
    );
  }
  const remove = () =>
    show({
      type: "confirm",
      title: `Delete “${base.name}”?`,
      body: `${plural(base.concepts, "entry", "entries")} will be gone. Export it first if you may need it again. This cannot be undone.`,
      action: "Delete term base",
      run: async () => {
        if (!(await worked(ipc.deleteTermbase(base.id)))) return;
        await refresh("termbases", "projects");
        say(`Deleted “${base.name}”.`);
      },
    });
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <h1 className="sr-only">Terms</h1>
      <PageHead>
        <Select
          label="Term base"
          quiet
          className="-ml-2 max-w-72 font-semibold text-ink!"
          value={base.id}
          options={data.map((b) => ({ value: b.id, label: b.name }))}
          onChange={(id) => setUi({ termbase: id })}
        />
        <span className="min-w-0 flex-1 truncate text-ink-3">
          {shortName(base.src)} to {shortName(base.tgt)}
        </span>
        <Button kind="quiet" onClick={() => void importTerms(base)}>
          Import…
        </Button>
        <Button kind="quiet" disabled={!base.concepts} onClick={() => void exportTerms(base)}>
          Export…
        </Button>
        <Menu
          trigger={
            <IconButton label="More">
              <IconDots size={16} />
            </IconButton>
          }
          actions={[
            { label: "New term base…", run: () => setMaking(true) },
            { label: "Rename…", run: () => setNaming(base) },
            { label: "Delete…", run: remove, apart: true },
          ]}
        />
      </PageHead>
      <Dictionary key={base.id} base={base} />
      {dialogs}
    </div>
  );
}

/** The term base as an open dictionary: entries on the left page, the chosen one on the right. */
function Dictionary({ base }: { base: Termbase }) {
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState<number | "new" | null>(null);
  const query = useDeferredValue(text);
  const q = useInfiniteQuery({
    queryKey: ["concepts", base.id, query],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => ipc.concepts(base.id, query, pageParam, PAGE),
    getNextPageParam: (last: ConceptPage, all) =>
      all.length * PAGE < last.total ? all.length * PAGE : undefined,
    placeholderData: (old) => old,
  });
  const list = useMemo(() => q.data?.pages.flatMap((p) => p.concepts) ?? [], [q.data]);
  const head = q.data?.pages[0];
  const box = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: list.length,
    getScrollElement: () => box.current,
    estimateSize: () => 52,
    overscan: 8,
    getItemKey: (i) => list[i]?.id ?? i,
  });
  const items = v.getVirtualItems();
  const lastIndex = items[items.length - 1]?.index ?? 0;
  useEffect(() => {
    if (lastIndex > list.length - 20 && q.hasNextPage && !q.isFetching) void q.fetchNextPage();
  }, [lastIndex, list.length, q]);
  const top = v.scrollOffset ?? 0;
  const seen = items.filter((i) => i.end > top + 2 && i.start < top + (box.current?.clientHeight ?? 0) - 2);
  const word = (i: number | undefined) =>
    inLang(list[i ?? 0] ?? { id: 0, terms: [], definition: "", domain: "", note: "" }, base.src)[0]?.text ??
    "";
  const concept = chosen === "new" ? undefined : (list.find((c) => c.id === chosen) ?? list[0]);
  const jump = async (at: number) => {
    let have = list.length;
    while (have <= at) {
      const r = await q.fetchNextPage();
      const now = r.data?.pages.flatMap((p) => p.concepts).length ?? 0;
      if (now <= have) break;
      have = now;
    }
    requestAnimationFrame(() => v.scrollToIndex(at, { align: "start" }));
  };
  const letters = head?.letters ?? [];
  return (
    <div className="flex min-h-0 flex-1">
      <section aria-label="Entries" className="flex w-1/2 flex-col">
        <div className="flex items-center gap-2 border-rule border-b py-2 pr-4 pl-4">
          <input
            className="control flex-1"
            aria-label="Search terms"
            placeholder={`Search ${plural(base.concepts, "entry", "entries")}`}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          <Button kind="solid" onClick={() => setChosen("new")}>
            <IconPlus size={14} stroke={1.6} />
            New term
          </Button>
        </div>
        <div className="flex h-7 items-center justify-between border-ink border-b px-4">
          <span lang={base.src} className="guide truncate">
            {word(seen[0]?.index)}
          </span>
          <span lang={base.src} className="guide truncate">
            {word(seen[seen.length - 1]?.index)}
          </span>
        </div>
        <div className="flex min-h-0 flex-1">
          <nav
            aria-label="Letters"
            className="flex w-9 shrink-0 flex-col items-center overflow-y-auto border-rule border-r py-1.5"
            style={{ scrollbarWidth: "none" }}
          >
            {letters.map(([l, at]) => (
              <button
                key={l}
                type="button"
                className="guide min-h-6 w-full shrink-0 text-12 text-ink-2 hover:bg-press hover:text-ink"
                onClick={() => void jump(at)}
              >
                {l}
              </button>
            ))}
          </nav>
          <div ref={box} className="min-w-0 flex-1 overflow-y-auto">
            {q.error && <Problem className="m-4" error={asError(q.error)} onRetry={() => void q.refetch()} />}
            {!list.length && !q.isFetching && (
              <Empty title={query ? "Nothing found" : "No entries yet"}>
                {query
                  ? "Try the beginning of the word."
                  : "Add your first term, or import a TBX or CSV file. While you translate, select a word and press Ctrl+T."}
              </Empty>
            )}
            <div className="relative" style={{ height: v.getTotalSize() }}>
              {items.map((i) => {
                const c = list[i.index];
                if (!c) return null;
                return (
                  <div
                    key={i.key}
                    ref={v.measureElement}
                    data-index={i.index}
                    className="absolute inset-x-0"
                    style={{ transform: `translateY(${i.start}px)` }}
                  >
                    <button
                      type="button"
                      aria-current={c.id === concept?.id || undefined}
                      onClick={() => setChosen(c.id)}
                      className={cx(
                        "block w-full border-rule border-b py-2 pr-5 pl-4 text-left text-14 leading-snug",
                        c.id === concept?.id
                          ? "bg-hover shadow-[inset_3px_0_0_var(--vermilion)]"
                          : "hover:bg-hover",
                      )}
                    >
                      <Entry c={c} base={base} />
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </section>
      <div
        aria-hidden="true"
        className="w-10 shrink-0 bg-[linear-gradient(90deg,transparent,var(--fold)_46%,transparent_50.5%,var(--fold)_51%,transparent)]"
      />
      <section aria-label="Entry" className="min-w-0 flex-1 overflow-y-auto py-6 pr-10 pl-4">
        {(concept || chosen === "new") && (
          <TermForm
            key={chosen === "new" ? "new" : concept?.id}
            base={base}
            concept={chosen === "new" ? undefined : concept}
            onSaved={(id) => {
              void refresh("concepts", "termbases");
              setChosen(id);
            }}
            onDeleted={() => {
              void refresh("concepts", "termbases");
              setChosen(null);
            }}
          />
        )}
      </section>
    </div>
  );
}

const words = (list: Term[]) => list.map((t) => t.text).join(", ");
/** Headword, subject, translations, then what must not be used. */
export function Entry({ c, base }: { c: Concept; base: { src: string; tgt: string } }) {
  const [a, b] = [inLang(c, base.src), inLang(c, base.tgt)];
  const bad = b.filter((t) => t.status === "forbidden");
  const pos = a.find((t) => t.pos)?.pos;
  return (
    <>
      <b lang={base.src} className="font-semibold">
        {words(a)}
      </b>
      {pos && <i className="text-12 text-ink-3"> {pos}</i>}
      {c.domain && <i className="text-12 text-ink-3"> {c.domain}</i>}{" "}
      <span lang={base.tgt} dir={dirOf(base.tgt)}>
        {words(b.filter((t) => t.status !== "forbidden"))}
      </span>
      {bad.length > 0 && (
        <span className="text-12 text-ink-2">
          {" "}
          not <s lang={base.tgt}>{words(bad)}</s>
        </span>
      )}
    </>
  );
}
