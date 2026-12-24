// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Measures the release build: node e2e/measure.mjs <path of twinphrase.exe>
// Also shows that the preview and everything else work under the security policy of a release.
import { execFileSync } from "node:child_process";
import { resolve } from "node:path";

process.env.TWINPHRASE_EXE = resolve(process.argv[2] ?? "src-tauri/target/release/twinphrase.exe");
const { launch, shot } = await import("./app.mjs");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const middle = (l) => [...l].sort((a, b) => a - b)[Math.floor(l.length / 2)];
const result = {};

/** Memory of the app and of the browser processes it started, in MB. */
function memory(pid) {
  const script = `$all = Get-CimInstance Win32_Process; $ids = @(${pid}); do { $n = $ids.Count; $ids = @($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId }).ProcessId | Sort-Object -Unique) } while ($ids.Count -gt $n); $p = Get-Process -Id $ids -ErrorAction SilentlyContinue; "$([math]::Round(($p | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)) $([math]::Round((Get-Process -Id ${pid}).PrivateMemorySize64 / 1MB)) $($p.Count)"`;
  const [all, own, count] = execFileSync("pwsh", ["-NoProfile", "-Command", script], { encoding: "utf8" })
    .trim()
    .split(" ")
    .map(Number);
  return { all, own, processes: count };
}
/** From an action until the page shows what it should, measured inside the page. */
const timed = (page, act, done) =>
  page.evaluate(
    async ([a, d]) => {
      const run = new Function(`return (${a})()`);
      const ready = new Function(`return (${d})()`);
      const t = performance.now();
      run();
      while (!ready()) {
        if (performance.now() - t > 8000) throw new Error(`Never happened: ${d}`);
        await new Promise(requestAnimationFrame);
      }
      return Math.round(performance.now() - t);
    },
    [String(act), String(done)],
  );

let app = await launch();
result.firstStartMs = app.openedIn;
await app.close();
result.startsMs = [];
for (let i = 0; i < 5; i++) {
  app = await launch({ fresh: false });
  result.startsMs.push(app.openedIn);
  if (i < 4) await app.close();
}
result.startMs = middle(result.startsMs);
const { page } = app;
await wait(5000);
result.idle = memory(app.child.pid);
await page.getByRole("button", { name: "Open the sample project" }).click();
await page.getByText("Before you begin").first().waitFor();

const places = [];
for (let i = 0; i < 4; i++) {
  for (const [name, text] of [
    ["Memory", "Good coffee starts"],
    ["Terms", "brew group"],
    ["Projects", "Continue translating"],
    ["Translate", "Before you begin"],
  ]) {
    places.push(
      await timed(
        page,
        `() => [...document.querySelectorAll("nav button")].find((b) => b.textContent === "${name}").click()`,
        `() => document.body.innerText.includes("${text}")`,
      ),
    );
  }
}
result.changePlaceMs = { median: middle(places), most: Math.max(...places) };

const next = [];
for (let i = 0; i < 20; i++) {
  next.push(
    await timed(
      page,
      `() => { window.__was = document.querySelector("[role=row][aria-selected=true]")?.dataset.segment; document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", ctrlKey: true, bubbles: true, cancelable: true })); }`,
      `() => document.querySelector("[role=row][aria-selected=true]")?.dataset.segment !== window.__was`,
    ),
  );
}
result.nextSegmentMs = { median: middle(next), most: Math.max(...next) };

await page.getByRole("tab", { name: "Preview" }).click();
await wait(800);
result.preview = await page.evaluate(() => {
  const d = document.querySelector("iframe").contentDocument;
  return {
    words: d.body.textContent.split(/\s+/).length,
    styled: getComputedStyle(d.querySelector("h1,h2,p")).fontFamily !== "",
    headings: d.querySelectorAll("h1,h2,h3").length,
  };
});
result.policy = await page.evaluate(async () => {
  const no = [];
  addEventListener("securitypolicyviolation", (e) => no.push(e.effectiveDirective));
  await fetch("https://example.com/").catch(() => {});
  const i = new Image();
  i.src = "https://example.com/a.png";
  await new Promise((r) => setTimeout(r, 500));
  return no;
});
await wait(3000);
result.working = memory(app.child.pid);
result.problems = app.problems.filter((p) => !p.includes("example.com"));
if (process.argv.includes("--shot")) await shot(page, "release");
await app.close();
console.log(JSON.stringify(result, null, 2));
