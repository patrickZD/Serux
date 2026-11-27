// Browser-check helpers for the inline push-down experiment. Dev preview only: they
// drive the page with synthetic pointer events, which is the only way to place the
// pointer at a pixel from a script. Not part of any release bundle (preview is DEV only).

interface SpikeApi {
  sleep: (ms: number) => Promise<void>;
  drag: (x1: number, y1: number, x2: number, y2: number) => void;
  dblclick: (x: number, y: number) => void;
  open: (row: number) => Promise<void>;
  copy: () => Promise<string[]>;
  info: () => unknown;
  /** Every position the layout is made of, to compare before and after. */
  layout: () => number[];
  /** Appends a line to the box every `everyMs`, `count` times; reports how far anything moved. */
  stream: (everyMs: number, count: number) => Promise<{ moved: number; samples: number; boxScroll: number }>;
  textAt: (y: number) => string | null;
}

const at = (x: number, y: number): EventTarget => document.elementFromPoint(x, y) ?? document;
const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));

function fire(target: EventTarget, type: string, x: number, y: number, detail = 0): void {
  target.dispatchEvent(
    new MouseEvent(type, {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: window,
      clientX: x,
      clientY: y,
      button: 0,
      buttons: type === "mouseup" ? 0 : 1,
      detail,
    }),
  );
}

function button(label: string): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll("button")).find((b) => b.textContent?.includes(label));
}

function rect(e: Element | null): { top: number; bottom: number; height: number } | null {
  if (e === null) {
    return null;
  }
  const r = e.getBoundingClientRect();
  return { top: r.top, bottom: r.bottom, height: r.height };
}

export function installSpikeHelpers(): void {
  const clips: string[] = [];
  navigator.clipboard.writeText = async (text: string) => {
    clips.push(text);
  };
  const api: SpikeApi = {
    sleep,
    drag: (x1, y1, x2, y2) => {
      fire(at(x1, y1), "mousedown", x1, y1, 1);
      fire(at(x2, y2), "mousemove", (x1 + x2) / 2, (y1 + y2) / 2);
      fire(at(x2, y2), "mousemove", x2, y2);
      fire(at(x2, y2), "mouseup", x2, y2);
    },
    dblclick: (x, y) => {
      for (const detail of [1, 2]) {
        fire(at(x, y), "mousedown", x, y, detail);
        fire(at(x, y), "mouseup", x, y, detail);
        fire(at(x, y), "click", x, y, detail);
      }
    },
    open: async (row) => {
      api.drag(200, 4 + 20 * row + 10, 400, 4 + 20 * row + 10);
      await sleep(300);
      button("问 AI")?.click();
      await sleep(400);
    },
    copy: async () => {
      clips.length = 0;
      button("复制")?.click();
      await sleep(300);
      return clips.slice();
    },
    textAt: (y) => {
      const rows = Array.from(document.querySelector(".xterm-rows")?.children ?? []);
      const hit = rows.find((r) => r.getBoundingClientRect().top <= y && y < r.getBoundingClientRect().bottom);
      return hit?.textContent ?? null;
    },
    layout: () => {
      const tops = (sel: string) => Array.from(document.querySelectorAll(sel)).map((e) => e.getBoundingClientRect().top);
      return [
        ...tops(".xterm-rows > div"),
        ...tops(".srx-gutter__slide > span"),
        ...tops(".xterm-selection div"),
        ...tops(".xterm-decoration-container > div"),
        ...tops(".srx-inline"),
        document.querySelector(".srx-inline")?.getBoundingClientRect().height ?? -1,
      ];
    },
    stream: async (everyMs, count) => {
      const set = (window as unknown as { __setReply?: (text: string) => void }).__setReply;
      const base = api.layout();
      let moved = 0;
      let text = "";
      for (let i = 1; i <= count; i += 1) {
        text += `streamed reply line ${i}\n`;
        set?.(text);
        await sleep(everyMs);
        const now = api.layout();
        if (now.length !== base.length || now.some((v, k) => Math.abs(v - (base[k] ?? NaN)) > 0.01)) {
          moved += 1;
        }
      }
      return { moved, samples: count, boxScroll: document.querySelector(".srx-inline__reply")?.scrollTop ?? -1 };
    },
    info: () => {
      const rows = Array.from(document.querySelector(".xterm-rows")?.children ?? []);
      const gap = document.querySelector(".srx-inline-gap");
      return {
        gap: rect(gap),
        box: rect(document.querySelector(".srx-inline")),
        gapIndex: gap === null ? -1 : rows.indexOf(gap),
        rows: rows
          .filter((r) => r !== gap)
          .map((r) => (r.textContent ?? "").slice(0, 7))
          .join("|"),
        screen: rect(document.querySelector(".xterm-screen")),
        selection: Array.from(document.querySelectorAll(".xterm-selection div")).map((d) => rect(d)),
      };
    },
  };
  (window as unknown as { spike: SpikeApi }).spike = api;
}
