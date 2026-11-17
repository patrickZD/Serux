// @vitest-environment node
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import { hardcodedTextProblems, keyProblems, scanSourceTree } from "./scan";

const scan = (source: string, file = "src/a.tsx") => hardcodedTextProblems(file, source);

describe("hardcodedTextProblems", () => {
  it("reports bare Chinese JSX text", () => {
    expect(scan("const a = <div>保存</div>;")).toHaveLength(1);
  });

  it("reports bare English JSX text", () => {
    expect(scan("const a = <div>Save</div>;")).toHaveLength(1);
  });

  it("reports text that spans several lines, at the line where the text is", () => {
    const problems = scan("const a = (\n  <p>\n    保存\n  </p>\n);");

    expect(problems).toHaveLength(1);
    expect(problems[0]?.line).toBe(3);
  });

  it("allows text produced by t()", () => {
    expect(scan('const a = <div>{t("save")}</div>;')).toEqual([]);
  });

  it.each(["title", "aria-label", "placeholder", "alt"])(
    "reports a hardcoded %s attribute",
    (attribute) => {
      expect(scan(`const a = <button ${attribute}="关闭" />;`)).toHaveLength(1);
    },
  );

  it("reports a user-facing attribute written as a string expression", () => {
    expect(scan('const a = <button title={"关闭"} />;')).toHaveLength(1);
  });

  it("allows a user-facing attribute bound to t()", () => {
    expect(scan('const a = <button title={t("close")} />;')).toEqual([]);
  });

  it("ignores attributes that are not user-facing", () => {
    const source = 'const a = <div className="header" data-testid="terminal" id="root" role="main" />;';

    expect(scan(source)).toEqual([]);
  });

  it("reports a string literal used as a JSX child expression", () => {
    expect(scan('const a = <div>{"保存"}</div>;')).toHaveLength(1);
  });

  it("allows whitespace, punctuation and numbers between tags", () => {
    expect(scan("const a = <p><span>/</span><span>1</span><span> </span><span>·</span></p>;")).toEqual([]);
  });

  it("does not mistake comparisons or generics in code for JSX text", () => {
    const source = "const ok = a > b && c < d;\nconst r = useRef<HTMLDivElement>(null);";

    expect(scan(source)).toEqual([]);
  });

  it("honors i18n-ignore on the same line", () => {
    expect(scan("const a = <kbd>Ctrl</kbd>; // i18n-ignore")).toEqual([]);
  });

  it("honors i18n-ignore on the previous line", () => {
    expect(scan("// i18n-ignore\nconst a = <kbd>Ctrl</kbd>;")).toEqual([]);
  });

  it("skips test files and fixtures", () => {
    expect(scan("const a = <div>保存</div>;", "src/a.test.tsx")).toEqual([]);
    expect(scan("const a = <div>保存</div>;", "src/a.fixture.tsx")).toEqual([]);
  });
});

describe("keyProblems", () => {
  it("passes identical key sets", () => {
    expect(keyProblems({ a: "1", b: "2" }, { a: "一", b: "二" })).toEqual([]);
  });

  it("passes identical nested key sets", () => {
    expect(keyProblems({ a: { b: "x" } }, { a: { b: "y" } })).toEqual([]);
  });

  it("reports a key missing from zh", () => {
    const problems = keyProblems({ a: "1", b: "2" }, { a: "一" });

    expect(problems.some((p) => p.includes("zh") && p.includes("b"))).toBe(true);
  });

  it("reports a key missing from en", () => {
    const problems = keyProblems({ a: "1" }, { a: "一", b: "二" });

    expect(problems.some((p) => p.includes("en") && p.includes("b"))).toBe(true);
  });

  it("names nested keys by their dotted path and reports both sides", () => {
    const problems = keyProblems({ a: { b: "x" } }, { a: { c: "y" } });

    expect(problems).toHaveLength(2);
    expect(problems.some((p) => p.includes("a.b"))).toBe(true);
    expect(problems.some((p) => p.includes("a.c"))).toBe(true);
  });

  it("reports an empty translation", () => {
    const problems = keyProblems({ a: "1" }, { a: "" });

    expect(problems.some((p) => p.includes("zh") && p.includes("a"))).toBe(true);
  });

  it("reports a key that is a string on one side and a group on the other", () => {
    expect(keyProblems({ a: "x" }, { a: { b: "x" } }).length).toBeGreaterThan(0);
  });
});

describe("scanSourceTree", () => {
  it("finds hardcoded text in nested .tsx files and skips node_modules", () => {
    const root = mkdtempSync(join(tmpdir(), "serux-scan-"));
    mkdirSync(join(root, "feature"));
    mkdirSync(join(root, "node_modules"));
    writeFileSync(join(root, "feature", "Bad.tsx"), "export const A = () => <div>保存</div>;\n");
    writeFileSync(join(root, "node_modules", "Dep.tsx"), "export const B = () => <div>保存</div>;\n");

    const problems = scanSourceTree(root);

    expect(problems).toHaveLength(1);
    expect(problems[0]?.file.replace(/\\/g, "/")).toContain("feature/Bad.tsx");
  });
});
