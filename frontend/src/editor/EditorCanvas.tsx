// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Editor canvas — wraps React Flow with the workflow-editor store.
 *
 * Behavior:
 *   - Nodes are draggable; drag end commits position via `MOVE_NODE`.
 *   - Wires between handles create edges via `ADD_EDGE` (self-edges and
 *     duplicates are rejected in the reducer).
 *   - Dropping an item from the palette (mime `application/x-fortress-node-kind`)
 *     adds a node at the drop position.
 *   - When `locked` is true (e.g. during a live run), all editing interactions
 *     are disabled but drag-to-pan and status overlays remain.
 *   - Live run status is accepted via `statuses` to color node borders.
 */

import { useCallback } from "react";
import {
  Background,
  Controls,
  Handle,
  MiniMap,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Connection,
  type Edge,
  type EdgeChange,
  type Node,
  type NodeChange,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useT } from "../i18n";
import {
  badgeHexForKind,
  borderForStatus,
  paletteFor,
  statusLabel,
  statusTextClass,
  type NodeStatus,
} from "./styling";
import { NODE_KIND_MIME } from "./NodePalette";
import type { EditorState, NodeState } from "./types";

type EditorActions = {
  addNode: (kind: string, position: { x: number; y: number }) => void;
  moveNode: (id: string, position: { x: number; y: number }) => void;
  deleteNode: (id: string) => void;
  addEdge: (from: string, to: string, branch?: string) => void;
  deleteEdge: (from: string, to: string, branch?: string) => void;
  select: (id: string | null) => void;
};

type EditorCanvasProps = {
  state: EditorState;
  actions: EditorActions;
  statuses?: Record<string, NodeStatus>;
  locked?: boolean;
};

type FfNodeData = {
  nodeId: string;
  kind: string;
  status: NodeStatus;
  selected: boolean;
};

const nodeTypes = { fortress: FortressNode };

export default function EditorCanvas(props: EditorCanvasProps) {
  return (
    <ReactFlowProvider>
      <CanvasInner {...props} />
    </ReactFlowProvider>
  );
}

function CanvasInner({ state, actions, statuses = {}, locked = false }: EditorCanvasProps) {
  const { t } = useT();
  const flow = useReactFlow();

  const nodes: Node[] = Object.values(state.nodes).map((n: NodeState) => ({
    id: n.id,
    type: "fortress",
    position: n.position,
    data: {
      nodeId: n.id,
      kind: n.kind,
      status: statuses[n.id] ?? "idle",
      selected: state.selectedId === n.id,
    } satisfies FfNodeData,
    draggable: !locked,
    selectable: true,
  }));

  const edges: Edge[] = state.edges.map((e, i) => ({
    id: `${e.from}->${e.to}${e.branch ? `:${e.branch}` : ""}-${i}`,
    source: e.from,
    target: e.to,
    sourceHandle: e.branch,
    label: e.branch,
    labelStyle: {
      fill: e.branch === "true" ? "#34d399" : e.branch === "false" ? "#f87171" : "#94a3b8",
      fontSize: 10,
      fontWeight: 600,
    },
    labelBgStyle: { fill: "#0f172a" },
    animated:
      statuses[e.from] === "running" || statuses[e.to] === "running",
    style: {
      stroke:
        e.branch === "true"
          ? "#10b981"
          : e.branch === "false"
            ? "#ef4444"
            : "#475569",
      strokeWidth: 1.5,
    },
  }));

  const onNodesChange = useCallback(
    (changes: NodeChange[]) => {
      for (const c of changes) {
        if (c.type === "position" && c.position && !c.dragging) {
          actions.moveNode(c.id, c.position);
        } else if (c.type === "remove" && !locked) {
          actions.deleteNode(c.id);
        } else if (c.type === "select") {
          actions.select(c.selected ? c.id : null);
        }
      }
    },
    [actions, locked],
  );

  const onEdgesChange = useCallback(
    (changes: EdgeChange[]) => {
      if (locked) return;
      for (const c of changes) {
        if (c.type === "remove") {
          const e = state.edges.find(
            (x, i) =>
              `${x.from}->${x.to}${x.branch ? `:${x.branch}` : ""}-${i}` === c.id,
          );
          if (e) actions.deleteEdge(e.from, e.to, e.branch);
        }
      }
    },
    [actions, state.edges, locked],
  );

  const onConnect = useCallback(
    (conn: Connection) => {
      if (locked) return;
      if (!conn.source || !conn.target) return;
      // If the source is an `if` node and the user dragged from a branch
      // handle, stamp that branch onto the edge.
      const branch =
        conn.sourceHandle === "true" || conn.sourceHandle === "false"
          ? conn.sourceHandle
          : undefined;
      actions.addEdge(conn.source, conn.target, branch);
    },
    [actions, locked],
  );

  const onDragOver = useCallback((e: React.DragEvent) => {
    if (e.dataTransfer.types.includes(NODE_KIND_MIME)) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
    }
  }, []);

  const onDrop = useCallback(
    (e: React.DragEvent) => {
      if (locked) return;
      const kind = e.dataTransfer.getData(NODE_KIND_MIME);
      if (!kind) return;
      e.preventDefault();
      const position = flow.screenToFlowPosition({
        x: e.clientX,
        y: e.clientY,
      });
      actions.addNode(kind, position);
    },
    [actions, flow, locked],
  );

  return (
    <div
      className="h-96 rounded border border-slate-800 bg-slate-950/60 overflow-hidden"
      style={{ minHeight: 384 }}
      onDragOver={onDragOver}
      onDrop={onDrop}
    >
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        fitView
        fitViewOptions={{ padding: 0.2 }}
        proOptions={{ hideAttribution: true }}
        onNodesChange={onNodesChange}
        onEdgesChange={onEdgesChange}
        onConnect={onConnect}
        nodesConnectable={!locked}
        nodesDraggable={!locked}
        elementsSelectable
        deleteKeyCode={locked ? null : ["Backspace", "Delete"]}
        onPaneClick={() => actions.select(null)}
      >
        <Background color="#1e293b" gap={20} />
        <Controls showInteractive={false} />
        <MiniMap
          pannable
          zoomable
          maskColor="rgba(0,0,0,0.5)"
          nodeColor={(n) => badgeHexForKind((n.data as FfNodeData).kind)}
          style={{ background: "#0f172a", border: "1px solid #1e293b" }}
        />
      </ReactFlow>
      {locked && (
        <div className="absolute top-3 left-1/2 -translate-x-1/2 bg-amber-950/80 border border-amber-700 rounded px-3 py-1 text-xs text-amber-200 pointer-events-none">
          {t("editor.locked_during_run")}
        </div>
      )}
    </div>
  );
}

function FortressNode({ data }: NodeProps) {
  const d = data as FfNodeData;
  const pal = paletteFor(d.kind);
  const statusBorder = borderForStatus(d.status);
  const isIf = d.kind === "if";
  return (
    <div
      className={`relative rounded-md border-2 ${statusBorder} ${pal.bg} px-3 py-2 min-w-[160px] select-none ${d.selected ? "ring-2 ring-emerald-400" : ""}`}
    >
      <Handle type="target" position={Position.Left} style={{ background: "#475569" }} />
      <div className={`text-[10px] ${pal.fg} uppercase tracking-wide`}>{d.kind}</div>
      <div className="text-sm text-slate-100 font-mono truncate">{d.nodeId}</div>
      {d.status !== "idle" && (
        <div className={`mt-1 text-[10px] ${statusTextClass(d.status)}`}>
          {statusLabel(d.status)}
        </div>
      )}
      {isIf ? (
        <>
          <Handle
            id="true"
            type="source"
            position={Position.Right}
            style={{ background: "#10b981", top: "30%" }}
            title="true branch"
          />
          <Handle
            id="false"
            type="source"
            position={Position.Right}
            style={{ background: "#ef4444", top: "70%" }}
            title="false branch"
          />
          <span
            className="absolute right-3 text-[9px] font-mono text-emerald-400 pointer-events-none"
            style={{ top: "calc(30% - 6px)" }}
          >
            t
          </span>
          <span
            className="absolute right-3 text-[9px] font-mono text-red-400 pointer-events-none"
            style={{ top: "calc(70% - 6px)" }}
          >
            f
          </span>
        </>
      ) : (
        <Handle type="source" position={Position.Right} style={{ background: "#475569" }} />
      )}
    </div>
  );
}
