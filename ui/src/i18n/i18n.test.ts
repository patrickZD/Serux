// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";

import {
  detectLanguage,
  initI18n,
  needsLanguageChoice,
  resources,
  STORAGE_KEY,
} from "./index";

describe("initI18n", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.lang = "";
  });

  it("loads English and Chinese resources", () => {
    expect(Object.keys(resources).sort()).toEqual(["en", "zh"]);
  });

  it("uses Chinese for a zh-CN system locale on first run", async () => {
    const i18n = await initI18n({ navigatorLanguages: ["zh-CN"] });

    expect(i18n.language).toBe("zh");
  });

  it("falls back to English for unsupported locales", async () => {
    const i18n = await initI18n({ navigatorLanguages: ["fr-FR"] });

    expect(i18n.language).toBe("en");
  });

  it("honors the stored choice over the system locale", async () => {
    localStorage.setItem(STORAGE_KEY, "en");

    const i18n = await initI18n({ navigatorLanguages: ["zh-CN"] });

    expect(i18n.language).toBe("en");
  });

  it("persists the language when it is changed at runtime", async () => {
    const i18n = await initI18n({ navigatorLanguages: ["zh-CN"] });

    await i18n.changeLanguage("en");

    expect(localStorage.getItem(STORAGE_KEY)).toBe("en");
  });

  it("does not persist the detected language, so the first-run prompt still shows", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    expect(localStorage.getItem(STORAGE_KEY)).toBeNull();
    expect(needsLanguageChoice()).toBe(true);
  });

  it("stops asking once a language has been stored", async () => {
    localStorage.setItem(STORAGE_KEY, "zh");

    expect(needsLanguageChoice()).toBe(false);
  });

  it("writes the active language to <html lang>", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    expect(document.documentElement.lang).toBe("zh");
  });
});

describe("detectLanguage", () => {
  it("matches zh-* to Chinese", () => {
    expect(detectLanguage(["zh-TW"])).toBe("zh");
    expect(detectLanguage(["zh"])).toBe("zh");
  });

  it("matches en-* to English", () => {
    expect(detectLanguage(["en-GB"])).toBe("en");
  });

  it("falls back to English for other locales", () => {
    expect(detectLanguage(["de-DE", "ja-JP"])).toBe("en");
  });

  it("returns English for an empty list", () => {
    expect(detectLanguage([])).toBe("en");
  });
});
