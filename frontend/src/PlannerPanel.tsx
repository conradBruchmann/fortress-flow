/**
 * PlannerPanel — chat-style UI over `/api/plan`.
 *
 * Contract:
 *   - `model` is provided by App (comes from the header dropdown). The
 *     button is disabled while no model is available.
 *   - `onWorkflow(json)` fires when the user clicks "Load into RunPanel" —
 *     App forwards that to `setWfText`, effectively piping the planner's
 *     output into the editor below.
 *
 * The backend does the real work (system prompt from the node registry,
 * critic/retry loop on validation errors). This component only displays
 * state: `busy` during the call, elapsed seconds once done, the
 * explanation + generated DAG JSON. Errors are shown inline, not thrown.
 */
import { useState } from "react";
import { useT } from "./i18n";

type PlanResult = {
  workflow: object;
  explanation: string;
  attempts: number;
  model: string;
};

export default function PlannerPanel({
  model,
  onWorkflow,
}: {
  model: string;
  onWorkflow: (json: string) => void;
}) {
  const { t } = useT();
  const [prompt, setPrompt] = useState(
    "Ping the health endpoint http://127.0.0.1:27489/api/health and log the result.",
  );
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<PlanResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [elapsed, setElapsed] = useState<number | null>(null);

  async function runPlanner() {
    if (!model) {
      setError(t("planner.no_model"));
      return;
    }
    if (!prompt.trim()) return;
    setBusy(true);
    setError(null);
    setResult(null);
    setElapsed(null);
    const t0 = performance.now();
    try {
      const resp = await fetch("/api/plan", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ model, user_prompt: prompt }),
      });
      const body = (await resp.json()) as PlanResult | { error: string };
      if (!resp.ok || "error" in body) {
        setError("error" in body ? body.error : `HTTP ${resp.status}`);
        return;
      }
      setResult(body);
    } catch (e) {
      setError(String(e));
    } finally {
      setElapsed((performance.now() - t0) / 1000);
      setBusy(false);
    }
  }

  return (
    <section
      id="planner-panel"
      className="rounded-lg border border-slate-800 bg-slate-900/40 p-4"
    >
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm uppercase tracking-wide text-slate-400">
          {t("planner.header")}
        </h2>
        <span className="text-xs text-slate-500">
          {t("planner.model_label")} {model || "—"}
        </span>
      </div>

      <textarea
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
        rows={3}
        className="w-full bg-slate-950 border border-slate-800 rounded p-3 text-sm text-slate-200 focus:outline-none focus:border-emerald-700"
        placeholder={t("planner.placeholder")}
      />

      <div className="flex items-center gap-3 mt-3">
        <button
          onClick={runPlanner}
          disabled={busy || !prompt.trim() || !model}
          className="px-4 py-1.5 rounded bg-emerald-700 hover:bg-emerald-600 disabled:opacity-50 disabled:cursor-not-allowed text-sm font-medium"
        >
          {busy ? t("planner.thinking") : t("planner.plan")}
        </button>
        {busy && (
          <span className="text-xs text-slate-400 animate-pulse">
            {t("planner.slow_hint")}
          </span>
        )}
        {!busy && elapsed !== null && (
          <span className="text-xs text-slate-500">{elapsed.toFixed(1)}s</span>
        )}
        {error && (
          <span className="text-xs text-red-300 truncate max-w-md">{error}</span>
        )}
      </div>

      {result && (
        <div className="mt-4 space-y-3">
          <div className="text-sm text-slate-200 bg-slate-950/60 border border-slate-800 rounded p-3">
            <div className="text-xs text-slate-500 mb-1">
              {t(
                result.attempts === 1
                  ? "planner.attempts_one"
                  : "planner.attempts_many",
                { n: result.attempts, model: result.model },
              )}
            </div>
            {result.explanation}
          </div>
          <pre className="bg-slate-950 border border-slate-800 rounded p-3 text-xs text-slate-200 overflow-auto max-h-64 font-mono">
            {JSON.stringify(result.workflow, null, 2)}
          </pre>
          <button
            onClick={() => onWorkflow(JSON.stringify(result.workflow, null, 2))}
            className="px-4 py-1.5 rounded bg-sky-700 hover:bg-sky-600 text-sm font-medium"
          >
            {t("planner.load_into_run")}
          </button>
        </div>
      )}
    </section>
  );
}
