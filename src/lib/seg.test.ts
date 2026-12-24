// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { expect, test } from "vitest";
import { knownCode, languageName } from "./languages";
import { missingTags, pieces, plain, readable, runs, tidy } from "./seg";

test("tags are counted, not only looked up", () => {
  const src = ["a", [1, "o"], "b", [1, "c"], [2, "s"], [2, "s"]] as never;
  expect(missingTags(src, ["x", [2, "s"], [1, "o"]] as never)).toEqual([
    [1, "c"],
    [2, "s"],
  ]);
  expect(plain(src)).toBe("ab");
  expect(tidy(["a", "", "b", [1, "s"], ""] as never)).toEqual(["ab", [1, "s"]]);
});
test("runs know their pairs and positions", () => {
  expect(runs(["ab", [1, "o"], "cd", [1, "c"], "e"])).toEqual([
    { text: "ab", from: 0, open: [] },
    { tag: [1, "o"] },
    { text: "cd", from: 2, open: [1] },
    { tag: [1, "c"] },
    { text: "e", from: 4, open: [] },
  ]);
  expect(
    pieces(2, 8, [
      { from: 0, to: 4 },
      { from: 6, to: 7 },
    ]).map((p) => [p.from, p.to, p.marks.length]),
  ).toEqual([
    [2, 4, 1],
    [4, 6, 0],
    [6, 7, 1],
    [7, 8, 0],
  ]);
  expect(readable("font-weight:bold;color:red;font-size:20pt")).toEqual({ fontWeight: "bold" });
});
test("languages of files are recognised", () => {
  expect(knownCode("fr")).toBe("fr-FR");
  expect(knownCode("de_AT")).toBe("de-AT");
  expect(knownCode("EN")).toBe("en-US");
  expect(knownCode("sv-FI")).toBe("sv");
  expect(languageName("fr-FR")).toBe("French (France)");
});
