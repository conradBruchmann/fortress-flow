// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Pure reducer + helpers for the workflow editor.
 *
 * Kept framework-agnostic so the state-logic can be tested with vitest
 * without a DOM, React, or `@xyflow/react` involved. A React-facing
 * `useWorkflowEditor` wraps this with `useReducer`.
 *
 * Invariants this module enforces:
 *   - Node ids are unique within a workflow.
 *   - Edges reference existing nodes.
 *   - Adding an edge that already exists is a no-op.
 *   - Deleting a node cascades to its incident edges.
 *   - Undo/redo only tracks structural mutations (nodes/edges), not the
 *     selection cursor — so `UNDO` after clicking around doesn't surprise.
 *
 * Positions:
 *   - `ADD_NODE` sets the position to whatever the caller supplies (the
 *     canvas computes screen→flow coords).
 *   - `LOAD_WORKFLOW` reads `meta.positions`. If any node has no position,
 *     a fallback layout is computed deterministically in the caller (the
 *     React layer runs Dagre; kept out of the pure reducer).
 */

import type {
  EditorAction,
  EditorSnapshot,
  EditorState,
  EdgeState,
  NodeId,
  NodeState,
  Position,
  WorkflowJson,
} from "./types";

const HISTORY_LIMIT = 20;

export const initialState: EditorState = {
  id: null,
  name: "untitled",
  nodes: {},
  edges: [],
  selectedId: null,
  past: [],
  future: [],
};

export function reducer(state: EditorState, action: EditorAction): EditorState {
  switch (action.type) {
    case "LOAD_JSON": {
      let parsed: WorkflowJson;
      try {
        parsed = JSON.parse(action.text) as WorkflowJson;
      } catch {
        return state;
      }
      return loadWorkflow(parsed);
    }
    case "LOAD_WORKFLOW":
      return loadWorkflow(action.workflow);
    case "SET_NAME":
      return { ...state, name: action.name };
    case "ADD_NODE": {
      const id = freshId(state.nodes, action.kind);
      const node: NodeState = {
        id,
        kind: action.kind,
        config: action.config ?? {},
        position: action.position,
      };
      return withSnapshot(state, {
        ...state,
        nodes: { ...state.nodes, [id]: node },
        selectedId: id,
      });
    }
    case "MOVE_NODE": {
      const existing = state.nodes[action.id];
      if (!existing) return state;
      // Position moves are frequent (drag); don't pollute undo history.
      return {
        ...state,
        nodes: {
          ...state.nodes,
          [action.id]: { ...existing, position: action.position },
        },
      };
    }
    case "DELETE_NODE": {
      if (!state.nodes[action.id]) return state;
      const { [action.id]: _removed, ...rest } = state.nodes;
      void _removed;
      const edges = state.edges.filter(
        (e) => e.from !== action.id && e.to !== action.id,
      );
      return withSnapshot(state, {
        ...state,
        nodes: rest,
        edges,
        selectedId: state.selectedId === action.id ? null : state.selectedId,
      });
    }
    case "UPDATE_CONFIG": {
      const existing = state.nodes[action.id];
      if (!existing) return state;
      return withSnapshot(state, {
        ...state,
        nodes: {
          ...state.nodes,
          [action.id]: { ...existing, config: action.config },
        },
      });
    }
    case "ADD_EDGE": {
      if (action.from === action.to) return state;
      if (!state.nodes[action.from] || !state.nodes[action.to]) return state;
      if (
        state.edges.some(
          (e) =>
            e.from === action.from &&
            e.to === action.to &&
            (e.branch ?? null) === (action.branch ?? null),
        )
      )
        return state;
      const edge: EdgeState = {
        from: action.from,
        to: action.to,
        ...(action.branch ? { branch: action.branch } : {}),
      };
      return withSnapshot(state, {
        ...state,
        edges: [...state.edges, edge],
      });
    }
    case "DELETE_EDGE":
      return withSnapshot(state, {
        ...state,
        edges: state.edges.filter(
          (e) =>
            !(
              e.from === action.from &&
              e.to === action.to &&
              (e.branch ?? null) === (action.branch ?? null)
            ),
        ),
      });
    case "SELECT":
      return { ...state, selectedId: action.id };
    case "UNDO": {
      const prev = state.past[state.past.length - 1];
      if (!prev) return state;
      const current = snapshotOf(state);
      return {
        ...state,
        ...prev,
        past: state.past.slice(0, -1),
        future: [current, ...state.future].slice(0, HISTORY_LIMIT),
        selectedId: prev.nodes[state.selectedId ?? ""] ? state.selectedId : null,
      };
    }
    case "REDO": {
      const [next, ...rest] = state.future;
      if (!next) return state;
      const current = snapshotOf(state);
      return {
        ...state,
        ...next,
        past: [...state.past, current].slice(-HISTORY_LIMIT),
        future: rest,
        selectedId: next.nodes[state.selectedId ?? ""] ? state.selectedId : null,
      };
    }
  }
}

/** Generates `<kind>_<n>` where `.` in kind is normalized to `_`. */
export function freshId(
  nodes: Record<NodeId, NodeState>,
  kind: string,
): NodeId {
  const prefix = kind.replace(/\./g, "_");
  for (let n = 1; n < 10_000; n++) {
    const candidate = `${prefix}_${n}`;
    if (!nodes[candidate]) return candidate;
  }
  throw new Error(`could not allocate id for kind ${kind}`);
}

/** Serializes editor state into a Workflow JSON the backend accepts. */
export function serialize(state: EditorState): WorkflowJson {
  const positions: Record<string, Position> = {};
  for (const node of Object.values(state.nodes)) {
    positions[node.id] = node.position;
  }
  return {
    ...(state.id ? { id: state.id } : {}),
    name: state.name,
    nodes: Object.values(state.nodes).map((n) => ({
      id: n.id,
      kind: n.kind,
      config: n.config,
    })),
    edges: state.edges.map((e) => ({
      from: e.from,
      to: e.to,
      ...(e.branch ? { branch: e.branch } : {}),
    })),
    meta: { positions },
  };
}

function loadWorkflow(wf: WorkflowJson): EditorState {
  const positions = wf.meta?.positions ?? {};
  const nodes: Record<NodeId, NodeState> = {};
  for (const n of wf.nodes ?? []) {
    nodes[n.id] = {
      id: n.id,
      kind: n.kind,
      config: (n.config ?? {}) as Record<string, unknown>,
      position: positions[n.id] ?? { x: 0, y: 0 },
    };
  }
  const edges: EdgeState[] = (wf.edges ?? [])
    .filter((e) => nodes[e.from] && nodes[e.to])
    .map((e) => ({
      from: e.from,
      to: e.to,
      ...(e.branch ? { branch: e.branch } : {}),
    }));
  return {
    id: wf.id ?? null,
    name: wf.name ?? "untitled",
    nodes,
    edges,
    selectedId: null,
    past: [],
    future: [],
  };
}

function snapshotOf(state: EditorState): EditorSnapshot {
  return { nodes: state.nodes, edges: state.edges };
}

/**
 * Commits a snapshot of the pre-change state to the undo stack before
 * applying `next`. Clears the redo stack — standard linear-history UX.
 */
function withSnapshot(prev: EditorState, next: EditorState): EditorState {
  return {
    ...next,
    past: [...prev.past, snapshotOf(prev)].slice(-HISTORY_LIMIT),
    future: [],
  };
}

/** True when a workflow has at least one non-zero position. */
export function hasPositions(wf: WorkflowJson): boolean {
  const positions = wf.meta?.positions;
  if (!positions) return false;
  return Object.values(positions).some((p) => p.x !== 0 || p.y !== 0);
}
