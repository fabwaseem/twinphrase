// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// The whole job in the real window, from the first start to the delivered and corrected file.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { resolve } from "node:path";
import { after, afterEach, before, test } from "node:test";
import { dir, ipc, launch, pick, root, serve, stopServing } from "./app.mjs";

const files = resolve(root, ".fixtures/e2e-files");
const at = (name) => resolve(files, name);
let app;
let page;
const btn = (name, exact = true) => page.getByRole("button", { name, exact });
const go = (name) => page.getByRole("navigation", { name: "Places" }).getByRole("button", { name }).click();
const dialog = () => page.getByRole("dialog");
const editor = () => page.getByRole("textbox", { name: "Translation" });
const status = (text) => page.getByRole("status").filter({ hasText: text }).first().waitFor();
const more = async (item) => {
  await btn("More for this file").click();
  await page.getByRole("menuitem", { name: item }).click();
};
/** People look before they type. */
const ready = () =>
  page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Translation");
const row = (text) => page.getByRole("grid").getByRole("row").filter({ hasText: text });

before(async () => {
  mkdirSync(files, { recursive: true });
  writeFileSync(
    at("guide.html"),
    "<html><body><h1>Pump guide</h1><p>Switch off the <b>pump</b> before you clean it. Wait 10 minutes.</p><p>Close the valve.</p><p>Close the valve.</p><p>Call us at any time.</p></body></html>",
  );
  writeFileSync(
    at("guide v2.html"),
    "<html><body><h1>Pump guide</h1><p>Switch off the <b>pump</b> before you clean it. Wait 15 minutes.</p><p>Close the valve.</p><p>Close the valve.</p><p>Wear gloves.</p><p>Call us at any time.</p></body></html>",
  );
  await serve();
  app = await launch();
  page = app.page;
});
after(async () => {
  await app?.close().catch(() => {});
  stopServing();
});

afterEach(async (t) => {
  if (process.env.BAIL && t.error) {
    console.log(t.name, String(t.error).slice(0, 600));
    await page.screenshot({ path: resolve(root, ".fixtures/shots/e2e.png") });
    await app.close().catch(() => app.child.kill());
    stopServing();
    process.exit(1);
  }
  // One failure should not hide the next.
  if (await page.getByRole("dialog").count()) {
    await page.screenshot({ path: resolve(root, `.fixtures/shots/e2e-${t.name.slice(0, 20)}.png`) });
    await page.keyboard.press("Escape");
  }
});

test("a new project starts from a document", async () => {
  await btn("New project").click();
  pick(at("guide.html"));
  await btn("Choose files…").click();
  await dialog().getByText("guide.html").first().waitFor();
  for (const [label, text] of [
    ["Source language", "English (United K"],
    ["Target language", "German (Ger"],
  ]) {
    await page.getByRole("combobox", { name: label }).fill(text);
    await page.keyboard.press("Enter");
  }
  await btn("Create project").click();
  await editor().waitFor();
  assert.equal(await page.getByRole("grid").getByRole("row").count(), 6);
});

test("the keyboard alone translates it", async () => {
  await ready();
  await page.keyboard.type("Pumpenhandbuch");
  await page.keyboard.press("Control+Enter");
  await row("Switch off").and(page.locator("[aria-selected=true]")).waitFor();
  // Each press of the shortcut places the next tag.
  await page.keyboard.type("Schalten Sie die ");
  await page.keyboard.press("Control+,");
  await page.keyboard.type("Pumpe");
  await page.keyboard.press("Control+,");
  await page.keyboard.type(" aus, bevor Sie sie reinigen.");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.type("Warten Sie 10 Minuten.");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.type("Schließen Sie das Ventil.");
  await page.keyboard.press("Control+Enter");
  // The same sentence again is filled already.
  await page.waitForFunction(() =>
    document.querySelector("[aria-label=Translation]")?.textContent?.includes("Schließen Sie das Ventil."),
  );
  await page.keyboard.press("Control+Enter");
  await page.keyboard.type("Rufen Sie uns jederzeit an.");
  await page.keyboard.press("Control+Enter");
  await page.getByText("100 %").first().waitFor();
});

test("the export is the same page in the other language", async () => {
  pick(at("sent.html"));
  await page.keyboard.press("Control+E");
  await btn("Save as…").click();
  await dialog().getByText("Read back without problems").waitFor();
  await btn("Done").click();
  assert.equal(
    readFileSync(at("sent.html"), "utf8").replace(/ lang="de-DE"/, ""),
    "<html><body><h1>Pumpenhandbuch</h1><p>Schalten Sie die <b>Pumpe</b> aus, bevor Sie sie reinigen. Warten Sie 10 Minuten.</p><p>Schließen Sie das Ventil.</p><p>Schließen Sie das Ventil.</p><p>Rufen Sie uns jederzeit an.</p></body></html>",
  );
});

test("a new version keeps the work and prices the rest", async () => {
  pick(at("guide v2.html"));
  await page.keyboard.press("Control+Shift+U");
  await dialog().getByText("need you").waitFor();
  assert.match(await dialog().innerText(), /5 of 26 words need you/);
  pick(at("changes.html"));
  await btn("Save report for the client…").click();
  await status("Saved the report");
  const report = readFileSync(at("changes.html"), "utf8");
  assert.match(report, /<del>10<\/del>[\s\S]*<ins>15<\/ins>/);
  assert.match(report, /Total/);
  await btn("Update the file").click();
  await status("Updated");
  await page.getByRole("combobox", { name: "File" }).filter({ hasText: "guide v2.html" }).waitFor();
  await row("Wait 15 minutes.").filter({ hasText: "Warten Sie 15 Minuten." }).waitFor();
  assert.equal(await page.getByRole("grid").getByRole("img", { name: "Confirmed" }).count(), 5);
  // And back again.
  await more("Go back to the version before…");
  await btn("Go back").click();
  await status("The version before is back");
  await page.getByText("100 %").first().waitFor();
});

test("corrections of a reviewer come back into the project and the memory", async () => {
  writeFileSync(
    at("back.html"),
    readFileSync(at("sent.html"), "utf8")
      .replace("Pumpenhandbuch", "Pumpenanleitung")
      .replace("jederzeit an", "gern an"),
  );
  pick(at("back.html"));
  await more("Take in corrections…");
  await dialog().getByText("2 segments").waitFor();
  await dialog().getByRole("checkbox").first().click();
  await btn("Take over 1").click();
  await status("Took over 1 correction");
  await row("Call us").filter({ hasText: "Rufen Sie uns gern an." }).waitFor();
  await row("Pump guide").filter({ hasText: "Pumpenhandbuch" }).waitFor();
  await go("Memory");
  await page.getByText("Rufen Sie uns gern an.").waitFor();
});

test("an AI draft is lined up and checked", async () => {
  writeFileSync(
    at("leaflet.html"),
    "<p>Descale the boiler every 3 months.</p><p>Never use salt water.</p><p>Close the lid.</p>",
  );
  writeFileSync(
    at("leaflet ai.html"),
    "<p>Entkalken Sie den Kessel alle 6 Monate.</p><p>Schließen Sie den Deckel.</p>",
  );
  await go("Projects");
  pick(at("leaflet.html"));
  await btn("Add files", false).click();
  await btn("Save").click();
  await row("Descale").waitFor();
  await more("Use an existing translation…");
  pick(at("leaflet ai.html"));
  await btn("Choose the document…").click();
  await status("1 sentence is missing in it");
  // Nothing tells which of the two short sentences was left out, so the app says that it is not sure.
  await page.getByRole("grid").getByRole("button", { name: "Comment" }).first().waitFor();
  await page.getByRole("complementary").getByText("3 from the source is missing").waitFor();
});

test("old documents become a memory", async () => {
  writeFileSync(at("old en.html"), "<h1>Safety</h1><p>Keep children away. Never open the hood.</p>");
  writeFileSync(
    at("old de.html"),
    "<h1>Sicherheit</h1><p>Halten Sie Kinder fern. Öffnen Sie nie die Haube.</p>",
  );
  await go("Memory");
  await btn("Learn from documents…").click();
  pick(at("old en.html"));
  await btn("Choose…").first().click();
  await btn("Change…").waitFor();
  pick(at("old de.html"));
  await btn("Choose…").click();
  await btn("Line up the sentences").click();
  await btn("Add 3 units").click();
  await status("Added 3 units");
  await page.getByText("Öffnen Sie nie die Haube.").waitFor();
  pick(at("memory.tmx"));
  await btn("Export TMX…").click();
  await status("Saved");
  assert.match(readFileSync(at("memory.tmx"), "utf8"), /Öffnen Sie nie die Haube\./);
});

test("machine translation asks first and stays marked", async () => {
  const asked = [];
  const server = createServer((q, r) => {
    let body = "";
    q.on("data", (d) => {
      body += d;
    });
    q.on("end", () => {
      const { q: text } = JSON.parse(body);
      asked.push(text);
      r.setHeader("content-type", "application/json");
      const list = [text].flat().map((t) => `[DE] ${t}`);
      r.end(JSON.stringify({ translatedText: Array.isArray(text) ? list : list[0] }));
    });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    await go("Settings");
    await btn("Machine translation").click();
    const on = page.getByRole("switch", { name: "Machine translation" });
    assert.equal(await on.getAttribute("aria-checked"), "false", "off by default");
    await on.click();
    await dialog().getByText("leave this PC").waitFor();
    await btn("Turn on").click();
    await page.getByRole("combobox", { name: "Service" }).click();
    await page.getByRole("option", { name: /LibreTranslate/ }).click();
    const url = page.getByRole("textbox", { name: "Address of the server" });
    await url.fill(`http://127.0.0.1:${server.address().port}`);
    await url.press("Tab");
    await btn("Try the key").click();
    await page.getByText("[DE] This key works.").waitFor();
    await go("Translate");
    await row("Never use salt water.").click();
    await ready();
    await page.keyboard.press("Control+M");
    await status("not allowed in this project");
    assert.equal(asked.length, 1, "nothing was sent before the project allowed it");
    await page.getByRole("tab", { name: "Matches" }).click();
    await btn("Change").click();
    await dialog().getByText("Allow machine translation in this project").click();
    await btn("Save").click();
    await btn("Machine translate").click();
    await page.getByText("[DE] Never use salt water.").first().waitFor();
    assert.equal(await row("Never use salt water.").getByRole("img", { name: "Confirmed" }).count(), 0);
  } finally {
    server.close();
  }
});

test("terms are found, tied and guarded", async () => {
  await go("Terms");
  // The first term base of a project knows its languages and is used in it at once.
  await btn("New term base", false).first().click();
  await btn("Create term base").click();
  await btn("New term").click();
  await page.getByRole("textbox", { name: "English (United Kingdom) 1" }).fill("boiler");
  await page.getByRole("textbox", { name: "German (Germany) 1" }).fill("Heizkessel");
  await btn("Save").click();
  await page.getByRole("heading", { name: "boiler" }).waitFor();
  await go("Translate");
  await row("Descale the boiler").click();
  await page.getByText("should be translated as “Heizkessel”").first().waitFor();
  await ready();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("Entkalken Sie den Heizkessel alle 3 Monate.");
  await page.waitForFunction(() => document.querySelectorAll("[data-thread=found]").length === 2);
});

test("find and replace, and undo it", async () => {
  await page.keyboard.press("Control+F");
  await page.getByRole("textbox", { name: "Find", exact: true }).fill("Heizkessel");
  await page.getByRole("textbox", { name: "Replace with" }).fill("Kessel");
  await btn("Replace all", false).first().click();
  await row("Descale the boiler").filter({ hasText: "den Kessel alle" }).waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Alt+Z");
  await row("Descale the boiler").filter({ hasText: "den Heizkessel alle" }).waitFor();
});

test("a crash loses nothing", async () => {
  await row("Close the lid.").click();
  await ready();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("Deckel zu.");
  await page.waitForTimeout(900);
  const gone = new Promise((r) => app.child.once("exit", r));
  app.child.kill("SIGKILL");
  await gone;
  await new Promise((r) => setTimeout(r, 2500));
  app = await launch({ fresh: false });
  page = app.page;
  await row("Close the lid.").filter({ hasText: "Deckel zu." }).waitFor();
});

test("a second project works beside the first", async () => {
  await page.keyboard.press("Control+N");
  pick(at("old en.html"));
  await btn("Choose files…").click();
  await dialog().getByText("old en.html").first().waitFor();
  await page.getByRole("combobox", { name: "Target language" }).fill("German (Ger");
  await page.keyboard.press("Enter");
  await btn("Create project").click();
  await dialog().waitFor({ state: "hidden" });
  await go("Projects");
  assert.equal((await ipc(page, "projects", {})).length, 2);
});

test("nothing went wrong behind the scenes", () => {
  assert.deepEqual(app.problems, []);
  assert.ok(dir);
});
