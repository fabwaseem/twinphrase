// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useCallback, useEffect, useState } from "react";
import { Button, cx, Dialog, Field, Loading, Problem } from "@/components/ui";
import { n, plural } from "@/lib/format";
import { type AppError, type Count, type FileCount, ipc, job, type Progress } from "@/lib/ipc";
import { amount, money as format, priceOf } from "@/lib/quote";
import { asError, attempt, saveSettings, say, useProjects, useSettings } from "@/lib/store";

export const BANDS = [
  "In context",
  "Repetitions",
  "100 %",
  "95 to 99 %",
  "85 to 94 %",
  "75 to 84 %",
  "50 to 74 %",
  "New",
];
const zero: Count = { segments: 0, words: 0, characters: 0 };
const add = (a: Count, b: Count): Count => ({
  segments: a.segments + b.segments,
  words: a.words + b.words,
  characters: a.characters + b.characters,
});

/** Words by how much the memories already know, and what that costs. */
export function CountDialog({ project: id, onClose }: { project: number; onClose: () => void }) {
  const project = useProjects().data?.find((p) => p.id === id);
  const s = useSettings();
  const [counts, setCounts] = useState<FileCount[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [at, setAt] = useState<Progress>({ done: 0, total: 0 });
  const [rate, setRate] = useState(() =>
    s.rate.toFixed(Math.max(2, String(s.rate).split(".")[1]?.length ?? 0)),
  );
  const [least, setLeast] = useState(s.minimum ? String(s.minimum) : "");
  const run = useCallback(() => {
    setError(null);
    setCounts(null);
    const j = job<FileCount[]>("analyse", { project: id }, setAt);
    let over = false;
    j.done.then(
      (c) => {
        over = true;
        setCounts(c);
      },
      (e) => {
        over = true;
        const x = asError(e);
        if (x.kind !== "cancelled") setError(x);
      },
    );
    return () => {
      if (!over) j.stop();
    };
  }, [id]);
  useEffect(run, [run]);
  const sums = BANDS.map((_, i) => (counts ?? []).reduce((a, f) => add(a, f.bands[i] ?? zero), zero));
  const all = sums.reduce(add, zero);
  const locked = (counts ?? []).reduce((a, f) => add(a, f.locked), zero);
  const price = (i: number) => (s.rate * (s.discounts[i] ?? 100)) / 100;
  const total = priceOf(sums, s);
  const money = (x: number) => format(x, s.currency);
  const save = async () => {
    if (!counts || !project) return;
    const path = await attempt(ipc.pickSave("quote", `${project.name} quote.html`));
    if (!path) return;
    try {
      await ipc.exportAnalysis(id, path, counts);
      say("Saved the word count.", {
        action: { label: "Show file", run: () => void attempt(ipc.reveal(path)) },
      });
      onClose();
    } catch (e) {
      setError(asError(e));
    }
  };
  return (
    <Dialog
      title="Word count and quote"
      onClose={onClose}
      width={680}
      note={
        counts &&
        `${plural(counts.length, "file")}${locked.segments ? `, without ${plural(locked.segments, "locked segment")}` : ""}`
      }
      actions={
        <Button kind="solid" disabled={!counts} onClick={() => void save()}>
          Save quote…
        </Button>
      }
    >
      {error && <Problem error={error} onRetry={run} />}
      {!counts && !error && (
        <div className="grid min-h-72 place-items-center">
          <Loading>
            {at.total ? `Counting ${n(at.done)} of ${n(at.total)} segments` : "Opening your memories"}
          </Loading>
        </div>
      )}
      {counts && (
        <>
          <div className="mb-4 flex gap-3">
            <Field label="Rate for a new word">
              {(f) => (
                <input
                  id={f}
                  inputMode="decimal"
                  className="control num w-28"
                  value={rate}
                  onChange={(e) => {
                    setRate(e.target.value);
                    const v = amount(e.target.value);
                    if (v !== null) saveSettings({ rate: v });
                  }}
                />
              )}
            </Field>
            <Field label="Smallest fee">
              {(f) => (
                <input
                  id={f}
                  inputMode="decimal"
                  className="control num w-28"
                  value={least}
                  onChange={(e) => {
                    setLeast(e.target.value);
                    const v = e.target.value.trim() ? amount(e.target.value) : 0;
                    if (v !== null) saveSettings({ minimum: v });
                  }}
                />
              )}
            </Field>
            <Field label="Currency">
              {(f) => (
                <input
                  id={f}
                  className="control w-20 uppercase"
                  maxLength={3}
                  value={s.currency}
                  onChange={(e) =>
                    saveSettings({ currency: e.target.value.toUpperCase().replace(/[^A-Z]/g, "") })
                  }
                />
              )}
            </Field>
          </div>
          <table className="num w-full border-collapse text-right">
            <thead>
              <tr className="guide border-ink border-b text-ink-2 *:py-1.5">
                <th className="text-left">Match</th>
                <th>Segments</th>
                <th>Words</th>
                <th>Characters</th>
                <th className="w-28">Of the rate</th>
                <th className="w-28">Amount</th>
              </tr>
            </thead>
            <tbody>
              {sums.map((c, i) => (
                <tr key={BANDS[i]} className={cx("border-rule border-b *:py-1", !c.segments && "text-ink-3")}>
                  <th scope="row" className="text-left font-normal">
                    {BANDS[i]}
                  </th>
                  <td>{n(c.segments)}</td>
                  <td>{n(c.words)}</td>
                  <td>{n(c.characters)}</td>
                  <td>
                    <input
                      aria-label={`Percent of the rate for ${BANDS[i]}`}
                      className="control h-6! w-12 px-1.5! text-right text-ink"
                      value={s.discounts[i] ?? 100}
                      onChange={(e) =>
                        saveSettings({
                          discounts: BANDS.map((_, k) =>
                            k === i
                              ? Math.min(100, Number(e.target.value.replace(/\D/g, "")))
                              : (s.discounts[k] ?? 100),
                          ),
                        })
                      }
                    />{" "}
                    %
                  </td>
                  <td>{money(c.words * price(i))}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr className="border-ink border-t font-semibold *:py-2">
                <th scope="row" className="text-left">
                  Total
                </th>
                <td>{n(all.segments)}</td>
                <td>{n(all.words)}</td>
                <td>{n(all.characters)}</td>
                <td />
                <td className="text-15">{money(total)}</td>
              </tr>
            </tfoot>
          </table>
        </>
      )}
    </Dialog>
  );
}
