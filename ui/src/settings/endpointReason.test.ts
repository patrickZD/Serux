import { beforeEach, describe, expect, it } from "vitest";
import i18next from "i18next";

import { initI18n } from "../i18n";
import { endpointReason } from "./endpointReason";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});

const say = (message: string) => endpointReason(i18next.t.bind(i18next), message);

describe("the reason an endpoint was refused, in the window's own words (RL-19)", () => {
  it.each([
    ["model must not be empty", "模型名不能为空。"],
    ["name must be 1 to 60 characters", "名称要 60 个字符以内，且不能为空。"],
    [
      "base_url must be https://host, or http:// on loopback, without ?, # or user info",
      "地址要写成 https://主机；只有本机地址可以用 http://；不能带 ?、# 或用户信息。",
    ],
    [
      "proxy must look like http://host:port, with no path or user info",
      "代理要写成 http://主机:端口，不能带路径或用户信息。",
    ],
    ["effort applies to anthropic endpoints only", "“思考强度”只对 Anthropic 端点有效。"],
    ["compat applies to anthropic endpoints only", "“兼容模式”只对 Anthropic 端点有效。"],
    ["fallbacks applies to anthropic endpoints only", "“自动退回”只对 Anthropic 端点有效。"],
    ["context_tokens applies to openai endpoints only", "“上下文长度”只对 OpenAI 兼容端点有效。"],
    ["context_tokens must be 4096 to 2000000", "“上下文长度”要在 4096 到 2000000 之间。"],
    ["key_ref must be cred://endpoint/lab for this endpoint", "密钥引用与这个端点不符。"],
  ])("says %j as %j", (message, text) => {
    expect(say(message)).toBe(text);
  });

  it("drops the \"endpoint X:\" prefix a whole-file check puts in front", () => {
    expect(say('endpoint "lab": model must not be empty')).toBe("模型名不能为空。");
  });

  it("says nothing in English for a reason it does not know, only which setting it was about", () => {
    const text = say("something_new must be a prime number");
    expect(text).not.toMatch(/prime|must/);
    expect(text).toContain("something_new");
  });

  it("gives a plain sentence when the reason has no setting name either", () => {
    expect(say("")).toBe("设置里有不合法的内容。");
  });

  it("is the same in English", async () => {
    localStorage.setItem("serux.language", "en");
    await initI18n({ navigatorLanguages: ["en-US"] });
    expect(say("model must not be empty")).toBe("The model name cannot be empty.");
  });
});
