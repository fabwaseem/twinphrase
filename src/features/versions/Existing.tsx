// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useState } from "react";
import { Button, Dialog, Problem } from "@/components/ui";
import { runChecks } from "@/features/translate/Checks";
import { flush, openFile } from "@/features/translate/session";
import { plural } from "@/lib/format";
import { type AppError, ipc } from "@/lib/ipc";
import { languageName } from "@/lib/languages";
import { asError, refresh, say, setUi, useProjects } from "@/lib/store";

/** An AI draft or an older translation of the same document becomes drafts that can be checked. */
export function ExistingDialog({ file, onClose }: { file: number; onClose: () => void }) {
  const project = useProjects().data?.find((p) => p.files.some((f) => f.id === file));
  const own = project?.files.find((f) => f.id === file);
  const [machine, setMachine] = useState(true);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  if (!project || !own) return null;
  const take = async () => {
    setError(null);
    try {
      const [path] = await ipc.pickOpen("document");
      if (!path) return;
      setBusy(true);
      await flush();
      const r = await ipc.takeTranslation(file, path, machine);
      setUi({ place: "translate" });
      await openFile(project.id, file);
      await refresh("projects");
      onClose();
      await runChecks();
      const less = [
        r.missing && `${plural(r.missing, "sentence is", "sentences are")} missing in it`,
        r.unsure && `${plural(r.unsure, "has", "have")} a comment because the match is not certain`,
      ].filter(Boolean);
      say(`Took over ${plural(r.filled, "segment")} as drafts.${less.length ? ` ${less.join(", ")}.` : ""}`);
    } catch (e) {
      setError(asError(e));
    } finally {
      setBusy(false);
    }
  };
  const choice = (on: boolean, title: string, text: string) => (
    <label className="flex cursor-pointer gap-2.5">
      <input
        type="radio"
        name="kind"
        className="mt-1 accent-ink"
        checked={machine === on}
        onChange={() => setMachine(on)}
      />
      <span>
        <span className="font-medium">{title}</span>
        <span className="block text-ink-2">{text}</span>
      </span>
    </label>
  );
  return (
    <Dialog
      title="Use an existing translation"
      onClose={onClose}
      width={500}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" disabled={busy} onClick={() => void take()}>
            {busy ? "Lining up the sentences…" : "Choose the document…"}
          </Button>
        </>
      }
    >
      <div className="grid gap-4">
        <p className="text-ink-2">
          Lines up a {languageName(project.tgt)} document with {own.name}, sentence by sentence. Empty
          segments get its text as drafts, and the checks run at once: missing sentences, wrong numbers, wrong
          terms.
        </p>
        <fieldset className="grid gap-2.5">
          <legend className="sr-only">Who made this translation?</legend>
          {choice(true, "A machine or AI made it", "Drafts are marked MT until you confirm them.")}
          {choice(false, "A person made it", "An earlier translation, or the work of a colleague.")}
        </fieldset>
        {error && <Problem error={error} />}
      </div>
    </Dialog>
  );
}
