// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** The translation as a ProseMirror document: text, line breaks, and tags as single objects. */
import { Fragment, type Node, Schema, Slice } from "prosemirror-model";
import { type EditorState, NodeSelection, Plugin, PluginKey, type Transaction } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";
import type { Seg, TagInfo, TagKind } from "@/lib/ipc";
import { missingTags, readable, tagsOf, tidy } from "@/lib/seg";

export const schema = new Schema({
  nodes: {
    doc: { content: "(text | tag | br)*" },
    text: {},
    br: { inline: true, selectable: false, parseDOM: [{ tag: "br" }], toDOM: () => ["br"] },
    tag: {
      inline: true,
      atom: true,
      attrs: { n: {}, k: {}, label: { default: "" }, title: { default: "" } },
      parseDOM: [
        {
          tag: "span.tag",
          getAttrs: (e) => ({
            n: Number(e.dataset.n),
            k: e.dataset.kind,
            label: e.textContent ?? "",
            title: e.title,
          }),
        },
      ],
      toDOM: ({ attrs: a }) => [
        "span",
        { class: "tag", "data-kind": a.k, "data-n": a.n, title: a.title, contenteditable: "false" },
        ["span", {}, a.label],
      ],
    },
  },
});

export function tagLabel(info: TagInfo | undefined, n: number) {
  return info?.label || String(n);
}
export function tagTitle(info: TagInfo | undefined, k: TagKind) {
  const what = k === "o" ? "Start of" : k === "c" ? "End of" : "";
  return `${what} ${info?.title || info?.label || "tag"}`.trim();
}
function tagNode([n, k]: [number, TagKind], tags: TagInfo[]) {
  const info = tags.find((t) => t.n === n);
  return schema.nodes.tag?.create({ n, k, label: tagLabel(info, n), title: tagTitle(info, k) }) as Node;
}
const br = () => schema.nodes.br?.create() as Node;
const textNodes = (s: string) =>
  s.split("\n").flatMap((t, i) => [...(i ? [br()] : []), ...(t ? [schema.text(t)] : [])]);

export const toFragment = (seg: Seg, tags: TagInfo[]) =>
  Fragment.fromArray(seg.flatMap((i) => (typeof i === "string" ? textNodes(i) : [tagNode(i, tags)])));
export const toDoc = (seg: Seg, tags: TagInfo[]) => schema.node("doc", null, toFragment(seg, tags));
export function fromFragment(f: Fragment): Seg {
  const out: Seg = [];
  f.forEach((x) => {
    if (x.isText) out.push(x.text ?? "");
    else if (x.type.name === "br") out.push("\n");
    else out.push([x.attrs.n as number, x.attrs.k as TagKind]);
  });
  return tidy(out);
}
export const fromDoc = (d: Node) => fromFragment(d.content);

/** Where a position in the plain text is in the document. Tags stay outside of a range. */
export function posAt(doc: Node, offset: number, end = false): number {
  let left = offset;
  let pos = 0;
  for (let i = 0; i < doc.childCount; i++) {
    const c = doc.child(i);
    const len = c.type.name === "tag" ? 0 : c.nodeSize;
    if (left < len || (end && left === len && len > 0)) return pos + left;
    if (end && left === 0) return pos;
    left -= len;
    pos += c.nodeSize;
  }
  return pos;
}
/** The other way round. */
export function offsetAt(doc: Node, pos: number): number {
  let n = 0;
  doc.nodesBetween(0, pos, (c, at) => {
    if (c.type.name !== "tag" && c.type.name !== "doc") n += Math.min(pos, at + c.nodeSize) - at;
  });
  return n;
}

/** Set on a transaction that is allowed to remove tags. */
export const FREE = "tags may go";

/** Tags that typing, cutting or replacing would sweep away are put back where they were. */
export function guard(tags: () => TagInfo[]) {
  return new Plugin({
    appendTransaction(trs: readonly Transaction[], old: EditorState, now: EditorState) {
      if (!trs.some((t) => t.docChanged) || trs.some((t) => t.getMeta(FREE) || t.getMeta("history$")))
        return null;
      const before: { at: number; tag: [number, TagKind] }[] = [];
      old.doc.forEach((c, at) => {
        if (c.type.name === "tag") before.push({ at, tag: [c.attrs.n, c.attrs.k] });
      });
      const gone = missingTags(
        before.map((b) => b.tag),
        fromDoc(now.doc),
      );
      if (!gone.length) return null;
      const tr = now.tr;
      const left = gone.map(String);
      for (const b of before) {
        const i = left.indexOf(String(b.tag));
        if (i < 0) continue;
        left.splice(i, 1);
        // Typing over a selection keeps the new text in front of the tags that were in it.
        const at = tr.mapping.map(
          trs.reduce((p, t) => t.mapping.map(p, 1), b.at),
          1,
        );
        tr.insert(at, tagNode(b.tag, tags()));
      }
      return tr.setMeta("addToHistory", true);
    },
  });
}

export interface Mark {
  from: number;
  to: number;
  kind: "misspelt" | "issue" | "hit";
  title?: string;
}
export const marksKey = new PluginKey<DecorationSet>("marks");
function decorate(doc: Node, marks: Mark[], tags: TagInfo[]) {
  const out = marks.map((m) =>
    Decoration.inline(posAt(doc, m.from), posAt(doc, m.to, true), {
      class: m.kind,
      ...(m.title ? { title: m.title } : {}),
    }),
  );
  // Text between a pair is shown the way it will look: bold, italic and so on.
  const open = new Map<number, number>();
  doc.forEach((c, at) => {
    if (c.type.name !== "tag") return;
    if (c.attrs.k === "o") open.set(c.attrs.n, at + 1);
    const from = open.get(c.attrs.n);
    if (c.attrs.k !== "c" || from === undefined) return;
    const css = Object.entries(readable(tags.find((t) => t.n === c.attrs.n)?.css))
      .map(([k, v]) => `${k.replace(/[A-Z]/g, (x) => `-${x.toLowerCase()}`)}:${v}`)
      .join(";");
    if (css && from < at) out.push(Decoration.inline(from, at, { style: css }));
  });
  return DecorationSet.create(doc, out);
}
export function marking(tags: () => TagInfo[]) {
  return new Plugin<DecorationSet>({
    key: marksKey,
    state: {
      init: (_, s) => decorate(s.doc, [], tags()),
      apply(tr, set, _, now) {
        const marks = tr.getMeta(marksKey) as Mark[] | undefined;
        if (marks) return decorate(now.doc, marks, tags());
        return tr.docChanged ? set.map(tr.mapping, tr.doc) : set;
      },
    },
    props: { decorations: (s) => marksKey.getState(s) },
  });
}

/** The first press selects a tag, the second removes it, so it never goes by accident. */
export function removeTag(back: boolean) {
  return (s: EditorState, dispatch?: (t: Transaction) => void) => {
    const sel = s.selection;
    if (sel instanceof NodeSelection && sel.node.type.name === "tag") {
      dispatch?.(s.tr.deleteSelection().setMeta(FREE, true).scrollIntoView());
      return true;
    }
    if (!sel.empty) return false;
    const next = back ? sel.$from.nodeBefore : sel.$from.nodeAfter;
    if (next?.type.name !== "tag") return false;
    dispatch?.(s.tr.setSelection(NodeSelection.create(s.doc, back ? sel.from - 1 : sel.from)));
    return true;
  };
}

/** Puts in the next tag the translation still lacks, or a pair around the selection. */
export function insertTag(source: Seg, tags: TagInfo[], wanted?: [number, TagKind]) {
  return (s: EditorState, dispatch?: (t: Transaction) => void) => {
    const missing = missingTags(source, fromDoc(s.doc));
    const tag = wanted ? missing.find((m) => String(m) === String(wanted)) : missing[0];
    if (!tag) return false;
    const { from, to } = s.selection;
    const tr = s.tr;
    const close = missing.find((m) => m[0] === tag[0] && m[1] === "c");
    if (from !== to && tag[1] === "o" && close) {
      tr.insert(to, tagNode(close, tags)).insert(from, tagNode(tag, tags));
    } else {
      tr.insert(to, tagNode(tag, tags));
    }
    dispatch?.(tr.scrollIntoView());
    return true;
  };
}
/** Pasted tags are kept only while the source has them to give. */
export function cleanPaste(slice: Slice, source: Seg, doc: Node, tags: TagInfo[]): Slice {
  let missing = missingTags(source, fromDoc(doc)).map(String);
  const seg = fromFragment(slice.content).filter((i) => {
    if (typeof i === "string") return true;
    if (!missing.includes(String(i))) return false;
    missing = missing.filter((m) => m !== String(i));
    return true;
  });
  return new Slice(toFragment(tidy(seg), tags), 0, 0);
}
export const hasTags = (s: Seg) => tagsOf(s).length > 0;
