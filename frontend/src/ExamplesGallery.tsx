// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * ExamplesGallery — modal dialog that lists every curated workflow in
 * `examples/` (via `/api/examples`) and lets the user load one into the
 * RunPanel with a single click. Removes the JSON-paste hurdle that was
 * the biggest onboarding friction.
 */

import { useEffect, useState } from "react";
import { useT } from "./i18n";

type ExampleMeta = {
  slug: string;
  title: string;
  tagline: string;
  trigger: string;
  audience: string;
  primitives: string[];
};

export default function ExamplesGallery({
  open,
  onClose,
  onLoad,
}: {
  open: boolean;
  onClose: () => void;
  onLoad: (workflowJson: string) => void;
}) {
  const { t } = useT();
  const [items, setItems] = useState<ExampleMeta[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadingSlug, setLoadingSlug] = useState<string | null>(null);
  const [filter, setFilter] = useState("");

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    fetch("/api/examples")
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((b: { examples: ExampleMeta[] }) => !cancelled && setItems(b.examples ?? []))
      .catch((e: Error) => !cancelled && setError(e.message));
    return () => {
      cancelled = true;
    };
  }, [open]);

  const filtered = (items ?? []).filter((e) => {
    if (!filter) return true;
    const q = filter.toLowerCase();
    return (
      e.title.toLowerCase().includes(q) ||
      e.tagline.toLowerCase().includes(q) ||
      e.audience.toLowerCase().includes(q) ||
      e.trigger.toLowerCase().includes(q) ||
      e.primitives.some((p) => p.toLowerCase().includes(q))
    );
  });

  const handleLoad = async (slug: string) => {
    setLoadingSlug(slug);
    try {
      const r = await fetch(`/api/examples/${slug}`);
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      const body = (await r.json()) as { workflow: unknown };
      onLoad(JSON.stringify(body.workflow, null, 2));
      onClose();
    } catch (e: unknown) {
      setError((e as Error).message);
    } finally {
      setLoadingSlug(null);
    }
  };

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4"
      onClick={onClose}
    >
      <div
        className="max-w-4xl w-full max-h-[85vh] flex flex-col rounded-lg border border-slate-700 bg-slate-900 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between p-4 border-b border-slate-800">
          <div>
            <h2 className="text-base font-medium text-slate-100">
              {t("examples.header")}
            </h2>
            <p className="text-xs text-slate-400">{t("examples.subheader")}</p>
          </div>
          <button
            onClick={onClose}
            className="text-slate-500 hover:text-slate-200 text-xl px-2 leading-none"
            aria-label="close"
          >
            ×
          </button>
        </div>

        <div className="p-3 border-b border-slate-800">
          <input
            type="text"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={t("examples.filter_placeholder")}
            className="w-full bg-slate-950 border border-slate-700 rounded px-3 py-1.5 text-sm focus:outline-none focus:border-emerald-700"
          />
        </div>

        <div className="flex-1 overflow-y-auto p-3">
          {error && (
            <div className="mb-2 text-xs text-red-300">
              {t("examples.load_error")}: {error}
            </div>
          )}
          {!items && !error && (
            <p className="text-xs text-slate-500">{t("examples.loading")}</p>
          )}
          {items && filtered.length === 0 && (
            <p className="text-xs text-slate-500">{t("examples.no_match")}</p>
          )}
          {filtered.length > 0 && (
            <ul className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {filtered.map((ex) => (
                <ExampleCard
                  key={ex.slug}
                  example={ex}
                  loading={loadingSlug === ex.slug}
                  onClick={() => handleLoad(ex.slug)}
                />
              ))}
            </ul>
          )}
        </div>
      </div>
    </div>
  );
}

function ExampleCard({
  example,
  loading,
  onClick,
}: {
  example: ExampleMeta;
  loading: boolean;
  onClick: () => void;
}) {
  const { t } = useT();
  return (
    <li>
      <button
        onClick={onClick}
        disabled={loading}
        className="w-full text-left rounded border border-slate-800 bg-slate-950/40 hover:border-emerald-700 hover:bg-slate-900 transition-colors p-3 disabled:opacity-50 disabled:cursor-wait"
      >
        <div className="flex items-center justify-between mb-1">
          <h3 className="text-sm font-medium text-slate-100 truncate">
            {example.title}
          </h3>
          <TriggerBadge kind={example.trigger} />
        </div>
        <p className="text-xs text-slate-400 leading-snug mb-2">
          {example.tagline}
        </p>
        <div className="flex items-center gap-1 flex-wrap">
          <span className="text-[10px] text-slate-500 uppercase">
            {t("examples.audience")}: {example.audience}
          </span>
          <span className="text-slate-700 mx-1">·</span>
          {example.primitives.slice(0, 5).map((p) => (
            <span
              key={p}
              className="text-[10px] text-slate-400 bg-slate-800/60 px-1.5 py-0.5 rounded font-mono"
            >
              {p}
            </span>
          ))}
        </div>
      </button>
    </li>
  );
}

function TriggerBadge({ kind }: { kind: string }) {
  const cls =
    {
      cron: "bg-sky-950/60 text-sky-300 border-sky-800",
      webhook: "bg-violet-950/60 text-violet-300 border-violet-800",
      filewatch: "bg-amber-950/60 text-amber-300 border-amber-800",
      mail: "bg-emerald-950/60 text-emerald-300 border-emerald-800",
      manual: "bg-slate-900 text-slate-400 border-slate-700",
    }[kind] ?? "bg-slate-900 text-slate-400 border-slate-700";
  return (
    <span
      className={`inline-block px-1.5 py-0.5 rounded border text-[10px] shrink-0 ${cls}`}
    >
      {kind}
    </span>
  );
}
