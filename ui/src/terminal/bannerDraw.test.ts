import { Terminal, type IDecoration } from "@xterm/xterm";
import { describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { BANNER_GAP_LINES, CARD_ROWS, bannerFor, parseBanner, placeBanner, type BannerParts } from "./banner";
import { paintCard, showBanner, type BannerHost } from "./bannerDraw";

await initI18n({ navigatorLanguages: ["en-US"] });

const serial = {
  kind: "serial",
  version: "0.1.0",
  port: "COM9",
  baud: 115200,
  dataBits: 8,
  parity: "none",
  stopBits: 1,
} as const;

const parts: BannerParts = parseBanner(bannerFor(serial))!;
const decode = (b: Uint8Array) => new TextDecoder().decode(b);

describe("paintCard (DESIGN.md 3.1.10)", () => {
  it("builds the card from text only: title, divider, connection with a highlight, a tick", () => {
    const el = document.createElement("div");

    paintCard(el, parts, 14);

    expect(el.querySelector(".srx-banner-card__title")?.textContent).toBe("Mscape · Serux v0.1.0");
    expect(el.querySelector(".srx-banner-card__rule")).not.toBeNull();
    expect(el.querySelector(".srx-banner-card__hl")?.textContent).toBe("COM9");
    expect(el.querySelector(".srx-banner-card__line")?.textContent).toBe("Serial COM9 · 115200 8N1");
    // The card draws the tick as the app's check icon, not as a character.
    expect(el.querySelector(".srx-banner-card__check svg[data-icon='check']")).not.toBeNull();
    expect(el.querySelector(".srx-banner-card__check")?.textContent).toBe("");
    expect(el.querySelector(".srx-banner-card__tick")?.textContent).toBe("Session record is on");
  });

  it("renders a hostile name as text, never as markup (RL-15)", () => {
    const el = document.createElement("div");
    const hostile: BannerParts = {
      title: "<img src=x onerror=alert(1)>",
      connection: [{ text: "<b>bold</b>", highlight: true }],
      ticks: ["<script>x</script>"],
    };

    paintCard(el, hostile, 14);

    expect(el.querySelector("img, b, script")).toBeNull();
    expect(el.textContent).toContain("<img src=x onerror=alert(1)>");
    expect(el.textContent).toContain("<b>bold</b>");
  });

  it("carries the terminal font size, and no color of its own", () => {
    const el = document.createElement("div");

    paintCard(el, parts, 16);

    expect(el.querySelector<HTMLElement>(".srx-banner-card")?.style.getPropertyValue("--srx-banner-fs")).toBe("16px");
    // Colors come from var(--srx-*) in terminal.css, so a theme switch recolors it (RL-19).
    expect(el.innerHTML).not.toMatch(/#[0-9a-f]{3,6}|rgb|hsl/i);
  });

  it("does not add a second card when xterm renders again", () => {
    const el = document.createElement("div");

    paintCard(el, parts, 14);
    paintCard(el, parts, 14);

    expect(el.querySelectorAll(".srx-banner-card")).toHaveLength(1);
  });
});

function fakeTerm(over: Partial<{ marker: unknown; decoration: unknown; throws: boolean }> = {}) {
  const marker = "marker" in over ? over.marker : { line: 0, dispose: vi.fn() };
  const render = vi.fn();
  const registerMarker = vi.fn(() => marker);
  const registerDecoration = vi.fn(() => {
    if (over.throws) {
      throw new Error("You must set the allowProposedApi option to true to use proposed API");
    }
    return "decoration" in over ? over.decoration : { onRender: render };
  });
  const write = vi.fn();
  const resizeListeners: Array<() => void> = [];
  const onResize = vi.fn((fn: () => void) => {
    resizeListeners.push(fn);
    return { dispose: vi.fn() };
  });
  const term = { cols: 100, options: { fontSize: 14 }, registerMarker, registerDecoration, write, onResize } as unknown;
  const resize = (cols: number) => {
    (term as { cols: number }).cols = cols;
    resizeListeners.forEach((fn) => fn());
  };
  return { term: term as BannerHost, registerMarker, registerDecoration, write, render, marker, resize };
}

describe("showBanner", () => {
  // Prove-It: a local terminal has no banner, but the app hands the panel an empty
  // one, and three blank lines were written before the shell's first line.
  it.each(["", "\r\n", "   "])("writes nothing at all for a banner with no text (%j)", (text) => {
    const t = fakeTerm();

    showBanner(t.term, text);

    expect(t.write).not.toHaveBeenCalled();
    expect(t.registerMarker).not.toHaveBeenCalled();
  });

  it("reserves blank rows and puts the card decoration over them, centered", () => {
    const t = fakeTerm();

    showBanner(t.term, bannerFor(serial));

    expect(t.registerMarker).toHaveBeenCalledWith(0);
    expect(t.registerDecoration).toHaveBeenCalledWith(
      expect.objectContaining({ marker: t.marker, height: CARD_ROWS, layer: "top" }),
    );
    const options = t.registerDecoration.mock.calls[0] as unknown as [{ x: number; width: number }];
    expect(options[0].x).toBe(Math.floor((100 - options[0].width) / 2));
    expect(t.write).toHaveBeenCalledTimes(1);
    const written = decode(t.write.mock.calls[0]?.[0] as Uint8Array);
    expect(written).toBe("\r\n".repeat(CARD_ROWS + BANNER_GAP_LINES));
  });

  it("writes plain lines when the screen already carries output", () => {
    // Prove-It: a board that prints as soon as the port opens filled the rows the card was
    // drawn over, and the boot log showed through the card's transparent ground.
    const t = fakeTerm();
    const text = bannerFor(serial);
    const busy = {
      ...t.term,
      buffer: { active: { baseY: 0, cursorY: 4, cursorX: 0 } },
    } as BannerHost;

    showBanner(busy, text);

    expect(t.registerMarker).not.toHaveBeenCalled();
    expect(decode(t.write.mock.calls[0]?.[0] as Uint8Array)).toBe(placeBanner(text, 100));
  });

  it("moves the card to the middle again when the terminal is resized (AI panel opened or closed)", () => {
    const decoration = { onRender: vi.fn(), dispose: vi.fn() };
    const t = fakeTerm({ decoration });
    showBanner(t.term, bannerFor(serial));
    const first = t.registerDecoration.mock.calls[0] as unknown as [{ x: number; width: number }];

    t.resize(60);

    expect(decoration.dispose).toHaveBeenCalledTimes(1);
    expect(t.registerDecoration).toHaveBeenCalledTimes(2);
    const second = t.registerDecoration.mock.calls[1] as unknown as [{ x: number; width: number; marker: unknown }];
    expect(second[0].marker).toBe(t.marker);
    expect(second[0].x).toBe(Math.floor((60 - second[0].width) / 2));
    expect(second[0].x).toBeLessThan(first[0].x);
    // Written once: the reserved rows stay, only the drawing is placed again.
    expect(t.write).toHaveBeenCalledTimes(1);
  });

  it("paints the card again in the new decoration, and keeps going when it cannot be re-made", () => {
    const decoration = { onRender: vi.fn(), dispose: vi.fn() };
    const t = fakeTerm({ decoration });
    showBanner(t.term, bannerFor(serial));

    t.resize(60);

    expect(decoration.onRender).toHaveBeenCalledTimes(2);
    t.registerDecoration.mockImplementationOnce(() => undefined as never);
    expect(() => t.resize(40)).not.toThrow();
  });

  it("paints the card into the element xterm renders", () => {
    const t = fakeTerm();
    showBanner(t.term, bannerFor(serial));
    const onRender = t.render.mock.calls[0]?.[0] as (el: HTMLElement) => void;
    const el = document.createElement("div");

    onRender(el);

    expect(el.querySelector(".srx-banner-card__title")).not.toBeNull();
  });

  it.each([
    ["registerDecoration throws (no allowProposedApi)", { throws: true }],
    ["xterm gives no decoration", { decoration: undefined }],
    ["xterm gives no marker (alternate screen)", { marker: undefined }],
  ])("falls back to plain lines when %s", (_name, over) => {
    const t = fakeTerm(over);
    const text = bannerFor(serial);

    showBanner(t.term, text);

    expect(t.write).toHaveBeenCalledTimes(1);
    expect(decode(t.write.mock.calls[0]?.[0] as Uint8Array)).toBe(placeBanner(text, 100));
  });

  it("releases the marker when the decoration cannot be made", () => {
    const t = fakeTerm({ throws: true });

    showBanner(t.term, bannerFor(serial));

    expect((t.marker as { dispose: () => void }).dispose).toHaveBeenCalled();
  });

  it("writes unstructured text as plain lines and registers nothing", () => {
    const t = fakeTerm();

    showBanner(t.term, "BANNER-TEXT\r\n");

    expect(t.registerMarker).not.toHaveBeenCalled();
    expect(decode(t.write.mock.calls[0]?.[0] as Uint8Array)).toBe(placeBanner("BANNER-TEXT\r\n", 100));
  });
});

// Prove-It: after `clear` on the device the card stayed where it was and sat on
// top of the new output. The card hangs on a marker, and erasing the screen does
// not release markers.
describe("the card and a screen that is erased (DESIGN.md 3.1.10)", () => {
  async function shown() {
    const term = new Terminal({ cols: 80, rows: 14, scrollback: 100, allowProposedApi: true });
    const made: IDecoration[] = [];
    const real = term.registerDecoration.bind(term);
    term.registerDecoration = (options) => {
      const decoration = real(options);
      if (decoration !== undefined) {
        made.push(decoration);
      }
      return decoration;
    };
    showBanner(term, bannerFor(serial));
    await write(term, "");
    return { term, made };
  }
  const write = (term: Terminal, data: string) => new Promise<void>((done) => term.write(data, done));
  const CLEAR = "\x1b[H\x1b[2J\x1b[3J";

  it("is on screen after the reserved rows were written", async () => {
    const { term, made } = await shown();

    expect(made).toHaveLength(1);
    expect(made[0]?.isDisposed).toBe(false);
    term.dispose();
  });

  it("goes when the device clears the screen, so the new output is not covered", async () => {
    const { term, made } = await shown();
    await write(term, "user@board:~$ ip -br a\r\nlo   UNKNOWN\r\n");

    await write(term, CLEAR + "user@board:~$ ip -br a\r\nlo   UNKNOWN\r\neth0  UP\r\n");

    expect(made.every((d) => d.isDisposed)).toBe(true);
    term.dispose();
  });

  it("goes for an erase from the cursor to the end made at the top, which clears the card rows", async () => {
    const { term, made } = await shown();

    await write(term, "\x1b[H\x1b[J" + "prompt$ ");

    expect(made.every((d) => d.isDisposed)).toBe(true);
    term.dispose();
  });

  it("stays when the device erases only below the card, as a shell redrawing its prompt does", async () => {
    const { term, made } = await shown();
    await write(term, "prompt$ ls\r\nfile1\r\n");

    await write(term, "\x1b[J" + "more");

    expect(made.every((d) => !d.isDisposed)).toBe(true);
    term.dispose();
  });

  it("stays through ordinary output and a line erase", async () => {
    const { term, made } = await shown();

    await write(term, "boot ok\r\n\x1b[2Kline\r\nnext");

    expect(made.every((d) => !d.isDisposed)).toBe(true);
    term.dispose();
  });

  it("is not made again by a resize once it was cleared away", async () => {
    const { term, made } = await shown();
    await write(term, CLEAR + "x");

    term.resize(60, 14);
    await write(term, "");

    expect(made).toHaveLength(1);
    term.dispose();
  });
});
