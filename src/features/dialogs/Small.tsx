// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useMemo, useState } from "react";
import { Button, Check, cx, Dialog, Field, Problem, Select } from "@/components/ui";
import { commands } from "@/features/shell/commands";
import { TermFields, useTermForm } from "@/features/terms/TermForm";
import { focusEditor } from "@/features/translate/Editor";
import { activate, comment, flush, reload, split, useSession } from "@/features/translate/session";
import { plural } from "@/lib/format";
import { type AppError, type Filled, type FillOptions, ipc, job, type Termbase } from "@/lib/ipc";
import { dirOf } from "@/lib/languages";
import { plain } from "@/lib/seg";
import {
  asError,
  attempt,
  refresh,
  say,
  track,
  useMemories,
  useProject,
  useSettings,
  useTermbases,
} from "@/lib/store";

type Close = { onClose: () => void };
const refocus = () => setTimeout(focusEditor, 60);

export function Confirm({
  title,
  body,
  action,
  run,
  onClose,
}: Close & { title: string; body: string; action: string; run: () => void }) {
  return (
    <Dialog
      title={title}
      careful
      onClose={onClose}
      width={440}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            kind="solid"
            onClick={() => {
              onClose();
              run();
            }}
          >
            {action}
          </Button>
        </>
      }
    >
      <p className="text-ink-2">{body}</p>
    </Dialog>
  );
}

export function Shortcuts({ onClose }: Close) {
  const more = [
    { group: "Segment", label: "Insert match 1 to 9", keys: "Ctrl+1 … 9" },
    { group: "Segment", label: "Line break", keys: "Shift+Enter" },
    { group: "Segment", label: "Spelling and more for the word at the cursor", keys: "Ctrl+." },
    { group: "Segment", label: "Undo and redo typing", keys: "Ctrl+Z, Ctrl+Y" },
  ];
  const groups = ["Segment", "File", "Go to", "App"].map(
    (g) => [g, [...commands, ...more].filter((c) => c.group === g && c.keys)] as const,
  );
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose} width={760}>
      <div className="columns-2 gap-10">
        {groups.map(([g, list]) => (
          <section key={g} className="mb-5 break-inside-avoid-column">
            <h3 className="guide mb-1 border-rule border-b pb-1 text-ink-2">{g}</h3>
            {list.map((c) => (
              <p key={c.label} className="flex break-inside-avoid justify-between gap-4 py-1">
                {c.label.replace("…", "")}
                <span className="kbd self-start">{c.keys}</span>
              </p>
            ))}
          </section>
        ))}
      </div>
    </Dialog>
  );
}

export function Goto({ onClose }: Close) {
  const list = useSession((s) => s.list);
  const [v, setV] = useState("");
  const at = list[Number(v) - 1];
  return (
    <Dialog
      title="Go to segment"
      onClose={onClose}
      width={320}
      actions={
        <Button kind="solid" type="submit" form="goto" disabled={!at}>
          Go
        </Button>
      }
    >
      <form
        id="goto"
        onSubmit={(e) => {
          e.preventDefault();
          if (at) void activate(at.id);
          onClose();
          refocus();
        }}
      >
        <Field label={`Number, 1 to ${list.length}`}>
          {(id) => (
            <input
              id={id}
              inputMode="numeric"
              className="control num"
              value={v}
              onChange={(e) => setV(e.target.value.replace(/\D/g, ""))}
            />
          )}
        </Field>
      </form>
    </Dialog>
  );
}

export function Comment({ segment, onClose }: Close & { segment: number }) {
  const s = useSession((x) => x.list.find((y) => y.id === segment));
  const [text, setText] = useState(s?.comment ?? "");
  const save = (t: string) => {
    void comment(segment, t);
    onClose();
    refocus();
  };
  return (
    <Dialog
      title="Comment"
      onClose={onClose}
      width={440}
      actions={
        <>
          {s?.comment && (
            <Button kind="quiet" className="mr-auto" onClick={() => save("")}>
              Delete comment
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" onClick={() => save(text)}>
            Save
          </Button>
        </>
      }
    >
      <textarea
        aria-label="Comment"
        placeholder="A question for the client, or a note to yourself"
        className="control h-28! w-full resize-y py-1.5"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => e.ctrlKey && e.key === "Enter" && save(text)}
      />
      <p className="mt-1 text-12 text-ink-3">
        Comments stay in Twinphrase and are not written into the exported file.
      </p>
    </Dialog>
  );
}

/** A mark that moves between the words shows where the second segment will begin. */
export function Split({ segment, at, onClose }: Close & { segment: number; at?: number }) {
  const s = useSession((x) => x.list.find((y) => y.id === segment));
  const project = useProject();
  const text = plain(s?.source ?? []);
  const cuts = useMemo(() => {
    const words = new Intl.Segmenter(project?.src, { granularity: "word" }).segment(text);
    return [...words].filter((w) => w.isWordLike && w.index > 0).map((w) => w.index);
  }, [text, project?.src]);
  const near = (n: number) =>
    cuts.reduce((b, c, i) => (Math.abs(c - n) < Math.abs((cuts[b] ?? 0) - n) ? i : b), 0);
  const [i, setI] = useState(() => near(at || text.length / 2));
  const cut = cuts[i] ?? 0;
  const move = (n: number) => setI(Math.min(cuts.length - 1, Math.max(0, n)));
  const go = () => {
    void split(segment, cut);
    onClose();
    refocus();
  };
  if (!s || !project) return null;
  return (
    <Dialog
      title="Split segment"
      onClose={onClose}
      width={600}
      note="The translation stays with the first part."
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" disabled={!cuts.length} onClick={go}>
            Split here
          </Button>
        </>
      }
    >
      {cuts.length ? (
        <>
          <p className="mb-3 text-ink-2">
            Move the mark with the arrow keys, or click the word that should begin the second part.
          </p>
          <div
            role="slider"
            aria-label="Where to split"
            aria-valuemin={0}
            aria-valuemax={cuts.length - 1}
            aria-valuenow={i}
            aria-valuetext={text.slice(cut, cut + 30)}
            tabIndex={0}
            lang={project.src}
            dir={dirOf(project.src)}
            className="text cursor-pointer select-none rounded-m border border-rule p-3 text-15 leading-loose"
            onKeyDown={(e) => {
              const back = dirOf(project.src) === "rtl" ? "ArrowRight" : "ArrowLeft";
              const on = dirOf(project.src) === "rtl" ? "ArrowLeft" : "ArrowRight";
              if (e.key === back) move(i - 1);
              else if (e.key === on) move(i + 1);
              else if (e.key === "Home") move(0);
              else if (e.key === "End") move(cuts.length - 1);
              else if (e.key === "Enter") go();
              else return;
              e.preventDefault();
            }}
          >
            {[0, ...cuts].map((c, k) => (
              // biome-ignore lint/a11y/noStaticElementInteractions: the slider around it has the keys
              // biome-ignore lint/a11y/useKeyWithClickEvents: as above
              <span key={c} className={cx(c >= cut && "font-semibold")} onClick={() => k > 0 && setI(k - 1)}>
                {c === cut && (
                  <span
                    aria-hidden="true"
                    className="mx-0.5 inline-block h-[1.2em] w-0.5 bg-vermilion align-middle"
                  />
                )}
                {text.slice(c, cuts[k] ?? text.length)}
              </span>
            ))}
          </div>
        </>
      ) : (
        <p>A segment of one word cannot be split.</p>
      )}
    </Dialog>
  );
}

export function AddTerm(p: Close & { source: string; target: string }) {
  const bases = useTermbases().data;
  // Without the list it would look as if the project had no term base.
  return bases ? <TermDialog {...p} bases={bases} /> : null;
}
function TermDialog({
  source,
  target,
  onClose,
  bases,
}: Close & { source: string; target: string; bases: Termbase[] }) {
  const project = useProject();
  const mine = bases.filter((b) => project?.termbases.includes(b.id));
  const [chosen, setInto] = useState<number>();
  const into = chosen ?? mine[0]?.id ?? 0;
  const base = bases.find((b) => b.id === into);
  // Without a term base the project gets one of its own.
  const shape =
    base ??
    (project && {
      id: 0,
      name: `${project.client || project.name} terms`,
      src: project.src,
      tgt: project.tgt,
      concepts: 0,
      projects: 0,
      sample: false,
    });
  const f = useTermForm(shape, undefined, { source, target });
  const [error, setError] = useState<AppError | null>(null);
  if (!project || !shape) return null;
  const save = async () => {
    try {
      let id = shape.id;
      if (!id) {
        id = await ipc.createTermbase(shape.name, shape.src, shape.tgt);
        await ipc.updateProject(project.id, { ...project, termbases: [...project.termbases, id] });
      }
      const strip = (l: typeof f.from) => l.map(({ key: _, ...t }) => t);
      await ipc.saveConcept(id, {
        id: 0,
        terms: [...strip(f.from), ...strip(f.to)],
        definition: f.definition,
        domain: f.domain,
        note: f.note,
      });
      await refresh("termbases", "concepts", "projects");
      say(`Added “${f.from[0]?.text.trim()}” to ${shape.name}.`);
      onClose();
      const { active, text } = useSession.getState();
      if (active !== null) {
        const live = await attempt(ipc.live(active, text));
        if (live) useSession.setState({ live });
      }
      refocus();
    } catch (e) {
      setError(asError(e));
    }
  };
  return (
    <Dialog
      title="Add a term"
      onClose={onClose}
      width={520}
      note={
        mine.length > 1
          ? undefined
          : base
            ? `Goes into “${shape.name}”.`
            : `Makes the term base “${shape.name}”.`
      }
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" type="submit" form="term">
            Add term
          </Button>
        </>
      }
    >
      <form
        id="term"
        className="grid gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {mine.length > 1 && (
          <Field label="Term base">
            {(id) => (
              <Select
                id={id}
                label="Term base"
                value={into}
                options={mine.map((b) => ({ value: b.id, label: b.name }))}
                onChange={setInto}
              />
            )}
          </Field>
        )}
        <TermFields f={f} />
        {error && <Problem error={error} />}
      </form>
    </Dialog>
  );
}

const LEVELS = [100, 95, 85, 75, 70, 60];
export function Fill({ onClose }: Close) {
  const project = useProject();
  const file = useSession((s) => s.file);
  const { mtOn } = useSettings();
  const memories = useMemories().data ?? [];
  const [all, setAll] = useState(false);
  const [o, setO] = useState<FillOptions>({
    least: 75,
    confirmExact: false,
    replaceDrafts: false,
    mt: false,
  });
  const set = (c: Partial<FillOptions>) => setO({ ...o, ...c });
  useEffect(() => void flush(), []);
  if (!project) return null;
  const used = memories.filter((m) => project.memories.some((u) => u.id === m.id));
  const run = async () => {
    onClose();
    const r = await track("Filling segments", (tell) =>
      job<Filled>("fill", { project: project.id, file: all ? null : file, options: o }, tell),
    );
    await reload();
    if (!r) return;
    say(
      r.fromMemory + r.fromMt
        ? `Filled ${plural(r.fromMemory, "segment")} from memory${r.fromMt ? ` and ${r.fromMt} by machine translation` : ""}. ${r.left ? `${plural(r.left, "segment")} left.` : ""}`
        : "Your memories had nothing for the empty segments.",
    );
  };
  return (
    <Dialog
      title="Fill from memories"
      onClose={onClose}
      width={460}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" onClick={() => void run()}>
            Fill
          </Button>
        </>
      }
    >
      <div className="grid gap-4">
        <p className="text-ink-2">
          {used.length
            ? `Looks for every segment without a translation in ${used.map((m) => m.name).join(", ")}.`
            : "This project uses no memory. Choose one in the project settings."}
        </p>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Where">
            {(id) => (
              <Select
                id={id}
                label="Where"
                value={all ? "all" : "file"}
                options={[
                  { value: "file", label: "This file" },
                  { value: "all", label: "Every file of the project" },
                ]}
                onChange={(v) => setAll(v === "all")}
              />
            )}
          </Field>
          <Field label="Matches from">
            {(id) => (
              <Select
                id={id}
                label="Matches from"
                value={o.least}
                options={LEVELS.map((l) => ({ value: l, label: `${l} %` }))}
                onChange={(least) => set({ least })}
              />
            )}
          </Field>
        </div>
        <div className="grid gap-1.5">
          <Check checked={o.confirmExact} onChange={(confirmExact) => set({ confirmExact })}>
            Confirm exact matches
          </Check>
          <Check checked={o.replaceDrafts} onChange={(replaceDrafts) => set({ replaceDrafts })}>
            Also replace drafts
          </Check>
          {mtOn && (
            <Check checked={o.mt} disabled={!project.mt} onChange={(mt) => set({ mt })}>
              Machine translate what is left
              <span className="block text-12 text-ink-2">
                {project.mt
                  ? "Sends those segments to the service you chose. They are marked MT."
                  : "Not allowed in this project. You can change that in the project settings."}
              </span>
            </Check>
          )}
        </div>
        <p className="text-12 text-ink-3">You can undo this in one step.</p>
      </div>
    </Dialog>
  );
}
