// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useState } from "react";
import { Button, Dialog, Loading, Problem, Segmented } from "@/components/ui";
import { openFile } from "@/features/translate/session";
import { n, plural } from "@/lib/format";
import {
  type AppError,
  type ChangeKind,
  type ChangeRow,
  type Comparison,
  ipc,
  job,
  type Progress,
  type Project,
} from "@/lib/ipc";
import { dirOf, languageName } from "@/lib/languages";
import { money, priceOf } from "@/lib/quote";
import {
  asError,
  attempt,
  client,
  refresh,
  say,
  setUi,
  show,
  track,
  useProjects,
  useSettings,
  useStore,
} from "@/lib/store";
import { Facing, FEW, Guessed, Side } from "./Facing";

const KIND: Record<ChangeKind, string> = {
  same: "Same",
  moved: "Moved",
  format: "Formatting",
  changed: "Changed",
  new: "New",
  removed: "Removed",
};

/** Asks for the new version, and shows what it changes before anything happens. */
export async function chooseVersion(file: number) {
  const [path] = (await attempt(ipc.pickOpen("document"))) ?? [];
  if (path) show({ type: "version", file, path });
}
/** Shows the file that took the place of another one. */
async function switchTo(project: number, file: number) {
  const list = await ipc.projects();
  // Both in one go, so that no render sees the old list with the new file.
  client.setQueryData(["projects"], list);
  setUi({ files: { ...useStore.getState().ui.files, [project]: file } });
  await openFile(project, file);
  await refresh("projects");
}
export async function goBack(file: number, name: string) {
  show({
    type: "confirm",
    title: "Go back to the version before?",
    body: `“${name}” is replaced by the version you had before it, with every translation and comment as it was. What you translated in the newer version is removed, except in your memory. This cannot be undone.`,
    action: "Go back",
    run: async () => {
      const id = await attempt(ipc.revertVersion(file));
      if (id === undefined) return;
      client.removeQueries({ queryKey: ["preview", file] });
      const project = client
        .getQueryData<Project[]>(["projects"])
        ?.find((x) => x.files.some((f) => f.id === file));
      if (project) await switchTo(project.id, id);
      say("The version before is back.");
    },
  });
}

export function VersionDialog({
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
  const s = useSettings();
  const [x, setX] = useState<Comparison | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [at, setAt] = useState<Progress>({ done: 0, total: 0 });
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState("");
  const [kind, setKind] = useState<"all" | ChangeKind>("all");
  useEffect(() => {
    const j = job<Comparison>("compare_version", { file, path }, setAt);
    let gone = false;
    j.done.then(
      (r) => !gone && setX(r),
      (e) => !gone && setError(asError(e)),
    );
    return () => {
      gone = true;
      j.stop();
    };
  }, [file, path]);
  if (!project) return null;

  const words = (k: number) => x?.counts[k]?.words ?? 0;
  const all = words(0) + words(1) + words(2) + words(3) + words(4);
  const work = words(2) + words(3) + words(4);
  const price = x ? priceOf(x.bands, s) : 0;
  const rows = x?.rows.filter((r) => kind === "all" || r.kind === kind) ?? [];
  const kinds = (["changed", "new", "removed", "moved", "format"] as const).filter((k) =>
    x?.rows.some((r) => r.kind === k),
  );

  const update = async () => {
    setBusy(true);
    try {
      const id = await ipc.applyVersion(file, path);
      client.removeQueries({ queryKey: ["preview", file] });
      setUi({ place: "translate" });
      await switchTo(project.id, id);
      say(
        work
          ? `Updated. ${plural(work, "word")} to look at, marked with a bar in the margin.`
          : "Updated. Nothing is left to translate.",
      );
      onClose();
    } catch (e) {
      setError(asError(e));
      setBusy(false);
    }
  };
  const report = async () => {
    const to = await attempt(ipc.pickSave("report", `Changes in ${x?.name.replace(/\.[^.]+$/, "")}.html`));
    if (!to) return;
    const done = await track("Writing the report", (tell) =>
      job("version_report", { file, path, to, price: true }, tell),
    );
    if (done !== undefined) setSaved(to);
  };
  return (
    <Dialog
      title={x ? `What changed in ${x.name}` : "New version"}
      onClose={onClose}
      width={1080}
      tall={(x?.rows.length ?? 0) > FEW}
      note={
        x &&
        (saved ? (
          <span role="status">
            Saved the report.{" "}
            <button
              type="button"
              className="font-medium text-ink underline underline-offset-3"
              onClick={() => void attempt(ipc.reveal(saved))}
            >
              Show file
            </button>
          </span>
        ) : (
          "The version you have is kept. You can go back to it."
        ))
      }
      actions={
        x && (
          <>
            <Button onClick={() => void report()}>Save report for the client…</Button>
            <Button kind="solid" disabled={busy} onClick={() => void update()}>
              {busy ? "Updating…" : "Update the file"}
            </Button>
          </>
        )
      }
    >
      {error && <Problem className="mb-3" error={error} />}
      {!x && !error && (
        <div className="grid min-h-60 place-items-center">
          <Loading>
            {at.done > 1 ? "Looking for the new sentences in your memories" : "Comparing both versions"}
          </Loading>
        </div>
      )}
      {x && (
        <div className="flex h-full min-h-0 flex-col gap-4">
          <Guessed project={guessed} path={path}>
            It looks like a new version of {x.oldName}.
          </Guessed>
          <div className="flex shrink-0 items-end justify-between gap-8">
            <div className="min-w-0">
              <p className="text-18 leading-snug">
                {work === 0 ? (
                  <>
                    <b className="font-semibold">Nothing to translate.</b>{" "}
                    {x.rows.length
                      ? `All ${plural(all, "word")} still hold.`
                      : "The text is the same in both versions."}
                  </>
                ) : (
                  <>
                    <b className="num font-semibold">{n(work)}</b> of {plural(all, "word")} need you. The
                    other <b className="num font-semibold">{n(all - work)}</b> keep their translation.
                  </>
                )}
              </p>
              {x.rows.length > 0 && <Shares counts={[words(0) + words(1), words(2) + words(3), words(4)]} />}
            </div>
            {work > 0 && (
              <div className="shrink-0 text-right">
                <p className="num text-22 font-semibold leading-tight">{money(price, s.currency)}</p>
                <button
                  type="button"
                  className="text-12 text-ink-2 hover:text-ink hover:underline"
                  onClick={() => {
                    onClose();
                    show({ type: "count", project: project.id });
                  }}
                >
                  at {money(s.rate, s.currency, 4)} for a new word
                </button>
              </div>
            )}
          </div>
          {x.warnings.map((w) => (
            <p key={w} className="border-edge border-l-2 pl-2.5">
              {w}
            </p>
          ))}
          {x.rows.length > 0 && (
            <>
              <div className="flex shrink-0">
                <Segmented
                  label="Show"
                  value={kind}
                  onChange={setKind}
                  options={[
                    { value: "all" as "all" | ChangeKind, label: `All ${n(x.rows.length)}` },
                    ...kinds.map((k) => ({
                      value: k,
                      label: `${KIND[k]} ${n(x.rows.filter((r) => r.kind === k).length)}`,
                    })),
                  ]}
                />
              </div>
              <Facing
                rows={rows}
                label="Changes"
                gutter={88}
                end={56}
                total={x.rows.length}
                left={`Before: ${x.oldName}`}
                right={`Now, in ${languageName(project.src)}`}
              >
                {(r: ChangeRow) => [
                  <span key="k" className="grid leading-snug">
                    <span className="guide text-13">{KIND[r.kind]}</span>
                    <span className="num text-12 text-ink-3">
                      {r.kind === "removed" ? `was ${n(r.number)}` : n(r.number)}
                    </span>
                  </span>,
                  r.kind === "changed" ? (
                    <Side key="a" diff={r.diff} side="-" lang={project.src} />
                  ) : (
                    <p key="a" className="text text-ink-2" lang={project.src} dir={dirOf(project.src)}>
                      {r.kind === "removed" ? <del className="decoration-1">{r.before}</del> : r.before}
                    </p>
                  ),
                  r.kind === "changed" ? (
                    <Side key="b" diff={r.diff} side="+" lang={project.src} />
                  ) : (
                    <p key="b" className="text" lang={project.src} dir={dirOf(project.src)}>
                      {r.after}
                    </p>
                  ),
                  <span key="s" className="num block py-2 pr-2 text-right text-12 text-ink-2">
                    {r.kind === "changed" ? `${r.score} %` : ""}
                  </span>,
                ]}
              </Facing>
            </>
          )}
        </div>
      )}
    </Dialog>
  );
}

/** How much holds, how much was touched, how much is new. */
function Shares({ counts: [kept, changed, fresh] }: { counts: [number, number, number] }) {
  const all = Math.max(1, kept + changed + fresh);
  const part = (v: number) => ({ flexGrow: v, minWidth: v ? 3 : 0 });
  return (
    <div className="mt-2.5 w-[440px] max-w-full">
      <div className="flex h-2 gap-px overflow-hidden rounded-full" aria-hidden="true">
        <span className="bg-press" style={part(kept)} />
        <span
          className="bg-[repeating-linear-gradient(135deg,var(--ink)_0_2px,transparent_2px_5px)]"
          style={part(changed)}
        />
        <span className="bg-ink" style={part(fresh)} />
      </div>
      <p className="num mt-1.5 flex gap-4 text-12 text-ink-2">
        <span>{Math.round((100 * kept) / all)} % holds</span>
        <span>{plural(changed, "word")} in changed sentences</span>
        <span>{n(fresh)} in new ones</span>
      </p>
    </div>
  );
}
