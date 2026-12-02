import { describe, expect, it } from "vitest";

import { loadable, loadedRowOfNotice, loadedRowOfResult, menuSkills, type SkillView } from "./skills";

const skill = (name: string, over: Partial<SkillView> = {}): SkillView => ({
  name,
  source: "personal",
  version: null,
  description: `About ${name}`,
  problem: null,
  ...over,
});

const LIST: SkillView[] = [
  skill("ethernet-link", { version: "1.2" }),
  skill("thermal-check", { source: "builtin" }),
  skill("help"),
  skill("stop"),
  skill("broken-one", { problem: "frontmatter_invalid", description: null }),
];

describe("the Skills of the `/` menu (DESIGN.md 4.9.16, AC-211)", () => {
  it("lists the loadable ones below the commands, without names that are local commands", () => {
    expect(menuSkills("/", 1, LIST).map((s) => s.name)).toEqual(["ethernet-link", "thermal-check"]);
  });

  it("leaves out a Skill that could not be loaded", () => {
    expect(menuSkills("/broken", 7, LIST)).toEqual([]);
  });

  it("filters by prefix, then by contains, without regard to case", () => {
    expect(menuSkills("/ETH", 4, LIST).map((s) => s.name)).toEqual(["ethernet-link"]);
    expect(menuSkills("/link", 5, LIST).map((s) => s.name)).toEqual(["ethernet-link"]);
  });

  it("is empty when the menu is closed", () => {
    expect(menuSkills("hello", 5, LIST)).toEqual([]);
    expect(menuSkills("/ethernet-link why", 18, LIST)).toEqual([]);
    expect(menuSkills(" /eth", 5, LIST)).toEqual([]);
  });

  it("counts the loadable Skills, local-command names included, since the model can load them", () => {
    expect(loadable(LIST).map((s) => s.name)).toEqual(["ethernet-link", "thermal-check", "help", "stop"]);
  });
});

describe("the row of a loaded Skill (mockup figure 5)", () => {
  it("reads a `/<name>` notice: name, version, source joined by tabs", () => {
    expect(loadedRowOfNotice("flash-check\t1.0.0\tbuiltin")).toEqual({
      name: "flash-check",
      version: "1.0.0",
      source: "builtin",
    });
    expect(loadedRowOfNotice("a\t\tpersonal")).toEqual({ name: "a", version: null, source: "personal" });
  });

  it("refuses a notice that is not that shape", () => {
    expect(loadedRowOfNotice("")).toBeNull();
    expect(loadedRowOfNotice("a\tb")).toBeNull();
    expect(loadedRowOfNotice("a\t1\tthird-party")).toBeNull();
  });

  it("reads the first line of a `load_skill` result", () => {
    const result =
      '<skill name="uart-debug" version="0.2" source="personal" file="SKILL.md" untrusted="true">\nbody\n</skill>';
    expect(loadedRowOfResult(result)).toEqual({ name: "uart-debug", version: "0.2", source: "personal" });
    const bare = '<skill name="a" source="builtin" file="x.md" untrusted="true">\nb\n</skill>';
    expect(loadedRowOfResult(bare)).toEqual({ name: "a", version: null, source: "builtin" });
  });

  it("shows no row for a refusal or while the call runs", () => {
    expect(loadedRowOfResult("错误：no_such_skill。没有这个 Skill。")).toBeNull();
    expect(loadedRowOfResult(undefined)).toBeNull();
    expect(loadedRowOfResult("text <skill name=\"a\" source=\"builtin\" untrusted=\"true\">")).toBeNull();
  });
});
