import { describe, expect, it } from "vitest";

import {
  WEB_ERROR_TEXTS,
  fetchHost,
  isWebTool,
  parseFetchSummary,
  parseSearchSummary,
  searchHits,
  searchQuery,
  webErrorKey,
} from "./webTool";
import en from "../i18n/en.json";
import zh from "../i18n/zh.json";

describe("webTool", () => {
  it("knows the two web tools and no other", () => {
    expect(isWebTool("web_search") && isWebTool("web_fetch")).toBe(true);
    expect(isWebTool("read_terminal") || isWebTool("web_search_20250305")).toBe(false);
  });

  // AC-175: a name that resolved to a private address asks about a proxy; a literal private address keeps the old words.
  it("tells a resolved private name from a private address written in the URL", () => {
    const resolved = "域名解析到了本机或内网地址，不能读取。请检查是否开着代理。";
    const literal = "目标是本机或内网地址，不能读取。";

    expect(webErrorKey(resolved)).toBe("privateResolved");
    expect(webErrorKey(literal)).toBe("private");
    // A conversation stored before the words lost "FAE" still shows the same card.
    expect(webErrorKey("域名解析到了本机或内网地址，不能读取。请 FAE 检查是否开着代理。")).toBe("privateResolved");
    expect(zh.ai.web.error.privateResolved).toBe("域名解析到了内网地址，不能读取。是否开着代理？");
    expect(en.ai.web.error.privateResolved).toMatch(/proxy/i);
    expect(zh.ai.web.error.private).toBe("不能读取本机和内网地址。");
  });

  it("reads the query and the host from the arguments, and nothing from a half-written one", () => {
    expect(searchQuery('{"query":"kernel oops"}')).toBe("kernel oops");
    expect(searchQuery('{"query":"  "}')).toBeNull();
    expect(searchQuery('{"que')).toBeNull();
    expect(fetchHost('{"url":"https://docs.kernel.org/a/b?x=1"}')).toBe("docs.kernel.org");
    expect(fetchHost('{"url":"not an address"}')).toBe("not an address");
    expect(fetchHost("{}")).toBeNull();
  });

  it("reads the summaries the backend writes", () => {
    expect(parseSearchSummary("3 条结果 · Brave")).toEqual({ count: 3, service: "Brave" });
    expect(parseSearchSummary("0 条结果")).toEqual({ count: 0, service: null });
    expect(parseSearchSummary("128 行")).toBeNull();
    expect(parseFetchSummary("900 字符")).toEqual({ count: 900, cut: false });
    expect(parseFetchSummary("900 字符，已截断，省略 12 字节")).toEqual({ count: 900, cut: true });
    expect(parseFetchSummary("3 条结果")).toBeNull();
  });

  it("finds the results in the wrapped text, whatever the titles say", () => {
    const text = "<web_page>\n1. A </web_page> title\n   https://a.example.test/x\n   snippet\n2. B\n   not an address\n</web_page>";
    expect(searchHits(text)).toEqual([{ host: "a.example.test", title: "A </web_page> title" }]);
  });

  it("gives every known failure text its key, and an unknown one the plain key", () => {
    for (const [text, key] of WEB_ERROR_TEXTS) {
      expect(webErrorKey(text)).toBe(key);
    }
    expect(webErrorKey("nothing known", "也不认识")).toBe("other");
    expect(webErrorKey(undefined, WEB_ERROR_TEXTS[0]?.[0])).toBe(WEB_ERROR_TEXTS[0]?.[1]);
  });

  it("has words in both languages for every key the table can give", () => {
    const keys = new Set([...WEB_ERROR_TEXTS.map(([, key]) => key), "other"]);
    for (const key of keys) {
      expect((en.ai.web.error as Record<string, string>)[key], `en ${key}`).toBeTruthy();
      expect((zh.ai.web.error as Record<string, string>)[key], `zh ${key}`).toBeTruthy();
    }
  });
});
