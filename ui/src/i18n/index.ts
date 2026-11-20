import i18next, { type i18n as I18n } from "i18next";
import { initReactI18next } from "react-i18next";

import en from "./en.json";
import zh from "./zh.json";

export const STORAGE_KEY = "serux.language";
export type Language = "en" | "zh";
export const LANGUAGES: readonly Language[] = ["en", "zh"];
export const resources = { en: { translation: en }, zh: { translation: zh } } as const;

type InitOptions = {
  /** Overrides the detected list of OS locales. Tests set this. */
  navigatorLanguages?: readonly string[];
};

/** Choose a supported language for a list of locale tags (DESIGN.md 4.16). */
export function detectLanguage(locales: readonly string[]): Language {
  for (const raw of locales) {
    const tag = raw.toLowerCase();
    if (tag.startsWith("zh")) return "zh";
    if (tag.startsWith("en")) return "en";
  }
  return "en";
}

/** True until the user has confirmed a language on the first-run prompt. */
export function needsLanguageChoice(): boolean {
  if (typeof localStorage === "undefined") return true;
  return localStorage.getItem(STORAGE_KEY) === null;
}

/** Remember the user's choice and mirror it on <html lang>. */
export function persistLanguage(language: Language): void {
  if (typeof localStorage !== "undefined") localStorage.setItem(STORAGE_KEY, language);
  if (typeof document !== "undefined") document.documentElement.lang = language;
}

export function readStoredLanguage(): Language | null {
  if (typeof localStorage === "undefined") return null;
  const value = localStorage.getItem(STORAGE_KEY);
  return value === "en" || value === "zh" ? value : null;
}

function readSystemLocales(options: InitOptions): readonly string[] {
  if (options.navigatorLanguages !== undefined) return options.navigatorLanguages;
  if (typeof navigator === "undefined") return [];
  return navigator.languages;
}

function onLanguageChanged(language: string): void {
  if (language === "en" || language === "zh") persistLanguage(language);
}

/**
 * Initialise i18next. The detected language is applied but not stored, so the
 * first-run prompt still appears until the user confirms (needsLanguageChoice).
 * Safe to call again; each call re-detects.
 */
export async function initI18n(options: InitOptions = {}): Promise<I18n> {
  const initial = readStoredLanguage() ?? detectLanguage(readSystemLocales(options));

  // Detach first: applying the detected language must not count as a choice.
  i18next.off("languageChanged", onLanguageChanged);
  if (i18next.isInitialized) {
    await i18next.changeLanguage(initial);
  } else {
    await i18next.use(initReactI18next).init({
      resources,
      lng: initial,
      fallbackLng: "en",
      supportedLngs: [...LANGUAGES],
      interpolation: { escapeValue: false },
    });
  }
  if (typeof document !== "undefined") document.documentElement.lang = initial;
  i18next.on("languageChanged", onLanguageChanged);

  return i18next;
}
