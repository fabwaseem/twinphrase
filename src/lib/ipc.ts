// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Every call into Rust, typed by hand. Keep it in step with src-tauri/src/commands. */
import { Channel, invoke } from "@tauri-apps/api/core";

export type TagKind = "o" | "c" | "s";
export type Inline = string | [number, TagKind];
export type Seg = Inline[];
export type Range2 = [number, number];

export interface AppError {
  kind: "cancelled" | "file" | "input" | "io" | "vault" | "network" | "internal";
  message: string;
  hint?: string;
  detail?: string;
}
export type Check =
  | "missing"
  | "tags"
  | "numbers"
  | "codes"
  | "terms"
  | "forbidden"
  | "consistency"
  | "punctuation"
  | "spacing"
  | "repeated"
  | "copied"
  | "length";
export interface Settings {
  theme: "system" | "light" | "dark";
  textSize: number;
  leastMatch: number;
  insertMatch: number;
  propagate: boolean;
  skipConfirmed: boolean;
  author: string;
  checks: Check[];
  longest: number;
  spelling: boolean;
  abbreviations: string;
  rate: number;
  currency: string;
  discounts: number[];
  minimum: number;
  mtOn: boolean;
  mtProvider: string;
  mtUrl: string;
  mtRegion: string;
}
export interface Bootstrap {
  version: string;
  dataDir: string;
  settings: Settings;
  ui: string | null;
  updatesEnabled: boolean;
}
export interface FileInfo {
  id: number;
  name: string;
  format: string;
  segments: number;
  confirmed: number;
  drafts: number;
  words: number;
  confirmedWords: number;
  warnings: string[];
  /** It replaced an earlier version, which can come back. */
  updated: boolean;
  added: number;
}
export interface UsedMemory {
  id: number;
  writes: boolean;
  penalty: number;
}
export interface ProjectDraft {
  name: string;
  client: string;
  src: string;
  tgt: string;
  due: number | null;
  mt: boolean;
  memories: UsedMemory[];
  termbases: number[];
}
export interface Project extends ProjectDraft {
  id: number;
  archived: boolean;
  sample: boolean;
  created: number;
  opened: number;
  files: FileInfo[];
}
export interface FoundFile {
  path: string;
  name: string;
  size: number;
  format: string | null;
  src: string;
  tgt: string;
  problem: AppError | null;
}
export interface Preview {
  html: string;
  pictures: Record<string, Record<string, string>>;
  fixed: Record<string, Seg>;
  wrap: Record<string, [Seg, Seg]>;
  same: Record<string, number>;
  gaps: Record<string, [string, string][]>;
  css: Record<string, string>;
}
export interface Exported {
  path: string;
  segments: number;
  untranslated: number;
  drafts: number;
  warnings: string[];
}
export interface Segment {
  id: number;
  unit: number;
  sub: number;
  source: Seg;
  target: Seg;
  /** 0 new, 1 draft, 2 confirmed */
  status: number;
  origin: string;
  score: number;
  locked: boolean;
  comment: string;
  changed: number;
  words: number;
}
export interface TagInfo {
  n: number;
  label: string;
  title?: string;
  css?: string;
  optional?: boolean;
}
export interface UnitInfo {
  idx: number;
  key: string;
  tags: TagInfo[];
  note: string;
  maxLen: number | null;
}
export interface Loaded {
  segments: Segment[];
  units: UnitInfo[];
  repeated: number[];
  was: Record<string, Was>;
}
export type ChangeKind = "same" | "moved" | "format" | "changed" | "new" | "removed";
/** What a segment was in the version before. */
export interface Was {
  kind: ChangeKind;
  source: Seg;
  target: Seg;
  score: number;
  diff: Piece[];
}
export interface ChangeRow {
  number: number;
  kind: ChangeKind;
  score: number;
  words: number;
  before: string;
  after: string;
  target: string;
  diff: Piece[];
}
export interface Comparison {
  oldName: string;
  name: string;
  rows: ChangeRow[];
  /** Same, moved, format, changed, new, removed. */
  counts: Count[];
  bands: Count[];
  warnings: string[];
}
export interface Correction {
  segment: number;
  number: number;
  source: string;
  before: string;
  after: Seg;
  diff: Piece[];
}
export interface Corrections {
  name: string;
  list: Correction[];
  compared: number;
  extra: string[];
  gone: number;
}
export interface Pair {
  source: Seg;
  target: Seg;
  sure: boolean;
}
export interface Outcome {
  changed: Segment[];
  removed: number[];
  elsewhere: number;
  undo: string | null;
  redo: string | null;
  file: number | null;
}
export interface SaveSegment {
  id: number;
  target: Seg;
  origin?: string;
  score?: number;
  confirm: boolean;
}
export type Bulk = "copysource" | "clear" | "confirm" | "unconfirm";
export interface Query {
  text: string;
  side: "source" | "target";
  regex: boolean;
  case: boolean;
  whole: boolean;
}
export interface Hit {
  segment: number;
  file: number;
  count: number;
}
export interface Replaced {
  outcome: Outcome;
  count: number;
  segments: number;
  locked: number;
}
export interface FillOptions {
  least: number;
  confirmExact: boolean;
  replaceDrafts: boolean;
  mt: boolean;
}
export interface Filled {
  outcome: Outcome;
  fromMemory: number;
  fromMt: number;
  left: number;
}
export interface Piece {
  kind: "=" | "-" | "+";
  text: string;
}
export interface Match {
  entry: number;
  memory: string;
  score: number;
  source: Seg;
  target: Seg;
  diff: Piece[];
  changed: number;
  by: string;
  numbers: boolean;
}
export interface Issue {
  check: Check;
  message: string;
  at: Range2 | null;
}
export interface Link {
  kind: "term" | "number";
  state: "found" | "missing" | "forbidden";
  source: Range2 | null;
  target: Range2 | null;
  concept: number | null;
  offer: string[];
  domain: string;
  definition: string;
  note: string;
}
export interface Live {
  issues: Issue[];
  links: Link[];
}
export interface Finding {
  segment: number;
  file: number;
  number: number;
  source: string;
  target: string;
  check: Check;
  serious: boolean;
  message: string;
  ignored: boolean;
}
export interface Report {
  findings: Finding[];
  checked: number;
}
export interface Count {
  segments: number;
  words: number;
  characters: number;
}
export interface FileCount {
  id: number;
  name: string;
  bands: Count[];
  locked: Count;
}
export interface Memory {
  id: number;
  name: string;
  src: string;
  tgt: string;
  entries: number;
  projects: number;
  sample: boolean;
}
export interface MemoryRow {
  id: number;
  memory: string;
  source: Seg;
  target: Seg;
  changed: number;
  by: string;
  note: string;
}
export interface Termbase {
  id: number;
  name: string;
  src: string;
  tgt: string;
  concepts: number;
  projects: number;
  sample: boolean;
}
export interface Term {
  lang: string;
  text: string;
  status: "preferred" | "allowed" | "forbidden";
  pos: string;
}
export interface Concept {
  id: number;
  terms: Term[];
  definition: string;
  domain: string;
  note: string;
}
export interface ConceptPage {
  total: number;
  letters: [string, number][];
  concepts: Concept[];
}
export interface Progress {
  done: number;
  total: number;
}
export type PickKind =
  | "document"
  | "documents"
  | "tmx"
  | "terms"
  | "tbx"
  | "csv"
  | "quote"
  | "report"
  | "dictionary"
  | "zip"
  | "any";

let lastJob = 0;
/** Starts something long. `stop` asks it to end; the promise then fails as "cancelled". */
export function job<T>(
  command: string,
  args: Record<string, unknown>,
  tell: (p: Progress) => void,
): { done: Promise<T>; stop: () => void } {
  const id = ++lastJob;
  const events = new Channel<Progress>();
  events.onmessage = tell;
  return {
    done: invoke<T>(command, { ...args, job: id, events }),
    stop: () => void invoke("stop_job", { id }),
  };
}

export const ipc = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  saveUi: (value: string) => invoke<void>("save_ui", { value }),
  openPage: (source: boolean) => invoke<void>("open_page", { source }),
  openNotices: () => invoke<void>("open_notices"),
  openDataFolder: () => invoke<void>("open_data_folder"),
  checkUpdate: () => invoke<{ version: string; notes: string | null } | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  restart: () => invoke<void>("restart"),
  exportData: (path: string) => invoke<number>("export_data", { path }),
  restoreData: (path: string) => invoke<void>("restore_data", { path }),
  moveData: (folder: string) => invoke<void>("move_data", { folder }),

  mtStatus: () => invoke<{ keys: string[] }>("mt_status"),
  setMtKey: (provider: string, key: string) => invoke<void>("set_mt_key", { provider, key }),
  mtTest: () => invoke<string>("mt_test"),
  mtSuggest: (segment: number) => invoke<Seg>("mt_suggest", { segment }),

  spellingLanguages: () => invoke<{ windows: string[]; added: string[] }>("spelling_languages"),
  addDictionary: (path: string) => invoke<string>("add_dictionary", { path }),
  removeDictionary: (lang: string) => invoke<void>("remove_dictionary", { lang }),
  learnedWords: () => invoke<[string, string][]>("learned_words"),
  learnWord: (lang: string, word: string, on: boolean) => invoke<void>("learn_word", { lang, word, on }),
  spell: (lang: string, text: string) =>
    invoke<{ available: boolean; wrong: Range2[] }>("spell", { lang, text }),
  spellSuggest: (lang: string, word: string) => invoke<string[]>("spell_suggest", { lang, word }),

  pickOpen: (kind: PickKind) => invoke<string[]>("pick_open", { kind }),
  pickFolder: () => invoke<string | null>("pick_folder"),
  pickSave: (kind: PickKind, name: string) => invoke<string | null>("pick_save", { kind, name }),
  inspect: (paths: string[]) => invoke<FoundFile[]>("inspect_files", { paths }),
  addFile: (project: number, path: string) => invoke<number>("add_file", { project, path }),
  removeFile: (file: number) => invoke<void>("remove_file", { file }),
  applyVersion: (file: number, path: string) => invoke<number>("apply_version", { file, path }),
  revertVersion: (file: number) => invoke<number>("revert_version", { file }),
  compareCorrections: (file: number, path: string) =>
    invoke<Corrections>("compare_corrections", { file, path }),
  applyCorrections: (file: number, list: { segment: number; target: Seg }[]) =>
    invoke<Outcome>("apply_corrections", { file, list }),
  readPairs: (source: string, target: string | null, src: string, tgt: string) =>
    invoke<Pair[]>("read_pairs", { source, target, src, tgt }),
  addPairs: (memory: number, pairs: Pair[]) =>
    invoke<{ added: number; full: boolean }>("add_pairs", { memory, pairs }),
  takeTranslation: (file: number, path: string, machine: boolean) =>
    invoke<{ outcome: Outcome; filled: number; missing: number; unsure: number }>("take_translation", {
      file,
      path,
      machine,
    }),
  preview: (file: number) => invoke<Preview>("file_preview", { file }),
  exportFile: (file: number, path: string) => invoke<Exported>("export_file", { file, path }),
  reveal: (path: string) => invoke<void>("reveal_file", { path }),

  projects: () => invoke<Project[]>("projects"),
  createProject: (draft: ProjectDraft) => invoke<number>("create_project", { draft }),
  updateProject: (id: number, draft: ProjectDraft) => invoke<void>("update_project", { id, draft }),
  archiveProject: (id: number, on: boolean) => invoke<void>("archive_project", { id, on }),
  deleteProject: (id: number) => invoke<void>("delete_project", { id }),
  sampleProject: () => invoke<number>("sample_project"),
  openProject: (id: number) => invoke<void>("open_project", { id }),
  defaultMemory: (src: string, tgt: string, name: string) =>
    invoke<number>("default_memory", { src, tgt, name }),
  exportProjectTmx: (id: number, path: string) => invoke<number>("export_project_tmx", { id, path }),

  loadFile: (file: number) => invoke<Loaded>("load_file", { file }),
  save: (save: SaveSegment) => invoke<Outcome>("save_segment", { save }),
  bulk: (ids: number[], what: Bulk) => invoke<Outcome>("bulk_segments", { ids, what }),
  comment: (id: number, text: string) => invoke<Outcome>("comment_segment", { id, text }),
  split: (id: number, at: number, targetAt: number | null) =>
    invoke<Outcome>("split_segment", { id, at, targetAt }),
  join: (id: number) => invoke<Outcome>("join_segment", { id }),
  undo: (project: number, again: boolean) => invoke<Outcome>("undo", { project, again }),
  find: (project: number, file: number | null, query: Query) =>
    invoke<Hit[]>("find_text", { project, file, query }),
  replace: (project: number, file: number | null, only: number | null, query: Query, w: string) =>
    invoke<Replaced>("replace_text", { project, file, only, query, with: w }),
  matches: (segment: number) => invoke<Match[]>("matches", { segment }),
  live: (segment: number, target: Seg) => invoke<Live>("live_check", { segment, target }),
  ignoreIssue: (segment: number, message: string, on: boolean) =>
    invoke<void>("ignore_issue", { segment, message, on }),
  exportChecks: (project: number, path: string) => invoke<number>("export_checks", { project, path }),
  exportAnalysis: (project: number, path: string, counts: FileCount[]) =>
    invoke<void>("export_analysis", { project, path, counts }),

  memories: () => invoke<Memory[]>("memories"),
  createMemory: (name: string, src: string, tgt: string) =>
    invoke<number>("create_memory", { name, src, tgt }),
  renameMemory: (id: number, name: string) => invoke<void>("rename_memory", { id, name }),
  deleteMemory: (id: number) => invoke<void>("delete_memory", { id }),
  searchMemory: (a: {
    project?: number;
    memory?: number;
    query: string;
    side: "both" | "source" | "target";
    offset: number;
    limit: number;
  }) => invoke<MemoryRow[]>("search_memory", a),
  editEntry: (id: number, target: Seg) => invoke<void>("edit_entry", { id, target }),
  deleteEntries: (ids: number[]) => invoke<void>("delete_entries", { ids }),

  termbases: () => invoke<Termbase[]>("termbases"),
  createTermbase: (name: string, src: string, tgt: string) =>
    invoke<number>("create_termbase", { name, src, tgt }),
  renameTermbase: (id: number, name: string) => invoke<void>("rename_termbase", { id, name }),
  deleteTermbase: (id: number) => invoke<void>("delete_termbase", { id }),
  concepts: (base: number, query: string, offset: number, limit: number) =>
    invoke<ConceptPage>("concepts", { base, query, offset, limit }),
  saveConcept: (base: number, concept: Concept) => invoke<number>("save_concept", { base, concept }),
  deleteConcepts: (base: number, ids: number[]) => invoke<void>("delete_concepts", { base, ids }),
  importTerms: (base: number, path: string) =>
    invoke<{ added: number; known: number; skipped: number }>("import_terms", { base, path }),
  exportTerms: (base: number, path: string) => invoke<number>("export_terms", { base, path }),
};
