// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { memo } from "react";
import type { Seg, TagInfo, TagKind } from "@/lib/ipc";
import { pieces, readable, runs } from "@/lib/seg";
import { type Mark, tagLabel, tagTitle } from "./doc";

/** A segment as it is read: tags as labels, and the words between them in their own formatting. */
export const Text = memo(function Text({
  seg,
  tags,
  marks = [],
  onTag,
  lacking,
}: {
  seg: Seg;
  tags: TagInfo[];
  marks?: Mark[];
  onTag?: (t: [number, TagKind]) => void;
  /** Tags the translation does not have yet. */
  lacking?: string[];
}) {
  let at = 0;
  return runs(seg).map((r) => {
    const key = at++;
    if ("tag" in r) {
      const info = tags.find((t) => t.n === r.tag[0]);
      const missing = lacking?.includes(String(r.tag)) || undefined;
      const props = {
        className: "tag",
        "data-kind": r.tag[1],
        "data-n": r.tag[0],
        "data-missing": missing,
        title: tagTitle(info, r.tag[1]) + (missing && onTag ? ". Click to put it into the translation." : ""),
      };
      const label = <span>{tagLabel(info, r.tag[0])}</span>;
      return onTag ? (
        // biome-ignore lint/a11y/useKeyWithClickEvents: Ctrl+, does the same from the keyboard
        // biome-ignore lint/a11y/noStaticElementInteractions: as above
        <span key={key} {...props} onClick={() => onTag(r.tag)}>
          {label}
        </span>
      ) : (
        <span key={key} {...props}>
          {label}
        </span>
      );
    }
    const style = Object.assign({}, ...r.open.map((n) => readable(tags.find((t) => t.n === n)?.css)));
    return (
      <span key={key} style={style}>
        {pieces(r.from, r.from + r.text.length, marks).map((p) => {
          const text = r.text.slice(p.from - r.from, p.to - r.from);
          return p.marks.length ? (
            <span key={p.from} className={p.marks.map((m) => m.kind).join(" ")}>
              {text}
            </span>
          ) : (
            text
          );
        })}
      </span>
    );
  });
});
