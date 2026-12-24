// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useCallback, useEffect, useState } from "react";
import {
  Button,
  Check,
  Cross,
  Dialog,
  Field,
  IconButton,
  LanguagePicker,
  Problem,
  Select,
} from "@/components/ui";
import { openFile, reload, useSession } from "@/features/translate/session";
import { formatName, plural, size } from "@/lib/format";
import {
  type AppError,
  type FoundFile,
  ipc,
  type Project,
  type ProjectDraft,
  type UsedMemory,
} from "@/lib/ipc";
import { knownCode, languageName, shortName } from "@/lib/languages";
import { asError, refresh, say, setUi, useMemories, useProjects, useStore, useTermbases } from "@/lib/store";

const main = (l: string) => l.split("-")[0]?.toLowerCase();
const fits = (r: { src: string; tgt: string }, src: string, tgt: string) =>
  main(r.src) === main(src) && main(r.tgt) === main(tgt);

/** What the document says, unless it is the usual language in another country, or the target. */
function sourceOf(said: string | undefined, d: ProjectDraft): string {
  const main = (code: string) => code.split("-")[0]?.toLowerCase();
  if (!said || (d.src && [main(d.src), main(d.tgt)].includes(main(said)))) return d.src;
  return knownCode(said);
}

export function ProjectDialog({
  id,
  paths,
  onClose,
}: {
  id?: number;
  paths?: string[];
  onClose: () => void;
}) {
  const { data } = useProjects();
  const project = data?.find((p) => p.id === id);
  if (id !== undefined && !project) return null;
  return <Form project={project} paths={paths} onClose={onClose} />;
}

function Form({ project, paths, onClose }: { project?: Project; paths?: string[]; onClose: () => void }) {
  const memories = useMemories().data;
  const bases = useTermbases().data ?? [];
  const mtOn = useStore((s) => s.boot?.settings.mtOn);
  const lastPair = useProjects().data?.find((p) => !p.sample);
  const [d, setD] = useState<ProjectDraft>(
    () =>
      project ?? {
        name: "",
        client: "",
        src: lastPair?.src ?? "",
        tgt: lastPair?.tgt ?? "",
        due: null,
        mt: false,
        memories: [],
        termbases: [],
      },
  );
  const [files, setFiles] = useState<FoundFile[]>([]);
  const [error, setError] = useState<AppError | null>(null);
  const [failed, setFailed] = useState<{ name: string; error: AppError }[]>([]);
  const [busy, setBusy] = useState("");
  const [touched, setTouched] = useState(false);
  const set = (c: Partial<ProjectDraft>) => setD((x) => ({ ...x, ...c }));

  const add = useCallback(
    async (list: string[]) => {
      try {
        const found = await ipc.inspect(list);
        setFiles((old) => [...old, ...found.filter((f) => !old.some((o) => o.path === f.path))]);
        const spoken = found.find((f) => f.src || f.tgt);
        const first = found.find((f) => !f.problem);
        if (!project)
          setD((x) => ({
            ...x,
            name: x.name || (first?.name.replace(/\.[^.]+$/, "") ?? ""),
            src: sourceOf(spoken?.src, x),
            tgt: spoken?.tgt ? knownCode(spoken.tgt) : x.tgt,
          }));
      } catch (e) {
        setError(asError(e));
      }
    },
    [project],
  );
  // biome-ignore lint/correctness/useExhaustiveDependencies: the dropped files are read once
  useEffect(() => {
    if (paths?.length) void add(paths);
  }, []);

  // Memories and term bases of these languages are ticked until the user decides otherwise.
  useEffect(() => {
    if (project || touched || !memories) return;
    const same = memories.filter((m) => !m.sample && fits(m, d.src, d.tgt));
    setD((x) => ({
      ...x,
      memories: same.map((m, i) => ({ id: m.id, writes: i === 0, penalty: 0 })),
      termbases: bases.filter((b) => !b.sample && fits(b, d.src, d.tgt)).map((b) => b.id),
    }));
  }, [d.src, d.tgt, memories, project, touched, bases]);

  const usable = files.filter((f) => !f.problem);
  const ready = d.name.trim() && d.src && d.tgt && (project || d.src !== d.tgt);
  const offeredMemories = (memories ?? []).filter(
    (m) => fits(m, d.src, d.tgt) || d.memories.some((u) => u.id === m.id),
  );
  const offeredBases = bases.filter(
    (b) =>
      fits(b, d.src, d.tgt) || fits({ src: b.tgt, tgt: b.src }, d.src, d.tgt) || d.termbases.includes(b.id),
  );

  const save = async () => {
    setError(null);
    setFailed([]);
    setBusy("Saving…");
    try {
      const draft = { ...d };
      if (!project && !draft.memories.some((m) => m.writes)) {
        const name = `${shortName(d.src)} to ${shortName(d.tgt)}`;
        if (!touched)
          draft.memories = [
            ...draft.memories,
            { id: await ipc.defaultMemory(d.src, d.tgt, name), writes: true, penalty: 0 },
          ];
      }
      const id = project?.id ?? (await ipc.createProject(draft));
      if (project) await ipc.updateProject(id, draft);
      const bad: typeof failed = [];
      let added: number | null = null;
      for (const [i, f] of usable.entries()) {
        setBusy(`Reading ${i + 1} of ${usable.length}…`);
        try {
          added = (await ipc.addFile(id, f.path)) ?? added;
        } catch (e) {
          bad.push({ name: f.name, error: asError(e) });
        }
      }
      await refresh("projects", "memories");
      setUi({ project: id });
      if (bad.length) {
        setFailed(bad);
        setFiles([]);
        if (!project) say(`Created “${d.name.trim()}”, but not every file could be added.`);
        if (!project) onlyFiles(id);
        return;
      }
      if (added !== null) {
        setUi({ place: "translate" });
        await openFile(id, added);
      } else if (project && useSession.getState().project === project.id) await reload();
      if (!project) say(`Created “${d.name.trim()}”.`);
      else say(added !== null ? `Added ${plural(usable.length, "file")}.` : "Saved the project settings.");
      onClose();
    } catch (e) {
      setError(asError(e));
    } finally {
      setBusy("");
    }
  };
  // Once the project exists the dialog must not create it again.
  const onlyFiles = (id: number) => useStore.setState({ open: { type: "project", id } });

  const memory = (id: number, c: Partial<UsedMemory> | null) => {
    setTouched(true);
    const old = d.memories.find((m) => m.id === id);
    const rest = d.memories.filter((m) => m.id !== id);
    const writes = !d.memories.some((m) => m.writes);
    set({ memories: c ? [...rest, { id, writes, penalty: 0, ...old, ...c }] : rest });
  };
  return (
    <Dialog
      title={project ? "Project settings" : "New project"}
      onClose={onClose}
      width={640}
      note={busy}
      actions={
        <>
          <Button onClick={onClose}>{failed.length ? "Close" : "Cancel"}</Button>
          <Button kind="solid" disabled={!ready || busy !== ""} onClick={() => void save()}>
            {project ? "Save" : "Create project"}
          </Button>
        </>
      }
    >
      <div className="grid gap-5">
        {failed.map((f) => (
          <Problem key={f.name} error={{ ...f.error, message: `${f.name}: ${f.error.message}` }} />
        ))}
        <section aria-label="Files">
          {files.length > 0 && (
            <ul className="mb-2 border-rule border-t">
              {files.map((f) => (
                <li key={f.path} className="flex items-start gap-3 border-rule border-b py-1.5">
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{f.name}</span>
                    <span className="block text-12 text-ink-2">
                      {f.problem
                        ? `${f.problem.message} ${f.problem.hint ?? ""}`
                        : [
                            formatName[f.format ?? ""],
                            size(f.size),
                            f.src && f.tgt && `${languageName(f.src)} to ${languageName(f.tgt)}`,
                          ]
                            .filter(Boolean)
                            .join(", ")}
                    </span>
                  </span>
                  <IconButton
                    label={`Leave out ${f.name}`}
                    onClick={() => setFiles(files.filter((x) => x !== f))}
                  >
                    <Cross />
                  </IconButton>
                </li>
              ))}
            </ul>
          )}
          <Button
            onClick={async () => {
              const list = await ipc.pickOpen("documents").catch((e) => {
                setError(asError(e));
                return [];
              });
              if (list.length) await add(list);
            }}
          >
            {files.length || project ? "Add files…" : "Choose files…"}
          </Button>
          {!files.length && !project && (
            <span className="ml-3 text-12 text-ink-3">or drop them on the window</span>
          )}
        </section>
        <div className="grid grid-cols-2 gap-x-3 gap-y-4">
          <Field label="Source language">
            {(id) => (
              <LanguagePicker
                id={id}
                value={d.src}
                disabled={Boolean(project)}
                onChange={(src) => set({ src })}
              />
            )}
          </Field>
          <Field
            label="Target language"
            hint={!project && d.src !== "" && d.src === d.tgt ? "Choose two different languages." : undefined}
          >
            {(id) => (
              <LanguagePicker
                id={id}
                value={d.tgt}
                disabled={Boolean(project)}
                onChange={(tgt) => set({ tgt })}
              />
            )}
          </Field>
          <Field label="Name" className="col-span-2">
            {(id) => (
              <input
                id={id}
                className="control"
                value={d.name}
                onChange={(e) => set({ name: e.target.value })}
              />
            )}
          </Field>
          <Field label="Client">
            {(id) => (
              <input
                id={id}
                className="control"
                value={d.client}
                onChange={(e) => set({ client: e.target.value })}
              />
            )}
          </Field>
          <Field label="Due">
            {(id) => (
              <input
                id={id}
                type="date"
                className="control"
                value={d.due === null ? "" : new Date(d.due).toLocaleDateString("en-CA")}
                onChange={(e) => {
                  const [y, m, day] = e.target.value.split("-").map(Number);
                  set({ due: y && m && day ? new Date(y, m - 1, day, 18).getTime() : null });
                }}
              />
            )}
          </Field>
        </div>
        {d.src && d.tgt && (
          <div className="grid gap-5">
            <fieldset>
              <legend className="mb-1.5 text-12 font-medium text-ink-2">Memories</legend>
              {offeredMemories.map((m) => {
                const used = d.memories.find((u) => u.id === m.id);
                return (
                  <div key={m.id} className="flex min-h-8 items-center gap-3">
                    <span className="min-w-0 flex-1">
                      <Check checked={Boolean(used)} onChange={(on) => memory(m.id, on ? {} : null)}>
                        {m.name} <span className="num text-12 text-ink-3">{plural(m.entries, "unit")}</span>
                      </Check>
                    </span>
                    {used && (
                      <>
                        <Select
                          label={`Use of ${m.name}`}
                          className="w-40"
                          value={used.writes ? "write" : "read"}
                          options={[
                            { value: "write", label: "Read and write" },
                            { value: "read", label: "Read only" },
                          ]}
                          onChange={(v) => memory(m.id, { writes: v === "write" })}
                        />
                        <Select
                          label={`Penalty for ${m.name}`}
                          className="w-32"
                          value={used.penalty}
                          options={[0, 1, 2, 5, 10, 15, 20].map((p) => ({
                            value: p,
                            label: p ? `Minus ${p} %` : "No penalty",
                          }))}
                          onChange={(penalty) => memory(m.id, { penalty })}
                        />
                      </>
                    )}
                  </div>
                );
              })}
              {!offeredMemories.length && (
                <p className="text-ink-2">
                  {project
                    ? "There is no memory for these languages. Make one under Memory."
                    : `A new memory, ${shortName(d.src)} to ${shortName(d.tgt)}, will be made.`}
                </p>
              )}
            </fieldset>
            {offeredBases.length > 0 && (
              <fieldset>
                <legend className="mb-1.5 text-12 font-medium text-ink-2">Term bases</legend>
                {offeredBases.map((b) => (
                  <div key={b.id} className="min-h-7">
                    <Check
                      checked={d.termbases.includes(b.id)}
                      onChange={(on) => {
                        setTouched(true);
                        set({
                          termbases: on ? [...d.termbases, b.id] : d.termbases.filter((x) => x !== b.id),
                        });
                      }}
                    >
                      {b.name}{" "}
                      <span className="num text-12 text-ink-3">{plural(b.concepts, "entry", "entries")}</span>
                    </Check>
                  </div>
                ))}
              </fieldset>
            )}
            {(mtOn || d.mt) && (
              <div>
                <Check checked={d.mt} onChange={(mt) => set({ mt })}>
                  Allow machine translation in this project
                </Check>
                <p className="mt-0.5 ml-6 text-12 text-ink-2">
                  Segments you ask for are sent to the service you chose in Settings. Check your agreement
                  with the client first: many do not allow it.
                </p>
              </div>
            )}
          </div>
        )}
        {error && (
          <div className="grid gap-2">
            <Problem error={error} />
          </div>
        )}
      </div>
    </Dialog>
  );
}
