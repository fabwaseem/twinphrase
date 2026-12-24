// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect } from "react";
import { useStore } from "@/lib/store";
import { commands, match } from "./commands";

const NAMES: Record<string, string> = { ArrowDown: "Down", ArrowUp: "Up", Insert: "Insert", " ": "Space" };
export function chord(e: KeyboardEvent): string {
  // The physical key counts for letters and digits, so that shortcuts work on every layout.
  const code = /^(?:Key|Digit)(.)$/.exec(e.code)?.[1];
  const key =
    e.key.length === 1 && /[a-z0-9]/i.test(e.key)
      ? e.key.toUpperCase()
      : e.key.length === 1 && /[^\x20-\x7e]/.test(e.key) && code
        ? code
        : (NAMES[e.key] ?? e.key);
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean).join("+");
}

export function useKeys() {
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.getModifierState("AltGraph")) return;
      const { open, ui, boot } = useStore.getState();
      const keys = chord(e);
      // The page is an app, not a document to reload or print by accident.
      if (["F5", "Ctrl+R", "Ctrl+P", "Ctrl+U", "F3", "F7", "Ctrl+S"].includes(keys))
        return e.preventDefault();
      if (!boot || open) return;
      const digit = /^Ctrl\+([1-9])$/.exec(keys)?.[1];
      if (digit && ui.place === "translate") {
        e.preventDefault();
        e.stopPropagation();
        return match(Number(digit) - 1);
      }
      const c = commands.find((x) => x.keys === keys && (!x.translating || ui.place === "translate"));
      if (!c) return;
      e.preventDefault();
      e.stopPropagation();
      c.run();
    };
    // Before the text editor sees the keys, because it keeps Enter for itself.
    addEventListener("keydown", on, true);
    return () => removeEventListener("keydown", on, true);
  }, []);
}
