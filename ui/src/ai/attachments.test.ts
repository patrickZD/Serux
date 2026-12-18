import { describe, expect, it } from "vitest";

import type { AttachedFile, AttachResult } from "./attachApi";
import { fileCard, MAX_FILES, mergeFiles, pdfCard, PREVIEW_CHARS, PREVIEW_LINES } from "./attachments";
import { sameCard, toRefs } from "./references";

function file(name: string, size = 100, extra: Partial<AttachedFile> = {}): AttachedFile {
  return { id: `tok-${name}-${size}`, kind: "file", name, size, lines: 3, head: ["a", "b", "c"], ...extra };
}

const result = (files: AttachedFile[], refused: AttachResult["refused"] = []): AttachResult => ({ files, refused });

describe("a file card", () => {
  it("carries the name, size, line count and the first lines, and a token", () => {
    const card = fileCard(file("boot.log", 2048, { lines: 120 }));
    expect(card.deviceName).toBe("boot.log");
    expect(card.bytes).toBe(2048);
    expect(card.count).toBe(120);
    expect(card.lines).toEqual(["a", "b", "c"]);
    expect(card.file).toEqual({ id: "tok-boot.log-2048" });
  });

  it("previews only the first lines and cuts long ones", () => {
    const head = Array.from({ length: 40 }, () => "x".repeat(5000));
    const card = fileCard(file("big.log", 1, { head }));
    expect(card.lines).toHaveLength(PREVIEW_LINES);
    expect(card.lines[0]).toHaveLength(PREVIEW_CHARS);
  });

  it("is sent as its token only", () => {
    const card = fileCard(file("a.log"));
    expect(toRefs([card])).toEqual([{ kind: "file", id: "tok-a.log-100" }]);
    expect(JSON.stringify(toRefs([card]))).not.toContain("a.log\"");
  });

  it("is the same card as another with the same name and size, and not as a quote", () => {
    const a = fileCard(file("a.log", 5));
    const again = fileCard({ ...file("a.log", 5), id: "other-token" });
    expect(sameCard(a, again)).toBe(true);
    expect(sameCard(a, fileCard(file("a.log", 6)))).toBe(false);
  });
});

describe("a PDF card", () => {
  const pdf = (name: string, size = 4096): AttachedFile => ({
    id: `pdf-${name}-${size}`,
    kind: "pdf",
    name,
    size,
    lines: 0,
    head: [],
  });

  it("has the name and size, no lines and no preview", () => {
    const card = pdfCard(pdf("manual.pdf"));
    expect(card.deviceName).toBe("manual.pdf");
    expect(card.bytes).toBe(4096);
    expect(card.lines).toEqual([]);
    expect(card.pdf).toEqual({ id: "pdf-manual.pdf-4096" });
    expect(card.file).toBeUndefined();
  });

  it("is sent as kind pdf with its token only", () => {
    expect(toRefs([pdfCard(pdf("manual.pdf"))])).toEqual([{ kind: "pdf", id: "pdf-manual.pdf-4096" }]);
  });

  it("is the same card as another with the same name and size, and not as a text file", () => {
    const a = pdfCard(pdf("a.pdf", 5));
    expect(sameCard(a, pdfCard({ ...pdf("a.pdf", 5), id: "other" }))).toBe(true);
    expect(sameCard(a, pdfCard(pdf("a.pdf", 6)))).toBe(false);
    expect(sameCard(a, fileCard(file("a.pdf", 5)))).toBe(false);
  });

  it("is added once and counts with the files toward the limit", () => {
    const once = mergeFiles([], result([pdf("a.pdf"), pdf("a.pdf")]));
    expect(once.cards).toHaveLength(1);
    const names = Array.from({ length: MAX_FILES }, (_, i) => file(`f${i}.log`));
    const full = mergeFiles([], result([...names, pdf("x.pdf")]));
    expect(full.cards).toHaveLength(MAX_FILES);
    expect(full.notes).toEqual([{ kind: "too_many" }]);
  });
});

describe("adding files", () => {
  it("adds each accepted file as a card", () => {
    const merged = mergeFiles([], result([file("a.log"), file("b.log")]));
    expect(merged.cards.map((c) => c.deviceName)).toEqual(["a.log", "b.log"]);
    expect(merged.notes).toEqual([]);
  });

  it("does not add the same name and size twice", () => {
    const first = mergeFiles([], result([file("a.log", 7)]));
    const again = mergeFiles(first.cards, result([{ ...file("a.log", 7), id: "new-token" }]));
    expect(again.cards).toHaveLength(1);
    expect(again.notes).toEqual([]);
  });

  it("takes at most four files and says so for the fifth", () => {
    const five = ["a", "b", "c", "d", "e"].map((n) => file(`${n}.log`));
    const merged = mergeFiles([], result(five));
    expect(merged.cards).toHaveLength(MAX_FILES);
    expect(merged.notes).toEqual([{ kind: "too_many" }]);
  });

  it("turns each refusal into a note and keeps the accepted files", () => {
    const merged = mergeFiles(
      [],
      result(
        [file("ok.log")],
        [
          { name: "pic.png", reason: "image_too_large" },
          { name: "dir", reason: "directory" },
          { name: "x.bin", reason: "binary" },
          { name: "huge.log", reason: "too_large" },
        ],
      ),
    );
    expect(merged.cards).toHaveLength(1);
    expect(merged.notes.map((n) => (n.kind === "refused" ? n.reason : n.kind))).toEqual([
      "image_too_large",
      "directory",
      "binary",
      "too_large",
    ]);
  });
});
