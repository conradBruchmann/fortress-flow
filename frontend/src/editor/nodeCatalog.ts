// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/** JSON Schema subset used by the Fortress Flow editor. Intentionally loose
 *  — we only read well-known keys and fall back to a text input for the rest.
 */
export type NodeSchema = {
  type?: string;
  title?: string;
  description?: string;
  properties?: Record<string, PropertySchema>;
  required?: string[];
  additionalProperties?: boolean | PropertySchema;
};

export type PropertySchema = {
  type?: string | string[];
  title?: string;
  description?: string;
  default?: unknown;
  enum?: unknown[];
  minimum?: number;
  maximum?: number;
  minLength?: number;
  format?: string;
  "x-ff-widget"?: "jinja" | "jq" | "credential" | "json";
  properties?: Record<string, PropertySchema>;
  required?: string[];
  additionalProperties?: boolean | PropertySchema;
  items?: PropertySchema;
};

export type NodeCategory = "trigger" | "data" | "llm" | "vector" | "shell" | "other";

export type NodeDescriptor = {
  kind: string;
  category: NodeCategory;
  schema: NodeSchema;
  requires_approval: boolean;
};

/** Fetches the catalog of available node kinds from the backend. */
export async function fetchNodeCatalog(): Promise<NodeDescriptor[]> {
  const res = await fetch("/api/node-kinds");
  if (!res.ok) throw new Error(`GET /api/node-kinds → ${res.status}`);
  const body = (await res.json()) as { kinds: NodeDescriptor[] };
  return body.kinds ?? [];
}

/** UI ordering for the palette — intentional: triggers top, data middle,
 *  action-heavy tools (shell, LLM) lower.
 */
export const CATEGORY_ORDER: NodeCategory[] = [
  "trigger",
  "data",
  "llm",
  "vector",
  "shell",
  "other",
];

export function groupByCategory(
  descriptors: NodeDescriptor[],
): Record<NodeCategory, NodeDescriptor[]> {
  const out: Record<NodeCategory, NodeDescriptor[]> = {
    trigger: [],
    data: [],
    llm: [],
    vector: [],
    shell: [],
    other: [],
  };
  for (const d of descriptors) out[d.category].push(d);
  return out;
}
