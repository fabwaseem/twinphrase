// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useVirtualizer } from "@tanstack/react-virtual";
import { type ReactNode, useRef } from "react";
import { cx } from "@/components/ui";
import type { Piece } from "@/lib/ipc";
import { dirOf } from "@/lib/languages";
import { show } from "@/lib/store";

/** Up to so many rows need no dialog as high as the window. */
export const FEW = 7;

/** A long list of passages set as two facing pages. */
export function Facing<T>({
  rows,
  label,
  left,
  right,
  gutter = 64,
  end = 0,
  total = rows.length,
  children,
}: {
  rows: T[];
  label: string;
  left: ReactNode;
  right: ReactNode;
  gutter?: number;
  /** Room for what stands at the end. */
  end?: number;
  /** How many there are without a filter. A short list takes only the height it needs. */
  total?: number;
  /** Gutter, left page, right page, and what stands at the end. */
  children: (row: T, i: number) => [ReactNode, ReactNode, ReactNode, ReactNode?];
}) {
  const box = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => box.current,
    estimateSize: () => 56,
    overscan: 8,
  });
  const columns = { gridTemplateColumns: `${gutter}px minmax(0,1fr) 44px minmax(0,1fr) ${end}px` };
  const fold =
    "bg-[linear-gradient(90deg,transparent,var(--fold)_46%,transparent_50.5%,var(--fold)_51%,transparent)]";
  return (
    <div className={cx("flex min-h-0 flex-col border-rule border-t", total > FEW && "flex-1 border-b")}>
      <div className="guide grid h-7 shrink-0 items-center border-rule border-b text-ink-2" style={columns}>
        <span />
        <span className="truncate">{left}</span>
        <span />
        <span className="truncate">{right}</span>
      </div>
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: a list that scrolls must be reachable by keyboard */}
      <section ref={box} tabIndex={0} aria-label={label} className="min-h-0 flex-1 overflow-y-auto">
        <div className="relative" style={{ height: v.getTotalSize() }}>
          {v.getVirtualItems().map((i) => {
            const row = rows[i.index];
            if (row === undefined) return null;
            const [a, b, c, d] = children(row, i.index);
            return (
              <div
                key={i.key}
                ref={v.measureElement}
                data-index={i.index}
                className="absolute inset-x-0 grid items-start border-rule border-b"
                style={{ transform: `translateY(${i.start}px)`, ...columns }}
              >
                <div className="py-2 pr-2">{a}</div>
                <div className="py-2 text-14 leading-relaxed">{b}</div>
                <span aria-hidden="true" className={cx("h-full", fold)} />
                <div className="py-2 pr-3 text-14 leading-relaxed">{c}</div>
                <div>{d}</div>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}

/** Says what a file was taken for, with the way out if that is wrong. */
export function Guessed({
  project,
  path,
  children,
}: {
  project?: number;
  path: string;
  children: ReactNode;
}) {
  if (project === undefined) return null;
  return (
    <p className="shrink-0 text-ink-2">
      {children}{" "}
      <button
        type="button"
        className="font-medium text-ink underline decoration-edge underline-offset-3 hover:decoration-ink"
        onClick={() => show({ type: "project", id: project, paths: [path] })}
      >
        Add it as a separate file instead
      </button>
    </p>
  );
}

/** One side of a change: what went, or what came. */
export function Side({ diff, side, lang }: { diff: Piece[]; side: "-" | "+"; lang: string }) {
  let at = 0;
  return (
    <p className="text" lang={lang} dir={dirOf(lang)}>
      {diff.map((d) => {
        const key = `${d.kind}${at++}`;
        if (d.kind === "=") return <span key={key}>{d.text}</span>;
        if (d.kind !== side) return null;
        return side === "-" ? (
          <del key={key} className="text-ink-3 decoration-1">
            {d.text}
          </del>
        ) : (
          <ins key={key} className="font-semibold decoration-1 underline-offset-3">
            {d.text}
          </ins>
        );
      })}
    </p>
  );
}
