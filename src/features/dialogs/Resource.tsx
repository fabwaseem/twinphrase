// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useState } from "react";
import { Button, Check, Dialog, Field, LanguagePicker, Problem } from "@/components/ui";
import { type AppError, ipc } from "@/lib/ipc";
import { asError, refresh, useProject } from "@/lib/store";

const END = { memory: "memory", "term base": "terms" };

/** Name and languages of a new memory or term base. */
export function NewResource({
  what,
  onClose,
  onMake,
}: {
  what: "memory" | "term base";
  onClose: () => void;
  onMake: (name: string, src: string, tgt: string) => Promise<number>;
}) {
  const project = useProject();
  const [name, setName] = useState(project ? `${project.client || project.name} ${END[what]}` : "");
  const [src, setSrc] = useState(project?.src ?? "");
  const [tgt, setTgt] = useState(project?.tgt ?? "");
  const [use, setUse] = useState(true);
  const fits = project && project.src === src && project.tgt === tgt;
  const [error, setError] = useState<AppError | null>(null);
  return (
    <Dialog
      title={`New ${what}`}
      onClose={onClose}
      width={440}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" type="submit" form="new-resource" disabled={!name.trim() || !src || !tgt}>
            Create {what}
          </Button>
        </>
      }
    >
      <form
        id="new-resource"
        className="grid gap-4"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            const id = await onMake(name, src, tgt);
            if (fits && use) {
              const more =
                what === "memory"
                  ? { memories: [...project.memories, { id, writes: true, penalty: 0 }] }
                  : { termbases: [...project.termbases, id] };
              await ipc.updateProject(project.id, { ...project, ...more });
              await refresh("projects", "memories", "termbases");
            }
            onClose();
          } catch (x) {
            setError(asError(x));
          }
        }}
      >
        <Field label="Name">
          {(id) => (
            <input id={id} className="control" value={name} onChange={(e) => setName(e.target.value)} />
          )}
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Source language">
            {(id) => <LanguagePicker id={id} value={src} onChange={setSrc} />}
          </Field>
          <Field label="Target language">
            {(id) => <LanguagePicker id={id} value={tgt} onChange={setTgt} />}
          </Field>
        </div>
        {fits && (
          <Check checked={use} onChange={setUse}>
            Use it in “{project.name}”
          </Check>
        )}
        {error && <Problem error={error} />}
      </form>
    </Dialog>
  );
}

export function RenameDialog({
  name: old,
  onClose,
  onRename,
}: {
  name: string;
  onClose: () => void;
  onRename: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState(old);
  const [error, setError] = useState<AppError | null>(null);
  return (
    <Dialog
      title="Rename"
      onClose={onClose}
      width={400}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="solid" type="submit" form="rename" disabled={!name.trim()}>
            Rename
          </Button>
        </>
      }
    >
      <form
        id="rename"
        className="grid gap-3"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            await onRename(name);
            onClose();
          } catch (x) {
            setError(asError(x));
          }
        }}
      >
        <Field label="Name">
          {(id) => (
            <input
              id={id}
              className="control"
              value={name}
              onFocus={(e) => e.target.select()}
              onChange={(e) => setName(e.target.value)}
            />
          )}
        </Field>
        {error && <Problem error={error} />}
      </form>
    </Dialog>
  );
}
