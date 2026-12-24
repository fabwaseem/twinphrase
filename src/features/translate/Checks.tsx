// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useMemo, useState } from "react";
import { Button, Check, cx, Empty } from "@/components/ui";
import { plural } from "@/lib/format";
import { type Finding, ipc, job, type Check as Kind, type Report } from "@/lib/ipc";
import { attempt, say, setUi, track, useProject, worked } from "@/lib/store";
import { flush, patch, useSession, visit } from "./session";

export const CHECKS: Record<Kind, string> = {
  missing: "No translation",
  tags: "Tags",
  numbers: "Numbers",
  codes: "Addresses and variables",
  terms: "Terms",
  forbidden: "Forbidden terms",
  consistency: "Consistency",
  punctuation: "Punctuation",
  spacing: "Spaces",
  repeated: "Repeated words",
  copied: "Same as the source",
  length: "Length",
};

export async function runChecks() {
  const { project } = useSession.getState();
  if (project === null) return;
  setUi({ panel: "checks" });
  await flush();
  const report = await track("Checking", (tell) => job<Report>("run_checks", { project, file: null }, tell));
  if (!report) return;
  patch({ report });
  const open = report.findings.filter((f) => !f.ignored);
  const empty = open.filter((f) => f.check === "missing").length;
  const n = open.length - empty;
  const found = n
    ? `Found ${plural(n, "point")} to look at.`
    : `Checked ${plural(report.checked, "segment")}. Nothing to look at.`;
  say(empty ? `${found} ${plural(empty, "segment has", "segments have")} no translation yet.` : found);
}

export function Checks() {
  const report = useSession((s) => s.report);
  const active = useSession((s) => s.active);
  const project = useProject();
  const [ignored, setIgnored] = useState(false);
  const groups = useMemo(() => {
    const by = new Map<Kind, Finding[]>();
    for (const f of report?.findings ?? [])
      if (ignored || !f.ignored) by.set(f.check, [...(by.get(f.check) ?? []), f]);
    const order = Object.keys(CHECKS) as Kind[];
    // What is not translated yet is no surprise, so it comes last.
    return [...by].sort(
      ([a], [b]) => Number(a === "missing") - Number(b === "missing") || order.indexOf(a) - order.indexOf(b),
    );
  }, [report, ignored]);
  if (!project) return null;
  if (!report) {
    return (
      <Empty
        title="Check before you deliver"
        action={
          <Button kind="solid" onClick={() => void runChecks()}>
            Check the project
          </Button>
        }
      >
        Finds missing tags, wrong numbers, forgotten terms, and the same sentence translated in two ways, in
        every file.
      </Empty>
    );
  }
  const off = report.findings.filter((f) => f.ignored).length;
  const ignore = async (f: Finding) => {
    if (await worked(ipc.ignoreIssue(f.segment, f.message, !f.ignored))) {
      patch({
        report: {
          ...report,
          findings: report.findings.map((x) => (x === f ? { ...f, ignored: !f.ignored } : x)),
        },
      });
    }
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-rule border-b p-3">
        <Button onClick={() => void runChecks()}>Check again</Button>
        <Button
          kind="quiet"
          disabled={!report.findings.length}
          onClick={async () => {
            const path = await attempt(ipc.pickSave("csv", `${project.name} checks.csv`));
            if (!path) return;
            const n = await attempt(ipc.exportChecks(project.id, path));
            if (n !== undefined)
              say(`Saved ${plural(n, "row")}.`, {
                action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
              });
          }}
        >
          Save as CSV…
        </Button>
        {off > 0 && (
          <span className="ml-auto text-12">
            <Check checked={ignored} onChange={setIgnored}>
              {off} ignored
            </Check>
          </span>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {!groups.length && (
          <Empty title="Nothing to look at">{plural(report.checked, "segment")} checked.</Empty>
        )}
        {groups.map(([kind, list]) => (
          <details key={kind} open={kind !== "missing"}>
            <summary className="guide sticky top-0 z-[1] flex justify-between border-rule border-b bg-page px-4 py-1.5 text-ink-2">
              {CHECKS[kind]}
              <span className="num">{list.length}</span>
            </summary>
            <ul>
              {list.slice(0, 500).map((f) => (
                <li
                  key={`${f.segment} ${f.message}`}
                  className={cx(
                    "group relative border-rule border-b hover:bg-hover",
                    f.segment === active && "bg-hover",
                    f.ignored && "text-ink-3",
                  )}
                >
                  <button
                    type="button"
                    className="grid w-full grid-cols-[34px_1fr] gap-x-2 px-3 py-2 pr-16 text-left"
                    onClick={() => void visit(f.file, f.segment)}
                  >
                    <span className="guide num pt-px text-right text-12 text-ink-3">{f.number}</span>
                    <span className="min-w-0">
                      {f.message}
                      <span className="block truncate text-12 text-ink-3">
                        {project.files.length > 1 && `${project.files.find((x) => x.id === f.file)?.name}: `}
                        {f.target || f.source}
                      </span>
                    </span>
                  </button>
                  <Button
                    kind="quiet"
                    className="absolute top-1.5 right-2 h-6! px-1.5! text-12 opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
                    onClick={() => void ignore(f)}
                  >
                    {f.ignored ? "Restore" : "Ignore"}
                  </Button>
                </li>
              ))}
            </ul>
            {list.length > 500 && (
              <p className="px-4 py-2 text-12 text-ink-3">
                Showing the first 500 of {list.length}. Save as CSV to see them all.
              </p>
            )}
          </details>
        ))}
      </div>
    </div>
  );
}
