import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AiApi, AiEvent, Snapshot } from "../ai/api";
import type { ReferenceCard } from "../ai/references";
import { initI18n } from "../i18n";
import { useInlineChat } from "./useInlineChat";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const card: ReferenceCard = {
  id: "k1",
  deviceName: "Thor",
  deviceId: "thor",
  connection: "serial:COM5",
  fromLine: 10,
  count: 2,
  fromTime: "",
  toTime: "",
  bytes: 20,
  lines: ["a", "b"],
  firstRow: "a",
};

const snapshot: Snapshot = {
  conversation: "c1",
  seq: 0,
  phase: "idle",
  items: [],
  canRetry: false,
  endpoint: { id: "main", name: "Cloud", model: "m1" },
  contextUsed: 0,
  contextLimit: 0,
} as unknown as Snapshot;

function fakeApi() {
  let emit: (e: AiEvent) => void = () => {};
  const api: AiApi = {
    attach: vi.fn(async (_key, on) => {
      emit = on;
      return { snapshot, detach: () => {} };
    }),
    send: vi.fn(async () => {}),
    enqueue: vi.fn(async () => 1),
    unqueue: vi.fn(async () => {}),
    preview: vi.fn(async () => Promise.reject(new Error("no"))),
    stop: vi.fn(async () => []),
    retry: vi.fn(async () => {}),
    continueSteps: vi.fn(async () => {}),
    switchEndpoint: vi.fn(async () => {}),
    newChat: vi.fn(async () => {}),
    link: vi.fn(async () => {}),
    unlink: vi.fn(async () => {}),
    linked: vi.fn(async () => []),
    answerWeb: vi.fn(async () => {}),
    answerPdfPassword: vi.fn(async () => {}),
    answerUserAction: vi.fn(async () => {}),
    answerQuestion: vi.fn(async () => {}),
    feedback: vi.fn(async () => {}),
    feedbackList: vi.fn(async () => []),
    close: vi.fn(async () => {}),
    onApproval: vi.fn(async () => () => {}),
    answerApproval: vi.fn(async () => {}),
    openApprovals: vi.fn(async () => []),
    openChat: vi.fn(async () => 0),
    setChat: vi.fn(async () => undefined),
    closeChat: vi.fn(async () => undefined),
    chatsOf: vi.fn(async () => null),
    skills: vi.fn(async () => []),
    skillDraftReady: vi.fn(async () => false),
    skillDraftGenerate: vi.fn(async () => ({ text: "", name: null, version: null, turns: 0 })),
    skillDraftStop: vi.fn(async () => {}),
    skillDraftCheck: vi.fn(async () => ({ problems: [], name: null, version: null, existing: "none" as const })),
    skillDraftSave: vi.fn(async () => ({ name: "", version: null, replaced: "none" as const })),
    skillExportPickFolder: vi.fn(async () => null),
    skillExport: vi.fn(async () => ({ name: "", target: "folder" as const, files: 0, bytes: 0, replaced: false })),
    defaultEndpoint: vi.fn(async () => ({ id: "main", name: "Cloud", model: "m1" })),
    endpointOptions: vi.fn(async () => [
      { id: "main", name: "Cloud", model: "m1", protocol: "anthropic" as const, analysisOnly: false },
      { id: "lab", name: "Lab", model: "qwen", protocol: "openai" as const, analysisOnly: false },
    ]),
  };
  return { api, emit: (e: AiEvent) => emit(e) };
}

function setup(move = vi.fn(async () => {})) {
  const { api, emit } = fakeApi();
  const onMoved = vi.fn();
  const hook = renderHook(() =>
    useInlineChat({ api, move, deviceOf: (id) => (id === "serial:COM5" ? "thor" : null), endpointsVersion: 0, onMoved }),
  );
  return { api, emit, move, onMoved, hook };
}

// T149, spec Q14: one inline chat for the window, a new conversation each time it opens.
describe("useInlineChat", () => {
  it("starts a new conversation when a box opens and when it closes", async () => {
    const { api, hook } = setup();
    act(() => hook.result.current.open("serial:COM5"));
    expect(hook.result.current.owner).toBe("serial:COM5");
    act(() => hook.result.current.close("serial:COM5"));
    expect(hook.result.current.owner).toBeNull();
    expect(api.newChat).toHaveBeenCalledTimes(2);
  });

  it("lets a box another tab opened stay when an older one closes", () => {
    const { api, hook } = setup();
    act(() => hook.result.current.open("serial:COM5"));
    act(() => hook.result.current.open("ssh:lab"));
    act(() => hook.result.current.close("serial:COM5"));
    expect(hook.result.current.owner).toBe("ssh:lab");
    expect(api.newChat).toHaveBeenCalledTimes(2);
  });

  it("sends the selection with the first question only, from the device of the box's tab", async () => {
    const { api, emit, hook } = setup();
    act(() => hook.result.current.open("serial:COM5"));
    await act(async () => hook.result.current.session(card).onAsk("why?"));
    expect(api.send).toHaveBeenLastCalledWith("serial:COM5", "thor", "why?", [{ device: "thor", connection: "serial:COM5", fromLine: 10, count: 2 }], false, []);

    act(() =>
      emit({
        seq: 1,
        conversation: "c1",
        type: "item_completed",
        item: { kind: "user", itemId: 1, text: "why?", refs: [] },
      } as unknown as AiEvent),
    );
    await waitFor(() => expect(hook.result.current.session(card).turns).toHaveLength(1));
    await act(async () => hook.result.current.session(card).onAsk("and?"));
    expect(api.send).toHaveBeenLastCalledWith("serial:COM5", "thor", "and?", [], false, []);
  });

  it("offers every endpoint by model name and switches to the one picked", async () => {
    const { api, hook } = setup();
    await waitFor(() => expect(hook.result.current.session(card).models).toHaveLength(2));
    expect(hook.result.current.session(card).models).toEqual([
      { id: "main", label: "m1" },
      { id: "lab", label: "qwen" },
    ]);
    await act(async () => hook.result.current.session(card).onModel("lab"));
    expect(api.switchEndpoint).toHaveBeenCalledWith(null, "lab");
  });

  it("moves to the side panel, closes the box and shows the panel", async () => {
    const { move, onMoved, hook } = setup();
    act(() => hook.result.current.open("serial:COM5"));
    await act(async () => hook.result.current.session(card).onMove());
    expect(move).toHaveBeenCalledTimes(1);
    expect(move).toHaveBeenCalledWith("serial:COM5");
    expect(hook.result.current.owner).toBeNull();
    expect(onMoved).toHaveBeenCalledTimes(1);
  });

  it("keeps the box and says why when the side panel is busy", async () => {
    const { onMoved, hook } = setup(vi.fn(async () => Promise.reject("panel_busy")));
    act(() => hook.result.current.open("serial:COM5"));
    await act(async () => hook.result.current.session(card).onMove());
    expect(hook.result.current.owner).toBe("serial:COM5");
    expect(onMoved).not.toHaveBeenCalled();
    expect(hook.result.current.session(card).error).toMatch(/AI chat is still answering/);
  });

  it("moves a local terminal's box into the general conversation", async () => {
    const { move, hook } = setup();
    act(() => hook.result.current.open("pty:local-1"));
    await act(async () => hook.result.current.session(card).onMove());
    expect(move).toHaveBeenCalledWith(null);
  });

  it("keeps the box and says so when the conversation is open in another tab", async () => {
    const { onMoved, hook } = setup(vi.fn(async () => Promise.reject("in_use")));
    act(() => hook.result.current.open("serial:COM5"));
    await act(async () => hook.result.current.session(card).onMove());
    expect(hook.result.current.owner).toBe("serial:COM5");
    expect(onMoved).not.toHaveBeenCalled();
    expect(hook.result.current.session(card).error).toMatch(/open in another tab/);
  });
});
