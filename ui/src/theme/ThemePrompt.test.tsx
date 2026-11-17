import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ThemePrompt } from "./ThemePrompt";
import { THEME_STORAGE_KEY } from "./useTheme";

describe("ThemePrompt", () => {
  beforeEach(async () => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
  });

  afterEach(() => {
    cleanup();
  });

  it("offers dark, light and follow-system", () => {
    render(<ThemePrompt onDone={() => {}} />);

    expect(screen.getByText("深色")).toBeTruthy();
    expect(screen.getByText("浅色")).toBeTruthy();
    expect(screen.getByText("跟随系统")).toBeTruthy();
  });

  it("starts on dark, the default", () => {
    render(<ThemePrompt onDone={() => {}} />);

    expect(screen.getByText("深色").getAttribute("aria-checked")).toBe("true");
  });

  it("previews a choice immediately but does not store it", () => {
    render(<ThemePrompt onDone={() => {}} />);

    fireEvent.click(screen.getByText("浅色"));

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();
  });

  it("stores the choice and calls onDone on confirm", async () => {
    const onDone = vi.fn();
    render(<ThemePrompt onDone={onDone} />);

    fireEvent.click(screen.getByText("浅色"));
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("light");
  });

  it("stores dark when the user just confirms the default", async () => {
    const onDone = vi.fn();
    render(<ThemePrompt onDone={onDone} />);

    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark");
  });
});
