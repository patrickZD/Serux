import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ReferenceCard } from "../ai/references";
import type { ToolItem } from "../ai/steps";
import { initI18n } from "../i18n";
import { ExternalLinksProvider } from "../ai/ExternalLinks";
import { InlineChat, type InlineSession } from "./InlineChat";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const recordCard: ReferenceCard = {
  id: "k1",
  deviceName: "Thor",
  connection: "serial:COM5",
  fromLine: 10,
  count: 2,
  fromTime: "2026-11-23T10:00:01.000+08:00",
  toTime: "2026-11-23T10:00:02.000+08:00",
  bytes: 20,
  lines: ["<b>first</b>", "second"],
  firstRow: "first",
};

const localCard: ReferenceCard = {
  id: "local#quote#1",
  deviceName: "Local pwsh",
  connection: "local:1",
  fromLine: 0,
  count: 3,
  fromTime: "",
  toTime: "",
  bytes: 12,
  lines: ["a", "b", "c"],
  firstRow: "a",
  quote: { label: "Local pwsh", text: "a\nb\nc" },
};

function mount(over: Partial<React.ComponentProps<typeof InlineChat>> = {}) {
  const onClose = vi.fn();
  const view = render(<InlineChat card={recordCard} onClose={onClose} {...over} />);
  return { onClose, view };
}

function session(over: Partial<InlineSession> = {}): InlineSession {
  return {
    turns: [],
    running: false,
    status: null,
    error: null,
    models: [
      { id: "main", label: "claude-opus-5-5" },
      { id: "lab", label: "qwen2.5-32b" },
    ],
    model: "main",
    canMove: false,
    onAsk: vi.fn(),
    onStop: vi.fn(),
    onModel: vi.fn(),
    onMove: vi.fn(),
    onAnswerWeb: vi.fn(),
    ...over,
  };
}

const toolItem = (over: Partial<ToolItem> = {}): ToolItem => ({
  kind: "tool_call",
  itemId: 9,
  callId: "c9",
  name: "read_terminal",
  input: '{"connection":"serial:COM5","lines":40}',
  state: "done",
  summary: "40 行",
  ...over,
});

describe("InlineChat", () => {
  it("shows the selection as one compact chip, as figure 5 draws it, not the sidebar's card", () => {
    mount();
    const dialog = screen.getByRole("dialog");
    const chip = dialog.querySelector(".srx-inline__chip");
    expect(chip).not.toBeNull();
    expect(chip?.textContent).toContain("Thor");
    expect(chip?.textContent).toContain("2 lines");
    expect(chip?.textContent).toContain("first");
    expect(dialog.querySelector(".srx-ref")).toBeNull();
    expect(screen.queryByRole("button", { name: "Show text" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
  });

  it("puts the chip on a row of its own under the header, as figure 5 draws it", () => {
    mount();
    const dialog = screen.getByRole("dialog");
    const head = dialog.querySelector(".srx-inline__head");
    expect(head?.querySelector(".srx-inline__chip")).toBeNull();
    expect(head?.querySelector(".srx-inline__close")).not.toBeNull();
    const chip = dialog.querySelector(".srx-inline__chip");
    expect(head?.nextElementSibling).toBe(chip);
  });

  it("shows the chip of a local terminal selection with its tab name and line count", () => {
    mount({ card: localCard });
    const chip = screen.getByRole("dialog").querySelector(".srx-inline__chip");
    expect(chip?.textContent).toContain("Local pwsh");
    expect(chip?.textContent).toContain("3 lines");
  });

  it("holds the quoted lines as text, not markup, for the hover (RL-15)", () => {
    mount();
    const pre = screen.getByLabelText("Quoted text");
    expect(pre.textContent).toBe("<b>first</b>\nsecond");
    expect(pre.querySelector("b")).toBeNull();
  });

  it("closes on Esc typed in the input, and on the close button", () => {
    const { onClose } = mount();
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("keeps keys typed in the input from bubbling to the terminal or the window", () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={outer} onKeyUp={outer} onKeyPress={outer}>
        <InlineChat card={recordCard} onClose={vi.fn()} />
      </div>,
    );
    const input = screen.getByRole("textbox");
    fireEvent.keyDown(input, { key: "r" });
    fireEvent.keyUp(input, { key: "r" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(outer).not.toHaveBeenCalled();
  });

  it("does not submit while an IME composition is going on", () => {
    const s = session();
    mount({ session: s });
    const input = screen.getByRole("textbox");
    fireEvent.change(input, { target: { value: "ni" } });
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(s.onAsk).not.toHaveBeenCalled();
  });

  it("takes the focus when it opens", () => {
    mount();
    expect(document.activeElement).toBe(screen.getByRole("textbox"));
  });

  it("has a two-row text box, as the prototype draws it", () => {
    mount();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).rows).toBe(2);
  });

  it("does nothing on Enter while no turn can be made, and keeps the text", () => {
    mount();
    const input = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: "why?" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(input.value).toBe("why?");
  });
});

// T149, figure 5: the turns of the inline chat.
describe("InlineChat turns", () => {
  it("asks on Enter and on Send, and clears the text; Shift+Enter and an empty box do not", () => {
    const s = session();
    mount({ session: s });
    const input = screen.getByRole("textbox") as HTMLTextAreaElement;

    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.change(input, { target: { value: "why?" } });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(s.onAsk).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(s.onAsk).toHaveBeenCalledWith("why?");
    expect(input.value).toBe("");

    fireEvent.change(input, { target: { value: "and then?" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    expect(s.onAsk).toHaveBeenLastCalledWith("and then?");
  });

  it("says Enter sends next to the Send button, as figure 5 draws it", () => {
    mount({ session: session() });
    const foot = screen.getByRole("dialog").querySelector(".srx-inline__askfoot");
    expect(foot?.textContent).toContain("Enter to send");
    expect(foot?.querySelector("button")?.textContent).toBe("Send");
  });

  it("turns Send into Stop while the answer comes, and Enter does not ask again", () => {
    const s = session({ running: true });
    mount({ session: s });
    const input = screen.getByRole("textbox");
    fireEvent.change(input, { target: { value: "more" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(s.onAsk).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(s.onStop).toHaveBeenCalledTimes(1);
  });

  it("shows the questions and the replies as text, not markup (RL-15)", () => {
    mount({
      session: session({
        turns: [
          { kind: "question", id: 1, text: "why <i>this</i>?" },
          { kind: "reply", id: 2, text: "<b>line</b>\nsecond", growing: false },
        ],
      }),
    });
    const log = screen.getByRole("log");
    expect(log.textContent).toContain("why <i>this</i>?");
    expect(log.textContent).toContain("<b>line</b>");
    expect(log.querySelector("b, i")).toBeNull();
  });

  it("makes a link in a reply clickable without an href, and keeps a URL in a question as text", () => {
    const open = vi.fn().mockResolvedValue(undefined);
    render(
      <ExternalLinksProvider trustedHosts={new Set(["example.com"])} open={open}>
        <InlineChat
          card={recordCard}
          onClose={vi.fn()}
          session={session({
            turns: [
              { kind: "question", id: 1, text: "see https://example.com/q" },
              { kind: "reply", id: 2, text: "Read [the docs](https://example.com/docs) now", growing: false },
            ],
          })}
        />
      </ExternalLinksProvider>,
    );
    const link = screen.getByRole("link", { name: /the docs/ });
    expect(link.getAttribute("href")).toBeNull();
    fireEvent.click(link);
    expect(open).toHaveBeenCalledWith("https://example.com/docs");
    expect(screen.getAllByRole("link")).toHaveLength(1);
  });

  it("shows a tool call as one line, worded as the side panel words its steps", () => {
    mount({ session: session({ turns: [{ kind: "step", id: 9, item: toolItem() }] }) });
    expect(screen.getByRole("log").textContent).toContain("Read terminal");
  });

  it("asks a web question in the box and passes the answer on", () => {
    const s = session({
      turns: [
        {
          kind: "ask",
          id: 9,
          item: toolItem({ name: "web_fetch", state: "asking", ask: { kind: "domain", subject: "docs.example.com" } }),
        },
      ],
    });
    mount({ session: s });
    expect(screen.getByRole("group").textContent).toContain("docs.example.com");
    fireEvent.click(screen.getByRole("button", { name: "Just this once" }));
    expect(s.onAnswerWeb).toHaveBeenCalledWith("c9", "allow_once");
  });

  it("switches the model from the header, but not while an answer comes", () => {
    const s = session();
    const { view } = mount({ session: s });
    const select = screen.getByRole("combobox", { name: "Switch model" }) as HTMLSelectElement;
    expect(select.closest(".srx-inline__head")).not.toBeNull();
    expect([...select.options].map((o) => o.textContent)).toEqual(["claude-opus-5-5", "qwen2.5-32b"]);
    expect(select.value).toBe("main");
    fireEvent.change(select, { target: { value: "lab" } });
    expect(s.onModel).toHaveBeenCalledWith("lab");

    view.rerender(<InlineChat card={recordCard} onClose={vi.fn()} session={session({ running: true })} />);
    expect((screen.getByRole("combobox", { name: "Switch model" }) as HTMLSelectElement).disabled).toBe(true);
  });

  it("moves to the side panel from the header once there is something to move", () => {
    const { view } = mount({ session: session() });
    const move = () => screen.getByRole("button", { name: "Move to the AI chat" }) as HTMLButtonElement;
    expect(move().disabled).toBe(true);

    const s = session({ canMove: true });
    view.rerender(<InlineChat card={recordCard} onClose={vi.fn()} session={s} />);
    expect(move().closest(".srx-inline__head")).not.toBeNull();
    fireEvent.click(move());
    expect(s.onMove).toHaveBeenCalledTimes(1);
  });

  it("says what went wrong in the box", () => {
    mount({ session: session({ error: "Cannot reach the model endpoint." }) });
    expect(screen.getByRole("alert").textContent).toBe("Cannot reach the model endpoint.");
  });
});

// The gap under the box grows with it (maintainer 2026-11-28): the box says how many pixels
// it needs, the terminal makes the room.
describe("InlineChat size", () => {
  // `body` is the scroll height of the body (its parts added up), `foot` the footer's height.
  function sizes(body: number, reply: number, content: number, foot = 24) {
    const of = (el: HTMLElement, key: "offset" | "scroll"): number => {
      if (el.classList.contains("srx-inline__body")) {
        return key === "scroll" ? body : 0;
      }
      if (el.classList.contains("srx-inline__foot")) {
        return foot;
      }
      if (el.classList.contains("srx-inline__reply")) {
        return key === "offset" ? reply : content;
      }
      return 0;
    };
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return of(this, "offset");
    });
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
      return of(this, "scroll");
    });
  }
  afterEach(() => vi.restoreAllMocks());

  it("says how many pixels it needs: the body and the footer, the margins, the reply at its content's height", () => {
    sizes(200, 40, 160);
    const onFit = vi.fn();
    mount({ session: session({ turns: [{ kind: "reply", id: 1, text: "long", growing: false }] }), onFit });
    // 200 (body) - 40 + 160 (the reply at its content) + 24 (footer) + 20 (margins)
    expect(onFit).toHaveBeenLastCalledWith(364);
  });

  it("counts what a box that is too low cuts off: the body is taller than its room", () => {
    // The reply has no room (0) and nothing to show; the other parts alone are 230px.
    sizes(230, 0, 0);
    const onFit = vi.fn();
    mount({ session: session(), onFit });
    expect(onFit).toHaveBeenLastCalledWith(274);
  });

  it("says it again when a turn is added", () => {
    sizes(220, 40, 160);
    const onFit = vi.fn();
    const { view } = mount({ session: session(), onFit });
    onFit.mockClear();
    view.rerender(
      <InlineChat
        card={recordCard}
        onClose={vi.fn()}
        onFit={onFit}
        session={session({ turns: [{ kind: "reply", id: 1, text: "more", growing: false }] })}
      />,
    );
    expect(onFit).toHaveBeenCalled();
  });
});
