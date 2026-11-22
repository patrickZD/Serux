import { describe, expect, it } from "vitest";

import { checkExternalUrl, needsConfirm } from "./externalLink";

// DESIGN.md 4.9.15. The Rust side is the authority; these rules give the same
// answers so a refused link is drawn as text instead of failing on click.

describe("checkExternalUrl", () => {
  it.each([
    ["https://example.com", "https://example.com/", "example.com"],
    ["HTTP://EXAMPLE.COM", "http://example.com/", "example.com"],
    ["https://Example.com:8443/a?b=1#c", "https://example.com:8443/a?b=1#c", "example.com"],
    ["https://[2001:db8::1]/x", "https://[2001:db8::1]/x", "[2001:db8::1]"],
    ["https://8.8.8.8/", "https://8.8.8.8/", "8.8.8.8"],
  ])("accepts %s", (raw, href, host) => {
    expect(checkExternalUrl(raw)).toEqual({ ok: true, href, host });
  });

  it("passes an IDN host as punycode so the shown host is the real one", () => {
    const got = checkExternalUrl("https://münchen.de/x");
    expect(got).toEqual({ ok: true, href: "https://xn--mnchen-3ya.de/x", host: "xn--mnchen-3ya.de" });
  });

  it.each([
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "file:///C:/Windows/win.ini",
    "data:text/html,<b>x</b>",
    "ms-settings:network",
    "serux://open",
    "ftp://example.com/",
    "//example.com/",
    "example.com",
    "",
  ])("refuses the scheme of %s", (raw) => {
    expect(checkExternalUrl(raw)).toEqual({ ok: false });
  });

  it.each([
    "https://user:pass@example.com/",
    "https://user@example.com/",
    "https://example.com@evil.test/",
    "http://127.0.0.1/",
    "http://127.1/",
    "http://2130706433/",
    "http://0x7f.0.0.1/",
    "http://10.1.2.3/",
    "http://172.16.0.1/",
    "http://172.31.255.255/",
    "http://192.168.1.1/",
    "http://169.254.169.254/",
    "http://0.0.0.0/",
    "http://[::1]/",
    "http://[::]/",
    "http://[fe80::1]/",
    "http://[fd00::1]/",
    "http://[::ffff:127.0.0.1]/",
    "http://localhost/",
    "http://LOCALHOST:3000/",
    "http://app.localhost/",
    "http://example.com\\@evil.test/",
  ])("refuses %s", (raw) => {
    expect(checkExternalUrl(raw)).toEqual({ ok: false });
  });

  it("accepts the public neighbours of the private ranges", () => {
    for (const ip of ["172.15.0.1", "172.32.0.1", "11.0.0.1", "192.169.0.1", "169.253.0.1"]) {
      expect(checkExternalUrl(`http://${ip}/`).ok).toBe(true);
    }
  });

  it("refuses whitespace and control characters anywhere", () => {
    for (const raw of [" https://example.com", "https://example.com ", "https://exa mple.com", "https://example.com/a\nb", "https://example.com/\u0000", "\thttps://example.com"]) {
      expect(checkExternalUrl(raw)).toEqual({ ok: false });
    }
  });

  it("allows 2048 characters and refuses 2049", () => {
    const base = "https://example.com/";
    expect(checkExternalUrl(base + "a".repeat(2048 - base.length)).ok).toBe(true);
    expect(checkExternalUrl(base + "a".repeat(2049 - base.length))).toEqual({ ok: false });
  });
});

describe("needsConfirm", () => {
  const trusted = new Set(["docs.example.com"]);

  it("lets a host from a search source open at once", () => {
    expect(needsConfirm("docs.example.com", trusted, [])).toBe(false);
    expect(needsConfirm("DOCS.EXAMPLE.COM", trusted, [])).toBe(false);
  });

  it("asks for any other host, subdomains of a source included", () => {
    expect(needsConfirm("evil.test", trusted, [])).toBe(true);
    expect(needsConfirm("x.docs.example.com", trusted, [])).toBe(true);
  });

  it("lets an allowed domain and its subdomains open", () => {
    expect(needsConfirm("rust-lang.org", trusted, ["rust-lang.org"])).toBe(false);
    expect(needsConfirm("doc.rust-lang.org", trusted, ["rust-lang.org"])).toBe(false);
  });

  it("does not treat a longer name that merely ends the same as allowed", () => {
    expect(needsConfirm("evilrust-lang.org", trusted, ["rust-lang.org"])).toBe(true);
  });
});
