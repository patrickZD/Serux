import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { WhatsNew } from "./WhatsNew";

// DESIGN.md 3.1.13, AC-74: the what's-new carousel.

const TITLES = [
  "AI sidebar: let it read the terminal",
  "Select a log and ask the AI",
  "Conversation history",
  "Masked before it leaves",
];

/** Stands in for the system "reduce motion" setting. */
function reduceMotion(on: boolean) {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: on && query.includes("prefers-reduced-motion"),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof window.matchMedia;
}

const setup = (over: Partial<Parameters<typeof WhatsNew>[0]> = {}) => {
  const props = { version: "0.2.0", onClose: vi.fn(), onOpenSettings: vi.fn(), ...over };
  render(<WhatsNew {...props} />);
  return props;
};

const heading = () => screen.getByRole("heading", { level: 2 }).textContent;
const advance = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const toLastPage = () => {
  for (let i = 0; i < 3; i += 1) {
    click("Next");
  }
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  reduceMotion(false);
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("WhatsNew card", () => {
  it("is a carousel dialog whose text is announced politely", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "What's new" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(dialog.getAttribute("aria-roledescription")).toBe("carousel");
    expect(screen.getByRole("heading", { level: 2 }).closest("[aria-live]")?.getAttribute("aria-live")).toBe("polite");
  });

  it("starts on the first page and says which one of how many", () => {
    setup();

    expect(heading()).toBe(TITLES[0]);
    expect(screen.getByText("New in v0.2.0 · 1/4")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Previous" })).toBeNull();
    expect(screen.getByRole("button", { name: "Skip" })).toBeTruthy();
  });

  it("moves with Next and Previous, and the last page has Get started and no Skip", () => {
    setup();

    click("Next");
    expect(heading()).toBe(TITLES[1]);
    click("Previous");
    expect(heading()).toBe(TITLES[0]);
    toLastPage();

    expect(heading()).toBe(TITLES[3]);
    expect(screen.getByText("New in v0.2.0 · 4/4")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Skip" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();
    expect(screen.getByRole("button", { name: "Get started" })).toBeTruthy();
  });

  it("has one dot for each page and goes to the page of the dot that is clicked", () => {
    setup();
    const dots = screen.getAllByRole("button", { name: /^Page \d:/ });

    fireEvent.click(dots[2] as HTMLElement);

    expect(dots).toHaveLength(4);
    expect(heading()).toBe(TITLES[2]);
    expect(dots[2]?.getAttribute("aria-current")).toBe("true");
    expect(dots[0]?.getAttribute("aria-current")).toBe("false");
  });

  it("draws the picture of every page as decoration only", () => {
    setup();

    const slides = document.querySelectorAll(".srx-wn__slide");

    expect(slides).toHaveLength(4);
    for (const slide of slides) {
      expect(slide.getAttribute("aria-hidden")).toBe("true");
    }
  });
});

describe("WhatsNew closing", () => {
  it.each([
    ["Skip", () => click("Skip")],
    ["the close button", () => click("Close")],
    ["Escape", () => fireEvent.keyDown(document, { key: "Escape" })],
    [
      "Get started",
      () => {
        toLastPage();
        click("Get started");
      },
    ],
  ])("closes once from %s", (_name, how) => {
    const { onClose } = setup();

    how();

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("offers the model endpoint on the last page and closes before it opens", () => {
    const order: string[] = [];
    setup({ onClose: () => order.push("close"), onOpenSettings: (s) => order.push(s) });
    expect(screen.queryByRole("button", { name: "Set the model endpoint" })).toBeNull();
    toLastPage();

    click("Set the model endpoint");

    expect(order).toEqual(["close", "endpoints"]);
  });

  it("offers web search on the last page of 0.2.1 and opens that part of the settings", () => {
    const order: string[] = [];
    setup({ version: "0.2.1", onClose: () => order.push("close"), onOpenSettings: (s) => order.push(s) });
    expect(screen.queryByRole("button", { name: "Set up web search" })).toBeNull();
    click("Next");

    click("Set up web search");

    expect(order).toEqual(["close", "search"]);
    expect(screen.queryByRole("button", { name: "Set the model endpoint" })).toBeNull();
  });

  it("shows the two pages of 0.2.1 in order", () => {
    setup({ version: "0.2.1" });
    expect(heading()).toBe("The AI can look things up on the web");
    click("Next");
    expect(heading()).toBe("You decide what it reads");
  });

  it("shows the three pages of 0.3.0 in order and offers web search on the last", () => {
    const order: string[] = [];
    setup({ version: "0.3.0", onClose: () => order.push("close"), onOpenSettings: (s) => order.push(s) });

    expect(heading()).toBe("The AI can run commands on your device");
    click("Next");
    expect(heading()).toBe("Stop it whenever you want");
    click("Next");
    expect(heading()).toBe("Web access can go through your proxy");
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();

    click("Set up web search");

    expect(order).toEqual(["close", "search"]);
  });

  it("shows the three pages of 0.3.1 in order and ends with Get started", () => {
    const order: string[] = [];
    setup({ version: "0.3.1", onClose: () => order.push("close"), onOpenSettings: (s) => order.push(s) });

    expect(heading()).toBe("Several chats under one terminal tab");
    click("Next");
    expect(heading()).toBe("The AI can ask you before it goes on");
    click("Next");
    expect(heading()).toBe("Teach it your own procedures");
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();

    click("Get started");

    expect(order).toEqual(["close"]);
  });

  it("shows the one page of 0.2.5, ends it with Get started and offers no settings button", () => {
    const order: string[] = [];
    setup({ version: "0.2.5", onClose: () => order.push("close"), onOpenSettings: (s) => order.push(s) });

    expect(heading()).toBe("A local terminal next to your devices");
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Set the model endpoint" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Set up web search" })).toBeNull();

    click("Get started");

    expect(order).toEqual(["close"]);
  });

  it("gives the focus back to what had it when it goes away", () => {
    const opener = document.createElement("button");
    document.body.append(opener);
    opener.focus();
    const { unmount } = render(<WhatsNew version="0.2.0" onClose={() => {}} onOpenSettings={() => {}} />);
    expect(document.activeElement).not.toBe(opener);

    unmount();

    expect(document.activeElement).toBe(opener);
    opener.remove();
  });
});

describe("WhatsNew keyboard", () => {
  it("turns pages with the arrow keys and stops at both ends", () => {
    const { onClose } = setup();

    fireEvent.keyDown(document, { key: "ArrowLeft" });
    expect(heading()).toBe(TITLES[0]);
    fireEvent.keyDown(document, { key: "ArrowRight" });
    expect(heading()).toBe(TITLES[1]);
    for (let i = 0; i < 5; i += 1) {
      fireEvent.keyDown(document, { key: "ArrowRight" });
    }

    expect(heading()).toBe(TITLES[3]);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("keeps Tab inside the card, wrapping from the last button to the first and back", () => {
    setup();
    const buttons = within(screen.getByRole("dialog")).getAllByRole("button");
    const first = buttons[0] as HTMLElement;
    const last = buttons[buttons.length - 1] as HTMLElement;
    last.focus();

    fireEvent.keyDown(last, { key: "Tab" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: "Tab", shiftKey: true });

    expect(document.activeElement).toBe(last);
  });
});

describe("WhatsNew turning by itself (8 seconds a page)", () => {
  it("turns to the next page after 8 seconds and not before", () => {
    setup();

    advance(7900);
    expect(heading()).toBe(TITLES[0]);
    advance(100);
    expect(heading()).toBe(TITLES[1]);
    advance(8000);

    expect(heading()).toBe(TITLES[2]);
  });

  it("stays on the last page and does not close by itself", () => {
    const { onClose } = setup();

    advance(8000 * 10);

    expect(heading()).toBe(TITLES[3]);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("shows the time spent on the page in the current dot", () => {
    setup();
    advance(4000);

    const dot = screen.getAllByRole("button", { name: /^Page \d:/ })[0] as HTMLElement;

    expect(dot.style.getPropertyValue("--srx-wn-p")).toBe("50%");
  });

  it("waits while the pointer is on the card and goes on when it leaves", () => {
    setup();
    const dialog = screen.getByRole("dialog");

    fireEvent.mouseEnter(dialog);
    advance(30000);
    expect(heading()).toBe(TITLES[0]);
    fireEvent.mouseLeave(dialog);
    advance(8000);

    expect(heading()).toBe(TITLES[1]);
  });

  it("waits while a button has the keyboard focus and goes on when the focus is back on the card", () => {
    setup();
    const next = screen.getByRole("button", { name: "Next" });

    act(() => next.focus());
    advance(30000);
    expect(heading()).toBe(TITLES[0]);
    act(() => screen.getByRole("dialog").focus());
    advance(8000);

    expect(heading()).toBe(TITLES[1]);
  });

  it.each([
    ["the Next button", () => click("Next")],
    ["a dot", () => fireEvent.click(screen.getAllByRole("button", { name: /^Page \d:/ })[1] as HTMLElement)],
    ["an arrow key", () => fireEvent.keyDown(document, { key: "ArrowRight" })],
  ])("stops turning by itself once the person turned a page with %s", (_name, turn) => {
    setup();

    turn();
    expect(heading()).toBe(TITLES[1]);
    advance(8000 * 5);

    expect(heading()).toBe(TITLES[1]);
  });
});

describe("WhatsNew with reduced motion", () => {
  it("does not turn by itself and does not slide", () => {
    reduceMotion(true);
    setup();

    advance(8000 * 5);

    expect(heading()).toBe(TITLES[0]);
    expect(screen.getByRole("dialog").getAttribute("data-motion")).toBe("reduced");
    expect((document.querySelector(".srx-wn__slides") as HTMLElement).style.transition).toBe("none");
  });

  it("still turns by hand", () => {
    reduceMotion(true);
    setup();

    click("Next");

    expect(heading()).toBe(TITLES[1]);
  });

  it("slides when motion is allowed", () => {
    setup();

    expect(screen.getByRole("dialog").getAttribute("data-motion")).toBe("full");
    expect((document.querySelector(".srx-wn__slides") as HTMLElement).style.transition).toBe("");
  });

  it("turns off the sliding in the style sheet too", () => {
    const css = readFileSync(resolve(__dirname, "whatsNew.css"), "utf8");

    expect(css).toMatch(/@media \(prefers-reduced-motion: reduce\)[^]*transition:\s*none/);
  });
});

describe("WhatsNew stays where it is (DESIGN.md 3.1.12 exception)", () => {
  it("does not move when it is dragged by its picture or its text", () => {
    setup();
    const dialog = screen.getByRole("dialog");
    const hero = document.querySelector(".srx-wn__hero") as HTMLElement;

    fireEvent.mouseDown(hero, { clientX: 300, clientY: 100 });
    fireEvent.mouseMove(document, { clientX: 500, clientY: 400 });
    fireEvent.mouseUp(document);
    fireEvent.mouseDown(screen.getByRole("heading", { level: 2 }), { clientX: 300, clientY: 500 });
    fireEvent.mouseMove(document, { clientX: 100, clientY: 100 });
    fireEvent.mouseUp(document);

    expect(dialog.style.translate).toBe("");
    expect(dialog.style.transform).toBe("");
    expect(document.documentElement.classList.contains("srx-dragging")).toBe(false);
  });

  it("does not use the dragging code", () => {
    const source = readFileSync(resolve(__dirname, "WhatsNew.tsx"), "utf8");

    expect(source).not.toMatch(/useDraggable|DraggableCard/);
  });
});

describe("WhatsNew makes no network request (RL-13, AC-74)", () => {
  it("sends nothing while the whole carousel is gone through", () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal("fetch", fetchSpy);
    const socket = vi.fn();
    vi.stubGlobal("WebSocket", socket);
    const xhr = vi.fn();
    vi.stubGlobal("XMLHttpRequest", xhr);
    const beacon = vi.fn();
    Object.defineProperty(navigator, "sendBeacon", { value: beacon, configurable: true });

    setup();
    advance(8000 * 5);
    click("Previous");
    click("Next");
    click("Get started");

    expect(fetchSpy).not.toHaveBeenCalled();
    expect(socket).not.toHaveBeenCalled();
    expect(xhr).not.toHaveBeenCalled();
    expect(beacon).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it.each(["WhatsNew.tsx", "WhatsNewArt.tsx", "whatsNewContent.ts", "useWhatsNew.ts"])(
    "%s has no code that reaches the network or the backend",
    (file) => {
      const source = readFileSync(resolve(__dirname, file), "utf8");

      expect(source).not.toMatch(/fetch\(|XMLHttpRequest|WebSocket|sendBeacon|invoke\(|@tauri-apps|https?:\/\//);
    },
  );

  it("draws its pictures without loading anything: no image, no style sheet, no web font", () => {
    setup();

    expect(document.querySelectorAll("img, link, iframe, object, embed, video, audio").length).toBe(0);
    const css = readFileSync(resolve(__dirname, "whatsNew.css"), "utf8");
    expect(css).not.toMatch(/url\(|@import|@font-face/);
  });
});
