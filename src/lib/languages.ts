// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

const CODES =
  "af am ar ar-AE ar-EG ar-SA az be bg bn bs ca cs cy da de-AT de-CH de-DE el en-AU en-CA en-GB en-IE en-IN en-US es-419 es-AR es-CO es-ES es-MX es-US et eu fa fi fil fr-BE fr-CA fr-CH fr-FR ga gl gu he hi hr hu hy id is it-CH it-IT ja ka kk km kn ko ky lb lo lt lv mk ml mn mr ms mt my nb ne nl-BE nl-NL nn pa pl ps pt-BR pt-PT ro ru si sk sl so sq sr sr-Latn sv sw ta te tg th tk tr uk ur uz vi yo zh-CN zh-HK zh-TW zu".split(
    " ",
  );
const names = new Intl.DisplayNames("en", { type: "language", languageDisplay: "standard" });
const own: Record<string, string> = {
  "zh-CN": "Chinese (Simplified, China)",
  "zh-TW": "Chinese (Traditional, Taiwan)",
  "zh-HK": "Chinese (Traditional, Hong Kong)",
};

export function languageName(code: string): string {
  if (!code) return "";
  try {
    return own[code] ?? names.of(code) ?? code;
  } catch {
    return code;
  }
}
/** "French" for `fr-FR`, for places with little room. */
export const shortName = (code: string) => languageName(code.split("-")[0] ?? code);

export interface Language {
  value: string;
  label: string;
}
export const languages: Language[] = CODES.map((value) => ({ value, label: languageName(value) })).sort(
  (a, b) => a.label.localeCompare(b.label, "en"),
);
export const isRtl = (code: string) => /^(ar|he|iw|fa|ur|ps|sd|ug|yi|ckb|dv)\b/i.test(code);
export const dirOf = (code: string) => (isRtl(code) ? "rtl" : "ltr");
/** What a file says (`fr`, `de_AT`) as one of the codes of the list. */
export function knownCode(raw: string): string {
  const code = raw.replace("_", "-");
  const same = CODES.find((c) => c.toLowerCase() === code.toLowerCase());
  if (same || !code) return same ?? "";
  const main = code.split("-")[0]?.toLowerCase() ?? "";
  const usual: Record<string, string> = { en: "en-US", pt: "pt-PT", zh: "zh-CN" };
  return (
    usual[main] ??
    CODES.find((c) => c === `${main}-${main.toUpperCase()}`) ??
    CODES.find((c) => c.split("-")[0] === main) ??
    code
  );
}
