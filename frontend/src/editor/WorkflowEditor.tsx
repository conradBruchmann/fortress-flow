// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * WorkflowEditor — assembles the palette, canvas, and config panel around a
 * single `useWorkflowEditor` store, and keeps the store in two-way sync
 * with the parent-owned workflow-JSON string.
 *
 * Sync strategy:
 *   - Parent owns `wfText`; the editor owns the structural store.
 *   - `lastSerializedRef` records the most recent serialization we produced.
 *     When `wfText` changes and doesn't match it, we treat the change as
 *     *external* (loaded from the planner, the workflow list, or a manual
 *     edit in the JSON textarea) and reload the editor. Otherwise it's our
 *     own echo and we skip.
 *   - When we load a workflow that lacks `meta.positions`, we run Dagre
 *     once to give it a readable layout. Those positions then persist on
 *     subsequent saves.
 */

import { useEffect, useMemo, useRef, useState } from "react";
import { autoLayout } from "./autoLayout";
import ConfigPanel from "./ConfigPanel";
import EditorCanvas from "./EditorCanvas";
import NodePalette from "./NodePalette";
import {
  fetchNodeCatalog,
  type NodeDescriptor,
} from "./nodeCatalog";
import { hasPositions } from "./reducer";
import type { NodeStatus } from "./styling";
import type { Position, WorkflowJson } from "./types";
import { useWorkflowEditor } from "./useWorkflowEditor";
import { useT } from "../i18n";

type EditorRunEvent = {
  type: string;
  node_id?: string;
  output?: unknown;
  error?: string;
  reason?: string;
};

export default function WorkflowEditor({
  wfText,
  onWfTextChange,
  events,
  running,
}: {
  wfText: string;
  onWfTextChange: (s: string) => void;
  events: EditorRunEvent[];
  running: boolean;
}) {
  const { t } = useT();
  const [catalog, setCatalog] = useState<NodeDescriptor[] | null>(null);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    fetchNodeCatalog()
      .then((c) => !cancelled && setCatalog(c))
      .catch((e: Error) => !cancelled && setCatalogError(e.message));
    return () => {
      cancelled = true;
    };
  }, []);

  const { state, actions, serializeJson } = useWorkflowEditor(undefined);
  const lastSerializedRef = useRef<string>("");
  const initializedRef = useRef(false);

  // External → editor sync.
  useEffect(() => {
    if (wfText === lastSerializedRef.current) return;
    try {
      const wf = JSON.parse(wfText) as WorkflowJson;
      if (!wf || !Array.isArray(wf.nodes)) return;
      const enriched = withAutoLayoutIfMissing(wf);
      actions.loadWorkflow(enriched);
      lastSerializedRef.current = wfText;
      initializedRef.current = true;
    } catch {
      // Bad JSON: keep editor as-is so the user doesn't lose work.
    }
  }, [wfText, actions]);

  // Editor → external sync (skips the first render before external text lands).
  useEffect(() => {
    if (!initializedRef.current) return;
    const s = serializeJson();
    if (s !== lastSerializedRef.current) {
      lastSerializedRef.current = s;
      onWfTextChange(s);
    }
  }, [state, serializeJson, onWfTextChange]);

  const statuses = useMemo(() => deriveStatuses(events), [events]);
  const lastResults = useMemo(() => deriveLastResults(events), [events]);
  const selectedNode = state.selectedId ? state.nodes[state.selectedId] : null;
  const selectedResult = selectedNode ? lastResults[selectedNode.id] : undefined;
  const catalogByKind = useMemo(() => {
    const map: Record<string, NodeDescriptor> = {};
    for (const d of catalog ?? []) map[d.kind] = d;
    return map;
  }, [catalog]);

  // Global Cmd/Ctrl+Z (undo) and Cmd/Ctrl+Shift+Z (redo). Skipped while
  // focus is inside an editable field so we don't swallow the native undo.
  useEffect(() => {
    if (running) return;
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || target?.isContentEditable) return;
      const meta = e.metaKey || e.ctrlKey;
      if (!meta) return;
      if (e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) actions.redo();
        else actions.undo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [actions, running]);

  return (
    <div>
      {catalogError && (
        <div className="mb-2 text-xs text-red-400">
          {t("editor.catalog_error")}: {catalogError}
        </div>
      )}
      <div className="flex items-start gap-3">
        <NodePalette catalog={catalog ?? []} disabled={running} />
        <div className="flex-1 min-w-0 relative">
          <EditorCanvas
            state={state}
            actions={actions}
            statuses={statuses}
            locked={running}
          />
        </div>
        {selectedNode && (
          <ConfigPanel
            node={selectedNode}
            descriptor={catalogByKind[selectedNode.kind]}
            lastResult={selectedResult}
            onChange={(cfg) => actions.updateConfig(selectedNode.id, cfg)}
            onDelete={() => actions.deleteNode(selectedNode.id)}
          />
        )}
      </div>
      <div className="mt-2 flex items-center gap-3 text-xs text-slate-500">
        <button
          onClick={actions.undo}
          disabled={running || state.past.length === 0}
          className="disabled:opacity-40 hover:text-slate-200"
          title={t("editor.undo_hint")}
        >
          ↶ {t("editor.undo")}
        </button>
        <button
          onClick={actions.redo}
          disabled={running || state.future.length === 0}
          className="disabled:opacity-40 hover:text-slate-200"
          title={t("editor.redo_hint")}
        >
          ↷ {t("editor.redo")}
        </button>
        <span className="ml-auto">
          {Object.keys(state.nodes).length} {t("editor.nodes")} ·{" "}
          {state.edges.length} {t("editor.edges")}
        </span>
      </div>
    </div>
  );
}

function withAutoLayoutIfMissing(wf: WorkflowJson): WorkflowJson {
  if (hasPositions(wf)) return wf;
  const fakeNodes: Record<string, { id: string; kind: string; config: Record<string, unknown>; position: Position }> = {};
  for (const n of wf.nodes ?? []) {
    fakeNodes[n.id] = {
      id: n.id,
      kind: n.kind,
      config: (n.config ?? {}) as Record<string, unknown>,
      position: { x: 0, y: 0 },
    };
  }
  const positions = autoLayout(
    fakeNodes,
    (wf.edges ?? []).map((e) => ({ from: e.from, to: e.to })),
  );
  return { ...wf, meta: { ...(wf.meta ?? {}), positions } };
}

function deriveStatuses(events: EditorRunEvent[]): Record<string, NodeStatus> {
  const out: Record<string, NodeStatus> = {};
  for (const ev of events) {
    if (!ev.node_id) continue;
    if (ev.type === "node_started") out[ev.node_id] = "running";
    else if (ev.type === "node_succeeded") out[ev.node_id] = "succeeded";
    else if (ev.type === "node_failed") out[ev.node_id] = "failed";
    else if (ev.type === "awaiting_approval") out[ev.node_id] = "awaiting";
    else if (ev.type === "node_skipped") out[ev.node_id] = "skipped";
  }
  return out;
}

export type NodeLastResult =
  | { kind: "succeeded"; output: unknown }
  | { kind: "failed"; error: string }
  | { kind: "skipped"; reason: string };

function deriveLastResults(
  events: EditorRunEvent[],
): Record<string, NodeLastResult> {
  const out: Record<string, NodeLastResult> = {};
  for (const ev of events) {
    if (!ev.node_id) continue;
    if (ev.type === "node_succeeded") {
      out[ev.node_id] = { kind: "succeeded", output: ev.output };
    } else if (ev.type === "node_failed") {
      out[ev.node_id] = { kind: "failed", error: ev.error ?? "" };
    } else if (ev.type === "node_skipped") {
      out[ev.node_id] = { kind: "skipped", reason: ev.reason ?? "" };
    } else if (ev.type === "node_started") {
      delete out[ev.node_id];
    }
  }
  return out;
}
