// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useMemo, useRef, useState } from "react";
import { Button } from "@/components/ui";
import { openSample } from "@/features/shell/commands";
import { Threads } from "@/features/translate/Threads";
import type { Link } from "@/lib/ipc";
import { show } from "@/lib/store";

const SOURCE = "Fill the water tank with 1.8 litres of fresh water before you switch the machine on.";
const TARGET = "Remplissez le réservoir d’eau de 1,8 litre d’eau fraîche avant d’allumer la machine.";
const at = (s: string, w: string): [number, number] => [s.indexOf(w), s.indexOf(w) + w.length];

/** The first screen: an open book with one sentence in it, tied the way every sentence will be. */
export function First() {
  const [busy, setBusy] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  const source = useRef<HTMLParagraphElement>(null);
  const fold = useRef<HTMLSpanElement>(null);
  const target = useRef<HTMLParagraphElement>(null);
  const links = useMemo<Link[]>(
    () =>
      [
        ["water tank", "réservoir d’eau"],
        ["1.8", "1,8"],
        ["machine", "machine"],
      ].map(([a = "", b = ""], i) => ({
        concept: i,
        source: at(SOURCE, a),
        target: at(TARGET, b),
        kind: "term",
        state: "found",
        offer: [],
        domain: "",
        definition: "",
        note: "",
      })),
    [],
  );
  const page = "text px-[max(2rem,5vw)] text-[clamp(20px,2.1vw,34px)] leading-[1.6] tracking-[-0.005em]";
  return (
    <div className="relative flex min-w-0 flex-1 flex-col overflow-y-auto">
      <div
        aria-hidden="true"
        className="absolute inset-y-0 left-1/2 w-20 -translate-x-1/2 bg-[linear-gradient(90deg,transparent,var(--fold)_48%,transparent_50%,var(--fold)_51%,transparent)]"
      />
      <div
        ref={row}
        aria-hidden="true"
        className="relative mt-auto grid shrink-0 grid-cols-[minmax(0,1fr)_64px_minmax(0,1fr)] pt-10"
      >
        <p ref={source} lang="en" className={page}>
          {SOURCE}
        </p>
        <span ref={fold} />
        <p ref={target} lang="fr" className={page}>
          {TARGET}
        </p>
        <Threads links={links} row={row} source={source} target={target} fold={fold} stamp="" />
      </div>
      <div className="relative mt-[max(3rem,8vh)] mb-auto grid shrink-0 grid-cols-[minmax(0,1fr)_64px_minmax(0,1fr)] pb-10">
        <div className="px-[max(2rem,5vw)]">
          <h1 className="text-28 font-semibold leading-tight tracking-[-0.01em]">Two languages, one page.</h1>
          <p className="mt-3 max-w-[46ch] text-15 text-ink-2">
            Add a document and translate it sentence by sentence. You get the same document back in the other
            language, with its layout as it was.
          </p>
          <div className="mt-6 flex flex-wrap gap-2">
            <Button kind="solid" className="h-9! px-4!" onClick={() => show({ type: "project" })}>
              New project
            </Button>
            <Button
              className="h-9! px-4!"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                await openSample();
                setBusy(false);
              }}
            >
              {busy ? "Preparing the sample…" : "Open the sample project"}
            </Button>
          </div>
        </div>
        <span />
        <dl className="grid max-w-[60ch] content-start gap-3 px-[max(2rem,5vw)] text-ink-2 [&_dt]:font-medium [&_dt]:text-ink">
          <div>
            <dt>Nothing is translated twice</dt>
            <dd>Every sentence you confirm comes back when it, or one like it, turns up again.</dd>
          </div>
          <div>
            <dt>A new version is not a new job</dt>
            <dd>What the client did not change stays done. You see the rest, and what to charge for it.</dd>
          </div>
          <div>
            <dt>It stays on this PC</dt>
            <dd>
              Word, Excel, PowerPoint, HTML, text, subtitles, PO, JSON, XLIFF and SDLXLIFF. Drop files here.
            </dd>
          </div>
        </dl>
      </div>
    </div>
  );
}
