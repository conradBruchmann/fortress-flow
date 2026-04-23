// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * WelcomeOverlay — shown exactly once: on the first start, before the user
 * has any saved workflow. Three clear paths to a first result. Dismissed
 * state is persisted in `localStorage`, so returning users never see it
 * again even if they purge the DB.
 */

import { useEffect, useState } from "react";
import { useT } from "./i18n";

const STORAGE_KEY = "ff.welcome.seen";

export default function WelcomeOverlay({
  onOpenGallery,
}: {
  onOpenGallery: () => void;
}) {
  const { t } = useT();
  const [show, setShow] = useState(false);

  useEffect(() => {
    if (localStorage.getItem(STORAGE_KEY) === "true") return;
    let cancelled = false;
    fetch("/api/workflows")
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((b: { workflows: unknown[] }) => {
        if (cancelled) return;
        if (!b.workflows || b.workflows.length === 0) setShow(true);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  const dismiss = () => {
    localStorage.setItem(STORAGE_KEY, "true");
    setShow(false);
  };

  if (!show) return null;

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4"
      onClick={dismiss}
    >
      <div
        className="max-w-3xl w-full rounded-lg border border-emerald-900/40 bg-slate-900 shadow-2xl p-6"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between mb-4">
          <h2 className="text-lg font-medium text-slate-100">
            {t("welcome.header")}
          </h2>
          <button
            onClick={dismiss}
            className="text-slate-500 hover:text-slate-200 text-xl px-2 leading-none"
            aria-label="close"
          >
            ×
          </button>
        </div>
        <p className="text-sm text-slate-400 mb-5 leading-relaxed">
          {t("welcome.intro")}
        </p>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <PathCard
            title={t("welcome.path_planner_title")}
            body={t("welcome.path_planner_body")}
            action={t("welcome.path_planner_action")}
            onClick={() => {
              dismiss();
              document
                .getElementById("planner-panel")
                ?.scrollIntoView({ behavior: "smooth", block: "start" });
            }}
            tone="emerald"
          />
          <PathCard
            title={t("welcome.path_gallery_title")}
            body={t("welcome.path_gallery_body")}
            action={t("welcome.path_gallery_action")}
            onClick={() => {
              dismiss();
              onOpenGallery();
            }}
            tone="sky"
          />
          <PathCard
            title={t("welcome.path_docs_title")}
            body={t("welcome.path_docs_body")}
            action={t("welcome.path_docs_action")}
            onClick={() => {
              dismiss();
              window.open(
                "https://github.com/conradBruchmann/fortress-flow/blob/main/README.md",
                "_blank",
                "noopener,noreferrer",
              );
            }}
            tone="slate"
          />
        </div>
        <button
          onClick={dismiss}
          className="mt-5 text-xs text-slate-500 hover:text-slate-300 underline"
        >
          {t("welcome.dismiss")}
        </button>
      </div>
    </div>
  );
}

function PathCard({
  title,
  body,
  action,
  onClick,
  tone,
}: {
  title: string;
  body: string;
  action: string;
  onClick: () => void;
  tone: "emerald" | "sky" | "slate";
}) {
  const accent = {
    emerald: "border-emerald-800/70 hover:border-emerald-600 text-emerald-300",
    sky: "border-sky-800/70 hover:border-sky-600 text-sky-300",
    slate: "border-slate-700 hover:border-slate-500 text-slate-400",
  }[tone];
  return (
    <button
      onClick={onClick}
      className={`text-left rounded-lg border ${accent} bg-slate-950/40 p-4 transition-colors`}
    >
      <h3 className="text-sm font-medium text-slate-100 mb-1">{title}</h3>
      <p className="text-xs text-slate-400 leading-relaxed mb-3">{body}</p>
      <span className="text-xs font-medium">{action} →</span>
    </button>
  );
}
