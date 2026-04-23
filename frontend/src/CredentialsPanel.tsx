/**
 * CredentialsPanel — thin CRUD UI on top of `/api/credentials`.
 *
 * Three `kind` variants, each with its own fields:
 *   - bearer:  `{ token }`
 *   - api_key: `{ header, value }` (lets the user point X-API-Key, or any
 *              custom header name)
 *   - basic:   `{ username, password }`
 *
 * The payload is encrypted server-side with AES-256-GCM before it hits
 * disk — we never return decrypted data via the API, so this panel only
 * ever shows metadata (name, kind, updated_at). Deletion is confirmed via
 * `window.confirm` because a dropped credential can't be recovered.
 *
 * The "+ Add new credential" form lives inside a `<details>` so it stays
 * out of the way until the user opts in.
 */
import { useCallback, useEffect, useState } from "react";
import { useT } from "./i18n";

type CredentialSummary = {
  id: string;
  name: string;
  kind: string;
  created_at: string;
  updated_at: string;
};

type Kind = "bearer" | "api_key" | "basic";

export default function CredentialsPanel() {
  const { t } = useT();
  const [items, setItems] = useState<CredentialSummary[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<{
    name: string;
    kind: Kind;
    token: string;
    header: string;
    value: string;
    username: string;
    password: string;
  }>({
    name: "",
    kind: "bearer",
    token: "",
    header: "X-API-Key",
    value: "",
    username: "",
    password: "",
  });

  const refresh = useCallback(async () => {
    try {
      const r = await fetch("/api/credentials");
      const body = (await r.json()) as { credentials: CredentialSummary[] };
      setItems(body.credentials ?? []);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const data = (() => {
        switch (form.kind) {
          case "bearer":
            return { token: form.token };
          case "api_key":
            return { header: form.header, value: form.value };
          case "basic":
            return { username: form.username, password: form.password };
        }
      })();
      const r = await fetch("/api/credentials", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: form.name, kind: form.kind, data }),
      });
      const body = (await r.json()) as { error?: string };
      if (!r.ok || body.error) {
        setError(body.error ?? `HTTP ${r.status}`);
        return;
      }
      setForm({ ...form, name: "", token: "", value: "", username: "", password: "" });
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (name: string) => {
    if (!confirm(t("credentials.confirm_delete", { name }))) return;
    setBusy(true);
    try {
      await fetch(`/api/credentials/${encodeURIComponent(name)}`, { method: "DELETE" });
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="rounded-lg border border-slate-800 bg-slate-900/40 p-4">
      <div className="flex items-center justify-between mb-3">
        <h2 className="text-sm uppercase tracking-wide text-slate-400">
          {t("credentials.header")}
        </h2>
        <span className="text-xs text-slate-500">
          {t("credentials.meta", { n: items.length })}
        </span>
      </div>

      {error && <div className="text-xs text-red-300 mb-2">{error}</div>}

      {items.length > 0 && (
        <ul className="divide-y divide-slate-800/60 mb-4">
          {items.map((c) => (
            <li key={c.id} className="py-2 flex items-center gap-3 text-sm">
              <span className="px-2 py-0.5 rounded bg-slate-800 text-xs text-slate-300 shrink-0">
                {c.kind}
              </span>
              <code className="text-emerald-300 truncate">{c.name}</code>
              <span className="ml-auto text-xs text-slate-500">{c.updated_at}</span>
              <button
                onClick={() => remove(c.name)}
                disabled={busy}
                className="px-2 py-1 rounded bg-red-900/60 hover:bg-red-800 text-xs disabled:opacity-50"
              >
                {t("credentials.delete")}
              </button>
            </li>
          ))}
        </ul>
      )}

      <details className="text-sm">
        <summary className="cursor-pointer text-slate-400 hover:text-slate-200">
          {t("credentials.add")}
        </summary>
        <div className="mt-3 space-y-2 border border-slate-800 rounded p-3 bg-slate-950/50">
          <div className="flex gap-2">
            <input
              placeholder={t("credentials.name_placeholder")}
              value={form.name}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              className="flex-1 bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm"
            />
            <select
              value={form.kind}
              onChange={(e) => setForm({ ...form, kind: e.target.value as Kind })}
              className="bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm"
            >
              <option value="bearer">bearer</option>
              <option value="api_key">api_key</option>
              <option value="basic">basic</option>
            </select>
          </div>

          {form.kind === "bearer" && (
            <input
              placeholder={t("credentials.token_placeholder")}
              type="password"
              value={form.token}
              onChange={(e) => setForm({ ...form, token: e.target.value })}
              className="w-full bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm font-mono"
            />
          )}
          {form.kind === "api_key" && (
            <div className="flex gap-2">
              <input
                placeholder={t("credentials.header_name_placeholder")}
                value={form.header}
                onChange={(e) => setForm({ ...form, header: e.target.value })}
                className="w-1/3 bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm"
              />
              <input
                placeholder={t("credentials.value_placeholder")}
                type="password"
                value={form.value}
                onChange={(e) => setForm({ ...form, value: e.target.value })}
                className="flex-1 bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm font-mono"
              />
            </div>
          )}
          {form.kind === "basic" && (
            <div className="flex gap-2">
              <input
                placeholder={t("credentials.username_placeholder")}
                value={form.username}
                onChange={(e) => setForm({ ...form, username: e.target.value })}
                className="flex-1 bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm"
              />
              <input
                placeholder={t("credentials.password_placeholder")}
                type="password"
                value={form.password}
                onChange={(e) => setForm({ ...form, password: e.target.value })}
                className="flex-1 bg-slate-950 border border-slate-800 rounded px-2 py-1 text-sm font-mono"
              />
            </div>
          )}

          <button
            onClick={save}
            disabled={busy || !form.name.trim()}
            className="px-4 py-1.5 rounded bg-emerald-700 hover:bg-emerald-600 disabled:opacity-50 text-sm font-medium"
          >
            {t("credentials.save_button")}
          </button>
          <p className="text-xs text-slate-500">{t("credentials.reference_hint")}</p>
        </div>
      </details>
    </section>
  );
}
