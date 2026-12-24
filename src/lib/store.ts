// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { QueryClient, useQuery } from "@tanstack/react-query";
import { create } from "zustand";
import { type AppError, type Bootstrap, ipc, type Settings } from "./ipc";

export type Place = "projects" | "translate" | "memory" | "terms" | "settings";
export type Panel = "matches" | "lookup" | "preview" | "checks";
export type Open =
  | { type: "palette" }
  | { type: "shortcuts" }
  | { type: "project"; id?: number; paths?: string[] }
  | { type: "fill" }
  | { type: "count"; project: number }
  | { type: "export"; project: number; file?: number }
  | { type: "term"; source: string; target: string }
  | { type: "split"; segment: number; at?: number }
  | { type: "comment"; segment: number }
  | { type: "version"; file: number; path: string; guessed?: number }
  | { type: "corrections"; file: number; path: string; guessed?: number }
  | { type: "existing"; file: number }
  | { type: "goto" }
  | { type: "confirm"; title: string; body: string; action: string; run: () => void };

/** What is remembered between starts, besides the settings. */
export interface Ui {
  place: Place;
  project: number | null;
  /** The open file of each project and the last segment of each file. */
  files: Record<string, number>;
  segments: Record<string, number>;
  panel: Panel;
  panelWidth: number;
  listWidth: number;
  memory: number | null;
  termbase: number | null;
  settings: string;
}
const first: Ui = {
  place: "projects",
  project: null,
  files: {},
  segments: {},
  panel: "matches",
  panelWidth: 340,
  listWidth: 330,
  memory: null,
  termbase: null,
  settings: "editor",
};

export interface Notice {
  text: string;
  hint?: string;
  bad?: boolean;
  action?: { label: string; run: () => void };
}
export interface Task {
  label: string;
  done: number;
  total: number;
  stop: () => void;
}
interface State {
  boot: Bootstrap | null;
  ui: Ui;
  open: Open | null;
  notice: Notice | null;
  task: Task | null;
}
export const useStore = create<State>(() => ({
  boot: null,
  ui: first,
  open: null,
  notice: null,
  task: null,
}));

export const client = new QueryClient({
  defaultOptions: {
    queries: { retry: false, refetchOnWindowFocus: false, staleTime: Number.POSITIVE_INFINITY },
  },
});

let timer: ReturnType<typeof setTimeout> | undefined;
export function setUi(change: Partial<Ui>) {
  useStore.setState((s) => ({ ui: { ...s.ui, ...change } }));
  clearTimeout(timer);
  timer = setTimeout(saveUi, 400);
}
export function saveUi() {
  clearTimeout(timer);
  return ipc.saveUi(JSON.stringify(useStore.getState().ui));
}
export const go = (place: Place) => setUi({ place });
export const show = (open: Open | null) => useStore.setState({ open });

let clear: ReturnType<typeof setTimeout> | undefined;
/** Notices live in the status bar. Good news fades, problems stay until something else happens. */
export function say(text: string, more: Omit<Notice, "text"> = {}) {
  useStore.setState({ notice: { text, ...more } });
  clearTimeout(clear);
  if (!more.bad) clear = setTimeout(() => useStore.setState({ notice: null }), more.action ? 15000 : 6000);
}
export const isError = (e: unknown): e is AppError =>
  typeof e === "object" && e !== null && "message" in e && "kind" in e;
export const asError = (e: unknown): AppError =>
  isError(e)
    ? e
    : {
        kind: "internal",
        message: "Something went wrong.",
        hint: "Try again. If it keeps happening, restart Twinphrase.",
        detail: String(e),
      };
export function complain(e: unknown) {
  const x = asError(e);
  if (x.kind === "cancelled") return say(x.message);
  const hint = [x.hint, x.kind === "internal" ? x.detail : ""].filter(Boolean).join(" ");
  say(x.message, {
    hint,
    bad: true,
  });
}
/** Runs something and reports a failure. Gives nothing back if it failed. */
export async function attempt<T>(p: Promise<T>): Promise<T | undefined> {
  try {
    return await p;
  } catch (e) {
    complain(e);
    return undefined;
  }
}
/** Says whether something without a result worked. */
export const worked = async (p: Promise<unknown>) => (await attempt(p.then(() => true))) === true;
/** Runs a long job with its progress and a stop button in the status bar. */
export async function track<T>(
  label: string,
  start: (tell: (p: { done: number; total: number }) => void) => { done: Promise<T>; stop: () => void },
): Promise<T | undefined> {
  const j = start(({ done, total }) =>
    useStore.setState((s) => ({ task: s.task && { ...s.task, done, total } })),
  );
  useStore.setState({ task: { label, done: 0, total: 0, stop: j.stop } });
  try {
    return await attempt(j.done);
  } finally {
    useStore.setState({ task: null });
  }
}

export async function start() {
  const boot = await ipc.bootstrap();
  let ui = first;
  try {
    ui = { ...first, ...(JSON.parse(boot.ui ?? "{}") as Partial<Ui>) };
  } catch {
    // An unreadable layout is not worth stopping for.
  }
  useStore.setState({ boot, ui });
}
export function saveSettings(change: Partial<Settings>) {
  const boot = useStore.getState().boot;
  if (!boot) return;
  const settings = { ...boot.settings, ...change };
  useStore.setState({ boot: { ...boot, settings } });
  void attempt(ipc.saveSettings(settings));
}
const never = {} as Settings;
export const useSettings = () => useStore((s) => s.boot?.settings ?? never);
export const useProjects = () => useQuery({ queryKey: ["projects"], queryFn: ipc.projects });
export const useMemories = () => useQuery({ queryKey: ["memories"], queryFn: ipc.memories });
export const useTermbases = () => useQuery({ queryKey: ["termbases"], queryFn: ipc.termbases });
export function useProject() {
  const id = useStore((s) => s.ui.project);
  return useProjects().data?.find((p) => p.id === id);
}
export const refresh = (...keys: string[]) =>
  Promise.all(keys.map((k) => client.invalidateQueries({ queryKey: [k] })));
