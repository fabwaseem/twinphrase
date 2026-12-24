// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Other scripts, Windows high contrast, and the keyboard on its own.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { after, before, test } from "node:test";
import { accessible, clipped, launch, pick, root, serve, shot, size, stopServing } from "./app.mjs";

const files = resolve(root, ".fixtures/e2e-files");
const _sample = (name) => resolve(root, "src-tauri/sample", name);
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
const _leave = async () => {
  await page.keyboard.press("Escape");
  await dialog().waitFor({ state: "detached" });
};
const _more = async (item) => {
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

test("right-to-left and East Asian text, high contrast", async () => {
  writeFileSync(
    resolve(files, "care.html"),
    '<html lang="en"><h1>Care</h1><p>Clean the <b>filter</b> every 3 days.</p><p>Never use hot water.</p></html>',
  );
  for (const [tgt, code, lines] of [
    ["Arabic (Eg", "ar", ["العناية", "نظّف المرشّح كل 3 أيام.", "لا تستخدم الماء الساخن أبدًا."]],
    [
      "Japanese",
      "ja",
      ["お手入れ", "フィルターは3日ごとに掃除してください。", "お湯は絶対に使わないでください。"],
    ],
  ]) {
    await go("Projects");
    await page.keyboard.press("Control+N");
    pick(resolve(files, "care.html"));
    await btn("Choose files…").click();
    await dialog().getByText("care.html").first().waitFor();
    await page.getByRole("combobox", { name: "Target language" }).fill(tgt);
    await page.keyboard.press("Enter");
    await btn("Create project").click();
    for (const l of lines) {
      await page.waitForFunction(
        () =>
          document.activeElement?.getAttribute("aria-label") === "Translation" &&
          document.activeElement.textContent === "",
      );
      await page.keyboard.type(l);
      await page.keyboard.press("Control+Enter");
      // The bold tag was left out of the second sentence.
      if (l === lines[1])
        await page.getByRole("status").getByText("Segment 2 is confirmed, but look again").waitFor();
      await wait(300);
    }
    await page.getByRole("tab", { name: "Preview" }).click();
    await wait(600);
    await look(`language-${code}`);
    await page.getByRole("tab", { name: "Matches" }).click();
  }
  await page.emulateMedia({ forcedColors: "active" });
  await wait(300);
  await shot(page, "high-contrast-translate");
  await go("Projects");
  await shot(page, "high-contrast-projects");
  await page.emulateMedia({ forcedColors: "none" });
});

test("the keyboard reaches everything and always shows where it is", async () => {
  for (const p of ["Projects", "Translate", "Memory", "Terms", "Settings"]) {
    await go(p);
    await wait(300);
    const seen = new Set();
    for (let i = 0; i < 90; i++) {
      await page.keyboard.press("Tab");
      const at = await page.evaluate(() => {
        const e = document.activeElement;
        if (!e || e === document.body) return null;
        const s = getComputedStyle(e);
        const near = [e, e.parentElement, e.closest("[role=row]")]
          .filter(Boolean)
          .map((x) => getComputedStyle(x));
        const shown =
          e.isContentEditable ||
          near.some((x) => (x.outlineStyle !== "none" && x.outlineWidth !== "0px") || x.boxShadow !== "none");
        const name = e.getAttribute("aria-label") ?? e.textContent?.trim().slice(0, 40) ?? "";
        return { key: `${e.tagName} ${name}`, shown, hidden: s.visibility === "hidden" };
      });
      if (!at) continue;
      if (!at.shown || at.hidden) wrong.push(`${p}: no visible focus on ${at.key}`);
      seen.add(at.key);
    }
    if (seen.size < 8) wrong.push(`${p}: the Tab key reaches only ${[...seen].join(", ")}`);
  }
});

test("nothing is cut off, unreadable or unnamed", () => {
  assert.deepEqual(wrong, []);
  assert.deepEqual(app.problems, []);
});
