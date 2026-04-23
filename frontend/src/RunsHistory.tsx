// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * RunsHistory — the recent-runs table. Answers the "why did my nightly
 * workflow fail last Thursday?" question without needing `sqlite3` on the
 * DB. Fetches from `GET /api/runs` with optional status filter; refreshes
 * whenever `refreshToken` changes (parent bumps it on `run_finished`).
 */

import { useEffect, useMemo, useState } from "react";
import { useT } from "./i18n";

type RunRow = {
  id: string;
  workflow_id: string;
  status: "running" | "succeeded" | "failed" | "cancelled";
  started_at: string;
  finished_at: string | null;
  trigger_kind: string;
};

type StatusFilter = "" | "running" | "succeeded" | "failed" | "cancelled";

export default function RunsHistory({
  refreshToken,
}: {
  refreshToken: number;
}) {
  const { t } = useT();
  const [runs, setRuns] = useState<RunRow[]>([]);
  const [workflows, setWorkflows] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<StatusFilter>("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const q = new URLSearchParams();
    q.set("limit", "50");
    if (status) q.set("status", status);
    Promise.all([
      fetch(`/api/runs?${q}`)
        .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
        .then((b: { runs: RunRow[] }) => b.runs ?? []),
      fetch("/api/workflows")
        .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
        .then((b: { workflows: { id: string; name: string }[] }) => b.workflows ?? []),
    ])
      .then(([runsBody, wfBody]) => {
        if (cancelled) return;
        setRuns(runsBody);
        const map: Record<string, string> = {};
        for (const w of wfBody) map[w.id] = w.name;
        setWorkflows(map);
        setError(null);
      })
      .catch((e: Error) => !cancelled && setError(e.message))
      .finally(() => !cancelled && setLoading(false));
    return () => {
      cancelled = true;
    };
  }, [refreshToken, status]);

  const counts = useMemo(() => {
    const c = { running: 0, succeeded: 0, failed: 0, cancelled: 0 };
    for (const r of runs) {
      if (r.status in c) c[r.status as keyof typeof c]++;
    }
    return c;
  }, [runs]);

  return (
    <section className="rounded-lg border border-slate-800 bg-slate-900/40 p-4">
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm uppercase tracking-wide text-slate-400">
          {t("runs.header")}
        </h2>
        <div className="flex items-center gap-1 text-xs">
          <FilterChip
            label={`${t("runs.filter_all")} · ${runs.length}`}
            active={status === ""}
            onClick={() => setStatus("")}
          />
          <FilterChip
            label={`${t("runs.filter_running")} · ${counts.running}`}
            active={status === "running"}
            onClick={() => setStatus("running")}
            tone="running"
          />
          <FilterChip
            label={`${t("runs.filter_succeeded")} · ${counts.succeeded}`}
            active={status === "succeeded"}
            onClick={() => setStatus("succeeded")}
            tone="succeeded"
          />
          <FilterChip
            label={`${t("runs.filter_failed")} · ${counts.failed}`}
            active={status === "failed"}
            onClick={() => setStatus("failed")}
            tone="failed"
          />
        </div>
      </div>

      {error && (
        <div className="text-xs text-red-300 mb-2">
          {t("runs.load_error")}: {error}
        </div>
      )}

      {loading && runs.length === 0 && (
        <p className="text-xs text-slate-500">{t("runs.loading")}</p>
      )}

      {!loading && runs.length === 0 && (
        <p className="text-xs text-slate-500">{t("runs.empty")}</p>
      )}

      {runs.length > 0 && (
        <div className="overflow-x-auto -mx-1">
          <table className="w-full text-xs border-separate border-spacing-0">
            <thead className="text-left text-slate-500 uppercase tracking-wide">
              <tr>
                <th className="px-2 py-1 font-normal">{t("runs.col_status")}</th>
                <th className="px-2 py-1 font-normal">{t("runs.col_workflow")}</th>
                <th className="px-2 py-1 font-normal">{t("runs.col_trigger")}</th>
                <th className="px-2 py-1 font-normal">{t("runs.col_started")}</th>
                <th className="px-2 py-1 font-normal">{t("runs.col_duration")}</th>
                <th className="px-2 py-1 font-normal">{t("runs.col_run_id")}</th>
              </tr>
            </thead>
            <tbody>
              {runs.map((r) => (
                <RunListRow
                  key={r.id}
                  run={r}
                  workflowName={workflows[r.workflow_id]}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function RunListRow({
  run,
  workflowName,
}: {
  run: RunRow;
  workflowName?: string;
}) {
  const { t } = useT();
  return (
    <tr className="border-t border-slate-800/80 hover:bg-slate-900/60">
      <td className="px-2 py-1.5 align-middle">
        <StatusBadge status={run.status} />
      </td>
      <td className="px-2 py-1.5 align-middle text-slate-200 truncate max-w-[220px]">
        {workflowName ?? <span className="text-slate-500">—</span>}
      </td>
      <td className="px-2 py-1.5 align-middle text-slate-400">
        {run.trigger_kind}
      </td>
      <td className="px-2 py-1.5 align-middle text-slate-400">
        {formatTime(run.started_at)}
      </td>
      <td className="px-2 py-1.5 align-middle text-slate-400 tabular-nums">
        {formatDuration(run.started_at, run.finished_at, t)}
      </td>
      <td className="px-2 py-1.5 align-middle">
        <code className="text-slate-500">{run.id.slice(0, 8)}</code>
      </td>
    </tr>
  );
}

function FilterChip({
  label,
  active,
  onClick,
  tone,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  tone?: "running" | "succeeded" | "failed";
}) {
  const base =
    "px-2 py-0.5 rounded border text-[11px] transition-colors cursor-pointer select-none";
  const toneClass = active
    ? tone === "running"
      ? "border-emerald-600 bg-emerald-950/60 text-emerald-200"
      : tone === "succeeded"
        ? "border-emerald-700 bg-emerald-950/50 text-emerald-200"
        : tone === "failed"
          ? "border-red-700 bg-red-950/50 text-red-200"
          : "border-slate-500 bg-slate-800 text-slate-100"
    : "border-slate-700 bg-slate-900 text-slate-400 hover:border-slate-500 hover:text-slate-200";
  return (
    <button onClick={onClick} className={`${base} ${toneClass}`}>
      {label}
    </button>
  );
}

function StatusBadge({ status }: { status: RunRow["status"] }) {
  const cls = {
    running: "bg-emerald-950/60 text-emerald-300 border-emerald-700 animate-pulse",
    succeeded: "bg-emerald-950/60 text-emerald-300 border-emerald-700",
    failed: "bg-red-950/60 text-red-300 border-red-700",
    cancelled: "bg-amber-950/60 text-amber-300 border-amber-700",
  }[status];
  return (
    <span className={`inline-block px-2 py-0.5 rounded border text-[10px] ${cls}`}>
      {status}
    </span>
  );
}

function formatTime(iso: string): string {
  // Return HH:MM of local time on today, otherwise YYYY-MM-DD HH:MM.
  try {
    const d = new Date(iso);
    const now = new Date();
    const sameDay =
      d.getFullYear() === now.getFullYear() &&
      d.getMonth() === now.getMonth() &&
      d.getDate() === now.getDate();
    const hh = String(d.getHours()).padStart(2, "0");
    const mm = String(d.getMinutes()).padStart(2, "0");
    const ss = String(d.getSeconds()).padStart(2, "0");
    if (sameDay) return `${hh}:${mm}:${ss}`;
    const y = d.getFullYear();
    const mo = String(d.getMonth() + 1).padStart(2, "0");
    const day = String(d.getDate()).padStart(2, "0");
    return `${y}-${mo}-${day} ${hh}:${mm}`;
  } catch {
    return iso;
  }
}

function formatDuration(
  startedAt: string,
  finishedAt: string | null,
  t: (k: string, v?: Record<string, string | number>) => string,
): string {
  if (!finishedAt) return t("runs.duration_running");
  try {
    const start = new Date(startedAt).getTime();
    const end = new Date(finishedAt).getTime();
    const ms = Math.max(0, end - start);
    if (ms < 1000) return `${ms} ms`;
    const secs = ms / 1000;
    if (secs < 60) return `${secs.toFixed(1)} s`;
    const mins = Math.floor(secs / 60);
    const rem = Math.round(secs - mins * 60);
    return `${mins}m ${rem}s`;
  } catch {
    return "?";
  }
}
