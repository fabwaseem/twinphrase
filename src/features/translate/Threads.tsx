// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Link } from "@/lib/ipc";

/** The boxes of a stretch of plain text inside an element. Labels of tags do not count. */
export function rectsOf(root: Element, from: number, to: number): DOMRect[] {
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, (n) =>
    n instanceof Element && n.classList.contains("tag") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  );
  const range = document.createRange();
  let at = 0;
  let begun = false;
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    if (n instanceof HTMLBRElement && !n.className) at += 1;
    if (n.nodeType !== Node.TEXT_NODE) continue;
    const len = n.nodeValue?.length ?? 0;
    if (!begun && at + len > from) {
      range.setStart(n, Math.max(0, from - at));
      begun = true;
    }
    if (begun && at + len >= to) {
      range.setEnd(n, Math.max(0, to - at));
      // One box for each line, although formatting may cut a word into several.
      const lines: DOMRect[] = [];
      for (const r of range.getClientRects()) {
        const last = lines[lines.length - 1];
        if (r.width < 0.5) continue;
        if (last && Math.abs(last.bottom - r.bottom) < 6) {
          const x = Math.min(last.left, r.left);
          lines[lines.length - 1] = new DOMRect(x, last.top, Math.max(last.right, r.right) - x, last.height);
        } else lines.push(r);
      }
      return lines;
    }
    at += len;
  }
  return [];
}

interface Thread {
  key: string;
  state: Link["state"];
  under: { x1: number; x2: number; y: number }[];
  path: string;
  /** Where a line that finds nothing ends. */
  end: { x: number; y: number } | null;
}

/**
 * The lines that tie the terms and numbers of a source to those of its translation: under the
 * word, across the fold, and under the counterpart.
 */
export function Threads({
  links,
  row,
  source,
  target,
  fold,
  stamp,
}: {
  links: Link[];
  row: RefObject<HTMLElement | null>;
  source: RefObject<HTMLElement | null>;
  target: RefObject<HTMLElement | null>;
  fold: RefObject<HTMLElement | null>;
  /** Changes with the text, so that the lines are drawn again. */
  stamp: string;
}) {
  const [threads, setThreads] = useState<Thread[]>([]);
  const [size, setSize] = useState(0);
  const settled = useRef(false);

  useEffect(() => {
    const el = row.current;
    if (!el) return;
    const o = new ResizeObserver(() => setSize(el.clientWidth * 10000 + el.clientHeight));
    o.observe(el);
    void document.fonts.ready.then(() => setSize((n) => n + 0.5));
    return () => o.disconnect();
  }, [row]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: size and stamp only say when to measure again
  useLayoutEffect(() => {
    const [r, s, t, f] = [row.current, source.current, target.current, fold.current];
    if (!r || !s || !t || !f) return;
    const box = r.getBoundingClientRect();
    const mid = f.getBoundingClientRect();
    const [left, right] = [mid.left - box.left, mid.right - box.left];
    const lanes = new Map<number, number>();
    // Lines on the same line of text lie one under the other.
    const lane = (y: number) => {
      const k = Math.round(y);
      const n = lanes.get(k) ?? 0;
      lanes.set(k, n + 1);
      return (n % 3) * 2.5;
    };
    const out: Thread[] = [];
    for (const l of links) {
      const a = l.source ? rectsOf(s, ...l.source) : [];
      const b = l.target ? rectsOf(t, ...l.target) : [];
      const from = a[a.length - 1];
      const to = b[0];
      const ya = from ? from.bottom - box.top + lane(from.bottom) : 0;
      const yb = to ? to.bottom - box.top + lane(to.bottom + 1e5) : 0;
      const line = (x: DOMRect[], y: number, at: DOMRect | undefined) =>
        x.map((q) => ({
          x1: q.left - box.left,
          x2: q.right - box.left,
          y: q === at ? y : q.bottom - box.top,
        }));
      const under = [...line(a, ya, from), ...line(b, yb, to)];
      let path = "";
      let end: Thread["end"] = null;
      if (from && to) {
        const c = (right - left) * 0.5;
        path = `M${from.right - box.left} ${ya}H${left}C${left + c} ${ya} ${right - c} ${yb} ${right} ${yb}H${to.left - box.left}`;
      } else if (from) {
        const x = (left + right) / 2;
        path = `M${from.right - box.left} ${ya}H${x - 3.5}`;
        end = { x, y: ya };
      }
      if (under.length)
        out.push({ key: `${l.concept ?? "n"} ${l.source ?? l.target}`, state: l.state, under, path, end });
    }
    setThreads(out);
  }, [links, stamp, size]);

  useEffect(() => {
    // Lines drawn when a segment opens are simply there. Only later ones are drawn in.
    const t = setTimeout(() => {
      settled.current = true;
    }, 400);
    return () => clearTimeout(t);
  }, []);

  return (
    <svg
      aria-hidden="true"
      className="pointer-events-none absolute inset-0 size-full overflow-visible"
      fill="none"
    >
      {threads.map((t) => {
        const found = t.state === "found";
        const last = t.under[t.under.length - 1];
        return (
          <g
            key={`${t.key} ${t.state}`}
            stroke={found ? "var(--vermilion)" : "var(--ink)"}
            data-thread={t.state}
          >
            {t.under.map((u) => (
              <path
                key={`${u.x1} ${u.y}`}
                d={`M${u.x1} ${u.y}H${u.x2}`}
                strokeWidth={found ? 2 : 1.6}
                strokeDasharray={t.state === "missing" ? "3 2.5" : undefined}
              />
            ))}
            <path
              d={t.path}
              pathLength={t.state === "missing" ? undefined : 1}
              strokeWidth="1.1"
              opacity={found ? 0.8 : 0.6}
              strokeDasharray={t.state === "missing" ? "3 2.5" : undefined}
              className={settled.current && t.state !== "missing" ? "tie" : undefined}
            />
            {t.end && <circle cx={t.end.x} cy={t.end.y} r="3.5" strokeWidth="1.4" fill="var(--active)" />}
            {t.state === "forbidden" && last && (
              <path d={`M${last.x2 + 2} ${last.y - 3}l6 6m0-6l-6 6`} strokeWidth="1.6" />
            )}
          </g>
        );
      })}
    </svg>
  );
}
