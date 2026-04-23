// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

export type NodeId = string;

export type Position = { x: number; y: number };

export type NodeState = {
  id: NodeId;
  kind: string;
  config: Record<string, unknown>;
  position: Position;
};

export type EdgeState = {
  from: NodeId;
  to: NodeId;
  /** "true" | "false" for branching out of an `if` node; absent for unconditional edges. */
  branch?: string;
};

/** Serializable workflow body — round-trips through the backend. */
export type WorkflowJson = {
  id?: string;
  name: string;
  nodes: { id: string; kind: string; config?: unknown }[];
  edges: { from: string; to: string; branch?: string | null }[];
  meta?: { positions?: Record<string, Position> } & Record<string, unknown>;
};

export type EditorSnapshot = {
  nodes: Record<NodeId, NodeState>;
  edges: EdgeState[];
};

export type EditorState = EditorSnapshot & {
  id: string | null;
  name: string;
  selectedId: NodeId | null;
  past: EditorSnapshot[];
  future: EditorSnapshot[];
};

export type EditorAction =
  | { type: "LOAD_JSON"; text: string }
  | { type: "LOAD_WORKFLOW"; workflow: WorkflowJson }
  | { type: "SET_NAME"; name: string }
  | { type: "ADD_NODE"; kind: string; position: Position; config?: Record<string, unknown> }
  | { type: "MOVE_NODE"; id: NodeId; position: Position }
  | { type: "DELETE_NODE"; id: NodeId }
  | { type: "UPDATE_CONFIG"; id: NodeId; config: Record<string, unknown> }
  | { type: "ADD_EDGE"; from: NodeId; to: NodeId; branch?: string }
  | { type: "DELETE_EDGE"; from: NodeId; to: NodeId; branch?: string }
  | { type: "SELECT"; id: NodeId | null }
  | { type: "UNDO" }
  | { type: "REDO" };
