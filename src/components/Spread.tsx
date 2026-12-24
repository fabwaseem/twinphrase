// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { ReactNode } from "react";
import { Divider } from "@/components/ui";
import { setUi, useStore } from "@/lib/store";

/** Two facing pages with the fold between them: a list on the left, the chosen entry on the right. */
export function Spread({ list, label, children }: { list: ReactNode; label: string; children: ReactNode }) {
  const width = useStore((s) => s.ui.listWidth);
  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <section aria-label={label} className="flex max-w-[45%] shrink-0 flex-col" style={{ width }}>
        {list}
      </section>
      <Divider
        label="Width of the list"
        side="left"
        min={240}
        max={560}
        value={width}
        onChange={(w) => setUi({ listWidth: w })}
      />
      <div
        aria-hidden="true"
        className="-mr-10 w-10 shrink-0 bg-[linear-gradient(90deg,var(--fold),transparent)]"
      />
      <section className="flex min-w-0 flex-1 flex-col">{children}</section>
    </div>
  );
}
export function PageHead({ children }: { children: ReactNode }) {
  return <div className="flex h-10 shrink-0 items-center gap-2 border-rule border-b px-4">{children}</div>;
}
