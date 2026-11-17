import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LanguagePrompt } from "./LanguagePrompt";
import { initI18n, STORAGE_KEY } from "./index";

describe("LanguagePrompt", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
  });

  it("shows the prompt in the detected system language", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    render(<LanguagePrompt onDone={() => {}} />);

    expect(screen.getByText("选择界面语言")).toBeTruthy();
  });

  it("offers both languages by their own names", async () => {
    await initI18n({ navigatorLanguages: ["en-US"] });

    render(<LanguagePrompt onDone={() => {}} />);

    expect(screen.getByText("中文")).toBeTruthy();
    expect(screen.getByText("English")).toBeTruthy();
  });

  it("does not persist anything until the user confirms", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    render(<LanguagePrompt onDone={() => {}} />);

    expect(localStorage.getItem(STORAGE_KEY)).toBeNull();
  });

  it("persists the chosen language and calls onDone on confirm", async () => {
    const i18n = await initI18n({ navigatorLanguages: ["zh-CN"] });
    const onDone = vi.fn();
    render(<LanguagePrompt onDone={onDone} />);

    fireEvent.click(screen.getByText("English"));
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(i18n.language).toBe("en");
    expect(localStorage.getItem(STORAGE_KEY)).toBe("en");
  });

  it("persists the detected language when the user just confirms", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    const onDone = vi.fn();
    render(<LanguagePrompt onDone={onDone} />);

    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(localStorage.getItem(STORAGE_KEY)).toBe("zh");
  });
});
