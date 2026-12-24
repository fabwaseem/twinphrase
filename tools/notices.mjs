// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Writes src-tauri/THIRD-PARTY-NOTICES.txt from what the app really contains, and stops if a
// licence may not be combined with the AGPL. Usage: node tools/notices.mjs
import { execSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const run = (c, cwd = root) => execSync(c, { cwd, encoding: "utf8", maxBuffer: 1 << 28 });
const TARGET = "x86_64-pc-windows-msvc";
const list = [];

const meta = JSON.parse(
  run(`cargo metadata --format-version 1 --locked --filter-platform ${TARGET}`, join(root, "src-tauri")),
);
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const walk = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  // Without what is only needed to build or to test.
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) walk(d.pkg);
};
walk(meta.resolve.root);
for (const p of meta.packages)
  if (seen.has(p.id) && p.source)
    list.push({
      name: p.name,
      version: p.version,
      licence: p.license ?? "",
      from: `https://crates.io/crates/${p.name}/${p.version}`,
      dir: dirname(p.manifest_path),
    });

for (const [licence, all] of Object.entries(JSON.parse(run("pnpm licenses list --prod --json"))))
  for (const p of all)
    p.versions.forEach((version, i) => {
      list.push({
        name: p.name,
        version,
        licence,
        from: `https://www.npmjs.com/package/${p.name}/v/${version}`,
        dir: p.paths[i],
      });
    });

list.push({
  name: "Microsoft Edge WebView2 loader",
  version: "as in webview2-com-sys",
  licence: "BSD-3-Clause",
  from: "https://www.nuget.org/packages/Microsoft.Web.WebView2",
  dir: "",
  extra: "webview2-loader.txt",
});
/** Texts from the projects themselves, for packages that leave them out. */
const EXTRA = {
  "alloc-stdlib": "alloc-stdlib.txt",
  "webview2-com": "webview2-com.txt",
  "webview2-com-macros": "webview2-com.txt",
  "webview2-com-sys": "webview2-com.txt",
};

/** One way through "A OR B" that goes with AGPL-3.0 is enough; every part of an AND counts. */
const FINE =
  /^(MIT|MIT-0|Apache-2\.0|BSD-[123]-Clause|0BSD|ISC|Zlib|Unlicense|CC0-1\.0|MPL-2\.0|Unicode-3\.0|OFL-1\.1|CDLA-Permissive-2\.0|BSL-1\.0)$/;
const fits = (l) => {
  const parts = (s, w) => {
    const out = [""];
    let depth = 0;
    for (const t of s.split(/(\(|\)|\s+)/)) {
      if (t === "(") depth++;
      if (t === ")") depth--;
      if (!depth && t === w) out.push("");
      else out[out.length - 1] += t;
    }
    return out.map((x) => x.trim());
  };
  const s = l.replace(/\s*\/\s*/g, " OR ").trim();
  const or = parts(s, "OR");
  if (or.length > 1) return or.some(fits);
  const and = parts(s, "AND");
  if (and.length > 1) return and.every(fits);
  if (/^\(.*\)$/.test(s)) return fits(s.slice(1, -1));
  return FINE.test(s.replace(/ WITH LLVM-exception$/, ""));
};
const bad = list.filter((p) => !fits(p.licence));
if (bad.length) {
  console.error(bad.map((p) => `${p.name} ${p.version}: ${p.licence || "no licence named"}`).join("\n"));
  process.exit(1);
}

const texts = new Map();
const without = [];
list.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
for (const p of list) {
  const files = existsSync(p.dir)
    ? readdirSync(p.dir).filter(
        (f) => /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(f) && !/\.(html|rs|js)$/i.test(f),
      )
    : [];
  p.texts = [];
  for (const f of files) {
    let t;
    try {
      t = readFileSync(join(p.dir, f), "utf8").replace(/\r/g, "").trim();
    } catch {
      continue;
    }
    if (!t) continue;
    if (!texts.has(t)) texts.set(t, texts.size + 1);
    p.texts.push(texts.get(t));
  }
  const extra = p.extra ?? EXTRA[p.name];
  const add = (t) => {
    if (!texts.has(t)) texts.set(t, texts.size + 1);
    p.texts.push(texts.get(t));
  };
  if (!p.texts.length && extra)
    add(
      readFileSync(join(root, "tools/licences", extra), "utf8")
        .replace(/\r/g, "")
        .trim(),
    );
  if (!p.texts.length) without.push(p);
}
// The MPL is the same text for everybody, so a package without one gets the number of another.
const mpl = [...texts].find(([t]) => t.startsWith("Mozilla Public License Version 2.0"))?.[1];
for (const p of [...without]) {
  if (p.licence !== "MPL-2.0" || !mpl) continue;
  p.texts.push(mpl);
  without.splice(without.indexOf(p), 1);
}
if (without.length) {
  console.error(`No licence text for ${without.map((p) => p.name).join(", ")}. Add it to tools/licences.`);
  process.exit(1);
}
const line = "=".repeat(78);
const out = [
  "Twinphrase contains the work of many people. Each part keeps its own licence.",
  "",
  "Parts under MPL-2.0 are used unchanged. Their source is at the address given.",
  "SQLite, https://sqlite.org, is in the public domain and part of libsqlite3-sys.",
  "The numbers name the licence texts further down.",
  "",
  ...list.map(
    (p) => `${p.name} ${p.version}\n    ${p.licence}\n    ${p.from}\n    Texts: ${p.texts.join(", ")}`,
  ),
  "",
  ...[...texts].map(([t, n]) => `${line}\nText ${n}\n${line}\n\n${t}\n`),
];
writeFileSync(join(root, "src-tauri/THIRD-PARTY-NOTICES.txt"), out.join("\n"));
console.log(`${list.length} parts, ${texts.size} different texts`);
