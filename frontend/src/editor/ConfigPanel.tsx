// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * ConfigPanel — right-hand panel shown when a node is selected. Renders a
 * schema-driven form: picks a widget per property based on its JSON-Schema
 * type + format + `x-ff-widget` hint, and streams edits back to the store
 * via `updateConfig`. No per-field save button — dispatch is immediate.
 *
 * Widget decision table (in `widgetFor`):
 *   enum                                      → select
 *   property name = "credential"              → CredentialPicker
 *   x-ff-widget = "credential"                → CredentialPicker
 *   x-ff-widget = "jinja" | "jq"              → mono textarea
 *   x-ff-widget = "json"                      → json textarea
 *   type = "boolean"                          → checkbox
 *   type = "integer" | "number"               → number
 *   format = "uri"                            → url
 *   type = "object" | "array"                 → json textarea
 *   otherwise (string / unset)                → text
 */

import { useEffect, useMemo, useState } from "react";
import { useT } from "../i18n";
import CredentialPicker from "./CredentialPicker";
import type { NodeDescriptor, NodeSchema, PropertySchema } from "./nodeCatalog";
import type { NodeState } from "./types";
import type { NodeLastResult } from "./WorkflowEditor";

export default function ConfigPanel({
  node,
  descriptor,
  lastResult,
  onChange,
  onDelete,
}: {
  node: NodeState;
  descriptor: NodeDescriptor | undefined;
  lastResult?: NodeLastResult;
  onChange: (config: Record<string, unknown>) => void;
  onDelete: () => void;
}) {
  const { t } = useT();
  const schema: NodeSchema = descriptor?.schema ?? { type: "object", properties: {} };
  const required = new Set(schema.required ?? []);

  const properties = Object.entries(schema.properties ?? {});

  const setField = (name: string, value: unknown) => {
    const next = { ...node.config };
    if (value === undefined || value === "" || value === null) {
      delete next[name];
    } else {
      next[name] = value;
    }
    onChange(next);
  };

  const missingRequired = useMemo(
    () =>
      [...required].filter(
        (k) => node.config[k] === undefined || node.config[k] === "",
      ),
    [required, node.config],
  );

  return (
    <aside className="w-80 shrink-0 border border-slate-800 bg-slate-950/40 rounded overflow-y-auto">
      <div className="p-3 border-b border-slate-800 flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="text-[10px] uppercase tracking-wide text-slate-500">
            {t("editor.selected_node")}
          </div>
          <div className="text-sm font-mono text-emerald-300 truncate">
            {node.id}
          </div>
          <div className="text-xs text-slate-400 truncate">{node.kind}</div>
        </div>
        <button
          onClick={onDelete}
          className="text-xs text-red-400 hover:text-red-300 border border-red-800/50 rounded px-2 py-1"
          title={t("editor.delete_node")}
        >
          {t("editor.delete")}
        </button>
      </div>

      {schema.description && (
        <p className="text-xs text-slate-400 px-3 pt-2 leading-relaxed">
          {schema.description}
        </p>
      )}

      <div className="p-3 space-y-3">
        {properties.length === 0 && (
          <div className="text-xs text-slate-500">{t("editor.no_config")}</div>
        )}
        {properties.map(([name, prop]) => (
          <SchemaField
            key={name}
            name={name}
            prop={prop}
            value={node.config[name]}
            required={required.has(name)}
            onChange={(v) => setField(name, v)}
          />
        ))}
      </div>

      {missingRequired.length > 0 && (
        <div className="mx-3 mb-3 text-xs text-amber-400 border border-amber-900/50 rounded px-2 py-1.5">
          {t("editor.missing_required")}: {missingRequired.join(", ")}
        </div>
      )}

      {lastResult && <LastResultSection result={lastResult} />}
    </aside>
  );
}

function LastResultSection({ result }: { result: NodeLastResult }) {
  const { t } = useT();
  const [open, setOpen] = useState(true);
  const body = (() => {
    switch (result.kind) {
      case "succeeded": {
        try {
          return JSON.stringify(result.output, null, 2);
        } catch {
          return String(result.output);
        }
      }
      case "failed":
        return result.error;
      case "skipped":
        return result.reason;
    }
  })();
  const tone =
    result.kind === "succeeded"
      ? "border-emerald-800/50 text-emerald-300"
      : result.kind === "failed"
        ? "border-red-800/50 text-red-300"
        : "border-slate-700 text-slate-400";
  return (
    <div className="border-t border-slate-800 mt-2">
      <button
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center justify-between px-3 py-2 text-[11px] uppercase tracking-wide text-slate-400 hover:text-slate-200"
      >
        <span>
          {t("editor.last_result")}{" "}
          <span className={tone.split(" ").pop()}>({result.kind})</span>
        </span>
        <span className="text-slate-600">{open ? "▾" : "▸"}</span>
      </button>
      {open && (
        <pre
          className={`mx-3 mb-3 p-2 rounded bg-slate-950 border text-[11px] whitespace-pre-wrap break-words max-h-64 overflow-auto ${tone}`}
        >
          {body}
        </pre>
      )}
    </div>
  );
}

// ─── fields ────────────────────────────────────────────────────────────────

type Widget =
  | "enum"
  | "credential"
  | "jinja"
  | "jq"
  | "json"
  | "boolean"
  | "integer"
  | "number"
  | "uri"
  | "text";

export function widgetFor(name: string, prop: PropertySchema): Widget {
  if (prop.enum && prop.enum.length > 0) return "enum";
  if (name === "credential") return "credential";
  if (prop["x-ff-widget"] === "credential") return "credential";
  if (prop["x-ff-widget"] === "jinja") return "jinja";
  if (prop["x-ff-widget"] === "jq") return "jq";
  if (prop["x-ff-widget"] === "json") return "json";
  if (prop.type === "boolean") return "boolean";
  if (prop.type === "integer") return "integer";
  if (prop.type === "number") return "number";
  if (prop.format === "uri") return "uri";
  if (prop.type === "object" || prop.type === "array") return "json";
  return "text";
}

function SchemaField({
  name,
  prop,
  value,
  required,
  onChange,
}: {
  name: string;
  prop: PropertySchema;
  value: unknown;
  required: boolean;
  onChange: (v: unknown) => void;
}) {
  const widget = widgetFor(name, prop);
  const label = prop.title ?? name;

  return (
    <div>
      <label className="flex items-center gap-1 text-xs text-slate-300 mb-1">
        <span>{label}</span>
        {required && <span className="text-amber-400">*</span>}
        <span className="text-slate-600 font-mono">{name}</span>
      </label>
      <FieldWidget
        widget={widget}
        prop={prop}
        value={value}
        onChange={onChange}
      />
      {prop.description && (
        <p className="text-[11px] text-slate-500 mt-1 leading-snug">
          {prop.description}
        </p>
      )}
    </div>
  );
}

function FieldWidget({
  widget,
  prop,
  value,
  onChange,
}: {
  widget: Widget;
  prop: PropertySchema;
  value: unknown;
  onChange: (v: unknown) => void;
}) {
  const defaultStyle =
    "w-full bg-slate-900 border border-slate-700 rounded px-2 py-1 text-sm";

  switch (widget) {
    case "enum":
      return (
        <select
          className={defaultStyle}
          value={(value as string) ?? ""}
          onChange={(e) => onChange(e.target.value || undefined)}
        >
          <option value="">—</option>
          {(prop.enum ?? []).map((opt) => {
            const v = String(opt);
            return (
              <option key={v} value={v}>
                {v}
              </option>
            );
          })}
        </select>
      );
    case "credential":
      return (
        <CredentialPicker
          value={(value as string) ?? ""}
          onChange={(v) => onChange(v || undefined)}
        />
      );
    case "boolean":
      return (
        <label className="flex items-center gap-2 text-sm text-slate-300">
          <input
            type="checkbox"
            checked={Boolean(value)}
            onChange={(e) => onChange(e.target.checked)}
            className="h-4 w-4"
          />
          <span className="text-xs text-slate-500">
            {value ? "true" : (prop.default as string | undefined) ?? "false"}
          </span>
        </label>
      );
    case "integer":
    case "number":
      return (
        <input
          type="number"
          className={defaultStyle}
          value={value === undefined || value === null ? "" : String(value)}
          min={prop.minimum}
          max={prop.maximum}
          placeholder={
            prop.default !== undefined ? String(prop.default) : undefined
          }
          onChange={(e) => {
            const raw = e.target.value;
            if (raw === "") return onChange(undefined);
            const n = widget === "integer" ? parseInt(raw, 10) : parseFloat(raw);
            onChange(Number.isFinite(n) ? n : undefined);
          }}
        />
      );
    case "uri":
      return (
        <input
          type="url"
          className={defaultStyle}
          value={(value as string) ?? ""}
          placeholder="https://…  or  https://…/{{ inputs.prev.field }}"
          onChange={(e) => onChange(e.target.value || undefined)}
        />
      );
    case "jinja":
    case "jq":
      return (
        <textarea
          rows={widget === "jinja" ? 3 : 2}
          className={`${defaultStyle} font-mono min-h-[60px]`}
          value={(value as string) ?? ""}
          placeholder={
            widget === "jinja"
              ? "MiniJinja, e.g. Hello {{ name }} — filters supported"
              : "jq expression"
          }
          onChange={(e) => onChange(e.target.value || undefined)}
        />
      );
    case "json":
      return (
        <JsonFieldEditor
          value={value}
          onChange={onChange}
          placeholder={prop.description ?? "JSON"}
        />
      );
    case "text":
    default:
      return (
        <input
          type="text"
          className={defaultStyle}
          value={(value as string) ?? ""}
          placeholder={
            prop.default !== undefined ? String(prop.default) : undefined
          }
          onChange={(e) => onChange(e.target.value || undefined)}
        />
      );
  }
}

function JsonFieldEditor({
  value,
  onChange,
  placeholder,
}: {
  value: unknown;
  onChange: (v: unknown) => void;
  placeholder?: string;
}) {
  // Local buffer lets the user type invalid intermediate states (`{"a"`) without
  // round-tripping through the store. Parse on blur; flash red on invalid JSON.
  const initial = value === undefined ? "" : JSON.stringify(value, null, 2);
  const [text, setText] = useState(initial);
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState(false);

  useEffect(() => {
    if (!dirty) setText(initial);
  }, [initial, dirty]);

  return (
    <textarea
      rows={4}
      className={`w-full bg-slate-900 border ${error ? "border-red-500" : "border-slate-700"} rounded px-2 py-1 text-sm font-mono min-h-[100px]`}
      value={text}
      placeholder={placeholder}
      onChange={(e) => {
        setText(e.target.value);
        setDirty(true);
      }}
      onBlur={() => {
        setDirty(false);
        if (text.trim() === "") {
          setError(false);
          onChange(undefined);
          return;
        }
        try {
          onChange(JSON.parse(text));
          setError(false);
        } catch {
          setError(true);
        }
      }}
    />
  );
}
