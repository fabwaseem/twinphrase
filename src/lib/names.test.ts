// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { expect, test } from "vitest";
import type { FileInfo } from "./ipc";
import { guess, stem } from "./names";

const file = (id: number, name: string) => ({ id, name }) as FileInfo;
test("recognises newer versions and corrected deliveries by their names", () => {
  expect(stem("Care leaflet_v2 FINAL (3).docx")).toBe("care leaflet");
  const files = [file(1, "Care leaflet.docx"), file(2, "Manual 2025-11-02.docx"), file(3, "app.json")];
  expect(guess("Care-leaflet v3.docx", files, "fr-FR")).toMatchObject({ kind: "version", file: { id: 1 } });
  expect(guess("Manual 2026-01-15.docx", files, "fr-FR")).toMatchObject({ kind: "version", file: { id: 2 } });
  expect(guess("Care leaflet_fr-FR reviewed.docx", files, "fr-FR")).toMatchObject({ kind: "corrections" });
  expect(guess("Care leaflet v3.xlsx", files, "fr-FR")).toBeNull();
  expect(guess("Price list.docx", files, "fr-FR")).toBeNull();
  expect(guess("2026.docx", files, "fr-FR")).toBeNull();
});
