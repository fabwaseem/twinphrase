// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Every screen, dialog, empty and error state: pictures in light and dark, nothing cut off at any
// size, and no accessibility problem that a machine can find.
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { after, before, test } from "node:test";
import { accessible, clipped, launch, pick, root, serve, shot, size, stopServing } from "./app.mjs";

const files = resolve(root, ".fixtures/e2e-files");
const sample = (name) => resolve(root, "src-tauri/sample", name);
const SIZES = [
  [1024, 700, 1],
  [2560, 1440, 1],
  [1280, 800, 1.5],
  [1440, 900, 1],
];
let app;
let page;
const btn = (name, exact = true) => page.getByRole("button", { name, exact });
const go = (name) => page.getByRole("navigation", { name: "Places" }).getByRole("button", { name }).click();
const dialog = () => page.getByRole("dialog");
const wait = (ms) => page.waitForTimeout(ms);
const wrong = [];

async function look(name) {
  await wait(250);
  for (const [w, h, s] of SIZES) {
    await size(page, w, h, s);
    for (const c of await clipped(page)) wrong.push(`${name} at ${w}x${h}: ${c}`);
  }
  for (const colorScheme of ["light", "dark"]) {
    await page.emulateMedia({ colorScheme });
    await wait(150);
    for (const a of await accessible(page)) wrong.push(`${name}, ${colorScheme}: ${a}`);
    await shot(page, `${name}-${colorScheme}`);
  }
  await page.emulateMedia({ colorScheme: "light" });
}
const leave = async () => {
  await page.keyboard.press("Escape");
  await dialog().waitFor({ state: "detached" });
};
const more = async (item) => {
  await btn("More for this file").click();
  await page.getByRole("menuitem", { name: item }).click();
};

before(async () => {
  mkdirSync(files, { recursive: true });
  writeFileSync(resolve(files, "damaged.docx"), "This is not a document.");
  writeFileSync(
    resolve(files, "leaflet fr.html"),
    "<h1>Entretien</h1><p>Videz le bac.</p><p>Détartrez la chaudière tous les 6 mois.</p>",
  );
  writeFileSync(
    resolve(files, "leaflet en.html"),
    "<h1>Care</h1><p>Empty the tray.</p><p>Descale the boiler every 3 months.</p>",
  );
  await serve();
  app = await launch();
  page = app.page;
});
after(async () => {
  await app?.close().catch(() => {});
  stopServing();
});

test("nothing there yet", async () => {
  await look("first-start");
  for (const p of ["Translate", "Memory", "Terms"]) {
    await go(p);
    await look(`empty-${p.toLowerCase()}`);
  }
  await go("Projects");
  await btn("New project").click();
  await look("dialog-new-project");
  pick(resolve(files, "damaged.docx"));
  await btn("Choose files…").click();
  await dialog().getByText("damaged").first().waitFor();
  await look("error-damaged-file");
  await leave();
});

test("translating", async () => {
  await btn("Open the sample project").click();
  await page.getByRole("textbox", { name: "Translation" }).waitFor();
  await wait(400);
  await look("translate");
  for (const p of ["Look up", "Preview", "Checks"]) {
    await page.getByRole("tab", { name: p }).click();
    if (p === "Checks") await btn("Check").click();
    await wait(500);
    await look(`translate-${p.toLowerCase().replace(" ", "-")}`);
  }
  await page.getByRole("tab", { name: "Matches" }).click();
  await page.keyboard.press("Control+F");
  await page.getByRole("textbox", { name: "Find", exact: true }).fill("machine");
  await look("translate-find");
  await page.keyboard.press("Escape");
});

test("dialogs of a segment", async () => {
  for (const [keys, name] of [
    ["Control+Shift+S", "split"],
    ["Control+Shift+M", "comment"],
    ["Control+T", "term"],
    ["Control+Shift+L", "fill"],
    ["Control+G", "go-to"],
    ["Control+e", "export"],
    ["Control+/", "shortcuts"],
    ["Control+k", "palette"],
  ]) {
    await page.keyboard.press(keys);
    await dialog().waitFor();
    await look(`dialog-${name}`);
    await leave();
  }
});

test("versions, corrections and translations from elsewhere", async () => {
  await page.getByRole("combobox", { name: "File" }).click();
  await page.getByRole("option", { name: /leaflet/ }).click();
  await wait(700);
  await look("translate-updated");
  await more("Go back to the version before…");
  await look("dialog-confirm");
  await btn("Go back").click();
  await dialog().waitFor({ state: "detached" });
  await wait(500);
  pick(sample("Velora care leaflet v2.docx"));
  await page.keyboard.press("Control+Shift+U");
  await dialog().getByText("need you").waitFor();
  await look("dialog-new-version");
  await leave();
  copyFileSync(resolve(root, "e2e/corrected.docx"), resolve(files, "corrected.docx"));
  pick(resolve(files, "corrected.docx"));
  await more("Take in corrections…");
  await dialog().getByText("differ").waitFor();
  await look("dialog-corrections");
  await leave();
  await more("Use an existing translation…");
  await look("dialog-existing-translation");
  await leave();
});

test("the other places", async () => {
  await go("Projects");
  await look("projects");
  await btn("Word count and quote").click();
  await wait(900);
  await look("dialog-word-count");
  await leave();
  await go("Memory");
  await wait(400);
  await look("memory");
  await btn("Learn from documents…").click();
  pick(resolve(files, "leaflet en.html"));
  await btn("Choose…").first().click();
  await btn("Change…").waitFor();
  pick(resolve(files, "leaflet fr.html"));
  await btn("Choose…").click();
  await wait(300);
  await look("dialog-learn");
  await btn("Line up the sentences").click();
  await dialog().getByText("Not certain").waitFor();
  await look("dialog-learn-pairs");
  await leave();
  await go("Terms");
  await wait(400);
  await look("terms");
  await go("Settings");
  for (const s of [
    "Editor",
    "Memory and matches",
    "Checks",
    "Spelling",
    "Machine translation",
    "Data",
    "About",
  ]) {
    await page
      .getByRole("navigation", { name: "Settings" })
      .getByRole("button", { name: s, exact: true })
      .click();
    await look(`settings-${s.toLowerCase().replaceAll(" ", "-")}`);
  }
});

test("nothing is cut off, unreadable or unnamed", () => {
  assert.deepEqual(wrong, []);
  assert.deepEqual(app.problems, []);
});
