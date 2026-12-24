// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useState } from "react";
import { Button, cx } from "@/components/ui";
import { date } from "@/lib/format";
import { type Issue, ipc, type Link, type Match, type Piece, type Segment, type Was } from "@/lib/ipc";
import { dirOf } from "@/lib/languages";
import { plain, tidy } from "@/lib/seg";
import { attempt, show, useProject, useSettings, useStore } from "@/lib/store";
import { editor, focusEditor } from "./Editor";
import { insertMatch, replaceText, useActive, useSession } from "./session";
import { Text } from "./Text";

const NONE: never[] = [];

/** Everything known about the active segment: matches, terms, problems, and where it stands. */
export function Matches() {
  const s = useActive();
  const project = useProject();
  const matches = useSession((x) => x.matches);
  const live = useSession((x) => x.live);
  const was = useSession((x) => (s ? x.was[s.id] : undefined));
  const unit = useSession((x) => (s ? x.units.get(s.unit) : undefined));
  if (!s || !project)
    return <p className="m-auto p-8 text-ink-3">Choose a segment to see what is known about it.</p>;
  const terms = distinct(live?.links ?? []);
  const length = plain(useSession.getState().text).length;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      {(live?.issues ?? NONE).length > 0 && <Issues issues={live?.issues ?? NONE} segment={s} />}
      {was && <Before was={was} src={project.src} tgt={project.tgt} />}
      {matches && matches.length === 0 && (
        <p className="border-rule border-b px-4 py-3 text-ink-3">
          {project.memories.length ? "No match in your memories." : "This project uses no memory."}{" "}
          {!project.memories.length && (
            <button
              type="button"
              className="text-ink underline"
              onClick={() => show({ type: "project", id: project.id })}
            >
              Choose one
            </button>
          )}
        </p>
      )}
      <ol>
        {matches?.map((m, i) => (
          <MatchEntry key={m.entry} m={m} at={i} locked={s.locked} src={project.src} tgt={project.tgt} />
        ))}
      </ol>
      <Machine segment={s} />
      {terms.length > 0 && (
        <section aria-label="Terms">
          <h2 className="guide border-rule border-b px-4 pt-4 pb-1.5 text-ink-2">Terms</h2>
          {terms.map((t) => (
            <Entry
              key={`${t.concept} ${t.source}`}
              link={t}
              source={plain(s.source)}
              src={project.src}
              tgt={project.tgt}
            />
          ))}
        </section>
      )}
      <section aria-label="About this segment" className="grid gap-1 px-4 py-4 text-12 text-ink-2">
        {unit?.key && (
          <p className="break-words">
            <span className="text-ink-3">Place in the file: </span>
            <span className="select-text">{unit.key}</span>
          </p>
        )}
        {unit?.note && (
          <p className="select-text whitespace-pre-wrap break-words border-edge border-l-2 pl-2 text-13 text-ink">
            {unit.note}
          </p>
        )}
        {unit?.maxLen != null && (
          <p className={cx("num", length > unit.maxLen && "font-semibold text-ink")}>
            {length} of {unit.maxLen} characters
          </p>
        )}
        {s.comment && (
          <button
            type="button"
            className="whitespace-pre-wrap text-left text-13 text-ink"
            onClick={() => show({ type: "comment", segment: s.id })}
          >
            {s.comment}
          </button>
        )}
      </section>
    </div>
  );
}

function distinct(links: Link[]) {
  const seen = new Set<number>();
  return links.filter(
    (l) => l.kind === "term" && l.concept !== null && !seen.has(l.concept) && seen.add(l.concept),
  );
}

function MatchEntry({
  m,
  at,
  locked,
  src,
  tgt,
}: {
  m: Match;
  at: number;
  locked: boolean;
  src: string;
  tgt: string;
}) {
  return (
    <li className="group grid grid-cols-[56px_1fr] border-rule border-b py-2.5 pr-3 hover:bg-hover">
      <div className="grid content-start justify-items-center gap-1 pl-1">
        <span
          className={cx("guide num text-18 leading-6", m.score >= 100 ? "text-vermilion" : "text-ink")}
          title={m.score > 100 ? "The same sentence in the same place" : `${m.score} % the same`}
        >
          {m.score}
        </span>
        {at < 9 && !locked && <span className="kbd">Ctrl+{at + 1}</span>}
      </div>
      <button
        type="button"
        disabled={locked}
        className="grid min-w-0 gap-1 text-left"
        onClick={() => {
          insertMatch(m);
          requestAnimationFrame(focusEditor);
        }}
      >
        <span className="sr-only">
          Insert match {at + 1}, {m.score} %.
        </span>
        <p className="text text-ink-2" lang={src} dir={dirOf(src)}>
          {m.diff.length ? (
            m.diff.map((d, i) =>
              d.kind === "=" ? (
                d.text
              ) : d.kind === "-" ? (
                <del key={i} title="Only in the memory" className="mr-1 text-ink-3 decoration-1">
                  {d.text}
                </del>
              ) : (
                <ins
                  key={i}
                  title="Only in this segment"
                  className="font-semibold text-ink decoration-1 underline-offset-2"
                >
                  {d.text}
                </ins>
              ),
            )
          ) : (
            <Text seg={m.source} tags={[]} />
          )}
        </p>
        <p className="text text-14" lang={tgt} dir={dirOf(tgt)}>
          <Text seg={m.target} tags={[]} />
        </p>
        <p className="truncate text-12 text-ink-3">
          {[m.memory, m.by !== m.memory && m.by, date(m.changed)].filter(Boolean).join(", ")}
          {m.numbers && ". Numbers adjusted."}
        </p>
      </button>
    </li>
  );
}

/** The same place in the version before, when the client changed it. */
function Before({ was, src, tgt }: { was: Was; src: string; tgt: string }) {
  if (was.kind !== "changed") {
    return (
      <p className="border-rule border-b px-4 py-2.5 text-ink-2">
        {was.kind === "new"
          ? "New in this version."
          : was.kind === "moved"
            ? "The client moved this. The text is the same."
            : "The text is the same, but the client changed its formatting. Look at the tags."}
      </p>
    );
  }
  return (
    <section aria-label="Changed by the client" className="grid gap-1 border-rule border-b px-4 py-3">
      <h2 className="guide text-ink-2">Changed by the client</h2>
      <Diff diff={was.diff} lang={src} />
      <p className="text text-14" lang={tgt} dir={dirOf(tgt)}>
        <Text seg={was.target} tags={[]} />
      </p>
      <p className="text-12 text-ink-3">Your translation of the version before</p>
    </section>
  );
}
function Diff({ diff, lang }: { diff: Piece[]; lang: string }) {
  return (
    <p className="text text-ink-2" lang={lang} dir={dirOf(lang)}>
      {diff.map((d, i) =>
        d.kind === "=" ? (
          d.text
        ) : d.kind === "-" ? (
          <del key={i} title="Only before" className="mr-1 text-ink-3 decoration-1">
            {d.text}
          </del>
        ) : (
          <ins key={i} title="Only now" className="font-semibold text-ink decoration-1 underline-offset-2">
            {d.text}
          </ins>
        ),
      )}
    </p>
  );
}

/** One term, set the way a dictionary sets it. */
function Entry({ link: l, source, src, tgt }: { link: Link; source: string; src: string; tgt: string }) {
  return (
    <div className="border-rule border-b px-4 py-2">
      <p>
        <b lang={src} className="font-semibold">
          {l.source ? source.slice(...l.source) : l.offer[0]}
        </b>
        {l.domain && <i className="ml-1.5 text-12 text-ink-3">{l.domain}</i>}
        {l.state === "missing" && <span className="ml-1.5 text-12 text-ink-2">not in the translation</span>}
        {l.state === "forbidden" && <span className="ml-1.5 text-12 text-ink">forbidden word used</span>}
      </p>
      <p lang={tgt} dir={dirOf(tgt)} className="flex flex-wrap gap-x-1">
        {l.offer.map((o, i) => (
          <button
            key={o}
            type="button"
            title="Insert"
            className="rounded-s px-1 -ml-1 text-14 hover:bg-press"
            onClick={() => {
              const v = editor.view;
              if (!v) return;
              // A forbidden word is replaced by the right one.
              const wrong = l.state === "forbidden" && l.target;
              if (wrong) replaceWord(wrong, o);
              else v.dispatch(v.state.tr.insertText(o).scrollIntoView());
              focusEditor();
            }}
          >
            {o}
            {i < l.offer.length - 1 ? "," : ""}
          </button>
        ))}
      </p>
      {l.definition && <p className="text-12 text-ink-2">{l.definition}</p>}
      {l.note && <p className="text-12 text-ink-3">{l.note}</p>}
    </div>
  );
}
function replaceWord([from, to]: [number, number], word: string) {
  let at = 0;
  const out = useSession.getState().text.map((i) => {
    if (typeof i !== "string") return i;
    const [a, b] = [Math.max(from - at, 0), Math.min(to - at, i.length)];
    const here = from >= at && from < at + i.length;
    at += i.length;
    return a < b ? i.slice(0, a) + (here ? word : "") + i.slice(b) : i;
  });
  replaceText(tidy(out));
}

function Issues({ issues, segment }: { issues: Issue[]; segment: Segment }) {
  return (
    <ul aria-label="Problems" className="border-rule border-b bg-hover py-1.5">
      {issues.map((i) => (
        <li key={i.message} className="group flex items-start gap-2 px-4 py-1">
          <span
            aria-hidden="true"
            className="guide mt-0.5 grid size-4 shrink-0 place-items-center rounded-full bg-ink text-11 text-page"
          >
            !
          </span>
          <span className="min-w-0 flex-1">{i.message}</span>
          <button
            type="button"
            className="text-12 text-ink-3 opacity-0 hover:text-ink focus-visible:opacity-100 group-hover:opacity-100"
            onClick={async () => {
              await attempt(ipc.ignoreIssue(segment.id, i.message, true));
              useSession.setState((s) => ({
                live: s.live && { ...s.live, issues: s.live.issues.filter((x) => x !== i) },
              }));
            }}
          >
            Ignore
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Machine translation is asked for one segment at a time, and only where it is allowed. */
export async function machine() {
  const id = useSession.getState().active;
  if (id === null) return;
  const { open } = useStore.getState();
  if (open) return;
  const seg = await attempt(ipc.mtSuggest(id));
  if (seg && useSession.getState().active === id) replaceText(seg, "mt");
}
function Machine({ segment: s }: { segment: Segment }) {
  const { mtOn } = useSettings();
  const project = useProject();
  const [busy, setBusy] = useState(false);
  if (!mtOn || s.locked) return null;
  return (
    <div className="flex items-center gap-3 border-rule border-b px-4 py-2.5">
      <span className="guide w-7 text-ink-3">MT</span>
      {project?.mt ? (
        <>
          <Button
            disabled={busy}
            tip="Sends this segment to the service you chose"
            keys="Ctrl+M"
            onClick={async () => {
              setBusy(true);
              await machine();
              setBusy(false);
              focusEditor();
            }}
          >
            {busy ? "Translating…" : "Machine translate"}
          </Button>
          {s.origin === "mt" && (
            <span className="text-12 text-ink-2">Read it closely before you confirm.</span>
          )}
        </>
      ) : (
        <p className="text-12 text-ink-2">
          Not allowed in this project.{" "}
          <button
            type="button"
            className="underline"
            onClick={() => project && show({ type: "project", id: project.id })}
          >
            Change
          </button>
        </p>
      )}
    </div>
  );
}
