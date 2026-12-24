// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Menu } from "@base-ui/react/menu";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ipc } from "@/lib/ipc";
import { plain } from "@/lib/seg";
import { attempt, say, setUi, show } from "@/lib/store";
import { lookUp } from "./Lookup";
import { activeSegment } from "./session";

export interface WordAt {
  x: number;
  y: number;
  range: [number, number];
  text: string;
  wrong: boolean;
}

/** What can be done with a word of the translation: correct it, learn it, look it up. */
export function WordMenu({
  at,
  lang,
  onClose,
  onReplace,
  onLearn,
}: {
  at: WordAt;
  lang: string;
  onClose: (refocus: boolean) => void;
  onReplace: (word: string) => void;
  onLearn: () => void;
}) {
  const [open, setOpen] = useState(true);
  const { data } = useQuery({
    queryKey: ["suggest", lang, at.text],
    queryFn: () => ipc.spellSuggest(lang, at.text),
    enabled: at.wrong,
  });
  const some = at.text.trim() !== "";
  const item = (label: string, run: () => void, off = false) => (
    <Menu.Item key={label} className="item" disabled={off} onClick={run}>
      {label}
    </Menu.Item>
  );
  return (
    <Menu.Root open={open} onOpenChange={setOpen} onOpenChangeComplete={(o) => !o && onClose(true)}>
      <Menu.Portal>
        <Menu.Positioner
          className="z-50 outline-none"
          align="start"
          sideOffset={4}
          anchor={{ getBoundingClientRect: () => new DOMRect(at.x, at.y, 0, 0) }}
        >
          <Menu.Popup className="popup min-w-52 max-w-80 py-1" finalFocus={false}>
            {at.wrong && (
              <>
                {data?.map((w) => (
                  <Menu.Item key={w} className="item font-medium" lang={lang} onClick={() => onReplace(w)}>
                    {w}
                  </Menu.Item>
                ))}
                {data?.length === 0 && <p className="px-3.5 py-1 text-ink-3">No suggestions</p>}
                {item("Add to my dictionary", () => {
                  void attempt(ipc.learnWord(lang, at.text, true)).then(() => {
                    onLearn();
                    say(`“${at.text}” is now in your dictionary.`);
                  });
                })}
                <Menu.Separator className="my-1 h-px bg-rule" />
              </>
            )}
            {item(
              "Look up in memories",
              () => {
                setUi({ panel: "lookup" });
                lookUp(at.text);
              },
              !some,
            )}
            {item(
              "Add as a term…",
              () => {
                const src = window.getSelection()?.toString().trim() ?? "";
                const inSource = plain(activeSegment()?.source ?? []).includes(src);
                show({ type: "term", source: inSource ? src : "", target: at.text });
              },
              !some,
            )}
            <Menu.Separator className="my-1 h-px bg-rule" />
            {item("Copy", () => void navigator.clipboard.writeText(at.text), !some)}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
