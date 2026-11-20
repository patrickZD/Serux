import { describe, expect, it } from "vitest";

import { matchScore, search, type Entry } from "./search";

const cmd = (id: string, label: string, detail = ""): Entry => ({ id, kind: "command", label, detail, tags: [] });
const conn = (id: string, label: string, detail = ""): Entry => ({ id, kind: "connection", label, detail, tags: [] });
const rec = (id: string, label: string, detail = ""): Entry => ({ id, kind: "recent", label, detail, tags: [] });
const dev = (id: string, label: string, detail = "", tags: string[] = []): Entry => ({
  id,
  kind: "device",
  label,
  detail,
  tags,
});

const ENTRIES: Entry[] = [
  cmd("new-serial", "New serial session"),
  cmd("new-ssh", "New SSH session"),
  cmd("settings", "Settings"),
  conn("c1", "n60-a1d1-com", "N60 · COM"),
  conn("c2", "thor-ssh", "Thor · SSH"),
  dev("n60", "N60", "NX-60", ["Acme", "Beta"]),
  dev("thor", "Thor", "", ["Gamma"]),
];

const ids = (list: readonly Entry[]) => list.map((e) => e.id);

describe("matchScore", () => {
  it("is null when the characters do not appear in order", () => {
    expect(matchScore("zq", "New serial session")).toBeNull();
    expect(matchScore("ba", "ab")).toBeNull();
  });

  it("ignores case", () => {
    expect(matchScore("SET", "settings")).not.toBeNull();
    expect(matchScore("set", "SETTINGS")).not.toBeNull();
  });

  it("scores a whole word above a prefix above a scattered match", () => {
    const whole = matchScore("ssh", "New SSH session") as number;
    const prefix = matchScore("ses", "New SSH session") as number;
    const scattered = matchScore("nss", "New SSH session") as number;

    expect(whole).toBeGreaterThan(prefix);
    expect(prefix).toBeGreaterThan(scattered);
  });

  it("scores an earlier match above a later one", () => {
    expect(matchScore("ab", "abxxxxxx") as number).toBeGreaterThan(matchScore("ab", "xxxxxxab") as number);
  });

  it("scores a run of characters above the same characters spread out", () => {
    expect(matchScore("abc", "abc___") as number).toBeGreaterThan(matchScore("abc", "a_b_c_") as number);
  });

  it("matches the empty word against anything", () => {
    expect(matchScore("", "anything")).not.toBeNull();
  });

  it("does not match a longer word against a shorter text", () => {
    expect(matchScore("abcd", "abc")).toBeNull();
  });

  it("compares letters outside ASCII the same way", () => {
    expect(matchScore("串口", "新建串口会话")).not.toBeNull();
    expect(matchScore("ß", "STRASSE")).toBeNull();
  });
});

describe("search with recent sessions", () => {
  const list: Entry[] = [
    cmd("a", "Settings"),
    conn("c", "n60-com", "N60 · COM"),
    rec("r", "N60", "SSH"),
    dev("d", "N60", "NX-60"),
  ];

  it("lists the recent ones for an empty query, after the open connections and not the devices", () => {
    expect(ids(search(list, ""))).toEqual(["a", "c", "r"]);
  });

  it("puts a recent entry after a connection and before a device when they tie", () => {
    const tie: Entry[] = [dev("d", "Same"), rec("r", "Same"), conn("c", "Same"), cmd("a", "Same")];

    expect(ids(search(tie, "same"))).toEqual(["a", "c", "r", "d"]);
  });

  it("finds a recent entry by its device name and by its kind", () => {
    expect(ids(search(list, "n60"))).toContain("r");
    expect(ids(search(list, "ssh"))).toContain("r");
  });
});

describe("search", () => {
  it("lists the commands and the open connections, and no devices, for an empty query", () => {
    expect(ids(search(ENTRIES, ""))).toEqual(["new-serial", "new-ssh", "settings", "c1", "c2"]);
    expect(ids(search(ENTRIES, "   "))).toEqual(["new-serial", "new-ssh", "settings", "c1", "c2"]);
  });

  it("finds a device by its name", () => {
    expect(ids(search(ENTRIES, "N60"))).toContain("n60");
    expect(ids(search(ENTRIES, "thor"))).toContain("thor");
  });

  it("puts the open connection before the device it belongs to when both match equally", () => {
    // The connection name thor-ssh and the device Thor both hold the whole word.
    // A tie goes to the connection: it is already open, so it is the quicker jump.
    expect(ids(search(ENTRIES, "thor"))).toEqual(["c2", "thor"]);
  });

  it("finds a device by a customer tag", () => {
    expect(ids(search(ENTRIES, "acme"))).toEqual(["n60"]);
    expect(ids(search(ENTRIES, "gamma"))).toEqual(["thor"]);
  });

  it("finds a device by its model", () => {
    expect(ids(search(ENTRIES, "NX-60"))).toContain("n60");
  });

  it("finds a connection by its name and by its kind", () => {
    expect(ids(search(ENTRIES, "n60-a1d1"))).toContain("c1");
    expect(ids(search(ENTRIES, "ssh"))).toContain("c2");
  });

  it("finds nothing for a word that is nowhere", () => {
    expect(search(ENTRIES, "zzzzqq")).toEqual([]);
  });

  it("needs every word to match the same entry", () => {
    expect(ids(search(ENTRIES, "n60 acme"))).toEqual(["n60"]);
    expect(search(ENTRIES, "n60 gamma")).toEqual([]);
  });

  it("puts a name match above a match in another field", () => {
    const list: Entry[] = [
      dev("by-tag", "Other", "", ["alpha"]),
      dev("by-name", "Alpha board", "", []),
    ];

    expect(ids(search(list, "alpha"))).toEqual(["by-name", "by-tag"]);
  });

  it("puts a closer match first", () => {
    const list: Entry[] = [cmd("loose", "S_e_t"), cmd("tight", "Set up")];

    expect(ids(search(list, "set"))).toEqual(["tight", "loose"]);
  });

  it("keeps commands, then connections, then devices when scores tie", () => {
    const list: Entry[] = [dev("d", "Same"), conn("c", "Same"), cmd("a", "Same")];

    expect(ids(search(list, "same"))).toEqual(["a", "c", "d"]);
  });

  it("keeps the original order when everything else ties", () => {
    const list: Entry[] = [cmd("one", "Same"), cmd("two", "Same"), cmd("three", "Same")];

    expect(ids(search(list, "same"))).toEqual(["one", "two", "three"]);
  });

  it("does not change the list it was given", () => {
    const copy = ids(ENTRIES);

    search(ENTRIES, "n");

    expect(ids(ENTRIES)).toEqual(copy);
  });

  it("treats punctuation in the query as characters, not as a pattern", () => {
    expect(() => search(ENTRIES, "(.*[")).not.toThrow();
    expect(search(ENTRIES, "(.*[")).toEqual([]);
  });

  it("finds a device whose name is only in the Chinese script", () => {
    const list: Entry[] = [dev("d", "路由器甲", "", ["客户乙"])];

    expect(ids(search(list, "路由"))).toEqual(["d"]);
    expect(ids(search(list, "客户"))).toEqual(["d"]);
  });
});

describe("matchScore ordering, each step on its own", () => {
  const score = (w: string, text: string) => matchScore(w, text) as number;

  it("a whole word beats the start of a longer word", () => {
    expect(score("set", "set up")).toBeGreaterThan(score("set", "settings"));
  });

  it("the start of a word beats the middle of one", () => {
    expect(score("set", "settings")).toBeGreaterThan(score("set", "onset"));
  });

  it("the middle of a word beats characters that are only in order", () => {
    expect(score("set", "onset")).toBeGreaterThan(score("set", "s_e_t"));
  });

  it("a word after punctuation counts as the start of a word", () => {
    expect(score("ssh", "thor-ssh")).toBeGreaterThan(score("ssh", "thorssh"));
  });

  it("an earlier place beats a later one for the same kind of match", () => {
    expect(score("ab", "ab cd")).toBeGreaterThan(score("ab", "cd ab"));
    expect(score("ab", "xab")).toBeGreaterThan(score("ab", "xxxxab"));
  });

  it("a scattered match with fewer gaps beats one with more", () => {
    expect(score("abc", "a_bc")).toBeGreaterThan(score("abc", "a_b_c"));
  });

  it("a scattered match that starts earlier beats one that starts later", () => {
    expect(score("ac", "a_c")).toBeGreaterThan(score("ac", "____a_c"));
  });

  it("is always above zero when it matches, so a match is never mistaken for none", () => {
    expect(score("ac", "a" + "_".repeat(80) + "c")).toBeGreaterThan(0);
  });
});

describe("search ties and arrows", () => {
  it("keeps the order it was given when two entries match equally", () => {
    const list: Entry[] = [cmd("b", "Same"), cmd("a", "Same")];

    expect(ids(search(list, "same"))).toEqual(["b", "a"]);
  });
});
