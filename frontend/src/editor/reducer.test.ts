// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import { describe, expect, it } from "vitest";
import { freshId, hasPositions, initialState, reducer, serialize } from "./reducer";
import type { EditorAction, EditorState, WorkflowJson } from "./types";

const at = (x: number, y: number) => ({ x, y });

function apply(state: EditorState, ...actions: EditorAction[]): EditorState {
  return actions.reduce((s, a) => reducer(s, a), state);
}

describe("reducer — node ops", () => {
  it("adds a node, assigns a unique id, selects it", () => {
    const s = apply(initialState, {
      type: "ADD_NODE",
      kind: "http.request",
      position: at(10, 20),
    });
    expect(Object.keys(s.nodes)).toEqual(["http_request_1"]);
    expect(s.selectedId).toBe("http_request_1");
    expect(s.nodes.http_request_1.position).toEqual({ x: 10, y: 20 });
  });

  it("allocates fresh ids when the same kind is added twice", () => {
    const s = apply(
      initialState,
      { type: "ADD_NODE", kind: "http.request", position: at(0, 0) },
      { type: "ADD_NODE", kind: "http.request", position: at(0, 0) },
    );
    expect(Object.keys(s.nodes).sort()).toEqual([
      "http_request_1",
      "http_request_2",
    ]);
  });

  it("deletes a node and its incident edges", () => {
    const s1 = apply(
      initialState,
      { type: "ADD_NODE", kind: "trigger.manual", position: at(0, 0) },
      { type: "ADD_NODE", kind: "log", position: at(100, 0) },
    );
    const s2 = apply(s1, {
      type: "ADD_EDGE",
      from: "trigger_manual_1",
      to: "log_1",
    });
    expect(s2.edges).toHaveLength(1);
    const s3 = apply(s2, { type: "DELETE_NODE", id: "log_1" });
    expect(Object.keys(s3.nodes)).toEqual(["trigger_manual_1"]);
    expect(s3.edges).toHaveLength(0);
  });

  it("UPDATE_CONFIG replaces the config object", () => {
    const s1 = apply(initialState, {
      type: "ADD_NODE",
      kind: "log",
      position: at(0, 0),
    });
    const s2 = apply(s1, {
      type: "UPDATE_CONFIG",
      id: "log_1",
      config: { message: "hi", level: "warn" },
    });
    expect(s2.nodes.log_1.config).toEqual({ message: "hi", level: "warn" });
  });

  it("MOVE_NODE does not pollute the undo history", () => {
    const s1 = apply(initialState, {
      type: "ADD_NODE",
      kind: "log",
      position: at(0, 0),
    });
    const pastLen = s1.past.length;
    const s2 = apply(s1, { type: "MOVE_NODE", id: "log_1", position: at(5, 5) });
    expect(s2.past.length).toBe(pastLen);
    expect(s2.nodes.log_1.position).toEqual({ x: 5, y: 5 });
  });
});

describe("reducer — edges", () => {
  it("rejects self-edges and duplicates", () => {
    const s1 = apply(
      initialState,
      { type: "ADD_NODE", kind: "log", position: at(0, 0) },
      { type: "ADD_NODE", kind: "log", position: at(0, 0) },
    );
    const s2 = apply(
      s1,
      { type: "ADD_EDGE", from: "log_1", to: "log_1" },
      { type: "ADD_EDGE", from: "log_1", to: "log_2" },
      { type: "ADD_EDGE", from: "log_1", to: "log_2" },
    );
    expect(s2.edges).toEqual([{ from: "log_1", to: "log_2" }]);
  });

  it("distinguishes edges by branch — same (from,to) with different branch is allowed", () => {
    const s1 = apply(
      initialState,
      { type: "ADD_NODE", kind: "if", position: at(0, 0) },
      { type: "ADD_NODE", kind: "log", position: at(0, 0) },
    );
    const s2 = apply(
      s1,
      { type: "ADD_EDGE", from: "if_1", to: "log_1", branch: "true" },
      { type: "ADD_EDGE", from: "if_1", to: "log_1", branch: "false" },
    );
    expect(s2.edges).toEqual([
      { from: "if_1", to: "log_1", branch: "true" },
      { from: "if_1", to: "log_1", branch: "false" },
    ]);
  });

  it("DELETE_EDGE only removes the matching branch variant", () => {
    const s1 = apply(
      initialState,
      { type: "ADD_NODE", kind: "if", position: at(0, 0) },
      { type: "ADD_NODE", kind: "log", position: at(0, 0) },
      { type: "ADD_EDGE", from: "if_1", to: "log_1", branch: "true" },
      { type: "ADD_EDGE", from: "if_1", to: "log_1", branch: "false" },
    );
    const s2 = apply(s1, {
      type: "DELETE_EDGE",
      from: "if_1",
      to: "log_1",
      branch: "true",
    });
    expect(s2.edges).toEqual([
      { from: "if_1", to: "log_1", branch: "false" },
    ]);
  });

  it("DELETE_EDGE removes the matching edge only", () => {
    const s1 = apply(
      initialState,
      { type: "ADD_NODE", kind: "a", position: at(0, 0) },
      { type: "ADD_NODE", kind: "b", position: at(0, 0) },
      { type: "ADD_NODE", kind: "c", position: at(0, 0) },
      { type: "ADD_EDGE", from: "a_1", to: "b_1" },
      { type: "ADD_EDGE", from: "a_1", to: "c_1" },
    );
    const s2 = apply(s1, { type: "DELETE_EDGE", from: "a_1", to: "b_1" });
    expect(s2.edges).toEqual([{ from: "a_1", to: "c_1" }]);
  });
});

describe("reducer — undo/redo", () => {
  it("UNDO reverts the last structural mutation, REDO re-applies it", () => {
    const s1 = apply(initialState, {
      type: "ADD_NODE",
      kind: "log",
      position: at(0, 0),
    });
    expect(Object.keys(s1.nodes)).toEqual(["log_1"]);

    const s2 = apply(s1, { type: "UNDO" });
    expect(Object.keys(s2.nodes)).toEqual([]);
    expect(s2.future).toHaveLength(1);

    const s3 = apply(s2, { type: "REDO" });
    expect(Object.keys(s3.nodes)).toEqual(["log_1"]);
    expect(s3.future).toHaveLength(0);
  });

  it("a new mutation after UNDO clears the future stack", () => {
    const s = apply(
      initialState,
      { type: "ADD_NODE", kind: "a", position: at(0, 0) },
      { type: "UNDO" },
      { type: "ADD_NODE", kind: "b", position: at(0, 0) },
    );
    expect(Object.keys(s.nodes)).toEqual(["b_1"]);
    expect(s.future).toHaveLength(0);
  });
});

describe("serialize / load", () => {
  it("round-trips nodes, edges, and positions via meta.positions", () => {
    const s = apply(
      initialState,
      { type: "ADD_NODE", kind: "trigger.manual", position: at(0, 0) },
      { type: "ADD_NODE", kind: "log", position: at(220, 0) },
      { type: "ADD_EDGE", from: "trigger_manual_1", to: "log_1" },
      { type: "UPDATE_CONFIG", id: "log_1", config: { message: "hello" } },
      { type: "SET_NAME", name: "round-trip" },
    );
    const json = JSON.stringify(serialize(s));
    const loaded = apply(initialState, { type: "LOAD_JSON", text: json });
    expect(loaded.name).toBe("round-trip");
    expect(Object.keys(loaded.nodes).sort()).toEqual([
      "log_1",
      "trigger_manual_1",
    ]);
    expect(loaded.nodes.log_1.config).toEqual({ message: "hello" });
    expect(loaded.nodes.log_1.position).toEqual({ x: 220, y: 0 });
    expect(loaded.edges).toEqual([
      { from: "trigger_manual_1", to: "log_1" },
    ]);
  });

  it("LOAD_JSON with invalid JSON leaves the state untouched", () => {
    const s1 = apply(initialState, {
      type: "ADD_NODE",
      kind: "log",
      position: at(0, 0),
    });
    const s2 = apply(s1, { type: "LOAD_JSON", text: "not-json{" });
    expect(s2).toBe(s1);
  });

  it("LOAD_WORKFLOW drops dangling edges referencing missing nodes", () => {
    const wf: WorkflowJson = {
      name: "mixed",
      nodes: [
        { id: "a", kind: "log" },
        { id: "b", kind: "log" },
      ],
      edges: [
        { from: "a", to: "b" },
        { from: "a", to: "ghost" },
      ],
    };
    const s = apply(initialState, { type: "LOAD_WORKFLOW", workflow: wf });
    expect(s.edges).toEqual([{ from: "a", to: "b" }]);
  });
});

describe("helpers", () => {
  it("freshId normalizes dots to underscores", () => {
    expect(freshId({}, "http.request")).toBe("http_request_1");
    expect(freshId({}, "llm.stream")).toBe("llm_stream_1");
  });

  it("hasPositions treats {0,0}-only as unpositioned", () => {
    expect(
      hasPositions({
        name: "x",
        nodes: [{ id: "a", kind: "log" }],
        edges: [],
        meta: { positions: { a: { x: 0, y: 0 } } },
      }),
    ).toBe(false);
    expect(
      hasPositions({
        name: "x",
        nodes: [{ id: "a", kind: "log" }],
        edges: [],
        meta: { positions: { a: { x: 10, y: 20 } } },
      }),
    ).toBe(true);
  });
});
