// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * N8nImportDialog — paste an n8n workflow export, the local LLM rewrites
 * it into a Fortress Flow DAG. Reuses the planner endpoint with a
 * conversion-focused system prompt — no new backend code needed.
 *
 * Tolerates messy real-world n8n exports: nested credential references,
 * unknown node types, Code-node JavaScript. The planner's critic/retry
 * loop cleans up malformed first attempts.
 */

import { useState } from "react";
import { useT } from "./i18n";

const CONVERSION_PROMPT_PREFIX =
  "Convert the following n8n workflow export into a Fortress Flow DAG. " +
  "Map n8n node types to the closest available Fortress Flow kind: " +
  "'n8n-nodes-base.cron' → trigger.cron; 'webhook' → trigger.webhook; " +
  "'httpRequest' → http.request; 'set'/'edit fields' → transform (jq); " +
  "'if' → if; 'switch' → a chain of if nodes; 'function'/'code' → " +
  "transform (jq) if the logic is a mapping, otherwise shell.exec with a " +
  "commented TODO; 'emailSend'/'imap' → use http.request against your SMTP/IMAP " +
  "API or leave a TODO. " +
  "For any auth credential referenced in n8n, emit `credential: \"<same-name>\"` " +
  "and note in the explanation which credentials the user must create. " +
  "Preserve edge direction and node IDs where sensible. " +
  "If a node type has no reasonable mapping, emit a `log` node describing " +
  "what the user should replace it with, and keep the workflow valid.\n\n" +
  "n8n export JSON:\n";

export default function N8nImportDialog({
  open,
  model,
  onClose,
  onLoad,
}: {
  open: boolean;
  model: string;
  onClose: () => void;
  onLoad: (workflowJson: string) => void;
}) {
  const { t } = useT();
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [explanation, setExplanation] = useState<string | null>(null);
  const [attempts, setAttempts] = useState<number | null>(null);

  const reset = () => {
    setInput("");
    setError(null);
    setExplanation(null);
    setAttempts(null);
  };

  const close = () => {
    if (busy) return;
    reset();
    onClose();
  };

  const convert = async () => {
    setError(null);
    setExplanation(null);
    setAttempts(null);
    const trimmed = input.trim();
    if (!trimmed) {
      setError(t("n8n.err_empty"));
      return;
    }
    // Normalize to compact JSON if parseable so the LLM sees consistent shape.
    let body = trimmed;
    try {
      body = JSON.stringify(JSON.parse(trimmed));
    } catch {
      // Not JSON — hand it through verbatim. The LLM can still often parse.
    }
    if (!model) {
      setError(t("n8n.err_no_model"));
      return;
    }
    setBusy(true);
    try {
      const resp = await fetch("/api/plan", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          model,
          user_prompt: CONVERSION_PROMPT_PREFIX + body,
        }),
      });
      const data = (await resp.json()) as {
        workflow?: unknown;
        explanation?: string;
        attempts?: number;
        error?: string;
      };
      if (!resp.ok || !data.workflow) {
        setError(data.error ?? `HTTP ${resp.status}`);
        setBusy(false);
        return;
      }
      setExplanation(data.explanation ?? null);
      setAttempts(data.attempts ?? null);
      onLoad(JSON.stringify(data.workflow, null, 2));
      setBusy(false);
    } catch (e: unknown) {
      setError((e as Error).message);
      setBusy(false);
    }
  };

  if (!open) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4"
      onClick={close}
    >
      <div
        className="max-w-3xl w-full max-h-[85vh] flex flex-col rounded-lg border border-slate-700 bg-slate-900 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between p-4 border-b border-slate-800">
          <div>
            <h2 className="text-base font-medium text-slate-100">{t("n8n.header")}</h2>
            <p className="text-xs text-slate-400">{t("n8n.subheader")}</p>
          </div>
          <button
            onClick={close}
            className="text-slate-500 hover:text-slate-200 text-xl px-2 leading-none"
            aria-label="close"
          >
            ×
          </button>
        </div>

        <div className="p-4 space-y-3 overflow-y-auto">
          <label className="text-xs text-slate-400 block">
            {t("n8n.input_label")}
          </label>
          <textarea
            className="w-full h-56 bg-slate-950 border border-slate-700 rounded px-3 py-2 text-xs font-mono focus:outline-none focus:border-emerald-700"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder={t("n8n.placeholder")}
            spellCheck={false}
            disabled={busy}
          />

          <div className="flex items-center gap-3">
            <button
              onClick={convert}
              disabled={busy || !input.trim()}
              className="px-4 py-1.5 rounded bg-emerald-700 hover:bg-emerald-600 disabled:opacity-50 text-sm font-medium"
            >
              {busy ? t("n8n.converting") : t("n8n.convert")}
            </button>
            {busy && (
              <span className="text-xs text-slate-400">
                {t("n8n.slow_hint")}
              </span>
            )}
            {attempts !== null && (
              <span className="text-xs text-slate-400">
                {t(attempts === 1 ? "planner.attempts_one" : "planner.attempts_many", {
                  n: attempts,
                  model,
                })}
              </span>
            )}
          </div>

          {error && (
            <div className="text-xs text-red-300 border border-red-900/60 bg-red-950/30 rounded px-3 py-2">
              {error}
            </div>
          )}
          {explanation && (
            <div className="text-xs text-slate-300 border border-slate-800 bg-slate-950/50 rounded px-3 py-2 whitespace-pre-wrap">
              <div className="text-slate-500 uppercase tracking-wide text-[10px] mb-1">
                {t("n8n.explanation")}
              </div>
              {explanation}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
