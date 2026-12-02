import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { CodeActionsProvider, type CodeApi, type Holder } from "./codeActions";
import { Markdown } from "./Markdown";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

interface Fake {
  api: CodeApi;
  paste: ReturnType<typeof vi.fn>;
  save: ReturnType<typeof vi.fn>;
  setHolder: (h: Holder) => void;
}

function fakeApi(holder: Holder = "user"): Fake {
  let handler: ((h: Holder) => void) | null = null;
  const paste = vi.fn(async () => undefined);
  const save = vi.fn(async () => true);
  const api: CodeApi = {
    paste,
    save,
    holder: async () => holder,
    onHolder: async (_id, h) => {
      handler = h;
      return () => undefined;
    },
  };
  return { api, paste, save, setHolder: (h) => act(() => handler?.(h)) };
}

async function draw(markdown: string, fake: Fake, connectionId: string | null = "ssh-1") {
  render(
    <CodeActionsProvider value={{ connectionId, api: fake.api }}>
      <Markdown text={markdown} />
    </CodeActionsProvider>,
  );
  // Let the holder lookup settle.
  await act(async () => undefined);
}

const pasteButton = () => screen.getByRole("button", { name: /Paste into terminal/ });
const downloadButton = () => screen.getByRole("button", { name: /Download/ });

describe("paste into terminal", () => {
  it("puts one command line on the connection and sends no Enter", async () => {
    const fake = fakeApi();
    await draw("```bash\nip addr show\n```", fake);

    fireEvent.click(pasteButton());

    await waitFor(() => expect(fake.paste).toHaveBeenCalledTimes(1));
    expect(fake.paste).toHaveBeenCalledWith("ssh-1", "ip addr show");
    const sent = String(fake.paste.mock.calls[0]?.[1]);
    expect(sent).not.toMatch(/[\r\n]/);
  });

  it.each([
    ["two lines", "```bash\nls\nls\n```"],
    ["a tab", "```bash\nls\t-l\n```"],
    ["an escape", "```bash\nls \u001b[0m\n```"],
  ])("is not usable for %s, and says why", async (_name, md) => {
    const fake = fakeApi();
    await draw(md, fake);

    const b = pasteButton();
    expect((b as HTMLButtonElement).disabled).toBe(true);
    expect(b.getAttribute("title")).not.toBe("Paste into terminal (does not run)");
    fireEvent.click(b);
    expect(fake.paste).not.toHaveBeenCalled();
  });

  it("is not usable without a serial or SSH terminal", async () => {
    const fake = fakeApi();
    await draw("```bash\nls\n```", fake, null);

    expect((pasteButton() as HTMLButtonElement).disabled).toBe(true);
    expect(pasteButton().getAttribute("title")).toMatch(/no serial or SSH terminal/);
  });

  it("is not usable while the AI holds the connection, and is again when it lets go", async () => {
    const fake = fakeApi("ai_action");
    await draw("```bash\nls\n```", fake);

    expect((pasteButton() as HTMLButtonElement).disabled).toBe(true);
    expect(pasteButton().getAttribute("title")).toMatch(/AI holds the connection/);

    fake.setHolder("user");

    expect((pasteButton() as HTMLButtonElement).disabled).toBe(false);
  });

  it("says so when the paste failed", async () => {
    const fake = fakeApi();
    fake.paste.mockRejectedValueOnce(new Error("no"));
    await draw("```bash\nls\n```", fake);

    fireEvent.click(pasteButton());

    expect(await screen.findByText("Could not paste")).not.toBeNull();
  });
});

describe("download", () => {
  it("hands the block text to the save command as it is, with the extension of the language", async () => {
    const fake = fakeApi();
    await draw("```json\n{\n  \"a\": 1\t,\n  \"b\": \"中\"\n}\n```", fake);

    fireEvent.click(downloadButton());

    await waitFor(() => expect(fake.save).toHaveBeenCalledTimes(1));
    expect(fake.save).toHaveBeenCalledWith('{\n  "a": 1\t,\n  "b": "中"\n}', "code.json");
  });

  it("works for a block no terminal can take", async () => {
    const fake = fakeApi();
    await draw("```bash\nls\nls\n```", fake, null);

    expect((downloadButton() as HTMLButtonElement).disabled).toBe(false);
  });

  it("says nothing when the dialog was closed", async () => {
    const fake = fakeApi();
    fake.save.mockResolvedValueOnce(false);
    await draw("```bash\nls\n```", fake);

    fireEvent.click(downloadButton());
    await waitFor(() => expect(fake.save).toHaveBeenCalled());

    expect(screen.queryByText("Saved")).toBeNull();
    expect(screen.queryByText("Could not save")).toBeNull();
  });

  it("says so when saving failed", async () => {
    const fake = fakeApi();
    fake.save.mockRejectedValueOnce(new Error("no"));
    await draw("```bash\nls\n```", fake);

    fireEvent.click(downloadButton());

    expect(await screen.findByText("Could not save")).not.toBeNull();
  });
});
