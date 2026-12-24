// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import {
  IconArrowBackUp,
  IconArrowForwardUp,
  IconChevronDown,
  IconDots,
  IconDownload,
  IconListCheck,
  IconSearch,
  IconStack2,
} from "@tabler/icons-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Divider, Empty, IconButton, Loading, Menu, Problem, Select } from "@/components/ui";
import { fileActions } from "@/features/versions/actions";
import { languageName } from "@/lib/languages";
import { go, setUi, show, useProject, useStore } from "@/lib/store";
import { Checks, runChecks } from "./Checks";
import { FindBar } from "./FindBar";
import { Lookup } from "./Lookup";
import { Matches } from "./Matches";
import { Preview } from "./Preview";
import { COLUMNS, Row } from "./Row";
import { closeFile, type Filter, openFile, patch, undo, useSession, visible } from "./session";

const FILTERS: { value: Filter; label: string }[] = [
  { value: "all", label: "All segments" },
  { value: "open", label: "Not confirmed" },
  { value: "new", label: "Not translated" },
  { value: "draft", label: "Drafts" },
  { value: "confirmed", label: "Confirmed" },
  { value: "fuzzy", label: "Fuzzy matches" },
  { value: "repeated", label: "Repeated" },
  { value: "mt", label: "Machine translation" },
  { value: "comment", label: "With a comment" },
];
const CHANGED = { value: "changed" as const, label: "Changed by the client" };
const PANELS = [
  { value: "matches", label: "Matches" },
  { value: "lookup", label: "Look up" },
  { value: "preview", label: "Preview" },
  { value: "checks", label: "Checks" },
] as const;

export function Translate() {
  const project = useProject();
  const { file, error, finding, filter, undo: back, redo: again } = useSession();
  const updated = useSession((s) => Object.keys(s.was).length > 0);
  const files = useStore((s) => s.ui.files);
  const { panel, panelWidth } = useStore((s) => s.ui);
  const wanted = project && (project.files.find((f) => f.id === files[project.id]) ?? project.files[0]);
  const wantedId = wanted?.id;
  const projectId = project?.id;
  useEffect(() => {
    if (projectId !== undefined && wantedId !== undefined && useSession.getState().file !== wantedId)
      void openFile(projectId, wantedId);
    if (wantedId === undefined && useSession.getState().file !== null) closeFile();
  }, [projectId, wantedId]);

  if (!project || !wanted) {
    return (
      <Empty
        page
        title={project ? "This project has no files yet" : "No project is open"}
        action={
          <Button
            kind="solid"
            onClick={() => (project ? show({ type: "project", id: project.id }) : go("projects"))}
          >
            {project ? "Add files" : "Go to projects"}
          </Button>
        }
      >
        {project
          ? "Add a document to start translating."
          : "Open a project to see its text here, both languages side by side."}
      </Empty>
    );
  }
  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <h1 className="sr-only">
        {wanted.name}, {project.name}
      </h1>
      <section className="flex min-w-0 flex-1 flex-col" aria-label="Segments">
        <div className="flex h-10 shrink-0 items-center gap-1.5 border-rule border-b px-3">
          <Select
            label="File"
            quiet
            className="max-w-72 font-semibold text-ink!"
            value={wanted.id}
            options={project.files.map((f) => ({ value: f.id, label: f.name }))}
            onChange={(id) => void openFile(project.id, id)}
          />
          <Menu
            trigger={
              <IconButton label="More for this file">
                <IconDots size={16} stroke={1.6} />
              </IconButton>
            }
            actions={fileActions(wanted)}
          />
          <Select
            label="Show"
            quiet
            className="shrink-0"
            value={filter}
            options={updated ? [...FILTERS, CHANGED] : FILTERS}
            onChange={(v) => patch({ filter: v, find: null })}
          />
          <span className="flex-1" />
          <IconButton
            label={back ? `Undo ${back.toLowerCase()}` : "Undo"}
            disabled={!back}
            onClick={() => void undo(false)}
          >
            <IconArrowBackUp size={16} stroke={1.5} />
          </IconButton>
          <IconButton
            label={again ? `Redo ${again.toLowerCase()}` : "Redo"}
            disabled={!again}
            onClick={() => void undo(true)}
          >
            <IconArrowForwardUp size={16} stroke={1.5} />
          </IconButton>
          <IconButton
            label="Find and replace"
            keys="Ctrl+F"
            aria-pressed={finding}
            onClick={() => patch({ finding: !finding, find: null })}
          >
            <IconSearch size={16} stroke={1.5} />
          </IconButton>
          <span className="mx-1 h-4 w-px bg-rule" />
          <Button
            kind="quiet"
            tip="Fill empty segments from your memories"
            onClick={() => show({ type: "fill" })}
          >
            <IconStack2 size={16} stroke={1.5} />
            Fill
          </Button>
          <Button kind="quiet" tip="Check the whole project" keys="F9" onClick={() => void runChecks()}>
            <IconListCheck size={16} stroke={1.5} />
            Check
          </Button>
          <div className="flex">
            <Button
              kind="solid"
              className="rounded-r-none!"
              onClick={() => show({ type: "export", project: project.id, file: wanted.id })}
            >
              <IconDownload size={15} stroke={1.6} />
              Export
            </Button>
            <Menu
              trigger={
                <Button
                  kind="solid"
                  aria-label="More ways to export"
                  className="ml-px w-6 rounded-l-none! px-0!"
                >
                  <IconChevronDown size={13} />
                </Button>
              }
              actions={[
                {
                  label: "Export this file…",
                  run: () => show({ type: "export", project: project.id, file: wanted.id }),
                },
                { label: "Export every file…", run: () => show({ type: "export", project: project.id }) },
                {
                  label: "Word count and quote…",
                  run: () => show({ type: "count", project: project.id }),
                  apart: true,
                },
              ]}
            />
          </div>
        </div>
        {finding && <FindBar />}
        {error ? (
          <Problem className="m-4" error={error} onRetry={() => void openFile(project.id, wanted.id)} />
        ) : file === null ? (
          <Loading>Opening</Loading>
        ) : (
          <Sheet src={project.src} tgt={project.tgt} />
        )}
      </section>
      <Divider
        label="Width of the side panel"
        side="right"
        min={270}
        max={720}
        value={panelWidth}
        onChange={(w) => setUi({ panelWidth: w })}
      />
      <aside
        className="flex min-h-0 max-w-[48%] flex-col"
        style={{ width: panelWidth }}
        aria-label="Help for this segment"
      >
        <div
          role="tablist"
          aria-label="Side panel"
          className="flex h-10 shrink-0 items-stretch gap-1 border-rule border-b px-2"
        >
          {PANELS.map((p) => (
            <button
              key={p.value}
              type="button"
              role="tab"
              aria-selected={panel === p.value}
              onClick={() => setUi({ panel: p.value })}
              className="relative px-2 text-ink-2 hover:text-ink aria-selected:font-semibold aria-selected:text-ink aria-selected:after:absolute aria-selected:after:inset-x-2 aria-selected:after:-bottom-px aria-selected:after:h-0.5 aria-selected:after:bg-vermilion"
            >
              {p.label}
            </button>
          ))}
        </div>
        {panel === "matches" && <Matches />}
        {panel === "lookup" && <Lookup />}
        {panel === "preview" && (
          <Preview key={wanted.id} file={wanted.id} src={project.src} tgt={project.tgt} />
        )}
        {panel === "checks" && <Checks />}
      </aside>
    </div>
  );
}

function Sheet({ src, tgt }: { src: string; tgt: string }) {
  const { list: all, active, filter, find } = useSession();
  // biome-ignore lint/correctness/useExhaustiveDependencies: these are what the list depends on
  const list = useMemo(() => visible(useSession.getState()), [all, filter, find, active]);
  const numbers = useMemo(() => new Map(all.map((s, i) => [s.id, i + 1])), [all]);
  const box = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: list.length,
    getScrollElement: () => box.current,
    estimateSize: () => 36,
    getItemKey: (i) => list[i]?.id ?? i,
    overscan: 8,
  });
  const at = list.findIndex((s) => s.id === active);
  const [ready, setReady] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: follows the active segment, not every new measurement
  useEffect(() => {
    if (at < 0) return;
    const items = v.getVirtualItems();
    const seen = items.find((i) => i.index === at);
    const el = box.current;
    const inside =
      seen && el && seen.start >= el.scrollTop && seen.end + 60 <= el.scrollTop + el.clientHeight;
    if (!inside) v.scrollToIndex(at, { align: ready ? "auto" : "center" });
    // Keep some of what comes next in sight.
    if (ready && at + 2 < list.length && !inside) v.scrollToIndex(at + 2);
    setReady(true);
  }, [at, list.length]);

  // Another width of the window moves the text, and the active segment should not get lost by it.
  const current = useRef(at);
  current.current = at;
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let first = true;
    const o = new ResizeObserver(() => {
      if (!first && current.current >= 0) v.scrollToIndex(current.current, { align: "auto" });
      first = false;
    });
    o.observe(el);
    return () => o.disconnect();
  }, [v]);

  const items = v.getVirtualItems();
  const top = v.scrollOffset ?? 0;
  const height = box.current?.clientHeight ?? 0;
  const shown = items.filter((i) => i.end > top + 4 && i.start < top + height - 4);
  const [first, last] = [list[shown[0]?.index ?? 0], list[shown[shown.length - 1]?.index ?? 0]];
  return (
    <>
      <div
        className={`${COLUMNS} guide h-7 shrink-0 items-center border-rule border-b text-12 text-ink-2`}
        style={{ paddingRight: 10 }}
      >
        <span />
        <span className="truncate">{languageName(src)}</span>
        <span className="num whitespace-nowrap text-center text-ink-3" title="Segments on this page">
          {first && last ? `${numbers.get(first.id)}–${numbers.get(last.id)}` : ""}
        </span>
        <span className="truncate">{languageName(tgt)}</span>
      </div>
      <div ref={box} className="min-h-0 flex-1 overflow-y-scroll" style={{ scrollbarWidth: "auto" }}>
        {/* biome-ignore lint/a11y/useSemanticElements: a table element cannot hold a virtual list */}
        <div
          role="grid"
          aria-rowcount={all.length}
          aria-label="Segments"
          className="relative min-h-full"
          style={{ height: v.getTotalSize() + 40 }}
        >
          <div aria-hidden="true" className={`${COLUMNS} absolute inset-0`}>
            <div className="col-start-3 bg-[linear-gradient(90deg,transparent,var(--fold)_46%,transparent_50.5%,var(--fold)_51%,transparent)]" />
          </div>
          {items.map((i) => {
            const s = list[i.index];
            if (!s) return null;
            const next = all[numbers.get(s.id) ?? 0];
            return (
              <div
                key={i.key}
                data-index={i.index}
                ref={v.measureElement}
                className="absolute inset-x-0 top-0"
                style={{ transform: `translateY(${i.start}px)`, zIndex: s.id === active ? 1 : undefined }}
              >
                <Row
                  segment={s}
                  number={numbers.get(s.id) ?? 0}
                  src={src}
                  tgt={tgt}
                  active={s.id === active}
                  joins={next?.unit === s.unit}
                />
              </div>
            );
          })}
          {!list.length && all.length > 0 && (
            <div className="w-1/2 pt-8 pl-6">
              <Empty
                title="Nothing to show"
                action={
                  <Button onClick={() => patch({ filter: "all", find: null })}>Show all segments</Button>
                }
              >
                {find ? "No segment has this text." : "No segment fits this filter."}
              </Empty>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
