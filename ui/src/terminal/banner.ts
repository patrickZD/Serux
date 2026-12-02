import i18next from "i18next";

/** Everything the banner may say about a connection. Nothing secret is a field here. */
export type BannerFacts =
  | {
      kind: "serial";
      version: string;
      port: string;
      baud: number;
      dataBits: number;
      parity: "none" | "even" | "odd";
      stopBits: number;
    }
  | {
      kind: "ssh";
      version: string;
      user: string;
      host: string;
      port: number;
    };

// ANSI palette indexes, not RGB: xterm maps them through the theme, so the
// plain fallback follows dark and light (RL-19). The card reads the same marks
// back (`parseBanner`): bold is the title, cyan the port or target, blue a tick.
const BOLD = "\u001b[1m";
const HIGHLIGHT = "\u001b[36m";
// Palette 4 (blue) is the closest to the accent: the ANSI palette has no accent slot, and
// the light theme maps it to the same value as --srx-accent-primary.
const TICK = "\u001b[34m";
const RESET = "\u001b[0m";

const PRODUCT = "Mscape";
const APP = "Serux";

/**
 * Remove anything that could act as a control sequence. A user name is typed by
 * a person and a host name may be echoed from a server, so neither may put an
 * escape, a bell or a NUL into the terminal. Printable text, including CJK,
 * passes through.
 */
function clean(text: string): string {
  return text.replace(/[\u0000-\u001f\u007f-\u009f]/g, "");
}

/** Terminal columns: a CJK or full-width character takes two. */
function width(text: string): number {
  let n = 0;
  for (const ch of text) {
    n += /[ᄀ-ᅟ⺀-꓏가-힣豈-﫿︰-﹯＀-｠]/.test(ch)
      ? 2
      : 1;
  }
  return n;
}

function frameOf(facts: Extract<BannerFacts, { kind: "serial" }>): string {
  const parity = { none: "N", even: "E", odd: "O" }[facts.parity];
  return `${facts.dataBits}${parity}${facts.stopBits}`;
}

function target(facts: Extract<BannerFacts, { kind: "ssh" }>): string {
  const where = facts.port === 22 ? facts.host : `${facts.host}:${facts.port}`;
  return `${clean(facts.user)}@${clean(where)}`;
}


const mark = (value: string): string => `${HIGHLIGHT}${clean(value)}${RESET}`;

function connectionLine(facts: BannerFacts): string {
  if (facts.kind === "serial") {
    return i18next.t("banner.serial", {
      port: mark(facts.port),
      baud: facts.baud,
      frame: frameOf(facts),
      interpolation: { escapeValue: false },
    });
  }
  return i18next.t("banner.ssh", {
    target: mark(target(facts)),
    interpolation: { escapeValue: false },
  });
}

// Only what the window really knows. The state of the host key is not among
// it: the window is not told whether the key was new, known or changed.
function facts(): string[] {
  return [i18next.t("banner.recordOn")];
}

/**
 * The text printed at the top of a terminal when a connection opens
 * (DESIGN.md 3.1.3, 3.1.10): a bold title, the connection with its port or
 * target in color, and an accent-blue tick per fact. There is no frame in the text.
 * The panel turns it into a card (`parseBanner`) and falls back to showing the
 * text as it is (`placeBanner`). It goes to the screen only and never to the
 * session record: it is not bytes the device sent or received (RL-16).
 *
 * Every line ends with CRLF, because xterm's line feed alone does not return to
 * column zero. Colored runs end with a reset so a cut-off line cannot tint what
 * follows.
 */
export function bannerFor(f: BannerFacts): string {
  const title = `${BOLD}${PRODUCT} · ${APP} v${clean(f.version)}${RESET}`;
  const ticks = facts().map((x) => `${TICK}✓${RESET} ${x}`);
  return `${[title, connectionLine(f), ...ticks].join("\r\n")}\r\n`;
}

/** Blank lines left under the card, so the device's first output does not touch it. */
export const BANNER_GAP_LINES = 1;

/** Terminal rows the card takes, including a half row of air above and below. */
export const CARD_ROWS = 7;

/** A run of the connection line; `highlight` marks the port or target. */
export interface BannerSegment {
  text: string;
  highlight: boolean;
}

/** What the card shows, split from the banner text. Plain strings only (RL-15). */
export interface BannerParts {
  title: string;
  connection: BannerSegment[];
  ticks: string[];
}

const COLOR_CODE = /\u001b\[[0-9;]*m/g;
const strip = (line: string): string => line.replace(COLOR_CODE, "");

function segments(line: string): BannerSegment[] {
  const out: BannerSegment[] = [];
  const re = /\u001b\[36m(.*?)\u001b\[0m/g;
  let last = 0;
  for (const m of line.matchAll(re)) {
    out.push({ text: strip(line.slice(last, m.index)), highlight: false });
    out.push({ text: strip(m[1] ?? ""), highlight: true });
    last = (m.index ?? 0) + m[0].length;
  }
  out.push({ text: strip(line.slice(last)), highlight: false });
  return out.filter((s) => s.text !== "");
}

/** The parts of text made by `bannerFor`, or null for any other text. */
export function parseBanner(text: string): BannerParts | null {
  const lines = text.split("\r\n").filter((l) => l !== "");
  const [title, connection, ...ticks] = lines;
  if (title === undefined || connection === undefined || !title.startsWith(BOLD)) {
    return null;
  }
  return {
    title: strip(title),
    connection: segments(connection),
    ticks: ticks.map((t) => strip(t).replace(/^✓ ?/, "")),
  };
}

/** Title is drawn at 1.25 times the terminal font, the other lines at 1.1. */
const TITLE_SCALE = 1.25;
const BODY_SCALE = 1.1;
/** Columns of air at each side inside the card, and of the badge with its gap. */
const CARD_PADDING = 3;
const BADGE_COLS = 4;

/** Where the card goes, in cells. */
export interface CardLayout {
  left: number;
  width: number;
  height: number;
}

/**
 * The card's cell box on a terminal `cols` wide: centered, as wide as the larger
 * text needs, never wider than the terminal. A resize puts it in the middle again
 * (`showBanner` calls this once more with the new width).
 */
export function cardLayout(parts: BannerParts, cols: number): CardLayout {
  const scaled = (n: number, scale: number) => Math.ceil(n * scale);
  const inner = Math.max(
    scaled(width(parts.title), TITLE_SCALE) + BADGE_COLS,
    scaled(width(parts.connection.map((s) => s.text).join("")), BODY_SCALE),
    ...parts.ticks.map((t) => scaled(width(t) + 2, BODY_SCALE)),
  );
  const wanted = inner + 2 * CARD_PADDING + 2;
  const cardWidth = Math.min(Math.max(cols, 1), wanted);
  return { left: Math.floor((cols - cardWidth) / 2), width: cardWidth, height: CARD_ROWS };
}

/** The blank rows the card is drawn over, plus the gap below it. */
export function reserveRows(): string {
  return "\r\n".repeat(CARD_ROWS + BANNER_GAP_LINES);
}

/**
 * The banner as plain text when no card can be drawn (DESIGN.md 3.1.10): a blank
 * line above, each line moved right by the same amount so the block sits in the
 * middle, and blank lines below. A terminal narrower than the text gets it at
 * column zero.
 */
export function placeBanner(text: string, cols: number): string {
  const rows = text.split("\r\n").filter((r) => r !== "");
  const widest = Math.max(0, ...rows.map((r) => width(strip(r))));
  const left = " ".repeat(Math.max(0, Math.floor((cols - widest) / 2)));
  const body = rows.map((r) => `${left}${r}`).join("\r\n");
  return `\r\n${body}\r\n${"\r\n".repeat(BANNER_GAP_LINES)}`;
}
