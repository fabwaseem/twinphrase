// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { IconDots, IconPlus } from "@tabler/icons-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { PageHead, Spread } from "@/components/Spread";
import {
  Button,
  cx,
  Dialog,
  Empty,
  Field,
  IconButton,
  Loading,
  Menu,
  Problem,
  Segmented,
} from "@/components/ui";
import { NewResource, RenameDialog } from "@/features/dialogs/Resource";
import { useMemorySearch, wordHits } from "@/features/translate/Lookup";
import { reload } from "@/features/translate/session";
import { Text } from "@/features/translate/Text";
import { LearnDialog } from "@/features/versions/Learn";
import { date, n, plural } from "@/lib/format";
import { ipc, job, type Memory, type MemoryRow } from "@/lib/ipc";
import { dirOf, languageName, shortName } from "@/lib/languages";
import {
  asError,
  attempt,
  client,
  refresh,
  say,
  setUi,
  show,
  track,
  useMemories,
  useStore,
  worked,
} from "@/lib/store";

export async function importTmx(m: { id: number; name: string }) {
  const [path] = (await attempt(ipc.pickOpen("tmx"))) ?? [];
  if (!path) return;
  const r = await track(`Importing into ${m.name}`, (tell) =>
    job<{ added: number; known: number }>("import_tmx", { id: m.id, path }, tell),
  );
  await refresh("memories", "search");
  if (!r) return;
  const known = r.known ? ` ${plural(r.known, "unit was", "units were")} already there.` : "";
  say(`Added ${plural(r.added, "unit")}.${known}`);
}
async function exportTmx(m: Memory) {
  const path = await attempt(ipc.pickSave("tmx", `${m.name}.tmx`));
  if (!path) return;
  const c = await track(`Exporting ${m.name}`, (tell) => job<number>("export_tmx", { id: m.id, path }, tell));
  if (c !== undefined)
    say(`Saved ${plural(c, "unit")}.`, {
      action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
    });
}

export function MemoryPlace() {
  const { data, error, refetch } = useMemories();
  const chosen = useStore((s) => s.ui.memory);
  const [making, setMaking] = useState(false);
  const [learning, setLearning] = useState(false);
  const [naming, setNaming] = useState<Memory | null>(null);
  if (error)
    return <Problem className="m-auto max-w-xl" error={asError(error)} onRetry={() => void refetch()} />;
  if (!data) return <Loading />;
  const memory = data.find((m) => m.id === chosen) ?? data[0];
  const dialogs = (
    <>
      {learning && memory && <LearnDialog memory={memory} onClose={() => setLearning(false)} />}
      {making && (
        <NewResource
          what="memory"
          onClose={() => setMaking(false)}
          onMake={async (name, src, tgt) => {
            const id = await ipc.createMemory(name, src, tgt);
            await refresh("memories");
            setUi({ memory: id });
            return id;
          }}
        />
      )}
      {naming && (
        <RenameDialog
          name={naming.name}
          onClose={() => setNaming(null)}
          onRename={async (name) => {
            await ipc.renameMemory(naming.id, name);
            await refresh("memories", "search");
          }}
        />
      )}
    </>
  );
  if (!memory) {
    return (
      <>
        <Empty
          page
          title="No memory yet"
          action={
            <Button kind="solid" onClick={() => setMaking(true)}>
              New memory
            </Button>
          }
        >
          A memory keeps every sentence you confirm and offers it again when something like it comes up. Each
          new project makes one for its languages. You can also make one now and fill it from TMX files, or
          from documents you translated before.
        </Empty>
        {dialogs}
      </>
    );
  }
  const remove = (m: Memory) =>
    show({
      type: "confirm",
      title: `Delete “${m.name}”?`,
      body: `${plural(m.entries, "unit")} will be gone. ${m.projects ? `${plural(m.projects, "project uses", "projects use")} this memory. ` : ""}Export it as TMX first if you may need it again. This cannot be undone.`,
      action: "Delete memory",
      run: async () => {
        if (!(await worked(ipc.deleteMemory(m.id)))) return;
        await refresh("memories", "projects");
        say(`Deleted “${m.name}”.`);
      },
    });
  return (
    <Spread
      label="Memories"
      list={
        <>
          <PageHead>
            <h1 className="flex-1 font-semibold">Memories</h1>
            <Button onClick={() => setMaking(true)}>
              <IconPlus size={14} stroke={1.6} />
              New
            </Button>
          </PageHead>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {data.map((m) => (
              <button
                key={m.id}
                type="button"
                aria-current={m.id === memory.id || undefined}
                onClick={() => setUi({ memory: m.id })}
                className={cx(
                  "grid w-full gap-0.5 border-rule border-b px-4 py-2.5 text-left",
                  m.id === memory.id ? "bg-hover shadow-[inset_3px_0_0_var(--vermilion)]" : "hover:bg-hover",
                )}
              >
                <span className="truncate text-14 font-semibold">{m.name}</span>
                <span className="num flex justify-between text-12 text-ink-2">
                  <span>
                    {shortName(m.src)} to {shortName(m.tgt)}
                  </span>
                  <span>{plural(m.entries, "unit")}</span>
                </span>
              </button>
            ))}
          </div>
        </>
      }
    >
      <PageHead>
        <span className="min-w-0 flex-1 truncate text-ink-2">
          {languageName(memory.src)} to {languageName(memory.tgt)}
        </span>
        <Button kind="quiet" onClick={() => setLearning(true)}>
          Learn from documents…
        </Button>
        <Button kind="quiet" onClick={() => void importTmx(memory)}>
          Import TMX…
        </Button>
        <Button kind="quiet" disabled={!memory.entries} onClick={() => void exportTmx(memory)}>
          Export TMX…
        </Button>
        <Menu
          trigger={
            <IconButton label="More">
              <IconDots size={16} />
            </IconButton>
          }
          actions={[
            { label: "Rename…", run: () => setNaming(memory) },
            { label: "Delete…", run: () => remove(memory), apart: true },
          ]}
        />
      </PageHead>
      <Entries key={memory.id} m={memory} />
      {dialogs}
    </Spread>
  );
}

function Entries({ m }: { m: Memory }) {
  const [text, setText] = useState("");
  const [side, setSide] = useState<"both" | "source" | "target">("both");
  const [editing, setEditing] = useState<MemoryRow | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  const query = useDeferredValue(text);
  const q = useMemorySearch({ memory: m.id }, query, side, m.entries > 0);
  const rows = useMemo(() => q.data?.pages.flat() ?? [], [q.data]);
  const box = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => box.current,
    estimateSize: () => 48,
    overscan: 10,
    getItemKey: (i) => rows[i]?.id ?? i,
  });
  const items = v.getVirtualItems();
  const last = items[items.length - 1]?.index ?? 0;
  useEffect(() => {
    if (last > rows.length - 15 && q.hasNextPage && !q.isFetching) void q.fetchNextPage();
  }, [last, rows.length, q]);
  if (!m.entries) {
    return (
      <Empty
        title="This memory is empty"
        action={
          <Button kind="solid" onClick={() => void importTmx(m)}>
            Import a TMX file
          </Button>
        }
      >
        It fills by itself with every segment you confirm. You can also bring sentences from another program.
      </Empty>
    );
  }
  const remove = async (r: MemoryRow) => {
    if (!(await worked(ipc.deleteEntries([r.id])))) return;
    await refresh("search", "memories");
    say("Deleted one unit.");
  };
  return (
    <>
      <div className="flex items-center gap-2 border-rule border-b px-4 py-2">
        <input
          className="control flex-1"
          aria-label="Search this memory"
          placeholder="Search, or “exact words”"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        <Segmented
          label="Side to search"
          value={side}
          onChange={setSide}
          options={[
            { value: "both", label: "Both" },
            { value: "source", label: shortName(m.src) },
            { value: "target", label: shortName(m.tgt) },
          ]}
        />
      </div>
      {q.error && <Problem className="m-4" error={asError(q.error)} onRetry={() => void q.refetch()} />}
      <div ref={box} className="min-h-0 flex-1 overflow-y-auto">
        {!rows.length && !q.isFetching && (
          <Empty title="Nothing found">Try fewer words or only the beginning of one.</Empty>
        )}
        <div className="relative" style={{ height: v.getTotalSize() }}>
          {items.map((i) => {
            const r = rows[i.index];
            if (!r) return null;
            return (
              <div
                key={i.key}
                ref={v.measureElement}
                data-index={i.index}
                className="absolute inset-x-0"
                style={{ transform: `translateY(${i.start}px)` }}
              >
                {/* biome-ignore lint/a11y/noStaticElementInteractions: the buttons inside do the same */}
                <div
                  className="group grid grid-cols-[1fr_40px_1fr_84px] border-rule border-b py-2 pl-4 text-14 hover:bg-hover"
                  onDoubleClick={() => setEditing(r)}
                  onFocus={() => setPicked(r.id)}
                >
                  <p className="text" lang={m.src} dir={dirOf(m.src)}>
                    <Text seg={r.source} tags={[]} marks={wordHits(r.source, query)} />
                  </p>
                  <span className="-my-2 bg-[linear-gradient(90deg,transparent,var(--fold)_46%,transparent_50.5%,var(--fold)_51%,transparent)]" />
                  <p
                    className="text"
                    lang={m.tgt}
                    dir={dirOf(m.tgt)}
                    title={[r.by, date(r.changed), r.note].filter(Boolean).join(", ")}
                  >
                    <Text seg={r.target} tags={[]} marks={wordHits(r.target, query)} />
                  </p>
                  <span
                    className={cx(
                      "flex justify-end pr-2 opacity-0 focus-within:opacity-100 group-hover:opacity-100",
                      picked === r.id && "opacity-100",
                    )}
                  >
                    <Menu
                      trigger={
                        <IconButton label="More" className="h-6!">
                          <IconDots size={15} />
                        </IconButton>
                      }
                      actions={[
                        { label: "Edit translation…", run: () => setEditing(r) },
                        { label: "Delete", run: () => void remove(r) },
                      ]}
                    />
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      </div>
      <p className="num border-rule border-t px-4 py-1.5 text-12 text-ink-3">
        {query
          ? `${n(rows.length)}${q.hasNextPage ? " or more" : ""} found`
          : `${plural(m.entries, "unit")}, newest first`}
      </p>
      {editing && <EditEntry row={editing} m={m} onClose={() => setEditing(null)} />}
    </>
  );
}

function EditEntry({ row, m, onClose }: { row: MemoryRow; m: Memory; onClose: () => void }) {
  // Tags are shown as {1} … {/1}, which is enough to move them while correcting a sentence.
  const write = (s: MemoryRow["target"]) =>
    s
      .map((i) =>
        typeof i === "string" ? i : i[1] === "c" ? `{/${i[0]}}` : i[1] === "o" ? `{${i[0]}}` : `{${i[0]}/}`,
      )
      .join("");
  const read = (t: string): MemoryRow["target"] =>
    t.split(/(\{\/?\d+\/?\})/).map((p) => {
      const x = /^\{(\/?)(\d+)(\/?)\}$/.exec(p);
      const known = x && row.source.some((i) => typeof i !== "string" && i[0] === Number(x[2]));
      return x && known ? [Number(x[2]), x[1] ? "c" : x[3] ? "s" : "o"] : p;
    });
  const [text, setText] = useState(write(row.target));
  const save = async () => {
    if (!(await worked(ipc.editEntry(row.id, read(text))))) return;
    await refresh("search");
    client.removeQueries({ queryKey: ["suggest"] });
    void reload();
    onClose();
    say("Saved the unit.");
  };
  return (
    <Dialog
      title="Edit unit"
      onClose={onClose}
      width={620}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" onClick={() => void save()}>
            Save
          </Button>
        </>
      }
    >
      <p className="text mb-4 text-14" lang={m.src} dir={dirOf(m.src)}>
        <Text seg={row.source} tags={[]} />
      </p>
      <Field label={`Translation in ${languageName(m.tgt)}`}>
        {(id) => (
          <textarea
            id={id}
            lang={m.tgt}
            dir={dirOf(m.tgt)}
            className="control h-28! resize-y py-1.5 text-14 leading-relaxed"
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
        )}
      </Field>
    </Dialog>
  );
}
