import { useEffect, useState } from "react";
import CredentialsPanel from "./CredentialsPanel";
import PlannerPanel from "./PlannerPanel";
import RunPanel, { SAMPLE_WORKFLOW } from "./RunPanel";
import RunsHistory from "./RunsHistory";
import WelcomeOverlay from "./WelcomeOverlay";
import WorkflowList from "./WorkflowList";
import { LOCALES, useT, type Locale } from "./i18n";

type ModelsResponse = {
  models: string[];
  default: string | null;
};

type ModelsError = { error: string; hint?: string };

export default function App() {
  const { t, locale, setLocale } = useT();
  const [models, setModels] = useState<string[]>([]);
  const [selected, setSelected] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [wfText, setWfText] = useState<string>(SAMPLE_WORKFLOW);
  const [workflowListVersion, setWorkflowListVersion] = useState(0);
  const [runHistoryVersion, setRunHistoryVersion] = useState(0);
  const [galleryOpen, setGalleryOpen] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    fetch("/api/models")
      .then(async (r) => {
        const body = (await r.json()) as ModelsResponse | ModelsError;
        if (cancelled) return;
        if (!r.ok || "error" in body) {
          const err = body as ModelsError;
          setError(err.hint ? `${err.error} — ${err.hint}` : err.error);
          setModels([]);
          return;
        }
        setModels(body.models);
        setSelected(body.default ?? body.models[0] ?? "");
        setError(null);
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      })
      .finally(() => !cancelled && setLoading(false));
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div className="min-h-screen flex flex-col">
      <header className="border-b border-slate-800 px-6 py-4 flex items-center justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold">Fortress Flow</h1>
          <p className="text-xs text-slate-400">{t("app.subtitle")}</p>
        </div>
        <div className="flex items-center gap-3">
          <LanguagePicker locale={locale} onChange={setLocale} />
          <ModelPicker
            models={models}
            selected={selected}
            onChange={setSelected}
            disabled={loading || !!error}
          />
        </div>
      </header>

      <main className="flex-1 p-6 space-y-4">
        <Section title={t("app.section_status")}>
          {loading && <p className="text-slate-400">{t("app.loading_models")}</p>}
          {error && (
            <div className="rounded border border-red-900 bg-red-950/40 p-3 text-sm">
              <strong className="text-red-300">{t("app.ollama_unreachable")}:</strong>{" "}
              <span className="text-red-200">{error}</span>
            </div>
          )}
          {!loading && !error && (
            <p className="text-slate-300">
              {t(
                models.length === 1 ? "app.models_found_one" : "app.models_found_many",
                { n: models.length },
              )}{" "}
              <code className="text-emerald-300">{selected}</code>
            </p>
          )}
        </Section>

        <WorkflowList
          refreshToken={workflowListVersion}
          onLoad={setWfText}
        />

        <CredentialsPanel />

        <PlannerPanel model={selected} onWorkflow={setWfText} />

        <RunPanel
          wfText={wfText}
          onWfTextChange={setWfText}
          onSaved={() => setWorkflowListVersion((v) => v + 1)}
          onRunFinished={() => setRunHistoryVersion((v) => v + 1)}
          galleryOpen={galleryOpen}
          onOpenGallery={() => setGalleryOpen(true)}
          onCloseGallery={() => setGalleryOpen(false)}
          model={selected}
        />

        <RunsHistory refreshToken={runHistoryVersion} />

      </main>
      <WelcomeOverlay onOpenGallery={() => setGalleryOpen(true)} />
    </div>
  );
}

function ModelPicker(props: {
  models: string[];
  selected: string;
  onChange: (v: string) => void;
  disabled: boolean;
}) {
  const { t } = useT();
  return (
    <label className="text-sm flex items-center gap-2">
      <span className="text-slate-400">{t("app.model_label")}</span>
      <select
        className="bg-slate-900 border border-slate-700 rounded px-2 py-1 disabled:opacity-50"
        value={props.selected}
        disabled={props.disabled || props.models.length === 0}
        onChange={(e) => props.onChange(e.target.value)}
      >
        {props.models.length === 0 && <option value="">—</option>}
        {props.models.map((m) => (
          <option key={m} value={m}>
            {m}
          </option>
        ))}
      </select>
    </label>
  );
}

function LanguagePicker({
  locale,
  onChange,
}: {
  locale: Locale;
  onChange: (l: Locale) => void;
}) {
  const { t } = useT();
  return (
    <label className="text-sm flex items-center gap-2">
      <span className="text-slate-400">{t("app.language_label")}</span>
      <select
        className="bg-slate-900 border border-slate-700 rounded px-2 py-1"
        value={locale}
        onChange={(e) => onChange(e.target.value as Locale)}
      >
        {LOCALES.map((l) => (
          <option key={l.code} value={l.code}>
            {l.label}
          </option>
        ))}
      </select>
    </label>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="rounded-lg border border-slate-800 bg-slate-900/40 p-4">
      <h2 className="text-sm uppercase tracking-wide text-slate-400 mb-2">{title}</h2>
      {children}
    </section>
  );
}
