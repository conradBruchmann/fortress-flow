// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import dagre from "dagre";
import type { EdgeState, NodeState, Position } from "./types";

const NODE_W = 180;
const NODE_H = 68;

/**
 * Runs Dagre over the given nodes + edges (left→right rank layout) and
 * returns fresh positions. Used when loading a workflow without
 * `meta.positions` — the editor then persists those positions on save.
 */
export function autoLayout(
  nodes: Record<string, NodeState>,
  edges: EdgeState[],
): Record<string, Position> {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: "LR", nodesep: 40, ranksep: 80, marginx: 20, marginy: 20 });
  g.setDefaultEdgeLabel(() => ({}));

  for (const id of Object.keys(nodes)) {
    g.setNode(id, { width: NODE_W, height: NODE_H });
  }
  for (const e of edges) {
    g.setEdge(e.from, e.to);
  }
  dagre.layout(g);

  const out: Record<string, Position> = {};
  for (const id of Object.keys(nodes)) {
    const p = g.node(id);
    if (p) out[id] = { x: p.x - NODE_W / 2, y: p.y - NODE_H / 2 };
  }
  return out;
}
