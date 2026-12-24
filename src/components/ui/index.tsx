// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { Combobox } from "@base-ui/react/combobox";
import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { Menu as BaseMenu } from "@base-ui/react/menu";
import { Select as BaseSelect } from "@base-ui/react/select";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { Tooltip } from "@base-ui/react/tooltip";
import {
  type ComponentProps,
  type ReactElement,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import type { AppError } from "@/lib/ipc";
import { languageName, languages } from "@/lib/languages";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

type ButtonProps = ComponentProps<"button"> & {
  kind?: "solid" | "line" | "quiet";
  tip?: string;
  keys?: string;
};
/** `solid` is the one main action of a place, `line` a normal one, `quiet` belongs in rows and bars. */
export function Button({ kind = "line", className, tip, keys, ...p }: ButtonProps) {
  const b = (
    <button
      type="button"
      {...p}
      className={cx(
        "inline-flex h-7 shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-m px-2.5 disabled:cursor-default",
        kind === "solid" &&
          "bg-ink font-medium text-page hover:not-disabled:bg-ink-2 disabled:bg-press disabled:text-ink-3",
        kind === "line" &&
          "border border-edge bg-raised hover:not-disabled:bg-hover active:not-disabled:bg-press disabled:border-rule disabled:text-ink-3",
        kind === "quiet" &&
          "text-ink-2 hover:not-disabled:bg-press hover:not-disabled:text-ink disabled:text-ink-3 disabled:opacity-60 aria-pressed:bg-press aria-pressed:text-ink",
        className,
      )}
    />
  );
  return tip ? (
    <Tip text={tip} keys={keys}>
      {b}
    </Tip>
  ) : (
    b
  );
}
export function IconButton({ label, className, keys, ...p }: Omit<ButtonProps, "tip"> & { label: string }) {
  return (
    <Button
      kind="quiet"
      aria-label={label}
      tip={label}
      keys={keys}
      {...p}
      className={cx("w-7 px-0!", className)}
    />
  );
}

export function Tip({ text, keys, children }: { text: string; keys?: string; children: ReactElement }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger render={children} />
      <Tooltip.Portal>
        <Tooltip.Positioner sideOffset={6} className="z-50">
          <Tooltip.Popup className="popup flex max-w-72 items-center gap-2 rounded-m! px-2 py-1 text-12">
            {text}
            {keys && <span className="kbd">{keys}</span>}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: (id: string) => ReactNode;
  className?: string;
}) {
  const id = useId();
  return (
    <div className={cx("grid content-start gap-1", className)}>
      <label htmlFor={id} className="text-12 font-medium text-ink-2">
        {label}
      </label>
      {children(id)}
      {hint && <p className="text-12 text-ink-3">{hint}</p>}
    </div>
  );
}

export function Check({
  checked,
  onChange,
  children,
  disabled,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  children?: ReactNode;
  disabled?: boolean;
}) {
  return (
    <label className={cx("flex min-h-6 items-start gap-2", disabled && "text-ink-3")}>
      <BaseCheckbox.Root
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
        className="mt-[3px] grid size-4 shrink-0 place-items-center rounded-s border border-edge bg-raised data-checked:border-ink data-checked:bg-ink data-disabled:opacity-50"
      >
        <BaseCheckbox.Indicator className="text-page">
          <svg width="10" height="10" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
            <path d="M1.5 5.2 4 7.7l4.6-5.6" />
          </svg>
        </BaseCheckbox.Indicator>
      </BaseCheckbox.Root>
      <span className="pt-px">{children}</span>
    </label>
  );
}
export function Switch({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <BaseSwitch.Root
      checked={checked}
      onCheckedChange={onChange}
      aria-label={label}
      disabled={disabled}
      className="flex h-[18px] w-8 shrink-0 items-center rounded-full border border-edge bg-press p-px transition-colors duration-120 data-checked:border-ink data-checked:bg-ink data-disabled:opacity-50"
    >
      <BaseSwitch.Thumb className="size-3.5 rounded-full bg-ink-2 transition-transform duration-120 data-checked:translate-x-3.5 data-checked:bg-page" />
    </BaseSwitch.Root>
  );
}

const caret = (
  <svg
    width="10"
    height="10"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.3"
    aria-hidden="true"
    className="shrink-0 text-ink-3"
  >
    <path d="m2 3.8 3 3 3-3" />
  </svg>
);
export interface Option<T extends string | number> {
  value: T;
  label: string;
}
export function Select<T extends string | number>({
  value,
  options,
  onChange,
  label,
  id,
  className,
  quiet,
}: {
  value: T | null;
  options: Option<T>[];
  onChange: (v: T) => void;
  label: string;
  id?: string;
  className?: string;
  quiet?: boolean;
}) {
  return (
    <BaseSelect.Root items={options} value={value} onValueChange={(v) => v != null && onChange(v as T)}>
      <BaseSelect.Trigger
        id={id}
        aria-label={label}
        className={cx(
          "flex h-7 min-w-0 items-center justify-between gap-2 rounded-m px-2",
          quiet ? "text-ink-2 hover:bg-press hover:text-ink" : "border border-edge bg-raised hover:bg-hover",
          className,
        )}
      >
        <BaseSelect.Value className="truncate data-placeholder:text-ink-3" placeholder="Choose" />
        <BaseSelect.Icon>{caret}</BaseSelect.Icon>
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner sideOffset={4} alignItemWithTrigger={false} className="z-50 outline-none">
          <BaseSelect.Popup className="popup max-h-[min(24rem,var(--available-height))] min-w-(--anchor-width) max-w-96 overflow-y-auto py-1">
            {options.map((o) => (
              <BaseSelect.Item key={o.value} value={o.value} className="item">
                <span className="w-3 shrink-0">
                  <BaseSelect.ItemIndicator>
                    <svg
                      width="10"
                      height="10"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.6"
                      aria-hidden="true"
                    >
                      <path d="M1.5 5.2 4 7.7l4.6-5.6" />
                    </svg>
                  </BaseSelect.ItemIndicator>
                </span>
                <BaseSelect.ItemText className="truncate">{o.label}</BaseSelect.ItemText>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}

export function LanguagePicker({
  id,
  value,
  onChange,
  disabled,
}: {
  id?: string;
  value: string;
  onChange: (code: string) => void;
  disabled?: boolean;
}) {
  const all =
    value && !languages.some((l) => l.value === value)
      ? [...languages, { value, label: languageName(value) }]
      : languages;
  return (
    <Combobox.Root
      items={all}
      value={all.find((l) => l.value === value) ?? null}
      onValueChange={(l) => l && onChange(l.value)}
      autoHighlight
      disabled={disabled}
    >
      <div className="relative">
        <Combobox.Input
          id={id}
          placeholder="Type a language"
          className="control w-full pr-7 disabled:text-ink-3"
        />
        <Combobox.Trigger
          aria-label="Show languages"
          className="absolute inset-y-0 right-0 grid w-7 place-items-center"
        >
          {caret}
        </Combobox.Trigger>
      </div>
      <Combobox.Portal>
        <Combobox.Positioner sideOffset={4} className="z-50 outline-none">
          <Combobox.Popup className="popup w-(--anchor-width) min-w-60">
            <Combobox.Empty>
              <p className="px-3 py-2 text-ink-3 empty:hidden">No language with that name.</p>
            </Combobox.Empty>
            <Combobox.List className="max-h-[min(20rem,var(--available-height))] overflow-y-auto py-1 data-empty:p-0">
              {(l: { value: string; label: string }) => (
                <Combobox.Item key={l.value} value={l} className="item justify-between">
                  <span className="truncate">{l.label}</span>
                  <span className="text-11 text-ink-3">{l.value}</span>
                </Combobox.Item>
              )}
            </Combobox.List>
          </Combobox.Popup>
        </Combobox.Positioner>
      </Combobox.Portal>
    </Combobox.Root>
  );
}

export interface Action {
  label: string;
  keys?: string;
  run: () => void;
  off?: boolean;
  /** Draws a rule above. */
  apart?: boolean;
}
export function Menu({
  trigger,
  actions,
  align = "end",
}: {
  trigger: ReactElement;
  actions: Action[];
  align?: "start" | "end";
}) {
  return (
    <BaseMenu.Root>
      <BaseMenu.Trigger render={trigger} />
      <BaseMenu.Portal>
        <BaseMenu.Positioner sideOffset={4} align={align} className="z-50 outline-none">
          <BaseMenu.Popup className="popup min-w-48 py-1">
            {actions.map((a) => (
              <div key={a.label}>
                {a.apart && <BaseMenu.Separator className="my-1 h-px bg-rule" />}
                <BaseMenu.Item className="item justify-between" disabled={a.off} onClick={a.run}>
                  {a.label}
                  {a.keys && <span className="kbd ml-6">{a.keys}</span>}
                </BaseMenu.Item>
              </div>
            ))}
          </BaseMenu.Popup>
        </BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.Root>
  );
}

export function Dialog({
  title,
  onClose,
  children,
  actions,
  width = 480,
  note,
  careful,
  tall,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  actions?: ReactNode;
  width?: number;
  /** Takes the height of the window, for long lists. */
  tall?: boolean;
  /** Starts on Cancel, for things that cannot be undone. */
  careful?: boolean;
  /** Stands at the left of the buttons. */
  note?: ReactNode;
}) {
  const [open, setOpen] = useState(true);
  const box = useRef<HTMLDivElement>(null);
  /** The first thing to fill in, or else the main button. Never the cross. */
  const first = () =>
    box.current?.querySelector<HTMLElement>(
      "[data-body] :is(input:not([type=file],[aria-hidden=true]), textarea, [role=slider], [role=combobox], [role=checkbox], button):not(:disabled)",
    ) ??
    box.current?.querySelector<HTMLElement>(
      careful ? "footer button" : "footer button:last-child:not(:disabled)",
    );
  return (
    // The title bar stays usable, so that the window can always be moved and closed.
    <BaseDialog.Root
      modal="trap-focus"
      open={open}
      onOpenChange={setOpen}
      onOpenChangeComplete={(o) => {
        if (!o) onClose();
      }}
    >
      <BaseDialog.Portal>
        <BaseDialog.Backdrop className="fixed inset-x-0 top-9 bottom-0 z-40 bg-black/25 transition-opacity duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0 dark:bg-black/50" />
        <BaseDialog.Popup
          ref={box}
          initialFocus={() => first() ?? true}
          className="popup fixed top-1/2 left-1/2 z-40 flex max-h-[calc(100vh-5.5rem)] max-w-[calc(100vw-2rem)] -translate-x-1/2 -translate-y-1/2 flex-col"
          style={{ width, height: tall ? "calc(100vh - 5.5rem)" : undefined }}
        >
          <header className="flex shrink-0 items-center justify-between gap-4 py-3 pr-3 pl-5">
            <BaseDialog.Title className="text-18 font-semibold">{title}</BaseDialog.Title>
            <BaseDialog.Close
              aria-label="Close"
              title="Close (Esc)"
              className="grid size-7 place-items-center rounded-m text-ink-2 hover:bg-press hover:text-ink"
            >
              <Cross />
            </BaseDialog.Close>
          </header>
          <div data-body className="min-h-0 flex-1 overflow-y-auto px-5 pt-0.5 pb-4">
            {children}
          </div>
          {actions && (
            <footer className="flex shrink-0 items-center justify-end gap-2 border-rule border-t px-5 py-3">
              {note && <div className="mr-auto min-w-0 text-12 text-ink-2">{note}</div>}
              {actions}
            </footer>
          )}
        </BaseDialog.Popup>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}
export const Cross = () => (
  <svg width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.3" aria-hidden="true">
    <path d="m2 2 8 8M10 2l-8 8" />
  </svg>
);

/** A problem in place, with what to do about it. */
export function Problem({
  error,
  onRetry,
  className,
}: {
  error: AppError;
  onRetry?: () => void;
  className?: string;
}) {
  return (
    <div
      role="alert"
      className={cx("flex gap-3 rounded-m border border-ink bg-raised px-3 py-2.5", className)}
    >
      <span
        aria-hidden="true"
        className="guide grid size-5 shrink-0 place-items-center rounded-full bg-ink text-12 text-page"
      >
        !
      </span>
      <div className="min-w-0 flex-1 select-text">
        <p className="font-medium">{error.message}</p>
        {error.hint && <p className="text-ink-2">{error.hint}</p>}
        {error.detail && <p className="mt-1 break-words text-12 text-ink-3">{error.detail}</p>}
      </div>
      {onRetry && <Button onClick={onRetry}>Try again</Button>}
    </div>
  );
}
export function Empty({
  title,
  page,
  children,
  action,
}: {
  title: string;
  /** It is all there is on the page. */
  page?: boolean;
  children?: ReactNode;
  action?: ReactNode;
}) {
  const Head = page ? "h1" : "h2";
  return (
    <div
      className={cx(
        "grid justify-items-start gap-2",
        // On an empty page the words stand on the left leaf of the open book.
        page
          ? "relative flex-1 content-center pr-[calc(50%+3rem)] pl-[max(2rem,5vw)] before:absolute before:inset-y-0 before:left-1/2 before:w-20 before:-translate-x-1/2 before:bg-[linear-gradient(90deg,transparent,var(--fold)_48%,transparent_50%,var(--fold)_51%,transparent)]"
          : "m-auto max-w-96 p-8",
      )}
    >
      <Head className={page ? "text-22 font-semibold" : "text-18 font-semibold"}>{title}</Head>
      <div className="text-ink-2">{children}</div>
      {action && <div className="mt-2 flex flex-wrap gap-2">{action}</div>}
    </div>
  );
}
/** Appears only if the wait is long enough to notice. */
export function Loading({ children = "Loading" }: { children?: ReactNode }) {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setOn(true), 250);
    return () => clearTimeout(t);
  }, []);
  return <p className="m-auto p-8 text-ink-3">{on ? <>{children}…</> : null}</p>;
}

/** Confirmed solid, drafts lighter, the rest open: readable without colour. */
export function Bar({
  done,
  draft,
  total,
  className,
}: {
  done: number;
  draft: number;
  total: number;
  className?: string;
}) {
  const w = (n: number) => `${total ? (100 * n) / total : 0}%`;
  return (
    <span
      role="img"
      data-meter
      aria-label={`${done} of ${total} confirmed, ${draft} drafts`}
      className={cx("flex h-1.5 overflow-hidden rounded-full bg-press", className)}
    >
      <span className="bg-ink" style={{ width: w(done) }} />
      <span className="bg-edge opacity-60" style={{ width: w(draft) }} />
    </span>
  );
}
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: Option<T>[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <fieldset aria-label={label} className="flex h-7 shrink-0 items-center gap-0.5 rounded-m bg-press p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={o.value === value}
          onClick={() => onChange(o.value)}
          className="h-6 whitespace-nowrap rounded-s px-2 text-ink-2 hover:text-ink aria-pressed:bg-raised aria-pressed:text-ink"
        >
          {o.label}
        </button>
      ))}
    </fieldset>
  );
}

/** A border between two panes that can be dragged or moved with the arrow keys. */
export function Divider({
  value,
  onChange,
  min,
  max,
  label,
  side,
}: {
  value: number;
  onChange: (n: number) => void;
  min: number;
  max: number;
  label: string;
  /** Which side of the divider the measured pane is on. */
  side: "left" | "right";
}) {
  const start = useRef<{ x: number; v: number } | null>(null);
  const sign = side === "left" ? 1 : -1;
  const set = (n: number) => onChange(Math.round(Math.min(max, Math.max(min, n))));
  return (
    // biome-ignore lint/a11y/useSemanticElements: a focusable separator is the pattern for resizable panes
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      className="relative z-10 w-px shrink-0 cursor-col-resize bg-rule before:absolute before:inset-y-0 before:-inset-x-1 hover:bg-edge focus-visible:bg-vermilion"
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        start.current = { x: e.clientX, v: value };
      }}
      onPointerMove={(e) => start.current && set(start.current.v + sign * (e.clientX - start.current.x))}
      onPointerUp={() => {
        start.current = null;
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft") set(value - sign * 16);
        if (e.key === "ArrowRight") set(value + sign * 16);
      }}
    />
  );
}
