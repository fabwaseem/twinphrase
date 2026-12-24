// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Combobox } from "@base-ui/react/combobox";
import { Dialog } from "@base-ui/react/dialog";
import { useMemo, useRef, useState } from "react";
import { commands, openProject } from "@/features/shell/commands";
import { openFile } from "@/features/translate/session";
import { shortName } from "@/lib/languages";
import { setUi, useProjects, useStore } from "@/lib/store";

interface Item {
  value: string;
  label: string;
  hint?: string;
  keys?: string;
  run: () => void;
}
export function Palette({ onClose }: { onClose: () => void }) {
  const translating = useStore((s) => s.ui.place === "translate");
  const projects = useProjects().data;
  const [open, setOpen] = useState(true);
  const chosen = useRef<(() => void) | null>(null);
  const items = useMemo<Item[]>(
    () => [
      ...commands
        .filter((c) => c.keys !== "Ctrl+K" && (!c.translating || translating))
        .map((c) => ({
          value: c.label,
          label: c.label.replace("…", ""),
          hint: c.group,
          keys: c.keys,
          run: c.run,
        })),
      ...(projects ?? []).flatMap((p) => [
        {
          value: `p${p.id}`,
          label: p.name,
          hint: `${shortName(p.src)} to ${shortName(p.tgt)}`,
          run: () => openProject(p.id),
        },
        ...p.files.map((f) => ({
          value: `f${f.id}`,
          label: f.name,
          hint: p.name,
          run: () => {
            setUi({ place: "translate", project: p.id });
            void openFile(p.id, f.id);
          },
        })),
      ]),
    ],
    [projects, translating],
  );
  return (
    <Dialog.Root
      modal="trap-focus"
      open={open}
      onOpenChange={setOpen}
      onOpenChangeComplete={(o) => {
        if (o) return;
        onClose();
        // The command may open a dialog of its own, so it waits until this one is gone.
        const run = chosen.current;
        if (run) setTimeout(run);
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-x-0 top-9 bottom-0 z-40 bg-black/10 dark:bg-black/40" />
        <Dialog.Popup
          aria-label="Find a command or project"
          className="popup fixed top-12 left-1/2 z-40 w-[560px] max-w-[calc(100vw-2rem)] -translate-x-1/2 overflow-hidden"
        >
          <Combobox.Root
            inline
            items={items}
            autoHighlight
            onValueChange={(v) => {
              const item = v as Item | null;
              if (!item) return;
              chosen.current = item.run;
              setOpen(false);
            }}
          >
            <Combobox.Input
              placeholder="Type a command, project or file"
              aria-label="Find a command or project"
              className="h-11 w-full border-rule border-b bg-transparent px-4 text-15 outline-none"
            />
            <Combobox.Empty>
              <p className="px-4 py-3 text-ink-3 empty:hidden">Nothing with that name.</p>
            </Combobox.Empty>
            <Combobox.List className="max-h-[min(26rem,60vh)] overflow-y-auto py-1 data-empty:p-0">
              {(i: Item) => (
                <Combobox.Item key={i.value} value={i} className="item">
                  <span className="truncate">{i.label}</span>
                  <span className="min-w-0 flex-1 truncate text-12 text-ink-3">{i.hint}</span>
                  {i.keys && <span className="kbd">{i.keys}</span>}
                </Combobox.Item>
              )}
            </Combobox.List>
          </Combobox.Root>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
