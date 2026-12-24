// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { baseKeymap, chainCommands } from "prosemirror-commands";
import { history, redo, redoDepth, undo, undoDepth } from "prosemirror-history";
import { keymap } from "prosemirror-keymap";
import { Slice } from "prosemirror-model";
import { EditorState, Selection, TextSelection } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Issue, ipc, type Seg, type Segment, type TagInfo } from "@/lib/ipc";
import { dirOf } from "@/lib/languages";
import { plain, same } from "@/lib/seg";
import { say, useSettings } from "@/lib/store";
import {
  cleanPaste,
  fromDoc,
  guard,
  insertTag,
  type Mark,
  marking,
  marksKey,
  offsetAt,
  posAt,
  removeTag,
  schema,
  toDoc,
  toFragment,
} from "./doc";
import { typed, undo as undoAll, useSession } from "./session";
import { type WordAt, WordMenu } from "./WordMenu";

/** The editor that is open, for commands that come from elsewhere. */
export const editor: { view: EditorView | null } = { view: null };
export const focusEditor = () => editor.view?.focus();
export function selectedText(): string {
  const v = editor.view;
  if (v?.hasFocus() && !v.state.selection.empty)
    return v.state.doc.textBetween(v.state.selection.from, v.state.selection.to);
  return (window.getSelection()?.toString() ?? "").trim();
}

/** Key commands answer whether they dealt with the key. */
const wholeProject = (redo: boolean) => {
  void undoAll(redo);
  return true;
};
const told = (text: string) => {
  say(text);
  return true;
};

export function Editor({
  segment,
  tags,
  lang,
  issues,
}: {
  segment: Segment;
  tags: TagInfo[];
  lang: string;
  issues: Issue[];
}) {
  const box = useRef<HTMLDivElement>(null);
  const latest = useRef({ tags, source: segment.source });
  latest.current = { tags, source: segment.source };
  const revision = useSession((s) => s.revision);
  const text = useSession((s) => s.text);
  const hits = useSession((s) => s.find);
  const { spelling } = useSettings();
  const [wrong, setWrong] = useState<{ text: string; at: [number, number][] }>({ text: "", at: [] });
  const [menu, setMenu] = useState<WordAt | null>(null);

  // One view for the life of the row. The text is passed in again only when it changed from outside.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
  useLayoutEffect(() => {
    if (!box.current) return;
    const make = (seg: Seg) =>
      EditorState.create({
        doc: toDoc(seg, latest.current.tags),
        plugins: [
          guard(() => latest.current.tags),
          marking(() => latest.current.tags),
          history(),
          keymap({
            "Mod-z": (s, d) => (undoDepth(s) ? undo(s, d) : wholeProject(false)),
            "Mod-y": (s, d) => (redoDepth(s) ? redo(s, d) : wholeProject(true)),
            "Mod-Shift-z": (s, d) => (redoDepth(s) ? redo(s, d) : wholeProject(true)),
            "Shift-Enter": (s, d) => {
              const br = schema.nodes.br?.create();
              if (br) d?.(s.tr.replaceSelectionWith(br).scrollIntoView());
              return true;
            },
            Enter: () => {
              return told("Ctrl+Enter confirms. Shift+Enter adds a line break.");
            },
            Backspace: removeTag(true),
            Delete: removeTag(false),
            "Mod-,": (s, d) =>
              insertTag(latest.current.source, latest.current.tags)(s, d) || told("Every tag is in place."),
          }),
          keymap({ ...baseKeymap, Enter: chainCommands(() => true) }),
        ],
      });
    const view = new EditorView(box.current, {
      state: make(useSession.getState().text),
      attributes: {
        role: "textbox",
        "aria-multiline": "true",
        "aria-label": "Translation",
        lang,
        dir: dirOf(lang),
        spellcheck: "false",
        class: "text",
      },
      dispatchTransaction(tr) {
        view.updateState(view.state.apply(tr));
        if (tr.docChanged) typed(fromDoc(view.state.doc));
      },
      clipboardTextParser: (t, _, __, v) =>
        cleanPaste(
          new Slice(toFragment([t.replace(/\r\n?/g, "\n").replace(/\n+$/, "")], []), 0, 0),
          latest.current.source,
          v.state.doc,
          latest.current.tags,
        ),
      transformPasted: (s, v) => cleanPaste(s, latest.current.source, v.state.doc, latest.current.tags),
      clipboardTextSerializer: (s) =>
        s.content.textBetween(0, s.content.size, "", (n) => (n.type.name === "br" ? "\n" : "")),
      handleDOMEvents: {
        contextmenu(v, e) {
          e.preventDefault();
          const at = v.posAtCoords({ left: e.clientX, top: e.clientY });
          if (at) openMenu(v, at.pos, e.clientX, e.clientY);
          return true;
        },
      },
    });
    view.dispatch(view.state.tr.setSelection(Selection.atEnd(view.state.doc)));
    editor.view = view;
    (view as unknown as { remake: (s: Seg) => void }).remake = (seg) => {
      const s = make(seg);
      view.updateState(s.apply(s.tr.setSelection(Selection.atEnd(s.doc))));
    };
    if (!document.querySelector("[role=dialog]") && !(document.activeElement instanceof HTMLInputElement))
      view.focus();
    return () => {
      if (editor.view === view) editor.view = null;
      view.destroy();
    };
  }, [segment.id, lang]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: only `revision` says the text came from outside
  useLayoutEffect(() => {
    const view = editor.view;
    const now = useSession.getState().text;
    if (view && !same(fromDoc(view.state.doc), now))
      (view as unknown as { remake: (s: Seg) => void }).remake(now);
  }, [revision]);

  const words = plain(text);
  useEffect(() => {
    if (!spelling || !words.trim()) return;
    const t = setTimeout(async () => {
      const r = await ipc.spell(lang, words).catch(() => null);
      if (r) setWrong({ text: words, at: r.wrong });
    }, 350);
    return () => clearTimeout(t);
  }, [words, lang, spelling]);

  useEffect(() => {
    const view = editor.view;
    if (!view || plain(fromDoc(view.state.doc)) !== words) return;
    const { from: caret, empty } = view.state.selection;
    const marks: Mark[] = [];
    if (spelling && wrong.text === words) {
      for (const [from, to] of wrong.at) {
        // The word being typed is not marked until the caret leaves it.
        const typing = empty && view.hasFocus() && offsetAt(view.state.doc, caret) === to;
        if (!typing) marks.push({ from, to, kind: "misspelt" });
      }
    }
    for (const i of issues)
      if (i.at && i.at[1] <= words.length)
        marks.push({ from: i.at[0], to: i.at[1], kind: "issue", title: i.message });
    if (hits?.query.side === "target")
      for (const [from, to] of findIn(words, hits.query)) marks.push({ from, to, kind: "hit" });
    view.dispatch(view.state.tr.setMeta(marksKey, marks));
  }, [wrong, issues, words, spelling, hits]);

  function openMenu(v: EditorView, pos: number, x: number, y: number) {
    const all = plain(fromDoc(v.state.doc));
    const at = offsetAt(v.state.doc, pos);
    const sel = v.state.selection;
    const inside = !sel.empty && pos >= sel.from && pos <= sel.to;
    const word = [...all.matchAll(/[\p{L}\p{M}\p{N}'’-]+/gu)].find(
      (m) => m.index <= at && m.index + m[0].length >= at,
    );
    const range: [number, number] = inside
      ? [offsetAt(v.state.doc, sel.from), offsetAt(v.state.doc, sel.to)]
      : word
        ? [word.index, word.index + word[0].length]
        : [at, at];
    const bad = wrongNow.current.find((r) => r[0] <= at && r[1] >= at);
    if (!inside) v.dispatch(v.state.tr.setSelection(TextSelection.create(v.state.doc, pos)));
    setMenu({ x, y, range: bad ?? range, text: all.slice(...(bad ?? range)), wrong: Boolean(bad) });
  }
  const wrongNow = useRef<[number, number][]>([]);
  wrongNow.current = wrong.text === words && spelling ? wrong.at : [];

  return (
    <>
      {/* biome-ignore lint/a11y/noStaticElementInteractions: the text box inside takes the keys; this only adds one more */}
      <div
        ref={box}
        onKeyDown={(e) => {
          const v = editor.view;
          if (!v || !((e.ctrlKey && e.key === ".") || e.key === "ContextMenu")) return;
          e.preventDefault();
          const p = v.state.selection.head;
          const c = v.coordsAtPos(p);
          openMenu(v, p, c.left, c.bottom);
        }}
      />
      {menu && (
        <WordMenu
          at={menu}
          lang={lang}
          onClose={(refocus) => {
            setMenu(null);
            if (refocus) requestAnimationFrame(focusEditor);
          }}
          onReplace={(w) => {
            const v = editor.view;
            if (!v) return;
            const d = v.state.doc;
            v.dispatch(v.state.tr.insertText(w, posAt(d, menu.range[0]), posAt(d, menu.range[1], true)));
          }}
          onLearn={() =>
            setWrong((w) => ({ ...w, at: w.at.filter((r) => w.text.slice(...r) !== menu.text) }))
          }
        />
      )}
    </>
  );
}

/** The same search Rust makes, for highlighting. A pattern only Rust understands marks nothing. */
export function findIn(
  text: string,
  q: { text: string; regex: boolean; case: boolean; whole: boolean },
): [number, number][] {
  try {
    const p = q.regex ? q.text : q.text.replace(/[.*+?^${}()|[\]\\/-]/g, "\\$&");
    const re = new RegExp(
      q.whole ? `(?<![\\p{L}\\p{N}_])(?:${p})(?![\\p{L}\\p{N}_])` : p,
      `gu${q.case ? "" : "i"}`,
    );
    return [...text.matchAll(re)].filter((m) => m[0]).map((m) => [m.index, m.index + m[0].length]);
  } catch {
    return [];
  }
}
