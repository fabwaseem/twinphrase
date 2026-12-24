// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

export const n = (x: number) => x.toLocaleString("en");
export const plural = (x: number, one: string, many = `${one}s`) => `${n(x)} ${x === 1 ? one : many}`;
const day = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });
export const date = (ms: number) => day.format(ms);
/** How far away a due date is, in words. */
export function due(ms: number, now = Date.now()): string {
  const start = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((start(ms) - start(now)) / 86_400_000);
  if (days === 0) return "Due today";
  if (days === 1) return "Due tomorrow";
  if (days < 0) return days === -1 ? "Due yesterday" : `${-days} days late`;
  return days < 15 ? `Due in ${days} days` : `Due ${date(ms)}`;
}
export const size = (b: number) =>
  b < 1024 ? `${b} bytes` : b < 1 << 20 ? `${Math.round(b / 1024)} KB` : `${(b / (1 << 20)).toFixed(1)} MB`;
export const formatName: Record<string, string> = {
  docx: "Word",
  xlsx: "Excel",
  pptx: "PowerPoint",
  html: "HTML",
  txt: "Text",
  srt: "SRT subtitles",
  vtt: "WebVTT subtitles",
  po: "PO messages",
  json: "JSON",
  xliff: "XLIFF 1.2",
  xliff2: "XLIFF 2",
  sdlxliff: "SDLXLIFF",
};
