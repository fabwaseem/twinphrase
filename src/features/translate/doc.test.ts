// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { EditorState, NodeSelection, TextSelection, type Transaction } from "prosemirror-state";
import { expect, test } from "vitest";
import type { Seg } from "@/lib/ipc";
import { fromDoc, guard, insertTag, marking, offsetAt, posAt, removeTag, toDoc } from "./doc";

const source: Seg = ["Press ", [1, "o"], "Save", [1, "c"], " now", [2, "s"]];
const tags = [
  { n: 1, label: "b", css: "font-weight:bold" },
  { n: 2, label: "br" },
];
const state = (seg: Seg) =>
  EditorState.create({ doc: toDoc(seg, tags), plugins: [guard(() => tags), marking(() => tags)] });
const run = (s: EditorState, cmd: (s: EditorState, d: (t: Transaction) => void) => boolean) => {
  let out = s;
  const ok = cmd(s, (t) => {
    out = s.apply(t);
  });
  return [out, ok] as const;
};

test("a segment survives the way into the editor and back", () => {
  const seg: Seg = ["a\n", [1, "o"], "b\n\nc", [1, "c"], [2, "s"]];
  expect(fromDoc(toDoc(seg, tags))).toEqual(seg);
});
test("typing over a selection keeps its tags", () => {
  let s = state(source);
  s = s.apply(s.tr.setSelection(TextSelection.create(s.doc, 0, s.doc.content.size)).insertText("Weg"));
  expect(fromDoc(s.doc)).toEqual(["Weg", [1, "o"], [1, "c"], [2, "s"]]);
});
test("cutting through the middle of a pair keeps both ends in order", () => {
  let s = state(source);
  s = s.apply(s.tr.delete(3, 9));
  expect(fromDoc(s.doc)).toEqual(["Pre", [1, "o"], "ve", [1, "c"], " now", [2, "s"]]);
});
test("a tag goes only when it is selected first", () => {
  let s = state(["a", [2, "s"]]);
  s = s.apply(s.tr.setSelection(TextSelection.atEnd(s.doc)));
  const [once] = run(s, removeTag(true));
  expect(once.selection).toBeInstanceOf(NodeSelection);
  const [twice] = run(once, removeTag(true));
  expect(fromDoc(twice.doc)).toEqual(["a"]);
});
test("the next missing tag is put in, around a selection if it is a pair", () => {
  let s = state(["Jetzt Sichern"]);
  s = s.apply(s.tr.setSelection(TextSelection.create(s.doc, 6, 13)));
  const [a] = run(s, insertTag(source, tags));
  expect(fromDoc(a.doc)).toEqual(["Jetzt ", [1, "o"], "Sichern", [1, "c"]]);
  const [b, ok] = run(a, insertTag(source, tags));
  expect(ok && fromDoc(b.doc)).toEqual(["Jetzt ", [1, "o"], "Sichern", [1, "c"], [2, "s"]]);
  expect(run(b, insertTag(source, tags))[1]).toBe(false);
});
test("positions skip tags", () => {
  const d = toDoc(source, tags);
  expect(d.textBetween(posAt(d, 6), posAt(d, 10, true))).toBe("Save");
  expect(offsetAt(d, posAt(d, 6))).toBe(6);
  expect(offsetAt(d, d.content.size)).toBe(14);
});
