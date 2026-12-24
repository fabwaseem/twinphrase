// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** The open file: its segments, the one being worked on, and everything that changes them. */
import { create } from "zustand";
import { plural } from "@/lib/format";
import {
  type AppError,
  type Bulk,
  type Check,
  ipc,
  type Live,
  type Match,
  type Outcome,
  type Query,
  type Report,
  type Seg,
  type Segment,
  type UnitInfo,
  type Was,
} from "@/lib/ipc";
import { plain, same } from "@/lib/seg";
import { asError, attempt, client, complain, refresh, say, setUi, useStore } from "@/lib/store";

export type Filter =
  "all" | "open" | "new" | "draft" | "confirmed" | "fuzzy" | "repeated" | "mt" | "comment" | "changed";
interface Session {
  file: number | null;
  project: number | null;
  list: Segment[];
  units: Map<number, UnitInfo>;
  repeated: Set<number>;
  /** What the client changed since the last version, by segment. */
  was: Record<string, Was>;
  active: number | null;
  /** What the editor holds now, saved or not. */
  text: Seg;
  /** Grows when the text was changed from outside, so that the editor takes it over. */
  revision: number;
  live: Live | null;
  matches: Match[] | null;
  undo: string | null;
  redo: string | null;
  filter: Filter;
  find: { query: Query; scope: "file" | "project"; hits: Map<number, number>; at: number } | null;
  finding: boolean;
  report: Report | null;
  error: AppError | null;
  /** The plain position of the caret in the source, for splitting. */
  cut: number | null;
}
const empty: Session = {
  file: null,
  project: null,
  list: [],
  units: new Map(),
  repeated: new Set(),
  was: {},
  active: null,
  text: [],
  revision: 0,
  live: null,
  matches: null,
  undo: null,
  redo: null,
  filter: "all",
  find: null,
  finding: false,
  report: null,
  error: null,
  cut: null,
};
export const useSession = create<Session>(() => empty);
const get = useSession.getState;
const set = useSession.setState;

export const activeSegment = () => get().list.find((s) => s.id === get().active);
export const useActive = () => useSession((s) => s.list.find((x) => x.id === s.active));

/** One write at a time, in the order they were made. */
let queue: Promise<unknown> = Promise.resolve();
function inTurn<T>(f: () => Promise<T>): Promise<T | undefined> {
  const next = queue.then(() => attempt(f()));
  queue = next;
  return next;
}

let pending: { origin?: string; score?: number } | null = null;
let saver: ReturnType<typeof setTimeout> | undefined;
let checker: ReturnType<typeof setTimeout> | undefined;
let counter: ReturnType<typeof setTimeout> | undefined;

/** The project list counts words, so it follows a moment later. */
function recount() {
  clearTimeout(counter);
  counter = setTimeout(() => void refresh("projects"), 1200);
}

export async function openFile(project: number, file: number) {
  await flush();
  set({
    ...empty,
    project,
    file,
    finding: get().finding,
    report: get().project === project ? get().report : null,
    revision: get().revision + 1,
  });
  setUi({ project, files: { ...useStore.getState().ui.files, [project]: file } });
  try {
    const l = await ipc.loadFile(file);
    if (get().file !== file) return;
    set({
      list: l.segments,
      units: new Map(l.units.map((u) => [u.idx, u])),
      repeated: new Set(l.repeated),
      was: l.was,
    });
    const last = useStore.getState().ui.segments[file];
    const at =
      l.segments.find((s) => s.id === last) ??
      l.segments.find((s) => s.status !== 2 && !s.locked) ??
      l.segments[0];
    if (at) await activate(at.id);
    void attempt(ipc.openProject(project));
  } catch (e) {
    set({ error: asError(e) });
  }
}
export function closeFile() {
  void flush();
  set({ ...empty, revision: get().revision + 1 });
}
/** Loads the open file again after something changed many segments at once. */
export async function reload() {
  const { file, active } = get();
  if (file === null) return;
  const l = await attempt(ipc.loadFile(file));
  if (!l || get().file !== file) return;
  const now = l.segments.find((s) => s.id === active);
  set((s) => ({
    list: l.segments,
    repeated: new Set(l.repeated),
    text: now?.target ?? [],
    revision: s.revision + 1,
  }));
  pending = null;
  if (now) look(now.id);
  recount();
}

export async function activate(id: number) {
  if (get().active === id) return;
  void flush();
  const s = get().list.find((x) => x.id === id);
  if (!s) return;
  set((x) => ({
    active: id,
    text: s.target,
    revision: x.revision + 1,
    live: null,
    matches: null,
    cut: null,
  }));
  const file = get().file;
  if (file !== null) setUi({ segments: { ...useStore.getState().ui.segments, [file]: id } });
  look(id);
  const found = await ipc.matches(id).catch((e) => {
    complain(e);
    return [];
  });
  if (get().active !== id) return;
  set({ matches: found });
  const best = found[0];
  const least = useStore.getState().boot?.settings.insertMatch ?? 0;
  if (best && least > 0 && best.score >= least && !s.locked && s.status === 0 && get().text.length === 0)
    insertMatch(best);
}

/** Asks what there is to say about the text as it stands. */
function look(id: number, wait = 0) {
  clearTimeout(checker);
  checker = setTimeout(async () => {
    const text = get().text;
    const live = await ipc.live(id, text).catch(() => null);
    if (get().active === id && same(get().text, text)) set({ live });
  }, wait);
}

/** The editor reports each change here. */
export function typed(text: Seg) {
  set({ text });
  pending ??= {};
  clearTimeout(saver);
  saver = setTimeout(() => void flush(), 800);
  const id = get().active;
  if (id !== null) look(id, 120);
}
/** Puts a text into the editor from outside, such as a match. */
export function replaceText(text: Seg, origin?: string, score?: number) {
  const s = activeSegment();
  if (!s || s.locked) return;
  pending = { origin, score };
  set((x) => ({ text, revision: x.revision + 1 }));
  look(s.id);
  clearTimeout(saver);
  saver = setTimeout(() => void flush(), 200);
}
export function insertMatch(m: Match) {
  replaceText(m.target, "tm", m.score);
}

/** Saves what was typed. Resolves when everything before it is saved too. */
export async function flush(): Promise<void> {
  clearTimeout(saver);
  const s = activeSegment();
  if (pending && s) {
    const { origin, score } = pending;
    pending = null;
    const target = get().text;
    const out = await inTurn(() => ipc.save({ id: s.id, target, origin, score, confirm: false }));
    if (out) apply(out, false);
  } else {
    await queue;
  }
}

/** Takes over what Rust says has changed. */
export function apply(o: Outcome, outside = true) {
  set((s) => {
    const changed = new Map(o.changed.map((c) => [c.id, c]));
    const gone = new Set(o.removed);
    let list = s.list.filter((x) => !gone.has(x.id)).map((x) => changed.get(x.id) ?? x);
    const known = new Set(s.list.map((x) => x.id));
    const fresh = o.changed.filter((c) => !known.has(c.id));
    if (fresh.length || gone.size) {
      list = [...list, ...(o.file === s.file || o.file === null ? fresh : [])].sort(
        (a, b) => a.unit - b.unit || a.sub - b.sub,
      );
    }
    const now = s.active === null ? undefined : changed.get(s.active);
    // The next segment is open already when a confirmed twin of it arrives with a translation.
    const fresher = now && !pending && s.text.length === 0 && now.target.length > 0;
    const taken = now && (outside || fresher) ? { text: now.target, revision: s.revision + 1 } : {};
    return { list, undo: o.undo, redo: o.redo, ...taken };
  });
  recount();
}

export function visible(s: Session): Segment[] {
  if (s.find) return s.list.filter((x) => s.find?.hits.has(x.id));
  const tests: Record<Filter, (x: Segment) => boolean> = {
    all: () => true,
    open: (x) => x.status !== 2,
    new: (x) => x.status === 0,
    draft: (x) => x.status === 1,
    confirmed: (x) => x.status === 2,
    fuzzy: (x) => x.origin === "tm" && x.score < 100,
    repeated: (x) => s.repeated.has(x.id),
    mt: (x) => x.origin.startsWith("mt"),
    comment: (x) => x.comment !== "",
    changed: (x) => Boolean(s.was[x.id]),
  };
  // The segment being worked on stays, even when confirming it takes it out of the filter.
  return s.filter === "all" ? s.list : s.list.filter((x) => tests[s.filter](x) || x.id === s.active);
}

export function step(by: 1 | -1) {
  const s = get();
  const list = visible(s);
  const at = list.findIndex((x) => x.id === s.active);
  const next = list[at + by];
  if (next) void activate(next.id);
}
const GRAVE = new Set<Check>(["tags", "numbers", "codes", "forbidden"]);
export async function confirm() {
  const s = activeSegment();
  if (!s) return;
  const all = get();
  const { file } = all;
  const list = visible(all);
  const at = list.findIndex((x) => x.id === s.id);
  const skip = useStore.getState().boot?.settings.skipConfirmed;
  const fits = (x: Segment) => !x.locked && (!skip || x.status !== 2);
  const next = list.slice(at + 1).find(fits) ?? (skip ? list.slice(0, at).find(fits) : undefined);
  if (s.locked) {
    if (next) await activate(next.id);
    return;
  }
  clearTimeout(saver);
  const { origin, score } = pending ?? {};
  pending = null;
  const target = all.text;
  const saved = inTurn(() => ipc.save({ id: s.id, target, origin, score, confirm: true }));
  // The next segment opens without waiting for the disk.
  const text = plain(target).trim();
  if (next && text) void activate(next.id);
  const out = await saved;
  if (!out) return void (text && activate(s.id));
  apply(out, false);
  // A complaint about an earlier try no longer holds.
  if (useStore.getState().notice?.bad) useStore.setState({ notice: null });
  const filled = out.changed.length - 1 + out.elsewhere;
  if (filled > 0) say(`Also filled ${plural(filled, "identical segment")}.`);
  if (!next) {
    const left = get().list.filter((x) => x.status !== 2).length;
    say(left ? "That was the last segment in this list." : "Every segment of this file is confirmed.");
  }
  // Confirming is the translator's decision, but not one to take by oversight.
  const { issues } = await ipc.live(s.id, target).catch(() => ({ issues: [] }));
  const grave = issues.find((i) => GRAVE.has(i.check));
  if (grave && file !== null && get().file === file)
    say(`Segment ${get().list.findIndex((x) => x.id === s.id) + 1} is confirmed, but look again:`, {
      hint: grave.message,
      action: { label: "Go back", run: () => void visit(file, s.id) },
    });
}
export async function bulk(ids: number[], what: Bulk) {
  await flush();
  const o = await inTurn(() => ipc.bulk(ids, what));
  if (!o) return;
  apply(o);
  relook();
}
function relook() {
  const id = get().active;
  if (id !== null) look(id);
}
export async function undo(again: boolean) {
  const { project } = get();
  if (project === null) return;
  await flush();
  const label = again ? get().redo : get().undo;
  const o = await inTurn(() => ipc.undo(project, again));
  if (!o) return;
  if (!label && o.file === null)
    return say(again ? "There is nothing to redo." : "There is nothing to undo.");
  if (o.file !== null && o.file !== get().file) {
    await openFile(project, o.file);
  } else {
    apply(o);
    const at = o.changed[0];
    if (at && !o.changed.some((c) => c.id === get().active)) await activate(at.id);
    else relook();
  }
  if (label) say(`${again ? "Redone" : "Undone"}: ${label.toLowerCase()}.`);
}
export async function split(id: number, at: number) {
  await flush();
  const o = await inTurn(() => ipc.split(id, at, null));
  if (!o) return;
  apply(o);
  relook();
}
export async function join(id: number) {
  await flush();
  const o = await inTurn(() => ipc.join(id));
  if (!o) return;
  apply(o);
  relook();
}
export async function comment(id: number, text: string) {
  await flush();
  const o = await inTurn(() => ipc.comment(id, text));
  if (o) apply(o, false);
}

/** Goes to a segment of any file in the project. */
export async function visit(file: number, segment: number) {
  const { project } = get();
  if (file !== get().file && project !== null) {
    setUi({ segments: { ...useStore.getState().ui.segments, [file]: segment } });
    await openFile(project, file);
  }
  if (get().find && !get().find?.hits.has(segment)) set({ find: null });
  if (get().filter !== "all") set({ filter: "all" });
  await activate(segment);
}

export async function search(query: Query, scope: "file" | "project") {
  const { project, file } = get();
  if (project === null || !query.text) return void set({ find: null });
  await flush();
  const hits = await attempt(ipc.find(project, scope === "file" ? file : null, query));
  if (!hits) return;
  set({ find: { query, scope, hits: new Map(hits.map((h) => [h.segment, h.count])), at: 0 } });
  const here = hits.filter((h) => h.file === file);
  if (here.length && !here.some((h) => h.segment === get().active)) await activate(here[0]?.segment ?? 0);
}
export async function replace(query: Query, w: string, scope: "file" | "project", only: number | null) {
  const { project, file } = get();
  if (project === null) return;
  await flush();
  const r = await inTurn(() => ipc.replace(project, scope === "file" ? file : null, only, query, w));
  if (!r) return;
  apply(r.outcome);
  relook();
  const locked = r.locked
    ? ` ${plural(r.locked, "locked segment was", "locked segments were")} left alone.`
    : "";
  say(
    r.count
      ? `Replaced ${plural(r.count, "time")} in ${plural(r.segments, "segment")}, now drafts.${locked}`
      : `Nothing to replace.${locked}`,
  );
  // After replacing everything, the changed text matters, not that nothing is left to find.
  if (only === null && r.count) set({ find: null });
  else await search(query, scope);
}
export const patch = set;
export const forget = () => client.removeQueries({ queryKey: ["preview"] });
