import { describe, expect, it } from "vitest";

import { viewRequest } from "./ViewSwitch";

describe("viewRequest", () => {
  it("maps text and a charset to the shape the backend reads", () => {
    expect(viewRequest({ mode: "text", charset: "utf8" })).toEqual({ kind: "text", charset: "utf8" });
    expect(viewRequest({ mode: "text", charset: "gbk" })).toEqual({ kind: "text", charset: "gbk" });
  });

  it("maps hex without a charset", () => {
    expect(viewRequest({ mode: "hex", charset: "gbk" })).toEqual({ kind: "hex" });
  });
});
