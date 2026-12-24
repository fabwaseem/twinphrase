// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { Inline, Seg, TagKind } from "./ipc";

/** The words without the tags. Positions from Rust count in this text, in UTF-16 units. */
export const plain = (s: Seg) => s.filter((i) => typeof i === "string").join("");
export const isTag = (i: Inline): i is [number, TagKind] => typeof i !== "string";
export const tagsOf = (s: Seg) => s.filter(isTag);
export const same = (a: Seg, b: Seg) => JSON.stringify(a) === JSON.stringify(b);

/** Joins neighbouring texts and drops empty ones. */
export function tidy(s: Seg): Seg {
  const out: Seg = [];
  for (const i of s) {
    const last = out[out.length - 1];
    if (typeof i === "string" && typeof last === "string") out[out.length - 1] = last + i;
    else if (i !== "") out.push(i);
  }
  return out;
}

/** Tags of the source that the translation does not have yet, in order. */
export function missingTags(source: Seg, target: Seg): [number, TagKind][] {
  const have = tagsOf(target).map(String);
  return tagsOf(source).filter((t) => {
    const at = have.indexOf(String(t));
    if (at < 0) return true;
    have.splice(at, 1);
    return false;
  });
}

const FORMATTING = /^(font-weight|font-style|text-decoration|vertical-align|font-variant)/;
/** Only formatting that helps reading: bold, italic and the like, not colours or sizes. */
export function readable(css?: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of (css ?? "").split(";")) {
    const [k, v] = part.split(":").map((x) => x.trim());
    if (k && v && FORMATTING.test(k)) out[k.replace(/-(\w)/g, (_, c: string) => c.toUpperCase())] = v;
  }
  return out;
}

export interface Run {
  text: string;
  from: number;
  /** Numbers of the pairs that are open around this text. */
  open: number[];
}
export type Shown = Run | { tag: [number, TagKind] };
/** Text runs with the tag pairs around them, for drawing. */
export function runs(s: Seg): Shown[] {
  const out: Shown[] = [];
  let open: number[] = [];
  let at = 0;
  for (const i of s) {
    if (typeof i === "string") {
      out.push({ text: i, from: at, open });
      at += i.length;
    } else {
      out.push({ tag: i });
      if (i[1] === "o") open = [...open, i[0]];
      if (i[1] === "c") open = open.filter((n) => n !== i[0]);
    }
  }
  return out;
}

/** Cuts [from, to) at every border of the given ranges and says which cover each piece. */
export function pieces<T extends { from: number; to: number }>(from: number, to: number, marks: T[]) {
  const cuts = new Set([from, to]);
  for (const m of marks) for (const c of [m.from, m.to]) if (c > from && c < to) cuts.add(c);
  const at = [...cuts].sort((a, b) => a - b);
  return at.slice(0, -1).map((a, i) => {
    const b = at[i + 1] ?? to;
    return { from: a, to: b, marks: marks.filter((m) => m.from < b && m.to > a) };
  });
}
