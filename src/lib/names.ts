// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { FileInfo } from "./ipc";

/** What is left of a file name without version numbers, dates and words like "final". */
export function stem(name: string): string {
  return name
    .replace(/\.[^.]+$/, "")
    .toLowerCase()
    .replace(/[_\-.()[\]\s]+/g, " ")
    .replace(/\b(v|ver|version|rev|revision|r)\s*\d+[a-z]?\b/g, " ")
    .replace(/\b(final|new|newest|latest|updated?|copy|draft|corrected|reviewed|clean|kopie|neu)\b/g, " ")
    .replace(/\b\d+\b/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}
const ending = (name: string) => /\.([^.]+)$/.exec(name)?.[1]?.toLowerCase() ?? "";

export type Guess = { kind: "version" | "corrections"; file: FileInfo };
/** Whether a file that arrives is a newer version of one in the project, or a corrected delivery. */
export function guess(name: string, files: FileInfo[], tgt: string): Guess | null {
  const same = (f: FileInfo) => ending(f.name) === ending(name);
  const code = `_${tgt.toLowerCase()}`;
  if (name.toLowerCase().includes(code)) {
    const back = stem(name.toLowerCase().replace(code, ""));
    const file = files.find((f) => same(f) && stem(f.name) === back);
    if (file) return { kind: "corrections", file };
  }
  const s = stem(name);
  const file = s ? files.find((f) => same(f) && stem(f.name) === s) : undefined;
  return file ? { kind: "version", file } : null;
}
