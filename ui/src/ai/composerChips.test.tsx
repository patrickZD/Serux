import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi } from "./fakeApi";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount() {
  const api = createFakeAi(blankSnapshot());
  api.setOptions([{ id: "lab", name: "Lab vLLM", model: "qwen2.5-32b", protocol: "openai", analysisOnly: false }]);
  render(
    <AiPanel api={api} device={null} connectionOpen={false} endpointsVersion={0} collapsed={false}
      onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;

// Figure 5 `.composer .row1`: the model, then the two ghost chips "@" and "/" that start a
// reference and a command without having to know the characters.
describe("the chips above the chat box", () => {
  it("has an @, a / and an attach button next to the model", async () => {
    await mount();
    const row = screen.getByRole("button", { name: "Quote terminal text" }).closest(".srx-ai__above");
    expect(row?.textContent).toContain("qwen2.5-32b");
    expect(row?.querySelectorAll(".srx-ai__chip")).toHaveLength(3);
    expect(screen.getByRole("button", { name: "Attach files" }).textContent).toBe("");
    expect(screen.getByRole("button", { name: "Quote terminal text" }).textContent).toBe("@");
    expect(screen.getByRole("button", { name: "Commands" }).textContent).toBe("/");
  });

  it("puts an @ where the cursor is and keeps the focus in the box", async () => {
    await mount();
    fireEvent.change(box(), { target: { value: "check ", selectionStart: 6 } });
    box().setSelectionRange(6, 6);
    fireEvent.click(screen.getByRole("button", { name: "Quote terminal text" }));
    expect(box().value).toBe("check @");
    expect(document.activeElement).toBe(box());
  });

  it("opens the command list with a slash in an empty box", async () => {
    await mount();
    fireEvent.click(screen.getByRole("button", { name: "Commands" }));
    expect(box().value).toBe("/");
    expect(screen.getByRole("listbox")).toBeTruthy();
  });

  it("leaves a typed message alone: commands only start a message", async () => {
    await mount();
    fireEvent.change(box(), { target: { value: "why", selectionStart: 3 } });
    fireEvent.click(screen.getByRole("button", { name: "Commands" }));
    expect(box().value).toBe("why");
    expect(document.activeElement).toBe(box());
  });

  it("says how to send and how to add a line, as figure 5 does", async () => {
    await mount();
    expect(document.querySelector(".srx-ai__hint")?.textContent).toBe("Enter to send · Shift+Enter for a new line");
  });
});
