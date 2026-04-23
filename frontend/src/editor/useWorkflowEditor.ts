// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import { useCallback, useMemo, useReducer } from "react";
import { initialState, reducer, serialize } from "./reducer";
import type { EditorAction, EditorState, Position, WorkflowJson } from "./types";

/**
 * React binding over the pure reducer. The reducer and its tests live in
 * `reducer.ts` — this file only holds the dispatch wrappers a component
 * needs, so business logic stays framework-free.
 */
export function useWorkflowEditor(initial?: WorkflowJson) {
  const [state, dispatch] = useReducer(
    reducer,
    initial,
    (wf): EditorState =>
      wf ? reducer(initialState, { type: "LOAD_WORKFLOW", workflow: wf }) : initialState,
  );

  const actions = useMemo(
    () => ({
      loadJson: (text: string) => dispatch({ type: "LOAD_JSON", text }),
      loadWorkflow: (workflow: WorkflowJson) =>
        dispatch({ type: "LOAD_WORKFLOW", workflow }),
      setName: (name: string) => dispatch({ type: "SET_NAME", name }),
      addNode: (kind: string, position: Position, config?: Record<string, unknown>) =>
        dispatch({ type: "ADD_NODE", kind, position, config }),
      moveNode: (id: string, position: Position) =>
        dispatch({ type: "MOVE_NODE", id, position }),
      deleteNode: (id: string) => dispatch({ type: "DELETE_NODE", id }),
      updateConfig: (id: string, config: Record<string, unknown>) =>
        dispatch({ type: "UPDATE_CONFIG", id, config }),
      addEdge: (from: string, to: string, branch?: string) =>
        dispatch({ type: "ADD_EDGE", from, to, branch }),
      deleteEdge: (from: string, to: string, branch?: string) =>
        dispatch({ type: "DELETE_EDGE", from, to, branch }),
      select: (id: string | null) => dispatch({ type: "SELECT", id }),
      undo: () => dispatch({ type: "UNDO" }),
      redo: () => dispatch({ type: "REDO" }),
    }),
    [],
  );

  const serializeJson = useCallback(
    () => JSON.stringify(serialize(state), null, 2),
    [state],
  );

  return { state, actions, dispatch: dispatch as React.Dispatch<EditorAction>, serializeJson };
}
