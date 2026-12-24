// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { Action } from "@/components/ui";
import type { FileInfo, Project } from "@/lib/ipc";
import { guess } from "@/lib/names";
import { client, show } from "@/lib/store";
import { chooseCorrections } from "./Corrections";
import { chooseVersion, goBack } from "./Version";

/** What can arrive for a file after it was added. */
export const fileActions = (f: FileInfo): Action[] => [
  { label: "New version from the client…", run: () => void chooseVersion(f.id) },
  { label: "Take in corrections…", run: () => void chooseCorrections(f.id) },
  { label: "Use an existing translation…", run: () => show({ type: "existing", file: f.id }) },
  ...(f.updated
    ? [{ label: "Go back to the version before…", run: () => goBack(f.id, f.name), apart: true }]
    : []),
];

/** Files dropped on the window: a new version, corrections, or simply more to translate. */
export function arrive(paths: string[], project: number | undefined, open: boolean) {
  const p = client.getQueryData<Project[]>(["projects"])?.find((x) => x.id === project);
  const [path] = paths;
  if (p && path && paths.length === 1) {
    const g = guess(path.split(/[\\/]/).pop() ?? path, p.files, p.tgt);
    if (g) return show({ type: g.kind, file: g.file.id, path, guessed: p.id });
  }
  show({ type: "project", paths, id: open ? project : undefined });
}
