import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { ClickReply, ModeApi, ModeName, Offer } from "./modeApi";
import { AssistantText, SuggestHostProvider, type SuggestHost } from "./suggest";
import { commandOf } from "./suggestRun";
import { useMode } from "./useMode";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const ANSWER = "Try this:\n\n```bash\nip addr show eth0\n```\n\nand then\n\n```bash\ncd /tmp\nls\n```\n";

function offer(over: Partial<Offer> = {}): Offer {
  return { id: "sug-1", command: "ip addr show eth0", risk: "R0", open: true, blocked: null, ...over };
}

function fakeApi(offers: Offer[], reply: ClickReply = { ok: true, code: "ran" }): ModeApi {
  return {
    get: vi.fn(async () => "ask" as ModeName),
    set: vi.fn(async (_d, m) => m),
    onChanged: vi.fn(async () => () => undefined),
    offers: vi.fn(async () => offers),
    run: vi.fn(async () => reply),
  };
}

/** `key` is the tab the conversation belongs to (ADR-0062); the backend finds device and connection from it. */
function view(api: ModeApi, mode: ModeName | null, key: string | null = "ssh:lab") {
  const host: SuggestHost = { api, mode, key };
  return render(
    <SuggestHostProvider host={host}>
      <AssistantText itemId={7} text={ANSWER} growing={false} />
    </SuggestHostProvider>,
  );
}

describe("the run button of a suggested command (T141, ADR-0042)", () => {
  it("is drawn beside a command line of an answer in observe mode, and not beside a block of two lines", async () => {
    view(fakeApi([offer()]), "observe");

    expect(await screen.findByRole("button", { name: "Run" })).not.toBeNull();
    expect(screen.getAllByRole("button", { name: "Run" })).toHaveLength(1);
  });

  it("is not drawn in ask or auto mode, and the backend is not asked", () => {
    for (const mode of ["ask", "auto"] as const) {
      const api = fakeApi([offer()]);
      view(api, mode);
      expect(screen.queryByRole("button", { name: "Run" })).toBeNull();
      expect(api.offers).not.toHaveBeenCalled();
      cleanup();
    }
  });

  it("sends the tab and the id, and never the text of the command", async () => {
    const api = fakeApi([offer()]);
    view(api, "observe");

    fireEvent.click(await screen.findByRole("button", { name: "Run" }));

    await waitFor(() => expect(api.run).toHaveBeenCalledTimes(1));
    expect(vi.mocked(api.offers).mock.calls[0]).toEqual(["ssh:lab", 7]);
    expect(vi.mocked(api.run).mock.calls[0]).toEqual(["ssh:lab", "sug-1"]);
    expect(JSON.stringify(vi.mocked(api.run).mock.calls)).not.toContain("ip addr");
  });

  it("offers nothing in the general conversation, which has no device", async () => {
    const api = fakeApi([offer()]);
    view(api, "observe", null);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Run" })).toBeNull());
    expect(api.offers).not.toHaveBeenCalled();
  });

  it("is greyed with the reason for a command that is never sent", async () => {
    view(fakeApi([offer({ open: false, blocked: "forbidden", risk: "R3" })]), "observe");

    const button = await screen.findByRole("button", { name: /Run/ });
    expect((button as HTMLButtonElement).disabled).toBe(true);
    expect(button.getAttribute("title")).toContain("Never sent");
  });

  it("is greyed with the reason while the connection is in use", async () => {
    view(fakeApi([offer({ blocked: "busy" })]), "observe");

    const button = await screen.findByRole("button", { name: /Run/ });
    expect((button as HTMLButtonElement).disabled).toBe(true);
    expect(button.getAttribute("title")).toBe("The connection is in use");
  });

  it("says Done for a command that was run and cannot be clicked again", async () => {
    view(fakeApi([offer({ open: false })]), "observe");

    const button = await screen.findByRole("button", { name: "Done" });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });

  it("says why a click did nothing, except for a no on the card", async () => {
    const api = fakeApi([offer()], { ok: false, code: "audit" });
    view(api, "observe");
    fireEvent.click(await screen.findByRole("button", { name: "Run" }));
    expect(await screen.findByRole("status")).toHaveProperty("textContent", "Not sent: the record could not be written");
    cleanup();

    view(fakeApi([offer()], { ok: false, code: "rejected" }), "observe");
    fireEvent.click(await screen.findByRole("button", { name: "Run" }));
    await waitFor(() => expect((screen.getByRole("button", { name: "Run" }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("finds the command of a block the way the backend cuts it out", () => {
    expect(commandOf("$ ls /tmp\n")).toBe("ls /tmp");
    expect(commandOf("\n  uname -a  \n\n")).toBe("uname -a");
    expect(commandOf("cd /tmp\nls")).toBeNull();
  });
});

describe("useMode (T141)", () => {
  it("reads the mode of the device, and again when the backend says it changed", async () => {
    let told: () => void = () => undefined;
    const api = fakeApi([]);
    vi.mocked(api.onChanged).mockImplementation(async (h) => {
      told = h;
      return () => undefined;
    });
    vi.mocked(api.get).mockResolvedValueOnce("ask");
    const { result } = renderHook(() => useMode(api, "thor-a"));

    await waitFor(() => expect(result.current.mode).toBe("ask"));
    vi.mocked(api.get).mockResolvedValueOnce("observe");
    await act(async () => told());
    await waitFor(() => expect(result.current.mode).toBe("observe"));
  });

  it("shows the mode the backend confirmed, and keeps the old one when the change is refused", async () => {
    const api = fakeApi([]);
    const { result } = renderHook(() => useMode(api, "thor-a"));
    await waitFor(() => expect(result.current.mode).toBe("ask"));

    await act(async () => result.current.choose("auto"));
    await waitFor(() => expect(result.current.mode).toBe("auto"));

    vi.mocked(api.set).mockRejectedValueOnce("audit");
    await act(async () => result.current.choose("observe"));
    expect(result.current.mode).toBe("auto");
  });

  it("has no mode without a device", () => {
    const { result } = renderHook(() => useMode(fakeApi([]), null));

    expect(result.current.mode).toBeNull();
  });
});
