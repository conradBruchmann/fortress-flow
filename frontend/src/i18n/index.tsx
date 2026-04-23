/**
 * Tiny in-house i18n layer. ~60 strings, no external lib.
 *
 * - Locale is auto-detected from `navigator.language` on first load.
 * - User override is persisted in localStorage under `ff-locale`.
 * - Missing keys fall back first to English, then to the key itself.
 * - Variable interpolation via `{name}` placeholders: `t("key", {n: 5})`.
 *
 * Adding a language: drop a JSON file in `locales/`, import it below,
 * add an entry to `LOCALES`. That's it — every TSX component picks it up
 * through the `useT()` hook.
 */
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import en from "./locales/en.json";
import de from "./locales/de.json";
import zh from "./locales/zh.json";
import es from "./locales/es.json";
import fr from "./locales/fr.json";
import ja from "./locales/ja.json";
import pt from "./locales/pt.json";

export type Locale = "en" | "de" | "zh" | "es" | "fr" | "ja" | "pt";

export const LOCALES: { code: Locale; label: string }[] = [
  { code: "en", label: "English" },
  { code: "de", label: "Deutsch" },
  { code: "zh", label: "中文" },
  { code: "es", label: "Español" },
  { code: "fr", label: "Français" },
  { code: "ja", label: "日本語" },
  { code: "pt", label: "Português" },
];

type Dict = Record<string, string>;
const DICTS: Record<Locale, Dict> = {
  en: en as Dict,
  de: de as Dict,
  zh: zh as Dict,
  es: es as Dict,
  fr: fr as Dict,
  ja: ja as Dict,
  pt: pt as Dict,
};

function detectLocale(): Locale {
  try {
    const stored = localStorage.getItem("ff-locale") as Locale | null;
    if (stored && stored in DICTS) return stored;
  } catch {
    /* ignore */
  }
  const browser = (navigator.language || "en").slice(0, 2).toLowerCase();
  return (browser in DICTS ? browser : "en") as Locale;
}

type Ctx = {
  locale: Locale;
  setLocale: (l: Locale) => void;
  t: (key: string, vars?: Record<string, string | number>) => string;
};

const LocaleCtx = createContext<Ctx>({
  locale: "en",
  setLocale: () => {},
  t: (k) => k,
});

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(detectLocale);
  useEffect(() => {
    try {
      localStorage.setItem("ff-locale", locale);
    } catch {
      /* ignore */
    }
    document.documentElement.lang = locale;
  }, [locale]);

  const t = (key: string, vars?: Record<string, string | number>): string => {
    let s = DICTS[locale][key] ?? DICTS.en[key] ?? key;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) {
        s = s.replaceAll(`{${k}}`, String(v));
      }
    }
    return s;
  };

  return (
    <LocaleCtx.Provider value={{ locale, setLocale: setLocaleState, t }}>
      {children}
    </LocaleCtx.Provider>
  );
}

export function useT() {
  return useContext(LocaleCtx);
}
