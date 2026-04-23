import { useCallback, useEffect, useState } from "react";
import { useT } from "./i18n";

type WebhookInfo = {
  node_id: string;
  path: string;
  description: string;
};

type WorkflowSummary = {
  id: string;
  name: string;
  enabled: boolean;
  created_at: string;
  updated_at: string;
  webhooks: WebhookInfo[];
};

type WorkflowDetail = WorkflowSummary & {
  workflow: unknown;
};

export default function WorkflowList({
  onLoad,
  refreshToken,
}: {
  onLoad: (json: string) => void;
  refreshToken: number;
}) {
  const { t } = useT();
  const [items, setItems] = useState<WorkflowSummary[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const resp = await fetch("/api/workflows");
      const body = (await resp.json()) as { workflows: WorkflowSummary[] };
      setItems(body.workflows ?? []);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh, refreshToken]);

  const load = async (id: string) => {
    setBusyId(id);
    try {
      const resp = await fetch(`/api/workflows/${id}`);
      const body = (await resp.json()) as WorkflowDetail;
      onLoad(JSON.stringify(body.workflow, null, 2));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyId(null);
    }
  };

  const toggle = async (w: WorkflowSummary) => {
    setBusyId(w.id);
    try {
      const detail = await (await fetch(`/api/workflows/${w.id}`)).json() as WorkflowDetail;
      await fetch("/api/workflows", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ workflow: detail.workflow, enabled: !w.enabled }),
      });
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyId(null);
    }
  };

  const remove = async (id: string) => {
    if (!confirm(t("workflows.confirm_delete"))) return;
    setBusyId(id);
    try {
      await fetch(`/api/workflows/${id}`, { method: "DELETE" });
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section className="rounded-lg border border-slate-800 bg-slate-900/40 p-4">
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm uppercase tracking-wide text-slate-400">
          {t("workflows.header")}
        </h2>
        <span className="text-xs text-slate-500">{items.length}</span>
      </div>

      {error && (
        <div className="text-xs text-red-300 mb-2">{error}</div>
      )}

      {items.length === 0 ? (
        <p className="text-xs text-slate-500">{t("workflows.empty")}</p>
      ) : (
        <ul className="divide-y divide-slate-800/60">
          {items.map((w) => (
            <li key={w.id} className="py-2 text-sm">
              <div className="flex items-center gap-3">
                <button
                  onClick={() => toggle(w)}
                  disabled={busyId === w.id}
                  title={
                    w.enabled
                      ? t("workflows.enabled_tooltip")
                      : t("workflows.disabled_tooltip")
                  }
                  className={`w-2 h-2 rounded-full shrink-0 ${
                    w.enabled ? "bg-emerald-400" : "bg-slate-600"
                  } disabled:opacity-50`}
                />
                <div className="flex-1 min-w-0">
                  <div className="text-slate-200 truncate">{w.name}</div>
                  <div className="text-xs text-slate-500 truncate">
                    <code>{w.id.slice(0, 8)}</code> ·{" "}
                    {t("workflows.updated", { time: w.updated_at })}
                  </div>
                </div>
                <button
                  onClick={() => load(w.id)}
                  disabled={busyId === w.id}
                  className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-xs disabled:opacity-50"
                >
                  {t("workflows.load")}
                </button>
                <button
                  onClick={() => remove(w.id)}
                  disabled={busyId === w.id}
                  className="px-2 py-1 rounded bg-red-900/60 hover:bg-red-800 text-xs disabled:opacity-50"
                >
                  {t("workflows.delete")}
                </button>
              </div>
              {w.webhooks && w.webhooks.length > 0 && (
                <ul className="mt-2 ml-5 space-y-1">
                  {w.webhooks.map((h) => (
                    <WebhookRow key={h.node_id} hook={h} />
                  ))}
                </ul>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function WebhookRow({ hook }: { hook: WebhookInfo }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  const fullUrl = `${location.origin}${hook.path}`;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(fullUrl);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };
  return (
    <li className="flex items-center gap-2 text-xs">
      <span className="text-slate-500 shrink-0">🪝 {hook.node_id}:</span>
      <code className="text-emerald-300 truncate" title={fullUrl}>
        {hook.path}
      </code>
      <button
        onClick={copy}
        className="px-1.5 py-0.5 rounded bg-slate-800 hover:bg-slate-700 text-[10px] text-slate-300"
      >
        {copied ? t("workflows.webhook_copied") : t("workflows.webhook_copy")}
      </button>
      {hook.description && (
        <span className="text-slate-500 truncate">— {hook.description}</span>
      )}
    </li>
  );
}
