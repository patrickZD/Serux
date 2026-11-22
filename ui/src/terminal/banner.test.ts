import { describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import {
  BANNER_GAP_LINES,
  CARD_ROWS,
  bannerFor,
  cardLayout,
  parseBanner,
  placeBanner,
  reserveRows,
  type BannerFacts,
} from "./banner";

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

describe("bannerFor content (DESIGN.md 3.1.10)", () => {
  it("is three plain lines with no frame glyph: title, connection, record tick", () => {
    const lines = plain(bannerFor(serial)).split("\r\n").filter(Boolean);

    expect(lines).toEqual(["Mscape · Serux v0.1.0", "Serial COM5 · 115200 8N1", "✓ Session record is on"]);
    expect(bannerFor(serial)).not.toMatch(/[─│┌┐└┘├┤]/);
  });

  it("describes a serial link in the usual 8N1 form", () => {
    expect(plain(bannerFor(serial))).toContain("115200 8N1");
  });

  it.each([
    ["even", 7, 2, "7E2"],
    ["odd", 8, 1, "8O1"],
    ["none", 5, 1, "5N1"],
  ] as const)("writes %s parity, %i data bits, %i stop bits as %s", (parity, dataBits, stopBits, want) => {
    expect(plain(bannerFor({ ...serial, parity, dataBits, stopBits }))).toContain(want);
  });

  it("describes an SSH link as user@host, and shows a non-default port", () => {
    expect(plain(bannerFor(ssh))).toContain("SSH nvidia@192.0.2.10");
    expect(plain(bannerFor(ssh))).not.toContain("192.0.2.10:22");
    expect(plain(bannerFor({ ...ssh, port: 2222 }))).toContain("SSH nvidia@192.0.2.10:2222");
  });

  it("says nothing about the host key: the window does not know what happened to it", () => {
    expect(plain(bannerFor(ssh))).not.toMatch(/host key/i);
    expect(plain(bannerFor(serial))).not.toMatch(/host key/i);
  });
});

describe("parseBanner", () => {
  it("splits the text into title, connection segments and ticks", () => {
    const parts = parseBanner(bannerFor(serial));

    expect(parts?.title).toBe("Mscape · Serux v0.1.0");
    expect(parts?.connection).toEqual([
      { text: "Serial ", highlight: false },
      { text: "COM5", highlight: true },
      { text: " · 115200 8N1", highlight: false },
    ]);
    expect(parts?.ticks).toEqual(["Session record is on"]);
  });

  it("highlights the SSH target", () => {
    const parts = parseBanner(bannerFor(ssh));

    expect(parts?.connection.find((s) => s.highlight)?.text).toBe("nvidia@192.0.2.10");
  });

  it("gives null for text that is not a banner", () => {
    expect(parseBanner("just a line\r\n")).toBeNull();
  });
});

describe("cardLayout", () => {
  it("is centered, CARD_ROWS tall and wide enough for the larger title", () => {
    const parts = parseBanner(bannerFor(serial));
    const layout = cardLayout(parts!, 120);

    expect(layout.height).toBe(CARD_ROWS);
    expect(layout.width).toBeGreaterThan("Mscape · Serux v0.1.0".length * 1.25);
    expect(layout.left).toBe(Math.floor((120 - layout.width) / 2));
  });

  it("is never wider than the terminal and starts at column zero then", () => {
    const layout = cardLayout(parseBanner(bannerFor(serial))!, 10);

    expect(layout.width).toBe(10);
    expect(layout.left).toBe(0);
  });

  it("counts wide characters as two columns", () => {
    const narrow = cardLayout(parseBanner(bannerFor({ ...ssh, user: "a".repeat(40) }))!, 300).width;
    const wide = cardLayout(parseBanner(bannerFor({ ...ssh, user: "用".repeat(40) }))!, 300).width;

    expect(wide).toBeGreaterThan(narrow);
  });
});

describe("reserveRows", () => {
  it("is blank lines: the card rows plus a gap", () => {
    expect(reserveRows()).toBe("\r\n".repeat(CARD_ROWS + BANNER_GAP_LINES));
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
});

describe("placeBanner, the plain fallback (DESIGN.md 3.1.10)", () => {
  const rows = (text: string) => plain(text).split("\r\n");

  it("shows the three lines centered, with a blank line above and below", () => {
    const placed = rows(placeBanner(bannerFor(serial), 100));
    const width = "Serial COM5 · 115200 8N1".length;
    const left = Math.floor((100 - width) / 2);

    expect(placed[0]).toBe("");
    expect(placed[1]?.startsWith(" ".repeat(left) + "Mscape")).toBe(true);
    expect(placed[3]).toContain("✓ Session record is on");
  });

  it("leaves blank lines between the text and what the device sends next", () => {
    const placed = placeBanner(bannerFor(serial), 120);

    expect(placed.endsWith(`\r\n${"\r\n".repeat(BANNER_GAP_LINES)}`)).toBe(true);
  });

  it("starts at column zero when the terminal is narrower than the text", () => {
    expect(rows(placeBanner(bannerFor(serial), 10))[1]).toMatch(/^Mscape/);
  });

  it("ends every line with CRLF", () => {
    expect(placeBanner(bannerFor(ssh), 120).replace(/\r\n/g, "")).not.toMatch(/[\r\n]/);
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
