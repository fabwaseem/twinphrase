// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { cx } from "@/components/ui";
import { show, useProject, useStore } from "@/lib/store";

/** The maximise button is covered by a small system window, which reports its state here. */
function useMaximize() {
  const [maximized, setMaximized] = useState(false);
  const [state, setState] = useState("idle");
  useEffect(() => {
    const w = getCurrentWindow();
    const read = () => void w.isMaximized().then(setMaximized);
    read();
    const stops = [w.onResized(read), listen<string>("maximize-button", (e) => setState(e.payload))];
    return () => {
      for (const s of stops) void s.then((f) => f());
    };
  }, []);
  return { maximized, state };
}
const button =
  "grid h-9 w-[46px] shrink-0 place-items-center text-ink-2 hover:bg-press hover:text-ink active:bg-rule";

export function Mark() {
  return (
    <svg
      width="18"
      height="14"
      viewBox="0 0 18 14"
      fill="none"
      aria-hidden="true"
      className="pointer-events-none shrink-0"
    >
      <path
        d="M9 2.2C7 .9 4 .7 1 1.4v10.4c3-.7 6-.5 8 .8 2-1.3 5-1.5 8-.8V1.4C14 .7 11 .9 9 2.2z"
        stroke="var(--ink)"
        strokeWidth="1.2"
      />
      <path
        d="M3.4 6.3h1.8c2.6 0 4.9 1.7 7.5 1.7h1.9"
        stroke="var(--vermilion)"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function TitleBar() {
  const w = getCurrentWindow();
  const { maximized, state } = useMaximize();
  const project = useProject();
  const place = useStore((s) => s.ui.place);
  const busy = useStore((s) => s.open !== null);
  return (
    <header data-tauri-drag-region className="flex h-9 shrink-0 items-center pl-3.5">
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2.5">
        <Mark />
        <span data-tauri-drag-region className="font-semibold">
          Twinphrase
        </span>
        {project && place === "translate" && (
          <span data-tauri-drag-region className="ml-2 truncate text-ink-2">
            {project.name}
          </span>
        )}
      </div>
      <button
        type="button"
        className="flex h-6 w-72 shrink items-center justify-between gap-2 rounded-m border border-rule bg-page px-2.5 text-12 text-ink-3 hover:border-edge hover:text-ink-2"
        disabled={busy}
        onClick={() => show({ type: "palette" })}
      >
        <span className="truncate">Find a command or project</span>
        <span className="kbd">Ctrl+K</span>
      </button>
      <div data-tauri-drag-region className="h-full flex-1" />
      <button type="button" aria-label="Minimize" className={button} onClick={() => void w.minimize()}>
        <svg width="10" height="10" aria-hidden="true">
          <path d="M0 5.5h10" stroke="currentColor" />
        </svg>
      </button>
      <button
        type="button"
        aria-label={maximized ? "Restore" : "Maximize"}
        className={cx(
          button,
          state === "hover" && "bg-press text-ink",
          state === "pressed" && "bg-rule text-ink",
        )}
        onClick={() => void w.toggleMaximize()}
      >
        <svg width="10" height="10" fill="none" stroke="currentColor" aria-hidden="true">
          {maximized ? <path d="M2.5 2.5v-2h7v7h-2M.5 2.5h7v7h-7z" /> : <path d="M.5.5h9v9h-9z" />}
        </svg>
      </button>
      <button
        type="button"
        aria-label="Close"
        className={cx(button, "hover:bg-[#c42b1c]! hover:text-white! active:bg-[#a52418]!")}
        onClick={() => void w.close()}
      >
        <svg width="10" height="10" stroke="currentColor" aria-hidden="true">
          <path d="M0 0l10 10M10 0L0 10" />
        </svg>
      </button>
    </header>
  );
}
