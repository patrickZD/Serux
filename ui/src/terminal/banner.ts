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
// banner follows dark and light (RL-19). Blue for the frame, green for ticks.
const FRAME = "\u001b[34m";
const TICK = "\u001b[32m";
const BOLD = "\u001b[1m";
const RESET = "\u001b[0m";

/** Columns of space between the frame and the text, on each side. */
const PADDING = 3;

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

function connectionLine(facts: BannerFacts): string {
  if (facts.kind === "serial") {
    return i18next.t("banner.serial", {
      port: clean(facts.port),
      baud: facts.baud,
      frame: frameOf(facts),
      interpolation: { escapeValue: false },
    });
  }
  return i18next.t("banner.ssh", {
    target: target(facts),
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
 * (DESIGN.md 3.1.3). It goes to the screen only and never to the session
 * record: it is not bytes the device sent or received (RL-16).
 *
 * Every line ends with CRLF, because xterm's line feed alone does not return to
 * column zero. Colored lines end with a reset so a cut-off line cannot tint what
 * follows.
 */
export function bannerFor(f: BannerFacts): string {
  const title = `${PRODUCT} · ${APP} v${clean(f.version)}`;
  const connection = connectionLine(f);
  const ticks = facts();
  // Every row is measured as plain text first, so the right edge lines up even
  // though the colored rows carry escape bytes that take no columns.
  const TICK_TEXT = "[✓] ";
  const inner = Math.max(
    width(title),
    width(connection),
    ...ticks.map((x) => width(TICK_TEXT + x)),
  );
  const pad = " ".repeat(PADDING);
  const bar = "─".repeat(inner + 2 * PADDING);
  const fill = (used: number) => " ".repeat(inner - used);

  const row = (colored: string, used: number) =>
    `${FRAME}│${RESET}${pad}${colored}${fill(used)}${pad}${FRAME}│${RESET}`;
  const blank = row("", 0);

  const lines: string[] = [];
  lines.push(`${FRAME}┌${bar}┐${RESET}`);
  lines.push(blank);
  lines.push(row(`${BOLD}${title}${RESET}`, width(title)));
  lines.push(`${FRAME}├${bar}┤${RESET}`);
  lines.push(row(connection, width(connection)));
  for (const x of ticks) {
    lines.push(row(`${TICK}[✓]${RESET} ${x}`, width(TICK_TEXT + x)));
  }
  lines.push(blank);
  lines.push(`${FRAME}└${bar}┘${RESET}`);
  return `${lines.join("\r\n")}\r\n`;
}

/** Blank lines left under the box, so the device's first output does not touch it. */
export const BANNER_GAP_LINES = 2;

/** Columns a banner row takes on screen: its own color codes take none. */
function shown(line: string): number {
  return width(line.replace(/\u001b\[[0-9;]*m/g, ""));
}

/**
 * The banner as it goes onto a terminal `cols` wide (DESIGN.md 3.1.10): one blank
 * line above, every row moved right by the same amount so the box sits in the
 * middle, and blank lines below. A terminal narrower than the box gets it at
 * column zero. The box is placed once, when it is written: a later resize moves
 * the text the device sends, not lines already on the screen.
 */
export function placeBanner(text: string, cols: number): string {
  const rows = text.split("\r\n").filter((r) => r !== "");
  const boxWidth = Math.max(0, ...rows.map(shown));
  const left = " ".repeat(Math.max(0, Math.floor((cols - boxWidth) / 2)));
  const body = rows.map((r) => `${left}${r}`).join("\r\n");
  return `\r\n${body}\r\n${"\r\n".repeat(BANNER_GAP_LINES)}`;
}
