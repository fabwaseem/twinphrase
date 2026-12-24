// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { focusEditor } from "@/features/translate/Editor";
import { CorrectionsDialog } from "@/features/versions/Corrections";
import { ExistingDialog } from "@/features/versions/Existing";
import { VersionDialog } from "@/features/versions/Version";
import { show, useStore } from "@/lib/store";
import { CountDialog } from "./Count";
import { ExportDialog } from "./Export";
import { Palette } from "./Palette";
import { ProjectDialog } from "./ProjectDialog";
import { AddTerm, Comment, Confirm, Fill, Goto, Shortcuts, Split } from "./Small";

export function Dialogs() {
  const open = useStore((s) => s.open);
  if (!open) return null;
  // Only the dialog that is closing may clear the place, not one that was opened from it.
  const close = () => {
    if (useStore.getState().open !== open) return;
    show(null);
    // Back to the sentence, so that typing goes on where it stopped.
    if (useStore.getState().ui.place === "translate") setTimeout(focusEditor, 50);
  };
  switch (open.type) {
    case "palette":
      return <Palette onClose={close} />;
    case "shortcuts":
      return <Shortcuts onClose={close} />;
    case "project":
      return <ProjectDialog key={open.id ?? "new"} id={open.id} paths={open.paths} onClose={close} />;
    case "fill":
      return <Fill onClose={close} />;
    case "count":
      return <CountDialog project={open.project} onClose={close} />;
    case "export":
      return <ExportDialog project={open.project} file={open.file} onClose={close} />;
    case "term":
      return <AddTerm source={open.source} target={open.target} onClose={close} />;
    case "split":
      return <Split segment={open.segment} at={open.at} onClose={close} />;
    case "comment":
      return <Comment segment={open.segment} onClose={close} />;
    case "version":
      return (
        <VersionDialog
          key={open.path}
          file={open.file}
          path={open.path}
          guessed={open.guessed}
          onClose={close}
        />
      );
    case "corrections":
      return (
        <CorrectionsDialog
          key={open.path}
          file={open.file}
          path={open.path}
          guessed={open.guessed}
          onClose={close}
        />
      );
    case "existing":
      return <ExistingDialog file={open.file} onClose={close} />;
    case "goto":
      return <Goto onClose={close} />;
    case "confirm":
      return (
        <Confirm title={open.title} body={open.body} action={open.action} run={open.run} onClose={close} />
      );
  }
}
