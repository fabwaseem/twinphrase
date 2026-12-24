// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { Loading, Problem, Segmented } from "@/components/ui";
import { type Preview as Data, ipc, type Seg, type Segment, type TagInfo } from "@/lib/ipc";
import { dirOf, shortName } from "@/lib/languages";
import { asError } from "@/lib/store";
import { activate, useSession } from "./session";

const STYLE = `
:root{color-scheme:light}
body{margin:0;padding:24px 22px;background:#fff;color:#1a1c20;font:13px/1.5 "Segoe UI",sans-serif;overflow-wrap:anywhere;cursor:default}
img,svg,video{max-width:100%}
table{border-collapse:collapse;max-width:100%}
td,th{border:1px solid #cfd0cb;padding:4px 7px;vertical-align:top}
p{margin:0 0 .5em}
.entries section{padding:6px 0;border-bottom:1px solid #e4e5e0}
.entries p{margin:0;white-space:pre-wrap}
small{color:#6b6e75}
span[data-s]{cursor:pointer;border-radius:2px}
span[data-s]:hover{background:#f0f1ed}
span[data-s].on{background:#fbeae5;box-shadow:0 0 0 2px #fbeae5}
span.open{color:#6b6e75}
`;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

/** Text and tags as HTML. Everything that comes from the file is escaped or was made safe in Rust. */
function html(seg: Seg, tags: TagInfo[], pictures: Record<string, string> = {}): string {
  let open = 0;
  const out = seg
    .map((i) => {
      if (typeof i === "string") return esc(i).replace(/\n/g, "<br>");
      const [n, k] = i;
      if (k === "o") {
        open++;
        return `<span style="${esc(tags.find((t) => t.n === n)?.css ?? "")}">`;
      }
      if (k === "c") {
        if (open < 1) return "";
        open--;
        return "</span>";
      }
      return pictures[n] ?? "";
    })
    .join("");
  return out + "</span>".repeat(open);
}

/** The document as it will look, with the translation in place while it is being written. */
export function Preview({ file, src, tgt }: { file: number; src: string; tgt: string }) {
  const q = useQuery({
    queryKey: ["preview", file],
    queryFn: () => ipc.preview(file),
    staleTime: 0,
    gcTime: 0,
  });
  const [side, setSide] = useState<"source" | "target">("target");
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-rule border-b p-3">
        <Segmented
          label="Language of the preview"
          value={side}
          onChange={setSide}
          options={[
            { value: "target", label: shortName(tgt) },
            { value: "source", label: shortName(src) },
          ]}
        />
        <span className="truncate text-12 text-ink-3">Click a sentence to go to it</span>
      </div>
      {q.error ? (
        <Problem className="m-3" error={asError(q.error)} onRetry={() => void q.refetch()} />
      ) : q.data ? (
        <Page key={side} data={q.data} side={side} lang={side === "target" ? tgt : src} />
      ) : (
        <Loading>Drawing the page</Loading>
      )}
    </div>
  );
}

function Page({ data, side, lang }: { data: Data; side: "source" | "target"; lang: string }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const drawn = useRef(new Map<number, string>());
  const [ready, setReady] = useState(false);
  const { list, units, active, text } = useSession();

  const fill = useCallback(() => {
    const doc = frame.current?.contentDocument;
    if (!doc) return;
    const byUnit = new Map<number, Segment[]>();
    for (const s of list) byUnit.set(s.unit, [...(byUnit.get(s.unit) ?? []), s]);
    for (const holder of doc.querySelectorAll<HTMLElement>("tp-u")) {
      const own = Number(holder.dataset.u);
      const u = data.same[own] ?? own;
      const tags = units.get(u)?.tags ?? [];
      const pictures = data.pictures[u];
      const [lead, trail] = data.wrap[u] ?? [[], []];
      const segs = byUnit.get(u);
      const gaps = data.gaps[u] ?? [];
      const body = segs
        ? segs
            .map((s, i) => {
              const now = side === "source" ? s.source : s.id === active ? text : s.target;
              const shown = now.length ? now : s.source;
              const [pre, post] = gaps[i] ?? ["", segs.length > 1 && i < segs.length - 1 ? " " : ""];
              const cls = [s.id === active && "on", !now.length && "open"].filter(Boolean).join(" ");
              return `${esc(pre)}<span data-s="${s.id}" class="${cls}">${html(shown, tags, pictures)}</span>${esc(post)}`;
            })
            .join("")
        : html(data.fixed[u] ?? [], tags, pictures);
      const all = wrapped(lead, trail, tags, body, pictures);
      if (drawn.current.get(own) === all) continue;
      drawn.current.set(own, all);
      holder.innerHTML = all;
    }
  }, [list, units, active, text, data, side]);

  useEffect(() => {
    if (ready) fill();
  }, [ready, fill]);
  useEffect(() => {
    if (!ready) return;
    const on = frame.current?.contentDocument?.querySelector(`[data-s="${active}"]`);
    on?.scrollIntoView({ block: "center" });
  }, [active, ready]);

  const css = Object.entries(data.css)
    .map(([u, c]) => (/[{}<>]/.test(c) ? "" : `tp-u[data-u="${u}"]{${c}}`))
    .join("");
  return (
    <iframe
      ref={frame}
      title="Preview"
      sandbox="allow-same-origin"
      className="min-h-0 w-full flex-1 bg-white"
      srcDoc={`<!doctype html><html lang="${esc(lang)}" dir="${dirOf(lang)}"><head><meta charset="utf-8"><style>${STYLE}${css}</style></head><body>${data.html}</body></html>`}
      onLoad={() => {
        drawn.current.clear();
        const doc = frame.current?.contentDocument;
        doc?.addEventListener("click", (e) => {
          e.preventDefault();
          const id = (e.target as Element).closest<HTMLElement>("[data-s]")?.dataset.s;
          if (id) void activate(Number(id));
        });
        setReady(true);
      }}
    />
  );
}
function wrapped(lead: Seg, trail: Seg, tags: TagInfo[], body: string, pictures?: Record<string, string>) {
  const marker = "\u0001";
  return html([...lead, marker, ...trail], tags, pictures).replace(marker, () => body);
}
