// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { Count, Settings } from "./ipc";

/** What words cost by match level, and never less than the smallest fee when there is work. */
export function priceOf(bands: Count[], s: Pick<Settings, "rate" | "discounts" | "minimum">): number {
  const sum = bands.reduce((a, b, i) => a + (b.words * s.rate * (s.discounts[i] ?? 100)) / 100, 0);
  return sum > 0 ? Math.max(sum, s.minimum) : 0;
}
export function money(x: number, currency: string, digits = 2): string {
  try {
    return new Intl.NumberFormat("en", {
      style: "currency",
      currency,
      minimumFractionDigits: 2,
      maximumFractionDigits: digits,
    }).format(x);
  } catch {
    return `${x.toFixed(2)} ${currency}`;
  }
}
/** A number as people type it, with a point or a comma. */
export const amount = (text: string): number | null => {
  const v = Number(text.trim().replace(",", "."));
  return text.trim() && Number.isFinite(v) && v >= 0 ? v : null;
};
