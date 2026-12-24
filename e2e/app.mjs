// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Starts the debug build with its own empty data folder and drives it over the debugging port.
// Nothing here touches the PC's mouse, keyboard or clipboard, or the app's normal data.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";

export const root = resolve(import.meta.dirname, "..");
export const dir = resolve(root, ".fixtures/e2e");
const [VITE, CDP] = [1442, 9342];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const up = (url) =>
  fetch(url).then(
    () => true,
    () => false,
  );

let vite;
export async function serve() {
  if (await up(`http://localhost:${VITE}`)) return;
  vite = spawn(process.execPath, ["node_modules/vite/bin/vite.js"], { cwd: root, stdio: "ignore" });
  while (!(await up(`http://localhost:${VITE}`))) await wait(200);
}
export const stopServing = () => vite?.kill();

export async function launch({ fresh = true, folder = "data", env = {} } = {}) {
  if (await up(`http://127.0.0.1:${CDP}/json/version`))
    throw new Error("Twinphrase is already running with port 9342. Close it first.");
  if (fresh) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  mkdirSync(dir, { recursive: true });
  const started = performance.now();
  const child = spawn(
    process.env.TWINPHRASE_EXE ??
      resolve(process.env.CARGO_TARGET_DIR ?? resolve(root, "src-tauri/target"), "debug/twinphrase.exe"),
    {
      env: {
        ...process.env,
        TWINPHRASE_DATA_DIR: resolve(dir, folder),
        TWINPHRASE_TEST_PICK: resolve(dir, "pick.txt"),
        ...env,
        WEBVIEW2_USER_DATA_FOLDER: resolve(dir, "webview"),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP}`,
      },
      stdio: "ignore",
    },
  );
  let browser;
  let page;
  for (let i = 0; !page; i++) {
    if (i > 150) throw new Error("The app did not open.");
    await wait(200);
    browser ??= await chromium.connectOverCDP(`http://127.0.0.1:${CDP}`).catch(() => undefined);
    page = browser
      ?.contexts()[0]
      ?.pages()
      .find((p) => p.url().includes(process.env.TWINPHRASE_EXE ? "tauri.localhost" : `:${VITE}`));
  }
  page.setDefaultTimeout(8000);
  const problems = [];
  // Tauri offers its start script to every frame. The sandbox of the preview refuses it, as it should.
  const expected = /^Blocked script execution in 'about:srcdoc'/;
  page.on("console", (m) => m.type() === "error" && !expected.test(m.text()) && problems.push(m.text()));
  page.on("pageerror", (e) => problems.push(String(e)));
  await page.getByRole("button", { name: "Settings" }).first().waitFor();
  // Copies land here instead of on the PC's clipboard.
  const stub = () =>
    Object.defineProperty(navigator.clipboard, "writeText", {
      configurable: true,
      value: async (t) => {
        window.__copied = t;
      },
    });
  await page.evaluate(stub);
  return {
    child,
    page,
    problems,
    openedIn: Math.round(performance.now() - started),
    async close() {
      const gone = new Promise((r) => child.once("exit", r));
      await page.locator("button[aria-label=Close]").first().click();
      await Promise.race([gone, wait(8000)]);
      if (child.exitCode === null) {
        child.kill();
        throw new Error("The window did not close by itself.");
      }
      await browser.close().catch(() => {});
      await wait(500);
    },
  };
}
/** What an automated check finds wrong for people who use assistive technology. */
export async function accessible(page) {
  const source = readFileSync(resolve(root, "node_modules/axe-core/axe.min.js"), "utf8");
  if (!(await page.evaluate(() => "axe" in window))) await page.evaluate(source);
  return page.evaluate(async () => {
    const r = await window.axe.run(document, {
      runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"],
      // The window is the page here, so a landmark for every loose text is not useful.
      rules: { region: { enabled: false } },
      iframes: false,
    });
    return r.violations.map(
      (v) =>
        `${v.id}: ${v.nodes
          .map((n) => `${n.target} ${n.failureSummary?.split("\n")[1]?.trim()}`)
          .slice(0, 3)
          .join(" | ")}`,
    );
  });
}
/** The next file the app asks for. Only debug builds read this. */
export const pick = (path) => writeFileSync(resolve(dir, "pick.txt"), path);
/** One JPEG of the window, small enough to keep. */
export async function shot(page, name) {
  const folder = resolve(root, "docs/screenshots");
  mkdirSync(folder, { recursive: true });
  await page.screenshot({ path: resolve(folder, `${name}.png`) });
}
export const ipc = (page, command, args) =>
  page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
/** Another size for the page, as if the window had it. */
export async function size(page, width, height, scale = 1) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor: scale,
    mobile: false,
  });
  await wait(250);
}
/** Whether text is cut off or the page is wider than its window. */
export const clipped = (page) =>
  page.evaluate(() => {
    const bad = [];
    if (document.documentElement.scrollWidth > innerWidth) bad.push("page is too wide");
    for (const e of document.querySelectorAll("button, h1, h2, h3, label, th, dt")) {
      const r = e.getBoundingClientRect();
      if (!r.width || getComputedStyle(e).visibility === "hidden") continue;
      if (
        e.scrollWidth > e.clientWidth + 1 &&
        !e.closest(".truncate, .sr-only") &&
        !e.querySelector(".truncate") &&
        getComputedStyle(e).display !== "inline"
      )
        bad.push(`cut: ${e.textContent?.slice(0, 40)}`);
      if ((r.right > innerWidth + 1 || r.left < -1) && !e.closest("[data-allow-scroll]"))
        bad.push(`outside: ${e.textContent?.slice(0, 40)}`);
    }
    return bad;
  });
