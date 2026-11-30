import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import i18next from "i18next";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { terminalFontFamily } from "../terminal/font";
import { DEFAULT_SETTINGS, type Settings, type SettingsState } from "./api";
import { useSettings } from "./useSettings";

beforeEach(async () => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.style.removeProperty("--srx-font-size");
  document.documentElement.style.removeProperty("--srx-font-mono");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const state = (over: Partial<Settings> = {}, extra: Partial<SettingsState> = {}): SettingsState => ({
  settings: { ...DEFAULT_SETTINGS, ...over },
  problem: null,
  sessionsPath: "/home/.serux/sessions",
  ...extra,
});

/** A backend the test controls: what it holds, and every write it was asked for. */
function backend(initial: SettingsState) {
  const writes: Settings[] = [];
  let failNext: string | null = null;
  const api = {
    get: vi.fn(async () => initial),
    set: vi.fn(async (s: Settings) => {
      if (failNext !== null) {
        const message = failNext;
        failNext = null;
        throw new Error(message);
      }
      writes.push(s);
      return s;
    }),
  };
  return { api, writes, failNext: (m: string) => (failNext = m) };
}

const setup = async (initial: SettingsState) => {
  const b = backend(initial);
  const hook = renderHook(() => useSettings(b.api));
  await waitFor(() => expect(hook.result.current.loaded).toBe(true));
  return { b, hook };
};

describe("useSettings loading", () => {
  it("is not loaded until the backend has answered", async () => {
    let answer: (s: SettingsState) => void = () => {};
    const api = { get: () => new Promise<SettingsState>((r) => (answer = r)), set: vi.fn() };

    const { result } = renderHook(() => useSettings(api));
    expect(result.current.loaded).toBe(false);
    await act(async () => answer(state()));

    expect(result.current.loaded).toBe(true);
  });

  it("carries on with the defaults when the backend cannot be asked", async () => {
    const api = { get: vi.fn(async () => Promise.reject(new Error("no backend"))), set: vi.fn() };

    const { result } = renderHook(() => useSettings(api));

    await waitFor(() => expect(result.current.loaded).toBe(true));
    expect(result.current.settings).toEqual(DEFAULT_SETTINGS);
    expect(api.set).not.toHaveBeenCalled();
  });

  it("exposes the reason and the path the backend gave", async () => {
    const { hook } = await setup(state({}, { problem: "config.toml: broken" }));

    expect(hook.result.current.problem).toBe("config.toml: broken");
    expect(hook.result.current.sessionsPath).toBe("/home/.serux/sessions");
  });

  it("applies what the file says: language, theme and font size, and caches the first two", async () => {
    await setup(state({ language: "zh", theme: "light", fontSize: 16 }));

    expect(i18next.language).toBe("zh");
    expect(localStorage.getItem("serux.language")).toBe("zh");
    expect(localStorage.getItem("serux.theme")).toBe("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(document.documentElement.style.getPropertyValue("--srx-font-size")).toBe("16px");
  });

  it("lets the file win over what the cache holds", async () => {
    localStorage.setItem("serux.language", "en");
    localStorage.setItem("serux.theme", "dark");

    const { b } = await setup(state({ language: "zh", theme: "light" }));

    expect(localStorage.getItem("serux.language")).toBe("zh");
    expect(localStorage.getItem("serux.theme")).toBe("light");
    expect(b.writes).toEqual([]);
  });

  it("moves a choice made before settings existed from the cache into the file", async () => {
    localStorage.setItem("serux.language", "zh");
    localStorage.setItem("serux.theme", "system");

    const { b, hook } = await setup(state());

    await waitFor(() => expect(b.writes).toHaveLength(1));
    expect(b.writes[0]).toMatchObject({ language: "zh", theme: "system" });
    expect(hook.result.current.settings.language).toBe("zh");
  });

  it("writes nothing when neither the file nor the cache has a choice", async () => {
    const { b } = await setup(state());

    expect(b.writes).toEqual([]);
  });

  it("does not overwrite a file it could not read, even if the cache has a choice", async () => {
    localStorage.setItem("serux.language", "zh");

    const { b } = await setup(state({}, { problem: "config.toml: broken" }));

    expect(b.api.set).not.toHaveBeenCalled();
  });
});

describe("useSettings update", () => {
  it("writes the whole settings with the change and shows what the backend returned", async () => {
    const { b, hook } = await setup(state({ fontSize: 14 }));

    await act(async () => hook.result.current.update({ retention: "90d" }));

    expect(b.writes).toEqual([{ ...DEFAULT_SETTINGS, fontSize: 14, retention: "90d" }]);
    expect(hook.result.current.settings.retention).toBe("90d");
  });

  it("applies a language change once it is saved", async () => {
    const { hook } = await setup(state());

    await act(async () => hook.result.current.update({ language: "zh" }));

    expect(i18next.language).toBe("zh");
    expect(localStorage.getItem("serux.language")).toBe("zh");
  });

  it("applies a theme change once it is saved", async () => {
    const { hook } = await setup(state());

    await act(async () => hook.result.current.update({ theme: "light" }));

    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(localStorage.getItem("serux.theme")).toBe("light");
  });

  it("gives code in the chat the terminal's font, the person's choice first", async () => {
    const mono = () => document.documentElement.style.getPropertyValue("--srx-font-mono");
    const { hook } = await setup(state());
    expect(mono()).toBe(terminalFontFamily(""));

    await act(async () => hook.result.current.update({ fontFamily: "Fira Code" }));

    expect(mono()).toBe(terminalFontFamily("Fira Code"));
    expect(mono().startsWith('"Fira Code", ')).toBe(true);
  });

  it("applies a font size once it is saved", async () => {
    const { hook } = await setup(state());

    await act(async () => hook.result.current.update({ fontSize: 17 }));

    expect(document.documentElement.style.getPropertyValue("--srx-font-size")).toBe("17px");
  });

  it("changes nothing on screen when the write fails, and says why", async () => {
    const { b, hook } = await setup(state({ language: "en", theme: "dark" }));
    b.failNext("could not read or save the settings");

    await expect(
      act(async () => hook.result.current.update({ language: "zh", theme: "light", fontSize: 18 })),
    ).rejects.toThrow("could not read or save the settings");

    expect(hook.result.current.settings.language).toBe("en");
    expect(i18next.language).toBe("en");
    expect(localStorage.getItem("serux.theme")).toBe("dark");
    expect(document.documentElement.style.getPropertyValue("--srx-font-size")).toBe("13px");
  });

  it("keeps working after a failed write", async () => {
    const { b, hook } = await setup(state());
    b.failNext("nope");
    await expect(act(async () => hook.result.current.update({ fontSize: 15 }))).rejects.toThrow("nope");

    await act(async () => hook.result.current.update({ fontSize: 16 }));

    expect(hook.result.current.settings.fontSize).toBe(16);
  });

  it("runs quick changes one after another, each on top of the last", async () => {
    const order: number[] = [];
    let release: () => void = () => {};
    const api = {
      get: async () => state(),
      set: vi.fn(async (s: Settings) => {
        order.push(s.fontSize);
        // Only the first write is held back.
        if (order.length === 1) {
          await new Promise<void>((r) => (release = r));
        }
        return s;
      }),
    };
    const hook = renderHook(() => useSettings(api));
    await waitFor(() => expect(hook.result.current.loaded).toBe(true));

    let first: Promise<void> = Promise.resolve();
    let second: Promise<void> = Promise.resolve();
    act(() => {
      first = hook.result.current.update({ fontSize: 14 });
      second = hook.result.current.update({ retention: "30d" });
    });
    // The second write has not started while the first is still being written.
    await waitFor(() => expect(api.set).toHaveBeenCalledTimes(1));
    expect(api.set).toHaveBeenCalledTimes(1);
    await act(async () => {
      release();
      await first;
      await second;
    });

    expect(order).toEqual([14, 14]);
    expect(api.set.mock.calls[1]?.[0]).toMatchObject({ fontSize: 14, retention: "30d" });
    expect(hook.result.current.settings).toMatchObject({ fontSize: 14, retention: "30d" });
  });
});

describe("useSettings adopting a first-run choice", () => {
  it("writes the language and theme the prompts just cached", async () => {
    const { b, hook } = await setup(state());
    localStorage.setItem("serux.language", "zh");
    localStorage.setItem("serux.theme", "dark");

    await act(async () => hook.result.current.adoptCachedChoices());

    expect(b.writes.at(-1)).toMatchObject({ language: "zh", theme: "dark" });
  });

  it("writes nothing when there is nothing new to adopt", async () => {
    const { b, hook } = await setup(state({ language: "zh", theme: "dark" }));
    localStorage.setItem("serux.language", "zh");
    localStorage.setItem("serux.theme", "dark");

    await act(async () => hook.result.current.adoptCachedChoices());

    expect(b.writes).toEqual([]);
  });

  it("does not fail the window when the write cannot be made", async () => {
    const { b, hook } = await setup(state());
    localStorage.setItem("serux.language", "zh");
    b.failNext("disk full");

    await expect(act(async () => hook.result.current.adoptCachedChoices())).resolves.toBeUndefined();
  });
});

describe("useSettings gaps found by mutation", () => {
  it("does not adopt a first-run choice over a file it could not read", async () => {
    const { b, hook } = await setup(state({}, { problem: "config.toml: broken" }));
    localStorage.setItem("serux.language", "zh");

    await act(async () => hook.result.current.adoptCachedChoices());

    expect(b.api.set).not.toHaveBeenCalled();
  });

  it("applies nothing if the window went away before the file was read", async () => {
    let answer: (s: SettingsState) => void = () => {};
    const api = { get: () => new Promise<SettingsState>((r) => (answer = r)), set: vi.fn() };
    const { unmount } = renderHook(() => useSettings(api));
    unmount();

    await act(async () => answer(state({ language: "zh", theme: "light", fontSize: 18 })));

    expect(i18next.language).toBe("en");
    expect(document.documentElement.style.getPropertyValue("--srx-font-size")).toBe("");
    expect(localStorage.getItem("serux.theme")).toBeNull();
  });

  it("shows what the backend kept, which may differ from what was asked", async () => {
    const api = {
      get: async () => state({ fontSize: 13 }),
      // The backend answers with a value of its own.
      set: vi.fn(async (s: Settings) => ({ ...s, fontSize: 15 })),
    };
    const hook = renderHook(() => useSettings(api));
    await waitFor(() => expect(hook.result.current.loaded).toBe(true));

    await act(async () => hook.result.current.update({ fontSize: 17 }));

    expect(hook.result.current.settings.fontSize).toBe(15);
    expect(document.documentElement.style.getPropertyValue("--srx-font-size")).toBe("15px");
  });

  it("remembers the language of the file in the cache even when it is the one already shown", async () => {
    // English is already showing; the file says English too. The cache still has
    // to learn it, or the next start would not know a choice was made.
    expect(localStorage.getItem("serux.language")).toBeNull();

    await setup(state({ language: "en" }));

    expect(localStorage.getItem("serux.language")).toBe("en");
  });
});

describe("useSettings queue after a failure", () => {
  it("still runs a change queued behind one that fails", async () => {
    let release: () => void = () => {};
    let calls = 0;
    const api = {
      get: async () => state(),
      set: vi.fn(async (s: Settings) => {
        calls += 1;
        if (calls === 1) {
          await new Promise<void>((r) => (release = r));
          throw new Error("first fails");
        }
        return s;
      }),
    };
    const hook = renderHook(() => useSettings(api));
    await waitFor(() => expect(hook.result.current.loaded).toBe(true));

    let first: Promise<void> = Promise.resolve();
    let second: Promise<void> = Promise.resolve();
    act(() => {
      first = hook.result.current.update({ fontSize: 14 });
      second = hook.result.current.update({ retention: "30d" });
    });
    first.catch(() => {});
    await waitFor(() => expect(api.set).toHaveBeenCalledTimes(1));
    await act(async () => {
      release();
      await first.catch(() => {});
      await second;
    });

    // The second change was written, and on top of the unchanged settings.
    expect(api.set).toHaveBeenCalledTimes(2);
    expect(api.set.mock.calls[1]?.[0]).toMatchObject({ fontSize: 13, retention: "30d" });
    expect(hook.result.current.settings.retention).toBe("30d");
  });
});

describe("useSettings sessions folder (DESIGN.md 4.13.1)", () => {
  it("shows the folder the backend reports after a choice, and keeps the old one when refused", async () => {
    const setSessionsDir = vi
      .fn()
      .mockResolvedValueOnce({ sessionsPath: "/data/rec", sessionsCustom: true })
      .mockRejectedValueOnce({ message: "invalid input: sessionsDir.notWritable" });
    const api = { get: vi.fn(async () => state()), set: vi.fn(async (s: Settings) => s), setSessionsDir };
    const { result } = renderHook(() => useSettings(api));
    await waitFor(() => expect(result.current.loaded).toBe(true));
    expect(result.current.sessionsCustom).toBe(false);

    await act(async () => {
      await result.current.chooseSessionsDir("/data/rec");
    });
    expect(result.current.sessionsPath).toBe("/data/rec");
    expect(result.current.sessionsCustom).toBe(true);

    await act(async () => {
      await expect(result.current.chooseSessionsDir("/bad")).rejects.toBeTruthy();
    });
    expect(result.current.sessionsPath).toBe("/data/rec");
  });
});
