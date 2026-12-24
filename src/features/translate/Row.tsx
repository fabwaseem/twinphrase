// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { ContextMenu } from "@base-ui/react/context-menu";
import { IconLock, IconMessage } from "@tabler/icons-react";
import { memo, useMemo, useRef } from "react";
import { cx, Tip } from "@/components/ui";
import type { ChangeKind, Segment, TagInfo } from "@/lib/ipc";
import { dirOf } from "@/lib/languages";
import { missingTags, plain } from "@/lib/seg";
import { attempt, show, useSettings } from "@/lib/store";
import { insertTag, type Mark } from "./doc";
import { Editor, editor, findIn, focusEditor } from "./Editor";
import { activate, bulk, join, patch, useSession } from "./session";
import { Text } from "./Text";
import { Threads } from "./Threads";

export const COLUMNS = "grid grid-cols-[52px_minmax(0,1fr)_64px_minmax(0,1fr)_64px]";
const NO_TAGS: TagInfo[] = [];

const ORIGIN: Record<string, string> = {
  mt: "Machine translation, not checked by anyone",
  "mt edited": "Machine translation that you edited",
  same: "Filled from an identical segment",
  review: "Corrected by a reviewer",
  file: "Was in the file",
  you: "Written by you",
};
/** Where a translation came from: a score, MT, or nothing for the translator's own words. */
export function originLabel(s: Pick<Segment, "origin" | "score">) {
  if (s.origin === "tm" || s.origin === "rev") return String(s.score);
  if (s.origin === "mt") return "MT";
  if (s.origin === "mt edited") return "MT+";
  if (s.origin === "same") return "=";
  return "";
}
/** A bar in the margin marks what is not as it was, as in every technical manual. */
const CHANGE: Record<ChangeKind, string> = {
  same: "",
  removed: "",
  moved: "The client moved this",
  format: "The client changed the formatting",
  changed: "The client changed this",
  new: "New in this version",
};
export const STATUS = ["Not translated", "Draft", "Confirmed"];
export function StatusMark({ status }: { status: number }) {
  return (
    <svg width="14" height="14" fill="none" stroke="currentColor" role="img" aria-label={STATUS[status]}>
      {status === 2 ? (
        <path d="m2.2 7.4 3.2 3.4 6.4-7.6" strokeWidth="1.9" />
      ) : status === 1 ? (
        <path d="M2.5 11.5h9M4 8.5l5.2-5.8 1.6 1.4-5.2 5.8-2 .4z" strokeWidth="1.1" />
      ) : (
        <circle cx="7" cy="7" r="1.2" fill="currentColor" stroke="none" opacity=".45" />
      )}
    </svg>
  );
}

function caretIn(el: HTMLElement): number | null {
  const s = window.getSelection();
  if (!s?.anchorNode || !el.contains(s.anchorNode)) return null;
  const r = document.createRange();
  r.selectNodeContents(el);
  r.setEnd(s.anchorNode, s.anchorOffset);
  const c = r.cloneContents();
  for (const t of c.querySelectorAll(".tag")) t.remove();
  return c.textContent?.length ?? null;
}

export const Row = memo(function Row({
  segment: s,
  number,
  src,
  tgt,
  active,
  joins,
}: {
  segment: Segment;
  number: number;
  src: string;
  tgt: string;
  active: boolean;
  /** The next segment is a sentence of the same paragraph. */
  joins: boolean;
}) {
  const tags = useSession((x) => x.units.get(s.unit)?.tags) ?? NO_TAGS;
  const find = useSession((x) => x.find);
  const was = useSession((x) => x.was[s.id]);
  const flagged = useSession((x) =>
    x.report?.findings.some((f) => f.segment === s.id && f.serious && !f.ignored && f.check !== "missing"),
  );
  const { textSize } = useSettings();
  const marks = (side: "source" | "target"): Mark[] =>
    find?.query.side === side
      ? findIn(plain(side === "source" ? s.source : s.target), find.query).map(([from, to]) => ({
          from,
          to,
          kind: "hit",
        }))
      : [];
  const label = originLabel(s);
  const item = (text: string, run: () => void, off = false, keys?: string) => (
    <ContextMenu.Item className="item justify-between" disabled={off} onClick={run}>
      {text}
      {keys && <span className="kbd ml-6">{keys}</span>}
    </ContextMenu.Item>
  );
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger
        render={
          <div role="row" aria-rowindex={number} aria-selected={active} data-segment={s.id} tabIndex={-1} />
        }
        className={cx(
          COLUMNS,
          "relative items-start border-rule border-b outline-none",
          active
            ? "z-[1] bg-active shadow-[inset_3px_0_0_var(--vermilion),0_0_0_1px_var(--rule)]"
            : "hover:bg-hover/60",
        )}
        style={{ fontSize: textSize, lineHeight: 1.75 }}
        onClick={() => {
          if (!active) void activate(s.id);
        }}
      >
        <span
          role="rowheader"
          style={{ height: textSize * 1.75 }}
          className={cx(
            "num guide flex select-none items-center justify-end pr-3 text-12",
            active ? "mt-2 text-vermilion" : "mt-1 text-ink-3",
          )}
        >
          {was && (
            <span
              role="img"
              aria-label={CHANGE[was.kind]}
              title={CHANGE[was.kind]}
              data-mark
              className="absolute top-2 bottom-2 left-2 w-[3px] bg-ink"
            />
          )}
          {number}
        </span>
        {active ? (
          <ActiveCells s={s} tags={tags} src={src} tgt={tgt} />
        ) : (
          <>
            <div role="gridcell" className="text py-1" lang={src} dir={dirOf(src)}>
              <Text seg={s.source} tags={tags} marks={marks("source")} />
            </div>
            <span />
            <div
              role="gridcell"
              className={cx("text py-1", s.locked && "text-ink-2")}
              lang={tgt}
              dir={dirOf(tgt)}
            >
              <Text seg={s.target} tags={tags} marks={marks("target")} />
            </div>
          </>
        )}
        <span
          role="gridcell"
          style={{ height: textSize * 1.75 }}
          className={cx(
            "flex select-none items-center justify-end gap-1 pr-2.5 text-ink-3",
            active ? "mt-2" : "mt-1",
          )}
        >
          {s.comment && (
            <Tip text={s.comment}>
              <button
                type="button"
                aria-label="Comment"
                onClick={() => show({ type: "comment", segment: s.id })}
              >
                <IconMessage size={14} stroke={1.5} />
              </button>
            </Tip>
          )}
          {flagged && (
            <span
              role="img"
              aria-label="Has a problem"
              title="The last check found a problem here"
              className="guide text-12 text-ink"
            >
              !
            </span>
          )}
          {label && (
            <span
              className="guide num text-12"
              title={
                s.origin === "tm"
                  ? `${s.score} % match from a memory`
                  : s.origin === "rev"
                    ? `${s.score} % of the sentence is as it was in the last version`
                    : ORIGIN[s.origin]
              }
            >
              {label}
            </span>
          )}
          <span
            title={s.locked ? "Locked in the original file" : STATUS[s.status]}
            className={cx("flex", s.status === 2 && "text-ink")}
          >
            {s.locked ? (
              <IconLock size={14} stroke={1.5} aria-label="Locked" />
            ) : (
              <StatusMark status={s.status} />
            )}
          </span>
        </span>
      </ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50 outline-none">
          <ContextMenu.Popup className="popup min-w-56 py-1">
            {s.status === 2
              ? item("Mark as draft", () => void bulk([s.id], "unconfirm"), s.locked)
              : item("Confirm", () => void bulk([s.id], "confirm"), s.locked || !s.target.length)}
            {item("Copy source", () => void bulk([s.id], "copysource"), s.locked, "Ctrl+Insert")}
            {item("Clear translation", () => void bulk([s.id], "clear"), s.locked || !s.target.length)}
            <ContextMenu.Separator className="my-1 h-px bg-rule" />
            {item(
              "Split…",
              () => show({ type: "split", segment: s.id, at: useSession.getState().cut ?? undefined }),
              s.locked,
            )}
            {item("Join with next", () => void join(s.id), s.locked || !joins, "Ctrl+J")}
            <ContextMenu.Separator className="my-1 h-px bg-rule" />
            {item(s.comment ? "Edit comment…" : "Add comment…", () =>
              show({ type: "comment", segment: s.id }),
            )}
            {item("Copy text", () => void attempt(navigator.clipboard.writeText(plain(s.source))))}
          </ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
});

function ActiveCells({ s, tags, src, tgt }: { s: Segment; tags: TagInfo[]; src: string; tgt: string }) {
  const all = useRef<HTMLDivElement>(null);
  const [source, fold, target] = [
    useRef<HTMLDivElement>(null),
    useRef<HTMLSpanElement>(null),
    useRef<HTMLDivElement>(null),
  ];
  const text = useSession((x) => x.text);
  const live = useSession((x) => x.live);
  const find = useSession((x) => x.find);
  const { textSize } = useSettings();
  const lacking = useMemo(() => missingTags(s.source, text).map(String), [s.source, text]);
  const marks: Mark[] =
    find?.query.side === "source"
      ? findIn(plain(s.source), find.query).map(([from, to]) => ({ from, to, kind: "hit" }))
      : [];
  return (
    <div ref={all} className="relative col-span-3 grid grid-cols-subgrid items-start pt-2 pb-3">
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: a click only notes where to split; the dialog has keys for it */}
      <div
        ref={source}
        role="gridcell"
        tabIndex={-1}
        className="text outline-none"
        lang={src}
        dir={dirOf(src)}
        onClick={(e) => patch({ cut: caretIn(e.currentTarget) })}
      >
        <Text
          seg={s.source}
          tags={tags}
          marks={marks}
          lacking={lacking}
          onTag={(t) => {
            const v = editor.view;
            if (v) insertTag(s.source, tags, t)(v.state, v.dispatch);
            focusEditor();
          }}
        />
      </div>
      <span ref={fold} className="self-stretch" />
      <div ref={target} role="gridcell">
        {s.locked ? (
          <div className="text text-ink-2" lang={tgt} dir={dirOf(tgt)}>
            <Text seg={s.target} tags={tags} />
          </div>
        ) : (
          <Editor segment={s} tags={tags} lang={tgt} issues={live?.issues ?? []} />
        )}
      </div>
      <Threads
        links={live?.links ?? []}
        row={all}
        source={source}
        target={target}
        fold={fold}
        stamp={`${JSON.stringify(text)} ${textSize}`}
      />
    </div>
  );
}
