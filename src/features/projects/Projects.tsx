// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { IconDots, IconPlus } from "@tabler/icons-react";
import { PageHead, Spread } from "@/components/Spread";
import { Bar, Button, cx, IconButton, Loading, Menu, Problem } from "@/components/ui";
import { openProject } from "@/features/shell/commands";
import { openFile } from "@/features/translate/session";
import { arrive, fileActions } from "@/features/versions/actions";
import { date, due, formatName, n, plural } from "@/lib/format";
import { type FileInfo, ipc, type Project } from "@/lib/ipc";
import { languageName, shortName } from "@/lib/languages";
import {
  asError,
  attempt,
  client,
  refresh,
  say,
  setUi,
  show,
  useMemories,
  useProjects,
  useStore,
  useTermbases,
  worked,
} from "@/lib/store";
import { First } from "./First";

const sum = (p: Project, f: (x: FileInfo) => number) => p.files.reduce((a, x) => a + f(x), 0);

export function Projects() {
  const { data, error, refetch } = useProjects();
  const chosen = useStore((s) => s.ui.project);
  if (error)
    return <Problem className="m-auto max-w-xl" error={asError(error)} onRetry={() => void refetch()} />;
  if (!data) return <Loading />;
  if (!data.length) return <First />;
  const project = data.find((p) => p.id === chosen) ?? data[0];
  const [active, old] = [data.filter((p) => !p.archived), data.filter((p) => p.archived)];
  return (
    <Spread
      label="Projects"
      list={
        <>
          <PageHead>
            <h1 className="flex-1 font-semibold">Projects</h1>
            <Button onClick={() => show({ type: "project" })}>
              <IconPlus size={14} stroke={1.6} />
              New
            </Button>
          </PageHead>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {active.map((p) => (
              <Entry key={p.id} p={p} on={p.id === project?.id} />
            ))}
            {old.length > 0 && (
              <h2 className="guide border-rule border-b px-4 pt-5 pb-1.5 text-ink-3">Archived</h2>
            )}
            {old.map((p) => (
              <Entry key={p.id} p={p} on={p.id === project?.id} />
            ))}
          </div>
        </>
      }
    >
      {project && <Detail key={project.id} p={project} />}
    </Spread>
  );
}

function Entry({ p, on }: { p: Project; on: boolean }) {
  const words = sum(p, (f) => f.words);
  const done = sum(p, (f) => f.confirmedWords);
  const late = p.due !== null && !p.archived && p.due < Date.now() && done < words;
  return (
    <button
      type="button"
      aria-current={on || undefined}
      className={cx(
        "grid w-full gap-1 border-rule border-b px-4 py-2.5 text-left",
        on ? "bg-hover shadow-[inset_3px_0_0_var(--vermilion)]" : "hover:bg-hover",
      )}
      onClick={() => setUi({ project: p.id })}
      onDoubleClick={() => openProject(p.id)}
    >
      <span className="flex items-baseline justify-between gap-3">
        <span className={cx("truncate text-14 font-semibold", p.archived && "text-ink-2")}>{p.name}</span>
        <span className="num shrink-0 text-12 text-ink-2">
          {words ? Math.floor((100 * done) / words) : 0} %
        </span>
      </span>
      <span className="flex justify-between gap-3 text-12 text-ink-2">
        <span className="truncate">
          {shortName(p.src)} to {shortName(p.tgt)}
          {p.client && `, ${p.client}`}
        </span>
        {p.due !== null && !p.archived && (
          <span className={cx("shrink-0", late && "font-semibold text-ink")}>{due(p.due)}</span>
        )}
      </span>
    </button>
  );
}

function Detail({ p }: { p: Project }) {
  const memories = useMemories().data ?? [];
  const bases = useTermbases().data ?? [];
  const words = sum(p, (f) => f.words);
  const [done, drafts] = [sum(p, (f) => f.confirmed), sum(p, (f) => f.drafts)];
  const open = async (file: number) => {
    setUi({ place: "translate", project: p.id });
    await openFile(p.id, file);
  };
  const archive = async (on: boolean) => {
    if (!(await worked(ipc.archiveProject(p.id, on)))) return;
    await refresh("projects");
    say(on ? `“${p.name}” is archived. Everything in it stays readable.` : `“${p.name}” is active again.`);
  };
  const remove = () =>
    show({
      type: "confirm",
      title: `Delete “${p.name}”?`,
      body: `The ${plural(p.files.length, "file")} and their translations are removed from Twinphrase. Your original documents, memories and term bases are not touched. This cannot be undone.`,
      action: "Delete project",
      run: async () => {
        if (!(await worked(ipc.deleteProject(p.id)))) return;
        setUi({ project: null });
        await refresh("projects", "memories", "termbases");
        say(`Deleted “${p.name}”.`);
      },
    });
  return (
    <>
      <PageHead>
        <span className="flex-1" />
        <Button
          kind="quiet"
          onClick={() => show({ type: "count", project: p.id })}
          disabled={!p.files.length}
        >
          Word count and quote
        </Button>
        <Button
          kind="quiet"
          onClick={() => show({ type: "export", project: p.id })}
          disabled={!p.files.length}
        >
          Export
        </Button>
        <Menu
          trigger={
            <IconButton label="More">
              <IconDots size={16} />
            </IconButton>
          }
          actions={[
            { label: "Project settings…", run: () => show({ type: "project", id: p.id }) },
            {
              label: "Save confirmed segments as TMX…",
              off: !done,
              run: async () => {
                const path = await attempt(ipc.pickSave("tmx", `${p.name}.tmx`));
                if (!path) return;
                const c = await attempt(ipc.exportProjectTmx(p.id, path));
                if (c !== undefined)
                  say(`Saved ${plural(c, "unit")}.`, {
                    action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
                  });
              },
            },
            {
              label: p.archived ? "Make active again" : "Archive",
              run: () => void archive(!p.archived),
              apart: true,
            },
            { label: "Delete…", run: remove },
          ]}
        />
      </PageHead>
      <div className="min-h-0 flex-1 overflow-y-auto px-10 py-7">
        <h2 className="text-22 font-semibold leading-tight">{p.name}</h2>
        <p className="mt-1 text-ink-2">
          {languageName(p.src)} to {languageName(p.tgt)}
          {p.client && `, for ${p.client}`}
          {p.due !== null && `. ${due(p.due)}.`}
        </p>
        <div className="mt-6 flex items-center gap-4">
          <Button
            kind="solid"
            className="h-8! px-3.5!"
            disabled={!p.files.length}
            onClick={() => openProject(p.id)}
          >
            {done ? "Continue translating" : "Start translating"}
          </Button>
          <Bar done={done} draft={drafts} total={sum(p, (f) => f.segments)} className="h-2! w-48" />
          <span className="num text-ink-2">{plural(words, "word")}</span>
        </div>

        <table className="mt-8 w-full max-w-3xl border-collapse">
          <thead>
            <tr className="guide border-ink border-b text-left text-ink-2 *:py-1.5">
              <th>File</th>
              <th className="w-28 text-right">Words</th>
              <th className="w-40 pl-8">Progress</th>
              <th className="w-9">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {p.files.map((f) => (
              <tr key={f.id} className="group border-rule border-b *:py-2 hover:bg-hover">
                <td className="min-w-0">
                  <button
                    type="button"
                    className="text-left font-medium hover:underline"
                    onClick={() => void open(f.id)}
                  >
                    {f.name}
                  </button>
                  <span className="ml-2 text-12 text-ink-3">
                    {formatName[f.format] ?? f.format}
                    {f.updated && `, updated ${date(f.added)}`}
                  </span>
                  {f.warnings.map((w) => (
                    <p key={w} className="text-12 text-ink-2">
                      {w}
                    </p>
                  ))}
                </td>
                <td className="num text-right align-top">{n(f.words)}</td>
                <td className="pl-8 align-top">
                  <span className="flex h-5 items-center gap-2">
                    <Bar done={f.confirmed} draft={f.drafts} total={f.segments} className="flex-1" />
                    <span className="num w-9 text-right text-12 text-ink-2">
                      {f.words ? Math.floor((100 * f.confirmedWords) / f.words) : 0} %
                    </span>
                  </span>
                </td>
                <td className="text-right align-top">
                  <Menu
                    trigger={
                      <IconButton label={`More for ${f.name}`} className="h-5!">
                        <IconDots size={15} />
                      </IconButton>
                    }
                    actions={[
                      { label: "Open", run: () => void open(f.id) },
                      ...fileActions(f),
                      { label: "Export…", run: () => show({ type: "export", project: p.id, file: f.id }) },
                      {
                        label: "Remove from project…",
                        apart: true,
                        run: () =>
                          show({
                            type: "confirm",
                            title: `Remove “${f.name}”?`,
                            body: "Its translation is removed from this project. What you confirmed stays in your memory, and the original document is not touched. This cannot be undone.",
                            action: "Remove file",
                            run: async () => {
                              if (!(await worked(ipc.removeFile(f.id)))) return;
                              client.removeQueries({ queryKey: ["preview", f.id] });
                              await refresh("projects");
                              say(`Removed “${f.name}”.`);
                            },
                          }),
                      },
                    ]}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {!p.files.length && <p className="py-3 text-ink-2">No files yet.</p>}
        <Button
          kind="quiet"
          className="-ml-2.5 mt-2"
          onClick={async () => {
            const paths = await attempt(ipc.pickOpen("documents"));
            if (paths?.length) arrive(paths, p.id, true);
          }}
        >
          <IconPlus size={14} stroke={1.6} />
          Add files
        </Button>

        <dl className="mt-8 grid max-w-3xl grid-cols-[8rem_1fr] gap-x-4 gap-y-2">
          <dt className="text-ink-3">Memories</dt>
          <dd>
            {p.memories
              .map(
                (m) => `${memories.find((x) => x.id === m.id)?.name ?? ""}${m.writes ? "" : " (read only)"}`,
              )
              .join(", ") || "None"}
          </dd>
          <dt className="text-ink-3">Term bases</dt>
          <dd>{p.termbases.map((b) => bases.find((x) => x.id === b)?.name).join(", ") || "None"}</dd>
          <dt className="text-ink-3">Machine translation</dt>
          <dd>{p.mt ? "Allowed by you" : "Not allowed"}</dd>
        </dl>
      </div>
    </>
  );
}
