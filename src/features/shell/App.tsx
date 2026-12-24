// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Component, type ReactNode, useEffect, useState } from "react";
import { Button, cx, Problem } from "@/components/ui";
import { Dialogs } from "@/features/dialogs";
import { MemoryPlace } from "@/features/memory/MemoryPlace";
import { Projects } from "@/features/projects/Projects";
import { Settings } from "@/features/settings/Settings";
import { TermsPlace } from "@/features/terms/TermsPlace";
import { flush } from "@/features/translate/session";
import { Translate } from "@/features/translate/Translate";
import { arrive } from "@/features/versions/actions";
import type { AppError } from "@/lib/ipc";
import { asError, go, type Place, saveUi, start, useSettings, useStore } from "@/lib/store";
import { useKeys } from "./keys";
import { StatusBar } from "./StatusBar";
import { TitleBar } from "./TitleBar";

const PLACES: { place: Place; label: string }[] = [
  { place: "projects", label: "Projects" },
  { place: "translate", label: "Translate" },
  { place: "memory", label: "Memory" },
  { place: "terms", label: "Terms" },
  { place: "settings", label: "Settings" },
];

function useTheme() {
  const { theme } = useSettings();
  useEffect(() => {
    const dark = matchMedia("(prefers-color-scheme: dark)");
    const set = () => {
      const on = theme === "dark" || (theme !== "light" && dark.matches);
      document.documentElement.dataset.theme = on ? "dark" : "light";
    };
    set();
    dark.addEventListener("change", set);
    return () => dark.removeEventListener("change", set);
  }, [theme]);
}

export function App() {
  const [error, setError] = useState<AppError | null>(null);
  const boot = useStore((s) => s.boot);
  const place = useStore((s) => s.ui.place);
  const [dropping, setDropping] = useState(false);
  useTheme();
  useKeys();
  useEffect(() => {
    const w = getCurrentWindow();
    start()
      .catch((e) => setError(asError(e)))
      .finally(() => setTimeout(() => void w.show().then(() => w.setFocus()), 30));
    const stops = [
      // What was typed in the last second is saved before the window goes.
      w.onCloseRequested(async (e) => {
        e.preventDefault();
        await Promise.race([
          Promise.all([flush(), saveUi()]).catch(() => {}),
          new Promise((r) => setTimeout(r, 3000)),
        ]);
        await w.destroy();
      }),
      getCurrentWebview().onDragDropEvent(({ payload: p }) => {
        setDropping(p.type === "enter" || p.type === "over");
        if (p.type !== "drop" || !p.paths.length) return;
        const { ui } = useStore.getState();
        const into =
          ui.place === "translate" || ui.place === "projects" ? (ui.project ?? undefined) : undefined;
        void arrive(p.paths, into, ui.place === "translate");
      }),
    ];
    const noMenu = (e: MouseEvent) => {
      if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement))
        e.preventDefault();
    };
    addEventListener("contextmenu", noMenu);
    return () => {
      removeEventListener("contextmenu", noMenu);
      for (const s of stops) void s.then((f) => f());
    };
  }, []);

  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="flex min-h-0 flex-1 pl-2">
        <main className="relative flex min-w-0 flex-1 overflow-hidden rounded-l-l border border-rule bg-page">
          {error ? (
            <Problem className="m-auto max-w-xl" error={error} onRetry={() => location.reload()} />
          ) : (
            boot && (
              <Safe key={place}>
                {place === "projects" && <Projects />}
                {place === "translate" && <Translate />}
                {place === "memory" && <MemoryPlace />}
                {place === "terms" && <TermsPlace />}
                {place === "settings" && <Settings />}
              </Safe>
            )
          )}
          {dropping && (
            <div className="pointer-events-none absolute inset-2 z-30 grid place-items-center rounded-m border-2 border-vermilion border-dashed bg-page/90 text-18 font-semibold">
              Drop the files to translate them
            </div>
          )}
        </main>
        <nav aria-label="Places" className="flex w-9 shrink-0 flex-col gap-1 pt-9 pr-1.5">
          {PLACES.map(({ place: p, label }, i) => (
            <button
              key={p}
              type="button"
              aria-current={p === place ? "page" : undefined}
              title={`${label} (Alt+${i + 1})`}
              onClick={() => go(p)}
              style={{ writingMode: "vertical-rl" }}
              className={cx(
                "guide relative -ml-px flex h-[92px] items-center justify-center rounded-r-l border border-l-0 text-13 leading-none transition-[margin] duration-120",
                p === place
                  ? "border-rule bg-page text-ink before:absolute before:inset-y-3 before:right-0 before:w-[3px] before:rounded-l-full before:bg-vermilion"
                  : "mr-1.5 border-transparent bg-press text-ink-2 hover:mr-0.5 hover:text-ink",
              )}
            >
              {label}
            </button>
          ))}
        </nav>
      </div>
      <StatusBar />
      <Dialogs />
    </div>
  );
}

/** A mistake in one place must not take the others along. */
class Safe extends Component<{ children: ReactNode }, { error: unknown }> {
  override state = { error: null as unknown };
  static getDerivedStateFromError(error: unknown) {
    return { error };
  }
  override render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="m-auto grid max-w-xl justify-items-start gap-3">
        <Problem
          error={{
            kind: "internal",
            message: "This page could not be drawn.",
            hint: "Your work is saved. Open the page again, or restart Twinphrase.",
            detail: String(this.state.error),
          }}
        />
        <Button onClick={() => this.setState({ error: null })}>Open again</Button>
      </div>
    );
  }
}
