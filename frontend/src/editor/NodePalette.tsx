// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Node palette — the left-hand sidebar of the editor. Lists every kind
 * the backend's `/api/node-kinds` endpoint reports, grouped by category
 * and sorted within each group by kind name.
 *
 * Drag payload uses the custom mime type `application/x-fortress-node-kind`
 * so unrelated droppable zones on the same page (file pickers etc.)
 * don't accidentally accept it.
 */

import { useT } from "../i18n";
import {
  CATEGORY_ORDER,
  groupByCategory,
  type NodeCategory,
  type NodeDescriptor,
} from "./nodeCatalog";
import { paletteForCategory } from "./styling";

export const NODE_KIND_MIME = "application/x-fortress-node-kind";

export default function NodePalette({
  catalog,
  disabled,
}: {
  catalog: NodeDescriptor[];
  disabled?: boolean;
}) {
  const { t } = useT();
  const groups = groupByCategory(catalog);

  return (
    <aside
      className={`w-48 shrink-0 border border-slate-800 bg-slate-950/40 rounded overflow-y-auto ${disabled ? "opacity-50 pointer-events-none" : ""}`}
      aria-label={t("editor.palette")}
    >
      <div className="p-2 text-[10px] uppercase tracking-wide text-slate-500">
        {t("editor.palette")}
      </div>
      {CATEGORY_ORDER.filter((c) => groups[c].length > 0).map((cat) => (
        <CategorySection key={cat} category={cat} items={groups[cat]} />
      ))}
    </aside>
  );
}

function CategorySection({
  category,
  items,
}: {
  category: NodeCategory;
  items: NodeDescriptor[];
}) {
  const { t } = useT();
  return (
    <div className="mb-2">
      <div className="px-2 text-[10px] uppercase tracking-wide text-slate-500">
        {t(`editor.category.${category}`)}
      </div>
      <div className="flex flex-col gap-1 px-1 mt-1">
        {items
          .slice()
          .sort((a, b) => a.kind.localeCompare(b.kind))
          .map((d) => (
            <PaletteItem key={d.kind} descriptor={d} />
          ))}
      </div>
    </div>
  );
}

function PaletteItem({ descriptor }: { descriptor: NodeDescriptor }) {
  const pal = paletteForCategory(descriptor.category);
  const title = descriptor.schema.title ?? descriptor.kind;
  return (
    <div
      draggable
      onDragStart={(e) => {
        e.dataTransfer.effectAllowed = "copy";
        e.dataTransfer.setData(NODE_KIND_MIME, descriptor.kind);
        e.dataTransfer.setData("text/plain", descriptor.kind);
      }}
      className={`${pal.bg} border border-slate-800 rounded px-2 py-1.5 cursor-grab active:cursor-grabbing select-none`}
      title={descriptor.schema.description ?? descriptor.kind}
    >
      <div className={`text-[10px] ${pal.fg} uppercase tracking-wide truncate`}>
        {descriptor.kind}
      </div>
      <div className="text-xs text-slate-200 truncate">{title}</div>
    </div>
  );
}
