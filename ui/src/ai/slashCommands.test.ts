import { describe, expect, it } from "vitest";

import { COMMANDS, menuItems, parseSubmit } from "./slashCommands";

describe("slash commands (DESIGN.md 4.9.13, AC-97)", () => {
  it("has the six local commands in menu order", () => {
    expect(COMMANDS.map((c) => c.name)).toEqual(["resume", "new", "model", "stop", "aside", "skills", "help"]);
  });

  it("hands the question of /aside to the command as its argument (DESIGN.md 4.9.17 (f), AC-224)", () => {
    expect(parseSubmit("/aside why did it reboot?")).toEqual({
      kind: "command",
      name: "aside",
      arg: "why did it reboot?",
    });
    expect(parseSubmit("/aside")).toEqual({ kind: "command", name: "aside", arg: "" });
  });

  describe("menuItems", () => {
    it("opens on a leading slash with no whitespace before the cursor, listing everything", () => {
      expect(menuItems("/", 1)?.map((c) => c.name)).toEqual(["resume", "new", "model", "stop", "aside", "skills", "help"]);
    });

    it("filters by prefix without regard to case", () => {
      expect(menuItems("/RE", 3)?.map((c) => c.name)).toEqual(["resume"]);
      expect(menuItems("/s", 2)?.map((c) => c.name)).toEqual(["stop", "skills"]);
    });

    it("falls back to a contains match when no name starts with the text", () => {
      expect(menuItems("/od", 3)?.map((c) => c.name)).toEqual(["model"]);
    });

    it("is closed when nothing matches", () => {
      expect(menuItems("/zzz", 4)).toBeNull();
    });

    it("is closed for text that does not start with a slash, or starts with a space", () => {
      expect(menuItems("hello", 5)).toBeNull();
      expect(menuItems(" /new", 5)).toBeNull();
    });

    it("is closed once whitespace is before the cursor", () => {
      expect(menuItems("/resume eth", 11)).toBeNull();
      expect(menuItems("/new ", 5)).toBeNull();
    });

    it("looks only at the text before the cursor", () => {
      expect(menuItems("/new now", 2)?.map((c) => c.name)).toEqual(["new"]);
    });
  });

  describe("parseSubmit", () => {
    it("runs a known command", () => {
      expect(parseSubmit("/new")).toEqual({ kind: "command", name: "new", arg: "" });
      expect(parseSubmit("/STOP")).toEqual({ kind: "command", name: "stop", arg: "" });
    });

    it("hands the rest of the line to the command as its argument", () => {
      expect(parseSubmit("/resume  eth0 down ")).toEqual({ kind: "command", name: "resume", arg: "eth0 down" });
    });

    it("refuses a single unknown word and names it", () => {
      expect(parseSubmit("/nope")).toEqual({ kind: "unknown", word: "/nope" });
    });

    it("sends text that merely starts with a slash path when it has more words", () => {
      expect(parseSubmit("/etc/hosts how is it read")).toEqual({
        kind: "text",
        text: "/etc/hosts how is it read",
      });
      expect(parseSubmit("/etc/hosts\nwhat is this")).toEqual({
        kind: "text",
        text: "/etc/hosts\nwhat is this",
      });
    });

    it("sends text after a leading space as a message, without the space", () => {
      expect(parseSubmit(" /etc/hosts")).toEqual({ kind: "text", text: "/etc/hosts" });
      expect(parseSubmit("  /new")).toEqual({ kind: "text", text: "/new" });
    });

    it("sends plain text unchanged", () => {
      expect(parseSubmit("why is it slow")).toEqual({ kind: "text", text: "why is it slow" });
    });

    it("treats an empty box as nothing", () => {
      expect(parseSubmit("   ")).toEqual({ kind: "empty" });
    });

    describe("with Skills (DESIGN.md 4.9.16, AC-211)", () => {
      const names = ["ethernet-link", "help"];

      it("sends the words after a Skill name with that Skill", () => {
        expect(parseSubmit("/ethernet-link ping loses 100%", names)).toEqual({
          kind: "skill",
          name: "ethernet-link",
          text: "ping loses 100%",
        });
        expect(parseSubmit("/ethernet-link\nwhy", names)).toEqual({
          kind: "skill",
          name: "ethernet-link",
          text: "why",
        });
      });

      it("loads a Skill typed alone, with no words", () => {
        expect(parseSubmit("/ethernet-link", names)).toEqual({ kind: "skill", name: "ethernet-link", text: "" });
      });

      it("keeps a local command first when a Skill has the same name", () => {
        expect(parseSubmit("/help", names)).toEqual({ kind: "command", name: "help", arg: "" });
      });

      it("does not take a name that is not in the list, or any name without a list", () => {
        expect(parseSubmit("/nope", names)).toEqual({ kind: "unknown", word: "/nope" });
        expect(parseSubmit("/ethernet-link", [])).toEqual({ kind: "unknown", word: "/ethernet-link" });
        expect(parseSubmit("/ethernet-link")).toEqual({ kind: "unknown", word: "/ethernet-link" });
      });
    });
  });
});
