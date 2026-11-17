import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { applyTheme, needsThemeChoice, resolveTheme, THEME_STORAGE_KEY, useTheme } from "./useTheme";

describe("resolveTheme", () => {
  it("returns dark and light unchanged", () => {
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme("light", true)).toBe("light");
  });

  it("follows the system preference for system", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
  });
});

describe("applyTheme", () => {
  beforeEach(() => {
    document.documentElement.removeAttribute("data-theme");
  });

  it("sets data-theme on the root element", () => {
    applyTheme("light");

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });
});

describe("useTheme", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
  });

  afterEach(() => {
    cleanup();
  });

  it("defaults to dark when nothing is stored (ADR-0019)", () => {
    const { result } = renderHook(() => useTheme({ systemPrefersDark: false }));

    expect(result.current.preference).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  });

  it("restores a stored preference", () => {
    localStorage.setItem(THEME_STORAGE_KEY, "light");

    const { result } = renderHook(() => useTheme({ systemPrefersDark: true }));

    expect(result.current.preference).toBe("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("ignores a stored value that is not a theme", () => {
    localStorage.setItem(THEME_STORAGE_KEY, "solarized");

    const { result } = renderHook(() => useTheme({ systemPrefersDark: true }));

    expect(result.current.preference).toBe("dark");
  });

  it("applies and stores the new preference", () => {
    const { result } = renderHook(() => useTheme({ systemPrefersDark: true }));

    act(() => result.current.setPreference("light"));

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("light");
  });

  it("resolves system to the current operating system preference", () => {
    const { result } = renderHook(() => useTheme({ systemPrefersDark: false }));

    act(() => result.current.setPreference("system"));

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("does not store the default, so the first-run prompt still shows", () => {
    renderHook(() => useTheme({ systemPrefersDark: true }));

    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();
    expect(needsThemeChoice()).toBe(true);
  });

  it("stops asking once a theme has been stored", () => {
    localStorage.setItem(THEME_STORAGE_KEY, "dark");

    expect(needsThemeChoice()).toBe(false);
  });
});
