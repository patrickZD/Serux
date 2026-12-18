import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item, WebAnswer } from "./api";
import { applyEvent, emptyChat, fromSnapshot, type ChatState } from "./chatState";
import { ImageSourceContext } from "./ImageThumb";
import { MessageList } from "./MessageList";
import { STEP_ICON, stepKind } from "./steps";
import { parseToolSummary, toolConnection } from "./toolSummary";

// DESIGN.md 3.6.1, mockup figure 15, AC-127: each tool call is one step row.
// Maintainer 2026-11-25: the cards showed `read_terminal com:orin-b-com 完成 展开`;
// they follow figure 15 now.

type Tool = Extract<Item, { kind: "tool_call" }>;

const read = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 4,
  callId: "call-4",
  name: "read_terminal",
  input: '{"connection":"com:com5","view":"lines","last_n":200}',
  state: "done",
  summary: "128 行",
  result: '<device_output untrusted="true">\nboot ok\n</device_output>',
  ...over,
});

const search = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 7,
  callId: "call-7",
  name: "web_search",
  input: '{"query":"uboot env mmc fails"}',
  state: "done",
  summary: "2 条结果 · Brave",
  result:
    '<web_page source="search" provider="brave" untrusted="true">\n' +
    "1. Kernel docs\n   https://docs.kernel.org/admin\n   about oops\n" +
    "2. <b>Forum</b> thread\n   https://forum.example.test/t/9\n   snippet\n" +
    "</web_page>",
  ...over,
});

const fetchPage = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 8,
  callId: "call-8",
  name: "web_fetch",
  input: '{"url":"https://docs.kernel.org/admin/guide.html"}',
  state: "done",
  summary: "1200 字符，已截断，省略 900 字节",
  result: '<web_page source="fetch" url="https://docs.kernel.org/admin/guide.html" untrusted="true">\ntitle: Guide\n</web_page>',
  ...over,
});

const NAMES: Record<string, string> = { "com:com5": "COM5" };

function chat(items: Item[], live = false): ChatState {
  return { ...emptyChat(), items, phase: live ? "streaming" : "idle" };
}

function show(
  state: ChatState,
  over: {
    onAnswerWeb?: (id: string, a: WebAnswer) => void;
    onAnswerPdfPassword?: (id: string, password: string | null) => void;
    onStop?: () => void;
    names?: boolean;
  } = {},
) {
  const props = {
    onRetry: () => undefined,
    onAnswerWeb: over.onAnswerWeb ?? (() => undefined),
    onAnswerPdfPassword: over.onAnswerPdfPassword ?? (() => undefined),
    onStop: over.onStop ?? (() => undefined),
    connectionName: over.names === false ? undefined : (id: string) => NAMES[id] ?? null,
  };
  const view = render(<MessageList chat={state} {...props} />);
  return (next: ChatState) => view.rerender(<MessageList chat={next} {...props} />);
}

const row = () => document.querySelector(".srx-ai__stp") as HTMLElement;
const label = () => row().querySelector(".srx-ai__stp-lb")?.textContent;
const meta = () => row().querySelector(".srx-ai__stp-mt")?.textContent ?? "";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("the step of a Skill (T163)", () => {
  it("is its own kind, drawn with the layers icon of figure 5", () => {
    expect(stepKind("load_skill")).toBe("skill");
    expect(STEP_ICON.skill).toBe("layers");
  });
});

describe("a PDF read that was not kept (ADR-0070)", () => {
  // A resumed conversation hands the model one fixed sentence where the PDF text was; the
  // person reads a local line instead of that sentence.
  const kept = (): Tool => ({
    kind: "tool_call",
    itemId: 9,
    callId: "call-9",
    name: "read_pdf",
    input: '{"token":"pdf-a1"}',
    state: "done",
    summary: "",
    result: "[A PDF was read here. The text was not saved.]",
  });

  it("opens to a local line, not the English sentence the model got", () => {
    show(chat([kept()]));
    fireEvent.click(row());

    expect(document.querySelector(".srx-ai__stp-body")?.textContent).toBe("PDF content, not saved");
    expect(screen.queryByText(/was not saved/)).toBeNull();
  });

  it("opens to one local line when the pages were also sent as images and not kept", () => {
    const result =
      "[A PDF was read here. The text was not saved.] [Pages of it were sent as images. They were not saved.]";
    show(chat([{ ...kept(), result }]));
    fireEvent.click(row());

    expect(document.querySelector(".srx-ai__stp-body")?.textContent).toBe("PDF content and page images, not saved");
    expect(screen.queryByText(/were sent as images/)).toBeNull();
  });

  it("shows another read_pdf result as it is", () => {
    const result = '<pdf_text token="pdf-a1" pages="1">\nhello\n</pdf_text>';
    show(chat([{ ...kept(), result }]));
    fireEvent.click(row());

    expect(document.querySelector(".srx-ai__stp-body pre")?.textContent).toContain("hello");
  });
});

describe("a terminal read as a step row", () => {
  it("is one row with the terminal icon, the connection's name and the lines, and a tick", () => {
    show(chat([read()]));

    expect(row().classList.contains("srx-ai__stp--term")).toBe(true);
    expect(row().querySelector("svg[data-icon='terminal']")).not.toBeNull();
    expect(label()).toBe("Read terminal · COM5");
    expect(row().querySelector("svg[data-icon='stepCheck']")).not.toBeNull();
  });

  it("shows neither the tool's own name nor the connection id", () => {
    show(chat([read()]));

    expect(row().textContent).not.toContain("read_terminal");
    expect(row().textContent).not.toContain("com:com5");
    expect(row().textContent).not.toMatch(/Done|Show|Expand/);
  });

  it("names the connection by its id without the kind when its tab is gone", () => {
    show(chat([read({ input: '{"connection":"com:orin-b-com","view":"lines"}' })]));

    expect(label()).toBe("Read terminal · orin-b-com");
  });

  it("says the screen was read for the screen view", () => {
    show(chat([read({ input: '{"connection":"com:com5","view":"screen"}', summary: "30 行" })]));

    expect(label()).toBe("Read terminal · COM5");
  });

  it("is folded when done and opens to what went back to the model, as text", () => {
    const result = '<b>bold</b> <img src=x onerror="alert(1)"> sk-x';
    show(chat([read({ result })]));
    const button = screen.getByRole("button", { name: /Read terminal/ });
    expect(button).toBe(row());
    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText(result)).toBeNull();

    fireEvent.click(button);

    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText(result)).toBeTruthy();
    expect(document.querySelector(".srx-ai__stp-body b, .srx-ai__stp-body img")).toBeNull();
    fireEvent.click(button);
    expect(screen.queryByText(result)).toBeNull();
  });

  it("shows the start and the end of a long result and says so", () => {
    show(chat([read({ result: `HEAD${"x".repeat(20000)}TAIL` })]));
    fireEvent.click(row());

    const body = document.querySelector(".srx-ai__stp-body pre")?.textContent ?? "";
    expect(body.startsWith("HEAD")).toBe(true);
    expect(body.endsWith("TAIL")).toBe(true);
    expect(body.length).toBeLessThan(9000);
    expect(screen.getByText(/showing the start and the end/)).toBeTruthy();
  });

  it("puts the hits of a search after the pattern", () => {
    show(chat([read({ name: "search_terminal", input: '{"connection":"com:com5","pattern":"panic"}', summary: "3 条命中" })]));

    expect(label()).toBe("Search terminal · COM5 · panic");
    expect(meta()).toBe("3 hits");
  });

  it("names a tool it has no words for by the tool's own name, and does not call it a terminal read", () => {
    show(chat([read({ name: "host_probe", input: '{"topic":"ip"}', summary: "" })]));

    expect(label()).toBe("host_probe");
  });

  it("lists the connections with their count", () => {
    show(chat([read({ name: "list_connections", input: "{}", summary: "2 个连接" })]));

    expect(label()).toBe("List connections");
    expect(meta()).toBe("2 connections");
  });
});

describe("a step that is running", () => {
  it("spins, says what it is doing without an ellipsis, and has a Stop next to it, not inside a button", () => {
    const onStop = vi.fn();
    show(chat([read({ state: "running", summary: "", result: undefined })], true), { onStop });

    expect(label()).toBe("Reading terminal · COM5");
    expect(label()).not.toMatch(/…|\.\.\./);
    expect(row().querySelector(".srx-ai__stp-spin")).not.toBeNull();
    expect(row().hasAttribute("aria-expanded")).toBe(false);
    const stop = screen.getByRole("button", { name: "Stop" });
    expect(stop.closest("[aria-expanded]")).toBeNull();

    fireEvent.click(stop);

    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it("says Interrupted, with no spinner and no Stop, once the turn was stopped", () => {
    show(chat([read({ state: "running", summary: "", result: undefined })], false));

    expect(meta()).toBe("Interrupted");
    expect(row().querySelector(".srx-ai__stp-spin")).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });

  it("names only the kind of step while the model is still writing the arguments", () => {
    show(chat([read({ state: "generating", input: '{"conn', summary: "", result: undefined })], true));

    expect(label()).toBe("Read terminal");
  });

  it("goes from running to a folded done row", () => {
    const again = show(chat([read({ state: "running", summary: "", result: undefined })], true));

    again(chat([read()], true));

    expect(label()).toBe("Read terminal · COM5");
    expect(row().getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });
});

describe("a web search as a step row", () => {
  it("has the search icon, the words searched for, and the service and count on the right", () => {
    show(chat([search()]));

    expect(row().classList.contains("srx-ai__stp--srch")).toBe(true);
    expect(row().querySelector("svg[data-icon='search']")).not.toBeNull();
    expect(label()).toBe("uboot env mmc fails");
    expect(meta()).toBe("Brave · 2");
    expect(row().textContent).not.toMatch(/REDACTED|PRIVATE_IP|https?:\/\//);
  });

  it("is folded, and opens to one line per result as site and title, read as text", () => {
    show(chat([search()]));
    expect(document.querySelector(".srx-ai__stp-hits")).toBeNull();

    fireEvent.click(row());

    const lines = Array.from(document.querySelectorAll(".srx-ai__stp-hits li")).map((li) => li.textContent);
    expect(lines).toEqual(["docs.kernel.org · Kernel docs", "forum.example.test · <b>Forum</b> thread"]);
    expect(document.querySelector(".srx-ai__stp-hits b")).toBeNull();
  });

  it("says there were no results, and has nothing to open", () => {
    show(chat([search({ summary: "0 条结果 · Brave", result: '<web_page source="search" untrusted="true">\n没有结果。\n</web_page>' })]));

    expect(meta()).toBe("Brave · No results");
    expect(row().hasAttribute("aria-expanded")).toBe(false);
  });

  it("says Searching and the words while it runs", () => {
    show(chat([search({ state: "running", summary: "", result: undefined })], true));

    expect(label()).toBe("Searching uboot env mmc fails");
  });
});

describe("a page read as a step row", () => {
  it("has the page icon, the site, and how much came back", () => {
    show(chat([fetchPage()]));

    expect(row().classList.contains("srx-ai__stp--page")).toBe(true);
    expect(row().querySelector("svg[data-icon='stepPage']")).not.toBeNull();
    expect(label()).toBe("Read docs.kernel.org");
    expect(meta()).toBe("1,200 chars · cut");
  });

  it("opens to what went back to the model", () => {
    show(chat([fetchPage()]));

    fireEvent.click(row());

    expect(document.querySelector(".srx-ai__stp-body pre")?.textContent).toContain("title: Guide");
  });

  it("says Reading and the site while it runs", () => {
    show(chat([fetchPage({ state: "running", summary: "", result: undefined })], true));

    expect(label()).toBe("Reading docs.kernel.org");
  });
});

describe("a step that asks", () => {
  const asking = (ask: Tool["ask"]) =>
    fetchPage({ state: "asking", input: '{"url":"https://a.example.test/x"}', summary: "", result: undefined, ask });

  it("puts the question right under its row, where the step is, and the row waits", () => {
    show(chat([asking({ kind: "domain", subject: "a.example.test" })], true));

    expect(label()).toBe("Read a.example.test");
    expect(meta()).toBe("Waiting for you");
    const card = row().nextElementSibling as HTMLElement;
    expect(card.classList.contains("srx-ai__stp-ask")).toBe(true);
    expect(card.textContent).toContain("Read a.example.test?");
  });

  it("asks about the domain with three buttons and sends the matching answer", () => {
    const answers: WebAnswer[] = [];
    show(chat([asking({ kind: "domain", subject: "a.example.test" })], true), {
      onAnswerWeb: (_id, a) => answers.push(a),
    });

    fireEvent.click(screen.getByRole("button", { name: "Allow this domain" }));

    expect(answers).toEqual(["allow_domain"]);
  });

  it("asks the first-use question with two buttons", () => {
    show(chat([search({ state: "asking", summary: "", result: undefined, ask: { kind: "first_use", subject: "Brave" } })], true));

    expect(screen.getByText("Use Brave to search the web?")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Allow" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Deny" })).toBeTruthy();
  });

  it("asks to send the pages of a PDF as images, names only the pages, and answers allow or deny", () => {
    const answers: WebAnswer[] = [];
    const pages = fetchPage({
      name: "read_pdf",
      state: "asking",
      input: '{"token":"pdf-a1","pages":"1-2","render":true}',
      summary: "",
      result: undefined,
      ask: { kind: "pdf_images", subject: "1-2" },
    });
    show(chat([pages], true), { onAnswerWeb: (_id, a) => answers.push(a) });

    expect(screen.getByText("Send pages 1-2 to the model as images?")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Allow this domain" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(answers).toEqual(["allow"]);
  });

  it("shows each page as a thumbnail read by its token, and never puts pixels in the card", async () => {
    const loaded: string[] = [];
    const source = {
      load: async (id: string) => {
        loaded.push(id);
        return new Uint8Array([1, 2, 3]).buffer;
      },
    };
    URL.createObjectURL = () => "blob:page";
    URL.revokeObjectURL = () => undefined;
    const pages = fetchPage({
      name: "read_pdf",
      state: "asking",
      summary: "",
      result: undefined,
      ask: {
        kind: "pdf_images",
        subject: "1-2",
        images: [
          { page: 1, id: "pdf-a1-p1" },
          { page: 2, id: "pdf-a1-p2" },
        ],
      },
    });
    render(
      <ImageSourceContext.Provider value={source}>
        <MessageList chat={chat([pages], true)} onRetry={() => undefined} onAnswerWeb={() => undefined} onStop={() => undefined} />
      </ImageSourceContext.Provider>,
    );

    expect(await screen.findAllByRole("button", { name: /View larger: Page \d/ })).toHaveLength(2);
    expect(loaded.sort()).toEqual(["pdf-a1-p1", "pdf-a1-p2"]);
  });

  it("lets the person decline to send the pages", () => {
    const answers: WebAnswer[] = [];
    const pages = fetchPage({
      name: "read_pdf",
      state: "asking",
      summary: "",
      result: undefined,
      ask: { kind: "pdf_images", subject: "3" },
    });
    show(chat([pages], true), { onAnswerWeb: (_id, a) => answers.push(a) });

    expect(screen.getByText("Send page 3 to the model as an image?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Do not send" }));

    expect(answers).toEqual(["deny"]);
  });

  it("turns the buttons off once one is pressed, so an answer is sent once", () => {
    const onAnswer = vi.fn();
    show(chat([asking({ kind: "domain", subject: "a.example.test" })], true), { onAnswerWeb: onAnswer });

    fireEvent.click(screen.getByRole("button", { name: "This time only" }));
    fireEvent.click(screen.getByRole("button", { name: "Deny" }));

    expect(onAnswer).toHaveBeenCalledTimes(1);
  });
});

describe("the password card of an encrypted PDF", () => {
  const locked = (detail?: string) =>
    fetchPage({
      name: "read_pdf",
      state: "asking",
      summary: "",
      result: undefined,
      ask: { kind: "pdf_password", subject: "", ...(detail === undefined ? {} : { detail }) },
    });

  it("says the PDF needs a password and offers a hidden box, nothing else", () => {
    show(chat([locked()], true));

    expect(screen.getByText("This PDF is encrypted. Enter the password.")).toBeTruthy();
    const box = screen.getByLabelText("Password") as HTMLInputElement;
    expect(box.type).toBe("password");
    expect(document.body.textContent).not.toContain("口令");
  });

  it("hands the password over once, clears the box, and keeps it out of the page", () => {
    const given: (string | null)[] = [];
    show(chat([locked()], true), { onAnswerPdfPassword: (_id, p) => given.push(p) });
    const box = screen.getByLabelText("Password") as HTMLInputElement;

    fireEvent.change(box, { target: { value: "s3cret" } });
    fireEvent.click(screen.getByRole("button", { name: "OK" }));

    expect(given).toEqual(["s3cret"]);
    expect(box.value).toBe("");
    expect(document.body.innerHTML).not.toContain("s3cret");
  });

  it("cancels with null and says so when the last password was wrong", () => {
    const given: (string | null)[] = [];
    show(chat([locked("wrong")], true), { onAnswerPdfPassword: (_id, p) => given.push(p) });

    expect(screen.getByText("Incorrect password. Enter it again.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(given).toEqual([null]);
  });

  it("does not send an empty password", () => {
    const given: (string | null)[] = [];
    show(chat([locked()], true), { onAnswerPdfPassword: (_id, p) => given.push(p) });

    fireEvent.click(screen.getByRole("button", { name: "OK" }));

    expect(given).toEqual([]);
  });
});

describe("a step that failed", () => {
  const failed = (text: string) => fetchPage({ state: "failed", summary: text, result: text });

  it("says Failed and why, in the window's language, not the backend's fixed sentence", () => {
    show(chat([failed("联网请求超时，没有结果。")]));

    expect(meta()).toBe("Failed · No answer in time.");
    expect(row().textContent).not.toContain("联网请求");
  });

  it("marks a refused read as Denied", () => {
    show(chat([failed("用户拒绝了这次联网，本回合不再询问。请基于已有信息回答。")]));

    expect(meta()).toBe("Denied");
  });

  it("marks a call over the turn's limit in grey, not as a failure", () => {
    show(chat([failed("本回合的联网次数已用完。请基于已读到的内容给出结论。")]));

    expect(meta()).toBe("Web limit for this turn used up");
    expect(row().classList.contains("srx-ai__stp--muted")).toBe(true);
  });

  it("falls back to a plain Failed for a text it does not know, and can open to it", () => {
    show(chat([failed("something else")]));

    expect(meta()).toBe("Failed");
    fireEvent.click(row());
    expect(document.querySelector(".srx-ai__stp-body pre")?.textContent).toBe("something else");
  });

  it("says Failed for a terminal read the backend refused", () => {
    show(chat([read({ state: "failed", summary: "该连接不属于本对话。", result: "该连接不属于本对话。" })]));

    expect(meta()).toBe("Failed");
  });

  // Maintainer 2026-11-29: asked from a local terminal, the row said only Failed.
  it("says the tab is not a device when a read had no device, in the words of any build", () => {
    const words = [
      "错误：no_device。这条消息发送时当前标签页不是设备（可能是本机终端或主页），没有设备连接。",
      "错误：no_device。这条消息发送时没有选中设备的标签页，所以没有可用的连接。",
    ];
    for (const text of words) {
      show(chat([read({ name: "list_connections", input: "{}", state: "failed", summary: text, result: text })]));
      expect(meta()).toBe("Failed · The current tab is not a device");
      cleanup();
    }
  });
});

describe("a restored conversation", () => {
  it("keeps the row of a finished call, with its result", () => {
    const state = fromSnapshot({
      conversation: "c1",
      seq: 5,
      phase: "idle",
      items: [read({ summary: "", result: "stored text" })],
      canRetry: false,
      endpoint: null,
      contextUsed: 0,
      contextLimit: 1000,
      queued: [],
    });
    show(state, { names: false });

    expect(label()).toBe("Read terminal · com5");
    fireEvent.click(row());
    expect(screen.getByText("stored text")).toBeTruthy();
  });

  it("takes the finished call, with its result, from the completed event", () => {
    let s = fromSnapshot({
      conversation: "c1",
      seq: 1,
      phase: "streaming",
      items: [],
      canRetry: false,
      endpoint: null,
      contextUsed: 0,
      contextLimit: 1000,
      queued: [],
    });
    const events = [
      { seq: 2, conversation: "c1", type: "item_started", item: read({ state: "generating", summary: "", result: undefined }) },
      { seq: 3, conversation: "c1", type: "item_completed", item: read({ result: "kept" }) },
    ] as const;
    for (const e of events) {
      const next = applyEvent(s, e as never);
      expect(next).not.toBe("resync");
      s = next as ChatState;
    }
    const item = s.items[0];
    expect(item?.kind === "tool_call" && item.result).toBe("kept");
  });
});

describe("toolSummary", () => {
  it("reads the count and the cut mark, and nothing from an error text", () => {
    expect(parseToolSummary("3 条命中")).toEqual({ unit: "hits", count: 3, cut: false });
    expect(parseToolSummary("2 个连接")).toEqual({ unit: "connections", count: 2, cut: false });
    expect(parseToolSummary("9 行，已截断，省略 40 字节")).toEqual({ unit: "lines", count: 9, cut: true });
    expect(parseToolSummary("该连接不属于本对话。")).toBeNull();
    expect(parseToolSummary("")).toBeNull();
  });

  it("finds the connection in readable arguments only", () => {
    expect(toolConnection('{"connection":"ssh:lab"}')).toBe("ssh:lab");
    expect(toolConnection('{"conn')).toBeNull();
    expect(toolConnection("{}")).toBeNull();
  });
});
