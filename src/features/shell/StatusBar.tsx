// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Bar, Button, Cross } from "@/components/ui";
import { STATUS } from "@/features/translate/Row";
import { useSession } from "@/features/translate/session";
import { n, plural } from "@/lib/format";
import { useStore } from "@/lib/store";

/** The one place for news, progress and counts. It never covers the text. */
export function StatusBar() {
  const { notice, task } = useStore();
  const place = useStore((s) => s.ui.place);
  const list = useSession((s) => s.list);
  const active = useSession((s) => s.active);
  const now = list.find((s) => s.id === active);
  const words = (f: (s: (typeof list)[number]) => boolean) =>
    list.reduce((a, s) => a + (f(s) ? s.words : 0), 0);
  const [all, done, draft] = [words(() => true), words((s) => s.status === 2), words((s) => s.status === 1)];
  return (
    <footer className="flex h-8 shrink-0 items-center gap-4 px-3.5 text-12 text-ink-2">
      <div className="flex min-w-0 flex-1 items-center gap-2" role="status">
        {task ? (
          <>
            <span className="truncate">{task.label}</span>
            <span
              role="progressbar"
              aria-label={task.label}
              aria-valuenow={task.done}
              aria-valuemax={task.total}
              className="h-1.5 w-36 overflow-hidden rounded-full bg-press"
            >
              <span
                className="block h-full bg-vermilion transition-[width] duration-150"
                style={{ width: task.total ? `${(100 * task.done) / task.total}%` : "8%" }}
              />
            </span>
            <Button kind="quiet" className="h-6!" onClick={task.stop}>
              Stop
            </Button>
          </>
        ) : notice ? (
          <>
            {notice.bad && (
              <span
                aria-hidden="true"
                className="guide grid size-4 shrink-0 place-items-center rounded-full bg-ink text-11 text-page"
              >
                !
              </span>
            )}
            <span className="truncate text-ink" title={`${notice.text} ${notice.hint ?? ""}`}>
              {notice.text} {notice.hint && <span className="text-ink-2">{notice.hint}</span>}
            </span>
            {notice.action && (
              <Button kind="quiet" className="h-6! font-medium text-ink!" onClick={notice.action.run}>
                {notice.action.label}
              </Button>
            )}
            {notice.bad && (
              <Button
                kind="quiet"
                aria-label="Dismiss"
                className="size-6! px-0!"
                onClick={() => useStore.setState({ notice: null })}
              >
                <Cross />
              </Button>
            )}
          </>
        ) : (
          place === "translate" &&
          now && (
            <span className="truncate">
              {now.locked ? "Locked in the original file" : STATUS[now.status]}
            </span>
          )
        )}
      </div>
      {place === "translate" && list.length > 0 && (
        <div className="num flex shrink-0 items-center gap-2.5">
          <span title={`${n(done)} of ${n(all)} words confirmed in this file`}>
            {n(done)} of {plural(all, "word")}
          </span>
          <Bar done={done} draft={draft} total={all} className="w-28" />
          <span className="w-9 text-right font-semibold text-ink">
            {all ? Math.floor((100 * done) / all) : 0} %
          </span>
        </div>
      )}
    </footer>
  );
}
