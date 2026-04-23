/**
 * RunPanel — the component that actually runs workflows.
 *
 * Owns three pieces of state that are intentionally scoped to this component
 * (not lifted to App): the event log, the run id/status, and the pending
 * approval queue. It never owns the workflow JSON — that's lifted to App and
 * passed in as `wfText` / `onWfTextChange` so the Planner and the
 * WorkflowList can load content into the same editor.
 *
 * Lifecycle of a run:
 *   1. `run()`:        parses wfText + runInputText, POSTs to /api/runs,
 *                      gets back a run_id, opens a WebSocket for live events.
 *   2. `ws.onmessage`: each event is appended to `events`. Consecutive
 *                      `node_progress` events for the same node are merged
 *                      in-place so LLM token streams don't flood the log.
 *                      `awaiting_approval` events enqueue into
 *                      `pendingApprovals` which renders the modal.
 *   3. `run_finished`: sets `finishedRef` (used to suppress the spurious
 *                      onerror some browsers fire on server-initiated close),
 *                      clears pending modals, closes the socket.
 *
 * `save()` is distinct from `run()` and persists the workflow via
 * /api/workflows — it calls `onSaved` so the WorkflowList above re-fetches.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import WorkflowEditor from "./editor/WorkflowEditor";
import ExamplesGallery from "./ExamplesGallery";
import N8nImportDialog from "./N8nImportDialog";
import { useT } from "./i18n";

type RunEvent =
  | { type: "run_started"; run_id: string; ts: string }
  | { type: "node_started"; run_id: string; node_id: string; kind: string; ts: string }
  | { type: "node_succeeded"; run_id: string; node_id: string; output: unknown; ts: string }
  | { type: "node_failed"; run_id: string; node_id: string; error: string; ts: string }
  | {
      type: "log";
      run_id: string;
      node_id: string;
      level: string;
      message: string;
      ts: string;
    }
  | {
      type: "node_progress";
      run_id: string;
      node_id: string;
      delta: string;
      ts: string;
    }
  | {
      type: "awaiting_approval";
      run_id: string;
      node_id: string;
      command: string;
      description: string;
      ts: string;
    }
  | {
      type: "node_skipped";
      run_id: string;
      node_id: string;
      reason: string;
      ts: string;
    }
  | {
      type: "run_finished";
      run_id: string;
      status: "running" | "succeeded" | "failed" | "cancelled";
      output?: unknown;
      ts: string;
    };

type PendingApproval = {
  run_id: string;
  node_id: string;
  command: string;
  description: string;
};

export const SAMPLE_WORKFLOW = JSON.stringify(
  {
    name: "self-ping",
    nodes: [
      { id: "start", kind: "trigger.manual", config: {} },
      {
        id: "ping",
        kind: "http.request",
        config: { method: "GET", url: "http://127.0.0.1:27489/api/health" },
      },
      { id: "say", kind: "log", config: { message: "Pinged self", level: "info" } },
    ],
    edges: [
      { from: "start", to: "ping" },
      { from: "ping", to: "say" },
    ],
  },
  null,
  2,
);

export default function RunPanel({
  wfText,
  onWfTextChange,
  onSaved,
  onRunFinished,
  galleryOpen,
  onOpenGallery,
  onCloseGallery,
  model,
}: {
  wfText: string;
  onWfTextChange: (s: string) => void;
  onSaved: () => void;
  onRunFinished?: () => void;
  galleryOpen: boolean;
  onOpenGallery: () => void;
  onCloseGallery: () => void;
  model: string;
}) {
  const { t } = useT();
  const [events, setEvents] = useState<RunEvent[]>([]);
  const [saveState, setSaveState] = useState<string | null>(null);
  const [pendingApprovals, setPendingApprovals] = useState<PendingApproval[]>([]);
  const [runInputText, setRunInputText] = useState<string>("{}");
  const [runId, setRunId] = useState<string | null>(null);
  const [runStatus, setRunStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const wsRef = useRef<WebSocket | null>(null);
  const finishedRef = useRef(false);

  useEffect(() => {
    return () => {
      wsRef.current?.close();
    };
  }, []);

  const save = useCallback(async () => {
    setSaveState(null);
    let parsed: unknown;
    try {
      parsed = JSON.parse(wfText);
    } catch (e) {
      setSaveState(t("runpanel.invalid_json_workflow", { err: String(e) }));
      return;
    }
    try {
      const resp = await fetch("/api/workflows", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ workflow: parsed, enabled: true }),
      });
      const body = (await resp.json()) as { id?: string; error?: string };
      if (!resp.ok || body.error) {
        setSaveState(body.error ?? `HTTP ${resp.status}`);
        return;
      }
      setSaveState(t("runpanel.saved", { id: body.id?.slice(0, 8) ?? "" }));
      onSaved();
    } catch (e) {
      setSaveState(String(e));
    }
  }, [wfText, onSaved, t]);

  const run = useCallback(async () => {
    setError(null);
    setEvents([]);
    setRunId(null);
    setRunStatus(null);
    setBusy(true);
    let parsed: unknown;
    try {
      parsed = JSON.parse(wfText);
    } catch (e) {
      setError(t("runpanel.invalid_json_workflow", { err: String(e) }));
      setBusy(false);
      return;
    }
    let parsedInput: unknown = {};
    if (runInputText.trim().length > 0) {
      try {
        parsedInput = JSON.parse(runInputText);
      } catch (e) {
        setError(t("runpanel.invalid_json_input", { err: String(e) }));
        setBusy(false);
        return;
      }
    }
    try {
      const resp = await fetch("/api/runs", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ workflow: parsed, input: parsedInput }),
      });
      const body = (await resp.json()) as { run_id?: string; error?: string };
      if (!resp.ok || !body.run_id) {
        setError(body.error ?? `HTTP ${resp.status}`);
        setBusy(false);
        return;
      }
      setRunId(body.run_id);
      setRunStatus("running");
      openWs(body.run_id);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }, [wfText, runInputText, t]);

  const openWs = (rid: string) => {
    finishedRef.current = false;
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const url = `${proto}://${location.host}/ws/runs/${rid}`;
    const ws = new WebSocket(url);
    wsRef.current = ws;
    ws.onmessage = (ev) => {
      try {
        const parsed = JSON.parse(ev.data) as RunEvent;
        setEvents((prev) => {
          // node_progress: if the previous event was also a progress event for
          // the same node, append the delta to it instead of making a new row.
          if (parsed.type === "node_progress" && prev.length > 0) {
            const last = prev[prev.length - 1];
            if (last.type === "node_progress" && last.node_id === parsed.node_id) {
              const merged: RunEvent = {
                ...last,
                delta: last.delta + parsed.delta,
                ts: parsed.ts,
              };
              return [...prev.slice(0, -1), merged];
            }
          }
          return [...prev, parsed];
        });
        if (parsed.type === "awaiting_approval") {
          setPendingApprovals((prev) => [
            ...prev,
            {
              run_id: parsed.run_id,
              node_id: parsed.node_id,
              command: parsed.command,
              description: parsed.description,
            },
          ]);
        }
        if (parsed.type === "run_finished") {
          finishedRef.current = true;
          setRunStatus(parsed.status);
          setBusy(false);
          setPendingApprovals([]); // run is over, any stale modals gone
          ws.close();
          onRunFinished?.();
        }
      } catch {
        // ignore
      }
    };
    ws.onerror = () => {
      // Browsers fire onerror even on a clean server-side close; after
      // run_finished that's expected, so don't surface it.
      if (finishedRef.current) return;
      setError(t("runpanel.ws_error"));
      setBusy(false);
    };
    ws.onclose = () => {
      setBusy(false);
    };
  };

  return (
    <section className="rounded-lg border border-slate-800 bg-slate-900/40 p-4">
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm uppercase tracking-wide text-slate-400">
          {t("runpanel.header")}
        </h2>
        <RunMeta runId={runId} status={runStatus} />
      </div>

      {runStatus === "failed" && <RunFailureSummary events={events} />}

      <WorkflowEditor
        wfText={wfText}
        onWfTextChange={onWfTextChange}
        events={events}
        running={busy}
      />

      <details className="mt-3">
        <summary className="cursor-pointer text-xs text-slate-400 hover:text-slate-200">
          {t("runpanel.json_toggle")}
        </summary>
        <textarea
          className="mt-2 w-full h-64 bg-slate-950 border border-slate-800 rounded p-3 font-mono text-xs text-slate-200 focus:outline-none focus:border-emerald-700"
          value={wfText}
          onChange={(e) => onWfTextChange(e.target.value)}
          spellCheck={false}
        />
      </details>

      <div className="flex items-center gap-3 mt-3">
        <button
          onClick={run}
          disabled={busy}
          className="px-4 py-1.5 rounded bg-emerald-700 hover:bg-emerald-600 disabled:opacity-50 disabled:cursor-not-allowed text-sm font-medium"
        >
          {busy ? t("runpanel.running") : t("runpanel.run")}
        </button>
        <button
          onClick={save}
          disabled={busy}
          className="px-3 py-1.5 rounded bg-sky-700 hover:bg-sky-600 disabled:opacity-50 text-sm"
        >
          {t("runpanel.save")}
        </button>
        <button
          onClick={onOpenGallery}
          className="px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-700 text-sm"
        >
          {t("runpanel.open_gallery")}
        </button>
        <button
          onClick={() => setImportOpen(true)}
          className="px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-700 text-sm"
        >
          {t("runpanel.import_n8n")}
        </button>
        <button
          onClick={() => onWfTextChange(SAMPLE_WORKFLOW)}
          className="px-3 py-1.5 rounded bg-slate-800/50 hover:bg-slate-700/70 text-xs text-slate-400"
          title={t("runpanel.load_sample_hint")}
        >
          {t("runpanel.load_sample")}
        </button>
        {saveState && <span className="text-xs text-slate-400">{saveState}</span>}
        {error && <span className="text-xs text-red-300">{error}</span>}
      </div>

      <details className="mt-3">
        <summary className="cursor-pointer text-xs text-slate-400 hover:text-slate-200">
          {t("runpanel.run_input_toggle")}
        </summary>
        <textarea
          className="mt-2 w-full h-24 bg-slate-950 border border-slate-800 rounded p-2 font-mono text-xs text-slate-200 focus:outline-none focus:border-emerald-700"
          value={runInputText}
          onChange={(e) => setRunInputText(e.target.value)}
          spellCheck={false}
          placeholder={t("runpanel.run_input_placeholder")}
        />
      </details>

      <EventLog events={events} />
      {pendingApprovals.length > 0 && (
        <ApprovalModal
          pending={pendingApprovals[0]}
          onDone={() =>
            setPendingApprovals((prev) => prev.slice(1))
          }
        />
      )}
      <ExamplesGallery
        open={galleryOpen}
        onClose={onCloseGallery}
        onLoad={(text) => onWfTextChange(text)}
      />
      <N8nImportDialog
        open={importOpen}
        model={model}
        onClose={() => setImportOpen(false)}
        onLoad={(text) => {
          onWfTextChange(text);
          setImportOpen(false);
        }}
      />
    </section>
  );
}

function ApprovalModal({
  pending,
  onDone,
}: {
  pending: PendingApproval;
  onDone: () => void;
}) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const decide = async (decision: "run" | "skip" | "abort") => {
    setBusy(true);
    setError(null);
    try {
      const resp = await fetch(
        `/api/runs/${pending.run_id}/approve/${pending.node_id}`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ decision }),
        },
      );
      if (!resp.ok) {
        const body = (await resp.json().catch(() => ({}))) as { error?: string };
        setError(body.error ?? `HTTP ${resp.status}`);
        setBusy(false);
        return;
      }
      onDone();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4">
      <div className="max-w-xl w-full rounded-lg border border-amber-800 bg-slate-900 p-5 shadow-2xl">
        <div className="flex items-center gap-2 mb-3">
          <div className="w-2 h-2 rounded-full bg-amber-400 animate-pulse" />
          <h3 className="text-sm uppercase tracking-wide text-amber-300">
            {t("approval.header")}
          </h3>
          <span className="text-xs text-slate-500 ml-auto">
            {t("approval.node_prefix")}{" "}
            <code className="text-slate-300">{pending.node_id}</code>
          </span>
        </div>
        <p className="text-sm text-slate-200 mb-3">{pending.description}</p>
        <pre className="bg-slate-950 border border-slate-800 rounded p-3 text-xs text-emerald-300 overflow-auto max-h-48 font-mono whitespace-pre-wrap">
          {pending.command}
        </pre>
        <p className="text-xs text-slate-500 mt-3">{t("approval.sandbox_note")}</p>
        {error && <p className="text-xs text-red-300 mt-2">{error}</p>}
        <div className="flex items-center gap-2 mt-4">
          <button
            onClick={() => decide("run")}
            disabled={busy}
            className="px-4 py-1.5 rounded bg-emerald-700 hover:bg-emerald-600 disabled:opacity-50 text-sm font-medium"
          >
            {t("approval.run")}
          </button>
          <button
            onClick={() => decide("skip")}
            disabled={busy}
            className="px-3 py-1.5 rounded bg-slate-700 hover:bg-slate-600 disabled:opacity-50 text-sm"
          >
            {t("approval.skip")}
          </button>
          <button
            onClick={() => decide("abort")}
            disabled={busy}
            className="ml-auto px-3 py-1.5 rounded bg-red-900/70 hover:bg-red-800 disabled:opacity-50 text-sm"
          >
            {t("approval.abort")}
          </button>
        </div>
      </div>
    </div>
  );
}

function RunFailureSummary({ events }: { events: RunEvent[] }) {
  const { t } = useT();
  const failures = events.filter(
    (ev): ev is Extract<RunEvent, { type: "node_failed" }> => ev.type === "node_failed",
  );
  if (failures.length === 0) return null;
  return (
    <div className="mb-3 rounded border border-red-800 bg-red-950/40 p-3 text-xs">
      <div className="text-red-200 font-medium mb-1">
        {failures.length === 1
          ? t("runpanel.failed_one", { node: failures[0].node_id })
          : t("runpanel.failed_many", { n: failures.length })}
      </div>
      <ul className="space-y-0.5 text-red-300 font-mono">
        {failures.slice(0, 5).map((f, i) => (
          <li key={i}>
            <span className="text-red-400">{f.node_id}:</span> {f.error}
          </li>
        ))}
        {failures.length > 5 && (
          <li className="text-red-500">
            … {failures.length - 5} {t("runpanel.more")}
          </li>
        )}
      </ul>
    </div>
  );
}

function RunMeta({ runId, status }: { runId: string | null; status: string | null }) {
  const { t } = useT();
  if (!runId) return null;
  const color =
    status === "succeeded"
      ? "text-emerald-300"
      : status === "failed"
      ? "text-red-300"
      : status === "cancelled"
      ? "text-amber-300"
      : "text-slate-300";
  return (
    <div className="text-xs text-slate-400">
      {t("runpanel.run_prefix")}{" "}
      <code className="text-slate-300">{runId.slice(0, 8)}</code>{" "}
      <span className={color}>{status}</span>
    </div>
  );
}

function EventLog({ events }: { events: RunEvent[] }) {
  if (events.length === 0) return null;
  return (
    <div className="mt-4 border border-slate-800 rounded bg-slate-950/50 max-h-96 overflow-auto">
      <ul className="divide-y divide-slate-800/60 font-mono text-xs">
        {events.map((ev, i) => (
          <EventRow key={i} ev={ev} />
        ))}
      </ul>
    </div>
  );
}

function EventRow({ ev }: { ev: RunEvent }) {
  const [expanded, setExpanded] = useState(false);
  const detail = detailFor(ev);
  const canExpand = detail !== null;
  return (
    <li>
      <div
        className={`px-3 py-1.5 flex items-start gap-3 ${
          canExpand ? "cursor-pointer hover:bg-slate-900/60" : ""
        }`}
        onClick={canExpand ? () => setExpanded((v) => !v) : undefined}
      >
        <span className="text-slate-500 shrink-0">{ev.ts.slice(11, 19)}</span>
        <EventBadge ev={ev} />
        <span className="flex-1 text-slate-200">{renderEvent(ev)}</span>
        {canExpand && (
          <span className="text-slate-600 shrink-0 select-none">
            {expanded ? "▾" : "▸"}
          </span>
        )}
      </div>
      {expanded && detail && (
        <pre className="mx-3 mb-2 p-2 rounded bg-slate-950 border border-slate-800 text-[11px] text-slate-200 whitespace-pre-wrap break-words max-h-80 overflow-auto">
          {detail}
        </pre>
      )}
    </li>
  );
}

/// Returns the "full" rendering of an event's payload if it has one, or
/// `null` when there's nothing extra to show beyond the one-line summary.
function detailFor(ev: RunEvent): string | null {
  switch (ev.type) {
    case "node_succeeded":
      return formatJson(ev.output);
    case "node_failed":
      return ev.error.length > 120 ? ev.error : null;
    case "log":
      return ev.message.includes("\n") || ev.message.length > 120
        ? ev.message
        : null;
    case "node_progress":
      return ev.delta.includes("\n") || ev.delta.length > 200 ? ev.delta : null;
    default:
      return null;
  }
}

function formatJson(v: unknown): string {
  try {
    return JSON.stringify(v, null, 2);
  } catch {
    return String(v);
  }
}

function EventBadge({ ev }: { ev: RunEvent }) {
  const cls = {
    run_started: "bg-slate-700 text-slate-200",
    run_finished: "bg-emerald-800 text-emerald-100",
    node_started: "bg-slate-800 text-slate-300",
    node_succeeded: "bg-emerald-900/60 text-emerald-200",
    node_failed: "bg-red-900/60 text-red-200",
    log: "bg-sky-900/60 text-sky-200",
    node_progress: "bg-violet-900/60 text-violet-200",
    awaiting_approval: "bg-amber-900/60 text-amber-200",
    node_skipped: "bg-slate-700/80 text-slate-400",
  }[ev.type];
  const label = ev.type === "run_finished" ? (ev as { status: string }).status : ev.type;
  return (
    <span className={`inline-block px-2 py-0.5 rounded shrink-0 ${cls}`}>{label}</span>
  );
}

function renderEvent(ev: RunEvent): ReactNode {
  switch (ev.type) {
    case "run_started":
      return "run started";
    case "run_finished":
      return `run ${ev.status}`;
    case "node_started":
      return `${ev.node_id}  (${ev.kind})`;
    case "node_succeeded":
      return `${ev.node_id}  ✓  ${shortOutput(ev.output)}`;
    case "node_failed":
      return `${ev.node_id}  ✗  ${ev.error}`;
    case "log":
      return `${ev.node_id} [${ev.level}] ${ev.message}`;
    case "node_progress":
      return (
        <span>
          <span className="text-slate-500">{ev.node_id}:</span>{" "}
          <span className="whitespace-pre-wrap">{ev.delta}</span>
        </span>
      );
    case "awaiting_approval":
      return `${ev.node_id} awaiting approval — ${ev.description}`;
    case "node_skipped":
      return `${ev.node_id} skipped — ${ev.reason}`;
  }
}

function shortOutput(v: unknown): string {
  try {
    const s = JSON.stringify(v);
    return s.length > 120 ? `${s.slice(0, 120)}…` : s;
  } catch {
    return String(v);
  }
}
