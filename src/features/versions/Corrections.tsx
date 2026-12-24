// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useState } from "react";
import { Button, Check, Dialog, Loading, Problem } from "@/components/ui";
import { apply, flush, openFile, useSession, visit } from "@/features/translate/session";
import { n, plural } from "@/lib/format";
import { type AppError, type Correction, type Corrections as Data, ipc } from "@/lib/ipc";
import { dirOf, languageName } from "@/lib/languages";
import { asError, attempt, refresh, say, setUi, show, useProjects } from "@/lib/store";
import { Facing, FEW, Guessed, Side } from "./Facing";

export async function chooseCorrections(file: number) {
  const [path] = (await attempt(ipc.pickOpen("document"))) ?? [];
  if (path) show({ type: "corrections", file, path });
}

/** What a proofreader changed in the delivered file, to take over one by one or all together. */
export function CorrectionsDialog({
  file,
  path,
  guessed,
  onClose,
}: {
  file: number;
  path: string;
  guessed?: number;
  onClose: () => void;
}) {
  const project = useProjects().data?.find((p) => p.files.some((f) => f.id === file));
  const [x, setX] = useState<Data | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [no, setNo] = useState<ReadonlySet<number>>(new Set());
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let gone = false;
    flush()
      .then(() => ipc.compareCorrections(file, path))
      .then(
        (r) => !gone && setX(r),
        (e) => !gone && setError(asError(e)),
      );
    return () => {
      gone = true;
    };
  }, [file, path]);
  if (!project) return null;
  const taken = x?.list.filter((c) => !no.has(c.segment)) ?? [];
  const take = async () => {
    setBusy(true);
    try {
      const out = await ipc.applyCorrections(
        file,
        taken.map((c) => ({ segment: c.segment, target: c.after })),
      );
      await refresh("projects", "memories", "search");
      setUi({ place: "translate" });
      if (useSession.getState().file === file) apply(out);
      else await openFile(project.id, file);
      const at = taken[0];
      if (at) await visit(file, at.segment);
      say(`Took over ${plural(taken.length, "correction")}. Your memory has the new wording too.`);
      onClose();
    } catch (e) {
      setError(asError(e));
      setBusy(false);
    }
  };
  return (
    <Dialog
      title="Corrections to take in"
      onClose={onClose}
      width={1080}
      tall={(x?.list.length ?? 0) > FEW}
      note={x && x.list.length > 0 && "One step, which you can undo."}
      actions={
        x &&
        (x.list.length ? (
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button kind="solid" disabled={busy || !taken.length} onClick={() => void take()}>
              {busy ? "Taking over…" : `Take over ${n(taken.length)}`}
            </Button>
          </>
        ) : (
          <Button kind="solid" onClick={onClose}>
            Done
          </Button>
        ))
      }
    >
      {error && <Problem className="mb-3" error={error} />}
      {!x && !error && (
        <div className="grid min-h-60 place-items-center">
          <Loading>Comparing with your translation</Loading>
        </div>
      )}
      {x && !x.list.length && (
        <p>
          <b className="font-semibold">No corrections.</b> The text of {x.name} is the same as your
          translation, in {plural(x.compared, "segment")}.
        </p>
      )}
      {x && x.list.length > 0 && (
        <div className="flex h-full min-h-0 flex-col gap-3">
          <Guessed project={guessed} path={path}>
            It looks like a corrected copy of the translation.
          </Guessed>
          <p className="shrink-0 text-ink-2">
            <b className="num font-semibold text-ink">{plural(x.list.length, "segment")}</b> of{" "}
            {n(x.compared)} differ in {x.name}. Untick what you do not agree with. The rest goes into the
            project as confirmed, and into your memory.
          </p>
          <Facing
            rows={x.list}
            label="Corrections"
            gutter={76}
            left="Your translation"
            right={`Corrected, in ${languageName(project.tgt)}`}
          >
            {(c: Correction) => [
              <Check
                key="c"
                checked={!no.has(c.segment)}
                onChange={(on) => {
                  const next = new Set(no);
                  if (on) next.delete(c.segment);
                  else next.add(c.segment);
                  setNo(next);
                }}
              >
                <span className="sr-only">Take over the correction in segment </span>
                <span className="num text-12 text-ink-3">{n(c.number)}</span>
              </Check>,
              <div key="a">
                <Side diff={c.diff} side="-" lang={project.tgt} />
                <p className="text mt-0.5 text-12 text-ink-3" lang={project.src} dir={dirOf(project.src)}>
                  {c.source}
                </p>
              </div>,
              <Side key="b" diff={c.diff} side="+" lang={project.tgt} />,
            ]}
          </Facing>
          {(x.extra.length > 0 || x.gone > 0) && (
            <details className="shrink-0 text-ink-2">
              <summary>
                {[
                  x.extra.length &&
                    `${plural(x.extra.length, "passage in the file belongs", "passages in the file belong")} to no segment`,
                  x.gone && `${plural(x.gone, "segment is", "segments are")} no longer in the file`,
                ]
                  .filter(Boolean)
                  .join(", ")}
              </summary>
              <ul className="max-h-24 overflow-y-auto pt-1 pl-4">
                {x.extra.map((t) => (
                  <li key={t} lang={project.tgt}>
                    {t}
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}
    </Dialog>
  );
}
