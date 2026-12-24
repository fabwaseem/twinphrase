// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { runChecks } from "@/features/translate/Checks";
import { insertTag } from "@/features/translate/doc";
import { editor, focusEditor, selectedText } from "@/features/translate/Editor";
import { presetFind } from "@/features/translate/FindBar";
import { lookUp } from "@/features/translate/Lookup";
import { machine } from "@/features/translate/Matches";
import {
  activeSegment,
  bulk,
  confirm,
  insertMatch,
  join,
  patch,
  replaceText,
  step,
  undo,
  useSession,
} from "@/features/translate/session";
import { chooseCorrections } from "@/features/versions/Corrections";
import { chooseVersion } from "@/features/versions/Version";
import { ipc } from "@/lib/ipc";
import { plain } from "@/lib/seg";
import { attempt, client, go, refresh, saveSettings, say, setUi, show, useStore } from "@/lib/store";

export interface Command {
  label: string;
  keys?: string;
  /** Only while a file is open for translation. */
  translating?: boolean;
  group: "Segment" | "File" | "Go to" | "App";
  run: () => void;
}
const id = () => useSession.getState().active;
const withFile = (f: (file: number) => void) => {
  const file = useSession.getState().file;
  if (file !== null) f(file);
};
const project = () => useStore.getState().ui.project;

export async function openSample() {
  const p = await attempt(ipc.sampleProject());
  if (p === undefined) return;
  await refresh("projects", "memories", "termbases");
  setUi({ project: p, place: "translate" });
}
export function openProject(p: number) {
  setUi({ project: p, place: "translate" });
}
function theme() {
  const dark = document.documentElement.dataset.theme === "dark";
  saveSettings({ theme: dark ? "light" : "dark" });
}

export const commands: Command[] = [
  {
    group: "Segment",
    label: "Confirm and go on",
    keys: "Ctrl+Enter",
    translating: true,
    run: () => void confirm(),
  },
  { group: "Segment", label: "Next segment", keys: "Ctrl+Down", translating: true, run: () => step(1) },
  { group: "Segment", label: "Previous segment", keys: "Ctrl+Up", translating: true, run: () => step(-1) },
  {
    group: "Segment",
    label: "Go to segment…",
    keys: "Ctrl+G",
    translating: true,
    run: () => show({ type: "goto" }),
  },
  {
    group: "Segment",
    label: "Insert the best match",
    keys: "Ctrl+1",
    translating: true,
    run: () => match(0),
  },
  {
    group: "Segment",
    label: "Copy source",
    keys: "Ctrl+Insert",
    translating: true,
    run: () => {
      const s = activeSegment();
      if (s) replaceText(s.source, "you", 0);
    },
  },
  {
    group: "Segment",
    label: "Insert the next tag",
    keys: "Ctrl+,",
    translating: true,
    run: () => {
      const [v, s] = [editor.view, activeSegment()];
      const tags = useSession.getState().units.get(s?.unit ?? -1)?.tags ?? [];
      if (v && s && !insertTag(s.source, tags)(v.state, v.dispatch)) say("Every tag is in place.");
      focusEditor();
    },
  },
  {
    group: "Segment",
    label: "Split segment…",
    keys: "Ctrl+Shift+S",
    translating: true,
    run: () => {
      const a = id();
      if (a !== null) show({ type: "split", segment: a, at: useSession.getState().cut ?? undefined });
    },
  },
  {
    group: "Segment",
    label: "Join with the next segment",
    keys: "Ctrl+J",
    translating: true,
    run: () => {
      const a = id();
      if (a !== null) void join(a);
    },
  },
  {
    group: "Segment",
    label: "Comment…",
    keys: "Ctrl+Shift+M",
    translating: true,
    run: () => {
      const a = id();
      if (a !== null) show({ type: "comment", segment: a });
    },
  },
  {
    group: "Segment",
    label: "Clear translation",
    translating: true,
    run: () => {
      const a = id();
      if (a !== null) void bulk([a], "clear");
    },
  },
  {
    group: "Segment",
    label: "Machine translate this segment",
    keys: "Ctrl+M",
    translating: true,
    run: () => void machine(),
  },
  {
    group: "Segment",
    label: "Look up the selection in memories",
    keys: "Ctrl+Shift+F",
    translating: true,
    run: () => {
      const t = selectedText();
      setUi({ panel: "lookup" });
      requestAnimationFrame(() => lookUp(t));
    },
  },
  {
    group: "Segment",
    label: "Add a term…",
    keys: "Ctrl+T",
    translating: true,
    run: () => {
      const t = selectedText();
      const inSource = plain(activeSegment()?.source ?? []).includes(t);
      show({ type: "term", source: inSource ? t : "", target: inSource ? "" : t });
    },
  },
  {
    group: "File",
    label: "Find and replace",
    keys: "Ctrl+F",
    translating: true,
    run: () => {
      presetFind(selectedText());
      patch({ finding: false });
      setTimeout(() => patch({ finding: true }));
    },
  },
  { group: "File", label: "Undo", keys: "Ctrl+Alt+Z", translating: true, run: () => void undo(false) },
  { group: "File", label: "Redo", keys: "Ctrl+Alt+Y", translating: true, run: () => void undo(true) },
  {
    group: "File",
    label: "Fill from memories…",
    keys: "Ctrl+Shift+L",
    translating: true,
    run: () => show({ type: "fill" }),
  },
  {
    group: "File",
    label: "New version from the client…",
    keys: "Ctrl+Shift+U",
    translating: true,
    run: () => withFile((f) => void chooseVersion(f)),
  },
  {
    group: "File",
    label: "Take in corrections…",
    translating: true,
    run: () => withFile((f) => void chooseCorrections(f)),
  },
  {
    group: "File",
    label: "Use an existing translation…",
    translating: true,
    run: () => withFile((f) => show({ type: "existing", file: f })),
  },
  { group: "File", label: "Check the project", keys: "F9", translating: true, run: () => void runChecks() },
  {
    group: "File",
    label: "Export…",
    keys: "Ctrl+E",
    translating: true,
    run: () => {
      const [p, f] = [project(), useSession.getState().file];
      if (p !== null && f !== null) show({ type: "export", project: p, file: f });
    },
  },
  {
    group: "File",
    label: "Word count and quote…",
    translating: true,
    run: () => {
      const p = project();
      if (p !== null) show({ type: "count", project: p });
    },
  },
  { group: "Go to", label: "Projects", keys: "Alt+1", run: () => go("projects") },
  { group: "Go to", label: "Translate", keys: "Alt+2", run: () => go("translate") },
  { group: "Go to", label: "Memory", keys: "Alt+3", run: () => go("memory") },
  { group: "Go to", label: "Terms", keys: "Alt+4", run: () => go("terms") },
  { group: "Go to", label: "Settings", keys: "Alt+5", run: () => go("settings") },
  { group: "App", label: "New project…", keys: "Ctrl+N", run: () => show({ type: "project" }) },
  { group: "App", label: "Open the sample project", run: () => void openSample() },
  { group: "App", label: "Find a command or project", keys: "Ctrl+K", run: () => show({ type: "palette" }) },
  { group: "App", label: "Keyboard shortcuts", keys: "Ctrl+/", run: () => show({ type: "shortcuts" }) },
  { group: "App", label: "Switch between light and dark", run: theme },
];

export function match(i: number) {
  const m = useSession.getState().matches?.[i];
  if (m) insertMatch(m);
  requestAnimationFrame(focusEditor);
}
export const projectsNow = () => client.getQueryData<import("@/lib/ipc").Project[]>(["projects"]) ?? [];
