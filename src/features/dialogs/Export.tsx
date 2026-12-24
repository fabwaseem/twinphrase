// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useState } from "react";
import { Button, Dialog, Problem } from "@/components/ui";
import { runChecks } from "@/features/translate/Checks";
import { flush } from "@/features/translate/session";
import { formatName, plural } from "@/lib/format";
import { type AppError, type Exported, ipc, job, type Report } from "@/lib/ipc";
import { languageName } from "@/lib/languages";
import { asError, attempt, refresh, setUi, useProjects } from "@/lib/store";

const nameFor = (name: string, tgt: string) =>
  /\.[^.]+$/.test(name) ? name.replace(/(\.[^.]+)$/, `_${tgt}$1`) : `${name}_${tgt}`;

/** Says what is unfinished before writing, and what happened after. */
export function ExportDialog({
  project: id,
  file,
  onClose,
}: {
  project: number;
  file?: number;
  onClose: () => void;
}) {
  const project = useProjects().data?.find((p) => p.id === id);
  const [done, setDone] = useState<Exported[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState(0);
  useEffect(() => {
    // The last look before a file goes out: what the checks still find in it.
    void flush()
      .then(() => refresh("projects"))
      .then(() => job<Report>("run_checks", { project: id, file: file ?? null }, () => {}).done)
      .then((r) => setFound(r.findings.filter((f) => f.check !== "missing" && !f.ignored).length))
      .catch(() => {});
  }, [id, file]);
  if (!project) return null;
  const files = project.files.filter((f) => file === undefined || f.id === file);
  const one = files.length === 1 ? files[0] : undefined;
  const left = files.reduce((a, f) => a + f.segments - f.confirmed - f.drafts, 0);
  const drafts = files.reduce((a, f) => a + f.drafts, 0);
  const run = async () => {
    setError(null);
    try {
      if (one) {
        const path = await ipc.pickSave("any", nameFor(one.name, project.tgt));
        if (!path) return;
        setBusy(true);
        setDone([await ipc.exportFile(one.id, path)]);
      } else {
        const folder = await ipc.pickFolder();
        if (!folder) return;
        setBusy(true);
        setDone(await job<Exported[]>("export_all", { project: id, folder }, () => {}).done);
      }
    } catch (e) {
      setError(asError(e));
    } finally {
      setBusy(false);
    }
  };
  const first = done?.[0];
  return (
    <Dialog
      title={done ? "Exported" : one ? `Export ${one.name}` : "Export every file"}
      onClose={onClose}
      width={520}
      actions={
        done ? (
          <>
            {first && <Button onClick={() => void attempt(ipc.reveal(first.path))}>Show in folder</Button>}
            <Button kind="solid" onClick={onClose}>
              Done
            </Button>
          </>
        ) : (
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button kind="solid" disabled={busy || !files.length} onClick={() => void run()}>
              {busy ? "Writing…" : one ? "Save as…" : "Choose a folder…"}
            </Button>
          </>
        )
      }
    >
      {error && <Problem className="mb-4" error={error} />}
      {done ? (
        <ul className="grid gap-3">
          {done.map((d) => (
            <li key={d.path}>
              <p className="select-text break-words font-medium">{d.path}</p>
              <p className="text-ink-2">
                {plural(d.segments, "segment")}
                {d.untranslated > 0 && `, ${d.untranslated} left in the source language`}
                {d.drafts > 0 && `, ${plural(d.drafts, "draft")}`}. Read back without problems.
              </p>
              {d.warnings.map((w) => (
                <p key={w} className="mt-1 border-edge border-l-2 pl-2">
                  {w}
                </p>
              ))}
            </li>
          ))}
        </ul>
      ) : (
        <div className="grid gap-3 text-ink-2">
          <p>
            Writes{" "}
            {one
              ? `${/^[EHSX]/.test(formatName[one.format] ?? "") ? "an" : "a"} ${formatName[one.format] ?? ""} file`
              : plural(files.length, "file")}{" "}
            in {languageName(project.tgt)} with the formatting of the original. Your original stays as it is.
          </p>
          {left > 0 || drafts > 0 ? (
            <p className="border-edge border-l-2 pl-2.5 text-ink">
              {[
                left > 0 &&
                  `${plural(left, "segment has", "segments have")} no translation and will stay in ${languageName(project.src)}`,
                drafts > 0 &&
                  `${plural(drafts, "segment is", "segments are")} still a draft`.replace(
                    /are still a draft/,
                    "are still drafts",
                  ),
              ]
                .filter(Boolean)
                .join(". ")}
              .
            </p>
          ) : (
            <p>Every segment is confirmed.</p>
          )}
          {found > 0 && (
            <p className="border-edge border-l-2 pl-2.5 text-ink">
              The checks found {plural(found, "point")} to look at.{" "}
              <button
                type="button"
                className="font-medium underline decoration-edge underline-offset-3 hover:decoration-ink"
                onClick={() => {
                  onClose();
                  setUi({ place: "translate", project: id });
                  void runChecks();
                }}
              >
                Look at them first
              </button>
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
