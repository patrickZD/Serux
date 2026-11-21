import { describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { BANNER_GAP_LINES, bannerFor, placeBanner, type BannerFacts } from "./banner";

await initI18n({ navigatorLanguages: ["en-US"] });

const ESC = "\u001b";
const plain = (text: string) => text.replace(/\u001b\[[0-9;]*m/g, "");

const serial: BannerFacts = {
  kind: "serial",
  version: "0.1.0",
  port: "COM5",
  baud: 115200,
  dataBits: 8,
  parity: "none",
  stopBits: 1,
};

const ssh: BannerFacts = {
  kind: "ssh",
  version: "0.1.0",
  user: "nvidia",
  host: "192.0.2.10",
  port: 22,
};

describe("bannerFor content", () => {
  it("names the product and version on the first line", () => {
    const lines = plain(bannerFor(serial)).split("\r\n");

    expect(lines.some((l) => /^│ +Mscape · Serux v0\.1\.0/.test(l))).toBe(true);
  });

  it("gives the text room: three columns of padding each side and a blank row top and bottom", () => {
    const lines = plain(bannerFor(serial)).split("\r\n").filter((l) => l !== "");
    const title = lines.find((l) => l.includes("Mscape")) ?? "";
    const inner = (lines[0] ?? "").length - 2;

    expect(title.startsWith("│   Mscape")).toBe(true);
    expect(title.endsWith("   │")).toBe(true);
    // Top border, a blank row, the title row.
    expect(lines[1]).toBe(`│${" ".repeat(inner)}│`);
    expect(lines.at(-2)).toBe(`│${" ".repeat(inner)}│`);
  });

  it("describes a serial link in the usual 8N1 form", () => {
    const text = plain(bannerFor(serial));

    expect(text).toContain("Serial COM5");
    expect(text).toContain("115200 8N1");
  });

  it.each([
    ["even", 7, 2, "7E2"],
    ["odd", 8, 1, "8O1"],
    ["none", 5, 1, "5N1"],
  ] as const)("writes %s parity, %i data bits, %i stop bits as %s", (parity, dataBits, stopBits, want) => {
    const text = plain(bannerFor({ ...serial, parity, dataBits, stopBits }));

    expect(text).toContain(want);
  });

  it("describes an SSH link as user@host, and shows a non-default port", () => {
    expect(plain(bannerFor(ssh))).toContain("SSH nvidia@192.0.2.10");
    expect(plain(bannerFor(ssh))).not.toContain("192.0.2.10:22");
    expect(plain(bannerFor({ ...ssh, port: 2222 }))).toContain("SSH nvidia@192.0.2.10:2222");
  });

  it("lists only facts that are true, with a tick", () => {
    const lines = plain(bannerFor(serial))
      .split("\r\n")
      .filter((l) => l.includes("✓"));

    expect(lines.length).toBe(1);
    expect(lines[0]).toContain("Session record is on");
  });

  it("says nothing about the host key: the window does not know what happened to it", () => {
    // It could be a first connection, a known one or a changed one, and the
    // window is not told which. A line that is right only some of the time is
    // worse than none, so there is none.
    expect(plain(bannerFor(ssh))).not.toMatch(/host key/i);
    expect(plain(bannerFor(serial))).not.toMatch(/host key/i);
  });

  it("lists the same facts for SSH as for a serial port", () => {
    const facts = (text: string) => text.split("\r\n").filter((l) => l.includes("✓"));

    expect(facts(plain(bannerFor(ssh)))).toHaveLength(1);
    expect(facts(plain(bannerFor(serial)))).toHaveLength(1);
  });
});

describe("bannerFor safety", () => {
  it("carries no link, so nothing can be clicked to reach the network (RL-13)", () => {
    for (const facts of [serial, ssh]) {
      expect(bannerFor(facts)).not.toMatch(/https?:|www\./i);
    }
  });

  it("never mentions a credential, a key file or a fingerprint", () => {
    const text = plain(bannerFor(ssh)).toLowerCase();

    for (const word of ["password", "passphrase", "secret", "cred://", "sha256", "id_rsa", ".pem"]) {
      expect(text).not.toContain(word);
    }
  });

  it("ends every line with CRLF, so xterm returns to column zero", () => {
    const text = bannerFor(ssh);

    expect(text.endsWith("\r\n")).toBe(true);
    expect(text.replace(/\r\n/g, "")).not.toMatch(/[\r\n]/);
  });

  it("cannot be turned into escape sequences by a hostile host or user name", () => {
    // A user name is typed by a person and a host name can come from a server's
    // reverse lookup; neither may smuggle a control byte into the terminal.
    const hostile = { ...ssh, user: `bad${ESC}[2J${ESC}]0;pwned\u0007`, host: "h\u0000ost" };

    const text = bannerFor(hostile);
    const withoutOurColors = text.replace(/\u001b\[[0-9;]*m/g, "");

    expect(withoutOurColors).not.toContain(ESC);
    expect(withoutOurColors).not.toContain("\u0007");
    expect(withoutOurColors).not.toContain("\u0000");
  });

  it("also drops the 8-bit control characters, where U+009B stands for ESC [", () => {
    // A terminal in 8-bit mode reads U+009B as the start of an escape sequence,
    // so filtering only the 7-bit ones would leave the same hole open.
    const hostile = { ...ssh, user: "a\u009b2Jb\u0090x\u009d0;t\u009cc" };

    const text = bannerFor(hostile).replace(/\u001b\[[0-9;]*m/g, "");

    for (let code = 0x80; code <= 0x9f; code += 1) {
      expect(text).not.toContain(String.fromCharCode(code));
    }
  });

  it("widens the box for a long connection line, so the right edge stays closed", () => {
    // A long host makes the connection line the widest row, wider than the title.
    const long = { ...ssh, host: "very-long-host-name.example.invalid" };
    const lines = plain(bannerFor(long)).split("\r\n").filter(Boolean);

    expect(new Set(lines.map(columns)).size).toBe(1);
    expect(lines.find((l) => l.includes("very-long-host-name"))).toMatch(/│$/);
  });

  it("keeps the box straight when the text has wide characters", () => {
    const lines = plain(bannerFor({ ...ssh, user: "用户" })).split("\r\n").filter(Boolean);
    const widths = new Set(lines.filter((l) => /^[│┌└]/.test(l)).map(columns));

    expect(widths.size).toBe(1);
  });
});

describe("bannerFor colors", () => {
  it("uses only ANSI palette indexes, never a fixed RGB value (RL-19)", () => {
    const codes = [...bannerFor(ssh).matchAll(/\u001b\[([0-9;]*)m/g)].map((m) => m[1]);

    expect(codes.length).toBeGreaterThan(0);
    for (const code of codes) {
      expect(code).not.toMatch(/^38;2|^48;2|^38;5|^48;5/);
    }
  });

  it("resets the color at the end of every line, so a cut-off line cannot tint the terminal", () => {
    for (const line of bannerFor(ssh).split("\r\n").filter(Boolean)) {
      if (line.includes("\u001b[")) {
        expect(line.endsWith("\u001b[0m")).toBe(true);
      }
    }
  });
});

describe("placeBanner (DESIGN.md 3.1.10)", () => {
  const rows = (text: string) => plain(text).split("\r\n");

  it("centers every row of the box in the terminal width", () => {
    const box = bannerFor(serial);
    const boxWidth = columns(rows(box)[0] ?? "");

    const placed = rows(placeBanner(box, 120)).filter((l) => l.trim() !== "");

    const left = Math.floor((120 - boxWidth) / 2);
    for (const line of placed) {
      expect(line.startsWith(" ".repeat(left))).toBe(true);
      expect(line[left]).not.toBe(" ");
    }
  });

  it("leaves blank lines between the box and what the device sends next", () => {
    const placed = placeBanner(bannerFor(serial), 120);

    expect(placed.endsWith(`┘${"\u001b[0m"}\r\n${"\r\n".repeat(BANNER_GAP_LINES)}`)).toBe(true);
    expect(BANNER_GAP_LINES).toBeGreaterThanOrEqual(2);
  });

  it("starts at column zero when the terminal is narrower than the box", () => {
    const placed = rows(placeBanner(bannerFor(serial), 10)).filter((l) => l !== "");

    expect(placed.every((l) => !l.startsWith(" "))).toBe(true);
  });

  it("measures wide characters as two columns, so a CJK box is centered too", () => {
    const box = bannerFor({ ...ssh, user: "用户" });
    const boxWidth = columns(rows(box)[0] ?? "");

    const first = rows(placeBanner(box, 100)).find((l) => l.trim() !== "") ?? "";

    expect(first.indexOf("┌")).toBe(Math.floor((100 - boxWidth) / 2));
  });

  it("keeps the colors and the CRLF line ends of the box", () => {
    const placed = placeBanner(bannerFor(ssh), 120);

    expect(placed).toContain("\u001b[34m┌");
    expect(placed.replace(/\r\n/g, "")).not.toMatch(/[\r\n]/);
  });
});

describe("bannerFor language", () => {
  it("follows the interface language but keeps the product names", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    localStorage.clear();

    const text = plain(bannerFor(serial));

    expect(text).toContain("串口 COM5");
    expect(text).toContain("会话记录已开启");
    expect(text).toContain("Mscape · Serux v0.1.0");
    expect(text).toContain("Serux v0.1.0");
    await initI18n({ navigatorLanguages: ["en-US"] });
  });
});

/** Terminal columns: a CJK character takes two. Enough for the characters used here. */
function columns(line: string): number {
  let n = 0;
  for (const ch of line) {
    n += /[ᄀ-ᅟ⺀-꓏가-힣豈-﫿︰-﹯＀-｠]/.test(ch)
      ? 2
      : 1;
  }
  return n;
}
