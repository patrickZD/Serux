import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ExternalLinksProvider } from "./ExternalLinks";
import { Markdown } from "./Markdown";

// DESIGN.md 4.9.15: a link opens only on the person's click, and a fake opener
// stands in for the system browser.

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

function setup(text: string, trusted: string[] = [], allowed: string[] = []) {
  const open = vi.fn((href: string) => {
    void href;
    return Promise.resolve();
  });
  const view = render(
    <ExternalLinksProvider trustedHosts={new Set(trusted)} allowedDomains={allowed} open={open}>
      <Markdown text={text} />
    </ExternalLinksProvider>,
  );
  return { open, ...view };
}

function setupFailing(text: string, trusted: string[] = []) {
  const open = vi.fn((href: string) => {
    void href;
    return Promise.reject(new Error("refused"));
  });
  const view = render(
    <ExternalLinksProvider trustedHosts={new Set(trusted)} open={open}>
      <Markdown text={text} />
    </ExternalLinksProvider>,
  );
  return { open, ...view };
}

const flush = () => act(async () => void (await Promise.resolve()));

function anchor(container: HTMLElement): Element {
  const a = container.querySelector("a");
  if (a === null) {
    throw new Error("no anchor");
  }
  return a;
}

describe("a link that may open", () => {
  it("is a focusable anchor without href, with the full URL as its tooltip", () => {
    const { container } = setup("[docs](https://docs.example.com/a?b=1)");
    const a = anchor(container);
    expect(a.getAttribute("role")).toBe("link");
    expect(a.hasAttribute("href")).toBe(false);
    expect(a.getAttribute("tabindex")).toBe("0");
    expect(a.getAttribute("title")).toBe("https://docs.example.com/a?b=1");
  });

  it("shows the host when the text hides it and leaves it out when the text names it", () => {
    const hidden = setup("[click here](https://docs.example.com/a)").container;
    expect(anchor(hidden).textContent).toBe("click here (docs.example.com)");
    cleanup();
    const named = setup("[docs.example.com/a](https://docs.example.com/a)").container;
    expect(anchor(named).textContent).toBe("docs.example.com/a");
  });

  it("opens nothing until it is clicked", () => {
    const { open } = setup("[docs](https://docs.example.com/a)", ["docs.example.com"]);
    expect(open).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("opens a host from a search source on a click, without asking", () => {
    const { open, container } = setup("[docs](https://docs.example.com/a)", ["docs.example.com"]);
    fireEvent.click(anchor(container));
    expect(open).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith("https://docs.example.com/a");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("opens an allowed domain without asking", () => {
    const { open, container } = setup("[docs](https://doc.rust-lang.org/x)", [], ["rust-lang.org"]);
    fireEvent.click(anchor(container));
    expect(open).toHaveBeenCalledTimes(1);
  });

  it.each(["Enter", " "])("opens on the key %j", (key) => {
    const { open, container } = setup("[docs](https://docs.example.com/a)", ["docs.example.com"]);
    fireEvent.keyDown(anchor(container), { key });
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("ignores other keys", () => {
    const { open, container } = setup("[docs](https://docs.example.com/a)", ["docs.example.com"]);
    fireEvent.keyDown(anchor(container), { key: "a" });
    expect(open).not.toHaveBeenCalled();
  });
});

describe("a link that is refused", () => {
  it.each([
    "[x](javascript:alert(1))",
    "[x](file:///C:/a.txt)",
    "[x](http://127.0.0.1/a)",
    "[x](https://user:pw@example.com/)",
    "[x](http://192.168.1.1/)",
  ])("is text with its URL, no anchor and no open: %s", (text) => {
    const { open, container } = setup(text, ["example.com"]);
    expect(container.querySelector("a, [role=link], [tabindex]")).toBeNull();
    const span = container.querySelector(".srx-md__link");
    expect(span).not.toBeNull();
    fireEvent.click(span as Element);
    expect(open).not.toHaveBeenCalled();
    expect(container.textContent).toContain(text.slice(4, -1));
  });
});

describe("a link to a host the model named itself", () => {
  const text = "[site](https://evil.test/x)";

  it("asks first, with the full URL as text and Cancel focused", () => {
    const { open, container } = setup(text, ["docs.example.com"]);
    fireEvent.click(anchor(container));
    expect(open).not.toHaveBeenCalled();
    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("https://evil.test/x");
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  });

  it("opens only after Open is chosen", () => {
    const { open, container } = setup(text);
    fireEvent.click(anchor(container));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(open).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith("https://evil.test/x");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it.each(["Cancel", "Close"])("opens nothing when %s is chosen", (name) => {
    const { open, container } = setup(text);
    fireEvent.click(anchor(container));
    fireEvent.click(screen.getByRole("button", { name }));
    expect(open).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("opens nothing on Escape", () => {
    const { open, container } = setup(text);
    fireEvent.click(anchor(container));
    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
    expect(open).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("asks for a subdomain of a source host", () => {
    const { container } = setup("[s](https://x.docs.example.com/)", ["docs.example.com"]);
    fireEvent.click(anchor(container));
    expect(screen.getByRole("alertdialog")).toBeTruthy();
  });
});

describe("without a provider", () => {
  it("a click opens nothing and asks nothing", () => {
    const { container } = render(<Markdown text="[a](https://example.com/)" />);
    fireEvent.click(anchor(container));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

describe("when the system refuses to open a link (ADR-0047)", () => {
  const text = "[docs](https://docs.example.com/a)";
  const said = "Could not open the link";

  afterEach(() => vi.useRealTimers());

  it("says so in one line in a live region next to the link, and does not throw", async () => {
    const { container } = setupFailing(text, ["docs.example.com"]);
    const region = container.querySelector("[role=status]");
    expect(region?.getAttribute("aria-live") ?? "polite").toBe("polite");
    expect(region?.textContent).toBe("");

    fireEvent.click(anchor(container));
    await flush();

    expect(container.querySelector("[role=status]")?.textContent).toBe(said);
    expect(anchor(container).nextElementSibling?.getAttribute("role")).toBe("status");
  });

  it("says nothing when the open succeeds", async () => {
    const { container } = setup(text, ["docs.example.com"]);

    fireEvent.click(anchor(container));
    await flush();

    expect(container.textContent).not.toContain(said);
  });

  it("goes away after a few seconds", async () => {
    vi.useFakeTimers();
    const { container } = setupFailing(text, ["docs.example.com"]);
    fireEvent.click(anchor(container));
    await flush();
    expect(container.textContent).toContain(said);

    await act(async () => void vi.advanceTimersByTime(5000));

    expect(container.textContent).not.toContain(said);
  });

  it("goes away on the next click, before the next attempt answers", async () => {
    const { container, open } = setupFailing(text, ["docs.example.com"]);
    fireEvent.click(anchor(container));
    await flush();
    open.mockImplementationOnce(() => new Promise(() => undefined));

    fireEvent.click(anchor(container));

    expect(container.textContent).not.toContain(said);
  });

  it("also reports a failure of a link opened from the confirmation dialog", async () => {
    const { container } = setupFailing("[site](https://evil.test/x)");
    fireEvent.click(anchor(container));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await flush();

    expect(container.textContent).toContain(said);
  });
});
