// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Shared visual vocabulary for the canvas and the node palette.
 * Kind-specific colors in `paletteFor`, category-based in `paletteForCategory`.
 */

import type { NodeCategory } from "./nodeCatalog";

export type NodeStatus =
  | "idle"
  | "running"
  | "succeeded"
  | "failed"
  | "awaiting"
  | "skipped";

export function paletteFor(kind: string): { bg: string; fg: string } {
  if (kind.startsWith("trigger.")) return { bg: "bg-emerald-950/60", fg: "text-emerald-300" };
  if (kind.startsWith("llm.")) return { bg: "bg-violet-950/60", fg: "text-violet-300" };
  if (kind.startsWith("vector.")) return { bg: "bg-sky-950/60", fg: "text-sky-300" };
  if (kind === "http.request") return { bg: "bg-blue-950/60", fg: "text-blue-300" };
  if (kind === "shell.exec") return { bg: "bg-amber-950/60", fg: "text-amber-300" };
  if (kind === "transform" || kind === "template")
    return { bg: "bg-cyan-950/60", fg: "text-cyan-300" };
  return { bg: "bg-slate-900/80", fg: "text-slate-400" };
}

export function paletteForCategory(cat: NodeCategory): { bg: string; fg: string } {
  switch (cat) {
    case "trigger":
      return { bg: "bg-emerald-950/60", fg: "text-emerald-300" };
    case "llm":
      return { bg: "bg-violet-950/60", fg: "text-violet-300" };
    case "vector":
      return { bg: "bg-sky-950/60", fg: "text-sky-300" };
    case "shell":
      return { bg: "bg-amber-950/60", fg: "text-amber-300" };
    case "data":
      return { bg: "bg-blue-950/60", fg: "text-blue-300" };
    default:
      return { bg: "bg-slate-900/80", fg: "text-slate-400" };
  }
}

export function badgeHexForKind(kind: string): string {
  if (kind.startsWith("trigger.")) return "#10b981";
  if (kind.startsWith("llm.")) return "#a78bfa";
  if (kind.startsWith("vector.")) return "#38bdf8";
  if (kind === "http.request") return "#3b82f6";
  if (kind === "shell.exec") return "#f59e0b";
  if (kind === "transform" || kind === "template") return "#22d3ee";
  return "#64748b";
}

export function borderForStatus(status: NodeStatus): string {
  switch (status) {
    case "running":
      return "border-emerald-400 shadow-[0_0_12px_rgba(52,211,153,0.4)] animate-pulse";
    case "succeeded":
      return "border-emerald-600";
    case "failed":
      return "border-red-500";
    case "awaiting":
      return "border-amber-400 animate-pulse";
    case "skipped":
      return "border-slate-600 border-dashed opacity-50";
    default:
      return "border-slate-700";
  }
}

export function statusTextClass(status: NodeStatus): string {
  switch (status) {
    case "running":
      return "text-emerald-300";
    case "succeeded":
      return "text-emerald-400";
    case "failed":
      return "text-red-300";
    case "awaiting":
      return "text-amber-300";
    case "skipped":
      return "text-slate-400";
    default:
      return "text-slate-500";
  }
}

export function statusLabel(status: NodeStatus): string {
  switch (status) {
    case "running":
      return "running…";
    case "succeeded":
      return "✓ ok";
    case "failed":
      return "✗ failed";
    case "awaiting":
      return "⏸ awaiting";
    case "skipped":
      return "⊘ skipped";
    default:
      return "";
  }
}
